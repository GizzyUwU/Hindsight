//! Hindsight desktop app: tray icon, the Byte popup and the dashboard window.
//!
//! The app is a thin client of the local daemon (`hindsight-daemon run`). It reads the
//! daemon's token file and talks to `127.0.0.1` itself, so the webview never sees the token.
//! An installed app also keeps the daemon running and starts at login (see `supervisor`).

mod pictures;
mod supervisor;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use hindsight_core::api::{
    ByteNextResponse, CheckinRequest, DaemonStatus, NoteRequest, Recap, SnoozeRequest,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewWindow, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use uuid::Uuid;

use crate::supervisor::Supervisor;

/// The name the app starts at login under (Windows' `Run` key). The uninstaller removes the
/// value of this name, so it must stay the product name.
const LOGIN_NAME: &str = "Hindsight";
/// Passed when the app starts at login: it goes straight to the tray.
const AUTOSTART_ARG: &str = "--autostart";
const POLL_INTERVAL: Duration = Duration::from_secs(20);
const WINDOW_MARGIN: i32 = 16;

// ---- Byte prompt ------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// One of Byte's questions: Send records a check-in, Skip records nothing.
    Question,
    /// A note the user chose to write from the tray.
    Note,
    /// A short message with no input (confirmations and errors).
    Info,
}

/// What the Byte window is currently showing. Mirrors `BytePrompt` in `src/lib/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BytePrompt {
    pub mode: Mode,
    pub id: Option<Uuid>,
    pub text: String,
    /// `wave`, `happy`, `nerd` or `dumb` (matches `static/byte/byte-<mood>.png`).
    pub mood: String,
    pub project: Option<String>,
}

impl BytePrompt {
    fn info(text: impl Into<String>, mood: &str) -> Self {
        Self {
            mode: Mode::Info,
            id: None,
            text: text.into(),
            mood: mood.into(),
            project: None,
        }
    }

    fn note() -> Self {
        Self {
            mode: Mode::Note,
            id: None,
            text: "What do you want to note?".into(),
            mood: "wave".into(),
            project: None,
        }
    }
}

struct AppState {
    prompt: Mutex<Option<BytePrompt>>,
    client: reqwest::Client,
    /// For requests that can take a while: the first history request rolls up every day.
    slow_client: reqwest::Client,
    /// The last Slack profile looked up, so Cachet is asked once per session.
    slack: Mutex<Option<SlackProfile>>,
    supervisor: Supervisor,
}

impl AppState {
    fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_default();
        let slow_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .unwrap_or_default();
        Self {
            prompt: Mutex::new(None),
            slack: Mutex::new(None),
            supervisor: Supervisor::new(data_dir()),
            client,
            slow_client,
        }
    }

    fn prompt(&self) -> Option<BytePrompt> {
        self.prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set_prompt(&self, p: Option<BytePrompt>) {
        *self.prompt.lock().unwrap_or_else(|e| e.into_inner()) = p;
    }
}

// ---- daemon client ------------------------------------------------------------------------

/// Same directory logic as the daemon (`HINDSIGHT_DATA_DIR` overrides the default).
fn data_dir() -> Option<PathBuf> {
    match std::env::var_os("HINDSIGHT_DATA_DIR") {
        Some(p) => Some(PathBuf::from(p)),
        None => directories::ProjectDirs::from("org", "hackclub", "hindsight")
            .map(|d| d.data_local_dir().to_path_buf()),
    }
}

struct Daemon {
    base: String,
    token: String,
}

impl Daemon {
    /// Read the token each time so a daemon restart or token rotation is picked up.
    fn connect() -> Result<Self, String> {
        let dir = data_dir().ok_or("no home directory")?;
        let token = std::fs::read_to_string(dir.join("local-token"))
            .map_err(|_| "the Hindsight daemon has not run yet (start `hindsight-daemon run`)")?;
        Ok(Self {
            base: format!("http://127.0.0.1:{}", supervisor::port()),
            token: token.trim().to_string(),
        })
    }
}

