//! Local HTTP API. Bound to 127.0.0.1 only and protected by the token file.
//!
//! Native routes live under `/v1`; the WakaTime-compatible routes live under
//! `/api/v1/users/current/...` so editor plugins can use `api_url = http://127.0.0.1:5292/api`
//! and the contents of `local-token` as their API key.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{Duration, Utc};
use hindsight_core::api::{
    ByteNextResponse, ByteQuestion, CheckinRequest, DaemonStatus, NoteRequest, Recap, SnoozeRequest,
};
use hindsight_core::event::CheckinKind;
use hindsight_core::{Event, EventKind, EventMeta, Source};
use uuid::Uuid;

use crate::config::{Config, Device};
use crate::db::Db;
use crate::{byte, recap, wakatime};

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub token: Arc<str>,
    pub cfg: Arc<Config>,
    pub started: Instant,
}

/// Errors surfaced to API clients. Internal details are logged, not returned.
pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        ApiError(StatusCode::BAD_REQUEST, msg.into())
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!("internal error: {e:#}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "internal error".into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/v1/status", get(status))
        .route("/v1/events", post(post_events))
        .route("/v1/checkins", post(post_checkin))
        .route("/v1/notes", post(post_note))
        .route("/v1/snapshot", post(post_snapshot))
        .route("/v1/snooze", post(post_snooze))
        .route("/v1/recap/today", get(get_recap))
        .route("/v1/byte/next", get(byte_next))
        .merge(wakatime::routes())
        .layer(middleware::from_fn_with_state(state.clone(), auth))
        .with_state(state)
}

// ---- auth -----------------------------------------------------------------------

fn ct_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

/// Accepts `Authorization: Bearer <token>` and WakaTime's `Authorization: Basic base64(<token>)`.
pub fn check_auth(header_value: &str, token: &str) -> bool {
    if let Some(t) = header_value.strip_prefix("Bearer ") {
        return ct_eq(t.trim(), token);
    }
    if let Some(b) = header_value.strip_prefix("Basic ") {
        let Ok(raw) = STANDARD.decode(b.trim()) else {
            return false;
        };
        let Ok(decoded) = String::from_utf8(raw) else {
            return false;
        };
        // wakatime-cli sends the bare key; generic clients may send `user:key` or `key:`.
        let candidate = match decoded.split_once(':') {
            Some((_, pass)) if !pass.is_empty() => pass,
            Some((user, _)) => user,
            None => decoded.as_str(),
        };
        return ct_eq(candidate, token);
    }
    false
}

async fn auth(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let ok = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| check_auth(v, &state.token));
    if ok {
        next.run(req).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "unauthorized" })),
        )
            .into_response()
    }
}

// ---- handlers ---------------------------------------------------------------------

async fn status(State(s): State<AppState>) -> ApiResult<DaemonStatus> {
    Ok(Json(build_status(
        &s.db,
        &s.cfg,
        s.started.elapsed().as_secs(),
    )?))
}

pub fn build_status(db: &Db, cfg: &Config, uptime_s: u64) -> anyhow::Result<DaemonStatus> {
    let device = Device::load(cfg);
    Ok(DaemonStatus {
        version: env!("CARGO_PKG_VERSION").to_string(),
        uptime_s,
        event_count: db.event_count()?,
        pending_events: db.pending_count()?,
        chain_head: db.chain_head()?,
        last_sync_at: db.last_sync_at()?,
        logged_in: device.is_some(),
        slack_id: device.as_ref().and_then(|d| d.slack_id.clone()),
        username: device.map(|d| d.username),
        snoozed_until: db.kv_get_ms("snoozed_until")?.filter(|s| *s > Utc::now()),
        attention_window_s: cfg.attention_seconds,
    })
}

/// Accept externally produced events (other adapters). Validated against the schema:
/// the privacy-safe `EventMeta` rejects unknown fields.
async fn post_events(
    State(s): State<AppState>,
    Json(events): Json<Vec<Event>>,
) -> ApiResult<serde_json::Value> {
    if events.len() > 1000 {
        return Err(ApiError::bad_request(
            "too many events in one request (max 1000)",
        ));
    }
    for e in &events {
        s.db.insert_event(e)?;
    }
    Ok(Json(serde_json::json!({ "accepted": events.len() })))
}

/// How far back a check-in looks for the project you were last working in.
pub const PROJECT_LOOKBACK_MIN: i64 = 30;

fn checkin_event(db: &Db, kind: CheckinKind, text: &str) -> anyhow::Result<Event> {
    let hasher = db.hasher()?;
    let mut meta: EventMeta = hasher.prompt_meta(text, None);
    meta.checkin_kind = Some(kind);
    let now = Utc::now();
    // The desktop app has no notion of a project, so attribute the check-in to the most
    // recent one. Otherwise time earned by answering Byte would show as "Unknown project".
    let project = db.recent_project(now - Duration::minutes(PROJECT_LOOKBACK_MIN))?;
    Ok(Event::new(now, Source::Desktop, EventKind::CheckinAnswered)
        .with_project(project)
        .with_meta(meta))
}

