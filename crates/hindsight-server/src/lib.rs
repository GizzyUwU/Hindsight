//! Hindsight central API.

pub mod auth;
pub mod config;
pub mod device;
pub mod error;
pub mod health;
pub mod state;
pub mod stats;
pub mod sync;
pub mod ws;

use axum::routing::{get, post};
use axum::Router;
use tower_http::trace::TraceLayer;

use crate::state::AppState;

/// Run embedded migrations and make sure the current/next month partitions exist.
pub async fn prepare_database(pool: &sqlx::PgPool) -> anyhow::Result<()> {
    sqlx::migrate!("./migrations").run(pool).await?;
    sync::ensure_partitions_for_months(pool, &[chrono::Utc::now().date_naive()]).await?;
    let next = chrono::Utc::now().date_naive() + chrono::Months::new(1);
    sync::ensure_partitions_for_months(pool, &[next]).await?;
    Ok(())
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(|| async { "Hindsight server" }))
        .route("/health", get(health::health))
        .route("/auth/login", get(auth::login))
        .route("/auth/callback", get(auth::callback))
        .route("/device/code", post(device::code))
        .route("/device/token", post(device::token))
        .route("/device", get(device::page))
        .route("/device/approve", post(device::approve))
        .route("/api/v1/sync", post(sync::sync))
        .route("/api/v1/users/{username}/stats", get(stats::stats))
        .route("/ws", get(ws::ws))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
