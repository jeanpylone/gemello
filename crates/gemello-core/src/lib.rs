//! Gemello core library.
//!
//! Volumes, scanner, hashing, persistent index and duplicate analysis.
//! See `SPEC.md` at the repository root for the design.

pub mod index;

/// Version of the Gemello core, shared by every node.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
