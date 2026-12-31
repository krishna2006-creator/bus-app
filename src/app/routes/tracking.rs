use super::super::*;

fn session_json(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id":row.try_get::<String,_>("id").unwrap_or_default(),
        "student_id":row.try_get::<Option<String>,_>("student_id").unwrap_or(None),
        "bus_id":row.try_get::<Option<i64>,_>("bus_id").unwrap_or(None),
        "boarding_point_id":row.try_get::<Option<i64>,_>("boarding_point_id").unwrap_or(None),
        "start_time":row.try_get::<Option<String>,_>("start_time").unwrap_or(None),
        "end_time":row.try_get::<Option<String>,_>("end_time").unwrap_or(None),
        "status":row.try_get::<Option<String>,_>("status").unwrap_or(None),
        "distance_to_bus":row.try_get::<Option<f64>,_>("distance_to_bus").unwrap_or(None),
        "distance_to_boarding":row.try_get::<Option<f64>,_>("distance_to_boarding").unwrap_or(None),
        "total_distance_to_college":row.try_get::<Option<f64>,_>("total_distance_to_college").unwrap_or(None),
        "estimated_minutes_to_bus":row.try_get::<Option<i64>,_>("estimated_minutes_to_bus").unwrap_or(None),
        "estimated_minutes_to_college":row.try_get::<Option<i64>,_>("estimated_minutes_to_college").unwrap_or(None)
    })
}

const SESSION_COLUMNS: &str = "id,student_id,bus_id,boarding_point_id,CAST(start_time AS TEXT) AS start_time,CAST(end_time AS TEXT) AS end_time,status,distance_to_bus,distance_to_boarding,total_distance_to_college,estimated_minutes_to_bus,estimated_minutes_to_college";

pub(super) async fn create_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let user = current_user(&headers, &state).await?;
    if role(&user) != "student" {
        return Err(forbidden("Only students can create tracking sessions"));
    }
    let bus_id = body
        .get("bus_id")
        .and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|id| id.parse().ok()))
        })
        .ok_or_else(|| bad_request("bus_id is required"))?;
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let row = sqlx::query("INSERT INTO tracking_sessions(id,student_id,bus_id,boarding_point_id) VALUES($1,$2,$3,$4) RETURNING id,student_id,bus_id,boarding_point_id,CAST(start_time AS TEXT) AS start_time,CAST(end_time AS TEXT) AS end_time,status,distance_to_bus,distance_to_boarding,total_distance_to_college,estimated_minutes_to_bus,estimated_minutes_to_college")
        .bind(&id).bind(user["id"].as_str().unwrap_or_default()).bind(bus_id)
        .bind(body.get("boarding_point_id").and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|id| id.parse().ok()))
        }))
        .fetch_one(&state.db).await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(session_json(&row))))
}

pub(super) async fn get_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let row = sqlx::query(&format!(
        "SELECT {SESSION_COLUMNS} FROM tracking_sessions WHERE id=$1"
    ))
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?
    .ok_or_else(|| not_found("Tracking session not found"))?;
    let result = session_json(&row);
    if role(&user) == "student" && result["student_id"].as_str() != user["id"].as_str() {
        return Err(forbidden("Cannot access other student's tracking session"));
    }
    Ok(Json(result))
}

pub(super) async fn update_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let existing = sqlx::query("SELECT student_id FROM tracking_sessions WHERE id=$1")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Tracking session not found"))?;
    let owner: Option<String> = existing.try_get("student_id").unwrap_or(None);
    if role(&user) == "student" && owner.as_deref() != user["id"].as_str() {
        return Err(forbidden("Cannot update other student's tracking session"));
    }
    sqlx::query("UPDATE tracking_sessions SET status=COALESCE($1,status),distance_to_bus=COALESCE($2,distance_to_bus),total_distance_to_college=COALESCE($3,total_distance_to_college),estimated_minutes_to_bus=COALESCE($4,estimated_minutes_to_bus),estimated_minutes_to_college=COALESCE($5,estimated_minutes_to_college) WHERE id=$6")
        .bind(body.get("status").and_then(Value::as_str))
        .bind(body.get("distance_to_bus").and_then(Value::as_f64))
        .bind(body.get("total_distance_to_college").and_then(Value::as_f64))
        .bind(body.get("estimated_minutes_to_bus").and_then(Value::as_i64))
        .bind(body.get("estimated_minutes_to_college").and_then(Value::as_i64))
        .bind(&id).execute(&state.db).await.map_err(db_error)?;
    let row = sqlx::query(&format!(
        "SELECT {SESSION_COLUMNS} FROM tracking_sessions WHERE id=$1"
    ))
    .bind(&id)
    .fetch_one(&state.db)
    .await
    .map_err(db_error)?;
    Ok(Json(session_json(&row)))
}

