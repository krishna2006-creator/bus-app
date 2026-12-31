use super::super::*;
use futures_util::StreamExt;
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const COLLEGE_LATITUDE: f64 = 12.848476;
const COLLEGE_LONGITUDE: f64 = 80.194434;
const ROUTE_CACHE_TTL: Duration = Duration::from_secs(20);
const ROUTE_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone)]
struct RoadRoute {
    distance_km: f64,
    duration_minutes: i64,
    /// GeoJSON coordinates are stored in [longitude, latitude] order.
    coordinates: Vec<[f64; 2]>,
}

struct CachedRoute {
    route: RoadRoute,
    expires_at: Instant,
}

static ROUTE_CACHE: OnceLock<Mutex<HashMap<String, CachedRoute>>> = OnceLock::new();

struct BusForPrediction {
    id: i64,
    bus_number: Option<String>,
    route_name: Option<String>,
    latitude: f64,
    longitude: f64,
    speed_kmh: f64,
    location_source: String,
    location_timestamp: String,
    stops: Vec<RouteStop>,
}

#[derive(Clone, Copy)]
struct RouteStop {
    latitude: f64,
    longitude: f64,
}

async fn road_route(
    start_latitude: f64,
    start_longitude: f64,
    end_latitude: f64,
    end_longitude: f64,
    waypoints: &[RouteStop],
) -> Option<RoadRoute> {
    if ![start_latitude, start_longitude, end_latitude, end_longitude]
        .into_iter()
        .all(f64::is_finite)
        || !(-90.0..=90.0).contains(&start_latitude)
        || !(-90.0..=90.0).contains(&end_latitude)
        || !(-180.0..=180.0).contains(&start_longitude)
        || !(-180.0..=180.0).contains(&end_longitude)
    {
        tracing::warn!("OSRM route request rejected invalid coordinates");
        return None;
    }

    let base_url = std::env::var("OSRM_BASE_URL")
        .unwrap_or_else(|_| "https://router.project-osrm.org".to_owned());
    let base_url = base_url.trim_end_matches('/');
    let mut route_coordinates = vec![(start_longitude, start_latitude)];
    route_coordinates.extend(waypoints.iter().map(|stop| (stop.longitude, stop.latitude)));
    route_coordinates.push((end_longitude, end_latitude));
    let coordinates = route_coordinates
        .iter()
        .map(|(longitude, latitude)| format!("{longitude},{latitude}"))
        .collect::<Vec<_>>()
        .join(";");
    let mut cache_coordinates = vec![format!("{:.4},{:.4}", start_longitude, start_latitude)];
    cache_coordinates.extend(
        waypoints
            .iter()
            .map(|stop| format!("{:.6},{:.6}", stop.longitude, stop.latitude)),
    );
    cache_coordinates.push(format!("{end_longitude:.6},{end_latitude:.6}"));
    let cache_key = format!("{base_url}:{}", cache_coordinates.join(";"));
    let cache = ROUTE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut cache) = cache.lock() {
        let now = Instant::now();
        cache.retain(|_, route| route.expires_at > now);
        if let Some(route) = cache.get(&cache_key) {
            return Some(route.route.clone());
        }
    }

    let url = format!(
        "{base_url}/route/v1/driving/{coordinates}?overview=full&geometries=geojson&steps=false"
    );
    match reqwest::Client::new()
        .get(url)
        .timeout(ROUTE_REQUEST_TIMEOUT)
        .send()
        .await
    {
        Ok(response) if response.status().is_success() => match response.json::<Value>().await {
            Ok(data) => match parse_road_route(&data) {
                Some(route) => {
                    if let Ok(mut cache) = cache.lock() {
                        if cache.len() >= 512 {
                            cache.clear();
                        }
                        cache.insert(
                            cache_key,
                            CachedRoute {
                                route: route.clone(),
                                expires_at: Instant::now() + ROUTE_CACHE_TTL,
                            },
                        );
                    }
                    Some(route)
                }
                None => {
                    tracing::warn!("OSRM returned no usable driving route");
                    None
                }
            },
            Err(error) => {
                tracing::warn!("OSRM response could not be decoded: {error}");
                None
            }
        },
        Ok(response) => {
            tracing::warn!("OSRM request returned HTTP {}", response.status());
            None
        }
        Err(error) => {
            tracing::warn!("OSRM request failed: {error}");
            None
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

fn parse_road_route(data: &Value) -> Option<RoadRoute> {
    if data.get("code").and_then(Value::as_str) != Some("Ok") {
        return None;
    }
    let route = data.get("routes").and_then(Value::as_array)?.first()?;
    let distance_meters = route.get("distance").and_then(Value::as_f64)?;
    let duration_seconds = route.get("duration").and_then(Value::as_f64)?;
    if !distance_meters.is_finite()
        || distance_meters < 0.0
        || !duration_seconds.is_finite()
        || duration_seconds < 0.0
    {
        return None;
    }
    let coordinates: Vec<[f64; 2]> = route
        .get("geometry")
        .and_then(|geometry| geometry.get("coordinates"))
        .and_then(Value::as_array)?
        .iter()
        .map(|point| {
            let pair = point.as_array()?;
            let longitude = pair.first()?.as_f64()?;
            let latitude = pair.get(1)?.as_f64()?;
            if !longitude.is_finite()
                || !latitude.is_finite()
                || !(-180.0..=180.0).contains(&longitude)
                || !(-90.0..=90.0).contains(&latitude)
            {
                return None;
            }
            Some([longitude, latitude])
        })
        .collect::<Option<Vec<_>>>()?;
    if coordinates.len() < 2 {
        return None;
    }
    Some(RoadRoute {
        distance_km: distance_meters / 1000.0,
        duration_minutes: (duration_seconds / 60.0).ceil() as i64,
        coordinates,
    })
}

fn prediction_json(bus: &BusForPrediction, route: Option<RoadRoute>) -> Value {
    let eta = route.as_ref().map(|route| route.duration_minutes);
    let distance = route.as_ref().map(|route| route.distance_km);
    let route_points = route.map(|route| route.coordinates).unwrap_or_default();
    json!({
        "bus_id": bus.id,
        "bus_number": bus.bus_number.as_deref().unwrap_or("N/A"),
        "route_name": bus.route_name.as_deref().unwrap_or("Unknown Route"),
        "location_source": bus.location_source,
        "origin_latitude": bus.latitude,
        "origin_longitude": bus.longitude,
        "speed_kmh": bus.speed_kmh,
        "location_timestamp": bus.location_timestamp,
        "eta_minutes": eta,
        "distance_km": distance.map(|distance| (distance * 100.0).round() / 100.0),
        "route_points": route_points,
        "traffic_level": "unknown",
        "arrival_time": eta.map(|eta| (Utc::now() + chrono::Duration::minutes(eta)).to_rfc3339()),
        "is_to_college": false,
        "phase": "boarding",
        "status": if eta.is_none() {
            "Road route unavailable"
        } else if bus.location_source == "student" {
            "Route uses student-shared GPS"
        } else {
            "Approaching Stop"
        }
    })
}

fn route_waypoints(
    bus: &BusForPrediction,
    target_latitude: f64,
    target_longitude: f64,
    to_college: bool,
) -> Vec<RouteStop> {
    if bus.stops.is_empty() {
        return Vec::new();
    }
    let nearest_stop_index = bus
        .stops
        .iter()
        .enumerate()
        .min_by(|(_, left), (_, right)| {
            haversine_km(bus.latitude, bus.longitude, left.latitude, left.longitude).total_cmp(
                &haversine_km(bus.latitude, bus.longitude, right.latitude, right.longitude),
            )
        })
        .map(|(index, _)| index)
        .unwrap_or(0);

    if to_college {
        return bus
            .stops
            .iter()
            .skip(nearest_stop_index + 1)
            .take_while(|stop| {
                haversine_km(
                    stop.latitude,
                    stop.longitude,
                    COLLEGE_LATITUDE,
                    COLLEGE_LONGITUDE,
                ) > 0.25
            })
            .copied()
            .collect();
    }

    let nearby_target_stop = bus
        .stops
        .iter()
        .enumerate()
        .filter_map(|(index, stop)| {
            let distance = haversine_km(
                target_latitude,
                target_longitude,
                stop.latitude,
                stop.longitude,
            );
            (distance <= 1.0).then_some((index, distance))
        })
        .min_by(|(_, left), (_, right)| left.total_cmp(right))
        .map(|(index, _)| index);
    let Some(target_stop_index) = nearby_target_stop else {
        return Vec::new();
    };
    if target_stop_index <= nearest_stop_index + 1 {
        return Vec::new();
    }
    bus.stops[nearest_stop_index + 1..target_stop_index].to_vec()
}

async fn load_route_stops(state: &AppState, bus_id: i64) -> ApiResult<Vec<RouteStop>> {
    let rows = sqlx::query(
        "SELECT latitude,longitude FROM bus_stops WHERE bus_id=$1 AND latitude IS NOT NULL AND longitude IS NOT NULL ORDER BY stop_order,id",
    )
    .bind(bus_id)
    .fetch_all(&state.db)
    .await
    .map_err(db_error)?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let latitude = row.try_get::<Option<f64>, _>("latitude").ok()??;
            let longitude = row.try_get::<Option<f64>, _>("longitude").ok()??;
            (latitude.is_finite()
                && longitude.is_finite()
                && (-90.0..=90.0).contains(&latitude)
                && (-180.0..=180.0).contains(&longitude))
            .then_some(RouteStop {
                latitude,
                longitude,
            })
        })
        .collect())
}

