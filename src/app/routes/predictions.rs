use super::super::*;

const COLLEGE_LATITUDE: f64 = 12.848476;
const COLLEGE_LONGITUDE: f64 = 80.194434;

struct BusForPrediction {
    id: i64,
    bus_number: Option<String>,
    route_name: Option<String>,
    latitude: f64,
    longitude: f64,
    speed: f64,
}

async fn road_route(
    start_latitude: f64,
    start_longitude: f64,
    end_latitude: f64,
    end_longitude: f64,
) -> (f64, f64, Vec<[f64; 2]>) {
    let url = format!(
        "https://router.project-osrm.org/route/v1/driving/{start_longitude},{start_latitude};{end_longitude},{end_latitude}?overview=full&geometries=geojson&steps=false"
    );
    match reqwest::Client::new()
        .get(url)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
    {
        Ok(response) if response.status().is_success() => match response.json::<Value>().await {
            Ok(data) => {
                if data.get("code").and_then(Value::as_str) == Some("Ok") {
                    if let Some(route) = data
                        .get("routes")
                        .and_then(Value::as_array)
                        .and_then(|routes| routes.first())
                    {
                        if let (Some(distance), Some(duration)) = (
                            route.get("distance").and_then(Value::as_f64),
                            route.get("duration").and_then(Value::as_f64),
                        ) {
                            let points = route_points(route);
                            return (distance / 1000.0, duration / 60.0, points);
                        }
                    }
                }
                tracing::warn!("OSRM returned no usable route; using straight-line distance");
                (
                    haversine_km(start_latitude, start_longitude, end_latitude, end_longitude),
                    0.0,
                    Vec::new(),
                )
            }
            Err(error) => {
                tracing::warn!("OSRM response could not be decoded: {error}");
                (
                    haversine_km(start_latitude, start_longitude, end_latitude, end_longitude),
                    0.0,
                    Vec::new(),
                )
            }
        },
        Ok(response) => {
            tracing::warn!("OSRM request returned HTTP {}", response.status());
            (
                haversine_km(start_latitude, start_longitude, end_latitude, end_longitude),
                0.0,
                Vec::new(),
            )
        }
        Err(error) => {
            tracing::warn!("OSRM request failed: {error}");
            (
                haversine_km(start_latitude, start_longitude, end_latitude, end_longitude),
                0.0,
                Vec::new(),
            )
        }
    }
}

pub(super) fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let radians = std::f64::consts::PI / 180.0;
    let (lat1, lon1, lat2, lon2) = (
        lat1 * radians,
        lon1 * radians,
        lat2 * radians,
        lon2 * radians,
    );
    let dlat = lat2 - lat1;
    let dlon = lon2 - lon1;
    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.sqrt().asin()
}

fn eta_minutes(distance_km: f64, speed_kmph: f64) -> i64 {
    if distance_km <= 0.05 {
        0
    } else {
        ((distance_km / speed_kmph.max(20.0)) * 60.0).ceil() as i64
    }
}

