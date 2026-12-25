# Rust backend deployment on Railway

The root `Dockerfile` builds the modular Rust/Axum service. Railway uses
`railway.toml` to select that Dockerfile and health-check `/health`.

## 1. Create Railway services

1. Create a Railway project from this repository.
2. Add or keep the PostgreSQL service.
3. Confirm the Rust application service uses the repository root and root
   `railway.toml`; do not select the legacy Python backend.
4. If documents must survive redeploys, attach a Railway volume to the Rust
   application service and set its mount path to `/app/uploads`. Volume
   attachment is configured in Railway, not in `railway.toml`.

## 2. Configure application variables

Set these variables on the Rust application service:

| Variable | Required | Value |
|---|---:|---|
| `DATABASE_URL` | Yes | Reference the Railway PostgreSQL service's `DATABASE_URL`. |
| `SECRET_KEY` | Yes | A stable, private random string of at least 32 characters. |
| `ENVIRONMENT` | No | `production` |
| `SWAGGER_UI_ENABLED` | No | Leave unset to keep API docs disabled in production; set to `true` only when intentionally exposing them. |
| `UPLOADS_DIR` | No | `/app/uploads` (the Docker image default; omit to use it). |
| `FIREBASE_CREDENTIALS_BASE64` | No | Base64-encoded Firebase service-account JSON for FCM HTTP v1. |
| `FCM_PROJECT_ID` | No | Override the project ID from the service-account JSON if needed. |

Railway supplies `PORT`. Do not hard-code a production port. Never commit
`SECRET_KEY`, Firebase credentials, or a production database URL.

## 3. Database migration warning

The service tracks migration versions in PostgreSQL and runs each migration
only once. `0001_initial_schema.sql` creates the schema and upgrades legacy
PostgreSQL column types and constraints. `0002_student_location_upsert.sql`
keeps only the latest live location for each student so continuous sharing does
not grow the location table without bound. Back up an existing database and test
the first deployment against a disposable copy. Do not use the production
Railway database as a migration test database. Keep the Railway PostgreSQL
service attached to the project; the application does not store its database
inside the container.

## 4. Deploy and verify

Deploy through Railway, then check the service logs and request:

```text
GET https://<your-domain>/health
```

The health response reports the application and database status. Test login,
student/driver actions, uploads, and WebSockets with non-production accounts
before switching clients to the deployment.

For local development, the interactive Swagger UI is available at
`http://localhost:8000/docs/` by default. It is disabled by default when
`ENVIRONMENT=production`; set `SWAGGER_UI_ENABLED=true` only when you intend
to expose it. Use the **Authorize** button with the JWT returned by login.
Request body schemas are generic at present, and Swagger UI cannot exercise
persistent WebSocket connections.

The `/app/uploads` volume preserves files across deployments of one service.
Without that dashboard-configured volume, uploaded files live only in the
container and can disappear on redeploy. A volume is not shared storage between
multiple application instances; use one instance for file consistency or move
uploads to shared object storage before scaling horizontally. WebSocket events
are also process-local, so multiple instances do not share live events.

Before publishing the Flutter release, confirm its production `API_DOMAIN`
matches the Railway application domain. The app defaults to the existing
production hostname; if Railway assigned a different one, pass the hostname
without a scheme or `/api`, for example:

```text
flutter build appbundle --release --dart-define=API_DOMAIN=<your-domain>
```

## 5. Optional Firebase push

See [RAILWAY_FCM_DEPLOYMENT.md](./RAILWAY_FCM_DEPLOYMENT.md). Without Firebase
credentials, API and WebSocket notifications still operate, but push delivery
is unavailable.
