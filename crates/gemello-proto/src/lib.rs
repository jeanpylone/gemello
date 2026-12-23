//! Gemello agent <-> hub protocol (see SPEC §6).
//!
//! Only metadata and digests travel over the wire, never file contents.

pub mod discovery;
pub mod tls;

pub mod v1 {
    tonic::include_proto!("gemello.v1");
}

/// Default TCP port of the agent service.
pub const DEFAULT_AGENT_PORT: u16 = 7461;
