use std::{net::SocketAddr, path::PathBuf};

use anyhow::bail;
use clap::{Parser, Subcommand};

/// Find twin files and folder trees, locally, on a NAS or on removable drives.
#[derive(Parser)]
#[command(name = "gemello", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Index paths or volumes (incremental).
    Scan { paths: Vec<PathBuf> },
    /// List duplicate files.
    Dupes,
    /// List twin folders (identical, included or similar).
    Twins,
    /// Run the hub: HTTP API and web UI.
    Serve {
        #[arg(long, default_value = gemello_hub::DEFAULT_BIND)]
        bind: SocketAddr,
    },
    /// Run the network agent.
    Agent,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    match Cli::parse().command {
        Command::Serve { bind } => gemello_hub::serve(bind).await,
        Command::Agent => gemello_agent::run(),
        Command::Scan { .. } | Command::Dupes | Command::Twins => {
            bail!("not implemented yet (milestone M1)")
        }
    }
}