/// Answer (or skip) one of Byte's questions. A skip earns no time: it is recorded only
/// so Byte does not ask again within the same window.
async fn post_checkin(
    State(s): State<AppState>,
    Json(req): Json<CheckinRequest>,
) -> ApiResult<serde_json::Value> {
    s.db.kv_set_ms("last_asked_at", Utc::now())?;
    if req.skipped || req.answer.trim().is_empty() {
        return Ok(Json(serde_json::json!({ "recorded": false })));
    }
    let event = checkin_event(&s.db, CheckinKind::Question, &req.answer)?;
    s.db.insert_event(&event)?;
    Ok(Json(serde_json::json!({ "recorded": true })))
}

async fn post_note(
    State(s): State<AppState>,
    Json(req): Json<NoteRequest>,
) -> ApiResult<serde_json::Value> {
    if req.text.trim().is_empty() {
        return Err(ApiError::bad_request("note is empty"));
    }
    s.db.insert_event(&checkin_event(&s.db, CheckinKind::Note, &req.text)?)?;
    Ok(Json(serde_json::json!({ "recorded": true })))
}

/// A manual marker that says "I am here and working". No screen capture, ever.
async fn post_snapshot(State(s): State<AppState>) -> ApiResult<serde_json::Value> {
    s.db.insert_event(&checkin_event(&s.db, CheckinKind::Snapshot, "")?)?;
    Ok(Json(serde_json::json!({ "recorded": true })))
}

async fn post_snooze(
    State(s): State<AppState>,
    Json(req): Json<SnoozeRequest>,
) -> ApiResult<serde_json::Value> {
    let minutes = i64::from(req.minutes.min(24 * 60));
    let until = Utc::now() + Duration::minutes(minutes);
    s.db.kv_set_ms("snoozed_until", until)?;
    Ok(Json(serde_json::json!({ "snoozed_until": until })))
}

async fn get_recap(State(s): State<AppState>) -> ApiResult<Recap> {
    Ok(Json(recap::today(&s.db, &s.cfg.attention(), Utc::now())?))
}

