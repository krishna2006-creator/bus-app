use super::super::*;
use futures_util::StreamExt;

fn data_strings(data: &Value) -> HashMap<String, String> {
    data.as_object()
        .map(|values| {
            values
                .iter()
                .map(|(key, value)| {
                    let value = match value {
                        Value::String(value) => value.clone(),
                        Value::Null => String::new(),
                        _ => value.to_string(),
                    };
                    (key.clone(), value)
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn send_to_user(
    state: &AppState,
    user_id: &str,
    title: &str,
    message: &str,
    category: &str,
    data: Value,
) -> Result<(), sqlx::Error> {
    let event_id = uuid::Uuid::new_v4().to_string();
    let notification_type = data
        .get("notificationType")
        .and_then(Value::as_str)
        .unwrap_or(category)
        .to_owned();
    let target_screen = data
        .get("targetScreen")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let entity_id = data
        .get("entityId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut notification_data = data;
    if let Some(fields) = notification_data.as_object_mut() {
        fields.insert("eventId".into(), json!(event_id));
        fields.insert("notificationType".into(), json!(notification_type));
        if let Some(target_screen) = target_screen.as_ref() {
            fields.insert("targetScreen".into(), json!(target_screen));
        }
        if let Some(entity_id) = entity_id.as_ref() {
            fields.insert("entityId".into(), json!(entity_id));
        }
    }
    let payload = json!({
        "type": "NOTIFICATION",
        "user_id": user_id,
        "payload": {
            "id": event_id,
            "title": title,
            "message": message,
            "category": category,
            "notificationType": notification_type,
            "targetScreen": target_screen.as_deref(),
            "entityId": entity_id.as_deref(),
            "eventId": event_id,
            "priority": "high",
            "sound": "default",
            "data": notification_data
        }
    });
    let _ = state.events.send(payload);

    let tokens = sqlx::query("SELECT t.token FROM device_tokens t LEFT JOIN notification_settings n ON n.user_id=t.user_id WHERE t.user_id=$1 AND COALESCE(n.push_enabled,TRUE)=TRUE")
        .bind(user_id)
        .fetch_all(&state.db)
        .await?;
    let data = data_strings(&notification_data);
    for row in tokens {
        let token: String = row.try_get("token")?;
        if let Err(error) =
            super::super::firebase::send(&token, title, message, &data, "high", "default").await
        {
            tracing::warn!("push notification delivery failed for user {user_id}: {error}");
        }
    }
    Ok(())
}

pub(super) async fn notify_user(
    state: &AppState,
    user_id: &str,
    title: &str,
    message: &str,
    category: &str,
    data: Value,
) {
    if let Err(error) = send_to_user(state, user_id, title, message, category, data).await {
        tracing::error!("notification dispatch failed for user {user_id}: {error}");
    }
}

pub(super) async fn notify_role(
    state: &AppState,
    role: &str,
    exclude_user_id: Option<&str>,
    title: &str,
    message: &str,
    category: &str,
    data: Value,
) {
    let users = if role == "all" {
        sqlx::query("SELECT id FROM users WHERE ($1::TEXT IS NULL OR id<>$1)")
            .bind(exclude_user_id)
            .fetch_all(&state.db)
            .await
    } else {
        sqlx::query("SELECT id FROM users WHERE LOWER(role)=$1 AND ($2::TEXT IS NULL OR id<>$2)")
            .bind(role)
            .bind(exclude_user_id)
            .fetch_all(&state.db)
            .await
    };
    let users = match users {
        Ok(users) => users,
        Err(error) => {
            tracing::error!("role notification lookup failed for {role}: {error}");
            return;
        }
    };

    let title = title.to_owned();
    let message = message.to_owned();
    let category = category.to_owned();
    futures_util::stream::iter(users)
        .map(|row| {
            let user_id = row.try_get::<String, _>("id");
            let title = title.clone();
            let message = message.clone();
            let category = category.clone();
            let data = data.clone();
            async move {
                match user_id {
                    Ok(user_id) => {
                        notify_user(state, &user_id, &title, &message, &category, data).await;
                    }
                    Err(error) => tracing::error!("notification user ID decode failed: {error}"),
                }
            }
        })
        .buffer_unordered(20)
        .collect::<Vec<_>>()
        .await;
}

pub(super) async fn notify_pinned_bus(
    state: &AppState,
    bus_id: i64,
    title: &str,
    message: &str,
    category: &str,
    data: Value,
) {
    notify_pinned_users(state, bus_id, None, false, title, message, category, data).await;
}

pub(super) async fn notify_pinned_students_except(
    state: &AppState,
    bus_id: i64,
    exclude_user_id: &str,
    title: &str,
    message: &str,
    category: &str,
    data: Value,
) {
    notify_pinned_users(
        state,
        bus_id,
        Some(exclude_user_id),
        true,
        title,
        message,
        category,
        data,
    )
    .await;
}

async fn notify_pinned_users(
    state: &AppState,
    bus_id: i64,
    exclude_user_id: Option<&str>,
    students_only: bool,
    title: &str,
    message: &str,
    category: &str,
    data: Value,
) {
    let users = sqlx::query("SELECT DISTINCT p.user_id AS id FROM pinned_buses p JOIN buses b ON b.id=$1 WHERE (p.bus_id=$1 OR p.bus_number=b.bus_number) AND ($2::TEXT IS NULL OR p.user_id<>$2) AND (NOT $3 OR EXISTS(SELECT 1 FROM users u WHERE u.id=p.user_id AND LOWER(u.role)='student'))")
        .bind(bus_id)
        .bind(exclude_user_id)
        .bind(students_only)
        .fetch_all(&state.db)
        .await;
    let users = match users {
        Ok(users) => users,
        Err(error) => {
            tracing::error!("pinned-bus notification lookup failed for bus {bus_id}: {error}");
            return;
        }
    };
    let title = title.to_owned();
    let message = message.to_owned();
    let category = category.to_owned();
    futures_util::stream::iter(users)
        .map(|row| {
            let user_id = row.try_get::<String, _>("id");
            let title = title.clone();
            let message = message.clone();
            let category = category.clone();
            let data = data.clone();
            async move {
                match user_id {
                    Ok(user_id) => {
                        notify_user(state, &user_id, &title, &message, &category, data).await;
                    }
                    Err(error) => {
                        tracing::error!("pinned-bus notification user ID decode failed: {error}")
                    }
                }
            }
        })
        .buffer_unordered(20)
        .collect::<Vec<_>>()
        .await;
}
