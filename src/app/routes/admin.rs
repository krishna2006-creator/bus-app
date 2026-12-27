use super::super::*;
use super::buses_stops::{bus_json, get_stop};
use super::tracking::all_latest_locations;

pub(super) async fn set_boarding_coords(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let lat = body
        .get("latitude")
        .and_then(Value::as_f64)
        .ok_or_else(|| bad_request("latitude is required"))?;
    let lng = body
        .get("longitude")
        .and_then(Value::as_f64)
        .ok_or_else(|| bad_request("longitude is required"))?;
    super::tracking_notify::validate_coordinates(lat, lng)?;
    sqlx::query("UPDATE users SET boarding_stop_id=NULL,custom_boarding_lat=$1,custom_boarding_lng=$2 WHERE id=$3")
        .bind(lat).bind(lng).bind(user["id"].as_str().unwrap_or_default()).execute(&state.db).await.map_err(db_error)?;
    Ok(Json(
        json!({"status":"success","latitude":lat,"longitude":lng}),
    ))
}
pub(super) async fn get_boarding_point(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let id = user.get("boarding_stop_id").and_then(Value::as_i64);
    if let Some(id) = id {
        return get_stop(State(state), Path(id)).await;
    }
    let row = sqlx::query("SELECT custom_boarding_lat,custom_boarding_lng FROM users WHERE id=$1")
        .bind(user["id"].as_str().unwrap_or_default())
        .fetch_one(&state.db)
        .await
        .map_err(db_error)?;
    let lat: Option<f64> = row.try_get("custom_boarding_lat").unwrap_or(None);
    let lng: Option<f64> = row.try_get("custom_boarding_lng").unwrap_or(None);
    Ok(Json(
        if let (Some(latitude), Some(longitude)) = (lat, lng) {
            json!({"id":-1,"name":"Custom Location","latitude":latitude,"longitude":longitude})
        } else {
            json!({"id":null,"name":null,"latitude":null,"longitude":null})
        },
    ))
}

pub(super) async fn sync_tracking(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["student"])?;
    let sessions = body
        .get("sessions")
        .and_then(Value::as_array)
        .ok_or_else(|| bad_request("sessions must be an array"))?;
    if sessions.len() > 1000 {
        return Err(bad_request(
            "At most 1000 sessions can be synchronized at once",
        ));
    }

    let mut transaction = state.db.begin().await.map_err(db_error)?;
    let mut synced = 0usize;
    for session in sessions {
        let id = session
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| bad_request("Each session must have an id"))?;
        let bus_id = session
            .get("bus_id")
            .and_then(|value| value.as_i64().or_else(|| value.as_str()?.parse().ok()))
            .ok_or_else(|| bad_request("Each session must have a valid bus_id"))?;
        let boarding_point_id = session.get("boarding_point_id").and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|id| id.parse().ok()))
        });
        let status = match session.get("status").and_then(Value::as_str) {
            Some("trackingToBoarding" | "tracking_to_boarding") => "tracking_to_boarding",
            Some("atBoarding" | "at_boarding") => "at_boarding",
            Some("trackingToCollege" | "tracking_to_college") => "tracking_to_college",
            Some("completed") => "completed",
            _ => return Err(bad_request("Each session must have a valid status")),
        };
        let start_time = parse_session_time(session.get("start_time"))?;
        let end_time = parse_session_time(session.get("end_time"))?;
        let distance_to_bus = session
            .get("distance_to_bus")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let distance_to_boarding = session
            .get("distance_to_boarding")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let total_distance = session
            .get("total_distance_to_college")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let eta_to_bus = session
            .get("estimated_minutes_to_bus")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let eta_to_college = session
            .get("estimated_minutes_to_college")
            .and_then(Value::as_i64)
            .unwrap_or(0);

        let result = sqlx::query("INSERT INTO tracking_sessions(id,student_id,bus_id,boarding_point_id,start_time,end_time,status,distance_to_bus,distance_to_boarding,total_distance_to_college,estimated_minutes_to_bus,estimated_minutes_to_college) VALUES($1,$2,$3,$4,COALESCE($5,CURRENT_TIMESTAMP),$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(id) DO UPDATE SET bus_id=EXCLUDED.bus_id,boarding_point_id=EXCLUDED.boarding_point_id,end_time=EXCLUDED.end_time,status=EXCLUDED.status,distance_to_bus=EXCLUDED.distance_to_bus,distance_to_boarding=EXCLUDED.distance_to_boarding,total_distance_to_college=EXCLUDED.total_distance_to_college,estimated_minutes_to_bus=EXCLUDED.estimated_minutes_to_bus,estimated_minutes_to_college=EXCLUDED.estimated_minutes_to_college WHERE tracking_sessions.student_id=EXCLUDED.student_id RETURNING id")
            .bind(id)
            .bind(user["id"].as_str().unwrap_or_default())
            .bind(bus_id)
            .bind(boarding_point_id)
            .bind(start_time)
            .bind(end_time)
            .bind(status)
            .bind(distance_to_bus)
            .bind(distance_to_boarding)
            .bind(total_distance)
            .bind(eta_to_bus)
            .bind(eta_to_college)
            .execute(&mut *transaction)
            .await
            .map_err(db_error)?;
        if result.rows_affected() == 0 {
            return Err(forbidden(
                "Cannot synchronize another student's tracking session",
            ));
        }
        synced += 1;
    }
    transaction.commit().await.map_err(db_error)?;
    Ok(Json(json!({
        "status": "ok",
        "message": "Tracking data synchronized",
        "synced_sessions": synced
    })))
}

