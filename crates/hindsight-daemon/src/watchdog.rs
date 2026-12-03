//! Notices when the daemon stops working, so the log says how and the app can start a new
//! one.
//!
//! The daemon's runtime has one thread. If something on it never returns, the local API
//! stops accepting connections but the process keeps its port, so the app can't start
//! another daemon either and everything stops until someone ends it. A thread of its own
//! checks that the runtime still ticks; when it hasn't for about [`STUCK_CHECKS`] ×
//! [`CHECK_EVERY`], it says so in the log and exits with [`EXIT_STUCK`], and the app starts
//! a new daemon.
//!
//! On Linux it also watches open files: requests that never finish keep their connections
//! open, and once the process runs out of files it can't accept new ones either.
//!
//! It counts its own checks instead of comparing clock times, so a computer waking from
//! sleep never looks stuck: the runtime ticks again within a second of waking.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Exit code of a daemon that stopped itself because it was stuck (`EX_TEMPFAIL`: try
/// again). The app says so instead of a bare code.
pub const EXIT_STUCK: i32 = 75;

const CHECK_EVERY: Duration = Duration::from_secs(10);
/// Checks in a row without a tick before the daemon counts as stuck: two minutes.
const STUCK_CHECKS: u32 = 12;

/// Ticks of the runtime, one a second.
static TICKS: AtomicU64 = AtomicU64::new(0);

/// Call from inside the daemon's runtime.
pub fn start() {
    tokio::spawn(async {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tick.tick().await;
            TICKS.fetch_add(1, Ordering::Relaxed);
        }
    });
    let started = std::thread::Builder::new()
        .name("watchdog".into())
        .spawn(watch);
    if let Err(e) = started {
        tracing::warn!(error = %e, "can't start the watchdog");
    }
}

fn watch() {
    let mut last = TICKS.load(Ordering::Relaxed);
    let mut still = 0;
    let mut files_warned = false;
    loop {
        std::thread::sleep(CHECK_EVERY);
        let ticks = TICKS.load(Ordering::Relaxed);
        if ticks == last {
            still += 1;
        } else {
            still = 0;
            last = ticks;
        }
        if still >= STUCK_CHECKS {
            tracing::error!(
                secs = u64::from(still) * CHECK_EVERY.as_secs(),
                open_files = open_files().map(|(open, _)| open),
                "the daemon is stuck: something on its thread never returned, so it can't \
                 answer anyone; stopping so a new one can start"
            );
            std::process::exit(EXIT_STUCK);
        }
        if let Some((open, limit)) = open_files() {
            if !files_warned && near_limit(open, limit) {
                tracing::warn!(
                    open,
                    limit,
                    "running out of open files: requests that never finish are piling up"
                );
                files_warned = true;
            } else if files_warned && open * 2 < limit {
                files_warned = false;
            }
        }
    }
}

fn near_limit(open: u64, limit: u64) -> bool {
    open * 4 >= limit * 3
}

/// Files this process has open, and how many it may.
#[cfg(target_os = "linux")]
fn open_files() -> Option<(u64, u64)> {
    let open = std::fs::read_dir("/proc/self/fd").ok()?.count();
    let limit = soft_file_limit(&std::fs::read_to_string("/proc/self/limits").ok()?)?;
    Some((u64::try_from(open).ok()?, limit))
}

#[cfg(not(target_os = "linux"))]
fn open_files() -> Option<(u64, u64)> {
    None
}

/// The soft limit in `/proc/self/limits`' "Max open files" line; `None` when unlimited.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn soft_file_limit(limits: &str) -> Option<u64> {
    limits
        .lines()
        .find_map(|l| l.strip_prefix("Max open files"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_soft_open_file_limit() {
        let limits = "Limit                     Soft Limit           Hard Limit           Units     \n\
                      Max processes             127431               127431               processes \n\
                      Max open files            1024                 524288               files     \n";
        assert_eq!(soft_file_limit(limits), Some(1024));
        assert_eq!(
            soft_file_limit(
                "Max open files            unlimited            unlimited            files"
            ),
            None
        );
        assert_eq!(soft_file_limit(""), None);
    }

    #[test]
    fn warns_at_three_quarters_of_the_limit() {
        assert!(!near_limit(700, 1024));
        assert!(near_limit(768, 1024));
    }
}
