use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use anyhow::Context;
use clap::{Parser, Subcommand};
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::twins::{self, TwinKind, TwinOptions};
use gemello_core::util::{human_bytes, parse_size};
use gemello_core::{Index, index};
use indicatif::{ProgressBar, ProgressStyle};

/// Find twin files and folder trees, locally, on a NAS or on removable drives.
#[derive(Parser)]
#[command(name = "gemello", version, about)]
struct Cli {
    /// Index database [default: $GEMELLO_DATA/index.db or the user data directory]
    #[arg(long, global = true, env = "GEMELLO_INDEX")]
    index: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Index directories (incremental), then hash potential duplicates.
    Scan {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Exclude entries whose name matches this glob (repeatable).
        #[arg(long, short = 'x')]
        exclude: Vec<String>,
        /// Do not apply the default excludes (NAS system folders, trash…).
        #[arg(long)]
        no_default_excludes: bool,
        /// Directory-listing threads.
        #[arg(long, default_value_t = 8)]
        jobs: usize,
        /// File-hashing threads (keep low on spinning disks).
        #[arg(long, default_value_t = 4)]
        hash_jobs: usize,
        /// Only index, do not hash.
        #[arg(long)]
        no_hash: bool,
        /// Ignore files smaller than this (e.g. 4K, 1M).
        #[arg(long, default_value = "1", value_parser = parse_size)]
        min_size: u64,
    },
    /// List duplicate files, largest reclaimable space first.
    Dupes {
        #[arg(long, default_value = "1", value_parser = parse_size)]
        min_size: u64,
        /// Number of groups to show (0 = all).
        #[arg(long, short = 'n', default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// List indexed volumes.
    Volumes {
        #[arg(long)]
        json: bool,
    },
    /// List twin folders (identical or same content).
    Twins {
        /// Ignore folders smaller than this.
        #[arg(long, default_value = "1M", value_parser = parse_size)]
        min_size: u64,
        /// Ignore folders with fewer files.
        #[arg(long, default_value_t = 1)]
        min_files: u64,
        #[arg(long, short = 'n', default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Recompute folder digests (done automatically after `scan`).
    Analyze,
    /// Run the hub: HTTP API and web UI.
    Serve {
        #[arg(long, default_value = gemello_hub::DEFAULT_BIND)]
        bind: SocketAddr,
    },
    /// Run the network agent.
    Agent,
    /// Supervise the hub: health checks, restarts, signed updates with rollback.
    Daemon {
        #[arg(long, default_value = gemello_hub::DEFAULT_BIND)]
        bind: SocketAddr,
        /// Directory holding signed releases (repeatable), e.g. a NAS share or dist/.
        #[arg(long, env = "GEMELLO_UPDATE_SOURCE")]
        source: Vec<PathBuf>,
        /// Install updates without asking (they are still verified and rolled back on failure).
        #[arg(long)]
        auto_update: bool,
        /// Never look for updates.
        #[arg(long, conflicts_with = "auto_update")]
        no_update: bool,
        /// How often to look for updates, in minutes.
        #[arg(long, default_value_t = 60)]
        check_minutes: u64,
        /// Restart the worker when idle above this memory use (e.g. 1500M).
        #[arg(long, value_parser = parse_size)]
        max_rss: Option<u64>,
        /// Accept unsigned releases (development only).
        #[arg(long, hide = true)]
        allow_unsigned: bool,
    },
    /// Print version information.
    Version {
        #[arg(long)]
        json: bool,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let index_path = cli.index.unwrap_or_else(index::default_index_path);
    let open =
        || Index::open(&index_path).with_context(|| format!("opening {}", index_path.display()));

    match cli.command {
        Command::Scan {
            paths,
            exclude,
            no_default_excludes,
            jobs,
            hash_jobs,
            no_hash,
            min_size,
        } => {
            let mut idx = open()?;
            let opts = ScanOptions {
                jobs,
                excludes: exclude,
                default_excludes: !no_default_excludes,
            };
            for p in &paths {
                run_scan(&mut idx, p, &opts)?;
            }
            if !no_hash {
                run_hash(
                    &mut idx,
                    &HashOptions {
                        min_size,
                        jobs: hash_jobs,
                    },
                )?;
            }
            run_analyze(&mut idx)
        }
        Command::Dupes {
            min_size,
            limit,
            json,
        } => show_dupes(&open()?, min_size, limit, json),
        Command::Volumes { json } => show_volumes(&open()?, json),
        Command::Serve { bind } => gemello_hub::serve(bind, index_path).await,
        Command::Agent => gemello_agent::run(),
        Command::Daemon {
            bind,
            source,
            auto_update,
            no_update,
            check_minutes,
            max_rss,
            allow_unsigned,
        } => {
            let mut o = gemello_supervisor::DaemonOptions::new(bind, index_path);
            o.sources = source;
            o.policy = if no_update {
                gemello_supervisor::Policy::Off
            } else if auto_update {
                gemello_supervisor::Policy::Auto
            } else {
                gemello_supervisor::Policy::Notify
            };
            o.check_interval = Duration::from_secs(check_minutes.max(1) * 60);
            o.max_rss = max_rss;
            o.allow_unsigned = allow_unsigned;
            gemello_supervisor::run(o)
        }
        Command::Version { json } => {
            let info = gemello_supervisor::daemon::build_info();
            if json {
                println!("{}", serde_json::to_string(&info)?);
            } else {
                println!(
                    "gemello {} ({}, index schema {})",
                    info.version, info.target, info.schema
                );
            }
            Ok(())
        }
        Command::Twins {
            min_size,
            min_files,
            limit,
            json,
        } => show_twins(
            &open()?,
            &TwinOptions {
                min_bytes: min_size,
                min_files,
            },
            limit,
            json,
        ),
        Command::Analyze => run_analyze(&mut open()?),
    }
}

fn spinner() -> ProgressBar {
    let pb = ProgressBar::new_spinner();
    pb.enable_steady_tick(Duration::from_millis(120));
    pb
}

fn run_scan(idx: &mut Index, path: &Path, opts: &ScanOptions) -> anyhow::Result<()> {
    let progress = ScanProgress::default();
    let pb = spinner();
    let report = std::thread::scope(|s| {
        let p = &progress;
        let pb2 = pb.clone();
        let ticker = s.spawn(move || {
            while !pb2.is_finished() {
                let st = p.snapshot();
                pb2.set_message(format!(
                    "{} dirs · {} files · {} · +{} ~{} -{}",
                    st.dirs,
                    st.files,
                    human_bytes(st.bytes),
                    st.added,
                    st.changed,
                    st.removed
                ));
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let r = scan::scan(idx, path, opts, p);
        pb.finish_and_clear();
        let _ = ticker.join();
        r
    })
    .with_context(|| format!("scanning {}", path.display()))?;

    let s = &report.stats;
    let secs = s.elapsed_ms as f64 / 1000.0;
    println!(
        "Scanned {} — volume {} ({})",
        report.root.display(),
        report.volume.label.as_deref().unwrap_or("unlabelled"),
        report.volume.fs_uuid
    );
    println!(
        "  {} files, {} dirs, {} in {:.1}s ({:.0} entries/s)",
        s.files,
        s.dirs,
        human_bytes(s.bytes),
        secs,
        (s.files + s.dirs) as f64 / secs.max(0.001)
    );
    println!(
        "  changes: {} added, {} modified, {} removed{}",
        s.added,
        s.changed,
        s.removed,
        if s.errors > 0 {
            format!(", {} unreadable", s.errors)
        } else {
            String::new()
        }
    );
    Ok(())
}

fn run_hash(idx: &mut Index, opts: &HashOptions) -> anyhow::Result<()> {
    let progress = HashProgress::default();
    let pb = ProgressBar::new(0).with_style(
        ProgressStyle::with_template(
            "{spinner} {msg} [{bar:30}] {bytes}/{total_bytes} ({bytes_per_sec}, {eta})",
        )
        .expect("template")
        .progress_chars("=> "),
    );
    pb.enable_steady_tick(Duration::from_millis(120));
    let started = std::time::Instant::now();
    let report = std::thread::scope(|s| {
        let p = &progress;
        let pb2 = pb.clone();
        let ticker = s.spawn(move || {
            while !pb2.is_finished() {
                let stage = match p.stage.load(Relaxed) {
                    1 => "partial digests",
                    _ => "full digests",
                };
                pb2.set_length(p.bytes_total.load(Relaxed));
                pb2.set_position(p.bytes_done.load(Relaxed));
                pb2.set_message(format!(
                    "{stage} {}/{}",
                    p.files_done.load(Relaxed),
                    p.files_total.load(Relaxed)
                ));
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let r = dupes::hash_candidates(idx, opts, p);
        pb.finish_and_clear();
        let _ = ticker.join();
        r
    })?;
    println!(
        "Hashed {} candidates: {} partial + {} full digests, {} read in {:.1}s",
        report.candidates,
        report.partial_hashed,
        report.full_hashed,
        human_bytes(report.bytes_read),
        started.elapsed().as_secs_f64()
    );
    if report.skipped_offline + report.skipped_changed + report.errors > 0 {
        println!(
            "  skipped: {} on offline volumes, {} changed since scan, {} unreadable",
            report.skipped_offline, report.skipped_changed, report.errors
        );
    }
    Ok(())
}

fn show_dupes(idx: &Index, min_size: u64, limit: usize, json: bool) -> anyhow::Result<()> {
    let groups = dupes::find_duplicates(idx, min_size)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&groups)?);
        return Ok(());
    }
    let total: u64 = groups.iter().map(|g| g.reclaimable).sum();
    let files: usize = groups.iter().map(|g| g.files.len()).sum();
    println!(
        "{} groups, {} files, {} reclaimable\n",
        groups.len(),
        files,
        human_bytes(total)
    );
    let shown = if limit == 0 { groups.len() } else { limit };
    for (n, g) in groups.iter().take(shown).enumerate() {
        println!(
            "#{:<4} {} × {} — {} reclaimable",
            n + 1,
            g.files.len(),
            human_bytes(g.size),
            human_bytes(g.reclaimable)
        );
        for f in &g.files {
            let tag = match (f.online, f.hardlink) {
                (_, true) => "  (hard link)",
                (false, _) => "  (offline)",
                _ => "",
            };
            println!("      {}{tag}", f.path);
        }
    }
    if groups.len() > shown {
        println!(
            "\n… {} more groups (use -n 0 to show all, --json for scripting)",
            groups.len() - shown
        );
    }
    Ok(())
}

fn show_volumes(idx: &Index, json: bool) -> anyhow::Result<()> {
    let vols = idx.volumes()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&vols)?);
        return Ok(());
    }
    let locator = gemello_core::paths::VolumeLocator::new(idx)?;
    for v in vols {
        println!(
            "{:>3}  {:<8} {:<24} {:>10} files {:>10}  {}{}",
            v.id,
            if locator.is_online(v.id) {
                "online"
            } else {
                "offline"
            },
            v.display_name(),
            v.files,
            human_bytes(v.bytes),
            v.fs_uuid,
            if v.removable { "  [removable]" } else { "" }
        );
    }
    Ok(())
}

fn run_analyze(idx: &mut Index) -> anyhow::Result<()> {
    let r = twins::analyze(idx)?;
    println!(
        "Analysed {} folders ({} files) in {:.1}s",
        r.dirs,
        r.files,
        r.elapsed_ms as f64 / 1000.0
    );
    Ok(())
}

fn show_twins(idx: &Index, opts: &TwinOptions, limit: usize, json: bool) -> anyhow::Result<()> {
    let groups = twins::find_twins(idx, opts)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&groups)?);
        return Ok(());
    }
    let total: u64 = groups.iter().map(|g| g.reclaimable).sum();
    println!(
        "{} groups of twin folders, {} reclaimable\n",
        groups.len(),
        human_bytes(total)
    );
    let shown = if limit == 0 { groups.len() } else { limit };
    for (n, g) in groups.iter().take(shown).enumerate() {
        let kind = match g.kind {
            TwinKind::Identical => "identical",
            TwinKind::SameContent => "same content",
        };
        println!(
            "#{:<4} {} folders × {} ({} files, {kind}) — {} reclaimable",
            n + 1,
            g.dirs.len(),
            human_bytes(g.bytes),
            g.files,
            human_bytes(g.reclaimable)
        );
        let variants = g.dirs.iter().map(|d| d.variant).max().unwrap_or(0) + 1;
        for d in &g.dirs {
            let tag = if variants > 1 {
                format!("  [layout {}]", (b'A' + (d.variant % 26) as u8) as char)
            } else {
                String::new()
            };
            let off = if d.online { "" } else { "  (offline)" };
            println!("      {}{tag}{off}", d.path);
        }
    }
    if groups.len() > shown {
        println!(
            "\n… {} more groups (use -n 0 to show all)",
            groups.len() - shown
        );
    }
    Ok(())
}
