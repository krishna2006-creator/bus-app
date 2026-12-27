use super::*;
use serde_json::{json, Map};
use utoipa::openapi::OpenApi;

const ENDPOINTS: &[(&str, &str, bool, bool)] = &[
    ("/", "get", false, false),
    ("/health", "get", false, false),
    ("/auth/register", "post", false, true),
    ("/auth/login", "post", false, true),
    ("/auth/me", "get", true, false),
    ("/send-notification", "post", true, true),
    ("/public-location", "post", true, true),
    ("/predictions", "get", false, false),
    ("/tracking/sync", "post", true, true),
    ("/tracking/stop", "post", true, true),
    ("/admin/buses", "get", true, false),
    ("/admin/locations", "get", true, false),
    ("/admin/stats", "get", true, false),
    ("/announcements/{id}", "delete", true, false),
    ("/boarding_point_coords", "post", true, true),
    ("/boarding_point", "get", true, false),
    ("/buses", "get", false, false),
    ("/buses", "post", true, true),
    ("/buses/{key}", "get", false, false),
    ("/buses/{key}", "put", true, true),
    ("/buses/{key}", "delete", true, false),
    ("/buses/student/pinned-buses", "get", true, false),
    ("/buses/{id}/location", "get", true, false),
    ("/buses/{id}/pin", "get", true, false),
    ("/buses/{id}/pin", "post", true, true),
    ("/buses/{id}/pin", "delete", true, false),
    ("/buses/{id}/start_tracking", "post", true, true),
    ("/buses/public-location", "post", true, true),
    ("/buses/public-location/{id}", "delete", true, false),
    ("/buses/{id}/live_location", "get", true, false),
    ("/students/me", "get", true, false),
    ("/students/me/boarding_stop", "get", true, false),
    ("/students/me/boarding_stop", "put", true, true),
    ("/students/me/boarding_stop/{id}", "put", true, true),
    ("/students/me/boarding-confirmations", "get", true, false),
    (
        "/students/me/boarding-confirmations/{bus_id}",
        "post",
        true,
        true,
    ),
    ("/students/me/predictions", "get", true, false),
    ("/students/pin-bus", "post", true, true),
    ("/students/unpin-bus", "post", true, true),
    ("/announcements", "get", false, false),
    ("/announcements", "post", true, true),
    ("/announcements/{id}/dismiss", "delete", true, false),
    ("/stops", "get", false, false),
    ("/stops/search", "get", false, false),
    ("/stops/predictions", "get", false, false),
    ("/stops/{id}", "get", false, false),
    ("/stops/{id}/predictions", "get", false, false),
    ("/drivers", "get", true, false),
    ("/drivers/me", "get", true, false),
    ("/drivers/{id}", "get", true, false),
    ("/drivers/{id}", "put", true, true),
    ("/drivers/{id}/assign-bus/{bus_id}", "post", true, false),
    ("/drivers/{id}/bus", "get", true, false),
    ("/device-token", "post", true, true),
    ("/notifications/device-token", "post", true, true),
    ("/requests", "get", true, false),
    ("/requests", "post", true, true),
    ("/requests/{id}", "delete", true, false),
    ("/requests/{id}/status", "post", true, true),
    ("/feedback", "get", true, false),
    ("/feedback", "post", true, true),
    ("/feedback/{id}", "delete", true, false),
    ("/feedback/{id}/reply", "post", true, true),
    ("/documents", "get", true, false),
    ("/documents/upload", "post", true, true),
    ("/documents/{id}", "get", true, false),
    ("/documents/{id}", "delete", true, false),
    ("/documents/{id}/download", "get", true, false),
    ("/documents/{id}/dismiss", "delete", true, false),
    ("/tracking/sessions", "post", true, true),
    ("/tracking/sessions/{id}", "get", true, false),
    ("/tracking/sessions/{id}", "put", true, true),
    ("/tracking/sessions/{id}/complete", "post", true, false),
    ("/tracking/sessions/student/{id}", "get", true, false),
    ("/tracking/sessions/bus/{id}", "get", true, false),
    ("/tracking/locations", "post", true, true),
    ("/tracking/locations/latest/{id}", "get", true, false),
    ("/tracking/locations/all-latest", "get", true, false),
    ("/tracking/locations/active", "get", true, false),
    ("/tracking/locations/history/{id}", "get", true, false),
    ("/tracking/routes/{id}", "get", true, false),
    ("/tracking/stats/bus/{id}", "get", true, false),
    ("/ws/location/{id}", "get", true, false),
    ("/ws/stop-prediction-live", "get", true, false),
    ("/ws", "get", true, false),
    ("/ws/location/update", "post", true, true),
    ("/ws/stats", "get", true, false),
    ("/ws/bus/{id}/info", "get", true, false),
    ("/ws/user/{id}/buses", "get", true, false),
];

