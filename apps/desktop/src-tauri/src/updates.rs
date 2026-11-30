//! Keeps an installed app up to date, without asking.
//!
//! A minute after the app starts, and every few hours after that, it reads `latest.json` from
//! the newest published GitHub Release (`plugins.updater` in tauri.conf.json). A newer version
//! is downloaded in the background and its signature checked against the public key there, then
//! installed once no window is open, so nobody sees the app go. It starts again in the tray: on
//! Windows the installer starts it, after stopping the app and the daemon (windows/hooks.nsh);
//! on macOS and Linux the app restarts itself. The new app then replaces a daemon still running
//! the old version (`restart_old_daemon` in lib.rs).
//!
//! What happened goes to `update.log` in the data directory. A development build never updates.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

const FIRST_CHECK: Duration = Duration::from_secs(60);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How often to look again whether every window is closed, with an update waiting.
const IDLE_POLL: Duration = Duration::from_secs(60);

/// Left in the data directory just before the update installs. The relaunched app finds it and
/// stays in the tray, even if it was opened by hand (so would otherwise show the dashboard).
const MARKER: &str = "just-updated";
/// A marker older than this is from an update that never relaunched the app; ignore it.
const MARKER_LIFETIME: Duration = Duration::from_secs(10 * 60);

const LOG: &str = "update.log";
const LOG_LIMIT: u64 = 256 * 1024;

pub fn spawn(app: AppHandle, data_dir: Option<PathBuf>) {
    if !crate::supervisor::installed() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if let Err(e) = update(&app, data_dir.as_deref()).await {
                log(data_dir.as_deref(), &format!("update failed: {e}"));
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// Install a newer version if there is one. Doesn't return when it installs one: the app
/// restarts (or, on Windows, exits for the installer).
async fn update(app: &AppHandle, dir: Option<&Path>) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let Some(update) = updater.check().await.map_err(|e| e.to_string())? else {
        return Ok(());
    };
    log(dir, &format!("downloading {}", update.version));
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    while window_open(app) {
        tokio::time::sleep(IDLE_POLL).await;
    }
    log(dir, &format!("installing {}", update.version));
    let marker = dir.map(|d| d.join(MARKER));
    if let Some(m) = &marker {
        let _ = std::fs::write(m, &update.version);
    }
    if let Err(e) = update.install(bytes) {
        if let Some(m) = &marker {
            let _ = std::fs::remove_file(m);
        }
        return Err(e.to_string());
    }
    app.restart()
}

/// The dashboard or Byte is on screen.
fn window_open(app: &AppHandle) -> bool {
    ["main", "byte"].iter().any(|label| {
        app.get_webview_window(label)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false)
    })
}

/// This start is the relaunch after an update. Removes the marker, so it counts once.
pub fn just_updated(dir: &Path) -> bool {
    let path = dir.join(MARKER);
    let Ok(meta) = std::fs::metadata(&path) else {
        return false;
    };
    let _ = std::fs::remove_file(&path);
    meta.modified()
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < MARKER_LIFETIME)
}

fn log(dir: Option<&Path>, line: &str) {
    let Some(dir) = dir else { return };
    let path = dir.join(LOG);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT) {
        let _ = std::fs::remove_file(&path);
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{secs} {line}");
    }
}

/// `older` is an earlier version than `newer` (`major.minor.patch`; anything after a `-` or
/// `+` is ignored). False when either can't be read, so nothing is replaced on a guess.
pub fn is_older(older: &str, newer: &str) -> bool {
    fn parts(v: &str) -> Option<Vec<u64>> {
        v.split(['-', '+'])
            .next()?
            .split('.')
            .map(|p| p.parse().ok())
            .collect()
    }
    match (parts(older), parts(newer)) {
        (Some(a), Some(b)) => a < b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_older("0.1.0", "0.2.0"));
        assert!(is_older("0.9.0", "0.10.0"));
        assert!(is_older("1.2.3-dev", "1.2.4"));
        assert!(!is_older("0.2.0", "0.2.0"));
        assert!(!is_older("0.3.0", "0.2.0"));
        assert!(!is_older("garbage", "0.2.0"));
    }

    #[test]
    fn a_fresh_marker_counts_once() {
        let dir = std::env::temp_dir().join(format!("hindsight-updates-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!just_updated(&dir));
        std::fs::write(dir.join(MARKER), "0.2.0").unwrap();
        assert!(just_updated(&dir));
        assert!(!just_updated(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
