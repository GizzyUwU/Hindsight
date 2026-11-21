//! Local SQLite storage: events, hash-chained batches and a tiny key/value table.
//!
//! One shared connection behind a mutex. Operations are sub-millisecond, so they are
//! called directly from async code (the daemon runs on a single-threaded runtime).
//! WAL mode + `busy_timeout` let `emit` processes write while the daemon is running.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeZone, Utc};
use hindsight_core::api::ChainHead;
use hindsight_core::chain::{self, Batch, Hash, GENESIS};
use hindsight_core::privacy::Hasher;
use hindsight_core::Event;
use rusqlite::{params, Connection, OptionalExtension};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS events (
    id        TEXT PRIMARY KEY,
    ts        INTEGER NOT NULL,
    kind      TEXT NOT NULL,
    project   TEXT,
    json      TEXT NOT NULL,
    batch_seq INTEGER
);
CREATE INDEX IF NOT EXISTS events_ts ON events(ts);
CREATE INDEX IF NOT EXISTS events_pending ON events(batch_seq) WHERE batch_seq IS NULL;

CREATE TABLE IF NOT EXISTS batches (
    seq         INTEGER PRIMARY KEY,
    prev_hash   BLOB NOT NULL,
    hash        BLOB NOT NULL,
    event_count INTEGER NOT NULL,
    first_ts    INTEGER NOT NULL,
    last_ts     INTEGER NOT NULL,
    created_at  INTEGER NOT NULL,
    synced_at   INTEGER
);

