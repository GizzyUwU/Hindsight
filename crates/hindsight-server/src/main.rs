use anyhow::{Context, Result};
use hindsight_server::config::Config;
use hindsight_server::state::AppState;
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() -> Result<()> {
    // A missing .env file is fine (production uses real environment variables).
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "hindsight_server=info,tower_http=info".into()),
        )
        .init();

    let cfg = Config::from_env()?;
    if !cfg.hca_configured() {
        tracing::warn!("HCA_CLIENT_ID / HCA_CLIENT_SECRET not set: /auth/login is disabled");
    }

    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .connect(&cfg.database_url)
        .await
        .context("connecting to Postgres (is `docker compose up -d` running?)")?;

    hindsight_server::prepare_database(&pool)
        .await
        .context("running migrations")?;
    tracing::info!("migrations applied");

    let addr = cfg.bind_addr;
    let app = hindsight_server::router(AppState::new(pool, cfg)?);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    tracing::info!(%addr, "hindsight-server listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
