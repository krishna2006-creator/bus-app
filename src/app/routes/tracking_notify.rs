use super::super::*;

pub(super) const STUDENT_LOCATION_UPSERT: &str = "INSERT INTO live_locations(entity_id,entity_type,bus_id,latitude,longitude,speed,bearing,accuracy) VALUES($1,'student',$2,$3,$4,$5,$6,$7) ON CONFLICT (entity_id) WHERE entity_type='student' DO UPDATE SET bus_id=COALESCE(EXCLUDED.bus_id,live_locations.bus_id),latitude=EXCLUDED.latitude,longitude=EXCLUDED.longitude,speed=EXCLUDED.speed,bearing=EXCLUDED.bearing,accuracy=EXCLUDED.accuracy,timestamp=CURRENT_TIMESTAMP";

#[derive(Deserialize)]
pub(super) struct NotifyBody {
    token: String,
    title: String,
    body: String,
    data: Option<HashMap<String, String>>,
    priority: Option<String>,
    sound: Option<String>,
}

pub(super) async fn send_notification(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<NotifyBody>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin"])?;
    if payload.title.trim().is_empty()
        || payload.title.len() > 200
        || payload.body.trim().is_empty()
        || payload.body.len() > 2000
    {
        return Err(bad_request("title/body length is invalid"));
    }
    let sender_id = user["id"].as_str().unwrap_or_default();
    let sender_device: bool = sqlx::query(
        "SELECT EXISTS(SELECT 1 FROM device_tokens WHERE token=$1 AND user_id=$2) AS sender_device",
    )
    .bind(&payload.token)
    .bind(sender_id)
    .fetch_one(&state.db)
    .await
    .map_err(db_error)?
    .try_get("sender_device")
    .map_err(internal)?;
    if sender_device {
        return Err(forbidden(
            "Cannot send a notification to the sender's own device",
        ));
    }
    let sound = payload.sound.as_deref().unwrap_or("default");
    let priority = payload.priority.as_deref().unwrap_or("high");
    let data = payload.data.unwrap_or_default();
    match super::super::firebase::send(
        &payload.token,
        &payload.title,
        &payload.body,
        &data,
        priority,
        sound,
    )
    .await
    {
        Ok(message_id) => Ok(Json(json!({
            "success": true,
            "message_id": message_id,
            "error": null
        }))),
        Err(error) => {
            tracing::error!("Firebase notification failed: {error}");
            Err(ApiError(
                StatusCode::BAD_GATEWAY,
                "Firebase notification delivery failed".to_owned(),
            ))
        }
    }
}