pub(super) async fn complete_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let row = sqlx::query("UPDATE tracking_sessions SET status='completed',end_time=CURRENT_TIMESTAMP WHERE id=$1 AND ($2 <> 'student' OR student_id=$3) RETURNING id")
        .bind(&id).bind(role(&user)).bind(user["id"].as_str().unwrap_or_default())
        .fetch_optional(&state.db).await.map_err(db_error)?;
    if row.is_none() {
        return Err(not_found("Tracking session not found"));
    }
    Ok(Json(json!({"message":"Session completed"})))
}

pub(super) async fn student_sessions(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    if role(&user) == "student" && user["id"].as_str() != Some(&id) {
        return Err(forbidden("Cannot access other student's sessions"));
    }
    let rows = sqlx::query(&format!("SELECT {SESSION_COLUMNS} FROM tracking_sessions WHERE student_id=$1 AND end_time IS NULL ORDER BY start_time DESC"))
        .bind(id).fetch_all(&state.db).await.map_err(db_error)?;
    Ok(Json(Value::Array(rows.iter().map(session_json).collect())))
}

pub(super) async fn bus_sessions(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin", "driver"])?;
    let rows = sqlx::query(&format!("SELECT {SESSION_COLUMNS} FROM tracking_sessions WHERE bus_id=$1 AND end_time IS NULL ORDER BY start_time DESC"))
        .bind(id).fetch_all(&state.db).await.map_err(db_error)?;
    Ok(Json(Value::Array(rows.iter().map(session_json).collect())))
}

fn location_json(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id":row.try_get::<i64,_>("id").unwrap_or_default(),
        "entity_id":row.try_get::<String,_>("entity_id").unwrap_or_default(),
        "entity_type":row.try_get::<String,_>("entity_type").unwrap_or_default(),
        "bus_number":row.try_get::<Option<String>,_>("bus_number").unwrap_or(None),
        "latitude":row.try_get::<f64,_>("latitude").unwrap_or_default(),
        "longitude":row.try_get::<f64,_>("longitude").unwrap_or_default(),
        "speed":row.try_get::<Option<f64>,_>("speed").unwrap_or(None).unwrap_or(0.0),
        "bearing":row.try_get::<Option<f64>,_>("bearing").unwrap_or(None).unwrap_or(0.0),
        "timestamp":row.try_get::<Option<String>,_>("timestamp").unwrap_or(None),
        "accuracy":row.try_get::<Option<f64>,_>("accuracy").unwrap_or(None).unwrap_or(0.0)
    })
}

pub(super) async fn latest_location(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = sqlx::query("SELECT id,entity_id,entity_type,latitude,longitude,speed,bearing,CAST(timestamp AS TEXT) AS timestamp,accuracy FROM live_locations WHERE entity_id=$1 ORDER BY timestamp DESC,id DESC LIMIT 1")
        .bind(id).fetch_optional(&state.db).await.map_err(db_error)?;
    Ok(Json(row.as_ref().map(location_json).unwrap_or(Value::Null)))
}

pub(super) async fn all_latest_locations(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let rows = sqlx::query("SELECT DISTINCT ON (entity_id) id,entity_id,entity_type,latitude,longitude,speed,bearing,CAST(timestamp AS TEXT) AS timestamp,accuracy FROM live_locations WHERE entity_type='bus' ORDER BY entity_id,timestamp DESC,id DESC")
        .fetch_all(&state.db).await.map_err(db_error)?;
    Ok(Json(Value::Array(rows.iter().map(location_json).collect())))
}

