# Production plan for the bus tracking app

## Roles
- admin
- staff
- student
- driver

## Core requirements
- Authentication with role-based access
- Live location sharing from drivers
- Real-time viewing for students/staff/admin
- Push-style notifications through WebSocket and local notifications
- Admin controls for buses, routes, users, and announcements

## Backend stack
- Rust with Axum and SQLx
- PostgreSQL for local development and production
- WebSockets for real-time location updates
- PostgreSQL schema migrations in `../migrations/`

The Rust crate lives at the repository root. Start locally with `cargo run` after
copying `.env.example` to `.env` and configuring a PostgreSQL `DATABASE_URL` and
a `SECRET_KEY` of at least 32 characters. Docker Compose builds the Rust service
from the root `Dockerfile`.

## Next steps
1. Connect announcement, document, and request workflows to Firebase push delivery.
2. Move WebSocket event delivery to shared infrastructure before running multiple instances.
3. Deploy the Rust service behind HTTPS and configure its PostgreSQL, Firebase, and upload volumes.
4. Run end-to-end driver-to-student tracking tests on real devices.
