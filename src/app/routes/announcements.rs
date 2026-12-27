use super::super::*;

pub(super) async fn announcements(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let rows = sqlx::query("SELECT a.id,a.title,a.message,a.target_role,a.priority,CAST(a.expires_at AS TEXT) AS expires_at,a.created_by_user_id,CAST(a.created_at AS TEXT) AS created_at FROM announcements a WHERE ((LOWER(a.target_role)=$1 OR LOWER(a.target_role)='all') OR a.created_by_user_id=$2) AND (a.expires_at IS NULL OR a.expires_at>CURRENT_TIMESTAMP) AND NOT EXISTS (SELECT 1 FROM user_dismissed_items d WHERE d.user_id=$2 AND d.item_type='announcement' AND d.item_id=a.id) ORDER BY a.created_at DESC")
        .bind(role(&user)).bind(user["id"].as_str().unwrap_or_default()).fetch_all(&state.db).await.map_err(db_error)?;
    Ok(Json(Value::Array(
        rows.iter().map(announcement_json).collect(),
    )))
}
pub(super) fn announcement_json(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id":row.try_get::<i64,_>("id").unwrap_or_default(),
        "title":row.try_get::<String,_>("title").unwrap_or_default(),
        "message":row.try_get::<String,_>("message").unwrap_or_default(),
        "target_role":row.try_get::<Option<String>,_>("target_role").unwrap_or_else(|_|Some("all".into())),
        "priority":row.try_get::<Option<String>,_>("priority").unwrap_or_else(|_|Some("normal".into())),
        "expires_at":row.try_get::<Option<String>,_>("expires_at").unwrap_or(None),
        "created_by_user_id":row.try_get::<Option<String>,_>("created_by_user_id").unwrap_or(None),
        "created_at":row.try_get::<Option<String>,_>("created_at").unwrap_or(None)
    })
}
pub(super) async fn create_announcement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin", "staff"])?;
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .ok_or_else(|| bad_request("title is required"))?;
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .ok_or_else(|| bad_request("message is required"))?;
    let target = body
        .get("target_role")
        .and_then(Value::as_str)
        .unwrap_or("all");
    let priority = body
        .get("priority")
        .and_then(Value::as_str)
        .unwrap_or("normal");
    let user_id = user["id"].as_str().unwrap_or_default();
    let row = sqlx::query("INSERT INTO announcements (title,message,target_role,priority,created_by_user_id) VALUES ($1,$2,$3,$4,$5) RETURNING id,title,message,target_role,priority,CAST(expires_at AS TEXT) AS expires_at,created_by_user_id,CAST(created_at AS TEXT) AS created_at")
        .bind(title).bind(message).bind(target).bind(priority).bind(user_id).fetch_one(&state.db).await.map_err(db_error)?;
    let item = announcement_json(&row);
    let data = json!({
        "id": item["id"],
        "priority": "high",
        "notificationType": "announcement",
        "targetScreen": "/student/announcements",
        "entityId": item["id"].to_string()
    });
    super::notifications::notify_role(
        &state,
        &target.to_lowercase(),
        Some(user_id),
        &format!("Announcement: {title}"),
        message,
        "announcement",
        data,
    )
    .await;
    Ok((StatusCode::CREATED, Json(item)))
}
pub(super) async fn dismiss_announcement(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    sqlx::query("INSERT INTO user_dismissed_items(user_id,item_type,item_id) VALUES($1,'announcement',$2) ON CONFLICT DO NOTHING")
        .bind(user["id"].as_str().unwrap_or_default()).bind(id).execute(&state.db).await.map_err(db_error)?;
    Ok(Json(
        json!({"status":"dismissed","message":"Announcement dismissed from your view"}),
    ))
}
