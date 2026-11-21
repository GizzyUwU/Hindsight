//! What agent tokens would cost at Anthropic's first-party API prices.
//!
//! Claude Code subscribers don't pay these, so the dashboard shows them next to what the
//! subscription actually cost. Prices are US dollars per million tokens, as published in
//! November 2026. Cache writes are priced as 5-minute writes (1.25x input); Claude Code also
//! writes 1-hour entries (2x input), so long sessions come out slightly low.

/// Per-million-token prices for one model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
}

impl Price {
    const fn new(input: f64, output: f64, cache_read: f64) -> Self {
        Price {
            input,
            output,
            cache_read,
        }
    }

    pub fn cache_write(&self) -> f64 {
        self.input * 1.25
    }
}

/// Model id prefixes, most specific first. Ids may carry a date or a `[1m]` suffix.
const PRICES: &[(&str, Price)] = &[
    ("claude-fable-5-2", Price::new(8.0, 40.0, 0.20)),
    ("claude-mythos-5-2", Price::new(8.0, 40.0, 0.20)),
    ("claude-fable-5-1", Price::new(10.0, 50.0, 0.25)),
    ("claude-mythos-5-1", Price::new(10.0, 50.0, 0.25)),
    ("claude-fable-5", Price::new(10.0, 50.0, 1.0)),
    ("claude-mythos-5", Price::new(10.0, 50.0, 1.0)),
    ("claude-opus-5-5", Price::new(4.0, 20.0, 0.20)),
    ("claude-opus-5", Price::new(5.0, 25.0, 0.50)),
    ("claude-opus-4-8", Price::new(5.0, 25.0, 0.50)),
    ("claude-opus-4-7", Price::new(5.0, 25.0, 0.50)),
    ("claude-opus-4-6", Price::new(5.0, 25.0, 0.50)),
    ("claude-opus-4-5", Price::new(5.0, 25.0, 0.50)),
    ("claude-opus-4", Price::new(15.0, 75.0, 1.50)),
    ("claude-sonnet-5-5", Price::new(2.0, 10.0, 0.10)),
    ("claude-sonnet-5", Price::new(2.0, 10.0, 0.20)),
    ("claude-sonnet-4", Price::new(3.0, 15.0, 0.30)),
    ("claude-haiku-5-5", Price::new(0.10, 0.50, 0.01)),
    ("claude-haiku-4-5", Price::new(1.0, 5.0, 0.10)),
    ("claude-3-5-haiku", Price::new(0.80, 4.0, 0.08)),
];

/// Price for a model id, or `None` for a model we don't know (it then costs nothing here
/// rather than a made-up amount).
pub fn price(model: &str) -> Option<Price> {
    let m = model.trim().to_ascii_lowercase();
    PRICES
        .iter()
        .find(|(prefix, _)| m.starts_with(prefix))
        .map(|(_, p)| *p)
}

/// Token counts of one or more agent runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }

    pub fn add(&mut self, o: &Tokens) {
        self.input += o.input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_write += o.cache_write;
    }

    /// API cost in US dollars, or `None` when the model isn't known.
    pub fn cost_usd(&self, model: &str) -> Option<f64> {
        let p = price(model)?;
        let m = |n: u64| n as f64 / 1_000_000.0;
        Some(
            m(self.input) * p.input
                + m(self.output) * p.output
                + m(self.cache_read) * p.cache_read
                + m(self.cache_write) * p.cache_write(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn most_specific_prefix_wins() {
        assert_eq!(price("claude-opus-5-5").unwrap().input, 4.0);
        assert_eq!(price("claude-opus-5").unwrap().input, 5.0);
        assert_eq!(price("claude-sonnet-4-6").unwrap().output, 15.0);
        assert_eq!(price("claude-opus-4-8[1m]").unwrap().input, 5.0);
        assert_eq!(price("claude-haiku-4-5-20251001").unwrap().input, 1.0);
        assert!(price("gpt-5").is_none());
    }

    #[test]
    fn cost_adds_up() {
        let t = Tokens {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 1_000_000,
            cache_write: 1_000_000,
        };
        // 4 + 20 + 0.20 + 5
        let c = t.cost_usd("claude-opus-5-5").unwrap();
        assert!((c - 29.2).abs() < 1e-9, "{c}");
        assert_eq!(t.cost_usd("mystery"), None);
    }
}