pub(crate) fn openapi_document() -> OpenApi {
    let mut paths = Map::new();
    for (path, method, protected, has_body) in ENDPOINTS {
        let item = paths.entry((*path).to_owned()).or_insert_with(|| json!({}));
        let operation = item
            .as_object_mut()
            .expect("OpenAPI path item is an object")
            .entry((*method).to_owned())
            .or_insert_with(|| json!({}));
        let path_parameters: Vec<Value> = path
            .split('/')
            .filter_map(|segment| {
                let name = segment.strip_prefix('{')?.strip_suffix('}')?;
                Some(json!({
                    "name": name,
                    "in": "path",
                    "required": true,
                    "schema": {"type": "string"}
                }))
            })
            .collect();
        let tag = path
            .trim_start_matches('/')
            .split('/')
            .next()
            .unwrap_or("API");
        let operation_object = operation
            .as_object_mut()
            .expect("OpenAPI operation is an object");
        operation_object.insert(
            "tags".to_owned(),
            json!([tag.replace('_', " ").to_uppercase()]),
        );
        operation_object.insert(
            "summary".to_owned(),
            json!(format!("{} {}", method.to_uppercase(), path)),
        );
        operation_object.insert(
            "responses".to_owned(),
            json!({
                "200": {"description": "Request completed successfully"},
                "default": {"description": "Error response"}
            }),
        );
        if *path == "/auth/register" {
            operation_object.insert("security".to_owned(), json!([{}, {"BearerAuth": []}]));
        }
        if *path == "/" || *path == "/health" {
            operation_object.insert("servers".to_owned(), json!([{"url": "/"}]));
        }
        if !path_parameters.is_empty() {
            operation_object.insert("parameters".to_owned(), json!(path_parameters));
        }
        if *protected {
            operation_object.insert("security".to_owned(), json!([{"BearerAuth": []}]));
        }
        if *has_body {
            let request_content = if *path == "/auth/login" {
                json!({
                    "application/json": {
                        "schema": {
                            "type": "object",
                            "required": ["username", "password"],
                            "properties": {
                                "username": {
                                    "type": "string",
                                    "description": "Existing account ID or email address."
                                },
                                "password": {"type": "string", "format": "password"}
                            },
                            "example": {
                                "username": "student@example.com",
                                "password": "your-password"
                            }
                        }
                    }
                })
            } else if *path == "/auth/register" {
                json!({
                    "application/json": {
                        "schema": {
                            "type": "object",
                            "required": ["email", "password"],
                            "properties": {
                                "email": {"type": "string", "format": "email"},
                                "password": {"type": "string", "format": "password"},
                                "full_name": {"type": "string"},
                                "role": {
                                    "type": "string",
                                    "enum": ["admin", "student", "staff", "driver"],
                                    "default": "student",
                                    "description": "Students may self-register. Creating admin, staff, or driver accounts requires an authenticated admin JWT."
                                },
                                "phone": {"type": "string"}
                            },
                            "example": {
                                "email": "student@example.com",
                                "password": "choose-a-password",
                                "full_name": "Student Name",
                                "role": "student",
                                "phone": "9876543210"
                            }
                        }
                    }
                })
            } else if *path == "/documents/upload" {
                json!({
                    "multipart/form-data": {
                        "schema": {
                            "type": "object",
                            "required": ["name", "file"],
                            "properties": {
                                "name": {"type": "string"},
                                "description": {"type": "string"},
                                "category": {"type": "string"},
                                "file": {"type": "string", "format": "binary"}
                            }
                        }
                    }
                })
            } else {
                json!({
                    "application/json": {
                        "schema": {
                            "type": "object",
                            "additionalProperties": true
                        }
                    }
                })
            };
            operation_object.insert(
                "requestBody".to_owned(),
                json!({
                    "required": true,
                    "content": request_content
                }),
            );
        }
        if path.starts_with("/ws") || path.ends_with("/live_location") {
            operation_object.insert(
                "description".to_owned(),
                json!("WebSocket endpoint. Swagger UI cannot test persistent WebSocket connections; use a WebSocket client."),
            );
        }
    }

    serde_json::from_value(json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Bus Tracking API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Rust/Axum backend API. Click Authorize and enter an existing account ID or email and password to obtain a JWT. The JWT identifies the account; authorization roles are loaded from the account in the database. Student accounts may self-register; creating admin, staff, or driver accounts requires an authenticated administrator."
        },
        "servers": [{"url": "/api", "description": "Rust API"}],
        "paths": paths,
        "components": {
            "securitySchemes": {
                "BearerAuth": {
                    "type": "oauth2",
                    "flows": {
                        "password": {
                            "tokenUrl": "/api/auth/login",
                            "scopes": {}
                        }
                    }
                }
            }
        }
    }))
    .expect("generated OpenAPI document is valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openapi_lists_registered_routes_and_jwt_auth() {
        let document = openapi_document();
        let value = serde_json::to_value(document).expect("serialize OpenAPI document");
        assert!(value["paths"]["/auth/login"]["post"].is_object());
        assert_eq!(
            value["paths"]["/tracking/sessions/{id}"]["put"]["security"][0]["BearerAuth"],
            json!([])
        );
        assert_eq!(
            value["components"]["securitySchemes"]["BearerAuth"]["type"],
            "oauth2"
        );
        assert_eq!(
            value["components"]["securitySchemes"]["BearerAuth"]["flows"]["password"]["tokenUrl"],
            "/api/auth/login"
        );
        assert_eq!(value["servers"][0]["url"], "/api");
    }

    #[test]
    fn auth_operations_document_login_fields_and_student_only_registration() {
        let document =
            serde_json::to_value(openapi_document()).expect("serialize OpenAPI document");
        let login = &document["paths"]["/auth/login"]["post"]["requestBody"]["content"]
            ["application/json"]["schema"];
        assert_eq!(login["required"], json!(["username", "password"]));
        assert_eq!(login["properties"]["username"]["type"], "string");
        assert_eq!(login["properties"]["password"]["format"], "password");

        let register = &document["paths"]["/auth/register"]["post"]["requestBody"]["content"]
            ["application/json"]["schema"];
        assert_eq!(register["required"], json!(["email", "password"]));
        assert_eq!(
            register["properties"]["role"]["enum"],
            json!(["admin", "student", "staff", "driver"])
        );
    }
}
