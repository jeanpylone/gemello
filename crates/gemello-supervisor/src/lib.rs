//! Gemello daemon: supervision, health checks and signed self-updates with
//! automatic rollback (see SPEC §12).

pub mod daemon;
pub mod release;
pub mod source;
pub mod store;
pub mod worker;

pub use daemon::{DaemonOptions, Policy, Role, run};
