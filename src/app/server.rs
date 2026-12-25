use super::*;
use utoipa_swagger_ui::SwaggerUi;

pub async fn run() {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();
    if env::var("SECRET_KEY").unwrap_or_default().len() < 32 {
        panic!("SECRET_KEY must be configured and at least 32 characters long");
    }
    let database_url = env::var("DATABASE_URL").expect("DATABASE_URL must point to PostgreSQL");
    let is_postgres = database_url.starts_with("postgres://")
        || database_url.starts_with("postgresql://")
        || database_url.starts_with("postgresql+");
    if !is_postgres {
        panic!("DATABASE_URL must use PostgreSQL");
    }
    let connect_url = database_url
        .split_once("://")
        .filter(|(scheme, _)| scheme.starts_with("postgresql+"))
        .map(|(_, address)| format!("postgres://{address}"))
        .unwrap_or_else(|| database_url.clone());
    let db = PgPoolOptions::new()
        .max_connections(
            env::var("DATABASE_MAX_CONNECTIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(10),
        )
        .connect(&connect_url)
        .await
        .unwrap_or_else(|e| panic!("cannot connect to configured database: {e}"));
    database::migrate(&db)
        .await
        .expect("database migration failed");
    let uploads = PathBuf::from(env::var("UPLOADS_DIR").unwrap_or_else(|_| "uploads".into()));
    fs::create_dir_all(&uploads)
        .await
        .expect("create uploads directory");
    let (events, _) = broadcast::channel(256);
    let state = AppState {
        db,
        secret: Arc::new(env::var("SECRET_KEY").expect("SECRET_KEY validated")),
        environment: Arc::new(env::var("ENVIRONMENT").unwrap_or_else(|_| "development".into())),
        uploads: Arc::new(uploads.clone()),
        events,
        prediction_phases: Arc::new(Mutex::new(HashMap::new())),
    };
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any)
        .allow_credentials(false);
    let api = routes::router();
    let mut app = Router::new()
        .route("/", get(routes::root))
        .route("/health", get(routes::health))
        .nest("/api", api)
        .nest_service("/uploads", ServeDir::new(uploads))
        .nest_service("/api/uploads", ServeDir::new((*state.uploads).clone()))
        .layer(DefaultBodyLimit::max(32 * 1024 * 1024))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state);
    let swagger_enabled = env::var("SWAGGER_UI_ENABLED")
        .map(|value| value.eq_ignore_ascii_case("true"))
        .unwrap_or_else(|_| {
            env::var("ENVIRONMENT")
                .map(|value| !value.eq_ignore_ascii_case("production"))
                .unwrap_or(true)
        });
    if swagger_enabled {
        app = app.merge(SwaggerUi::new("/docs").url("/openapi.json", routes::openapi_document()));
        info!("Swagger UI enabled at /docs/");
    }
    let addr: SocketAddr = format!(
        "{}:{}",
        env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into()),
        env::var("PORT").unwrap_or_else(|_| "8000".into())
    )
    .parse()
    .expect("valid server address");
    info!("Rust bus-tracking backend listening on {addr}");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind server port");
    axum::serve(listener, app).await.expect("serve application");
}
