//! `GET /api/v1/checkins?start=..&end=..`: your own Byte answers, notes and snapshots.
//!
//! Only the devices of the user who wrote them can read them (device API key). They never
//! appear in public stats, the public profile or the WebSocket stream.

use axum::extract::{Query, State};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use hindsight_core::api::{CheckinEntry, CheckinsResponse};
use hindsight_core::Event;
use serde::Deserialize;
use sqlx::types::Json as SqlJson;

use crate::auth::DeviceAuth;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const MAX_RANGE: Duration = Duration::days(31);

#[derive(Debug, Deserialize)]
pub struct CheckinsQuery {
    /// Unix milliseconds.
    pub start: i64,
    /// Unix milliseconds. Defaults to now.
    pub end: Option<i64>,
}

pub fn resolve_range(
    q: &CheckinsQuery,
    now: DateTime<Utc>,
) -> Result<(DateTime<Utc>, DateTime<Utc>), &'static str> {
    let start = DateTime::from_timestamp_millis(q.start).ok_or("start is out of range")?;
    let end = match q.end {
        Some(ms) => DateTime::from_timestamp_millis(ms).ok_or("end is out of range")?,
        None => now,
    };
    if end <= start {
        return Err("end must be after start");
    }
    if end - start > MAX_RANGE {
        return Err("range too large (max 31 days)");
    }
    Ok((start, end))
}

pub fn entry(e: Event) -> CheckinEntry {
    CheckinEntry {
        ts: e.ts,
        kind: e.meta.checkin_kind,
        project: e.project,
        text: e.meta.checkin_text,
    }
}

pub async fn list(
    State(s): State<AppState>,
    auth: DeviceAuth,
    Query(q): Query<CheckinsQuery>,
) -> AppResult<Json<CheckinsResponse>> {
    let (start, end) = resolve_range(&q, Utc::now()).map_err(AppError::bad_request)?;
    let rows: Vec<(SqlJson<Event>,)> = sqlx::query_as(
        // An event uploaded by two devices (a re-login, a copied data folder) is listed once.
        "SELECT body FROM (
             SELECT DISTINCT ON (id) body, ts FROM events
             WHERE user_id = $1 AND ts >= $2 AND ts < $3 AND body->>'kind' = 'checkin_answered'
             ORDER BY id, device_id
         ) e
         ORDER BY ts",
    )
    .bind(auth.user_id)
    .bind(start)
    .bind(end)
    .fetch_all(&s.pool)
    .await?;
    Ok(Json(CheckinsResponse {
        checkins: rows.into_iter().map(|(SqlJson(e),)| entry(e)).collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn ranges_are_checked() {
        let now = Utc.with_ymd_and_hms(2026, 11, 21, 12, 0, 0).unwrap();
        let ms = |d: DateTime<Utc>| d.timestamp_millis();
        let q = |start, end| CheckinsQuery { start, end };
        let day = now - Duration::days(1);
        assert_eq!(resolve_range(&q(ms(day), None), now), Ok((day, now)));
        assert!(resolve_range(&q(ms(now), Some(ms(day))), now).is_err());
        assert!(resolve_range(&q(ms(now - Duration::days(40)), None), now).is_err());
    }
}
