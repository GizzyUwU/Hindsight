//! `POST /api/v1/evidence/reveal` (device): show the server a snapshot's picture and the salt
//! it was committed with, so it can be kept as verified at capture time.
//!
//! A snapshot's event carries `blake3(salt || picture)` ([`hindsight_core::evidence`]), and
//! the server has held it since the event arrived. A reveal names the event, and the server
//! recomputes the hash over what it is sent: a match proves the picture is the one taken
//! with the snapshot, so it is kept as the snapshot's full picture, marked verified. A
//! mismatch is refused and logged. Only the user's own devices can reveal, and only their
//! own events: anyone else's event is answered as if it didn't exist.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::Utc;
use hindsight_core::api::EvidenceReveal;
use hindsight_core::{evidence, Event};

use crate::auth::DeviceAuth;
use crate::error::{AppError, AppResult};
use crate::snapshots::{self, Size};
use crate::state::AppState;

/// Base64 of the largest full picture ([`snapshots::MAX_FULL_BYTES`]) is 4/3 its size; the
/// event id and salt are well under the slack.
pub const MAX_REVEAL_BYTES: usize = snapshots::MAX_FULL_BYTES / 3 * 4 + 64 * 1024;

/// Why a reveal was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The event isn't a snapshot with a commitment.
    NothingCommitted,
    BadSalt,
    BadPicture(String),
    /// The picture under the salt isn't what the event committed to.
    Mismatch,
}

impl Refusal {
    fn into_error(self) -> AppError {
        match self {
            Refusal::NothingCommitted => {
                AppError::bad_request("that event isn't a snapshot with a committed picture")
            }
            Refusal::BadSalt => AppError::bad_request("the salt must be 64 hex characters"),
            Refusal::BadPicture(why) => AppError::bad_request(why),
            Refusal::Mismatch => AppError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "this isn't the picture taken with that snapshot",
            ),
        }
    }
}

/// Check a reveal against the event it names. Returns the picture to keep.
pub fn check(event: &Event, req: &EvidenceReveal, now_ms: i64) -> Result<Vec<u8>, Refusal> {
    let hash = match &event.meta.evidence_hash {
        Some(h) if event.is_snapshot() => h,
        _ => return Err(Refusal::NothingCommitted),
    };
    let salt = evidence::parse_salt(&req.salt).ok_or(Refusal::BadSalt)?;
    let picture = STANDARD
        .decode(&req.image)
        .map_err(|_| Refusal::BadPicture("the picture must be base64".into()))?;
    snapshots::check(event.ts.timestamp_millis(), Size::Full, &picture, now_ms)
        .map_err(Refusal::BadPicture)?;
    if !evidence::verify(hash, &salt, &picture) {
        return Err(Refusal::Mismatch);
    }
    Ok(picture)
}

pub async fn reveal(
    State(s): State<AppState>,
    auth: DeviceAuth,
    Json(req): Json<EvidenceReveal>,
) -> AppResult<StatusCode> {
    // Events are keyed by device; the user's devices find it on the primary key.
    let body: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT body FROM events
         WHERE id = $1 AND device_id IN (SELECT id FROM devices WHERE user_id = $2)",
    )
    .bind(req.event_id)
    .bind(auth.user_id)
    .fetch_optional(&s.pool)
    .await?;
    let Some(body) = body else {
        tracing::warn!(
            user_id = %auth.user_id,
            device_id = %auth.device_id,
            event_id = %req.event_id,
            "evidence reveal for an event the user doesn't have"
        );
        return Err(AppError::not_found("no such snapshot"));
    };
    let event: Event = serde_json::from_value(body).map_err(AppError::internal)?;
    let picture = match check(&event, &req, Utc::now().timestamp_millis()) {
        Ok(p) => p,
        Err(refusal) => {
            tracing::warn!(
                user_id = %auth.user_id,
                device_id = %auth.device_id,
                event_id = %req.event_id,
                ?refusal,
                "evidence reveal refused"
            );
            return Err(refusal.into_error());
        }
    };
    let ts = event.ts.timestamp_millis();
    snapshots::store(&s.pool, &auth, ts, Size::Full, &picture, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hindsight_core::event::CheckinKind;
    use hindsight_core::{EventKind, Source};

    const SALT: [u8; evidence::SALT_BYTES] = [9; evidence::SALT_BYTES];
    const PICTURE: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4];

    fn snapshot(hash: Option<String>) -> Event {
        let mut e = Event::new(Utc::now(), Source::Desktop, EventKind::CheckinAnswered);
        e.meta.checkin_kind = Some(CheckinKind::Snapshot);
        e.meta.evidence_hash = hash;
        e
    }

    fn reveal_of(event: &Event, salt: &[u8], picture: &[u8]) -> EvidenceReveal {
        EvidenceReveal {
            event_id: event.id,
            salt: hex::encode(salt),
            image: STANDARD.encode(picture),
        }
    }

    fn now(e: &Event) -> i64 {
        e.ts.timestamp_millis() + 1_000
    }

    #[test]
    fn the_committed_picture_verifies() {
        let e = snapshot(Some(evidence::commit(&SALT, PICTURE)));
        let got = check(&e, &reveal_of(&e, &SALT, PICTURE), now(&e));
        assert_eq!(got, Ok(PICTURE.to_vec()));
    }

    #[test]
    fn a_modified_picture_or_the_wrong_salt_is_refused() {
        let e = snapshot(Some(evidence::commit(&SALT, PICTURE)));
        let mut edited = PICTURE.to_vec();
        edited.push(0);
        let r = check(&e, &reveal_of(&e, &SALT, &edited), now(&e));
        assert_eq!(r, Err(Refusal::Mismatch));
        let r = check(&e, &reveal_of(&e, &[1; 32], PICTURE), now(&e));
        assert_eq!(r, Err(Refusal::Mismatch));
    }

    #[test]
    fn only_a_snapshot_with_a_commitment_can_be_revealed() {
        let none = snapshot(None);
        let r = check(&none, &reveal_of(&none, &SALT, PICTURE), now(&none));
        assert_eq!(r, Err(Refusal::NothingCommitted));

        let mut note = snapshot(Some(evidence::commit(&SALT, PICTURE)));
        note.meta.checkin_kind = Some(CheckinKind::Note);
        let r = check(&note, &reveal_of(&note, &SALT, PICTURE), now(&note));
        assert_eq!(r, Err(Refusal::NothingCommitted));
    }

    #[test]
    fn a_malformed_reveal_is_refused_before_hashing() {
        let e = snapshot(Some(evidence::commit(&SALT, PICTURE)));
        let mut bad_salt = reveal_of(&e, &SALT, PICTURE);
        bad_salt.salt = "abc".into();
        assert_eq!(check(&e, &bad_salt, now(&e)), Err(Refusal::BadSalt));

        let mut not_base64 = reveal_of(&e, &SALT, PICTURE);
        not_base64.image = "not base64!".into();
        assert!(matches!(
            check(&e, &not_base64, now(&e)),
            Err(Refusal::BadPicture(_))
        ));

        // A PNG committed to is still not a picture the server keeps.
        let png = b"\x89PNG\r\n\x1a\n";
        let e = snapshot(Some(evidence::commit(&SALT, png)));
        let r = check(&e, &reveal_of(&e, &SALT, png), now(&e));
        assert!(matches!(r, Err(Refusal::BadPicture(_))));
    }
}
