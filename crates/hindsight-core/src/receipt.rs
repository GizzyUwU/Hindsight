//! Upload receipts: the server's clock, sealed into a device's own hash chain.
//!
//! The hash chain stops a device from rewriting what it already uploaded, but on its own
//! it can't tell when an event was made: a modified client could upload today a batch of
//! events dated last week, and nothing would show they weren't recorded then. Receipts
//! close that. With every accepted upload the server hands back a receipt: the time it
//! issued it, and a keyed hash over that time and the device's id, so only the server can
//! make one and it is good for that device alone. The daemon records the receipt as an
//! event ([`crate::EventKind::Receipt`]) the moment it arrives, so it is sealed into the
//! chain after everything recorded before. Everything sealed after it was recorded after
//! the server issued it, whatever the device's clock says; the server sets aside an event
//! that claims otherwise by more than [`RECEIPT_SLACK_SECS`].
//!
//! The receipt says nothing about the device or its user beyond what the upload did.

use uuid::Uuid;

/// How far before a receipt an event sealed after it may be dated and still count. A
/// genuine client records a few events late: the daemon finds an interrupt in Claude Code's
/// transcript up to 10 minutes after you pressed Esc (and dates it then), and a clock may
/// run a few minutes slow.
pub const RECEIPT_SLACK_SECS: i64 = 20 * 60;

/// Hex length of a receipt's keyed hash.
const MAC_HEX_LEN: usize = 64;
/// Longest receipt: the time (unix milliseconds), a dot and the keyed hash.
pub const MAX_RECEIPT_LEN: usize = 20 + 1 + MAC_HEX_LEN;

/// The receipt key, from a server secret.
pub fn key(secret: &str) -> [u8; 32] {
    blake3::derive_key("hindsight 2026-11-29 upload receipt", secret.as_bytes())
}

fn mac(key: &[u8; 32], device: Uuid, at_ms: i64) -> blake3::Hash {
    let mut h = blake3::Hasher::new_keyed(key);
    h.update(device.as_bytes());
    h.update(&at_ms.to_le_bytes());
    h.finalize()
}

/// A receipt for `device`, issued at `at_ms` (unix milliseconds).
pub fn issue(key: &[u8; 32], device: Uuid, at_ms: i64) -> String {
    format!("{at_ms}.{}", mac(key, device, at_ms).to_hex())
}

/// Split a receipt into its time and keyed hash, if it has the shape of one.
fn parse(receipt: &str) -> Option<(i64, &str)> {
    let (at, mac) = receipt.split_once('.')?;
    let digits = !at.is_empty() && at.len() <= 20 && at.bytes().all(|b| b.is_ascii_digit());
    let hex =
        mac.len() == MAC_HEX_LEN && mac.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !digits || !hex {
        return None;
    }
    Some((at.parse().ok()?, mac))
}

/// Whether `receipt` has the shape of one: what an event may carry, checked by daemon and
/// server alike ([`crate::Event::check_text`]).
pub fn is_receipt(receipt: &str) -> bool {
    parse(receipt).is_some()
}

/// When the server issued `receipt` (unix milliseconds), if it issued it to `device`.
/// Compared in constant time.
pub fn verify(key: &[u8; 32], device: Uuid, receipt: &str) -> Option<i64> {
    let (at, hex) = parse(receipt)?;
    let given = blake3::Hash::from_hex(hex).ok()?;
    // `blake3::Hash`'s `==` is constant-time.
    (given == mac(key, device, at)).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_checks_out_only_for_its_device_and_time() {
        let k = key("a server secret of at least thirty-two characters");
        let (pc, laptop) = (Uuid::now_v7(), Uuid::now_v7());
        let r = issue(&k, pc, 1_795_000_000_000);
        assert!(is_receipt(&r));
        assert!(r.len() <= MAX_RECEIPT_LEN);
        assert_eq!(verify(&k, pc, &r), Some(1_795_000_000_000));
        assert_eq!(verify(&k, laptop, &r), None);
        assert_eq!(verify(&key("another secret"), pc, &r), None);
        // Another time with the same hash is no receipt the server issued.
        let (_, mac) = r.split_once('.').unwrap();
        assert_eq!(verify(&k, pc, &format!("1700000000000.{mac}")), None);
    }

    #[test]
    fn only_a_time_and_a_lowercase_hash_have_the_shape_of_a_receipt() {
        let hash = "a".repeat(64);
        assert!(is_receipt(&format!("1795000000000.{hash}")));
        for bad in [
            String::new(),
            "1795000000000".into(),
            format!(".{hash}"),
            format!("-5.{hash}"),
            format!("17x5.{hash}"),
            format!("1795000000000.{}", "A".repeat(64)),
            format!("1795000000000.{}", "a".repeat(63)),
            format!("{}.{hash}", "9".repeat(21)),
        ] {
            assert!(!is_receipt(&bad), "{bad}");
        }
    }
}
