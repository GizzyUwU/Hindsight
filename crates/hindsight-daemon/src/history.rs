//! History for the dashboard: one rollup per local day since tracking started.
//!
//! This computer's events are rolled up here; your other devices' days come from the server
//! (`GET /api/v1/rollups`, built from their uploaded events) and are added in. When the
//! server is reachable its official per-day effort (all your devices, its rules) replaces
//! the local numbers, the same way today's recap works. Finished days are cached; the last week is recomputed so
//! late events (editor heartbeats can arrive days later) still land.
//!
//! Two background jobs add to it: checking whether the agent's lines are still in the repo
//! a week later, and asking your own Claude for a one-line summary of finished days. Both
//! are uploaded with each sync (see `sync::sync_extras`), and the server's copies, from all
//! devices, replace the local ones here too.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use hindsight_core::api::{HistoryResponse, RollupsResponse, MAX_HISTORY_DAYS, MAX_SUMMARY_CHARS};
use serde::{Deserialize, Serialize};

use crate::config::{Config, Device};
use crate::db::Db;
use crate::{git, hook, sync};
use hindsight_core::rollup::{self, DayRollup, ProjectDay, LOOKAHEAD, LOOKBEHIND, RECOMPUTE_DAYS};

const CACHE_TTL: StdDuration = StdDuration::from_secs(60);
const SERVER_TIMEOUT: StdDuration = StdDuration::from_secs(10);
/// Rolling up another device's days for the first time can take the server a while; after
/// that its finished days are cached.
const ROLLUPS_TIMEOUT: StdDuration = StdDuration::from_secs(30);
/// How old an agent-written line must be before we check whether you kept it.
pub const KEPT_AFTER: Duration = Duration::days(7);

#[derive(Debug, Clone, Serialize)]
pub struct HistoryPayload {
    /// `server` when effort numbers are the official ones, `local` when counted here.
    pub source: &'static str,
    /// First tracked day, `YYYY-MM-DD`.
    pub since: Option<String>,
    pub today: String,
    /// Every day from `since` to `today`, oldest first.
    pub days: Vec<DayRollup>,
    pub settings: Settings,
}

/// Dashboard settings, kept in the daemon's key/value table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// What your Claude plan costs per month, to show what you actually paid.
    pub plan_monthly_usd: Option<f64>,
    /// Let your own Claude write a one-line summary of each finished day.
    pub summaries: bool,
    /// Upload snapshot pictures for the website. On by default, as they always were; off,
    /// only each picture's commitment travels (see `crate::pictures`).
    pub upload_pictures: bool,
}

impl Settings {
    pub fn load(db: &Db) -> Result<Self> {
        Ok(Settings {
            plan_monthly_usd: db
                .kv_get("plan_monthly_usd")?
                .and_then(|v| v.parse().ok())
                .filter(|v: &f64| v.is_finite() && *v >= 0.0),
            summaries: db.kv_get("summaries")?.as_deref() != Some("off"),
            upload_pictures: db.kv_get("upload_pictures")?.as_deref() != Some("off"),
        })
    }

    pub fn save(&self, db: &Db) -> Result<()> {
        match self.plan_monthly_usd {
            Some(v) if v.is_finite() && v >= 0.0 => {
                db.kv_set("plan_monthly_usd", &v.to_string())?
            }
            _ => db.kv_set("plan_monthly_usd", "")?,
        }
        db.kv_set("summaries", if self.summaries { "on" } else { "off" })?;
        let uploads = if self.upload_pictures { "on" } else { "off" };
        db.kv_set("upload_pictures", uploads)?;
        db.kv_set_ms(SETTINGS_CHANGED_KEY, Utc::now())
    }
}

/// When [`Settings`] were last saved, so the server keeps the newest across devices.
pub const SETTINGS_CHANGED_KEY: &str = "settings_changed_at";

/// Local midnight at the start of `d`, in UTC (DST-safe).
pub fn midnight(d: NaiveDate) -> DateTime<Utc> {
    let naive = d.and_time(NaiveTime::MIN);
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map_or_else(|| naive.and_utc(), |t| t.with_timezone(&Utc))
}