async fn get_json<T: DeserializeOwned>(client: &reqwest::Client, path: &str) -> Result<T, String> {
    let d = Daemon::connect()?;
    client
        .get(format!("{}{path}", d.base))
        .bearer_auth(&d.token)
        .send()
        .await
        .map_err(|_| "cannot reach the Hindsight daemon".to_string())?
        .error_for_status()
        .map_err(|e| format!("daemon error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("bad daemon response: {e}"))
}

async fn post_json<B: Serialize + Sync>(
    client: &reqwest::Client,
    path: &str,
    body: Option<&B>,
) -> Result<(), String> {
    post(client, path, body).await.map(drop)
}

/// POST and read the JSON answer.
async fn post_for<T: DeserializeOwned, B: Serialize + Sync>(
    client: &reqwest::Client,
    path: &str,
    body: Option<&B>,
) -> Result<T, String> {
    post(client, path, body)
        .await?
        .json()
        .await
        .map_err(|e| format!("bad daemon response: {e}"))
}

async fn post<B: Serialize + Sync>(
    client: &reqwest::Client,
    path: &str,
    body: Option<&B>,
) -> Result<reqwest::Response, String> {
    let d = Daemon::connect()?;
    let mut req = client
        .post(format!("{}{path}", d.base))
        .bearer_auth(&d.token);
    if let Some(b) = body {
        req = req.json(b);
    } else {
        req = req.header("content-type", "application/json").body("{}");
    }
    send(req).await
}

/// POST raw bytes (a picture) to the daemon.
async fn post_bytes(
    client: &reqwest::Client,
    path: &str,
    content_type: &str,
    body: Vec<u8>,
) -> Result<reqwest::Response, String> {
    let d = Daemon::connect()?;
    let req = client
        .post(format!("{}{path}", d.base))
        .bearer_auth(&d.token)
        .header("content-type", content_type)
        .body(body);
    send(req).await
}

async fn send(req: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
    let resp = req
        .send()
        .await
        .map_err(|_| "cannot reach the Hindsight daemon".to_string())?;
    if resp.status().is_success() {
        return Ok(resp);
    }
    // The daemon says what went wrong in `{"error": "..."}`; pass that on in its words.
    let status = resp.status();
    let said = resp
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v["error"].as_str().map(String::from));
    Err(said.unwrap_or_else(|| format!("daemon error: HTTP {status}")))
}

// ---- windows ----------------------------------------------------------------------------------

/// Park the Byte window in the bottom-right corner of the monitor's usable area.
fn position_bottom_right(w: &WebviewWindow) {
    let Ok(Some(monitor)) = w.current_monitor().or_else(|_| w.primary_monitor()) else {
        return;
    };
    let Ok(size) = w.outer_size() else { return };
    let area = monitor.work_area();
    let x = area.position.x + i32::try_from(area.size.width).unwrap_or(0)
        - i32::try_from(size.width).unwrap_or(0)
        - WINDOW_MARGIN;
    let y = area.position.y + i32::try_from(area.size.height).unwrap_or(0)
        - i32::try_from(size.height).unwrap_or(0)
        - WINDOW_MARGIN;
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

/// Byte is a layer-shell surface that the compositor keeps in the corner (`anchor_byte`).
static BYTE_ANCHORED: AtomicBool = AtomicBool::new(false);
/// The anchored Byte has been shown before (`show_again_later`).
static BYTE_SHOWN_ONCE: AtomicBool = AtomicBool::new(false);

/// The first time the anchored Byte is shown, GTK maps it but never paints it, so it stays
/// invisible; every later show paints. (A plain GTK layer window doesn't do this; something
/// in how Tauri sets its windows up does.) So the first time, show it once more, after the
/// compositor has answered. Nothing was drawn, so nothing flickers.
#[cfg(target_os = "linux")]
fn show_again_later(w: WebviewWindow, focus: bool) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        let target = w.clone();
        let _ = w.run_on_main_thread(move || {
            use gtk::prelude::{GtkWindowExt, WidgetExt};
            // Dismissed meanwhile: leave it hidden.
            let Some(gtk) = target.gtk_window().ok().filter(|g| g.is_visible()) else {
                return;
            };
            gtk.hide();
            gtk.show_all();
            if focus {
                gtk.present();
            }
        });
    });
}