fn route_points(route: &Value) -> Vec<[f64; 2]> {
    route
        .get("geometry")
        .and_then(|geometry| geometry.get("coordinates"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|point| {
            let coordinates = point.as_array()?;
            let longitude = coordinates.first()?.as_f64()?;
            let latitude = coordinates.get(1)?.as_f64()?;
            Some([latitude, longitude])
        })
        .collect()
}

fn prediction_json(
    bus: &BusForPrediction,
    distance: f64,
    duration: f64,
    route_points: Vec<[f64; 2]>,
) -> Value {
    let eta = if duration > 0.0 {
        duration.ceil() as i64
    } else {
        eta_minutes(distance, bus.speed)
    };
    json!({
        "bus_id": bus.id,
        "bus_number": bus.bus_number.as_deref().unwrap_or("N/A"),
        "route_name": bus.route_name.as_deref().unwrap_or("Unknown Route"),
        "eta_minutes": eta,
        "distance_km": (distance * 100.0).round() / 100.0,
        "route_points": route_points,
        "traffic_level": "unknown",
        "arrival_time": (Utc::now() + chrono::Duration::minutes(eta)).to_rfc3339(),
        "is_to_college": false
    })
}

async fn live_buses(state: &AppState, stop_id: Option<i64>) -> ApiResult<Vec<BusForPrediction>> {
    let query = if stop_id.is_some() {
        "SELECT b.id,b.bus_number,b.route_name,l.latitude,l.longitude,l.speed FROM buses b JOIN LATERAL (SELECT latest.latitude,latest.longitude,latest.speed FROM (SELECT id,latitude,longitude,speed,timestamp FROM live_locations WHERE entity_type='bus' AND entity_id=b.id::TEXT AND b.location_sharing_active=TRUE AND timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes' UNION ALL SELECT id,latitude,longitude,speed,timestamp FROM live_locations WHERE entity_type='student' AND bus_id=b.id AND timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes') latest ORDER BY latest.timestamp DESC,latest.id DESC LIMIT 1) l ON TRUE WHERE EXISTS (SELECT 1 FROM bus_stops s WHERE s.bus_id=b.id AND s.id=$1) ORDER BY b.id"
    } else {
        "SELECT b.id,b.bus_number,b.route_name,l.latitude,l.longitude,l.speed FROM buses b JOIN LATERAL (SELECT latest.latitude,latest.longitude,latest.speed FROM (SELECT id,latitude,longitude,speed,timestamp FROM live_locations WHERE entity_type='bus' AND entity_id=b.id::TEXT AND b.location_sharing_active=TRUE AND timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes' UNION ALL SELECT id,latitude,longitude,speed,timestamp FROM live_locations WHERE entity_type='student' AND bus_id=b.id AND timestamp>=CURRENT_TIMESTAMP-INTERVAL '10 minutes') latest ORDER BY latest.timestamp DESC,latest.id DESC LIMIT 1) l ON TRUE ORDER BY b.id"
    };
    let rows = if let Some(id) = stop_id {
        sqlx::query(query)
            .bind(id)
            .fetch_all(&state.db)
            .await
            .map_err(db_error)?
    } else {
        sqlx::query(query)
            .fetch_all(&state.db)
            .await
            .map_err(db_error)?
    };
    let mut buses = Vec::with_capacity(rows.len());
    for row in &rows {
        buses.push(BusForPrediction {
            id: row.try_get("id").map_err(internal)?,
            bus_number: row.try_get("bus_number").map_err(internal)?,
            route_name: row.try_get("route_name").map_err(internal)?,
            latitude: row.try_get("latitude").map_err(internal)?,
            longitude: row.try_get("longitude").map_err(internal)?,
            speed: row
                .try_get::<Option<f64>, _>("speed")
                .map_err(internal)?
                .unwrap_or(20.0),
        });
    }
    Ok(buses)
}

async fn predictions_for_buses(
    buses: Vec<BusForPrediction>,
    latitude: f64,
    longitude: f64,
) -> Json<Value> {
    let mut predictions = Vec::with_capacity(buses.len());
    for bus in &buses {
        let (distance, duration, route_points) =
            road_route(bus.latitude, bus.longitude, latitude, longitude).await;
        predictions.push(prediction_json(bus, distance, duration, route_points));
    }
    predictions.sort_by_key(|prediction| {
        prediction
            .get("eta_minutes")
            .and_then(Value::as_i64)
            .unwrap_or(i64::MAX)
    });
    Json(Value::Array(predictions))
}

fn query_coordinate(
    query: &HashMap<String, String>,
    key: &str,
    minimum: f64,
    maximum: f64,
) -> ApiResult<f64> {
    let value = query
        .get(key)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && (minimum..=maximum).contains(value))
        .ok_or_else(|| bad_request(format!("{key} must be a valid coordinate")))?;
    Ok(value)
}

pub(super) async fn coordinate_predictions(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let latitude = query_coordinate(&query, "latitude", -90.0, 90.0)?;
    let longitude = query_coordinate(&query, "longitude", -180.0, 180.0)?;
    let buses = live_buses(&state, None).await?;
    Ok(predictions_for_buses(buses, latitude, longitude).await)
}

pub(super) async fn all_predictions(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let Some(stop_id) = query.get("stop_id") else {
        return Ok(Json(json!([])));
    };
    let stop_id = stop_id
        .parse::<i64>()
        .map_err(|_| bad_request("stop_id must be a valid integer"))?;
    stop_predictions(State(state), Path(stop_id)).await
}

pub(super) async fn stop_predictions(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let stop = sqlx::query("SELECT latitude,longitude FROM bus_stops WHERE id=$1")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Stop not found"))?;
    let Some(latitude) = stop
        .try_get::<Option<f64>, _>("latitude")
        .map_err(internal)?
    else {
        return Ok(Json(json!([])));
    };
    let Some(longitude) = stop
        .try_get::<Option<f64>, _>("longitude")
        .map_err(internal)?
    else {
        return Ok(Json(json!([])));
    };
    let buses = live_buses(&state, Some(id)).await?;
    Ok(predictions_for_buses(buses, latitude, longitude).await)
}