fn local_date(t: DateTime<Utc>) -> NaiveDate {
    t.with_timezone(&Local).date_naive()
}

/// This computer's rollups, every day from the first event to today.
pub fn local_days(db: &Db, now: DateTime<Utc>) -> Result<Vec<DayRollup>> {
    let today = local_date(now);
    let Some(first) = db.first_event_ts()? else {
        return Ok(Vec::new());
    };
    let first = local_date(first).max(today - Duration::days(MAX_HISTORY_DAYS - 1));
    let rules = sync::rules(db);
    let mut out = Vec::new();
    let mut d = first;
    while d <= today {
        let date = d.format("%Y-%m-%d").to_string();
        let finished = d < today - Duration::days(RECOMPUTE_DAYS);
        let cached = if finished {
            db.day_cache_get(&date, rollup::VERSION)?
                .and_then(|j| serde_json::from_str::<DayRollup>(&j).ok())
        } else {
            None
        };
        let day = match cached {
            Some(day) => day,
            None => {
                let (start, end) = (midnight(d), midnight(d + Duration::days(1)));
                let events = db.events_between(
                    start - LOOKBEHIND,
                    (end + LOOKAHEAD).min(now + Duration::seconds(1)),
                )?;
                let day = rollup::compute(&events, &rules, start, end, now, &date);
                if finished {
                    db.day_cache_set(&date, rollup::VERSION, &serde_json::to_string(&day)?)?;
                }
                day
            }
        };
        out.push(day);
        d += Duration::days(1);
    }
    Ok(out)
}

/// Kept-code results, filed under the day each line was written.
fn add_kept(db: &Db, days: &mut [DayRollup]) -> Result<()> {
    let index: HashMap<String, usize> = days
        .iter()
        .enumerate()
        .map(|(i, d)| (d.date.clone(), i))
        .collect();
    for (project, hour, lines, kept) in db.kept_by_hour()? {
        let date = local_date(hour).format("%Y-%m-%d").to_string();
        let Some(&i) = index.get(&date) else { continue };
        let day = &mut days[i];
        day.ai_lines_checked += lines;
        day.ai_lines_kept += kept;
        if let Some(p) = day
            .projects
            .iter_mut()
            .find(|p| p.project.as_deref() == Some(project.as_str()))
        {
            p.ai_lines_checked += lines;
            p.ai_lines_kept += kept;
        }
    }
    Ok(())
}

fn add_summaries(db: &Db, days: &mut [DayRollup]) -> Result<()> {
    let summaries: HashMap<String, String> = db.summaries()?.into_iter().collect();
    for d in days {
        d.summary = summaries.get(&d.date).cloned();
    }
    Ok(())
}

/// Add your other devices' days (rolled up by the server) to this computer's, keeping one
/// entry per day from the earliest of either through `today`.
pub fn merge_remote(
    local: Vec<DayRollup>,
    remote: Vec<DayRollup>,
    today: NaiveDate,
) -> Vec<DayRollup> {
    let mut by_date: BTreeMap<String, DayRollup> =
        local.into_iter().map(|d| (d.date.clone(), d)).collect();
    for r in remote {
        match by_date.get_mut(&r.date) {
            Some(d) => d.merge(&r),
            None => {
                by_date.insert(r.date.clone(), r);
            }
        }
    }
    let Some(first) = by_date
        .keys()
        .next()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut d = first;
    while d <= today {
        let date = d.format("%Y-%m-%d").to_string();
        out.push(by_date.remove(&date).unwrap_or_else(|| DayRollup {
            date,
            ..DayRollup::default()
        }));
        d += Duration::days(1);
    }
    out
}