#[cfg(not(target_os = "linux"))]
fn show_again_later(_w: WebviewWindow, _focus: bool) {}

/// Wayland doesn't let a window move itself, so `position_bottom_right` does nothing there
/// and the compositor centres Byte. Where it supports layer shell (KDE, Sway, Hyprland; not
/// GNOME), Byte becomes a layer surface anchored to the bottom-right corner instead, above
/// other windows and clear of panels. Must run before Byte is first shown. True if it did.
#[cfg(target_os = "linux")]
fn anchor_byte(w: &WebviewWindow) -> bool {
    use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
    if !gtk_layer_shell::is_supported() {
        return false;
    }
    let Ok(gtk) = w.gtk_window() else {
        return false;
    };
    gtk.init_layer_shell();
    gtk.set_namespace("hindsight-byte");
    gtk.set_layer(Layer::Overlay);
    for edge in [Edge::Right, Edge::Bottom] {
        gtk.set_anchor(edge, true);
        gtk.set_layer_shell_margin(edge, WINDOW_MARGIN);
    }
    // Answering needs the keyboard; Byte gets it when shown or clicked, like a window.
    gtk.set_keyboard_mode(KeyboardMode::OnDemand);
    true
}

#[cfg(not(target_os = "linux"))]
fn anchor_byte(_w: &WebviewWindow) -> bool {
    false
}

fn show_byte(app: &AppHandle, prompt: BytePrompt) {
    app.state::<AppState>().set_prompt(Some(prompt.clone()));
    let Some(w) = app.get_webview_window("byte") else {
        return;
    };
    if !BYTE_ANCHORED.load(Ordering::Relaxed) {
        position_bottom_right(&w);
    }
    let _ = app.emit_to("byte", "byte:prompt", &prompt);
    let _ = w.show();
    // Questions and notes need keyboard focus; confirmations must not steal it.
    let focus = prompt.mode != Mode::Info;
    if focus {
        let _ = w.set_focus();
    }
    if BYTE_ANCHORED.load(Ordering::Relaxed) && !BYTE_SHOWN_ONCE.swap(true, Ordering::Relaxed) {
        show_again_later(w, focus);
    }
}

fn hide_byte(app: &AppHandle) {
    app.state::<AppState>().set_prompt(None);
    if let Some(w) = app.get_webview_window("byte") {
        let _ = w.hide();
    }
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

// ---- commands (called from the webview) ----------------------------------------------------------

#[tauri::command]
fn get_byte_prompt(state: State<'_, AppState>) -> Option<BytePrompt> {
    state.prompt()
}

/// Send the user's text: records a check-in (question) or a note, then hides Byte.
#[tauri::command]
async fn byte_submit(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
) -> Result<(), String> {
    let Some(prompt) = state.prompt() else {
        return Ok(());
    };
    let result = match prompt.mode {
        Mode::Question => {
            let body = CheckinRequest {
                question_id: prompt.id,
                skipped: false,
                answer: text,
            };
            post_json(&state.client, "/v1/checkins", Some(&body)).await
        }
        Mode::Note => post_json(&state.client, "/v1/notes", Some(&NoteRequest { text })).await,
        Mode::Info => Ok(()),
    };
    match result {
        Ok(()) => hide_byte(&app),
        // Keep the user informed instead of silently dropping what they wrote.
        Err(e) => show_byte(
            &app,
            BytePrompt::info(format!("Could not save that: {e}"), "dumb"),
        ),
    }
    Ok(())
}

/// Skip a question. A skip earns no time but stops Byte from asking again this window.
#[tauri::command]
async fn byte_skip(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Some(prompt) = state.prompt() {
        if prompt.mode == Mode::Question {
            let body = CheckinRequest {
                question_id: prompt.id,
                skipped: true,
                answer: String::new(),
            };
            // Best effort: a failed skip must never trap the user in the popup.
            let _ = post_json(&state.client, "/v1/checkins", Some(&body)).await;
        }
    }
    hide_byte(&app);
    Ok(())
}

#[tauri::command]
fn byte_dismiss(app: AppHandle) {
    hide_byte(&app);
}

#[tauri::command]
async fn get_recap(state: State<'_, AppState>) -> Result<Recap, String> {
    get_json(&state.client, "/v1/recap/today").await
}

/// Every day since tracking started, rolled up by the daemon. Passed through untouched;
/// its shape is `History` in `src/lib/api.ts`.
#[tauri::command]
async fn get_history(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    get_json(&state.slow_client, "/v1/history").await
}

/// What feeds Hindsight and whether it's working (`Connection[]` in `src/lib/api.ts`).
#[tauri::command]
async fn get_connections(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    get_json(&state.slow_client, "/v1/connections").await
}

/// Mirrors `Settings` in the daemon and `src/lib/api.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DashboardSettings {
    pub plan_monthly_usd: Option<f64>,
    pub summaries: bool,
    pub upload_pictures: bool,
}

