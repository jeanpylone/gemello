//! Gemello core library.
//!
//! Volumes, scanner, hashing, persistent index and duplicate analysis.
//! See `SPEC.md` at the repository root for the design.

pub mod actions;
mod adopt;
pub mod alerts;
pub mod alike;
pub mod autoscan;
pub mod background;
pub mod big;
pub mod bigdirs;
pub mod browse;
#[cfg(carried_ffmpeg)]
mod carried;
pub mod cart;
pub mod decisions;
pub mod deleted;
pub mod dupes;
pub mod extents;
pub mod folders;
pub mod hash;
pub mod have;
pub mod index;
mod jpeg8;
pub mod library;
pub mod links;
pub mod media;
pub mod moves;
pub mod near;
pub mod ops;
pub mod paths;
pub mod peek;
pub mod plan;
pub mod query;
mod raw;
pub mod recommend;
pub mod rename;
pub mod report;
pub mod roles;
pub mod scan;
pub mod settings;
pub mod similar;
pub mod sync;
pub mod tags;
pub mod tools;
pub mod trash;
pub mod triage;
pub mod twins;
pub mod usage;
pub mod util;
pub mod volume;
#[cfg(windows)]
mod winid;

pub use index::Index;

/// Version of the Gemello core, shared by every node.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
