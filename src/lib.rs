//! Cribrum: keep/drop receipts for a Claude Code context broker.
//!
//! The hook integration and the session store are not implemented yet.
//! SPEC.md is the authority for both, and for the receipt fields.

pub mod json;
pub mod receipt;

pub use receipt::{Receipt, SCHEMA_V1};