#[tauri::command]
async fn set_settings(
    state: State<'_, AppState>,
    settings: DashboardSettings,
) -> Result<(), String> {
    post_json(&state.client, "/v1/settings", Some(&settings)).await
}

// ---- Slack profile ---------------------------------------------------------------------------

/// Hack Club's Slack profile cache (https://cachet.dunkirk.sh): picture and name by Slack ID.
const CACHET_URL: &str = "https://cachet.dunkirk.sh";

/// Mirrors `SlackProfile` in `src/lib/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlackProfile {
    pub slack_id: String,
    pub display_name: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachetUser {
    display_name: Option<String>,
    real_name: Option<String>,
    image_url: Option<String>,
}

/// Slack IDs look like `U062UG485EE`; anything else never leaves the app.
fn valid_slack_id(id: &str) -> bool {
    (9..=12).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

#[tauri::command]
async fn get_slack_profile(
    state: State<'_, AppState>,
    slack_id: String,
) -> Result<SlackProfile, String> {
    if !valid_slack_id(&slack_id) {
        return Err("not a Slack ID".into());
    }
    if let Some(p) = state.slack.lock().ok().and_then(|g| g.clone()) {
        if p.slack_id == slack_id {
            return Ok(p);
        }
    }
    let user: CachetUser = state
        .client
        .get(format!("{CACHET_URL}/users/{slack_id}"))
        .send()
        .await
        .map_err(|_| "cannot reach the Slack profile service".to_string())?
        .error_for_status()
        .map_err(|e| format!("Slack profile lookup failed: {e}"))?
        .json()
        .await
        .map_err(|e| format!("bad Slack profile response: {e}"))?;
    let profile = SlackProfile {
        display_name: user
            .display_name
            .filter(|n| !n.trim().is_empty())
            .or(user.real_name.filter(|n| !n.trim().is_empty())),
        image_url: user.image_url.filter(|u| u.starts_with("https://")),
        slack_id,
    };
    if let Ok(mut g) = state.slack.lock() {
        *g = Some(profile.clone());
    }
    Ok(profile)
}

#[tauri::command]
async fn get_status(state: State<'_, AppState>) -> Result<DaemonStatus, String> {
    get_json(&state.client, "/v1/status").await
}

/// Mirrors `DaemonInfo` in `src/lib/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonInfo {
    /// The app keeps the daemon running (an installed app).
    pub managed: bool,
    /// How to run the daemon in a terminal, e.g. for `login`.
    pub command: String,
}

#[tauri::command]
fn daemon_info(state: State<'_, AppState>) -> DaemonInfo {
    DaemonInfo {
        managed: state.supervisor.manages(),
        command: state.supervisor.cli_command(),
    }
}