pub(super) async fn student_prediction(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let user_id = user
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| internal("authenticated user has no id"))?;
    let pin = sqlx::query("SELECT b.id,b.bus_number,b.route_name FROM pinned_buses p LEFT JOIN buses b ON (p.bus_id IS NOT NULL AND b.id=p.bus_id) OR (p.bus_id IS NULL AND b.bus_number=p.bus_number) WHERE p.user_id=$1 ORDER BY p.id LIMIT 1")
        .bind(user_id).fetch_optional(&state.db).await.map_err(db_error)?;
    let Some(pin) = pin else {
        return Ok(Json(Value::Null));
    };
    let Some(bus_id) = pin.try_get::<Option<i64>, _>("id").map_err(internal)? else {
        return Ok(Json(Value::Null));
    };
    let location = sqlx::query("SELECT latitude,longitude,speed FROM live_locations WHERE entity_id=$1 AND entity_type='bus' ORDER BY timestamp DESC,id DESC LIMIT 1")
        .bind(bus_id.to_string()).fetch_optional(&state.db).await.map_err(db_error)?;
    let Some(location) = location else {
        return Ok(Json(Value::Null));
    };
    let bus = BusForPrediction {
        id: bus_id,
        bus_number: pin.try_get("bus_number").map_err(internal)?,
        route_name: pin.try_get("route_name").map_err(internal)?,
        latitude: location.try_get("latitude").map_err(internal)?,
        longitude: location.try_get("longitude").map_err(internal)?,
        speed: location
            .try_get::<Option<f64>, _>("speed")
            .map_err(internal)?
            .unwrap_or(20.0),
    };
    let custom = sqlx::query(
        "SELECT boarding_stop_id,custom_boarding_lat,custom_boarding_lng FROM users WHERE id=$1",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(db_error)?;
    let custom_latitude: Option<f64> = custom.try_get("custom_boarding_lat").map_err(internal)?;
    let custom_longitude: Option<f64> = custom.try_get("custom_boarding_lng").map_err(internal)?;
    let boarding = match (custom_latitude, custom_longitude) {
        (Some(latitude), Some(longitude)) => Some((latitude, longitude)),
        _ => {
            let stop_id: Option<i64> = custom.try_get("boarding_stop_id").map_err(internal)?;
            if let Some(stop_id) = stop_id {
                let stop = sqlx::query("SELECT latitude,longitude FROM bus_stops WHERE id=$1")
                    .bind(stop_id)
                    .fetch_optional(&state.db)
                    .await
                    .map_err(db_error)?;
                match stop {
                    Some(row) => {
                        let latitude: Option<f64> = row.try_get("latitude").map_err(internal)?;
                        let longitude: Option<f64> = row.try_get("longitude").map_err(internal)?;
                        latitude.zip(longitude)
                    }
                    None => None,
                }
            } else {
                None
            }
        }
    };
    let Some((stop_latitude, stop_longitude)) = boarding else {
        return Ok(Json(Value::Null));
    };
    let mut current_phase = state
        .prediction_phases
        .lock()
        .await
        .get(user_id)
        .copied()
        .unwrap_or_default();
    if current_phase == 0 {
        let (distance, _, _) =
            road_route(bus.latitude, bus.longitude, stop_latitude, stop_longitude).await;
        if distance < 0.25 {
            current_phase = 1;
        }
    }
    state
        .prediction_phases
        .lock()
        .await
        .insert(user_id.to_owned(), current_phase);
    let (target_latitude, target_longitude, status, target) = if current_phase == 1 {
        (
            COLLEGE_LATITUDE,
            COLLEGE_LONGITUDE,
            "Heading to Agni College of Technology",
            "Agni College of Technology",
        )
    } else {
        (
            stop_latitude,
            stop_longitude,
            "Approaching Stop",
            "Your Stop",
        )
    };
    let (distance, duration, route_points) = road_route(
        bus.latitude,
        bus.longitude,
        target_latitude,
        target_longitude,
    )
    .await;
    let eta = if duration > 0.0 {
        duration.ceil() as i64
    } else {
        eta_minutes(distance, bus.speed)
    };
    Ok(Json(json!({
        "bus_id": bus.id,
        "bus_number": bus.bus_number.as_deref().unwrap_or("N/A"),
        "route_name": bus.route_name.as_deref().unwrap_or("Unknown Route"),
        "distance_km": (distance * 100.0).round() / 100.0,
        "route_points": route_points,
        "eta_minutes": eta,
        "status": status,
        "target": target,
        "phase": if current_phase == 1 { "college" } else { "boarding" },
        "traffic_level": "unknown",
        "arrival_time": (Utc::now() + chrono::Duration::minutes(eta)).to_rfc3339(),
        "is_to_college": current_phase == 1
    })))
}