/// Replace local effort with the server's official numbers. A day the server has nothing
/// for had no credited time, except today, which may not be uploaded yet.
pub fn apply_official(days: &mut [DayRollup], resp: &HistoryResponse, today: &str) {
    let official: HashMap<&str, _> = resp.days.iter().map(|d| (d.date.as_str(), d)).collect();
    for day in days.iter_mut() {
        let Some(server) = official.get(day.date.as_str()) else {
            if day.date != today {
                day.hand = 0;
                day.ai = 0;
                day.away = 0;
                for p in &mut day.projects {
                    (p.hand, p.ai, p.away) = (0, 0, 0);
                }
                day.official = true;
            }
            continue;
        };
        for p in &mut day.projects {
            (p.hand, p.ai, p.away) = (0, 0, 0);
        }
        for sp in &server.projects {
            let p: &mut ProjectDay = day.project_mut(&sp.project);
            p.hand = sp.human_seconds;
            p.ai = sp.ai_assisted_seconds;
            p.away = sp.unattended_seconds;
        }
        day.hand = server.projects.iter().map(|p| p.human_seconds).sum();
        day.ai = server.projects.iter().map(|p| p.ai_assisted_seconds).sum();
        day.away = server.projects.iter().map(|p| p.unattended_seconds).sum();
        day.checkins = day
            .checkins
            .max(server.projects.iter().map(|p| p.checkins).sum());
        day.projects
            .sort_by_key(|p| std::cmp::Reverse((p.hand + p.ai, p.last_ts)));
        day.official = true;
    }
    apply_server_extras(days, resp);
}

/// Kept agent code and day summaries as the server holds them, from all devices. A server
/// too old to know kept code leaves the local numbers alone; a day the server has no
/// summary for keeps the local one.
fn apply_server_extras(days: &mut [DayRollup], resp: &HistoryResponse) {
    let index: HashMap<String, usize> = days
        .iter()
        .enumerate()
        .map(|(i, d)| (d.date.clone(), i))
        .collect();
    if let Some(kept) = &resp.kept {
        for day in days.iter_mut() {
            (day.ai_lines_checked, day.ai_lines_kept) = (0, 0);
            for p in &mut day.projects {
                (p.ai_lines_checked, p.ai_lines_kept) = (0, 0);
            }
        }
        for k in kept {
            let Some(&i) = index.get(&k.date) else {
                continue;
            };
            let day = &mut days[i];
            day.ai_lines_checked += k.lines;
            day.ai_lines_kept += k.kept;
            let p = day.project_mut(&k.project);
            p.ai_lines_checked += k.lines;
            p.ai_lines_kept += k.kept;
        }
    }
    for s in &resp.summaries {
        if let Some(&i) = index.get(&s.date) {
            days[i].summary = Some(s.text.clone());
        }
    }
}

pub struct History {
    client: reqwest::Client,
    cache: Mutex<Option<(Instant, Arc<HistoryPayload>)>>,
}

impl History {
    pub fn new() -> Result<Self> {
        Ok(History {
            client: sync::client_with_timeout(SERVER_TIMEOUT)?,
            cache: Mutex::new(None),
        })
    }

