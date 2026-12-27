use super::super::*;

pub(super) async fn bus_json(id: i64, state: &AppState) -> ApiResult<Value> {
    let row = sqlx::query("SELECT id,bus_number,route_name,capacity,driver_id,driver_name,status,driver_phone FROM buses WHERE id=$1")
        .bind(id).fetch_optional(&state.db).await.map_err(db_error)?
        .ok_or_else(|| not_found("Bus not found"))?;
    let stops = sqlx::query("SELECT id,bus_id,stop_name,latitude,longitude,stop_order,scheduled_time FROM bus_stops WHERE bus_id=$1 ORDER BY stop_order,id")
        .bind(id).fetch_all(&state.db).await.map_err(db_error)?;
    Ok(json!({
        "id": row.try_get::<i64,_>("id").unwrap_or(id),
        "bus_number": row.try_get::<Option<String>,_>("bus_number").unwrap_or(None),
        "route_name": row.try_get::<Option<String>,_>("route_name").unwrap_or(None),
        "capacity": row.try_get::<Option<i64>,_>("capacity").unwrap_or(None),
        "driver_id": row.try_get::<Option<String>,_>("driver_id").unwrap_or(None),
        "driver_name": row.try_get::<Option<String>,_>("driver_name").unwrap_or(None),
        "status": row.try_get::<Option<String>,_>("status").unwrap_or_else(|_| Some("active".into())),
        "driver_phone": row.try_get::<Option<String>,_>("driver_phone").unwrap_or(None),
        "stops": stops.iter().map(|s| json!({
            "id": s.try_get::<i64,_>("id").unwrap_or_default(),
            "bus_id": s.try_get::<i64,_>("bus_id").unwrap_or(id),
            "stop_name": s.try_get::<Option<String>,_>("stop_name").unwrap_or(None),
            "latitude": s.try_get::<Option<f64>,_>("latitude").unwrap_or(None),
            "longitude": s.try_get::<Option<f64>,_>("longitude").unwrap_or(None),
            "stop_order": s.try_get::<Option<i64>,_>("stop_order").unwrap_or(None),
            "scheduled_time": s.try_get::<Option<String>,_>("scheduled_time").unwrap_or(None)
        })).collect::<Vec<_>>()
    }))
}

pub(super) async fn list_buses(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let skip = query
        .get("skip")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0)
        .max(0);
    let limit = query
        .get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(100)
        .clamp(1, 500);
    let rows = sqlx::query("SELECT id FROM buses ORDER BY id LIMIT $1 OFFSET $2")
        .bind(limit)
        .bind(skip)
        .fetch_all(&state.db)
        .await
        .map_err(db_error)?;
    let mut buses = Vec::new();
    for row in rows {
        buses.push(bus_json(row.try_get("id").map_err(internal)?, &state).await?);
    }
    Ok(Json(Value::Array(buses)))
}

#[derive(Deserialize)]
struct StopInput {
    stop_name: String,
    #[serde(default)]
    latitude: Option<f64>,
    #[serde(default)]
    longitude: Option<f64>,
    stop_order: i64,
    #[serde(default)]
    scheduled_time: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct BusInput {
    bus_number: String,
    route_name: String,
    #[serde(default)]
    capacity: Option<i64>,
    driver_id: Option<String>,
    #[serde(default)]
    driver_name: Option<String>,
    #[serde(default = "active_status")]
    status: String,
    driver_phone: Option<String>,
    #[serde(default)]
    stops: Vec<StopInput>,
}
pub(super) fn active_status() -> String {
    "active".into()
}

pub(super) async fn create_bus(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<BusInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin", "staff"])?;
    validate_bus_input(&body)?;
    let mut transaction = state.db.begin().await.map_err(db_error)?;
    let row = sqlx::query("INSERT INTO buses (bus_number,route_name,capacity,driver_id,driver_name,status,driver_phone) VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING id")
        .bind(&body.bus_number).bind(&body.route_name).bind(body.capacity).bind(&body.driver_id).bind(&body.driver_name).bind(&body.status).bind(&body.driver_phone)
        .fetch_one(&mut *transaction).await.map_err(db_error)?;
    let id: i64 = row.try_get("id").map_err(internal)?;
    for stop in body.stops {
        sqlx::query("INSERT INTO bus_stops (bus_id,stop_name,latitude,longitude,stop_order,scheduled_time) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(id).bind(stop.stop_name).bind(stop.latitude).bind(stop.longitude).bind(stop.stop_order).bind(stop.scheduled_time)
            .execute(&mut *transaction).await.map_err(db_error)?;
    }
    transaction.commit().await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(bus_json(id, &state).await?)))
}

