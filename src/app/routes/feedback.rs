use super::super::*;

pub(super) async fn feedback(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let rows = if role(&user) == "admin" {
        sqlx::query("SELECT id,user_id,user_name,user_role,subject,message,reply,replied,CAST(created_at AS TEXT) AS created_at,CAST(replied_at AS TEXT) AS replied_at FROM feedback ORDER BY created_at DESC")
            .fetch_all(&state.db).await.map_err(db_error)?
    } else {
        sqlx::query("SELECT id,user_id,user_name,user_role,subject,message,reply,replied,CAST(created_at AS TEXT) AS created_at,CAST(replied_at AS TEXT) AS replied_at FROM feedback WHERE user_id=$1 ORDER BY created_at DESC")
            .bind(user["id"].as_str().unwrap_or_default())
            .fetch_all(&state.db).await.map_err(db_error)?
    };
    Ok(Json(Value::Array(
        rows.iter()
            .map(|r| {
                json!({
                    "id":r.try_get::<i64,_>("id").unwrap_or_default(),
                    "userId":r.try_get::<String,_>("user_id").unwrap_or_default(),
                    "userName":r.try_get::<Option<String>,_>("user_name").unwrap_or(None),
                    "userRole":r.try_get::<Option<String>,_>("user_role").unwrap_or(None),
                    "subject":r.try_get::<String,_>("subject").unwrap_or_default(),
                    "message":r.try_get::<String,_>("message").unwrap_or_default(),
                    "reply":r.try_get::<Option<String>,_>("reply").unwrap_or(None),
                    "replied":r.try_get::<bool,_>("replied").unwrap_or(false),
                    "created_at":r.try_get::<Option<String>,_>("created_at").unwrap_or(None),
                    "repliedAt":r.try_get::<Option<String>,_>("replied_at").unwrap_or(None)
                })
            })
            .collect(),
    )))
}

pub(super) async fn create_feedback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let user = current_user(&headers, &state).await?;
    let subject = body.get("subject").and_then(Value::as_str).unwrap_or("");
    let message = body.get("message").and_then(Value::as_str).unwrap_or("");
    let row = sqlx::query("INSERT INTO feedback(user_id,user_name,user_role,subject,message) VALUES($1,$2,$3,$4,$5) RETURNING id")
        .bind(user["id"].as_str().unwrap_or_default())
        .bind(user.get("full_name").and_then(Value::as_str).unwrap_or("Anonymous"))
        .bind(role(&user)).bind(subject).bind(message)
        .fetch_one(&state.db).await.map_err(db_error)?;
    let id: i64 = row.try_get("id").map_err(internal)?;
    super::notifications::notify_role(
        &state,
        "admin",
        user.get("id").and_then(Value::as_str),
        "New Feedback Received",
        &format!(
            "{} has submitted feedback: {}",
            user.get("full_name")
                .and_then(Value::as_str)
                .unwrap_or("User"),
            subject
        ),
        "feedback",
        json!({
            "feedback_id": id,
            "subject": subject,
            "notificationType": "feedback",
            "targetScreen": "/admin/feedback",
            "entityId": id.to_string()
        }),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(json!({"status":"success","id":id,"message":"Feedback submitted successfully"})),
    ))
}

pub(super) async fn delete_feedback(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin"])?;
    let result = sqlx::query("DELETE FROM feedback WHERE id=$1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(not_found("Feedback not found"));
    }
    Ok(Json(
        json!({"status":"success","message":"Feedback deleted successfully"}),
    ))
}

pub(super) async fn reply_feedback(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin"])?;
    let reply = body.get("reply").and_then(Value::as_str).unwrap_or("");
    let row = sqlx::query(
        "UPDATE feedback SET reply=$1,replied=TRUE,replied_at=CURRENT_TIMESTAMP WHERE id=$2 RETURNING user_id,subject",
    )
    .bind(reply)
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?;
    let row = row.ok_or_else(|| not_found("Feedback not found"))?;
    let user_id: String = row.try_get("user_id").map_err(internal)?;
    let subject: String = row.try_get("subject").map_err(internal)?;
    if user.get("id").and_then(Value::as_str) != Some(user_id.as_str()) {
        super::notifications::notify_user(
            &state,
            &user_id,
            "Feedback Reply Received",
            &format!("Admin has replied to your feedback: {subject}"),
            "feedback_reply",
            json!({
                "feedback_id": id,
                "reply": reply,
                "notificationType": "feedback",
                "targetScreen": "/student/feedback",
                "entityId": id.to_string()
            }),
        )
        .await;
    }
    Ok(Json(
        json!({"status":"success","message":"Reply sent successfully"}),
    ))
}
