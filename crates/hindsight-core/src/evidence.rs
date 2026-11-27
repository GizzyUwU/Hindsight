//! Snapshot evidence: a commitment to a picture, so it can be shown later to prove it was
//! taken when its snapshot was recorded, without being uploaded until then.
//!
//! When the app takes a snapshot, the daemon draws a random salt and puts
//! `blake3(salt || picture)` on the snapshot's event ([`crate::EventMeta::evidence_hash`]).
//! The event goes into the hash chain and up to the server like any other, so the server
//! holds the commitment from the moment the event arrives. The salt and the picture stay on
//! the computer. Revealing both later lets the server recompute the hash: a match proves the
//! picture is the one that existed when the event was uploaded, and a different picture
//! can't match. The salt keeps the hash from confirming a guess: without it, anyone holding
//! a candidate picture (a screenshot of a well-known page, say) could check it against the
//! event.

/// Salt length. 32 random bytes is blake3's own key size, far past guessing.
pub const SALT_BYTES: usize = 32;
/// Hex length of a commitment: a 32-byte blake3 hash.
pub const HASH_HEX_LEN: usize = 64;

/// The commitment to `picture` under `salt`, as lowercase hex.
pub fn commit(salt: &[u8; SALT_BYTES], picture: &[u8]) -> String {
    let mut h = blake3::Hasher::new();
    h.update(salt);
    h.update(picture);
    h.finalize().to_hex().to_string()
}

/// Whether `picture` under `salt` is what `hash` committed to. Compared in constant time,
/// so a server answering reveals leaks nothing about how close a forgery got.
pub fn verify(hash: &str, salt: &[u8; SALT_BYTES], picture: &[u8]) -> bool {
    let Ok(expected) = blake3::Hash::from_hex(hash) else {
        return false;
    };
    let mut h = blake3::Hasher::new();
    h.update(salt);
    h.update(picture);
    // `blake3::Hash`'s `==` is constant-time.
    h.finalize() == expected
}

/// A commitment as it may travel: exactly [`HASH_HEX_LEN`] lowercase hex characters.
pub fn is_hash(s: &str) -> bool {
    s.len() == HASH_HEX_LEN && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A salt from its hex form, as the daemon stores it and a reveal sends it.
pub fn parse_salt(hex: &str) -> Option<[u8; SALT_BYTES]> {
    let mut out = [0u8; SALT_BYTES];
    hex::decode_to_slice(hex, &mut out).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SALT: [u8; SALT_BYTES] = [7; SALT_BYTES];
    const PICTURE: &[u8] = b"\xFF\xD8\xFF\xE0 a picture of the screen";

    #[test]
    fn the_picture_it_committed_to_verifies() {
        let hash = commit(&SALT, PICTURE);
        assert!(is_hash(&hash));
        assert!(verify(&hash, &SALT, PICTURE));
    }

    #[test]
    fn a_changed_picture_or_another_salt_does_not() {
        let hash = commit(&SALT, PICTURE);
        let mut changed = PICTURE.to_vec();
        changed[10] ^= 1;
        assert!(!verify(&hash, &SALT, &changed));
        assert!(!verify(&hash, &SALT, &PICTURE[..PICTURE.len() - 1]));
        assert!(!verify(&hash, &[8; SALT_BYTES], PICTURE));
    }

    #[test]
    fn the_salt_hides_the_picture() {
        // Without the salt, a known picture can't be matched to its commitment.
        assert_ne!(
            commit(&SALT, PICTURE),
            blake3::hash(PICTURE).to_hex().to_string()
        );
        assert_ne!(commit(&SALT, PICTURE), commit(&[8; SALT_BYTES], PICTURE));
    }

    #[test]
    fn only_lowercase_hex_of_the_right_length_is_a_hash() {
        let hash = commit(&SALT, PICTURE);
        assert!(!is_hash(&hash[1..]));
        assert!(!is_hash(&hash.to_uppercase()));
        assert!(!is_hash(&format!("{}zz", &hash[2..])));
        assert!(!verify("not a hash", &SALT, PICTURE));
    }

    #[test]
    fn salts_round_trip_through_hex() {
        assert_eq!(parse_salt(&hex::encode(SALT)), Some(SALT));
        assert_eq!(parse_salt("abcd"), None);
        assert_eq!(parse_salt(&"zz".repeat(SALT_BYTES)), None);
    }
}