/// Start the daemon now if the app manages it and it isn't running. True if it was started.
#[tauri::command]
fn start_daemon(state: State<'_, AppState>) -> Result<bool, String> {
    state.supervisor.ensure_running()
}

/// Open Byte in note mode (the dashboard's "Write a note").
#[tauri::command]
fn open_note(app: AppHandle) {
    show_byte(&app, BytePrompt::note());
}

/// The dashboard's "Take snapshot": the page shows the result itself, so Byte stays quiet.
#[tauri::command]
async fn take_snapshot(app: AppHandle) -> Result<SnapshotTaken, String> {
    snapshot(&app).await
}

/// Upload one snapshot's picture and have the server verify it against the commitment its
/// snapshot carries: how a picture kept on this computer is shown.
#[tauri::command]
async fn verify_snapshot_picture(state: State<'_, AppState>, ts: i64) -> Result<(), String> {
    // A full-size picture goes to the server on the way, so the slow client.
    post_json::<()>(
        &state.slow_client,
        &format!("/v1/snapshots/{ts}/reveal"),
        None,
    )
    .await
}

/// The times of the snapshots that have a picture on this computer.
#[tauri::command]
fn snapshot_pictures() -> Vec<i64> {
    pictures::list()
}

#[tauri::command]
fn delete_snapshot_picture(ts: i64) -> Result<(), String> {
    pictures::delete(ts)
}

#[tauri::command]
async fn snooze_byte(app: AppHandle, minutes: u32) {
    snooze(&app, minutes).await;
}

// ---- account: Settings' sign in, sign out and sync now (daemon `account.rs`) -------------

/// Ask the server for a sign-in code; the daemon opens its page in the browser. Returns
/// `LoginState` in `src/lib/api.ts`.
#[tauri::command]
async fn login_start(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    post_for(
        &state.slow_client,
        "/v1/login",
        Some(&serde_json::json!({ "open_browser": true })),
    )
    .await
}

#[tauri::command]
async fn login_state(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    get_json(&state.client, "/v1/login").await
}

/// Open the approval page of the sign in under way again.
#[tauri::command]
async fn login_open(state: State<'_, AppState>) -> Result<(), String> {
    post_json::<()>(&state.client, "/v1/login/open", None).await
}

#[tauri::command]
async fn login_cancel(state: State<'_, AppState>) -> Result<(), String> {
    post_json::<()>(&state.client, "/v1/login/cancel", None).await
}

/// Upload what's waiting, end this computer's key and forget it. Returns `SignedOut`.
#[tauri::command]
async fn logout(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let out = post_for::<serde_json::Value, ()>(&state.slow_client, "/v1/logout", None).await?;
    if let Ok(mut g) = state.slack.lock() {
        *g = None;
    }
    Ok(out)
}

/// Upload now. Returns `SyncResult`.
#[tauri::command]
async fn sync_now(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    post_for::<serde_json::Value, ()>(&state.slow_client, "/v1/sync", None).await
}

/// Whether the app starts at login; `None` when it can't (a development build).
#[tauri::command]
fn get_start_at_login(app: AppHandle) -> Option<bool> {
    supervisor::installed().then(|| app.autolaunch().is_enabled().unwrap_or(false))
}

/// Turn starting at login on or off; returns the state it ended in.
#[tauri::command]
fn set_start_at_login(app: AppHandle, on: bool) -> Result<bool, String> {
    if !supervisor::installed() {
        return Err("only the installed app can start at login".into());
    }
    Ok(set_login_item(&app, on))
}

/// Mirrors `SnapshotTaken` in `src/lib/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotTaken {
    /// The snapshot's time (ms), which names its picture.
    pub ts: i64,
    /// Why there is no picture, when the capture or the save failed.
    pub picture_error: Option<String>,
}

#[derive(Deserialize)]
struct SnapshotRecorded {
    /// Missing from a daemon older than the app; the dashboard matches a picture to its
    /// snapshot within a few seconds, so the app's own clock stands in.
    ts: Option<i64>,
}

