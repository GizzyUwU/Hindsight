//! Tamper-evident hash chain over batches of events.
//!
//! `batch_hash = blake3(prev_hash || canonical_json(events))`
//!
//! Canonical JSON: object keys sorted recursively, no insignificant whitespace, UTF-8.
//! We write the canonical form ourselves instead of relying on `serde_json`'s map
//! ordering, which changes if any crate in the build enables `preserve_order`.
//! Events contain no floats, so number formatting is unambiguous.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::event::Event;

/// A 32-byte blake3 digest.
pub type Hash = [u8; 32];

/// `prev_hash` of the very first batch.
pub const GENESIS: Hash = [0u8; 32];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ChainError {
    #[error("batch {seq}: prev_hash does not match the previous batch")]
    BrokenLink { seq: u64 },
    #[error("batch {seq}: hash does not match its events (tampered?)")]
    BadHash { seq: u64 },
    #[error("batch {seq}: sequence number is not contiguous")]
    BadSeq { seq: u64 },
    #[error("invalid hex hash")]
    BadHex,
}

/// Canonical JSON for any serializable value.
pub fn canonical_json<T: Serialize + ?Sized>(value: &T) -> String {
    // Serializing our own plain data types to a Value cannot fail.
    let v = serde_json::to_value(value).unwrap_or(Value::Null);
    let mut out = String::new();
    write_canonical(&v, &mut out);
    out
}

fn write_canonical(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => {
            out.push_str(&serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()));
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_else(|_| "\"\"".into()));
                out.push(':');
                write_canonical(&map[k], out);
            }
            out.push('}');
        }
    }
}

/// `blake3(prev_hash || canonical_json(events))`
pub fn batch_hash(prev: &Hash, events: &[Event]) -> Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(prev);
    hasher.update(canonical_json(events).as_bytes());
    *hasher.finalize().as_bytes()
}

pub fn to_hex(h: &Hash) -> String {
    hex::encode(h)
}

pub fn from_hex(s: &str) -> Result<Hash, ChainError> {
    let bytes = hex::decode(s).map_err(|_| ChainError::BadHex)?;
    bytes.try_into().map_err(|_| ChainError::BadHex)
}

/// A sealed batch of events linked to its predecessor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Batch {
    /// 1-based, contiguous.
    pub seq: u64,
    pub prev_hash: Hash,
    pub hash: Hash,
    pub events: Vec<Event>,
}

impl Batch {
    /// Seal `events` on top of `prev` (use [`GENESIS`] for the first batch).
    pub fn seal(seq: u64, prev: Hash, events: Vec<Event>) -> Batch {
        let hash = batch_hash(&prev, &events);
        Batch {
            seq,
            prev_hash: prev,
            hash,
            events,
        }
    }
}

/// Check that `batch` is the valid successor of a chain whose newest batch is
/// `(prev_seq, prev_hash)`. Use `(0, GENESIS)` for an empty chain.
pub fn verify_link(prev_seq: u64, prev_hash: &Hash, batch: &Batch) -> Result<(), ChainError> {
    if batch.seq != prev_seq + 1 {
        return Err(ChainError::BadSeq { seq: batch.seq });
    }
    if batch.prev_hash != *prev_hash {
        return Err(ChainError::BrokenLink { seq: batch.seq });
    }
    if batch_hash(&batch.prev_hash, &batch.events) != batch.hash {
        return Err(ChainError::BadHash { seq: batch.seq });
    }
    Ok(())
}

/// Verify a full chain starting from genesis.
pub fn verify_chain(batches: &[Batch]) -> Result<(), ChainError> {
    let (mut seq, mut prev) = (0, GENESIS);
    for b in batches {
        verify_link(seq, &prev, b)?;
        (seq, prev) = (b.seq, b.hash);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{EventKind, Source};
    use chrono::{TimeZone, Utc};

    fn ev(secs: i64, kind: EventKind) -> Event {
        let mut e = Event::new(
            Utc.timestamp_opt(secs, 0).unwrap(),
            Source::ClaudeCode,
            kind,
        );
        // deterministic id for stable assertions
        e.id = uuid::Uuid::from_u128(secs as u128);
        e
    }

    #[test]
    fn canonical_sorts_keys_and_is_compact() {
        let a: Value = serde_json::from_str(r#"{"b":1,"a":{"d":[1,2],"c":"x"}}"#).unwrap();
        let b: Value = serde_json::from_str(r#"{ "a" : {"c":"x","d":[1,2]}, "b":1 }"#).unwrap();
        assert_eq!(canonical_json(&a), r#"{"a":{"c":"x","d":[1,2]},"b":1}"#);
        assert_eq!(canonical_json(&a), canonical_json(&b));
    }

    #[test]
    fn canonical_escapes_strings() {
        let v = Value::String("a\"b\n".into());
        assert_eq!(canonical_json(&v), r#""a\"b\n""#);
    }

    #[test]
    fn hash_is_deterministic() {
        let events = vec![
            ev(1, EventKind::PromptSubmitted),
            ev(2, EventKind::ToolUsed),
        ];
        assert_eq!(batch_hash(&GENESIS, &events), batch_hash(&GENESIS, &events));
    }

    #[test]
    fn hash_depends_on_prev_and_events() {
        let events = vec![ev(1, EventKind::PromptSubmitted)];
        let h0 = batch_hash(&GENESIS, &events);
        assert_ne!(h0, batch_hash(&[1u8; 32], &events));
        assert_ne!(h0, batch_hash(&GENESIS, &[ev(1, EventKind::ToolUsed)]));
        assert_ne!(h0, batch_hash(&GENESIS, &[]));
    }

    #[test]
    fn hash_matches_definition() {
        let events = vec![ev(5, EventKind::Commit)];
        let mut buf = Vec::new();
        buf.extend_from_slice(&GENESIS);
        buf.extend_from_slice(canonical_json(&events).as_bytes());
        assert_eq!(
            batch_hash(&GENESIS, &events),
            *blake3::hash(&buf).as_bytes()
        );
    }

    fn chain() -> Vec<Batch> {
        let b1 = Batch::seal(1, GENESIS, vec![ev(1, EventKind::PromptSubmitted)]);
        let b2 = Batch::seal(2, b1.hash, vec![ev(2, EventKind::ToolUsed)]);
        let b3 = Batch::seal(3, b2.hash, vec![ev(3, EventKind::AgentRunFinished)]);
        vec![b1, b2, b3]
    }

    #[test]
    fn valid_chain_verifies() {
        assert_eq!(verify_chain(&chain()), Ok(()));
        assert_eq!(verify_chain(&[]), Ok(()));
    }

    #[test]
    fn tampered_event_is_detected() {
        let mut c = chain();
        c[1].events[0].kind = EventKind::Commit;
        assert_eq!(verify_chain(&c), Err(ChainError::BadHash { seq: 2 }));
    }

    #[test]
    fn dropped_batch_is_detected() {
        let mut c = chain();
        c.remove(1);
        assert_eq!(verify_chain(&c), Err(ChainError::BadSeq { seq: 3 }));
    }

    #[test]
    fn broken_link_is_detected() {
        let mut c = chain();
        c[2].prev_hash = [9u8; 32];
        assert_eq!(verify_chain(&c), Err(ChainError::BrokenLink { seq: 3 }));
    }

    #[test]
    fn hex_roundtrip() {
        let h = batch_hash(&GENESIS, &[]);
        assert_eq!(from_hex(&to_hex(&h)), Ok(h));
        assert_eq!(from_hex("zz"), Err(ChainError::BadHex));
        assert_eq!(from_hex("abcd"), Err(ChainError::BadHex));
    }
}