CREATE TABLE IF NOT EXISTS kv (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

fn ms_to_dt(ms: i64) -> DateTime<Utc> {
    Utc.timestamp_millis_opt(ms).single().unwrap_or_default()
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)
            .with_context(|| format!("opening database {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // Keep the page cache small: the daemon targets < 20 MB idle RSS.
        conn.pragma_update(None, "cache_size", -1024)?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(SCHEMA)?;
        Ok(Db {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---- key/value ------------------------------------------------------------

    pub fn kv_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn kv_set(&self, key: &str, value: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO kv(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn kv_get_ms(&self, key: &str) -> Result<Option<DateTime<Utc>>> {
        Ok(self
            .kv_get(key)?
            .and_then(|v| v.parse::<i64>().ok())
            .map(ms_to_dt))
    }

    pub fn kv_set_ms(&self, key: &str, ts: DateTime<Utc>) -> Result<()> {
        self.kv_set(key, &ts.timestamp_millis().to_string())
    }

    /// Per-device keyed hasher, with its random key created on first use.
    pub fn hasher(&self) -> Result<Hasher> {
        if let Some(h) = self.kv_get("hash_key")? {
            if let Ok(bytes) = hex::decode(h) {
                if let Ok(key) = <[u8; 32]>::try_from(bytes) {
                    return Ok(Hasher::new(key));
                }
            }
        }
        let mut key = [0u8; 32];
        rand::fill(&mut key);
        self.kv_set("hash_key", &hex::encode(key))?;
        Ok(Hasher::new(key))
    }

    // ---- events ---------------------------------------------------------------

    pub fn insert_event(&self, e: &Event) -> Result<()> {
        let json = serde_json::to_string(e)?;
        let kind = serde_json::to_value(e.kind)?;
        self.conn().execute(
            "INSERT OR IGNORE INTO events(id, ts, kind, project, json) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                e.id.to_string(),
                e.ts.timestamp_millis(),
                kind.as_str().unwrap_or_default(),
                e.project,
                json
            ],
        )?;
        Ok(())
    }

    pub fn events_since(&self, since: DateTime<Utc>) -> Result<Vec<Event>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT json FROM events WHERE ts >= ?1 ORDER BY ts, id")?;
        let rows = stmt.query_map([since.timestamp_millis()], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            // Skip rows written by a future schema we cannot read rather than failing.
            if let Ok(ev) = serde_json::from_str::<Event>(&row?) {
                out.push(ev);
            }
        }
        Ok(out)
    }

    /// Project of the most recent event that has one, if it happened at or after `since`.
    /// Used to attribute check-ins, notes and presence to what the user was just working on.
    /// Presence events are skipped, otherwise they would keep an old project alive forever.
    pub fn recent_project(&self, since: DateTime<Utc>) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT project FROM events
                 WHERE project IS NOT NULL AND kind NOT IN ('user_active', 'focus_lost') AND ts >= ?1
                 ORDER BY ts DESC LIMIT 1",
                [since.timestamp_millis()],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn event_count(&self) -> Result<u64> {
        Ok(self
            .conn()
            .query_row("SELECT COUNT(*) FROM events", [], |r| r.get::<_, i64>(0))?
            as u64)
    }

    pub fn pending_count(&self) -> Result<u64> {
        Ok(self.conn().query_row(
            "SELECT COUNT(*) FROM events WHERE batch_seq IS NULL",
            [],
            |r| r.get::<_, i64>(0),
        )? as u64)
    }

    // ---- hash chain -------------------------------------------------------------

    /// Seal all pending events into a new batch linked to the previous one.
    /// Returns the new batch sequence number, or `None` if nothing was pending.
    pub fn seal_pending(&self) -> Result<Option<u64>> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        let events: Vec<Event> = {
            let mut stmt =
                tx.prepare("SELECT json FROM events WHERE batch_seq IS NULL ORDER BY ts, id")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut v = Vec::new();
            for row in rows {
                v.push(serde_json::from_str::<Event>(&row?)?);
            }
            v
        };
        if events.is_empty() {
            return Ok(None);
        }

        let last: Option<(i64, Vec<u8>)> = tx
            .query_row(
                "SELECT seq, hash FROM batches ORDER BY seq DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (seq, prev): (u64, Hash) = match last {
            Some((seq, hash)) => (
                seq as u64 + 1,
                Hash::try_from(hash).map_err(|_| anyhow::anyhow!("corrupt batch hash"))?,
            ),
            None => (1, GENESIS),
        };

        let hash = chain::batch_hash(&prev, &events);
        let first_ts = events
            .first()
            .map(|e| e.ts.timestamp_millis())
            .unwrap_or_default();
        let last_ts = events
            .last()
            .map(|e| e.ts.timestamp_millis())
            .unwrap_or_default();
        tx.execute(
            "INSERT INTO batches(seq, prev_hash, hash, event_count, first_ts, last_ts, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                seq as i64,
                prev.to_vec(),
                hash.to_vec(),
                events.len() as i64,
                first_ts,
                last_ts,
                Utc::now().timestamp_millis()
            ],
        )?;
        tx.execute(
            "UPDATE events SET batch_seq = ?1 WHERE batch_seq IS NULL",
            [seq as i64],
        )?;
        tx.commit()?;
        Ok(Some(seq))
    }

    pub fn chain_head(&self) -> Result<Option<ChainHead>> {
        let conn = self.conn();
        let head: Option<(i64, Vec<u8>, i64)> = conn
            .query_row(
                "SELECT seq, hash, last_ts FROM batches ORDER BY seq DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((seq, hash, last_ts)) = head else {
            return Ok(None);
        };
        let event_count: i64 = conn.query_row(
            "SELECT COALESCE(SUM(event_count), 0) FROM batches",
            [],
            |r| r.get(0),
        )?;
        let hash: Hash = hash
            .try_into()
            .map_err(|_| anyhow::anyhow!("corrupt batch hash"))?;
        Ok(Some(ChainHead {
            seq: seq as u64,
            hash: chain::to_hex(&hash),
            event_count: event_count as u64,
            last_event_ts: Some(ms_to_dt(last_ts)),
        }))
    }

    pub fn mark_synced(&self, up_to_seq: u64) -> Result<()> {
        self.conn().execute(
            "UPDATE batches SET synced_at = ?1 WHERE seq <= ?2 AND synced_at IS NULL",
            params![Utc::now().timestamp_millis(), up_to_seq as i64],
        )?;
        Ok(())
    }

    /// Re-read every batch from disk and verify the whole chain.
    pub fn verify_chain(&self) -> Result<std::result::Result<u64, chain::ChainError>> {
        let conn = self.conn();
        let mut batches_stmt =
            conn.prepare("SELECT seq, prev_hash, hash FROM batches ORDER BY seq")?;
        let heads: Vec<(i64, Vec<u8>, Vec<u8>)> = batches_stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<_, _>>()?;

        let mut batches = Vec::with_capacity(heads.len());
        for (seq, prev, hash) in heads {
            let mut stmt =
                conn.prepare("SELECT json FROM events WHERE batch_seq = ?1 ORDER BY ts, id")?;
            let events = stmt
                .query_map([seq], |r| r.get::<_, String>(0))?
                .map(|row| Ok(serde_json::from_str::<Event>(&row?)?))
                .collect::<Result<Vec<_>>>()?;
            batches.push(Batch {
                seq: seq as u64,
                prev_hash: prev
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("corrupt hash"))?,
                hash: hash
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("corrupt hash"))?,
                events,
            });
        }
        Ok(chain::verify_chain(&batches).map(|()| batches.len() as u64))
    }

    pub fn last_sync_at(&self) -> Result<Option<DateTime<Utc>>> {
        self.kv_get_ms("last_sync_at")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hindsight_core::{EventKind, Source};

    fn ev(secs: i64, kind: EventKind) -> Event {
        Event::new(
            Utc.timestamp_opt(secs, 0).unwrap(),
            Source::ClaudeCode,
            kind,
        )
    }

    #[test]
    fn kv_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.kv_get("a").unwrap(), None);
        db.kv_set("a", "1").unwrap();
        db.kv_set("a", "2").unwrap();
        assert_eq!(db.kv_get("a").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn hasher_key_is_stable() {
        let db = Db::open_in_memory().unwrap();
        let a = db.hasher().unwrap().hash("x");
        let b = db.hasher().unwrap().hash("x");
        assert_eq!(a, b);
    }

    #[test]
    fn insert_is_idempotent_and_queryable() {
        let db = Db::open_in_memory().unwrap();
        let e = ev(100, EventKind::PromptSubmitted);
        db.insert_event(&e).unwrap();
        db.insert_event(&e).unwrap();
        assert_eq!(db.event_count().unwrap(), 1);
        assert_eq!(
            db.events_since(Utc.timestamp_opt(50, 0).unwrap())
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            db.events_since(Utc.timestamp_opt(150, 0).unwrap())
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn sealing_builds_a_verifiable_chain() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.seal_pending().unwrap(), None);
        assert!(db.chain_head().unwrap().is_none());

        db.insert_event(&ev(1, EventKind::PromptSubmitted)).unwrap();
        db.insert_event(&ev(2, EventKind::ToolUsed)).unwrap();
        assert_eq!(db.seal_pending().unwrap(), Some(1));
        assert_eq!(db.pending_count().unwrap(), 0);

        db.insert_event(&ev(3, EventKind::AgentRunFinished))
            .unwrap();
        assert_eq!(db.seal_pending().unwrap(), Some(2));

        let head = db.chain_head().unwrap().unwrap();
        assert_eq!(head.seq, 2);
        assert_eq!(head.event_count, 3);
        assert_eq!(head.hash.len(), 64);
        assert_eq!(db.verify_chain().unwrap(), Ok(2));
    }

    #[test]
    fn tampering_with_a_stored_event_breaks_verification() {
        let db = Db::open_in_memory().unwrap();
        db.insert_event(&ev(1, EventKind::PromptSubmitted)).unwrap();
        db.seal_pending().unwrap();
        db.conn()
            .execute(
                "UPDATE events SET json = replace(json, 'prompt_submitted', 'commit')",
                [],
            )
            .unwrap();
        assert!(db.verify_chain().unwrap().is_err());
    }

    #[test]
    fn mark_synced_sets_timestamp() {
        let db = Db::open_in_memory().unwrap();
        db.insert_event(&ev(1, EventKind::Commit)).unwrap();
        let seq = db.seal_pending().unwrap().unwrap();
        db.mark_synced(seq).unwrap();
        let n: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM batches WHERE synced_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }
}
