//! Gemello agent (indexes local volumes, serves them over pinned TLS) and
//! the hub-side client that pairs with agents and pulls their index.

pub mod client;
pub mod qts;
pub mod server;
pub mod sources;
mod web;

pub use gemello_proto::DEFAULT_AGENT_PORT;
pub use server::{AgentConfig, Host, Machine, Offer, Share, ShareConfig, run, share};