pub(super) async fn record_location(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let user = current_user(&headers, &state).await?;
    let entity_key = body
        .get("entity_id")
        .and_then(Value::as_str)
        .ok_or_else(|| bad_request("entity_id is required"))?
        .to_owned();
    let entity_type = body
        .get("entity_type")
        .and_then(Value::as_str)
        .ok_or_else(|| bad_request("entity_type is required"))?;
    let entity_id = if entity_type == "bus" {
        let bus_id = resolve_bus_id(&state, &entity_key).await?;
        bus_id.to_string()
    } else {
        entity_key
    };
    match entity_type {
        "bus" => {
            if role(&user) == "driver"
                && user["assigned_bus_id"]
                    .as_i64()
                    .map(|v| v.to_string())
                    .as_deref()
                    != Some(entity_id.as_str())
            {
                return Err(forbidden("Driver is not assigned to this bus"));
            }
            require_role(&user, &["admin", "driver"])?;
        }
        "student" => {
            if entity_id != user["id"].as_str().unwrap_or_default() {
                return Err(forbidden("Cannot update another student's location"));
            }
            require_role(&user, &["student"])?;
        }
        _ => return Err(bad_request("entity_type must be bus or student")),
    }
    let latitude = body
        .get("latitude")
        .and_then(Value::as_f64)
        .ok_or_else(|| bad_request("latitude is required"))?;
    let longitude = body
        .get("longitude")
        .and_then(Value::as_f64)
        .ok_or_else(|| bad_request("longitude is required"))?;
    validate_coordinates(latitude, longitude)?;
    let speed = body.get("speed").and_then(Value::as_f64).unwrap_or(0.0);
    let bearing = body.get("bearing").and_then(Value::as_f64).unwrap_or(0.0);
    let accuracy = body.get("accuracy").and_then(Value::as_f64).unwrap_or(0.0);
    let student_bus_id = body
        .get("bus_id")
        .and_then(|value| value.as_i64().or_else(|| value.as_str()?.parse().ok()));
    if let Some(bus_id) = student_bus_id {
        ensure_can_share_bus(&state, &user, bus_id).await?;
    }
    if !speed.is_finite() || !bearing.is_finite() || !accuracy.is_finite() {
        return Err(bad_request(
            "speed, bearing, and accuracy must be finite numbers",
        ));
    }
    let row = if entity_type == "student" {
        sqlx::query(&format!("{STUDENT_LOCATION_UPSERT} RETURNING id"))
            .bind(&entity_id)
            .bind(student_bus_id)
            .bind(latitude)
            .bind(longitude)
            .bind(speed)
            .bind(bearing)
            .bind(accuracy)
            .fetch_one(&state.db)
            .await
            .map_err(db_error)?
    } else {
        sqlx::query("INSERT INTO live_locations(entity_id,entity_type,latitude,longitude,speed,bearing,accuracy) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id")
            .bind(&entity_id)
            .bind(entity_type)
            .bind(latitude)
            .bind(longitude)
            .bind(speed)
            .bind(bearing)
            .bind(accuracy)
            .fetch_one(&state.db)
            .await
            .map_err(db_error)?
    };
    if entity_type == "bus" {
        let bus_id = entity_id
            .parse::<i64>()
            .map_err(|_| internal("resolved bus id is invalid"))?;
        super::notifications::notify_students_near_boarding_stop(
            &state, bus_id, latitude, longitude,
        )
        .await
        .map_err(db_error)?;
    }
    let now = Utc::now().to_rfc3339();
    let response = json!({"id":row.try_get::<i64,_>("id").unwrap_or_default(),"entity_id":entity_id,"entity_type":entity_type,"bus_id":if entity_type=="bus" {entity_id.parse::<i64>().ok()} else {student_bus_id},"latitude":latitude,"longitude":longitude,"speed":speed,"bearing":bearing,"timestamp":now,"accuracy":accuracy});
    let event = json!({"type":"location_update","payload":response});
    let _ = state.events.send(event);
    Ok((StatusCode::CREATED, Json(response)))
}

