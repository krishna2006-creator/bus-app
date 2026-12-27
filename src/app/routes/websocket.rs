use super::super::*;

type WsQuery = HashMap<String, String>;

fn notification_is_addressed_to(event: &Value, user_id: &str) -> bool {
    event.get("type").and_then(Value::as_str) != Some("NOTIFICATION")
        || event.get("user_id").and_then(Value::as_str) == Some(user_id)
}

async fn upgrade(
    ws: WebSocketUpgrade,
    token: Option<String>,
    bus_id: Option<i64>,
    state: AppState,
    prediction_updates: bool,
) -> ApiResult<Response> {
    let token = token
        .as_deref()
        .unwrap_or_default()
        .strip_prefix("Bearer ")
        .unwrap_or(token.as_deref().unwrap_or_default());
    let claims = claims_from_token(token, &state)?;
    let user = user_record(&claims.sub, &state).await?;
    let authorization =
        axum::http::HeaderValue::from_str(&format!("Bearer {token}")).map_err(internal)?;
    if let Some(bus_id) = bus_id {
        if role(&user) == "driver" && user["assigned_bus_id"].as_i64() != Some(bus_id) {
            return Err(forbidden("Driver is not assigned to this bus"));
        }
    }
    let bus = bus_id;
    let user_id = claims.sub;
    let mut receiver = state.events.subscribe();
    let mut prediction_tick = tokio::time::interval(std::time::Duration::from_secs(10));
    Ok(ws
        .on_upgrade(move |mut socket| async move {
            loop {
                tokio::select! {
                    _ = prediction_tick.tick(), if prediction_updates => {
                        let mut headers = HeaderMap::new();
                        headers.insert(header::AUTHORIZATION, authorization.clone());
                        match super::predictions::student_prediction(State(state.clone()), headers).await {
                            Ok(Json(prediction)) if !prediction.is_null() => {
                                let message = json!({
                                    "type": "PREDICTION_UPDATE",
                                    "payload": prediction,
                                    "timestamp": Utc::now().to_rfc3339()
                                });
                                if socket.send(Message::Text(message.to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                            Ok(_) => {}
                            Err(error) => tracing::warn!("prediction websocket update failed for {user_id}: {error:?}"),
                        }
                    }
                    incoming = socket.recv() => {
                        match incoming {
                            Some(Ok(Message::Text(text))) => {
                                let parsed = serde_json::from_str::<Value>(&text);
                                let Ok(message) = parsed else { continue; };
                                let message_type = message.get("type").and_then(Value::as_str).unwrap_or_default();
                                if message_type.eq_ignore_ascii_case("PING") {
                                    if socket.send(Message::Text(json!({"type":"PONG"}).to_string().into())).await.is_err() { break; }
                                } else if message_type.eq_ignore_ascii_case("LOCATION_UPDATE") {
                                    let Some(lat) = message.get("latitude").and_then(Value::as_f64) else { continue; };
                                    let Some(lng) = message.get("longitude").and_then(Value::as_f64) else { continue; };
                                    if super::tracking_notify::validate_coordinates(lat, lng).is_err() {
                                        continue;
                                    }
                                    let (entity_id, entity_type) = match bus {
                                        Some(bus_id) => {
                                            if super::tracking_notify::ensure_can_share_bus(&state, &user, bus_id).await.is_err() {
                                                continue;
                                            }
                                            if role(&user) == "student" {
                                                (user_id.clone(), "student")
                                            } else {
                                                (bus_id.to_string(), "bus")
                                            }
                                        }
                                        None if role(&user) == "student" => (user_id.clone(), "student"),
                                        None => continue,
                                    };
                                    let speed = message.get("speed").and_then(Value::as_f64).unwrap_or(0.0);
                                    let bearing = message.get("bearing").and_then(Value::as_f64)
                                        .or_else(|| message.get("direction").and_then(Value::as_f64)).unwrap_or(0.0);
                                    let accuracy = message.get("accuracy").and_then(Value::as_f64).unwrap_or(0.0);
                                    if !speed.is_finite() || !bearing.is_finite() || !accuracy.is_finite() {
                                        continue;
                                    }
                                    let result = if entity_type == "student" {
                                        sqlx::query(super::tracking_notify::STUDENT_LOCATION_UPSERT)
                                            .bind(&entity_id).bind(bus).bind(lat).bind(lng).bind(speed).bind(bearing).bind(accuracy)
                                            .execute(&state.db).await
                                    } else {
                                        sqlx::query("INSERT INTO live_locations(entity_id,entity_type,latitude,longitude,speed,bearing,accuracy) VALUES($1,$2,$3,$4,$5,$6,$7)")
                                            .bind(&entity_id).bind(entity_type).bind(lat).bind(lng).bind(speed).bind(bearing).bind(accuracy)
                                            .execute(&state.db).await
                                    };
                                    match result {
                                        Ok(_) => {
                                            let _ = state.events.send(json!({"type":"location_update","payload":{
                                                "bus_id":bus,"entity_id":entity_id,"entity_type":entity_type,"user_id":user_id,"latitude":lat,"longitude":lng,
                                                "speed":speed,"bearing":bearing,"timestamp":Utc::now().to_rfc3339()
                                            }}));
                                        }
                                        Err(error) => tracing::error!("websocket location persistence failed for {user_id}: {error}"),
                                    }
                                } else if message_type.eq_ignore_ascii_case("STOP_SHARING")
                                    || message_type.eq_ignore_ascii_case("LOCATION_CLEARED")
                                {
                                    let Some(bus_id) = bus else { continue; };
                                    if super::tracking_notify::ensure_can_share_bus(&state, &user, bus_id).await.is_err() {
                                        continue;
                                    }
                                    let (entity_id, entity_type) = if role(&user) == "student" {
                                        (user_id.clone(), "student")
                                    } else {
                                        let stopped_bus = match sqlx::query("UPDATE buses SET is_active=FALSE,location_sharing_active=FALSE WHERE id=$1 AND location_sharing_active=TRUE RETURNING id")
                                            .bind(bus_id).fetch_optional(&state.db).await {
                                            Ok(result) => result.is_some(),
                                            Err(error) => {
                                                tracing::error!("failed to stop bus location sharing for {bus_id}: {error}");
                                                continue;
                                            }
                                        };
                                        if stopped_bus {
                                            super::notifications::notify_pinned_bus(
                                                &state,
                                                bus_id,
                                                "Bus Service Completed",
                                                &format!("Bus {bus_id} has stopped sharing its live location."),
                                                "BUS_COMPLETED",
                                                json!({
                                                    "bus_id": bus_id,
                                                    "notificationType": "location_updated",
                                                    "targetScreen": "/track-bus-maps",
                                                    "entityId": bus_id.to_string()
                                                }),
                                            ).await;
                                        }
                                        (bus_id.to_string(), "bus")
                                    };
                                    if entity_type == "student" {
                                        if let Err(error) = sqlx::query("DELETE FROM live_locations WHERE entity_id=$1 AND entity_type='student'")
                                            .bind(&entity_id).execute(&state.db).await {
                                            tracing::error!("failed to clear student location for {user_id}: {error}");
                                            continue;
                                        }
                                    }
                                    let _ = state.events.send(json!({"type":"LOCATION_CLEARED","payload":{
                                        "bus_id":bus_id,"entity_id":entity_id,"entity_type":entity_type
                                    }}));
                                }
                            }
                            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                            _ => {}
                        }
                    }
                    event = receiver.recv() => {
                        let Ok(event) = event else { continue; };
                        if !notification_is_addressed_to(&event, &user_id) {
                            continue;
                        }
                        if event.get("user_id").and_then(Value::as_str).is_some_and(|target| target != user_id) {
                            continue;
                        }
                        if let Some(event_bus) = event.get("payload").and_then(|p| p.get("bus_id")).and_then(Value::as_i64) {
                            if bus.is_some_and(|subscribed_bus| subscribed_bus != event_bus) { continue; }
                        }
                        if socket.send(Message::Text(event.to_string().into())).await.is_err() { break; }
                    }
                }
            }
            if prediction_updates {
                state.prediction_phases.lock().await.remove(&user_id);
            }
        })
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_events_require_the_authenticated_recipient() {
        assert!(notification_is_addressed_to(
            &json!({"type":"NOTIFICATION","user_id":"admin-1"}),
            "admin-1"
        ));
        assert!(!notification_is_addressed_to(
            &json!({"type":"NOTIFICATION","user_id":"admin-1"}),
            "admin-2"
        ));
        assert!(!notification_is_addressed_to(
            &json!({"type":"NOTIFICATION"}),
            "admin-1"
        ));
        assert!(notification_is_addressed_to(
            &json!({"type":"LOCATION_UPDATE"}),
            "admin-1"
        ));
    }
}

async fn bus_id_from_path(state: &AppState, key: &str) -> ApiResult<i64> {
    super::tracking_notify::resolve_bus_id(state, key).await
}

pub(super) async fn location_ws(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Path(key): Path<String>,
    Query(query): Query<WsQuery>,
) -> ApiResult<Response> {
    let id = bus_id_from_path(&state, &key).await?;
    upgrade(ws, query.get("token").cloned(), Some(id), state, false).await
}

pub(super) async fn driver_location_ws(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Path(key): Path<String>,
    Query(query): Query<WsQuery>,
) -> ApiResult<Response> {
    location_ws(ws, State(state), Path(key), Query(query)).await
}

pub(super) async fn prediction_ws(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(query): Query<WsQuery>,
) -> ApiResult<Response> {
    upgrade(ws, query.get("token").cloned(), None, state, true).await
}

pub(super) async fn general_ws(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(query): Query<WsQuery>,
) -> ApiResult<Response> {
    upgrade(ws, query.get("token").cloned(), None, state, false).await
}

pub(super) async fn ws_stats(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let buses: i64 = sqlx::query(
        "SELECT COUNT(DISTINCT entity_id) AS count FROM live_locations WHERE entity_type='bus'",
    )
    .fetch_one(&state.db)
    .await
    .map_err(db_error)?
    .try_get("count")
    .map_err(internal)?;
    let users: i64 = sqlx::query(
        "SELECT COUNT(DISTINCT entity_id) AS count FROM live_locations WHERE entity_type='student'",
    )
    .fetch_one(&state.db)
    .await
    .map_err(db_error)?
    .try_get("count")
    .map_err(internal)?;
    Ok(Json(
        json!({"active_buses":buses,"active_users":users,"connections":buses+users}),
    ))
}

pub(super) async fn ws_bus_info(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let bus = sqlx::query("SELECT id,bus_number,route_name FROM buses WHERE id=$1")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Bus not found"))?;
    let location = sqlx::query("SELECT latitude,longitude,speed,bearing,CAST(timestamp AS TEXT) AS timestamp FROM live_locations WHERE entity_id=$1 AND entity_type='bus' ORDER BY timestamp DESC,id DESC LIMIT 1")
        .bind(id.to_string()).fetch_optional(&state.db).await.map_err(db_error)?;
    Ok(Json(json!({
        "bus_id":id,
        "bus_number":bus.try_get::<Option<String>,_>("bus_number").unwrap_or(None),
        "route_name":bus.try_get::<Option<String>,_>("route_name").unwrap_or(None),
        "has_last_location":location.is_some(),
        "last_known_location":location.map(|r|json!({
            "latitude":r.try_get::<f64,_>("latitude").unwrap_or_default(),
            "longitude":r.try_get::<f64,_>("longitude").unwrap_or_default(),
            "speed":r.try_get::<Option<f64>,_>("speed").unwrap_or(None).unwrap_or(0.0),
            "direction":r.try_get::<Option<f64>,_>("bearing").unwrap_or(None).unwrap_or(0.0),
            "timestamp":r.try_get::<Option<String>,_>("timestamp").unwrap_or(None)
        }))
    })))
}

pub(super) async fn ws_user_buses(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    if role(&user) == "student" && user["id"].as_str() != Some(&id) {
        return Err(forbidden("Cannot view other users' buses"));
    }
    let rows = sqlx::query("SELECT COALESCE(p.bus_id,b.id) AS bus_id,COALESCE(p.bus_number,b.bus_number) AS bus_number,b.route_name FROM pinned_buses p LEFT JOIN buses b ON b.id=p.bus_id WHERE p.user_id=$1")
        .bind(id).fetch_all(&state.db).await.map_err(db_error)?;
    Ok(Json(Value::Array(
        rows.iter()
            .map(|r| {
                json!({
                    "bus_id":r.try_get::<Option<i64>,_>("bus_id").unwrap_or(None),
                    "bus_number":r.try_get::<Option<String>,_>("bus_number").unwrap_or(None),
                    "route_name":r.try_get::<Option<String>,_>("route_name").unwrap_or(None)
                })
            })
            .collect(),
    )))
}
