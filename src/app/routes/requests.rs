use super::super::*;

pub(super) async fn requests(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let rows = if role(&user) == "admin" {
        sqlx::query("SELECT r.id,r.user_id,r.bus_id,r.request_type,r.description,r.status,CAST(r.created_at AS TEXT) AS created_at,CAST(r.resolved_at AS TEXT) AS resolved_at,u.full_name,b.bus_number FROM requests r LEFT JOIN users u ON u.id=r.user_id LEFT JOIN buses b ON b.id=r.bus_id ORDER BY r.id DESC")
            .fetch_all(&state.db).await.map_err(db_error)?
    } else {
        sqlx::query("SELECT r.id,r.user_id,r.bus_id,r.request_type,r.description,r.status,CAST(r.created_at AS TEXT) AS created_at,CAST(r.resolved_at AS TEXT) AS resolved_at,u.full_name,b.bus_number FROM requests r LEFT JOIN users u ON u.id=r.user_id LEFT JOIN buses b ON b.id=r.bus_id WHERE r.user_id=$1 ORDER BY r.id DESC")
            .bind(user["id"].as_str().unwrap_or_default())
            .fetch_all(&state.db).await.map_err(db_error)?
    };
    Ok(Json(Value::Array(rows.iter().map(|r| json!({
        "id":r.try_get::<i64,_>("id").unwrap_or_default().to_string(),
        "user_id":r.try_get::<String,_>("user_id").unwrap_or_default(),
        "user_name":r.try_get::<Option<String>,_>("full_name").unwrap_or(None).unwrap_or_else(||"Unknown".into()),
        "bus_number":r.try_get::<Option<String>,_>("bus_number").unwrap_or(None).unwrap_or_else(||"N/A".into()),
        "bus_id":r.try_get::<Option<i64>,_>("bus_id").unwrap_or(None),
        "request_type":r.try_get::<String,_>("request_type").unwrap_or_default(),
        "description":r.try_get::<String,_>("description").unwrap_or_default(),
        "status":r.try_get::<String,_>("status").unwrap_or_default(),
        "created_at":r.try_get::<Option<String>,_>("created_at").unwrap_or(None),
        "resolved_at":r.try_get::<Option<String>,_>("resolved_at").unwrap_or(None)
    })).collect())))
}

pub(super) async fn create_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let user = current_user(&headers, &state).await?;
    let description = body
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let request_type = body
        .get("request_type")
        .and_then(Value::as_str)
        .unwrap_or("general");
    let row = sqlx::query("INSERT INTO requests(user_id,bus_id,request_type,description) VALUES($1,$2,$3,$4) RETURNING id")
        .bind(user["id"].as_str().unwrap_or_default())
        .bind(body.get("bus_id").and_then(Value::as_i64))
        .bind(request_type)
        .bind(description)
        .fetch_one(&state.db).await.map_err(db_error)?;
    let id: i64 = row.try_get("id").map_err(internal)?;
    super::notifications::notify_role(
        &state,
        "admin",
        user.get("id").and_then(Value::as_str),
        "New Student Request",
        &format!(
            "{} has submitted a {request_type} request.",
            user.get("full_name")
                .and_then(Value::as_str)
                .unwrap_or_else(|| user.get("email").and_then(Value::as_str).unwrap_or("User"))
        ),
        "request",
        json!({
            "request_id": id,
            "request_type": request_type,
            "notificationType": "request",
            "targetScreen": "/admin/requests",
            "entityId": id.to_string()
        }),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(json!({"status":"success","id":id,"message":"Request submitted successfully"})),
    ))
}

pub(super) async fn delete_request(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin"])?;
    let result = sqlx::query("DELETE FROM requests WHERE id=$1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(not_found("Request not found"));
    }
    Ok(Json(
        json!({"status":"success","message":"Request deleted successfully"}),
    ))
}

pub(super) async fn update_request_status(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin"])?;
    let status = body
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("pending");
    let row = sqlx::query("UPDATE requests SET status=$1,resolved_at=CASE WHEN $1 IN ('approved','resolved','rejected') THEN CURRENT_TIMESTAMP ELSE resolved_at END WHERE id=$2 RETURNING user_id")
        .bind(status).bind(id).fetch_optional(&state.db).await.map_err(db_error)?;
    let Some(row) = row else {
        return Err(not_found("Request not found"));
    };
    let user_id: String = row.try_get("user_id").map_err(internal)?;
    if user.get("id").and_then(Value::as_str) != Some(user_id.as_str()) {
        super::notifications::notify_user(
            &state,
            &user_id,
            "Request Status Updated",
            &format!("Your request has been {status}."),
            "request_status",
            json!({
                "request_id": id,
                "status": status,
                "notificationType": "request",
                "targetScreen": "/student/my-requests",
                "entityId": id.to_string()
            }),
        )
        .await;
    }
    Ok(Json(
        json!({"status":"success","message":format!("Request {status}")}),
    ))
}
