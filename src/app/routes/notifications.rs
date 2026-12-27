use super::super::*;
use futures_util::StreamExt;

const BOARDING_NOTIFICATION_RADIUS_KM: f64 = 2.0;

fn is_within_boarding_notification_radius(distance_km: f64) -> bool {
    distance_km.is_finite() && distance_km <= BOARDING_NOTIFICATION_RADIUS_KM
}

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

pub(super) async fn notify_students_near_boarding_stop(
    state: &AppState,
    bus_id: i64,
    bus_latitude: f64,
    bus_longitude: f64,
) -> Result<(), sqlx::Error> {
    let candidates = sqlx::query("SELECT DISTINCT u.id AS user_id,b.bus_number,CASE WHEN u.custom_boarding_lat IS NOT NULL AND u.custom_boarding_lng IS NOT NULL THEN u.custom_boarding_lat ELSE s.latitude END AS boarding_latitude,CASE WHEN u.custom_boarding_lat IS NOT NULL AND u.custom_boarding_lng IS NOT NULL THEN u.custom_boarding_lng ELSE s.longitude END AS boarding_longitude FROM users u JOIN pinned_buses p ON p.user_id=u.id JOIN buses b ON b.id=$1 LEFT JOIN bus_stops s ON s.id=u.boarding_stop_id WHERE LOWER(u.role)='student' AND (p.bus_id=b.id OR p.bus_number=b.bus_number) AND ((u.custom_boarding_lat IS NOT NULL AND u.custom_boarding_lng IS NOT NULL) OR (s.latitude IS NOT NULL AND s.longitude IS NOT NULL))")
        .bind(bus_id)
        .fetch_all(&state.db)
        .await?;

    let mut notifications = Vec::new();
    for row in candidates {
        let latitude: Option<f64> = row.try_get("boarding_latitude")?;
        let longitude: Option<f64> = row.try_get("boarding_longitude")?;
        let (Some(latitude), Some(longitude)) = (latitude, longitude) else {
            continue;
        };
        let distance =
            super::predictions::haversine_km(bus_latitude, bus_longitude, latitude, longitude);
        if !is_within_boarding_notification_radius(distance) {
            continue;
        }

        let user_id: String = row.try_get("user_id")?;
        let bus_number: Option<String> = row.try_get("bus_number")?;
        let bus_number = bus_number.unwrap_or_else(|| bus_id.to_string());
        let inserted = sqlx::query("INSERT INTO boarding_confirmations(user_id,bus_id,service_date) VALUES($1,$2,(CURRENT_TIMESTAMP AT TIME ZONE 'Asia/Kolkata')::DATE) ON CONFLICT (user_id,bus_id,service_date) DO NOTHING RETURNING service_date::TEXT AS service_date")
            .bind(&user_id)
            .bind(bus_id)
            .fetch_optional(&state.db)
            .await?;
        let Some(inserted) = inserted else {
            continue;
        };
        let service_date: String = inserted.try_get("service_date")?;
        notifications.push((user_id, bus_number, service_date));
    }

    futures_util::stream::iter(notifications)
        .map(|(user_id, bus_number, service_date)| async move {
            notify_user(
                state,
                &user_id,
                "Your bus is within 2 km",
                &format!(
                    "Bus {bus_number} is near your boarding point. Confirm whether you boarded or missed it."
                ),
                "boarding_confirmation",
                json!({
                    "bus_id": bus_id,
                    "bus_number": bus_number,
                    "service_date": service_date,
                    "notificationType": "boarding_confirmation",
                    "targetScreen": "/student/stop-prediction",
                    "entityId": bus_id.to_string()
                }),
            )
            .await;
        })
        .buffer_unordered(20)
        .collect::<Vec<_>>()
        .await;
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::is_within_boarding_notification_radius;

    #[test]
    fn boarding_alert_triggers_at_two_kilometers_but_not_beyond() {
        assert!(is_within_boarding_notification_radius(2.0));
        assert!(!is_within_boarding_notification_radius(2.001));
        assert!(!is_within_boarding_notification_radius(f64::NAN));
    }
}