    pub fn invalidate(&self) {
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// `GET <path>?start=..&end=..&tz=..` on the server, for the days in `[start, end)`.
    async fn fetch<T: serde::de::DeserializeOwned>(
        &self,
        device: &Device,
        path: &str,
        (start, end): (DateTime<Utc>, DateTime<Utc>),
        timeout: StdDuration,
    ) -> Result<T> {
        let tz = iana_time_zone::get_timezone().context("reading the time zone")?;
        let url = reqwest::Url::parse_with_params(
            &format!("{}{path}", device.server_url),
            &[
                ("start", start.timestamp_millis().to_string()),
                ("end", end.timestamp_millis().to_string()),
                ("tz", tz),
            ],
        )?;
        let resp = self
            .client
            .get(url)
            .bearer_auth(&device.api_key)
            .timeout(timeout)
            .send()
            .await
            .context("contacting server")?;
        if !resp.status().is_success() {
            anyhow::bail!("server rejected {path}: HTTP {}", resp.status());
        }
        resp.json()
            .await
            .with_context(|| format!("decoding {path}"))
    }

    pub async fn get(&self, db: &Db, cfg: &Config) -> Result<Arc<HistoryPayload>> {
        if let Some((at, p)) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if at.elapsed() < CACHE_TTL {
                return Ok(p.clone());
            }
        }
        let now = Utc::now();
        let today_date = local_date(now);
        let today = today_date.format("%Y-%m-%d").to_string();
        let mut days = local_days(db, now)?;
        add_kept(db, &mut days)?;
        add_summaries(db, &mut days)?;

        let mut source = "local";
        if let Some(device) = Device::load(cfg) {
            // The whole span the server answers: your other computers may go back further
            // than this one.
            let range = (
                midnight(today_date - Duration::days(MAX_HISTORY_DAYS - 1)),
                midnight(today_date + Duration::days(1)),
            );
            let (official, remote) = tokio::join!(
                self.fetch::<HistoryResponse>(&device, "/api/v1/history", range, SERVER_TIMEOUT),
                self.fetch::<RollupsResponse>(&device, "/api/v1/rollups", range, ROLLUPS_TIMEOUT),
            );
            match remote {
                Ok(r) => days = merge_remote(days, r.days, today_date),
                Err(e) => tracing::debug!("other devices' days unavailable: {e:#}"),
            }
            match official {
                Ok(resp) => {
                    apply_official(&mut days, &resp, &today);
                    source = "server";
                }
                Err(e) => tracing::debug!("official history unavailable, using local: {e:#}"),
            }
        }

        let payload = Arc::new(HistoryPayload {
            source,
            since: days.first().map(|d| d.date.clone()),
            today,
            days,
            settings: Settings::load(db)?,
        });
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Instant::now(), payload.clone()));
        Ok(payload)
    }
}

// ---- kept AI code ---------------------------------------------------------------------

/// Largest file read when looking for the agent's lines.
const MAX_SCAN_FILE: u64 = 1024 * 1024;
const MAX_SCAN_FILES: usize = 50_000;

/// For every agent-written line at least a week old and not yet checked, record whether it
/// is still anywhere in its repo. Returns how many lines were checked.
pub fn check_kept(db: &Db, now: DateTime<Utc>) -> Result<u64> {
    let cutoff = now - KEPT_AFTER;
    let hasher = db.hasher()?;
    let mut checked = 0;
    for project in db.projects_with_unchecked_lines(cutoff)? {
        let Some(root) = db.repo_root(&project)?.map(PathBuf::from) else {
            continue;
        };
        if !root.is_dir() {
            continue;
        }
        let mut present = HashSet::new();
        for file in git::tracked_files(&root).into_iter().take(MAX_SCAN_FILES) {
            if std::fs::metadata(&file).map_or(true, |m| m.len() > MAX_SCAN_FILE) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue; // binary or not UTF-8
            };
            present.extend(
                text.lines()
                    .filter_map(hook::tracked_line)
                    .map(|l| hook::line_hash(&hasher, l)),
            );
        }
        let results: Vec<(String, bool)> = db
            .unchecked_lines(&project, cutoff)?
            .into_iter()
            .map(|h| {
                let kept = present.contains(&h);
                (h, kept)
            })
            .collect();
        checked += results.len() as u64;
        db.set_kept(&project, &results)?;
    }
    Ok(checked)
}

// ---- day summaries -------------------------------------------------------------------------

/// Only days with at least this much effort get a summary.
const SUMMARY_MIN_EFFORT: u64 = 10 * 60;
/// How far back summaries are written.
const SUMMARY_DAYS: i64 = 14;
/// Summaries written per run, so a first run doesn't call Claude a dozen times at once.
const SUMMARIES_PER_RUN: usize = 3;
const SUMMARY_TIMEOUT: StdDuration = StdDuration::from_secs(180);

fn hm(secs: u64) -> String {
    let m = secs / 60;
    if m >= 60 {
        format!("{}h {:02}m", m / 60, m % 60)
    } else {
        format!("{m}m")
    }
}

