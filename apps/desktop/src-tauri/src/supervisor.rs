//! Runs the daemon in the background for an installed app.
//!
//! The installer puts `hindsight-daemon` next to the app. At start the app launches it (with
//! no console window on Windows) unless one is already listening, and launches it again if
//! it stops. The daemon outlives the app: quitting from the tray doesn't stop the counting.
//! The installed app also starts itself at login and connects the daemon to the tools the
//! user has (`hindsight-daemon connect`).
//!
//! A development build does none of this, so `tauri dev` never starts a stale daemon, adds
//! itself to login items or points your Claude Code hooks at `target/debug`.

use std::fs::{File, OpenOptions};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 5292;

const EXE: &str = if cfg!(windows) {
    "hindsight-daemon.exe"
} else {
    "hindsight-daemon"
};

/// Don't start the daemon more often than this, so one that can't start (another program on
/// its port, say) isn't relaunched every few seconds.
const RESTART_GAP: Duration = Duration::from_secs(30);

/// Keep `daemon.log` around this size.
const LOG_LIMIT: u64 = 2 * 1024 * 1024;

/// True for a build made by the installer, false for `tauri dev` and plain `cargo build`.
pub fn installed() -> bool {
    !cfg!(debug_assertions) && tauri::utils::platform::bundle_type().is_some()
}

/// The daemon's local API port (`HINDSIGHT_PORT` overrides it, as for the daemon).
pub fn port() -> u16 {
    std::env::var("HINDSIGHT_PORT")
        .ok()
        .and_then(|p| p.trim().parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

pub fn is_running(port: u16) -> bool {
    TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        Duration::from_millis(300),
    )
    .is_ok()
}

/// The daemon installed next to this app.
fn bundled_daemon() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join(EXE);
    path.is_file().then_some(path)
}

/// How to run the daemon from a terminal, for the hints in the dashboard: the full path of
/// the installed one (the installer doesn't change `PATH`), else whatever is on `PATH`.
pub fn cli_command() -> String {
    match bundled_daemon().filter(|_| installed()) {
        // PowerShell, the default Windows terminal, needs `&` to run a quoted path.
        Some(p) if cfg!(windows) => format!("& \"{}\"", p.display()),
        Some(p) => format!("\"{}\"", p.display()),
        None => "hindsight-daemon".into(),
    }
}

/// Starts the installed daemon when nothing is listening on its port.
pub struct Supervisor {
    /// None in a development build: the developer runs the daemon themselves.
    exe: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    last_start: Mutex<Option<Instant>>,
}

impl Supervisor {
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        Self {
            exe: bundled_daemon().filter(|_| installed()),
            data_dir,
            last_start: Mutex::new(None),
        }
    }

    /// The app keeps the daemon running (it is installed).
    pub fn manages(&self) -> bool {
        self.exe.is_some()
    }

    /// Start the daemon unless it is running or was started moments ago. True if started.
    pub fn ensure_running(&self) -> Result<bool, String> {
        let Some(exe) = &self.exe else {
            return Ok(false);
        };
        if is_running(port()) {
            return Ok(false);
        }
        {
            let mut last = self.last_start.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|t| t.elapsed() < RESTART_GAP) {
                return Ok(false);
            }
            *last = Some(Instant::now());
        }
        let dir = self.data_dir.as_deref().ok_or("no home directory")?;
        spawn_daemon(exe, dir).map_err(|e| format!("could not start the daemon: {e}"))?;
        Ok(true)
    }

    /// `hindsight-daemon connect`, in the background; what it did goes to `connect.log`.
    pub fn connect_tools(&self, vsix: Option<PathBuf>) {
        let (Some(exe), Some(dir)) = (self.exe.clone(), self.data_dir.clone()) else {
            return;
        };
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&dir);
            let Ok(log) = File::create(dir.join("connect.log")) else {
                return;
            };
            let mut cmd = Command::new(&exe);
            cmd.arg("connect");
            if let Some(vsix) = vsix.filter(|v| v.is_file()) {
                cmd.arg("--vscode-extension").arg(vsix);
            }
            let Ok(err) = log.try_clone() else { return };
            cmd.stdin(Stdio::null()).stdout(log).stderr(err);
            in_background(&mut cmd);
            if let Ok(mut child) = cmd.spawn() {
                let _ = child.wait();
            }
        });
    }
}

/// `hindsight-daemon run`, detached, logging to `daemon.log` in the data directory.
fn spawn_daemon(exe: &Path, data_dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let log_path = data_dir.join("daemon.log");
    if std::fs::metadata(&log_path).is_ok_and(|m| m.len() > LOG_LIMIT) {
        let _ = std::fs::rename(&log_path, data_dir.join("daemon.old.log"));
    }
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let mut cmd = Command::new(exe);
    cmd.arg("run")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        // Plain text in the log file, no colour codes.
        .env("NO_COLOR", "1");
    in_background(&mut cmd);
    let mut child = cmd.spawn()?;
    // Collect its exit status if it stops while the app runs; it keeps running after the
    // app quits.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// No console window, and out of the app's process group so nothing meant for the app
/// (Ctrl+C in a terminal, the app quitting) reaches the daemon.
#[cfg(windows)]
fn in_background(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

#[cfg(unix)]
fn in_background(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

#[cfg(not(any(windows, unix)))]
fn in_background(_cmd: &mut Command) {}

// ---- start at login -------------------------------------------------------------------------

/// Remembers whether the user turned "Start at login" off, so the app doesn't turn it back on.
fn login_pref(data_dir: &Path) -> PathBuf {
    data_dir.join("start-at-login")
}

pub fn login_disabled_by_user(data_dir: &Path) -> bool {
    std::fs::read_to_string(login_pref(data_dir)).is_ok_and(|s| s.trim() == "off")
}

pub fn remember_login_choice(data_dir: &Path, on: bool) {
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(login_pref(data_dir), if on { "on" } else { "off" });
}

/// Whether the app is registered to start at login at all, even if switched off in Task
/// Manager's Startup tab. Enabling resets that switch, so the app only registers itself
/// when it isn't: after installing, or after an upgrade that uninstalled the old version.
#[cfg(windows)]
pub fn login_registered(name: &str, _enabled: impl FnOnce() -> bool) -> bool {
    windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .and_then(|key| key.get_string(name))
        .is_ok()
}

/// macOS and Linux register a file (a LaunchAgent, an autostart entry), which turning it off
/// in system settings leaves in place.
#[cfg(not(windows))]
pub fn login_registered(_name: &str, enabled: impl FnOnce() -> bool) -> bool {
    enabled()
}