async fn byte_next(State(s): State<AppState>) -> ApiResult<ByteNextResponse> {
    let now = Utc::now();
    let window = byte::ask_window();
    let recent = s.db.events_since(now - Duration::hours(1))?;
    let ctx = byte::Context {
        now,
        window,
        last_human: byte::last_human_signal(&recent),
        run_active: byte::run_active(&recent, now, window),
        snoozed_until: s.db.kv_get_ms("snoozed_until")?,
        last_asked: s.db.kv_get_ms("last_asked_at")?,
    };
    if !byte::should_ask(&ctx) {
        return Ok(Json(ByteNextResponse { question: None }));
    }

    let counter: u64 =
        s.db.kv_get("question_counter")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
    s.db.kv_set("question_counter", &(counter + 1).to_string())?;
    s.db.kv_set_ms("last_asked_at", now)?;
    let (text, mood) = byte::pick_question(counter);
    let project = recent.iter().rev().find_map(|e| e.project.clone());
    Ok(Json(ByteNextResponse {
        question: Some(ByteQuestion {
            id: Uuid::now_v7(),
            text: text.to_string(),
            mood: mood.to_string(),
            project,
        }),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn app() -> Router {
        app_with_db().0
    }

    fn app_with_db() -> (Router, Db) {
        let cfg = Config {
            data_dir: std::env::temp_dir(),
            port: 0,
            server_url: "http://localhost".into(),
            attention_seconds: 90,
        };
        let db = Db::open_in_memory().unwrap();
        let router = router(AppState {
            db: db.clone(),
            token: Arc::from(TOKEN),
            cfg: Arc::new(cfg),
            started: Instant::now(),
        });
        (router, db)
    }

    fn req(method: &str, uri: &str, auth: Option<&str>, body: &str) -> Request<Body> {
        let mut b = Request::builder().method(method).uri(uri);
        if let Some(a) = auth {
            b = b.header(header::AUTHORIZATION, a);
        }
        b.header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[test]
    fn auth_accepts_bearer_and_basic() {
        assert!(check_auth(&format!("Bearer {TOKEN}"), TOKEN));
        assert!(check_auth(
            &format!("Basic {}", STANDARD.encode(TOKEN)),
            TOKEN
        ));
        assert!(check_auth(
            &format!("Basic {}", STANDARD.encode(format!("{TOKEN}:"))),
            TOKEN
        ));
        assert!(check_auth(
            &format!("Basic {}", STANDARD.encode(format!("u:{TOKEN}"))),
            TOKEN
        ));
        assert!(!check_auth("Bearer nope", TOKEN));
        assert!(!check_auth(
            &format!("Basic {}", STANDARD.encode("nope")),
            TOKEN
        ));
        assert!(!check_auth("Basic !!!", TOKEN));
        assert!(!check_auth("", TOKEN));
    }

    #[tokio::test]
    async fn rejects_missing_or_wrong_token() {
        let r = app()
            .oneshot(req("GET", "/v1/status", None, ""))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        let r = app()
            .oneshot(req("GET", "/v1/status", Some("Bearer wrong"), ""))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn status_works_with_token() {
        let r = app()
            .oneshot(req(
                "GET",
                "/v1/status",
                Some(&format!("Bearer {TOKEN}")),
                "",
            ))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn wakatime_routes_are_authenticated() {
        let r = app()
            .oneshot(req("POST", "/api/v1/users/current/heartbeats", None, "{}"))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn checkin_creates_event_but_skip_does_not() {
        let app = app();
        let auth = format!("Bearer {TOKEN}");
        let r = app
            .clone()
            .oneshot(req(
                "POST",
                "/v1/checkins",
                Some(&auth),
                r#"{"skipped":true,"question_id":null}"#,
            ))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let r = app
            .clone()
            .oneshot(req(
                "POST",
                "/v1/checkins",
                Some(&auth),
                r#"{"skipped":false,"question_id":null,"answer":"shipping the parser"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let r = app
            .oneshot(req("GET", "/v1/recap/today", Some(&auth), ""))
            .await
            .unwrap();
        let body = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        let recap: Recap = serde_json::from_slice(&body).unwrap();
        assert_eq!(recap.checkins, 1);
    }

    #[tokio::test]
    async fn events_endpoint_rejects_content_fields() {
        let app = app();
        let auth = format!("Bearer {TOKEN}");
        let bad = r#"[{"schema_version":1,"id":"0191a2b3-0000-7000-8000-000000000000","ts":1,
            "source":"claude_code","kind":"tool_used","meta":{"prompt":"leak"}}]"#;
        let r = app
            .oneshot(req("POST", "/v1/events", Some(&auth), bad))
            .await
            .unwrap();
        assert!(r.status().is_client_error());
    }

    #[tokio::test]
    async fn note_and_snooze() {
        let app = app();
        let auth = format!("Bearer {TOKEN}");
        let r = app
            .clone()
            .oneshot(req("POST", "/v1/notes", Some(&auth), r#"{"text":"  "}"#))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        let r = app
            .oneshot(req("POST", "/v1/snooze", Some(&auth), r#"{"minutes":30}"#))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }
}

#[cfg(test)]
mod project_attribution_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn state() -> AppState {
        AppState {
            db: Db::open_in_memory().unwrap(),
            token: Arc::from(TOKEN),
            cfg: Arc::new(Config {
                data_dir: std::env::temp_dir(),
                port: 0,
                server_url: "http://localhost".into(),
                attention_seconds: 90,
            }),
            started: Instant::now(),
        }
    }

    async fn post(state: &AppState, uri: &str, body: &str) -> StatusCode {
        let req = Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        router(state.clone()).oneshot(req).await.unwrap().status()
    }

    fn checkin_projects(db: &Db) -> Vec<Option<String>> {
        db.events_since(Utc::now() - Duration::hours(1))
            .unwrap()
            .into_iter()
            .filter(|e| e.kind == EventKind::CheckinAnswered)
            .map(|e| e.project)
            .collect()
    }

    #[tokio::test]
    async fn checkins_inherit_the_most_recent_project() {
        let s = state();
        // Earlier activity in some project...
        let tool = Event::new(
            Utc::now() - Duration::minutes(3),
            Source::ClaudeCode,
            EventKind::ToolUsed,
        )
        .with_project(Some("my-project".into()));
        s.db.insert_event(&tool).unwrap();

        // ...a note and a snapshot taken from the tray afterwards.
        assert_eq!(
            post(&s, "/v1/notes", r#"{"text":"thinking"}"#).await,
            StatusCode::OK
        );
        assert_eq!(post(&s, "/v1/snapshot", "{}").await, StatusCode::OK);

        assert_eq!(
            checkin_projects(&s.db),
            vec![
                Some("my-project".to_string()),
                Some("my-project".to_string())
            ]
        );
    }

    #[tokio::test]
    async fn checkins_stay_unattributed_without_recent_activity() {
        let s = state();
        // Activity from long ago must not be picked up.
        let old = Event::new(
            Utc::now() - Duration::hours(3),
            Source::ClaudeCode,
            EventKind::ToolUsed,
        )
        .with_project(Some("stale".into()));
        s.db.insert_event(&old).unwrap();
        assert_eq!(post(&s, "/v1/snapshot", "{}").await, StatusCode::OK);
        assert_eq!(checkin_projects(&s.db), vec![None]);
    }
}