/// Capture the screen, then record the snapshot and keep the picture under its time. The
/// daemon gets the full picture with the snapshot and puts a commitment to it on the event,
/// so the picture can be shown later to prove it is the one taken then; the app then saves
/// exactly those bytes. A failed capture still records the snapshot, and says why it has
/// no picture.
async fn snapshot(app: &AppHandle) -> Result<SnapshotTaken, String> {
    let encoded = match pictures::capture(app).await {
        Ok(img) => tauri::async_runtime::spawn_blocking(move || pictures::encode(img))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r),
        Err(e) => Err(e),
    };
    let client = app.state::<AppState>().client.clone();
    let full = encoded.as_ref().map(|p| p.full.clone()).unwrap_or_default();
    let recorded: SnapshotRecorded = post_bytes(&client, "/v1/snapshot", "image/jpeg", full)
        .await?
        .json()
        .await
        .map_err(|e| format!("bad daemon response: {e}"))?;
    let ts = recorded.ts.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64)
    });
    let saved = match encoded {
        Ok(p) => tauri::async_runtime::spawn_blocking(move || pictures::save(ts, &p))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r),
        Err(e) => Err(e),
    };
    Ok(SnapshotTaken {
        ts,
        picture_error: saved.err(),
    })
}

/// The tray's "Add snapshot": Byte confirms or explains the failure.
async fn snapshot_from_tray(app: &AppHandle) {
    let prompt = match snapshot(app).await {
        Ok(SnapshotTaken {
            picture_error: None,
            ..
        }) => BytePrompt::info("Snapshot saved, picture and all.", "happy"),
        Ok(SnapshotTaken {
            picture_error: Some(e),
            ..
        }) => BytePrompt::info(
            format!("Snapshot saved, but without a picture: {e}"),
            "dumb",
        ),
        Err(e) => BytePrompt::info(format!("Could not save snapshot: {e}"), "dumb"),
    };
    let _ = app.emit_to("main", "snapshot:taken", ());
    show_byte(app, prompt);
}

/// Silence Byte for a while; Byte confirms or explains the failure.
async fn snooze(app: &AppHandle, minutes: u32) {
    let client = app.state::<AppState>().client.clone();
    let body = SnoozeRequest { minutes };
    let prompt = match post_json(&client, "/v1/snooze", Some(&body)).await {
        Ok(()) => BytePrompt::info(
            format!("Okay, quiet for {}.", snooze_label(minutes)),
            "wave",
        ),
        Err(e) => BytePrompt::info(format!("Could not snooze: {e}"), "dumb"),
    };
    show_byte(app, prompt);
}

// ---- tray ---------------------------------------------------------------------------------------

