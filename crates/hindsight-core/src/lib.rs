//! Shared types and logic for Hindsight.
//!
//! - [`event`]: the versioned event schema (privacy-safe by construction)
//! - [`privacy`]: the only sanctioned way to turn user text into event metadata
//! - [`chain`]: the tamper-evident hash chain over event batches
//! - [`attention`]: attention-window crediting (human vs. AI-assisted time)
//! - [`api`]: wire types shared by daemon, server and desktop app

pub mod api;
pub mod attention;
pub mod chain;
pub mod event;
pub mod privacy;

pub use event::{Event, EventKind, EventMeta, Source, SCHEMA_VERSION};
