use super::*;

mod admin;
mod announcements;
mod auth;
mod buses_stops;
mod docs;
mod documents;
mod drivers;
mod feedback;
mod notifications;
mod predictions;
mod requests;
mod tracking;
mod tracking_notify;
mod websocket;

use admin::*;
use announcements::*;
use auth::*;
pub(super) use auth::{health, root};
use buses_stops::*;
pub(super) use docs::openapi_document;
use documents::*;
use drivers::*;
use feedback::*;
use predictions::*;
use requests::*;
use tracking::*;
use tracking_notify::*;
use websocket::*;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/me", get(auth_me))
        .route("/send-notification", post(send_notification))
        .route("/public-location", post(public_location))
        .route("/predictions", get(all_predictions))
        .route("/tracking/sync", post(sync_tracking))
        .route("/tracking/stop", post(stop_tracking))
        .route("/admin/buses", get(admin_buses))
        .route("/admin/locations", get(admin_locations))
        .route("/admin/stats", get(admin_stats))
        .route("/announcements/{id}", delete(delete_announcement))
        .route("/boarding_point_coords", post(set_boarding_coords))
        .route("/boarding_point", get(get_boarding_point))
        .route("/buses", get(list_buses).post(create_bus))
        .route("/buses/", get(list_buses).post(create_bus))
        .route(
            "/buses/{key}",
            get(get_bus).put(update_bus).delete(remove_bus),
        )
        .route("/buses/student/pinned-buses", get(pinned_buses))
        .route("/buses/{id}/location", get(bus_location))
        .route("/buses/{id}/pin", get(get_pin).post(pin).delete(unpin))
        .route("/buses/{id}/start_tracking", post(start_tracking))
        .route("/buses/public-location", post(public_location))
        .route(
            "/buses/public-location/{id}",
            delete(delete_public_location),
        )
        .route("/buses/{id}/live_location", get(driver_location_ws))
        .route("/students/me", get(student_me))
        .route(
            "/students/me/boarding_stop",
            get(student_stop).put(set_student_stop_query),
        )
        .route("/students/me/boarding_stop/{id}", put(set_student_stop))
        .route(
            "/students/me/boarding-confirmations",
            get(boarding_confirmations),
        )
        .route(
            "/students/me/boarding-confirmations/{bus_id}",
            post(confirm_boarding),
        )
        .route("/students/me/predictions", get(student_prediction))
        .route("/students/pin-bus", post(pin_bus_number))
        .route("/students/unpin-bus", post(unpin_bus_number))
        .route(
            "/announcements",
            get(announcements).post(create_announcement),
        )
        .route(
            "/announcements/",
            get(announcements).post(create_announcement),
        )
        .route("/announcements/{id}/dismiss", delete(dismiss_announcement))
        .route("/stops", get(stops))
        .route("/stops/", get(stops))
        .route("/stops/search", get(search_stops))
        .route("/stops/predictions", get(coordinate_predictions))
        .route("/stops/{id}", get(get_stop))
        .route("/stops/{id}/predictions", get(stop_predictions))
        .route("/drivers", get(drivers))
        .route("/drivers/", get(drivers))
        .route("/drivers/me", get(driver_me))
        .route("/drivers/{id}", get(get_driver).put(update_driver))
        .route("/drivers/{id}/assign-bus/{bus_id}", post(assign_bus))
        .route("/drivers/{id}/bus", get(driver_bus))
        .route("/device-token", post(register_device_token))
        .route("/notifications/device-token", post(register_device_token))
        .route("/requests", get(requests).post(create_request))
        .route("/requests/", get(requests).post(create_request))
        .route("/requests/{id}", delete(delete_request))
        .route("/requests/{id}/status", post(update_request_status))
        .route("/requests/{id}/status/", post(update_request_status))
        .route("/feedback", get(feedback).post(create_feedback))
        .route("/feedback/", get(feedback).post(create_feedback))
        .route("/feedback/{id}", delete(delete_feedback))
        .route("/feedback/{id}/reply", post(reply_feedback))
        .route("/feedback/{id}/reply/", post(reply_feedback))
        .route("/documents", get(documents))
        .route("/documents/", get(documents))
        .route("/documents/upload", post(upload_document))
        .route("/documents/{id}", get(get_document).delete(delete_document))
        .route("/documents/{id}/download", get(download_document))
        .route("/documents/{id}/file", get(download_document))
        .route("/documents/{id}/dismiss", delete(dismiss_document))
        .route("/tracking/sessions", post(create_session))
        .route(
            "/tracking/sessions/{id}",
            get(get_session).put(update_session),
        )
        .route("/tracking/sessions/{id}/complete", post(complete_session))
        .route("/tracking/sessions/student/{id}", get(student_sessions))
        .route("/tracking/sessions/bus/{id}", get(bus_sessions))
        .route("/tracking/locations", post(record_location))
        .route("/tracking/locations/latest/{id}", get(latest_location))
        .route("/tracking/locations/all-latest", get(all_latest_locations))
        .route("/tracking/locations/active", get(active_locations))
        .route("/tracking/locations/history/{id}", get(location_history))
        .route("/tracking/routes/{id}", get(bus_route))
        .route("/tracking/stats/bus/{id}", get(bus_stats))
        .route("/ws/location/{id}", get(location_ws))
        .route("/ws/stop-prediction-live", get(prediction_ws))
        .route("/ws", get(general_ws))
        .route("/ws/location/update", post(ws_location_update))
        .route("/ws/stats", get(ws_stats))
        .route("/ws/bus/{id}/info", get(ws_bus_info))
        .route("/ws/user/{id}/buses", get(ws_user_buses))
}