fn snooze_label(minutes: u32) -> String {
    match minutes {
        m if m < 60 => format!("{m} minutes"),
        60 => "1 hour".to_string(),
        m => format!("{} hours", m / 60),
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let snapshot = MenuItem::with_id(app, "snapshot", "Take snapshot", true, None::<&str>)?;
    let note = MenuItem::with_id(app, "note", "Write a note", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Open Hindsight", true, None::<&str>)?;

    let snooze_items = [30u32, 60, 120]
        .iter()
        .map(|m| {
            MenuItem::with_id(
                app,
                format!("snooze:{m}"),
                snooze_label(*m),
                true,
                None::<&str>,
            )
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let snooze_refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = snooze_items
        .iter()
        .map(|i| i as &dyn tauri::menu::IsMenuItem<tauri::Wry>)
        .collect();
    let snooze = Submenu::with_items(app, "Snooze Byte", true, &snooze_refs)?;

    let quit = MenuItem::with_id(app, "quit", "Quit Hindsight", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &sep, &snapshot, &note, &snooze, &sep2])?;
    // Only an installed app starts at login; a development build would register target/debug.
    if supervisor::installed() {
        let on = app.autolaunch().is_enabled().unwrap_or(false);
        let login =
            CheckMenuItem::with_id(app, "autostart", "Start at login", true, on, None::<&str>)?;
        menu.append(&login)?;
        app.manage(LoginItem(login));
    }
    menu.append(&quit)?;

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Hindsight")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(handle_menu);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn handle_menu(app: &AppHandle, event: MenuEvent) {
    let id = event.id().as_ref().to_string();
    match id.as_str() {
        "snapshot" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { snapshot_from_tray(&app).await });
        }
        "note" => show_byte(app, BytePrompt::note()),
        "open" => show_main(app),
        "autostart" => toggle_start_at_login(app),
        "quit" => app.exit(0),
        other => {
            let Some(minutes) = other
                .strip_prefix("snooze:")
                .and_then(|m| m.parse::<u32>().ok())
            else {
                return;
            };
            let app = app.clone();
            tauri::async_runtime::spawn(async move { snooze(&app, minutes).await });
        }
    }
}

/// The tray's "Start at login" item.
struct LoginItem(CheckMenuItem<tauri::Wry>);

fn toggle_start_at_login(app: &AppHandle) {
    let on = !app.autolaunch().is_enabled().unwrap_or(false);
    set_login_item(app, on);
}

/// Start at login, or stop; the tray's check and Settings' switch both come here. Returns
/// the state it ended in.
fn set_login_item(app: &AppHandle, on: bool) -> bool {
    let autolaunch = app.autolaunch();
    let result = if on {
        autolaunch.enable()
    } else {
        autolaunch.disable()
    };
    if result.is_ok() {
        if let Some(dir) = data_dir() {
            supervisor::remember_login_choice(&dir, on);
        }
    }
    // Show the real state, whether or not the change worked.
    let now = autolaunch.is_enabled().unwrap_or(false);
    if let Some(item) = app.try_state::<LoginItem>() {
        let _ = item.0.set_checked(now);
    }
    now
}

/// An installed app starts at login unless the user turned that off.
fn ensure_start_at_login(app: &AppHandle) {
    if !supervisor::installed() {
        return;
    }
    let Some(dir) = data_dir() else { return };
    if supervisor::login_disabled_by_user(&dir) {
        return;
    }
    let autolaunch = app.autolaunch();
    if !supervisor::login_registered(LOGIN_NAME, || autolaunch.is_enabled().unwrap_or(false)) {
        if let Err(e) = autolaunch.enable() {
            eprintln!("hindsight-desktop: could not start at login: {e}");
        }
    }
}

// ---- background poller --------------------------------------------------------------------------

/// Ask the daemon every few seconds whether Byte has a question. The daemon decides
/// (snooze, attention window, rate limit); the app just displays.
fn spawn_poller(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut warned = false;
        loop {
            tokio::time::sleep(POLL_INTERVAL).await;
            let state = app.state::<AppState>();
            if state.prompt().is_some() {
                continue; // already showing something
            }
            match get_json::<ByteNextResponse>(&state.client, "/v1/byte/next").await {
                Ok(ByteNextResponse { question: Some(q) }) => {
                    warned = false;
                    show_byte(
                        &app,
                        BytePrompt {
                            mode: Mode::Question,
                            id: Some(q.id),
                            text: q.text,
                            mood: q.mood,
                            project: q.project,
                        },
                    );
                }
                Ok(_) => warned = false,
                Err(e) => {
                    // An installed app restarts a daemon that stopped.
                    if let Err(e) = state.supervisor.ensure_running() {
                        eprintln!("hindsight-desktop: {e}");
                    }
                    if !warned {
                        eprintln!("hindsight-desktop: daemon not reachable yet: {e}");
                        warned = true;
                    }
                }
            }
        }
    });
}