pub(super) async fn public_location(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let bus_key = body
        .get("bus_id")
        .and_then(|value| {
            value
                .as_i64()
                .map(|id| id.to_string())
                .or_else(|| value.as_str().map(str::to_owned))
        })
        .ok_or_else(|| bad_request("bus_id is required"))?;
    let bus_id = resolve_bus_id(&state, &bus_key).await?;
    let bus = sqlx::query("SELECT bus_number FROM buses WHERE id=$1")
        .bind(bus_id)
        .fetch_one(&state.db)
        .await
        .map_err(db_error)?;
    let bus_number = bus
        .try_get::<Option<String>, _>("bus_number")
        .map_err(internal)?
        .unwrap_or_else(|| bus_id.to_string());
    let latitude = body
        .get("latitude")
        .and_then(Value::as_f64)
        .ok_or_else(|| bad_request("latitude is required"))?;
    let longitude = body
        .get("longitude")
        .and_then(Value::as_f64)
        .ok_or_else(|| bad_request("longitude is required"))?;
    let speed = body.get("speed").and_then(Value::as_f64).unwrap_or(0.0);
    ensure_can_share_bus(&state, &user, bus_id).await?;
    validate_coordinates(latitude, longitude)?;
    let is_driver = role(&user) == "driver" || role(&user) == "admin";
    let entity_id = if is_driver {
        bus_id.to_string()
    } else {
        user["id"].as_str().unwrap_or_default().to_owned()
    };
    let entity_type = if is_driver { "bus" } else { "student" };
    let mut student_share_started = false;
    if is_driver {
        sqlx::query("INSERT INTO live_locations(entity_id,entity_type,latitude,longitude,speed,bearing,accuracy) VALUES($1,'bus',$2,$3,$4,0,0)")
            .bind(&entity_id)
            .bind(latitude)
            .bind(longitude)
            .bind(speed)
            .execute(&state.db)
            .await
            .map_err(db_error)?;
    } else {
        let mut transaction = state.db.begin().await.map_err(db_error)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::BIGINT)")
            .bind(&entity_id)
            .execute(&mut *transaction)
            .await
            .map_err(db_error)?;
        let recently_shared: bool = sqlx::query(
            "SELECT EXISTS(SELECT 1 FROM live_locations WHERE entity_id=$1 AND entity_type='student' AND bus_id=$2 AND timestamp >= CURRENT_TIMESTAMP - INTERVAL '2 minutes') AS recently_shared",
        )
        .bind(&entity_id)
        .bind(bus_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(db_error)?
        .try_get("recently_shared")
        .map_err(internal)?;
        sqlx::query(STUDENT_LOCATION_UPSERT)
            .bind(&entity_id)
            .bind(bus_id)
            .bind(latitude)
            .bind(longitude)
            .bind(speed)
            .bind(0.0)
            .bind(0.0)
            .execute(&mut *transaction)
            .await
            .map_err(db_error)?;
        transaction.commit().await.map_err(db_error)?;
        student_share_started = !recently_shared;
    }
    let now = Utc::now().to_rfc3339();
    if is_driver {
        sqlx::query("UPDATE buses SET is_active=TRUE,location_sharing_active=TRUE WHERE id=$1")
            .bind(bus_id)
            .execute(&state.db)
            .await
            .map_err(db_error)?;
        super::notifications::notify_students_near_boarding_stop(
            &state, bus_id, latitude, longitude,
        )
        .await
        .map_err(db_error)?;
    }
    let payload = json!({"bus_id":bus_id,"bus_number":bus_number,"entity_id":entity_id,"entity_type":entity_type,"user_id":user["id"],"user_name":user["full_name"],"user_role":role(&user),"latitude":latitude,"longitude":longitude,"speed":speed,"timestamp":now});
    let _ = state
        .events
        .send(json!({"type":"location_update","payload":payload}));
    if student_share_started {
        let student_name = user["full_name"].as_str().unwrap_or("A student");
        let notification_data = json!({
            "bus_id": bus_id,
            "notificationType": "location_shared",
            "targetScreen": "/admin/live-tracking",
            "entityId": bus_id.to_string()
        });
        for target_role in ["admin", "staff"] {
            super::notifications::notify_role(
                &state,
                target_role,
                Some(&entity_id),
                "Student Location Shared",
                &format!("{student_name} started sharing location for Bus {bus_number}."),
                "location_shared",
                notification_data.clone(),
            )
            .await;
        }
        super::notifications::notify_pinned_students_except(
            &state,
            bus_id,
            &entity_id,
            "Student Location Shared",
            &format!("{student_name} started sharing location for Bus {bus_number}."),
            "location_shared",
            json!({
                "bus_id": bus_id,
                "notificationType": "location_shared",
                "targetScreen": "/student/live-tracking",
                "entityId": bus_id.to_string()
            }),
        )
        .await;
    }
    Ok(Json(json!({
        "status": "success",
        "message": "Location updated",
        "data": payload
    })))
}

pub(super) async fn delete_public_location(
    State(state): State<AppState>,
    Path(bus_key): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let id = resolve_bus_id(&state, &bus_key).await?;
    let bus = sqlx::query("SELECT bus_number FROM buses WHERE id=$1")
        .bind(id)
        .fetch_one(&state.db)
        .await
        .map_err(db_error)?;
    let bus_number = bus
        .try_get::<Option<String>, _>("bus_number")
        .map_err(internal)?
        .unwrap_or_else(|| id.to_string());
    if role(&user) != "student" {
        ensure_can_share_bus(&state, &user, id).await?;
    }
    let is_driver = role(&user) == "driver" || role(&user) == "admin";
    let mut stopped_bus = false;
    let (entity_id, entity_type) = if is_driver {
        if role(&user) != "student" {
            stopped_bus = sqlx::query("UPDATE buses SET is_active=FALSE,location_sharing_active=FALSE WHERE id=$1 AND location_sharing_active=TRUE RETURNING id")
                .bind(id)
                .fetch_optional(&state.db)
                .await
                .map_err(db_error)?
                .is_some();
        }
        (id.to_string(), "bus")
    } else {
        (
            user["id"].as_str().unwrap_or_default().to_owned(),
            "student",
        )
    };
    if entity_type == "student" {
        sqlx::query("DELETE FROM live_locations WHERE entity_id=$1 AND entity_type='student' AND (bus_id=$2 OR bus_id IS NULL)")
            .bind(&entity_id)
            .bind(id)
            .execute(&state.db)
            .await
            .map_err(db_error)?;
    }
    if entity_type == "bus" && stopped_bus {
        super::notifications::notify_pinned_bus(
            &state,
            id,
            "Bus Service Completed",
            &format!("Bus {id} has stopped sharing its live location."),
            "BUS_COMPLETED",
            json!({
                "bus_id": id,
                "notificationType": "location_updated",
                "targetScreen": "/track-bus-maps",
                "entityId": id.to_string()
            }),
        )
        .await;
    }
    let _ = state.events.send(json!({
        "type": "LOCATION_CLEARED",
        "payload": {
            "bus_id": id,
            "bus_number": bus_number,
            "entity_id": entity_id,
            "entity_type": entity_type
        }
    }));
    Ok(Json(json!({"status":"ok","bus_id":id})))
}

