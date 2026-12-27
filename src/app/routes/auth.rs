use super::super::*;

pub(crate) async fn root() -> Html<&'static str> {
    Html("<!doctype html><title>Agni Bus Tracking API</title><h1>Agni College of Technology Bus Tracker</h1><p>The Rust backend server is running successfully.</p><p>Status: Online</p>")
}

pub(crate) async fn health(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    match sqlx::query("SELECT 1").execute(&state.db).await {
        Ok(_) => (
            StatusCode::OK,
            Json(json!({
                "status": "ok",
                "environment": state.environment.as_str(),
                "database": "ok"
            })),
        ),
        Err(error) => {
            tracing::error!("health check database query failed: {error}");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "status": "degraded",
                    "environment": state.environment.as_str(),
                    "database": "unavailable"
                })),
            )
        }
    }
}

#[derive(Deserialize)]
pub(super) struct RegisterBody {
    email: String,
    password: String,
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default = "student_role")]
    role: String,
    #[serde(default)]
    phone: Option<String>,
}
pub(super) fn student_role() -> String {
    "student".into()
}

pub(super) async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterBody>,
) -> ApiResult<Json<Value>> {
    if body.email.trim().is_empty() || body.password.is_empty() {
        return Err(bad_request("Email and password are required"));
    }
    let requested_role = normalize_registration_role(&body.role)?;
    if requested_role != "student" {
        require_role(&current_user(&headers, &state).await?, &["admin"])?;
    }
    let id = body
        .email
        .split('@')
        .next()
        .unwrap_or(&body.email)
        .to_owned();
    let existing = sqlx::query("SELECT id FROM users WHERE email=$1 OR id=$2")
        .bind(&body.email)
        .bind(&id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    if existing.is_some() {
        return Err(bad_request("User with this email or ID already exists"));
    }
    let password_hash = bcrypt::hash(&body.password, bcrypt::DEFAULT_COST).map_err(internal)?;
    sqlx::query("INSERT INTO users (id,email,hashed_password,full_name,role,phone) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(&id).bind(&body.email).bind(password_hash).bind(body.full_name).bind(&requested_role).bind(body.phone)
        .execute(&state.db).await.map_err(db_error)?;
    Ok(Json(
        json!({"access_token": issue_token(&id, &state)?, "token_type": "bearer"}),
    ))
}

fn normalize_registration_role(role: &str) -> ApiResult<String> {
    let role = role.trim().to_ascii_lowercase();
    match role.as_str() {
        "admin" | "staff" | "student" | "driver" => Ok(role),
        _ => Err(bad_request("role must be admin, staff, student, or driver")),
    }
}

#[derive(Deserialize)]
struct LoginBody {
    username: Option<String>,
    email: Option<String>,
    user_id: Option<String>,
    password: Option<String>,
}

pub(super) async fn login(
    State(state): State<AppState>,
    request: axum::extract::Request,
) -> ApiResult<Json<Value>> {
    let is_json = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .contains("application/json");
    let body = axum::body::to_bytes(request.into_body(), 1024 * 1024)
        .await
        .map_err(|_| bad_request("Invalid login body"))?;
    let (username, password) = if is_json {
        let body: LoginBody =
            serde_json::from_slice(&body).map_err(|_| bad_request("Invalid login body"))?;
        (body.username.or(body.email).or(body.user_id), body.password)
    } else {
        let form: HashMap<String, String> =
            url::form_urlencoded::parse(&body).into_owned().collect();
        (form.get("username").cloned(), form.get("password").cloned())
    };
    let username = username
        .filter(|v| !v.is_empty())
        .ok_or_else(|| bad_request("Username and password are required"))?;
    let password = password
        .filter(|v| !v.is_empty())
        .ok_or_else(|| bad_request("Username and password are required"))?;
    let row = sqlx::query("SELECT id,hashed_password,is_active FROM users WHERE email=$1 OR id=$1")
        .bind(&username)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    let Some(row) = row else {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Incorrect ID/Email or password".into(),
        ));
    };
    let id: String = row.try_get("id").map_err(internal)?;
    let hash: String = row.try_get("hashed_password").map_err(internal)?;
    let active: bool = row.try_get("is_active").unwrap_or(true);
    if !active || !bcrypt::verify(&password, &hash).unwrap_or(false) {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Incorrect ID/Email or password".into(),
        ));
    }
    Ok(Json(
        json!({"access_token": issue_token(&id, &state)?, "token_type": "bearer"}),
    ))
}

pub(super) async fn auth_me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    Ok(Json(current_user(&headers, &state).await?))
}

#[cfg(test)]
mod tests {
    use super::normalize_registration_role;

    #[test]
    fn registration_accepts_and_normalizes_supported_roles() {
        for role in ["admin", "staff", "student", "driver"] {
            assert_eq!(normalize_registration_role(role).unwrap(), role);
        }
        assert_eq!(normalize_registration_role(" ADMIN ").unwrap(), "admin");
    }

    #[test]
    fn registration_rejects_unknown_roles() {
        assert!(normalize_registration_role("superuser").is_err());
    }
}
