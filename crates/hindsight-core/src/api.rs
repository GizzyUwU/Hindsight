//! Wire types shared by the daemon, the server and the desktop app.
//!
//! Raw events never appear here: only per-minute totals and the latest chain head.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use crate::attention::MinuteBucket;

// ---------------------------------------------------------------------------
// Sync (daemon -> server)
// ---------------------------------------------------------------------------

/// Latest hash-chain head of a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainHead {
    /// Sequence number of the newest sealed batch.
    pub seq: u64,
    /// Hex blake3 hash of that batch.
    pub hash: String,
    /// Total number of events sealed into the chain so far.
    pub event_count: u64,
    #[serde(default, with = "chrono::serde::ts_milliseconds_option")]
    pub last_event_ts: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRequest {
    pub schema_version: u16,
    pub buckets: Vec<MinuteBucket>,
    pub chain_head: Option<ChainHead>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncResponse {
    /// Server clock when the sync was received (used to detect backdated submissions).
    pub received_at: DateTime<Utc>,
    pub accepted_buckets: u32,
}

// ---------------------------------------------------------------------------
// Device-code login (RFC 8628 style)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCodeRequest {
    /// Human-friendly device name, e.g. the hostname.
    pub device_name: String,
    pub platform: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceTokenRequest {
    pub device_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceTokenResponse {
    /// Per-device API key. Shown once; the server stores only a hash.
    pub api_key: String,
    pub device_id: Uuid,
    pub username: String,
    /// The user's Slack ID from Hack Club Auth, for showing their Slack profile picture.
    #[serde(default)]
    pub slack_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceTokenError {
    AuthorizationPending,
    SlowDown,
    ExpiredToken,
    AccessDenied,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceErrorBody {
    pub error: DeviceTokenError,
}

// ---------------------------------------------------------------------------
// Stats (WakaTime / Hackatime compatible, plus Hindsight extras)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatsProject {
    pub name: String,
    pub total_seconds: f64,
    pub percent: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatsData {
    pub username: String,
    pub range: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub total_seconds: f64,
    pub human_readable_total: String,
    pub daily_average: f64,
    pub human_readable_daily_average: String,
    pub projects: Vec<StatsProject>,
    pub languages: Vec<StatsProject>,
    pub editors: Vec<StatsProject>,
    pub status: String,
    pub is_up_to_date: bool,
    // Hindsight extras
    pub human_seconds: f64,
    pub ai_assisted_seconds: f64,
    pub checkin_count: u64,
}

/// WakaTime wraps stats in `{ "data": { ... } }`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatsResponse {
    pub data: StatsData,
}

/// `1 hr 5 mins` style, as WakaTime prints it.
pub fn human_readable(seconds: f64) -> String {
    let total_min = (seconds.max(0.0) / 60.0).floor() as u64;
    let (h, m) = (total_min / 60, total_min % 60);
    match (h, m) {
        (0, 0) => "0 mins".to_string(),
        (0, m) => format!("{m} min{}", if m == 1 { "" } else { "s" }),
        (h, 0) => format!("{h} hr{}", if h == 1 { "" } else { "s" }),
        (h, m) => format!(
            "{h} hr{} {m} min{}",
            if h == 1 { "" } else { "s" },
            if m == 1 { "" } else { "s" }
        ),
    }
}

// ---------------------------------------------------------------------------
// Local daemon API (desktop app / CLI -> daemon)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub version: String,
    pub uptime_s: u64,
    pub event_count: u64,
    pub pending_events: u64,
    pub chain_head: Option<ChainHead>,
    pub last_sync_at: Option<DateTime<Utc>>,
    pub logged_in: bool,
    /// The Hindsight username this computer is signed in as.
    #[serde(default)]
    pub username: Option<String>,
    /// Slack ID of the signed-in user, when Hack Club Auth shared it.
    #[serde(default)]
    pub slack_id: Option<String>,
    pub snoozed_until: Option<DateTime<Utc>>,
    /// Attention window length in seconds.
    pub attention_window_s: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ByteQuestion {
    pub id: Uuid,
    pub text: String,
    /// Which Byte sprite to show: `wave`, `happy` or `nerd`.
    pub mood: String,
    pub project: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ByteNextResponse {
    pub question: Option<ByteQuestion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckinRequest {
    /// `None` when skipped.
    pub question_id: Option<Uuid>,
    pub skipped: bool,
    /// The answer. Only its length and hash are ever stored.
    #[serde(default)]
    pub answer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteRequest {
    /// Only its length and hash are ever stored.
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnoozeRequest {
    pub minutes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecapProject {
    pub project: Option<String>,
    /// Your own time: prompting, reviewing, editing, answering check-ins, or any input
    /// at the computer.
    pub human_seconds: u64,
    /// An agent was working while you were present. Counts toward effort.
    pub ai_assisted_seconds: u64,
    /// An agent was running with no one there. Not effort.
    #[serde(default)]
    pub unattended_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recap {
    pub date: String,
    pub human_seconds: u64,
    pub ai_assisted_seconds: u64,
    #[serde(default)]
    pub unattended_seconds: u64,
    pub checkins: u64,
    pub projects: Vec<RecapProject>,
}

impl Recap {
    /// Everything that counts: your own time plus agent time while you were present.
    pub fn effort_seconds(&self) -> u64 {
        self.human_seconds + self.ai_assisted_seconds
    }

    /// Effort plus agent time with no one there. The two never overlap.
    pub fn total_seconds(&self) -> u64 {
        self.effort_seconds() + self.unattended_seconds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_readable_formats() {
        assert_eq!(human_readable(0.0), "0 mins");
        assert_eq!(human_readable(60.0), "1 min");
        assert_eq!(human_readable(3600.0), "1 hr");
        assert_eq!(human_readable(3900.0), "1 hr 5 mins");
        assert_eq!(human_readable(7320.0), "2 hrs 2 mins");
    }

    #[test]
    fn sync_request_roundtrip() {
        let req = SyncRequest {
            schema_version: 1,
            buckets: vec![MinuteBucket {
                minute: 60,
                project: Some("p".into()),
                human_s: 10,
                ai_s: 20,
                checkins: 1,
            }],
            chain_head: Some(ChainHead {
                seq: 3,
                hash: "ab".repeat(32),
                event_count: 9,
                last_event_ts: None,
            }),
        };
        let json = serde_json::to_string(&req).unwrap();
        assert_eq!(serde_json::from_str::<SyncRequest>(&json).unwrap(), req);
    }

    #[test]
    fn device_error_is_snake_case() {
        let s = serde_json::to_string(&DeviceErrorBody {
            error: DeviceTokenError::SlowDown,
        })
        .unwrap();
        assert_eq!(s, r#"{"error":"slow_down"}"#);
    }
}