pub(super) async fn ensure_can_share_bus(
    state: &AppState,
    user: &Value,
    bus_id: i64,
) -> ApiResult<()> {
    match role(user) {
        "admin" => Ok(()),
        "driver" if user["assigned_bus_id"].as_i64() == Some(bus_id) => Ok(()),
        "driver" => Err(forbidden("Driver is not assigned to this bus")),
        "student" => {
            let bus_exists: bool =
                sqlx::query("SELECT EXISTS(SELECT 1 FROM buses WHERE id=$1) AS bus_exists")
                    .bind(bus_id)
                    .fetch_one(&state.db)
                    .await
                    .map_err(db_error)?
                    .try_get("bus_exists")
                    .map_err(internal)?;
            if bus_exists {
                Ok(())
            } else {
                Err(not_found("Bus not found"))
            }
        }
        _ => Err(forbidden(
            "Only bus drivers and students can share location",
        )),
    }
}

pub(super) async fn resolve_bus_id(state: &AppState, key: &str) -> ApiResult<i64> {
    let row = if let Ok(id) = key.parse::<i64>() {
        sqlx::query("SELECT id FROM buses WHERE id=$1 OR bus_number=$2 ORDER BY CASE WHEN id=$1 THEN 0 ELSE 1 END LIMIT 1")
            .bind(id)
            .bind(key)
            .fetch_optional(&state.db)
            .await
            .map_err(db_error)?
    } else {
        sqlx::query("SELECT id FROM buses WHERE bus_number=$1")
            .bind(key)
            .fetch_optional(&state.db)
            .await
            .map_err(db_error)?
    };
    row.ok_or_else(|| not_found("Bus not found"))?
        .try_get("id")
        .map_err(internal)
}

pub(super) fn validate_coordinates(latitude: f64, longitude: f64) -> ApiResult<()> {
    if !latitude.is_finite()
        || !longitude.is_finite()
        || !(-90.0..=90.0).contains(&latitude)
        || !(-180.0..=180.0).contains(&longitude)
    {
        return Err(bad_request("latitude or longitude is out of range"));
    }
    Ok(())
}

pub(super) async fn ws_location_update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let _ = current_user(&headers, &state).await?;
    let _ = state
        .events
        .send(json!({"type":"location_update","payload":body}));
    Ok(Json(json!({"status":"ok"})))
}

pub(super) async fn register_device_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let token = body
        .get("token")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| bad_request("Device token is required"))?;
    let platform = body
        .get("platform")
        .and_then(Value::as_str)
        .unwrap_or("android");
    let old = sqlx::query("SELECT id FROM device_tokens WHERE token=$1")
        .bind(token)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    if let Some(row) = old {
        sqlx::query("UPDATE device_tokens SET user_id=$1,platform=$2,updated_at=CURRENT_TIMESTAMP WHERE id=$3")
            .bind(user["id"].as_str().unwrap_or_default()).bind(platform).bind(row.try_get::<i64,_>("id").map_err(internal)?)
            .execute(&state.db).await.map_err(db_error)?;
        return Ok(Json(
            json!({"status":"ok","message":"Device token updated"}),
        ));
    }
    sqlx::query("INSERT INTO device_tokens(user_id,token,platform) VALUES($1,$2,$3)")
        .bind(user["id"].as_str().unwrap_or_default())
        .bind(token)
        .bind(platform)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    Ok(Json(
        json!({"status":"ok","message":"Device token registered"}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_within_geographic_bounds_are_valid() {
        assert!(validate_coordinates(0.0, 0.0).is_ok());
        assert!(validate_coordinates(-90.0, 180.0).is_ok());
    }

    #[test]
    fn coordinates_outside_geographic_bounds_are_rejected() {
        assert!(validate_coordinates(90.1, 0.0).is_err());
        assert!(validate_coordinates(0.0, -180.1).is_err());
        assert!(validate_coordinates(f64::NAN, 0.0).is_err());
    }
}