fn validate_bus_input(body: &BusInput) -> ApiResult<()> {
    if body.bus_number.trim().is_empty()
        || body.route_name.trim().is_empty()
        || body.capacity.is_some_and(|capacity| capacity <= 0)
    {
        return Err(bad_request(
            "bus_number and route_name are required and capacity must be positive when provided",
        ));
    }
    for stop in &body.stops {
        let coordinates_valid = match (stop.latitude, stop.longitude) {
            (Some(latitude), Some(longitude)) => {
                latitude.is_finite()
                    && longitude.is_finite()
                    && (-90.0..=90.0).contains(&latitude)
                    && (-180.0..=180.0).contains(&longitude)
            }
            (None, None) => true,
            _ => false,
        };
        if stop.stop_name.trim().is_empty() || !coordinates_valid || stop.stop_order < 0 {
            return Err(bad_request("Bus stop details are invalid"));
        }
    }
    Ok(())
}

pub(super) async fn get_bus(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<Value>> {
    let id = if let Ok(id) = key.parse::<i64>() {
        sqlx::query("SELECT id FROM buses WHERE id=$1")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .map_err(db_error)?
            .map(|r| r.try_get::<i64, _>("id").unwrap_or(id))
    } else {
        sqlx::query("SELECT id FROM buses WHERE bus_number=$1")
            .bind(&key)
            .fetch_optional(&state.db)
            .await
            .map_err(db_error)?
            .and_then(|r| r.try_get::<i64, _>("id").ok())
    }
    .ok_or_else(|| not_found("Bus not found"))?;
    Ok(Json(bus_json(id, &state).await?))
}

pub(super) async fn update_bus(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<BusInput>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin", "staff"])?;
    validate_bus_input(&body)?;
    let mut transaction = state.db.begin().await.map_err(db_error)?;
    let result = sqlx::query("UPDATE buses SET bus_number=$1,route_name=$2,capacity=$3,driver_id=$4,driver_name=$5,status=$6,driver_phone=$7 WHERE id=$8")
        .bind(&body.bus_number).bind(&body.route_name).bind(body.capacity).bind(&body.driver_id).bind(&body.driver_name).bind(&body.status).bind(&body.driver_phone).bind(id)
        .execute(&mut *transaction).await.map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(not_found("Bus not found"));
    }
    sqlx::query("DELETE FROM bus_stops WHERE bus_id=$1")
        .bind(id)
        .execute(&mut *transaction)
        .await
        .map_err(db_error)?;
    for stop in body.stops {
        sqlx::query("INSERT INTO bus_stops (bus_id,stop_name,latitude,longitude,stop_order,scheduled_time) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(id).bind(stop.stop_name).bind(stop.latitude).bind(stop.longitude).bind(stop.stop_order).bind(stop.scheduled_time)
            .execute(&mut *transaction).await.map_err(db_error)?;
    }
    transaction.commit().await.map_err(db_error)?;
    Ok(Json(bus_json(id, &state).await?))
}

pub(super) async fn remove_bus(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin", "staff"])?;
    let result = sqlx::query("DELETE FROM buses WHERE id=$1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(not_found("Bus not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn pin(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    method: axum::http::Method,
) -> ApiResult<Response> {
    let user = current_user(&headers, &state).await?;
    let user_id = user["id"].as_str().ok_or_else(unauthorized)?;
    let bus = sqlx::query("SELECT bus_number FROM buses WHERE id=$1")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Bus not found"))?;
    if method == axum::http::Method::GET {
        let row = sqlx::query("SELECT id,user_id,bus_id,boarding_stop_id FROM pinned_buses WHERE user_id=$1 AND bus_id=$2")
            .bind(user_id).bind(id).fetch_optional(&state.db).await.map_err(db_error)?;
        return match row {
            Some(r) => Ok(Json(json!({"id": r.try_get::<i64,_>("id").unwrap_or_default(), "user_id": user_id, "bus_id": id, "boarding_stop_id": r.try_get::<Option<i64>,_>("boarding_stop_id").unwrap_or(None)})).into_response()),
            None => Ok((StatusCode::NOT_FOUND, Json(json!({"detail":"Bus not pinned"}))).into_response())
        };
    }
    sqlx::query("INSERT INTO pinned_buses (user_id,bus_id,bus_number) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING")
        .bind(user_id).bind(id).bind(bus.try_get::<Option<String>,_>("bus_number").unwrap_or(None))
        .execute(&state.db).await.map_err(db_error)?;
    let row =
        sqlx::query("SELECT id,boarding_stop_id FROM pinned_buses WHERE user_id=$1 AND bus_id=$2")
            .bind(user_id)
            .bind(id)
            .fetch_one(&state.db)
            .await
            .map_err(db_error)?;
    Ok(Json(json!({"id": row.try_get::<i64,_>("id").unwrap_or_default(), "user_id": user_id, "bus_id": id, "boarding_stop_id": row.try_get::<Option<i64>,_>("boarding_stop_id").unwrap_or(None)})).into_response())
}

pub(super) async fn get_pin(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    pin(State(state), Path(id), headers, axum::http::Method::GET).await
}

pub(super) async fn unpin(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let result = sqlx::query("DELETE FROM pinned_buses WHERE user_id=$1 AND bus_id=$2")
        .bind(user["id"].as_str().unwrap_or_default())
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(not_found("Bus not pinned"));
    }
    Ok(Json(
        json!({"status":"success","message":"Bus unpinned successfully"}),
    ))
}

pub(super) async fn pin_bus_number(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let user_id = user["id"].as_str().ok_or_else(unauthorized)?;
    let number = body
        .get("bus_number")
        .and_then(Value::as_str)
        .ok_or_else(|| bad_request("bus_number is required"))?;
    let bus = sqlx::query("SELECT id FROM buses WHERE bus_number=$1")
        .bind(number)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    let bus_id: Option<i64> = bus.and_then(|r| r.try_get("id").ok());
    let exists = sqlx::query("SELECT id FROM pinned_buses WHERE user_id=$1 AND bus_number=$2")
        .bind(user_id)
        .bind(number)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    if exists.is_some() {
        return Ok(Json(json!({"status":"already_pinned","bus_number":number})));
    }
    sqlx::query("INSERT INTO pinned_buses (user_id,bus_id,bus_number) VALUES ($1,$2,$3)")
        .bind(user_id)
        .bind(bus_id)
        .bind(number)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    Ok(Json(
        json!({"status":"pinned","bus_number":number,"bus_id":bus_id}),
    ))
}
pub(super) async fn unpin_bus_number(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let user_id = user["id"].as_str().ok_or_else(unauthorized)?;
    let number = body
        .get("bus_number")
        .and_then(Value::as_str)
        .ok_or_else(|| bad_request("bus_number is required"))?;
    let result = sqlx::query("DELETE FROM pinned_buses WHERE user_id=$1 AND bus_number=$2")
        .bind(user_id)
        .bind(number)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    Ok(Json(
        json!({"status":if result.rows_affected()>0 {"unpinned"} else {"not_pinned"},"bus_number":number}),
    ))
}
pub(super) async fn pinned_buses(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let user_id = user["id"].as_str().ok_or_else(unauthorized)?;
    let rows = sqlx::query(
        "SELECT DISTINCT b.id FROM buses b JOIN pinned_buses p ON p.bus_id=b.id WHERE p.user_id=$1",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(db_error)?;
    let mut result = Vec::new();
    for row in rows {
        result.push(bus_json(row.try_get("id").map_err(internal)?, &state).await?);
    }
    Ok(Json(Value::Array(result)))
}

pub(super) async fn bus_location(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let row = sqlx::query("SELECT l.id,l.entity_id,l.entity_type,l.latitude,l.longitude,l.speed,l.bearing,CAST(l.timestamp AS TEXT) AS timestamp FROM live_locations l WHERE l.entity_type='bus' AND l.entity_id=$1 AND EXISTS(SELECT 1 FROM buses b WHERE b.id=$2 AND b.location_sharing_active=TRUE) UNION ALL SELECT l.id,l.entity_id,l.entity_type,l.latitude,l.longitude,l.speed,l.bearing,CAST(l.timestamp AS TEXT) AS timestamp FROM live_locations l WHERE l.entity_type='student' AND l.bus_id=$2 AND l.timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes' ORDER BY timestamp DESC,id DESC LIMIT 1")
        .bind(id.to_string()).bind(id).fetch_optional(&state.db).await.map_err(db_error)?;
    Ok(Json(row.map(|r| json!({"id":r.try_get::<i64,_>("id").unwrap_or_default(),"bus_id":id,"user_id":r.try_get::<String,_>("entity_id").unwrap_or_default(),"entity_type":r.try_get::<String,_>("entity_type").unwrap_or_default(),"latitude":r.try_get::<f64,_>("latitude").unwrap_or_default(),"longitude":r.try_get::<f64,_>("longitude").unwrap_or_default(),"speed":r.try_get::<f64,_>("speed").unwrap_or_default(),"direction":r.try_get::<f64,_>("bearing").unwrap_or_default(),"source_type":"live","timestamp":r.try_get::<String,_>("timestamp").unwrap_or_default()})).unwrap_or(Value::Null)))
}

pub(super) async fn start_tracking(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    if role(&user) != "driver" || user["assigned_bus_id"].as_i64() != Some(id) {
        return Err(forbidden("Not authorized to start tracking this bus"));
    }
    let bus = sqlx::query("SELECT bus_number FROM buses WHERE id=$1")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Bus not found"))?;
    let bus_number: String = bus
        .try_get::<Option<String>, _>("bus_number")
        .map_err(internal)?
        .unwrap_or_else(|| id.to_string());
    super::notifications::notify_role(
        &state,
        "all",
        user.get("id").and_then(Value::as_str),
        "Bus Service Started",
        &format!("Bus {bus_number} has started sharing its live location."),
        "BUS_STARTED",
        json!({
            "bus_id": id,
            "notificationType": "location_updated",
            "targetScreen": "/student/dashboard",
            "entityId": id.to_string()
        }),
    )
    .await;
    Ok(Json(
        json!({"message":format!("Bus {id} tracking started and notifications sent.")}),
    ))
}

pub(super) async fn student_me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    if role(&user) != "student" {
        return Err(forbidden("Not a student user"));
    }
    Ok(Json(user))
}

pub(super) async fn student_stop(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let stop_id = user.get("boarding_stop_id").and_then(Value::as_i64);
    if let Some(id) = stop_id {
        let row = sqlx::query(
            "SELECT id,bus_id,stop_name,latitude,longitude,stop_order FROM bus_stops WHERE id=$1",
        )
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
        return Ok(Json(row.map(|r| json!({"id":r.try_get::<i64,_>("id").unwrap_or(id),"name":r.try_get::<Option<String>,_>("stop_name").unwrap_or(None),"stop_name":r.try_get::<Option<String>,_>("stop_name").unwrap_or(None),"latitude":r.try_get::<Option<f64>,_>("latitude").unwrap_or(None),"longitude":r.try_get::<Option<f64>,_>("longitude").unwrap_or(None)})).unwrap_or(Value::Null)));
    }
    Ok(Json(Value::Null))
}

pub(super) async fn set_student_stop(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    if role(&user) != "student" {
        return Err(forbidden("Not a student user"));
    }
    if id <= 0
        || sqlx::query("SELECT id FROM bus_stops WHERE id=$1")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .map_err(db_error)?
            .is_none()
    {
        return Err(not_found("User or stop not found"));
    }
    sqlx::query("UPDATE users SET boarding_stop_id=$1,custom_boarding_lat=NULL,custom_boarding_lng=NULL WHERE id=$2")
        .bind(id).bind(user["id"].as_str().unwrap_or_default()).execute(&state.db).await.map_err(db_error)?;
    Ok(Json(current_user(&headers, &state).await?))
}

pub(super) async fn set_student_stop_query(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let id = query
        .get("stop_id")
        .and_then(|v| v.parse::<i64>().ok())
        .ok_or_else(|| bad_request("stop_id is required"))?;
    set_student_stop(State(state), Path(id), headers).await
}

pub(super) async fn stops(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let rows = sqlx::query("SELECT id,stop_name,latitude,longitude FROM bus_stops ORDER BY id")
        .fetch_all(&state.db)
        .await
        .map_err(db_error)?;
    Ok(Json(Value::Array(
        rows.iter()
            .map(|r| {
                json!({
                    "id":r.try_get::<i64,_>("id").unwrap_or_default(),
                    "name":r.try_get::<Option<String>,_>("stop_name").unwrap_or(None),
                    "stop_name":r.try_get::<Option<String>,_>("stop_name").unwrap_or(None),
                    "latitude":r.try_get::<Option<f64>,_>("latitude").unwrap_or(None),
                    "longitude":r.try_get::<Option<f64>,_>("longitude").unwrap_or(None)
                })
            })
            .collect(),
    )))
}
pub(super) async fn search_stops(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let term = query.get("query").cloned().unwrap_or_default();
    let rows = sqlx::query("SELECT id,stop_name,latitude,longitude FROM bus_stops WHERE LOWER(stop_name) LIKE LOWER($1) ORDER BY id")
        .bind(format!("%{term}%")).fetch_all(&state.db).await.map_err(db_error)?;
    Ok(Json(Value::Array(rows.iter().map(|r|json!({"id":r.try_get::<i64,_>("id").unwrap_or_default(),"name":r.try_get::<Option<String>,_>("stop_name").unwrap_or(None),"stop_name":r.try_get::<Option<String>,_>("stop_name").unwrap_or(None),"latitude":r.try_get::<Option<f64>,_>("latitude").unwrap_or(None),"longitude":r.try_get::<Option<f64>,_>("longitude").unwrap_or(None)})).collect())))
}
pub(super) async fn get_stop(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let rows = sqlx::query("SELECT id,stop_name,latitude,longitude FROM bus_stops WHERE id=$1")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Stop not found"))?;
    Ok(Json(
        json!({"id":rows.try_get::<i64,_>("id").unwrap_or(id),"name":rows.try_get::<Option<String>,_>("stop_name").unwrap_or(None),"stop_name":rows.try_get::<Option<String>,_>("stop_name").unwrap_or(None),"latitude":rows.try_get::<Option<f64>,_>("latitude").unwrap_or(None),"longitude":rows.try_get::<Option<f64>,_>("longitude").unwrap_or(None)}),
    ))
}