pub(super) async fn boarding_confirmations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["student"])?;
    let user_id = user["id"].as_str().unwrap_or_default();
    let rows = sqlx::query("SELECT c.bus_id,b.bus_number,c.status,c.service_date::TEXT AS service_date FROM boarding_confirmations c JOIN buses b ON b.id=c.bus_id WHERE c.user_id=$1 AND c.service_date=(CURRENT_TIMESTAMP AT TIME ZONE 'Asia/Kolkata')::DATE ORDER BY c.created_at DESC")
        .bind(user_id)
        .fetch_all(&state.db)
        .await
        .map_err(db_error)?;
    Ok(Json(Value::Array(
        rows.iter().map(boarding_confirmation_json).collect(),
    )))
}

pub(super) async fn confirm_boarding(
    State(state): State<AppState>,
    Path(bus_id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["student"])?;
    let status = body
        .get("status")
        .and_then(Value::as_str)
        .filter(|status| matches!(*status, "boarded" | "missed"))
        .ok_or_else(|| bad_request("status must be boarded or missed"))?;
    let user_id = user["id"].as_str().unwrap_or_default();

    let row = sqlx::query("UPDATE boarding_confirmations c SET status=$3,confirmed_at=CURRENT_TIMESTAMP FROM buses b WHERE c.user_id=$1 AND c.bus_id=$2 AND c.bus_id=b.id AND c.service_date=(CURRENT_TIMESTAMP AT TIME ZONE 'Asia/Kolkata')::DATE AND c.status='pending' RETURNING c.bus_id,b.bus_number,c.status,c.service_date::TEXT AS service_date")
        .bind(user_id)
        .bind(bus_id)
        .bind(status)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    if let Some(row) = row {
        return Ok(Json(boarding_confirmation_json(&row)));
    }

    let existing = sqlx::query("SELECT c.bus_id,b.bus_number,c.status,c.service_date::TEXT AS service_date FROM boarding_confirmations c JOIN buses b ON b.id=c.bus_id WHERE c.user_id=$1 AND c.bus_id=$2 AND c.service_date=(CURRENT_TIMESTAMP AT TIME ZONE 'Asia/Kolkata')::DATE")
        .bind(user_id)
        .bind(bus_id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    match existing {
        Some(row) => {
            let current_status: String = row.try_get("status").map_err(internal)?;
            if current_status == status {
                Ok(Json(boarding_confirmation_json(&row)))
            } else {
                Err(bad_request("Boarding status has already been confirmed"))
            }
        }
        None => Err(not_found(
            "No boarding confirmation is available for this bus today",
        )),
    }
}

fn boarding_confirmation_json(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "bus_id": row.try_get::<i64, _>("bus_id").unwrap_or_default(),
        "bus_number": row.try_get::<Option<String>, _>("bus_number").unwrap_or(None),
        "status": row.try_get::<String, _>("status").unwrap_or_else(|_| "pending".into()),
        "service_date": row.try_get::<String, _>("service_date").unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::{eta_minutes, haversine_km, route_points};
    use serde_json::json;

    #[test]
    fn haversine_distance_is_in_kilometers() {
        let distance = haversine_km(0.0, 0.0, 0.0, 1.0);
        assert!((distance - 111.19).abs() < 0.1);
    }

    #[test]
    fn eta_uses_twenty_kilometers_per_hour_as_minimum_speed() {
        assert_eq!(eta_minutes(10.0, 0.0), 30);
        assert_eq!(eta_minutes(1.0, 30.0), 2);
        assert_eq!(eta_minutes(0.02, 30.0), 0);
    }

    #[test]
    fn route_geometry_is_converted_to_latitude_longitude_pairs() {
        let points = route_points(&json!({
            "geometry": {"coordinates": [[80.2, 12.8], [80.3, 12.9]]}
        }));
        assert_eq!(points, vec![[12.8, 80.2], [12.9, 80.3]]);
    }
}
