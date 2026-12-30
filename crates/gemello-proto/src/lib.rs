//! Gemello agent <-> hub protocol (see SPEC §6).
//!
//! Indexing sends metadata and digests only; a file's contents travel when it is opened.

pub mod discovery;
pub mod tls;

pub mod v1 {
    tonic::include_proto!("gemello.v1");
}

/// Default TCP port of the agent service.
pub const DEFAULT_AGENT_PORT: u16 = 7461;
