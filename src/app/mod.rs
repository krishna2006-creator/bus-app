use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocketUpgrade},
        DefaultBodyLimit, Multipart, Path, Query, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool, Row};
use std::{
    collections::HashMap,
    env,
    net::SocketAddr,
    path::{Path as FsPath, PathBuf},
    sync::Arc,
};
use tokio::{
    fs,
    sync::{broadcast, Mutex},
};
use tower_http::{
    cors::{Any, CorsLayer},
    services::ServeDir,
    trace::TraceLayer,
};
use tracing::{error, info};

#[derive(Clone)]
struct AppState {
    db: PgPool,
    secret: Arc<String>,
    environment: Arc<String>,
    uploads: Arc<PathBuf>,
    events: broadcast::Sender<Value>,
    prediction_phases: Arc<Mutex<HashMap<String, u8>>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: String,
    exp: usize,
}

#[derive(Debug)]
struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"detail": self.1}))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

fn bad_request(message: impl Into<String>) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.into())
}
fn unauthorized() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED, "Not authenticated".to_owned())
}
fn forbidden(message: impl Into<String>) -> ApiError {
    ApiError(StatusCode::FORBIDDEN, message.into())
}
fn not_found(message: impl Into<String>) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, message.into())
}
fn internal(error: impl std::fmt::Display) -> ApiError {
    error!("request failed: {error}");
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Internal server error".to_owned(),
    )
}

fn db_error(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(ref database) = error {
        if database.is_unique_violation() {
            return ApiError(StatusCode::CONFLICT, "Resource already exists".to_owned());
        }
    }
    internal(error)
}

fn claims_from_token(token: &str, state: &AppState) -> ApiResult<Claims> {
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(state.secret.as_bytes()),
        &Validation::default(),
    )
    .map(|data| data.claims)
    .map_err(|_| unauthorized())
}

fn user_id(headers: &HeaderMap, state: &AppState) -> ApiResult<String> {
    let value = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(unauthorized)?;
    Ok(claims_from_token(value, state)?.sub)
}

async fn user_record(id: &str, state: &AppState) -> ApiResult<Value> {
    let row = sqlx::query(
        "SELECT id,email,full_name,role,is_active,boarding_stop_id,assigned_bus_id,phone,custom_boarding_lat,custom_boarding_lng FROM users WHERE id=$1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?
    .ok_or_else(|| not_found("User not found"))?;
    let is_active: bool = row.try_get("is_active").map_err(internal)?;
    if !is_active {
        return Err(unauthorized());
    }
    let assigned_bus_id: Option<i64> = row.try_get("assigned_bus_id").unwrap_or(None);
    let assigned_bus_number = if let Some(bus_id) = assigned_bus_id {
        sqlx::query("SELECT bus_number FROM buses WHERE id=$1")
            .bind(bus_id)
            .fetch_optional(&state.db)
            .await
            .map_err(db_error)?
            .and_then(|r| r.try_get::<String, _>("bus_number").ok())
    } else {
        None
    };
    let pinned_rows = sqlx::query("SELECT p.bus_id,COALESCE(p.bus_number,b.bus_number) AS bus_number,b.route_name FROM pinned_buses p LEFT JOIN buses b ON b.id=p.bus_id WHERE p.user_id=$1")
        .bind(id).fetch_all(&state.db).await.map_err(db_error)?;
    let pinned_buses: Vec<Value> = pinned_rows
        .iter()
        .map(|r| {
            json!({
                "bus_id": r.try_get::<Option<i64>,_>("bus_id").unwrap_or(None),
                "bus_number": r.try_get::<Option<String>,_>("bus_number").unwrap_or(None),
                "route_name": r.try_get::<Option<String>,_>("route_name").unwrap_or(None)
            })
        })
        .collect();
    Ok(json!({
        "id": row.try_get::<String,_>("id").unwrap_or_default(),
        "email": row.try_get::<String,_>("email").unwrap_or_default(),
        "full_name": row.try_get::<Option<String>,_>("full_name").unwrap_or(None),
        "role": row.try_get::<String,_>("role").unwrap_or_else(|_| "student".into()),
        "boarding_stop_id": row.try_get::<Option<i64>,_>("boarding_stop_id").unwrap_or(None),
        "assigned_bus_id": assigned_bus_id,
        "assigned_bus_number": assigned_bus_number,
        "phone": row.try_get::<Option<String>,_>("phone").unwrap_or(None),
        "pinned_buses": pinned_buses
    }))
}

async fn current_user(headers: &HeaderMap, state: &AppState) -> ApiResult<Value> {
    let id = user_id(headers, state)?;
    user_record(&id, state).await
}

fn role<'a>(user: &'a Value) -> &'a str {
    user.get("role").and_then(Value::as_str).unwrap_or("")
}

fn require_role(user: &Value, roles: &[&str]) -> ApiResult<()> {
    if roles.contains(&role(user)) {
        Ok(())
    } else {
        Err(forbidden("Not authorized"))
    }
}

fn issue_token(id: &str, state: &AppState) -> ApiResult<String> {
    let ttl = env::var("ACCESS_TOKEN_EXPIRE_MINUTES")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(525600);
    let claims = Claims {
        sub: id.to_owned(),
        exp: (Utc::now() + Duration::minutes(ttl)).timestamp() as usize,
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.secret.as_bytes()),
    )
    .map_err(internal)
}

mod database;
mod firebase;
mod routes;
mod server;

pub async fn run() {
    server::run().await;
}