// ---- entry point ----------------------------------------------------------------------------------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Opening Hindsight again (Start menu, a shortcut) shows the running one's dashboard
        // instead of starting a second tray icon.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name(LOGIN_NAME)
                .arg(AUTOSTART_ARG)
                .build(),
        )
        .manage(AppState::new())
        .register_uri_scheme_protocol("snapshot", |_ctx, request| {
            pictures::serve(request.uri().path())
        })
        .invoke_handler(tauri::generate_handler![
            get_byte_prompt,
            byte_submit,
            byte_skip,
            byte_dismiss,
            get_recap,
            get_history,
            get_connections,
            set_settings,
            get_status,
            get_slack_profile,
            open_note,
            take_snapshot,
            snapshot_pictures,
            delete_snapshot_picture,
            verify_snapshot_picture,
            snooze_byte,
            daemon_info,
            start_daemon,
            login_start,
            login_state,
            login_open,
            login_cancel,
            logout,
            sync_now,
            get_start_at_login,
            set_start_at_login
        ])
        // Closing a window only hides it: the app lives in the tray until "Quit".
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                if window.label() == "byte" {
                    window.app_handle().state::<AppState>().set_prompt(None);
                }
            }
        })
        .setup(|app| {
            // The main window is made here rather than from tauri.conf.json so that it can be
            // transparent on Linux only: the frame is off, and nothing there rounds a frameless
            // window's corners, so the page rounds itself (`.frame.rounded`). Windows and
            // macOS round it already.
            let mut main = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "main")
                .cloned()
                .ok_or("no main window in tauri.conf.json")?;
            main.transparent = cfg!(target_os = "linux");
            tauri::WebviewWindowBuilder::from_config(app.handle(), &main)?.build()?;
            if let Some(byte) = app.get_webview_window("byte") {
                BYTE_ANCHORED.store(anchor_byte(&byte), Ordering::Relaxed);
            }
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            // The dashboard draws its own title bar. On macOS keep the native traffic lights
            // by bringing the frame back as a transparent overlay instead of going frameless.
            #[cfg(target_os = "macos")]
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_decorations(true);
                let _ = w.set_title_bar_style(tauri::TitleBarStyle::Overlay);
                let _ = w.set_title("");
            }
            // Started at login: stay in the tray. Opened by hand: show the dashboard.
            if !std::env::args().any(|a| a == AUTOSTART_ARG) {
                show_main(app.handle());
            }
            ensure_start_at_login(app.handle());
            let state = app.state::<AppState>();
            if let Err(e) = state.supervisor.ensure_running() {
                eprintln!("hindsight-desktop: {e}");
            }
            let vsix = app
                .path()
                .resource_dir()
                .ok()
                .map(|d| d.join("hindsight-vscode.vsix"));
            state.supervisor.connect_tools(vsix);
            build_tray(app.handle())?;
            spawn_poller(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the Hindsight desktop app");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_json_matches_the_frontend_contract() {
        let v = serde_json::to_value(BytePrompt::note()).unwrap();
        assert_eq!(v["mode"], "note");
        assert_eq!(v["mood"], "wave");
        assert!(v["id"].is_null());
        assert!(v["project"].is_null());
        assert_eq!(serde_json::to_value(Mode::Question).unwrap(), "question");
        assert_eq!(serde_json::to_value(Mode::Info).unwrap(), "info");
    }

    #[test]
    fn slack_ids_are_checked_before_lookup() {
        assert!(valid_slack_id("U062UG485EE"));
        assert!(!valid_slack_id("u062ug485ee"));
        assert!(!valid_slack_id("../reset"));
        assert!(!valid_slack_id(""));
    }

    #[test]
    fn snooze_labels() {
        assert_eq!(snooze_label(30), "30 minutes");
        assert_eq!(snooze_label(60), "1 hour");
        assert_eq!(snooze_label(120), "2 hours");
    }

    #[test]
    fn prompt_state_roundtrip() {
        let s = AppState::new();
        assert!(s.prompt().is_none());
        s.set_prompt(Some(BytePrompt::info("hi", "happy")));
        assert_eq!(s.prompt().unwrap().text, "hi");
        s.set_prompt(None);
        assert!(s.prompt().is_none());
    }
}
