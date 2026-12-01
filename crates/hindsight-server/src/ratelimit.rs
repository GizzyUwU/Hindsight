//! A per-key request limit for the APIs other programs call with a key or token
//! ([`crate::auth::ApiAuth`]): so many requests a minute, then 429 with `Retry-After`.
//! Kept in memory, so it resets when the server restarts, which is fine for its purpose
//! (keeping one busy integration from crowding out the rest).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use uuid::Uuid;

/// Requests a key may make in one window.
pub const PER_MINUTE: u32 = 120;
const WINDOW: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct RateLimiter {
    windows: Mutex<HashMap<Uuid, (Instant, u32)>>,
}

impl RateLimiter {
    /// Count a request by `key` at `now`: `Err(seconds to wait)` when it's over the limit.
    pub fn check(&self, key: Uuid, now: Instant) -> Result<(), u64> {
        let Ok(mut w) = self.windows.lock() else {
            return Ok(());
        };
        if w.len() > 50_000 {
            w.retain(|_, (start, _)| now.duration_since(*start) < WINDOW);
        }
        let entry = w.entry(key).or_insert((now, 0));
        if now.duration_since(entry.0) >= WINDOW {
            *entry = (now, 0);
        }
        if entry.1 >= PER_MINUTE {
            let left = WINDOW.saturating_sub(now.duration_since(entry.0));
            return Err(left.as_secs() + 1);
        }
        entry.1 += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_gets_its_minute_then_waits_and_others_are_unaffected() {
        let r = RateLimiter::default();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let t0 = Instant::now();
        for _ in 0..PER_MINUTE {
            assert!(r.check(a, t0).is_ok());
        }
        let wait = r.check(a, t0 + Duration::from_secs(20)).unwrap_err();
        assert!((40..=41).contains(&wait), "{wait}");
        assert!(r.check(b, t0).is_ok(), "another key has its own minute");
        assert!(r.check(a, t0 + WINDOW).is_ok(), "a new minute starts fresh");
    }
}
