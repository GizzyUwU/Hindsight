//! Your profile and your computers, for the app's Settings: each route passes the request on
//! to the server with this computer's key and hands back what the server said, its errors in
//! its own words (`{"error": "..."}`).

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::Router;
use uuid::Uuid;

use crate::api::AppState;
use crate::config::Device;
use crate::sync;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/profile", get(get_profile).patch(patch_profile))
        .route("/v1/profile/slack", post(post_slack))
        .route("/v1/devices", get(get_devices))
        .route(
            "/v1/devices/{id}",
            patch(patch_device).delete(delete_device),
        )
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(serde_json::json!({ "error": message }))).into_response()
}

/// Send `body` to the server's `path` as this computer and answer with its reply.
async fn forward(s: &AppState, method: Method, path: &str, body: Option<Bytes>) -> Response {
    let Some(device) = Device::load(&s.cfg) else {
        return error(StatusCode::CONFLICT, "Sign in to change your account.");
    };
    let client = match sync::client_with_timeout(std::time::Duration::from_secs(15)) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("http client: {e:#}");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
    };
    let mut req = client
        .request(method, format!("{}{path}", device.server_url))
        .bearer_auth(&device.api_key);
    if let Some(b) = body {
        req = req.header(header::CONTENT_TYPE, "application/json").body(b);
    }
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("{path}: {e:#}");
            return error(
                StatusCode::BAD_GATEWAY,
                "Couldn’t reach the Hindsight server. Check your connection.",
            );
        }
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let bytes = resp.bytes().await.unwrap_or_default();
    if status.is_success() && path == "/api/v1/me" {
        keep_username(s, &device, &bytes);
    }
    if bytes.is_empty() {
        return status.into_response();
    }
    (status, [(header::CONTENT_TYPE, "application/json")], bytes).into_response()
}

/// A username changed in Settings (here or on the website) reaches this computer's device
/// file, so the status and the CLI show the new one.
fn keep_username(s: &AppState, device: &Device, profile: &[u8]) {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(profile) else {
        return;
    };
    let Some(name) = v["username"].as_str() else {
        return;
    };
    if name != device.username {
        let mut d = device.clone();
        d.username = name.to_string();
        if let Err(e) = d.save(&s.cfg) {
            tracing::warn!("could not save the new username: {e:#}");
        }
    }
}

async fn get_profile(State(s): State<AppState>) -> Response {
    forward(&s, Method::GET, "/api/v1/me", None).await
}

async fn patch_profile(State(s): State<AppState>, body: Bytes) -> Response {
    forward(&s, Method::PATCH, "/api/v1/me", Some(body)).await
}

async fn post_slack(State(s): State<AppState>) -> Response {
    forward(&s, Method::POST, "/api/v1/me/slack", None).await
}

async fn get_devices(State(s): State<AppState>) -> Response {
    forward(&s, Method::GET, "/api/v1/devices", None).await
}

async fn patch_device(State(s): State<AppState>, Path(id): Path<Uuid>, body: Bytes) -> Response {
    forward(
        &s,
        Method::PATCH,
        &format!("/api/v1/devices/{id}"),
        Some(body),
    )
    .await
}

async fn delete_device(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    forward(&s, Method::DELETE, &format!("/api/v1/devices/{id}"), None).await
}