/// The prompt for one day's summary: numbers, project names and what you wrote to Byte.
pub fn summary_prompt(day: &DayRollup) -> String {
    let mut s = String::from(
        "Write a summary of this person's coding day for their own dashboard. One or two \
         sentences, second person, past tense, under 220 characters, plain text, no greeting, \
         no markdown, no numbers that aren't given. Use only these facts.\n\n",
    );
    s += &format!("Date: {}\n", day.date);
    s += &format!(
        "Effort: {} ({} hands-on, {} watching the agent); the agent also ran {} with nobody there\n",
        hm(day.effort()),
        hm(day.hand),
        hm(day.ai),
        hm(day.away)
    );
    let projects: Vec<String> = day
        .projects
        .iter()
        .filter(|p| p.hand + p.ai > 0)
        .take(5)
        .map(|p| {
            format!(
                "{} {}",
                p.project.as_deref().unwrap_or("no project"),
                hm(p.hand + p.ai)
            )
        })
        .collect();
    if !projects.is_empty() {
        s += &format!("Projects: {}\n", projects.join(", "));
    }
    let mut langs: Vec<_> = day.languages.iter().collect();
    langs.sort_by_key(|(_, v)| std::cmp::Reverse(**v));
    if !langs.is_empty() {
        let names: Vec<&str> = langs.iter().take(3).map(|(k, _)| k.as_str()).collect();
        s += &format!("Languages: {}\n", names.join(", "));
    }
    s += &format!(
        "Prompts: {} across {} agent sessions; commits: {}; check-ins answered: {}\n",
        day.prompts, day.tasks, day.commits, day.checkins
    );
    let notes: Vec<String> = day
        .markers
        .iter()
        .filter_map(|m| {
            let t = Utc
                .timestamp_millis_opt(m.ts)
                .single()?
                .with_timezone(&Local);
            m.text
                .as_ref()
                .map(|text| format!("- {} {}", t.format("%H:%M"), text.trim()))
        })
        .take(20)
        .collect();
    if !notes.is_empty() {
        s += "Their own notes and check-in answers:\n";
        s += &notes.join("\n");
        s.push('\n');
    }
    s
}

/// Run your own Claude Code (`claude -p`) on `prompt`. Its hooks are told to record nothing,
/// so writing a summary never counts as you working.
async fn ask_claude(prompt: &str) -> Result<String> {
    use tokio::io::AsyncWriteExt;
    let mut last_err = None;
    for exe in ["claude", "claude.cmd", "claude.exe"] {
        let mut cmd = tokio::process::Command::new(exe);
        cmd.args(["-p", "--model", "haiku", "--output-format", "text"])
            .env("HINDSIGHT_SKIP_EMIT", "1")
            .current_dir(std::env::temp_dir())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                last_err = Some(anyhow::anyhow!("claude CLI not found"));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(prompt.as_bytes()).await?;
        }
        let out = tokio::time::timeout(SUMMARY_TIMEOUT, child.wait_with_output())
            .await
            .context("claude took too long")??;
        if !out.status.success() {
            anyhow::bail!("claude exited with {}", out.status);
        }
        let text: String = String::from_utf8_lossy(&out.stdout)
            .trim()
            .chars()
            .take(MAX_SUMMARY_CHARS)
            .collect();
        if text.is_empty() {
            anyhow::bail!("claude returned nothing");
        }
        return Ok(text);
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("claude CLI not found")))
}

/// Whether the `claude` CLI can be started at all.
pub async fn claude_available() -> bool {
    for exe in ["claude", "claude.cmd", "claude.exe"] {
        let mut cmd = tokio::process::Command::new(exe);
        cmd.arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        if let Ok(Ok(status)) = tokio::time::timeout(StdDuration::from_secs(10), cmd.status()).await
        {
            if status.success() {
                return true;
            }
        }
    }
    false
}