pub(super) async fn active_locations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let rows = if role(&user) == "student" {
        sqlx::query("SELECT DISTINCT ON (COALESCE(sb.bus_number,b.bus_number,l.entity_id),l.entity_type) l.id,l.entity_id,l.entity_type,l.latitude,l.longitude,l.speed,l.bearing,CAST(l.timestamp AS TEXT) AS timestamp,l.accuracy,COALESCE(sb.bus_number,b.bus_number,l.entity_id) AS bus_number FROM live_locations l LEFT JOIN buses b ON l.entity_type='bus' AND b.id::TEXT=l.entity_id LEFT JOIN buses sb ON l.entity_type='student' AND l.bus_id=sb.id WHERE l.timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes' AND ((l.entity_type='bus' AND b.location_sharing_active=TRUE AND EXISTS(SELECT 1 FROM pinned_buses p WHERE p.user_id=$1 AND (p.bus_id=b.id OR p.bus_number=b.bus_number))) OR (l.entity_type='student' AND sb.id IS NOT NULL AND EXISTS(SELECT 1 FROM pinned_buses p WHERE p.user_id=$1 AND (p.bus_id=sb.id OR p.bus_number=sb.bus_number)))) ORDER BY COALESCE(sb.bus_number,b.bus_number,l.entity_id),l.entity_type,l.timestamp DESC,l.id DESC")
            .bind(user["id"].as_str().unwrap_or_default())
            .fetch_all(&state.db)
            .await
            .map_err(db_error)?
    } else {
        sqlx::query("SELECT DISTINCT ON (COALESCE(sb.bus_number,b.bus_number,l.entity_id)) l.id,l.entity_id,l.entity_type,l.latitude,l.longitude,l.speed,l.bearing,CAST(l.timestamp AS TEXT) AS timestamp,l.accuracy,COALESCE(sb.bus_number,b.bus_number,l.entity_id) AS bus_number FROM live_locations l LEFT JOIN buses b ON l.entity_type='bus' AND b.id::TEXT=l.entity_id LEFT JOIN buses sb ON l.entity_type='student' AND l.bus_id=sb.id WHERE l.timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes' AND ((l.entity_type='bus' AND b.location_sharing_active=TRUE) OR (l.entity_type='student' AND sb.id IS NOT NULL)) ORDER BY COALESCE(sb.bus_number,b.bus_number,l.entity_id),l.timestamp DESC,l.id DESC")
            .fetch_all(&state.db)
            .await
            .map_err(db_error)?
    };
    Ok(Json(Value::Array(rows.iter().map(location_json).collect())))
}

pub(super) async fn location_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let _ = current_user(&headers, &state).await?;
    let rows = sqlx::query("SELECT id,entity_id,entity_type,latitude,longitude,speed,bearing,CAST(timestamp AS TEXT) AS timestamp,accuracy FROM live_locations WHERE entity_id=$1 ORDER BY timestamp DESC LIMIT 100")
        .bind(id).fetch_all(&state.db).await.map_err(db_error)?;
    Ok(Json(Value::Array(rows.iter().map(location_json).collect())))
}

pub(super) async fn bus_route(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let row = sqlx::query(
        "SELECT bus_id,total_distance_km,total_duration_minutes FROM bus_routes WHERE bus_id=$1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?;
    Ok(Json(row.map(|r| json!({"bus_id":r.try_get::<i64,_>("bus_id").unwrap_or(id),"total_distance_km":r.try_get::<f64,_>("total_distance_km").unwrap_or_default(),"total_duration_minutes":r.try_get::<i64,_>("total_duration_minutes").unwrap_or_default()})).unwrap_or(Value::Null)))
}

pub(super) async fn bus_stats(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin", "driver"])?;
    if role(&user) == "driver" && user["assigned_bus_id"].as_i64() != Some(id) {
        return Err(forbidden("Driver is not assigned to this bus"));
    }
    let row = sqlx::query("SELECT COUNT(*) AS total_active_students,COUNT(*) FILTER(WHERE status='tracking_to_boarding') AS tracking_to_boarding,COUNT(*) FILTER(WHERE status='at_boarding') AS at_boarding,COUNT(*) FILTER(WHERE status='tracking_to_college') AS tracking_to_college FROM tracking_sessions WHERE bus_id=$1 AND end_time IS NULL")
        .bind(id)
        .fetch_one(&state.db)
        .await
        .map_err(db_error)?;
    let boarding_points: i64 =
        sqlx::query("SELECT COUNT(*) AS count FROM bus_stops WHERE bus_id=$1")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .map_err(db_error)?
            .try_get("count")
            .map_err(internal)?;
    Ok(Json(json!({
        "total_active_students": row.try_get::<i64,_>("total_active_students").map_err(internal)?,
        "tracking_to_boarding": row.try_get::<i64,_>("tracking_to_boarding").map_err(internal)?,
        "at_boarding": row.try_get::<i64,_>("at_boarding").map_err(internal)?,
        "tracking_to_college": row.try_get::<i64,_>("tracking_to_college").map_err(internal)?,
        "boarding_points": boarding_points
    })))
}

pub(super) async fn stop_tracking(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["student"])?;
    let result = sqlx::query("UPDATE tracking_sessions SET status='completed',end_time=CURRENT_TIMESTAMP WHERE student_id=$1 AND end_time IS NULL")
        .bind(user["id"].as_str().unwrap_or_default())
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    Ok(Json(json!({
        "status": "ok",
        "completed_sessions": result.rows_affected()
    })))
}