fn parse_session_time(value: Option<&Value>) -> ApiResult<Option<chrono::NaiveDateTime>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let timestamp = value
        .as_str()
        .ok_or_else(|| bad_request("Session timestamps must be ISO 8601 strings"))?;
    let parsed = chrono::DateTime::parse_from_rfc3339(timestamp)
        .map_err(|_| bad_request("Session timestamps must be valid ISO 8601 values"))?;
    Ok(Some(parsed.naive_utc()))
}

pub(super) async fn admin_buses(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin"])?;
    let rows = sqlx::query("SELECT b.id,b.driver_id,b.location_sharing_active,u.full_name,l.latitude,l.longitude,l.speed,l.bearing,CAST(l.timestamp AS TEXT) AS timestamp FROM buses b LEFT JOIN users u ON u.id=b.driver_id LEFT JOIN LATERAL (SELECT latitude,longitude,speed,bearing,timestamp FROM live_locations WHERE entity_type='bus' AND entity_id=b.id::TEXT AND timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes' ORDER BY timestamp DESC,id DESC LIMIT 1) l ON b.location_sharing_active=TRUE ORDER BY b.id")
        .fetch_all(&state.db)
        .await
        .map_err(db_error)?;
    let mut buses = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i64 = row.try_get("id").map_err(internal)?;
        let mut bus = bus_json(id, &state).await?;
        let live_location = match (
            row.try_get::<Option<f64>, _>("latitude")
                .map_err(internal)?,
            row.try_get::<Option<f64>, _>("longitude")
                .map_err(internal)?,
        ) {
            (Some(latitude), Some(longitude)) => json!({
                "latitude": latitude,
                "longitude": longitude,
                "speed": row.try_get::<Option<f64>,_>("speed").map_err(internal)?.unwrap_or(0.0),
                "direction": row.try_get::<Option<f64>,_>("bearing").map_err(internal)?.unwrap_or(0.0),
                "timestamp": row.try_get::<Option<String>,_>("timestamp").map_err(internal)?
            }),
            _ => Value::Null,
        };
        let active_users: i64 = sqlx::query(
            "SELECT COUNT(*) AS count FROM tracking_sessions WHERE bus_id=$1 AND end_time IS NULL",
        )
        .bind(id)
        .fetch_one(&state.db)
        .await
        .map_err(db_error)?
        .try_get("count")
        .map_err(internal)?;
        if let Some(fields) = bus.as_object_mut() {
            fields.insert(
                "driver_name".into(),
                json!(row
                    .try_get::<Option<String>, _>("full_name")
                    .map_err(internal)?),
            );
            fields.insert("live_location".into(), live_location);
            fields.insert("active_users".into(), json!(active_users));
            fields.insert(
                "location_sharing_active".into(),
                json!(row
                    .try_get::<Option<bool>, _>("location_sharing_active")
                    .map_err(internal)?
                    .unwrap_or(false)),
            );
        }
        buses.push(bus);
    }
    Ok(Json(Value::Array(buses)))
}
pub(super) async fn admin_locations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin", "staff"])?;
    all_latest_locations(State(state)).await
}
pub(super) async fn admin_stats(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin"])?;
    let row = sqlx::query("SELECT (SELECT COUNT(*) FROM buses) AS total_buses,(SELECT COUNT(DISTINCT b.id) FROM buses b WHERE EXISTS(SELECT 1 FROM live_locations l WHERE l.timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes' AND ((l.entity_type='bus' AND l.entity_id=b.id::TEXT AND b.location_sharing_active=TRUE) OR (l.entity_type='student' AND l.bus_id=b.id)))) AS active_buses,(SELECT COUNT(DISTINCT b.id) FROM buses b WHERE EXISTS(SELECT 1 FROM live_locations l WHERE l.timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes' AND ((l.entity_type='bus' AND l.entity_id=b.id::TEXT AND b.location_sharing_active=TRUE) OR (l.entity_type='student' AND l.bus_id=b.id)))) AS active_trips,(SELECT COUNT(*) FROM users) AS total_users,(SELECT COUNT(*) FROM users WHERE LOWER(role)='student') AS total_students,(SELECT COUNT(*) FROM users WHERE LOWER(role)='driver') AS total_drivers,(SELECT COUNT(*) FROM users WHERE LOWER(role)='staff') AS total_staff,(SELECT COUNT(*) FROM tracking_sessions WHERE end_time IS NULL) AS active_tracking_sessions,(SELECT COUNT(*) FROM requests WHERE status='pending') AS pending_requests")
        .fetch_one(&state.db)
        .await
        .map_err(db_error)?;
    Ok(Json(json!({
        "total_buses": row.try_get::<i64,_>("total_buses").map_err(internal)?,
        "active_buses": row.try_get::<i64,_>("active_buses").map_err(internal)?,
        "active_trips": row.try_get::<i64,_>("active_trips").map_err(internal)?,
        "total_users": row.try_get::<i64,_>("total_users").map_err(internal)?,
        "total_students": row.try_get::<i64,_>("total_students").map_err(internal)?,
        "total_drivers": row.try_get::<i64,_>("total_drivers").map_err(internal)?,
        "total_staff": row.try_get::<i64,_>("total_staff").map_err(internal)?,
        "active_tracking_sessions": row.try_get::<i64,_>("active_tracking_sessions").map_err(internal)?,
        "pending_requests": row.try_get::<i64,_>("pending_requests").map_err(internal)?
    })))
}
pub(super) async fn delete_announcement(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin"])?;
    let result = sqlx::query("DELETE FROM announcements WHERE id=$1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(not_found("Announcement not found"));
    }
    Ok(Json(json!({"message":"Announcement deleted successfully"})))
}