async fn live_buses(
    state: &AppState,
    stop_id: Option<i64>,
    student_user_id: Option<&str>,
) -> ApiResult<Vec<BusForPrediction>> {
    let rows = sqlx::query("SELECT b.id,b.bus_number,b.route_name,l.latitude,l.longitude,l.speed,l.location_source,l.location_timestamp FROM buses b JOIN LATERAL (SELECT latitude,longitude,speed,entity_type AS location_source,CAST(timestamp AS TEXT) AS location_timestamp FROM live_locations WHERE timestamp>=CURRENT_TIMESTAMP-INTERVAL '2 minutes' AND ((entity_type='bus' AND entity_id=b.id::TEXT AND b.location_sharing_active=TRUE) OR (entity_type='student' AND bus_id=b.id)) AND (entity_type='bus' OR ($2::TEXT IS NOT NULL AND EXISTS(SELECT 1 FROM pinned_buses p WHERE p.user_id=$2 AND (p.bus_id=b.id OR p.bus_number=b.bus_number)))) ORDER BY CASE WHEN entity_type='bus' THEN 0 ELSE 1 END,timestamp DESC,id DESC LIMIT 1) l ON TRUE WHERE ($1::BIGINT IS NULL OR EXISTS(SELECT 1 FROM bus_stops s WHERE s.bus_id=b.id AND s.id=$1)) AND ($2::TEXT IS NULL OR EXISTS(SELECT 1 FROM pinned_buses p WHERE p.user_id=$2 AND (p.bus_id=b.id OR p.bus_number=b.bus_number))) ORDER BY b.id")
        .bind(stop_id)
        .bind(student_user_id.map(str::to_owned))
        .fetch_all(&state.db)
        .await
        .map_err(db_error)?;
    let mut buses = Vec::with_capacity(rows.len());
    for row in &rows {
        let id = row.try_get("id").map_err(internal)?;
        buses.push(BusForPrediction {
            id,
            bus_number: row.try_get("bus_number").map_err(internal)?,
            route_name: row.try_get("route_name").map_err(internal)?,
            latitude: row.try_get("latitude").map_err(internal)?,
            longitude: row.try_get("longitude").map_err(internal)?,
            speed_kmh: row
                .try_get::<Option<f64>, _>("speed")
                .map_err(internal)?
                .unwrap_or(0.0),
            location_source: row.try_get("location_source").map_err(internal)?,
            location_timestamp: row.try_get("location_timestamp").map_err(internal)?,
            stops: load_route_stops(state, id).await?,
        });
    }
    Ok(buses)
}

