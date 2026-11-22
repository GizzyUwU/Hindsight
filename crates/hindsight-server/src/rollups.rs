//! `GET /api/v1/rollups`: your other devices' days for the dashboard, rolled up from their
//! uploaded events with the same code the daemon uses for its own (`hindsight_core::rollup`).
//! The daemon adds them to its own days, so a dashboard shows every computer's prompts,
//! tokens, commits, languages, timeline and notes, not only its own.
//!
//! Each device is rolled up on its own, as its daemon would. Finished days are cached per
//! device, time zone, rollup version and crediting rules; recent ones are recomputed on every
//! request, since late events can still change them.

use std::collections::{BTreeMap, HashMap};

use axum::extract::{Query, State};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use hindsight_core::api::RollupsResponse;
use hindsight_core::rollup::{self, DayRollup, LOOKAHEAD, LOOKBEHIND, RECOMPUTE_DAYS};
use hindsight_core::Event;
use sqlx::types::Json as SqlJson;
use uuid::Uuid;

use crate::auth::DeviceAuth;
use crate::credit;
use crate::error::AppResult;
use crate::history::{self, HistoryQuery};
use crate::state::AppState;

/// One local day: its `YYYY-MM-DD` and the UTC instants of its two midnights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    pub date: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// Whether a device whose events span `[first, last]` can have anything on `day`.
pub fn touches(day: &Day, first: DateTime<Utc>, last: DateTime<Utc>) -> bool {
    day.end > first && day.start - LOOKBEHIND <= last
}

/// Whether `day` is old enough that its rollup won't change any more.
pub fn finished(day: &Day, now: DateTime<Utc>) -> bool {
    day.end + Duration::days(RECOMPUTE_DAYS) <= now
}

/// The events of `sorted` (oldest first) that [`rollup::compute`] needs for `day`.
pub fn window<'a>(sorted: &'a [Event], day: &Day, now: DateTime<Utc>) -> &'a [Event] {
    let lo = day.start - LOOKBEHIND;
    let hi = (day.end + LOOKAHEAD).min(now + Duration::seconds(1));
    let a = sorted.partition_point(|e| e.ts < lo);
    let b = sorted.partition_point(|e| e.ts < hi).max(a);
    &sorted[a..b]
}

/// The local days from `start` to `end` in `tz`, with DST-correct midnights.
async fn days(
    pool: &sqlx::PgPool,
    tz: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> AppResult<Vec<Day>> {
    let rows: Vec<(String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT to_char(g.d, 'YYYY-MM-DD'), g.d AT TIME ZONE $1,
                (g.d + interval '1 day') AT TIME ZONE $1
         FROM generate_series(
                  (($2 AT TIME ZONE $1)::date)::timestamp,
                  ((($3 - interval '1 millisecond') AT TIME ZONE $1)::date)::timestamp,
                  interval '1 day') AS g(d)",
    )
    .bind(tz)
    .bind(start)
    .bind(end)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(date, start, end)| Day { date, start, end })
        .collect())
}

/// One device's rollup of each of `days` it has anything on, cached where finished.
async fn device_days(
    pool: &sqlx::PgPool,
    device: Uuid,
    (first, last): (DateTime<Utc>, DateTime<Utc>),
    days: &[Day],
    tz: &str,
    cfg: &hindsight_core::attention::AttentionConfig,
    now: DateTime<Utc>,
) -> AppResult<Vec<DayRollup>> {
    let rules = credit::rules_fingerprint(cfg);
    let wanted: Vec<&Day> = days.iter().filter(|d| touches(d, first, last)).collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }

    let cached: HashMap<String, DayRollup> = sqlx::query_as::<_, (String, SqlJson<DayRollup>)>(
        "SELECT to_char(day, 'YYYY-MM-DD'), body FROM device_day_rollups
         WHERE device_id = $1 AND tz = $2 AND version = $3 AND rules = $4",
    )
    .bind(device)
    .bind(tz)
    .bind(rollup::VERSION)
    .bind(&rules)
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|(date, SqlJson(day))| (date, day))
    .collect();

    let missing: Vec<&Day> = wanted
        .iter()
        .copied()
        .filter(|d| !(finished(d, now) && cached.contains_key(&d.date)))
        .collect();
    let mut computed: HashMap<String, DayRollup> = HashMap::new();
    if let (Some(lo), Some(hi)) = (missing.first(), missing.last()) {
        let events: Vec<Event> = sqlx::query_as::<_, (SqlJson<Event>,)>(
            "SELECT body FROM events WHERE device_id = $1 AND ts >= $2 AND ts < $3
             ORDER BY ts, batch_seq, idx",
        )
        .bind(device)
        .bind(lo.start - LOOKBEHIND)
        .bind(hi.end + LOOKAHEAD)
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|(SqlJson(e),)| e)
        .collect();
        let (mut dates, mut bodies) = (Vec::new(), Vec::new());
        for d in missing {
            let day = rollup::compute(window(&events, d, now), cfg, d.start, d.end, now, &d.date);
            if finished(d, now) {
                dates.push(d.date.clone());
                bodies.push(serde_json::to_value(&day).map_err(anyhow::Error::from)?);
            }
            computed.insert(d.date.clone(), day);
        }
        if !dates.is_empty() {
            sqlx::query(
                "INSERT INTO device_day_rollups (device_id, tz, day, version, rules, body)
                 SELECT $1, $2, t.d::date, $3, $4, t.b
                 FROM UNNEST($5::text[], $6::jsonb[]) AS t(d, b)
                 ON CONFLICT (device_id, tz, day) DO UPDATE
                 SET version = EXCLUDED.version, rules = EXCLUDED.rules, body = EXCLUDED.body,
                     computed_at = now()",
            )
            .bind(device)
            .bind(tz)
            .bind(rollup::VERSION)
            .bind(&rules)
            .bind(&dates)
            .bind(&bodies)
            .execute(pool)
            .await?;
        }
    }

    Ok(wanted
        .into_iter()
        .filter_map(|d| {
            computed
                .remove(&d.date)
                .or_else(|| cached.get(&d.date).cloned())
        })
        .filter(|day| !day.is_empty())
        .collect())
}

