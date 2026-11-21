//! Hindsight daemon: local collector + CLI.
//!
//! * `run`    – start the local API (127.0.0.1 only) and the background sync loop
//! * `emit`   – read an agent hook payload on stdin and record it (silent, always exit 0)
//! * `sync`   – push per-minute totals to the server right now
//! * `status` – show what the daemon has collected
//! * `login`  – link this device to your Hindsight account (device-code flow)
//!
//! Designed for old laptops: single-threaded runtime, a small SQLite cache, no screen
//! capture, and no work at all between events.

mod api;
mod byte;
mod config;
mod db;
mod hook;
mod login;
mod presence;
mod recap;
mod sync;
mod wakatime;

use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use hindsight_core::Source;

use crate::config::Config;
use crate::db::Db;

#[derive(Parser)]
#[command(
    name = "hindsight-daemon",
    version,
    about = "Hindsight local collector"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Start the local API and background sync.
    Run,
    /// Record an agent hook event read from stdin (prints nothing, always exits 0).
    Emit {
        /// Which tool produced the payload.
        #[arg(long, default_value = "claude-code")]
        source: String,
    },
    /// Seal pending events and sync per-minute totals to the server right now.
    Sync,
    /// Show collected data, chain head and sync state.
    Status {
        /// Re-verify the entire hash chain from disk.
        #[arg(long)]
        verify: bool,
    },
    /// Link this device to your account.
    Login {
        /// Server base URL (default: HINDSIGHT_SERVER_URL).
        #[arg(long)]
        server: Option<String>,
        /// Only print the link; do not try to open a browser (e.g. over SSH).
        #[arg(long)]
        no_browser: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    // `emit` runs inside agent hooks: anything on stdout would be injected into the
    // agent's context, and a non-zero exit would surface as a hook error. So it must
    // never print, never panic loudly and always exit 0.
    if let Command::Emit { source } = &cli.command {
        std::panic::set_hook(Box::new(|_| std::process::exit(0)));
        if let Err(e) = emit(source) {
            log_emit_error(&e);
        }
        return;
    }

    if let Err(e) = real_main(cli) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn real_main(cli: Cli) -> Result<()> {
    let cfg = Config::load()?;
    match cli.command {
        Command::Run => runtime()?.block_on(run(cfg)),
        Command::Login { server, no_browser } => {
            runtime()?.block_on(login::login(&cfg, server, !no_browser))
        }
        Command::Sync => runtime()?.block_on(async {
            let db = Db::open(&cfg.db_path())?;
            match sync::sync_once(&db, &cfg, &sync::client()?).await? {
                Some(r) => println!("synced {} minute buckets", r.accepted_buckets),
                None => println!("not logged in: run `hindsight-daemon login` first"),
            }
            Ok(())
        }),
        Command::Status { verify } => status(&cfg, verify),
        Command::Emit { .. } => Ok(()),
    }
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

// ---- emit ---------------------------------------------------------------------------

fn emit(source: &str) -> Result<()> {
    let cfg = Config::load()?;
    // Hook payloads can be large (tool output); cap what we are willing to read.
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(8 * 1024 * 1024)
        .read_to_end(&mut bytes)?;
    let raw = hook::decode_stdin(&bytes);
    let input: hook::HookInput = serde_json::from_str(&raw).context("parsing hook JSON")?;

    let db = Db::open(&cfg.db_path())?;
    let hasher = db.hasher()?;
    for event in hook::map_hook(&input, Source::parse(source), Utc::now(), &hasher) {
        db.insert_event(&event)?;
    }
    Ok(())
}

fn log_emit_error(e: &anyhow::Error) {
    use std::io::Write;
    let Ok(cfg) = Config::load() else { return };
    let path = cfg.data_dir.join("emit.log");
    // Keep the log from growing without bound.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{} emit error: {e:#}", Utc::now().to_rfc3339());
    }
}

// ---- status -----------------------------------------------------------------------------

fn status(cfg: &Config, verify: bool) -> Result<()> {
    let db = Db::open(&cfg.db_path())?;
    let st = api::build_status(&db, cfg, 0)?;
    let running = TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, cfg.port)),
        Duration::from_millis(250),
    )
    .is_ok();

    println!("hindsight-daemon {}", st.version);
    println!(
        "  daemon:        {}",
        if running { "running" } else { "not running" }
    );
    println!("  data dir:      {}", cfg.data_dir.display());
    println!(
        "  events:        {} ({} not yet sealed)",
        st.event_count, st.pending_events
    );
    match &st.chain_head {
        Some(h) => println!("  chain head:    #{} {}", h.seq, &h.hash[..16]),
        None => println!("  chain head:    (empty)"),
    }
    println!(
        "  logged in:     {}",
        if st.logged_in {
            "yes"
        } else {
            "no (run `login`)"
        }
    );
    match st.last_sync_at {
        Some(t) => println!("  last sync:     {}", t.to_rfc3339()),
        None => println!("  last sync:     never"),
    }
    if let Some(s) = st.snoozed_until {
        println!("  snoozed until: {}", s.to_rfc3339());
    }
    let r = recap::today(&db, &cfg.attention(), Utc::now())?;
    println!(
        "  today:         {} effort, {} agent running with no attention, {} total, {} check-ins",
        hindsight_core::api::human_readable(r.effort_seconds() as f64),
        hindsight_core::api::human_readable(r.unattended_seconds as f64),
        hindsight_core::api::human_readable(r.total_seconds() as f64),
        r.checkins
    );
    if verify {
        match db.verify_chain()? {
            Ok(n) => println!("  chain verify:  OK ({n} batches)"),
            Err(e) => println!("  chain verify:  FAILED: {e}"),
        }
    }
    Ok(())
}

// ---- run ----------------------------------------------------------------------------------

async fn run(cfg: Config) -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "hindsight_daemon=info".into()),
        )
        .init();

    let db = Db::open(&cfg.db_path())?;
    let token = config::load_or_create_token(&cfg)?;
    let cfg = Arc::new(cfg);

    // Local API: loopback only, never 0.0.0.0.
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, cfg.port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding {addr} (is another daemon already running?)"))?;
    tracing::info!(%addr, token_file = %cfg.token_path().display(), "local API listening");

    let state = api::AppState {
        db: db.clone(),
        token: Arc::from(token.as_str()),
        cfg: cfg.clone(),
        started: Instant::now(),
    };
    tokio::spawn(sync::run_loop(db.clone(), cfg.clone()));
    if presence::enabled() {
        tokio::spawn(presence::run_loop(db.clone()));
    }

    axum::serve(listener, api::router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;

    // Seal whatever is pending so the chain head is current at shutdown.
    let _ = db.seal_pending();
    tracing::info!("shut down");
    Ok(())
}