async fn predictions_for_buses(
    buses: Vec<BusForPrediction>,
    latitude: f64,
    longitude: f64,
) -> Json<Value> {
    let mut predictions: Vec<Value> = futures_util::stream::iter(buses)
        .map(|bus| async move {
            let waypoints = route_waypoints(&bus, latitude, longitude, false);
            let route =
                road_route(bus.latitude, bus.longitude, latitude, longitude, &waypoints).await;
            prediction_json(&bus, route)
        })
        .buffer_unordered(8)
        .collect()
        .await;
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
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let latitude = query_coordinate(&query, "latitude", -90.0, 90.0)?;
    let longitude = query_coordinate(&query, "longitude", -180.0, 180.0)?;
    let student_user_id = if headers.contains_key("authorization") {
        let user = current_user(&headers, &state).await?;
        if role(&user) == "student" {
            user.get("id").and_then(Value::as_str).map(str::to_owned)
        } else {
            None
        }
    } else {
        None
    };
    let buses = live_buses(&state, None, student_user_id.as_deref()).await?;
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
    let buses = live_buses(&state, Some(id), None).await?;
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
    let location = sqlx::query("SELECT latitude,longitude,speed,entity_type AS location_source,CAST(timestamp AS TEXT) AS location_timestamp FROM live_locations WHERE timestamp>=CURRENT_TIMESTAMP-INTERVAL '2 minutes' AND ((entity_type='bus' AND entity_id=$1 AND EXISTS(SELECT 1 FROM buses WHERE id=$2 AND location_sharing_active=TRUE)) OR (entity_type='student' AND bus_id=$2)) ORDER BY CASE WHEN entity_type='bus' THEN 0 ELSE 1 END,timestamp DESC,id DESC LIMIT 1")
        .bind(bus_id.to_string()).bind(bus_id).fetch_optional(&state.db).await.map_err(db_error)?;
    let Some(location) = location else {
        return Ok(Json(Value::Null));
    };
    let bus = BusForPrediction {
        id: bus_id,
        bus_number: pin.try_get("bus_number").map_err(internal)?,
        route_name: pin.try_get("route_name").map_err(internal)?,
        latitude: location.try_get("latitude").map_err(internal)?,
        longitude: location.try_get("longitude").map_err(internal)?,
        speed_kmh: location
            .try_get::<Option<f64>, _>("speed")
            .map_err(internal)?
            .unwrap_or(0.0),
        location_source: location.try_get("location_source").map_err(internal)?,
        location_timestamp: location.try_get("location_timestamp").map_err(internal)?,
        stops: load_route_stops(&state, bus_id).await?,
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
        let waypoints = route_waypoints(&bus, stop_latitude, stop_longitude, false);
        let route = road_route(
            bus.latitude,
            bus.longitude,
            stop_latitude,
            stop_longitude,
            &waypoints,
        )
        .await;
        if route.is_some_and(|route| route.distance_km < 0.25) {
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
    let waypoints = route_waypoints(&bus, target_latitude, target_longitude, current_phase == 1);
    let route = road_route(
        bus.latitude,
        bus.longitude,
        target_latitude,
        target_longitude,
        &waypoints,
    )
    .await;
    let eta = route.as_ref().map(|route| route.duration_minutes);
    let distance = route.as_ref().map(|route| route.distance_km);
    let route_points = route.map(|route| route.coordinates).unwrap_or_default();
    Ok(Json(json!({
        "bus_id": bus.id,
        "bus_number": bus.bus_number.as_deref().unwrap_or("N/A"),
        "route_name": bus.route_name.as_deref().unwrap_or("Unknown Route"),
        "location_source": bus.location_source,
        "origin_latitude": bus.latitude,
        "origin_longitude": bus.longitude,
        "speed_kmh": bus.speed_kmh,
        "location_timestamp": bus.location_timestamp,
        "distance_km": distance.map(|distance| (distance * 100.0).round() / 100.0),
        "route_points": route_points,
        "eta_minutes": eta,
        "status": if eta.is_none() {
            "Road route unavailable"
        } else if bus.location_source == "student" {
            "Route uses student-shared GPS"
        } else {
            status
        },
        "target": target,
        "phase": if current_phase == 1 { "college" } else { "boarding" },
        "traffic_level": "unknown",
        "arrival_time": eta.map(|eta| (Utc::now() + chrono::Duration::minutes(eta)).to_rfc3339()),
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
    use super::{
        haversine_km, parse_road_route, prediction_json, route_waypoints, BusForPrediction,
        RouteStop,
    };
    use serde_json::json;

    #[test]
    fn haversine_distance_is_in_kilometers() {
        let distance = haversine_km(0.0, 0.0, 0.0, 1.0);
        assert!((distance - 111.19).abs() < 0.1);
    }

    #[test]
    fn parses_osrm_distance_duration_and_geojson_coordinate_order() {
        let route = parse_road_route(&json!({
            "code": "Ok",
            "routes": [{
                "distance": 12345.0,
                "duration": 65.0,
                "geometry": {"coordinates": [[80.2, 12.8], [80.3, 12.9]]}
            }]
        }))
        .expect("valid OSRM route");
        assert!((route.distance_km - 12.345).abs() < 0.0001);
        assert_eq!(route.duration_minutes, 2);
        assert_eq!(route.coordinates, vec![[80.2, 12.8], [80.3, 12.9]]);
    }

    #[test]
    fn route_failure_does_not_create_a_straight_line_or_zero_eta() {
        let route = parse_road_route(&json!({
            "code": "NoRoute",
            "routes": []
        }));
        assert!(route.is_none());

        let bus = BusForPrediction {
            id: 8,
            bus_number: Some("8".into()),
            route_name: Some("Route 8".into()),
            latitude: 12.8,
            longitude: 80.2,
            speed_kmh: 0.0,
            location_source: "student".into(),
            location_timestamp: "2026-12-31T10:00:00Z".into(),
            stops: vec![],
        };
        let prediction = prediction_json(&bus, None);
        assert!(prediction["distance_km"].is_null());
        assert!(prediction["eta_minutes"].is_null());
        assert_eq!(prediction["route_points"], json!([]));
        assert_eq!(prediction["location_source"], "student");
        assert_eq!(prediction["status"], "Road route unavailable");
        assert_eq!(prediction["origin_latitude"], 12.8);
        assert_eq!(prediction["origin_longitude"], 80.2);
        assert_eq!(prediction["speed_kmh"], 0.0);
        assert_eq!(prediction["location_timestamp"], "2026-12-31T10:00:00Z");

        let routed_prediction = prediction_json(
            &bus,
            Some(super::RoadRoute {
                distance_km: 2.5,
                duration_minutes: 8,
                coordinates: vec![[80.2, 12.8], [80.3, 12.9]],
            }),
        );
        assert_eq!(routed_prediction["eta_minutes"], 8);
        assert_eq!(routed_prediction["status"], "Route uses student-shared GPS");
    }

    #[test]
    fn invalid_route_geometry_is_rejected() {
        let route = parse_road_route(&json!({
            "code": "Ok",
            "routes": [{
                "distance": 1000.0,
                "duration": 120.0,
                "geometry": {"coordinates": [[80.2, 12.8], [181.0, 12.9]]}
            }]
        }));
        assert!(route.is_none());
    }

    #[test]
    fn boarding_route_preserves_intermediate_assigned_stop_order() {
        let bus = BusForPrediction {
            id: 8,
            bus_number: Some("8".into()),
            route_name: Some("Route 8".into()),
            latitude: 0.0,
            longitude: 0.0,
            speed_kmh: 10.0,
            location_source: "driver".into(),
            location_timestamp: "2026-12-31T10:00:00Z".into(),
            stops: vec![
                RouteStop {
                    latitude: 0.0,
                    longitude: 0.0,
                },
                RouteStop {
                    latitude: 0.0,
                    longitude: 1.0,
                },
                RouteStop {
                    latitude: 0.0,
                    longitude: 2.0,
                },
                RouteStop {
                    latitude: 0.0,
                    longitude: 3.0,
                },
            ],
        };
        let waypoints = route_waypoints(&bus, 0.0, 3.0, false);
        assert_eq!(waypoints.len(), 2);
        assert_eq!(waypoints[0].longitude, 1.0);
        assert_eq!(waypoints[1].longitude, 2.0);
    }
}
