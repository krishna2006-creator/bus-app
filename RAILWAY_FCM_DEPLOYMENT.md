# Firebase Cloud Messaging on Railway

The Rust backend sends push notifications through the Firebase Cloud Messaging
HTTP v1 API using a service account. It does not require the Firebase Admin SDK
or a legacy FCM server key.

## Configure credentials

1. Create/download a service-account JSON file from the correct Firebase
   project. Keep the file private and out of Git.
2. Encode the file as one base64 string. In PowerShell:

   ```powershell
   [Convert]::ToBase64String([IO.File]::ReadAllBytes("path\to\service-account.json"))
   ```

3. Add the result to the Railway application service as the secret variable
   `FIREBASE_CREDENTIALS_BASE64`.
4. Optionally set `FCM_PROJECT_ID` if the intended Firebase project differs
   from the `project_id` inside the JSON.

The backend also accepts raw JSON using `FIREBASE_CREDENTIALS_JSON` or
`FIREBASE_KEY`, and a private file path using `FIREBASE_CREDENTIALS_PATH`.
Prefer the base64 secret variable on Railway. Never put credential values in
source code, logs, or deployment documentation.

## Notification routes

Device tokens are registered for the authenticated user at
`POST /api/notifications/device-token`. Announcements, new documents, feedback,
and request status changes send WebSocket events and attempt push delivery
where a user's push setting and registered token allow it.

`POST /api/send-notification` is restricted to authenticated administrators.
Do not test it with a real user's token in production; verify delivery in a
staging Firebase project first. A failed FCM delivery is reported in the
application logs and as an HTTP error response.

If FCM is not configured, the backend remains usable; push attempts will be
logged as unavailable.
