use super::super::*;

pub(super) async fn drivers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin", "staff"])?;
    let rows = sqlx::query("SELECT id FROM users WHERE role='driver' ORDER BY full_name")
        .fetch_all(&state.db)
        .await
        .map_err(db_error)?;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("id").map_err(internal)?;
        result.push(user_record(&id, &state).await?);
    }
    Ok(Json(Value::Array(result)))
}

pub(super) async fn driver_me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    if role(&user) != "driver" {
        return Err(forbidden("Not a driver"));
    }
    Ok(Json(user))
}

pub(super) async fn get_driver(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin", "staff"])?;
    let driver = user_record(&id, &state).await?;
    if role(&driver) != "driver" {
        return Err(not_found("Driver not found"));
    }
    Ok(Json(driver))
}

pub(super) async fn update_driver(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin"])?;
    let existing = sqlx::query("SELECT id FROM users WHERE id=$1 AND role='driver'")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    if existing.is_none() {
        return Err(not_found("Driver not found"));
    }
    if let Some(password) = body.get("password").and_then(Value::as_str) {
        let hash = bcrypt::hash(password, bcrypt::DEFAULT_COST).map_err(internal)?;
        sqlx::query("UPDATE users SET hashed_password=$1 WHERE id=$2")
            .bind(hash)
            .bind(&id)
            .execute(&state.db)
            .await
            .map_err(db_error)?;
    }
    sqlx::query("UPDATE users SET full_name=COALESCE($1,full_name),email=COALESCE($2,email),phone=COALESCE($3,phone),assigned_bus_id=COALESCE($4,assigned_bus_id) WHERE id=$5")
        .bind(body.get("full_name").and_then(Value::as_str))
        .bind(body.get("email").and_then(Value::as_str))
        .bind(body.get("phone").and_then(Value::as_str))
        .bind(body.get("assigned_bus_id").and_then(Value::as_i64))
        .bind(&id)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    if let Some(bus_id) = body.get("assigned_bus_id").and_then(Value::as_i64) {
        sqlx::query("UPDATE buses SET driver_id=$1 WHERE id=$2")
            .bind(&id)
            .bind(bus_id)
            .execute(&state.db)
            .await
            .map_err(db_error)?;
    }
    Ok(Json(user_record(&id, &state).await?))
}

pub(super) async fn assign_bus(
    State(state): State<AppState>,
    Path((id, bus_id)): Path<(String, i64)>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin"])?;
    let driver = sqlx::query("SELECT id FROM users WHERE id=$1 AND role='driver'")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    if driver.is_none() {
        return Err(not_found("Driver not found"));
    }
    let bus = sqlx::query("UPDATE buses SET driver_id=$1 WHERE id=$2")
        .bind(&id)
        .bind(bus_id)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    if bus.rows_affected() == 0 {
        return Err(not_found("Bus not found"));
    }
    sqlx::query("UPDATE users SET assigned_bus_id=$1 WHERE id=$2")
        .bind(bus_id)
        .bind(&id)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    Ok(Json(
        json!({"status":"success","message":format!("Driver {id} assigned to bus {bus_id}")}),
    ))
}

pub(super) async fn driver_bus(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin", "staff", "driver"])?;
    if role(&user) == "driver" && user["id"].as_str() != Some(&id) {
        return Err(forbidden("Cannot view other drivers"));
    }
    let row = sqlx::query("SELECT id,bus_number,route_name,status FROM buses WHERE driver_id=$1")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    let Some(row) = row else {
        return Ok(Json(
            json!({"status":"no_bus","message":"No bus assigned to this driver"}),
        ));
    };
    Ok(Json(json!({
        "status":"success",
        "bus_id":row.try_get::<i64,_>("id").map_err(internal)?,
        "bus_number":row.try_get::<Option<String>,_>("bus_number").unwrap_or(None),
        "route_name":row.try_get::<Option<String>,_>("route_name").unwrap_or(None),
        "status":row.try_get::<Option<String>,_>("status").unwrap_or(None)
    })))
}