/// Write summaries for recent finished days that don't have one.
pub async fn write_summaries(db: &Db, cfg: &Config, history: &History) -> Result<usize> {
    if !Settings::load(db)?.summaries {
        return Ok(0);
    }
    let payload = history.get(db, cfg).await?;
    let oldest = (local_date(Utc::now()) - Duration::days(SUMMARY_DAYS))
        .format("%Y-%m-%d")
        .to_string();
    let todo: Vec<&DayRollup> = payload
        .days
        .iter()
        .rev()
        .filter(|d| {
            d.date < payload.today
                && d.date >= oldest
                && d.summary.is_none()
                && d.effort() >= SUMMARY_MIN_EFFORT
        })
        .take(SUMMARIES_PER_RUN)
        .collect();
    let mut written = 0;
    for day in todo {
        let text = ask_claude(&summary_prompt(day)).await?;
        db.set_summary(&day.date, &text)?;
        written += 1;
    }
    if written > 0 {
        history.invalidate();
    }
    Ok(written)
}

/// Hourly: check kept code and write missing summaries. Quiet between runs.
pub async fn run_loop(db: Db, cfg: Arc<Config>, history: Arc<History>) {
    tokio::time::sleep(StdDuration::from_secs(120)).await;
    loop {
        let db2 = db.clone();
        match tokio::task::spawn_blocking(move || check_kept(&db2, Utc::now())).await {
            Ok(Ok(n)) if n > 0 => {
                tracing::info!(lines = n, "checked which agent-written lines you kept");
                history.invalidate();
            }
            Ok(Err(e)) => tracing::warn!("checking kept code failed: {e:#}"),
            _ => {}
        }
        match write_summaries(&db, &cfg, &history).await {
            Ok(n) if n > 0 => tracing::info!(days = n, "wrote day summaries"),
            Err(e) => tracing::debug!("day summaries skipped: {e:#}"),
            _ => {}
        }
        tokio::time::sleep(StdDuration::from_secs(3600)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use hindsight_core::api::{DaySummary, HistoryDay, HistoryProject, KeptDay};
    use hindsight_core::{Event, EventKind, Source};

    fn day(date: &str, hand: u64) -> DayRollup {
        let mut d = DayRollup {
            date: date.into(),
            hand,
            ..DayRollup::default()
        };
        d.project_mut(&Some("local-only".into())).hand = hand;
        d
    }

    #[test]
    fn official_numbers_replace_local_ones() {
        let mut days = vec![
            day("2026-11-19", 100),
            day("2026-11-20", 100),
            day("2026-11-21", 50),
        ];
        let resp = HistoryResponse {
            days: vec![HistoryDay {
                date: "2026-11-20".into(),
                projects: vec![HistoryProject {
                    project: Some("hindsight".into()),
                    human_seconds: 600,
                    ai_assisted_seconds: 300,
                    unattended_seconds: 60,
                    checkins: 2,
                }],
            }],
            kept: None,
            summaries: vec![],
        };
        apply_official(&mut days, &resp, "2026-11-21");
        // Nothing on the server for a past day: no credited time.
        assert_eq!(days[0].hand, 0);
        assert!(days[0].official);
        // The server's day wins, project by project.
        assert_eq!((days[1].hand, days[1].ai, days[1].away), (600, 300, 60));
        assert_eq!(days[1].projects[0].project.as_deref(), Some("hindsight"));
        assert_eq!(days[1].checkins, 2);
        // Today isn't uploaded yet: the local number stays.
        assert_eq!(days[2].hand, 50);
        assert!(!days[2].official);
    }

    #[test]
    fn server_kept_code_and_summaries_replace_local_ones() {
        let mut days = vec![day("2026-11-19", 100), day("2026-11-20", 100)];
        for d in &mut days {
            d.ai_lines_checked = 10;
            d.ai_lines_kept = 9;
            d.summary = Some("local".into());
        }
        // An older server: kept code and summaries stay as counted here.
        let mut resp = HistoryResponse {
            days: vec![],
            kept: None,
            summaries: vec![],
        };
        apply_official(&mut days, &resp, "2026-11-21");
        assert_eq!((days[0].ai_lines_checked, days[0].ai_lines_kept), (10, 9));
        assert_eq!(days[0].summary.as_deref(), Some("local"));

        resp.kept = Some(vec![KeptDay {
            date: "2026-11-20".into(),
            project: Some("hindsight".into()),
            lines: 40,
            kept: 30,
        }]);
        resp.summaries = vec![DaySummary {
            date: "2026-11-20".into(),
            text: "from the laptop".into(),
        }];
        apply_official(&mut days, &resp, "2026-11-21");
        assert_eq!((days[0].ai_lines_checked, days[0].ai_lines_kept), (0, 0));
        assert_eq!((days[1].ai_lines_checked, days[1].ai_lines_kept), (40, 30));
        let p = days[1]
            .projects
            .iter()
            .find(|p| p.project.as_deref() == Some("hindsight"))
            .unwrap();
        assert_eq!((p.ai_lines_checked, p.ai_lines_kept), (40, 30));
        assert_eq!(days[0].summary.as_deref(), Some("local"));
        assert_eq!(days[1].summary.as_deref(), Some("from the laptop"));
    }

    #[test]
    fn other_devices_days_are_added_and_fill_the_calendar() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 22).unwrap();
        let mut laptop_old = day("2026-11-18", 0);
        laptop_old.prompts = 4;
        let mut laptop_today = day("2026-11-21", 0);
        laptop_today.commits = 2;
        let local = vec![
            day("2026-11-20", 100),
            day("2026-11-21", 50),
            day("2026-11-22", 0),
        ];
        let days = merge_remote(local, vec![laptop_old, laptop_today], today);
        let dates: Vec<&str> = days.iter().map(|d| d.date.as_str()).collect();
        // The laptop goes back further than this computer; the gap is filled with empty days.
        assert_eq!(
            dates,
            [
                "2026-11-18",
                "2026-11-19",
                "2026-11-20",
                "2026-11-21",
                "2026-11-22"
            ]
        );
        assert_eq!(days[0].prompts, 4);
        assert!(days[1].is_empty());
        assert_eq!((days[3].hand, days[3].commits), (50, 2));
        // Nothing anywhere: no days.
        assert!(merge_remote(vec![], vec![], today).is_empty());
    }

    #[test]
    fn local_days_cover_every_day_and_cache_finished_ones() {
        let db = Db::open_in_memory().unwrap();
        let now = Utc::now();
        let old = midnight(local_date(now) - Duration::days(20)) + Duration::hours(12);
        for secs in [0, 30] {
            db.insert_event(&Event::new(
                old + Duration::seconds(secs),
                Source::Editor,
                EventKind::EditorActivity,
            ))
            .unwrap();
        }
        let days = local_days(&db, now).unwrap();
        assert_eq!(days.len(), 21);
        assert_eq!(days[0].hand, 30);
        assert!(db
            .day_cache_get(&days[0].date, rollup::VERSION)
            .unwrap()
            .is_some());
        assert!(db
            .day_cache_get(&days[20].date, rollup::VERSION)
            .unwrap()
            .is_none());
    }

    #[test]
    fn summary_prompt_has_facts_and_notes() {
        let mut d = day("2026-11-20", 3600);
        d.markers.push(rollup::Marker {
            ts: 0,
            kind: rollup::MarkerKind::Note,
            project: None,
            text: Some("switched the crate to sqlx".into()),
            branch: None,
            commit: None,
            files_changed: None,
            lines_added: None,
            lines_removed: None,
            by_agent: false,
        });
        let p = summary_prompt(&d);
        assert!(p.contains("Effort: 1h 00m"));
        assert!(p.contains("local-only 1h 00m"));
        assert!(p.contains("switched the crate to sqlx"));
    }

    #[test]
    fn settings_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(
            Settings::load(&db).unwrap(),
            Settings {
                plan_monthly_usd: None,
                summaries: true,
                upload_pictures: true,
            }
        );
        let s = Settings {
            plan_monthly_usd: Some(20.0),
            summaries: false,
            upload_pictures: false,
        };
        s.save(&db).unwrap();
        assert_eq!(Settings::load(&db).unwrap(), s);
    }
}