pub async fn get_rollups(
    State(s): State<AppState>,
    auth: DeviceAuth,
    Query(q): Query<HistoryQuery>,
) -> AppResult<Json<RollupsResponse>> {
    let (start, end) = history::check(&s.pool, &q).await?;
    let now = Utc::now();
    let devices: Vec<(Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT device_id, min(ts), max(ts) FROM events
         WHERE user_id = $1 AND device_id <> $2 AND ts < $4 AND ts >= $3 - interval '6 hours'
         GROUP BY device_id",
    )
    .bind(auth.user_id)
    .bind(auth.device_id)
    .bind(start)
    .bind(end)
    .fetch_all(&s.pool)
    .await?;
    if devices.is_empty() {
        return Ok(Json(RollupsResponse { days: Vec::new() }));
    }

    let days = days(&s.pool, &q.tz, start, end).await?;
    let cfg = s.cfg.attention();
    let mut merged: BTreeMap<String, DayRollup> = BTreeMap::new();
    for (device, first, last) in devices {
        for day in device_days(&s.pool, device, (first, last), &days, &q.tz, &cfg, now).await? {
            match merged.get_mut(&day.date) {
                Some(m) => m.merge(&day),
                None => {
                    merged.insert(day.date.clone(), day);
                }
            }
        }
    }
    Ok(Json(RollupsResponse {
        days: merged.into_values().collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use hindsight_core::{EventKind, Source};

    fn t(d: u32, h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, d, h, 0, 0).unwrap()
    }

    fn day(d: u32) -> Day {
        Day {
            date: format!("2026-11-{d:02}"),
            start: t(d, 0),
            end: t(d + 1, 0),
        }
    }

    #[test]
    fn days_outside_a_devices_events_are_skipped() {
        // Events from the 10th, 22:00 to the 12th, 03:00.
        let (first, last) = (t(10, 22), t(12, 3));
        assert!(!touches(&day(9), first, last));
        assert!(touches(&day(10), first, last));
        assert!(touches(&day(12), first, last));
        // A run going on at midnight reaches into the 13th only if it ran within 6 h of it.
        assert!(!touches(&day(13), first, last));
        assert!(touches(&day(13), first, t(12, 19)));
    }

    #[test]
    fn only_old_days_are_finished() {
        let now = t(20, 12);
        assert!(finished(&day(11), now));
        assert!(!finished(&day(12), now));
    }

    #[test]
    fn the_window_reaches_around_the_day_but_not_past_now() {
        let ev = |ts| Event::new(ts, Source::Editor, EventKind::EditorActivity);
        let events: Vec<Event> = [t(9, 12), t(9, 20), t(10, 9), t(11, 0), t(11, 2)]
            .into_iter()
            .map(ev)
            .collect();
        let w = window(&events, &day(10), t(20, 0));
        assert_eq!(
            w.iter().map(|e| e.ts).collect::<Vec<_>>(),
            [t(9, 20), t(10, 9), t(11, 0)]
        );
        let w = window(&events, &day(10), t(10, 10));
        assert_eq!(
            w.iter().map(|e| e.ts).collect::<Vec<_>>(),
            [t(9, 20), t(10, 9)]
        );
    }
}
