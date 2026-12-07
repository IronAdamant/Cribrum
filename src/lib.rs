//! Cribrum: a context broker for Claude Code. See SPEC.md.
//!
//! - `hook` dispatches Claude Code hook events.
//! - `spill` keeps long tool output out of context.
//! - `transcript` finds constraints and decisions in a transcript.
//! - `survival` checks them against a compact summary.
//! - `receipt` is the `cribrum.receipt.v1` keep/drop record.
//! - `store` is the on-disk layout; `json` and `time` are std-only helpers.

pub mod hook;
pub mod json;
pub mod receipt;
pub mod spill;
pub mod store;
pub mod survival;
pub mod time;
pub mod transcript;

pub use receipt::{Receipt, SCHEMA_V1};
