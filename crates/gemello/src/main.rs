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
        /// Folders entirely contained in another one (or scattered) instead.
        #[arg(long)]
        included: bool,
    },
    /// Recompute folder digests (done automatically after `scan`).
    Analyze,
    /// Similar photos: the same picture resized, recompressed or lightly
    /// edited (perceptual fingerprints, computed for new pictures first).
    Similar {
        /// Differing bits (of 64) still considered similar, 0-7.
        #[arg(long, default_value_t = gemello_core::similar::DEFAULT_DISTANCE)]
        distance: u32,
        #[arg(long, short = 'n', default_value_t = 20)]
        limit: usize,
        /// Only list, do not fingerprint new pictures.
        #[arg(long)]
        no_compute: bool,
        #[arg(long)]
        json: bool,
    },
    /// Run the hub: HTTP API and web UI.
    Serve {
        #[arg(long, default_value = gemello_hub::DEFAULT_BIND)]
        bind: SocketAddr,
        /// Turn on file actions the first time (afterwards: System page).
        #[arg(long, hide = true)]
        allow_actions: bool,
        /// On a QNAP: accept the session of a QTS administrator signed in
        /// on this NAS (QTS's web server, e.g. http://127.0.0.1:8080).
        #[arg(long, value_name = "URL")]
        qts_auth: Option<String>,
        /// Do not watch folders the first time (afterwards: System page).
        #[arg(long, hide = true)]
        no_watch: bool,
        /// On loopback, answer every user of this computer, not only the one
        /// running the hub (needed behind a reverse proxy).
        #[arg(long)]
        any_user: bool,
        /// Also show this machine's own files to other machines, on this
        /// address (e.g. 0.0.0.0:7461). Each one is approved in the web UI.
        #[arg(long, value_name = "ADDR")]
        share: Option<SocketAddr>,
        /// Address other machines should use, e.g. nas.local:7461.
        #[arg(long, requires = "share")]
        advertise: Option<String>,
        /// Name shown to other machines the first time (afterwards: Nodes
        /// page) [default: host name].
        #[arg(long, requires = "share")]
        name: Option<String>,
        /// Folder to index the first time (repeatable; afterwards: Sources
        /// page).
        #[arg(long = "root", requires = "share")]
        roots: Vec<PathBuf>,
    },
    /// Action plans: choose copies to keep, quarantine or hard-link the others.
    Plan {
        #[command(subcommand)]
        cmd: PlanCmd,
    },
    /// Run the network agent: index local folders and serve them to hubs.
    Agent {
        #[arg(long, default_value = "0.0.0.0:7461")]
        bind: SocketAddr,
        /// Folder to index and serve (repeatable). Without any, the agent
        /// still runs and can be paired, but has nothing to serve.
        #[arg(long = "root")]
        roots: Vec<PathBuf>,
        /// Name shown on hubs [default: host name].
        #[arg(long)]
        name: Option<String>,
        /// Rescan the roots every N hours (0 = only on request). Watched
        /// roots are rescanned this often only as a safety net.
        #[arg(long, default_value_t = 6)]
        rescan_hours: u64,
        /// Do not watch the roots for changes between rescans.
        #[arg(long)]
        no_watch: bool,
        /// Address hubs should use, e.g. nas.local:7461 [default: --bind].
        #[arg(long)]
        advertise: Option<String>,
        /// Plain-HTTP health endpoint for `gemello daemon` (loopback).
        #[arg(long)]
        health: Option<SocketAddr>,
        /// Page to approve hubs and choose folders, e.g. 0.0.0.0:7460, for QTS
        /// administrators (--qts-auth). What is saved there wins over the
        /// options given here.
        #[arg(long, value_name = "ADDR")]
        web: Option<SocketAddr>,
        /// On a QNAP: QTS's web server, which tells who is an administrator.
        #[arg(long, value_name = "URL")]
        qts_auth: Option<String>,
        /// Let paired hubs execute plans on this machine's files.
        #[arg(long)]
        allow_actions: bool,
        /// Do not announce this agent on the local network (mDNS).
        #[arg(long)]
        no_discovery: bool,
    },
    /// Remote nodes (agents) of this hub.
    Node {
        #[command(subcommand)]
        cmd: NodeCmd,
    },
    /// Supervise the hub: health checks, restarts, signed updates with rollback.
    Daemon {
        /// Hub: web UI address. Agent: loopback health endpoint [default: 127.0.0.1:7462].
        #[arg(long)]
        bind: Option<SocketAddr>,
        /// Signed releases: a directory (NAS share, dist/) or an http(s):// feed
        /// with an index.json, e.g. https://github.com/jeanpylone/gemello/releases/latest/download/
        #[arg(long, env = "GEMELLO_UPDATE_SOURCE")]
        source: Vec<String>,
        /// Install updates without asking (they are still verified and rolled back on failure).
        #[arg(long)]
        auto_update: bool,
        /// Never look for updates.
        #[arg(long, conflicts_with = "auto_update")]
        no_update: bool,
        /// What to supervise: the hub (web UI) or an agent.
        #[arg(long, default_value = "hub", value_parser = ["hub", "agent"])]
        role: String,
        /// How often to look for updates, in minutes.
        #[arg(long, default_value_t = 60)]
        check_minutes: u64,
        /// Restart the worker when idle above this memory use (e.g. 1500M).
        #[arg(long, value_parser = parse_size)]
        max_rss: Option<u64>,
        /// Accept unsigned releases (development only).
        #[arg(long, hide = true)]
        allow_unsigned: bool,
        /// Agent: let hubs change files. Hub: turn on file actions the first
        /// time (afterwards: System page).
        #[arg(long)]
        allow_actions: bool,
        /// Give way to other programs (CPU and disk), on Linux.
        #[arg(long)]
        low_priority: bool,
        /// Arguments passed to the worker, e.g. `-- --root /share/Photos --name nas`.
        #[arg(last = true)]
        worker_args: Vec<String>,
    },
    /// Print version information.
    Version {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum NodeCmd {
    /// Pair with an agent using the line it prints (gemello://…).
    Pair { line: String },
    /// List paired nodes.
    List,
    /// Pull changes from one node (or all), then refresh the analysis.
    Sync { id: Option<i64> },
    /// Ask a node to rescan (all its roots by default), then sync.
    Scan { id: i64, roots: Vec<String> },
    /// Forget a node and everything indexed from it.
    Remove { id: i64 },
}

#[derive(Subcommand)]
enum PlanCmd {
    /// Build a plan from twin folders and duplicate files.
    New {
        /// quarantine (reversible move), or a link to the kept copy: reflink
        /// (clone: Btrfs, XFS, APFS), hardlink (same volume), symlink (same
        /// machine).
        #[arg(long, default_value = "quarantine")]
        action: String,
        /// Twin folders at least this big (quarantine only).
        #[arg(long, default_value = "1M", value_parser = parse_size)]
        twins_min: u64,
        #[arg(long)]
        no_twins: bool,
        /// Duplicate files at least this big.
        #[arg(long, default_value = "1M", value_parser = parse_size)]
        dupes_min: u64,
        #[arg(long)]
        no_dupes: bool,
        /// Keep copies under this path (repeatable, in order of preference).
        #[arg(long)]
        prefer: Vec<String>,
        /// Remove copies under this path first (repeatable).
        #[arg(long)]
        avoid: Vec<String>,
        /// Tie-breaker: oldest, newest or shortest (path).
        #[arg(long, default_value = "oldest")]
        keep: String,
        /// Do not penalise names like "x (1).jpg" or "Copy of x".
        #[arg(long)]
        allow_copy_names: bool,
    },
    /// List plans.
    List,
    /// Show a plan's groups.
    Show {
        id: i64,
        #[arg(long, short = 'n', default_value_t = 20)]
        limit: usize,
    },
    /// Execute a plan (asks for confirmation).
    Apply {
        id: i64,
        #[arg(long)]
        yes: bool,
    },
    /// Undo an executed plan.
    Undo { id: i64 },
    /// Delete a plan's quarantine for good (asks for confirmation).
    Purge {
        id: i64,
        #[arg(long)]
        yes: bool,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Started by `ssh` to be given the password of a source.
    if let Some(p) = std::env::var_os(gemello_agent::sources::ASKPASS) {
        println!("{}", p.to_string_lossy());
        return Ok(());
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    // Listings behave like other Unix tools when piped into `head` & co.
    // Never the servers: a client closing its connection mid-write (a video
    // left before its end) would kill them.
    #[cfg(unix)]
    if !matches!(
        cli.command,
        Command::Serve { .. } | Command::Agent { .. } | Command::Daemon { .. }
    ) {
        // SAFETY: restoring the default disposition of SIGPIPE at startup
        // (process-wide; nothing has written to a pipe yet).
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
        }
    }
    // An agent keeps its own index (and identity), even next to a hub.
    let is_agent = match &cli.command {
        Command::Agent { .. } => true,
        Command::Daemon { role, .. } => role == "agent",
        _ => false,
    };
    let index_path = match &cli.index {
        Some(p) => p.clone(),
        None if is_agent => index::default_index_path()
            .parent()
            .map(|d| d.join("agent").join("index.db"))
            .unwrap_or_else(|| PathBuf::from("agent.db")),
        None => index::default_index_path(),
    };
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
                ..ScanOptions::default()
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
                        ..HashOptions::default()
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
        Command::Serve {
            bind,
            allow_actions,
            qts_auth,
            no_watch,
            any_user,
            share,
            advertise,
            name,
            roots,
        } => {
            let share = share.map(|bind| gemello_hub::ShareArgs {
                bind,
                advertise,
                name: name.unwrap_or_else(host_name),
                roots,
            });
            gemello_hub::serve(
                bind,
                index_path,
                allow_actions,
                qts_auth,
                !no_watch,
                any_user,
                share,
            )
            .await
        }
        Command::Plan { cmd } => plan_cmd(&mut open()?, &index_path, cmd).await,
        Command::Agent {
            bind,
            roots,
            name,
            rescan_hours,
            no_watch,
            advertise,
            health,
            web,
            qts_auth,
            allow_actions,
            no_discovery,
        } => {
            let roots = roots
                .into_iter()
                .map(|r| std::fs::canonicalize(&r).with_context(|| format!("root {}", r.display())))
                .collect::<anyhow::Result<Vec<_>>>()?;
            gemello_agent::run(gemello_agent::AgentConfig {
                name: name.unwrap_or_else(host_name),
                bind,
                roots,
                index: index_path,
                rescan: Duration::from_secs(rescan_hours * 3600),
                watch: !no_watch,
                advertise,
                health,
                web,
                qts_auth,
                allow_actions,
                discovery: !no_discovery,
            })
            .await
        }
        Command::Node { cmd } => node_cmd(&index_path, cmd).await,
        Command::Daemon {
            bind,
            source,
            auto_update,
            no_update,
            check_minutes,
            max_rss,
            allow_unsigned,
            allow_actions,
            low_priority,
            role,
            worker_args,
        } => {
            if low_priority {
                lower_priority();
            }
            let role = if role == "agent" {
                gemello_supervisor::Role::Agent
            } else {
                gemello_supervisor::Role::Hub
            };
            let bind = bind.unwrap_or_else(|| match role {
                gemello_supervisor::Role::Hub => gemello_hub::DEFAULT_BIND.parse().expect("valid"),
                gemello_supervisor::Role::Agent => "127.0.0.1:7462".parse().expect("valid"),
            });
            let mut o = gemello_supervisor::DaemonOptions::new(role, bind, index_path);
            o.worker_args = worker_args;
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
            if allow_actions {
                o.worker_args.push("--allow-actions".into());
            }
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
            included: true,
        } => show_inclusions(
            &open()?,
            &TwinOptions {
                min_bytes: min_size,
                min_files,
            },
            limit,
            json,
        ),
        Command::Twins {
            min_size,
            min_files,
            limit,
            json,
            ..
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
        Command::Similar {
            distance,
            limit,
            no_compute,
            json,
        } => run_similar(&mut open()?, distance, limit, !no_compute, json),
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
                    "{stage} · batch {}/{} · {} files",
                    (p.batches_done.load(Relaxed) + 1).min(p.batches_total.load(Relaxed).max(1)),
                    p.batches_total.load(Relaxed).max(1),
                    p.files_done.load(Relaxed),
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
            "  skipped: {} not reachable from here (offline or on another node: `gemello node sync`), {} changed since scan, {} unreadable",
            report.skipped_offline, report.skipped_changed, report.errors
        );
    }
    Ok(())
}

fn show_dupes(idx: &Index, min_size: u64, limit: usize, json: bool) -> anyhow::Result<()> {
    let page = dupes::duplicates_page(
        idx,
        min_size,
        0,
        if limit == 0 { usize::MAX } else { limit },
    )?;
    if json {
        println!("{}", serde_json::to_string_pretty(&page.items)?);
        return Ok(());
    }
    println!(
        "{} groups, {} reclaimable\n",
        page.total,
        human_bytes(page.reclaimable)
    );
    for (n, g) in page.items.iter().enumerate() {
        println!(
            "#{:<4} {} × {} — {} reclaimable",
            n + 1,
            g.files.len(),
            human_bytes(g.size),
            human_bytes(g.reclaimable)
        );
        for f in &g.files {
            let tag = match (f.online, f.hardlink, f.remote) {
                (_, true, _) => "  (hard link)",
                (_, _, true) => "",
                (false, _, _) => "  (offline)",
                _ => "",
            };
            println!("      {}{tag}", f.path);
        }
    }
    if page.total > page.items.len() {
        println!(
            "\n… {} more groups (use -n 0 to show all, --json for scripting)",
            page.total - page.items.len()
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
            if v.remote {
                "remote"
            } else if locator.is_online(v.id) {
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

fn run_similar(
    idx: &mut Index,
    distance: u32,
    limit: usize,
    compute: bool,
    json: bool,
) -> anyhow::Result<()> {
    use gemello_core::similar;
    if compute {
        let progress = similar::Progress::default();
        let pb = ProgressBar::new(0);
        pb.set_style(
            indicatif::ProgressStyle::with_template(
                "fingerprinting pictures {bar:30} {pos}/{len} · {per_sec} · eta {eta}",
            )
            .expect("template"),
        );
        let n = std::thread::scope(|s| {
            let p = &progress;
            let pb2 = pb.clone();
            s.spawn(move || {
                while !pb2.is_finished() {
                    pb2.set_length(p.total.load(std::sync::atomic::Ordering::Relaxed));
                    pb2.set_position(p.done.load(std::sync::atomic::Ordering::Relaxed));
                    std::thread::sleep(Duration::from_millis(200));
                }
            });
            let r = similar::compute(idx, p);
            pb.finish_and_clear();
            r
        })?;
        if !json {
            eprintln!("{n} new pictures fingerprinted");
        }
    }
    let report = similar::groups(idx, distance, if limit == 0 { usize::MAX } else { limit })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!(
        "{} pictures fingerprinted ({} not decodable); groups of similar pictures (distance <= {}):\n",
        report.fingerprinted, report.undecodable, report.distance
    );
    for (n, g) in report.groups.iter().enumerate() {
        println!(
            "#{:<4} {} pictures — {} reclaimable",
            n + 1,
            g.photos.len(),
            human_bytes(g.reclaimable)
        );
        for p in &g.photos {
            let tag = if p.best {
                "best".to_string()
            } else {
                format!("Δ{}", p.distance)
            };
            let copies = if p.copies > 0 {
                format!("  (+{} identical copies)", p.copies)
            } else {
                String::new()
            };
            println!(
                "      {tag:>4}  {:>5}×{:<5} {:>9}  {}{copies}",
                p.width,
                p.height,
                human_bytes(p.size),
                p.path
            );
        }
    }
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
            let off = if d.online || d.remote {
                ""
            } else {
                "  (offline)"
            };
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

fn confirm(question: &str) -> anyhow::Result<bool> {
    use std::io::Write;
    print!("{question} Type \"yes\" to continue: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim() == "yes")
}

fn print_report(what: &str, r: &gemello_core::actions::JobReport) {
    println!(
        "{what}: {} done, {} skipped, {} failed — {}",
        r.done,
        r.skipped,
        r.failed,
        human_bytes(r.bytes)
    );
    for w in &r.warnings {
        println!("  warning: {w}");
    }
}

/// Runs a plan job on its own thread (outside the async runtime: remote
/// operations block on their own runtime) with a progress spinner.
fn run_job(
    idx: &mut Index,
    index_path: &Path,
    label: &str,
    f: impl FnOnce(
        &mut Index,
        &gemello_core::actions::JobProgress,
        Option<&dyn gemello_core::actions::RemoteActor>,
    ) -> Result<gemello_core::actions::JobReport, gemello_core::actions::ActionError>
    + Send,
) -> anyhow::Result<gemello_core::actions::JobReport> {
    let progress = gemello_core::actions::JobProgress::default();
    let pb = spinner();
    let r = std::thread::scope(|s| {
        let p = &progress;
        let worker = s.spawn(move || {
            let remote = gemello_agent::client::RemoteHashers::new(index_path)
                .ok()
                .flatten();
            f(
                idx,
                p,
                remote
                    .as_ref()
                    .map(|r| r as &dyn gemello_core::actions::RemoteActor),
            )
        });
        while !worker.is_finished() {
            let cur = p.current.lock().map(|c| c.clone()).unwrap_or_default();
            pb.set_message(format!(
                "{label} {}/{} {cur}",
                p.done.load(Relaxed),
                p.total.load(Relaxed)
            ));
            std::thread::sleep(Duration::from_millis(150));
        }
        pb.finish_and_clear();
        worker.join().expect("job thread")
    })?;
    Ok(r)
}

async fn plan_cmd(idx: &mut Index, index_path: &Path, cmd: PlanCmd) -> anyhow::Result<()> {
    use gemello_core::{actions, plan};
    match cmd {
        PlanCmd::New {
            action,
            twins_min,
            no_twins,
            dupes_min,
            no_dupes,
            prefer,
            avoid,
            keep,
            allow_copy_names,
        } => {
            let action = match action.as_str() {
                "quarantine" => plan::Action::Quarantine,
                "hardlink" => plan::Action::Hardlink,
                "reflink" => plan::Action::Reflink,
                "symlink" => plan::Action::Symlink,
                a => {
                    anyhow::bail!("unknown action {a:?} (quarantine, reflink, hardlink or symlink)")
                }
            };
            let tie = match keep.as_str() {
                "oldest" => plan::Tie::Oldest,
                "newest" => plan::Tie::Newest,
                "shortest" => plan::Tie::Shortest,
                t => anyhow::bail!("unknown --keep {t:?} (oldest, newest or shortest)"),
            };
            let opts = plan::PlanOptions {
                action,
                twins_min_size: (!no_twins).then_some(twins_min),
                dupes_min_size: (!no_dupes).then_some(dupes_min),
                included_min_size: (!no_twins).then_some(twins_min),
                rules: plan::Rules {
                    prefer,
                    avoid,
                    avoid_copy_names: !allow_copy_names,
                    tie,
                },
            };
            let id = plan::create(idx, &opts)?;
            let s = plan::summary(idx, id)?.expect("just created");
            println!(
                "Plan {id}: {} groups, {} items to {}, {} to reclaim",
                s.groups,
                s.removals,
                action.as_str(),
                human_bytes(s.bytes)
            );
            println!("Review with `gemello plan show {id}`, then `gemello plan apply {id}`.");
        }
        PlanCmd::List => {
            for s in plan::list(idx)? {
                println!(
                    "{:>4}  {:<12} {:<10} {:>6} groups {:>7} items {:>10}",
                    s.id,
                    s.status,
                    s.options.action.as_str(),
                    s.groups,
                    s.removals,
                    human_bytes(s.bytes)
                );
            }
        }
        PlanCmd::Show { id, limit } => {
            let s = plan::summary(idx, id)?.ok_or_else(|| anyhow::anyhow!("no plan {id}"))?;
            println!(
                "Plan {id} ({}): {} groups, {} items, {} to reclaim\n",
                s.status,
                s.groups,
                s.removals,
                human_bytes(s.bytes)
            );
            let groups = plan::groups(idx, id)?;
            let shown = if limit == 0 { groups.len() } else { limit };
            for g in groups.iter().take(shown) {
                println!(
                    "group {} ({}{}) — {}",
                    g.grp,
                    g.kind,
                    if g.excluded { ", excluded" } else { "" },
                    human_bytes(g.bytes)
                );
                for i in &g.items {
                    let status = if i.status == "planned" {
                        String::new()
                    } else {
                        format!(
                            " [{}{}]",
                            i.status,
                            i.message
                                .as_deref()
                                .map(|m| format!(": {m}"))
                                .unwrap_or_default()
                        )
                    };
                    println!("   {:<10} {}{status}", i.op, i.path);
                }
            }
            if groups.len() > shown {
                println!("… {} more groups (-n 0 to show all)", groups.len() - shown);
            }
        }
        PlanCmd::Apply { id, yes } => {
            let s = plan::summary(idx, id)?.ok_or_else(|| anyhow::anyhow!("no plan {id}"))?;
            if !yes
                && !confirm(&format!(
                    "{} {} items ({}).",
                    s.options.action.as_str(),
                    s.removals,
                    human_bytes(s.bytes)
                ))?
            {
                return Ok(());
            }
            let r = run_job(idx, index_path, "applying", |i, p, rm| {
                actions::execute_with(i, id, p, rm)
            })?;
            gemello_agent::client::refresh_remote(index_path, &r.remote_touched).await?;
            print_report("Applied", &r);
            if s.options.action == plan::Action::Quarantine && r.done > 0 {
                println!(
                    "Space is freed once you `gemello plan purge {id}`; until then `gemello plan undo {id}` restores everything."
                );
            }
        }
        PlanCmd::Undo { id } => {
            let r = run_job(idx, index_path, "undoing", |i, p, rm| {
                actions::undo_with(i, id, p, rm)
            })?;
            gemello_agent::client::refresh_remote(index_path, &r.remote_touched).await?;
            print_report("Restored", &r);
        }
        PlanCmd::Purge { id, yes } => {
            if !yes && !confirm("This deletes the plan's quarantine for good.")? {
                return Ok(());
            }
            let r = run_job(idx, index_path, "purging", |i, p, rm| {
                actions::purge_with(i, id, p, rm)
            })?;
            print_report("Purged", &r);
        }
    }
    Ok(())
}

/// `nice -n 10 ionice -c 3` from the inside: QTS has neither command.
/// Linux keeps priorities per thread, and new threads and processes inherit
/// them: every current thread is lowered.
#[cfg(target_os = "linux")]
fn lower_priority() {
    const IOPRIO_WHO_PROCESS: libc::c_int = 1;
    const IOPRIO_IDLE: libc::c_int = 3 << 13;
    let tids = std::fs::read_dir("/proc/self/task")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<libc::c_int>().ok());
    let mut failed = false;
    for tid in tids {
        // SAFETY: plain system calls on this process's own threads.
        unsafe {
            failed |= libc::setpriority(libc::PRIO_PROCESS, tid as libc::id_t, 10) != 0;
            failed |=
                libc::syscall(libc::SYS_ioprio_set, IOPRIO_WHO_PROCESS, tid, IOPRIO_IDLE) != 0;
        }
    }
    if failed {
        eprintln!("warning: running at normal priority: the system refused a lower one");
    }
}

#[cfg(not(target_os = "linux"))]
fn lower_priority() {
    eprintln!("warning: --low-priority only works on Linux");
}

fn host_name() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_else(|| "agent".into())
}

async fn node_cmd(index_path: &Path, cmd: NodeCmd) -> anyhow::Result<()> {
    use gemello_agent::client;
    use gemello_core::sync;
    // Hash across machines (asks agents for missing digests), then analyse.
    async fn refresh(path: &Path) -> anyhow::Result<()> {
        let p = path.to_path_buf();
        let r = tokio::task::spawn_blocking(move || client::hash_and_analyze(&p)).await??;
        if r.partial_hashed + r.full_hashed > 0 || r.errors > 0 {
            println!(
                "Digests: {} partial + {} full computed across machines{}",
                r.partial_hashed,
                r.full_hashed,
                if r.errors > 0 {
                    format!(", {} unreachable", r.errors)
                } else {
                    String::new()
                }
            );
        }
        Ok(())
    }
    match cmd {
        NodeCmd::Pair { line } => {
            let (id, info) = client::pair(index_path, &line).await?;
            println!(
                "Paired with {} ({}) as node {id}.",
                info.name, info.device_id
            );
            let r = client::sync_node(index_path, id).await?;
            println!(
                "Synced {} volume(s): {} entries, {} removed",
                r.volumes, r.stats.upserted, r.stats.deleted
            );
            refresh(index_path).await?;
        }
        NodeCmd::List => {
            let idx = Index::open(index_path)?;
            for n in sync::nodes(&idx)? {
                println!(
                    "{:>3}  {:<16} {:<22} {:>3} vol {:>10} files {:>10}  {}{}",
                    n.id,
                    n.name,
                    n.address.as_deref().unwrap_or("-"),
                    n.volumes,
                    n.files,
                    human_bytes(n.bytes),
                    n.device_id,
                    n.last_error
                        .map(|e| format!("\n     last error: {e}"))
                        .unwrap_or_default()
                );
            }
            println!(
                "This hub: {}",
                gemello_agent::client::identity(index_path)?.device_id
            );
        }
        NodeCmd::Sync { id } => {
            let ids: Vec<i64> = match id {
                Some(i) => vec![i],
                None => sync::nodes(&Index::open(index_path)?)?
                    .iter()
                    .map(|n| n.id)
                    .collect(),
            };
            for i in ids {
                match client::sync_node(index_path, i).await {
                    Ok(r) => println!(
                        "{}: {} volume(s), {} entries updated, {} removed (seq {} → {})",
                        r.node, r.volumes, r.stats.upserted, r.stats.deleted, r.from_seq, r.to_seq
                    ),
                    Err(e) => println!("node {i}: {e:#}"),
                }
            }
            refresh(index_path).await?;
        }
        NodeCmd::Scan { id, roots } => {
            let pb = spinner();
            client::scan_node(index_path, id, roots, |ev| {
                if !ev.root.is_empty() {
                    pb.set_message(format!(
                        "{} · {} dirs · {} files · {}",
                        ev.root,
                        ev.dirs,
                        ev.files,
                        human_bytes(ev.bytes)
                    ));
                }
            })
            .await?;
            pb.finish_and_clear();
            let r = client::sync_node(index_path, id).await?;
            println!(
                "Scanned and synced {}: {} entries updated",
                r.node, r.stats.upserted
            );
            refresh(index_path).await?;
        }
        NodeCmd::Remove { id } => {
            sync::remove_node(&Index::open(index_path)?, id)?;
            refresh(index_path).await?;
            println!("Node {id} removed.");
        }
    }
    Ok(())
}

fn show_inclusions(
    idx: &Index,
    opts: &TwinOptions,
    limit: usize,
    json: bool,
) -> anyhow::Result<()> {
    let all = twins::find_inclusions(idx, opts)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&all)?);
        return Ok(());
    }
    let total: u64 = all.iter().map(|i| i.reclaimable).sum();
    println!(
        "{} folders entirely duplicated elsewhere, {} reclaimable\n",
        all.len(),
        human_bytes(total)
    );
    let shown = if limit == 0 { all.len() } else { limit };
    for (n, i) in all.iter().take(shown).enumerate() {
        println!(
            "#{:<4} {} ({} files, {})",
            n + 1,
            i.dir.path,
            i.files,
            human_bytes(i.bytes)
        );
        match &i.container {
            Some(c) => println!(
                "      ⊂ {} ({} files, {})",
                c.path,
                i.container_files,
                human_bytes(i.container_bytes)
            ),
            None => println!("      every file has copies elsewhere, in several places"),
        }
    }
    Ok(())
}
