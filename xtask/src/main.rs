//! Project tasks, run with `cargo xtask <task>` from anywhere in the repository.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use sha2::{Digest, Sha256};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Parser)]
#[command(name = "cargo xtask", about = "Gemello project tasks")]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Build the web UI and the gemello binary (release by default).
    Build {
        #[arg(long)]
        debug: bool,
    },
    /// Build, then run gemello with the given arguments: `cargo xtask run -- scan ~/Photos`.
    Run {
        #[arg(long)]
        debug: bool,
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Development mode: hub (cargo run) + UI with hot reload (vite) on http://localhost:5173.
    Dev {
        /// Extra arguments for `gemello serve`, e.g. `-- --index /tmp/test.db`.
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Everything CI checks: rustfmt, clippy, tests, svelte-check.
    Check,
    /// Format Rust and web sources.
    Fmt,
    /// Release archive in dist/ with its SHA-256 checksum.
    Dist {
        /// Rust target triple, e.g. x86_64-unknown-linux-musl (static, for Docker/NAS).
        #[arg(long)]
        target: Option<String>,
    },
    /// Remove build outputs (target/ is left to `cargo clean`).
    Clean,
    /// Create the release signing key (secret kept outside the repository).
    Keygen,
    /// Sign a release manifest (writes `<manifest>.sig`).
    Sign { manifest: PathBuf },
}

fn main() -> Result<()> {
    let root = root();
    std::env::set_current_dir(&root)?;
    match Cli::parse().task {
        Task::Build { debug } => {
            web_build(&root)?;
            let bin = cargo_build(&root, !debug, None)?;
            done(&format!("built {}", bin.display()));
        }
        Task::Run { debug, args } => {
            web_build(&root)?;
            let bin = cargo_build(&root, !debug, None)?;
            let status = Command::new(&bin).args(&args).status()?;
            std::process::exit(status.code().unwrap_or(1));
        }
        Task::Dev { args } => dev(&root, &args)?,
        Task::Check => {
            run(cargo().args(["fmt", "--all", "--check"]))?;
            run(cargo().args([
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ]))?;
            run(cargo().args(["test", "--workspace"]))?;
            npm_install(&root)?;
            run(npm(&root).args(["run", "check"]))?;
            run(npm(&root).args(["run", "lint"]))?;
            done("all checks passed");
        }
        Task::Fmt => {
            run(cargo().args(["fmt", "--all"]))?;
            npm_install(&root)?;
            run(npm(&root).args(["run", "format"]))?;
        }
        Task::Dist { target } => dist(&root, target.as_deref())?,
        Task::Keygen => keygen(&root)?,
        Task::Sign { manifest } => {
            let secret = signing_key()?.context("no signing key: run `cargo xtask keygen`")?;
            let bytes = fs::read(&manifest)?;
            let sig = gemello_supervisor::release::sign(&secret, &bytes)?;
            fs::write(manifest.with_extension("json.sig"), sig + "\n")?;
            done(&format!("signed {}", manifest.display()));
        }
        Task::Clean => {
            for d in ["web/build", "web/.svelte-kit", "dist"] {
                let _ = fs::remove_dir_all(root.join(d));
            }
            done("cleaned web/build, web/.svelte-kit and dist/");
        }
    }
    Ok(())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the repository root")
        .to_path_buf()
}

fn step(msg: &str) {
    eprintln!("\x1b[1;34m==>\x1b[0m \x1b[1m{msg}\x1b[0m");
}

fn done(msg: &str) {
    eprintln!("\x1b[1;32m✓\x1b[0m {msg}");
}

fn cargo() -> Command {
    Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
}

fn npm(root: &Path) -> Command {
    let mut c = Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" });
    c.current_dir(root.join("web"));
    c
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd
        .status()
        .with_context(|| format!("cannot start {:?}", cmd.get_program()))?;
    check(status, cmd)
}

fn check(status: ExitStatus, cmd: &Command) -> Result<()> {
    if !status.success() {
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy()).collect();
        bail!(
            "`{} {}` failed ({status})",
            cmd.get_program().to_string_lossy(),
            args.join(" ")
        );
    }
    Ok(())
}

fn mtime(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// `npm ci` when node_modules is missing or older than the lockfile.
fn npm_install(root: &Path) -> Result<()> {
    let lock = root.join("web/package-lock.json");
    let installed = root.join("web/node_modules/.package-lock.json");
    let stale = match (mtime(&lock), mtime(&installed)) {
        (Some(l), Some(i)) => l > i,
        _ => true,
    };
    if stale {
        step("installing web dependencies (npm ci)");
        run(npm(root).arg("ci"))?;
    }
    Ok(())
}

fn web_build(root: &Path) -> Result<()> {
    npm_install(root)?;
    step("building web UI");
    run(npm(root).args(["run", "build"]))
}

/// Builds the gemello binary and returns its path.
fn cargo_build(root: &Path, release: bool, target: Option<&str>) -> Result<PathBuf> {
    step(&format!(
        "building gemello ({}{})",
        if release { "release" } else { "debug" },
        target.map(|t| format!(", {t}")).unwrap_or_default()
    ));
    let mut cmd = cargo();
    cmd.args(["build", "--package", "gemello"]);
    if release {
        cmd.arg("--release");
    }
    if let Some(t) = target {
        cmd.args(["--target", t]);
        if t.contains("musl") && cfg!(target_os = "linux") {
            // SQLite is C: it needs a musl C compiler.
            let var = format!("CC_{}", t.replace('-', "_"));
            if std::env::var_os(&var).is_none() {
                if which("musl-gcc") {
                    cmd.env(&var, "musl-gcc");
                } else {
                    bail!(
                        "a static {t} build needs a musl C compiler for SQLite.\n  \
                         Install it with `sudo apt install musl-tools` (Debian/Ubuntu),\n  \
                         set {var} to another one, or build the Docker image instead."
                    );
                }
            }
        }
        run(Command::new("rustup").args(["target", "add", t]))?;
    }
    run(&mut cmd)?;
    let mut bin = root.join("target");
    if let Some(t) = target {
        bin.push(t);
    }
    bin.push(if release { "release" } else { "debug" });
    bin.push(if target.map_or(cfg!(windows), |t| t.contains("windows")) {
        "gemello.exe"
    } else {
        "gemello"
    });
    Ok(bin)
}

fn which(prog: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(prog).is_file()))
}

fn dev(root: &Path, args: &[String]) -> Result<()> {
    npm_install(root)?;
    step("starting hub (cargo run -- serve) and UI (vite)");
    eprintln!("    UI with hot reload: http://localhost:5173   ·   Ctrl-C to stop\n");
    let mut hub: Child = cargo()
        .args(["run", "--package", "gemello", "--", "serve"])
        .args(args)
        .spawn()?;
    let mut vite: Child = npm(root).args(["run", "dev"]).spawn()?;

    // Ctrl-C reaches both children (same process group); stop the other one
    // if either exits on its own.
    loop {
        if let Some(s) = hub.try_wait()? {
            let _ = vite.kill();
            let _ = vite.wait();
            return if s.success() {
                Ok(())
            } else {
                bail!("hub exited: {s}")
            };
        }
        if let Some(s) = vite.try_wait()? {
            let _ = hub.kill();
            let _ = hub.wait();
            return if s.success() {
                Ok(())
            } else {
                bail!("vite exited: {s}")
            };
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn dist(root: &Path, target: Option<&str>) -> Result<()> {
    web_build(root)?;
    let bin = cargo_build(root, true, target)?;
    let triple = match target {
        Some(t) => t.to_string(),
        None => host_triple()?,
    };
    let name = format!("gemello-{VERSION}-{triple}");
    let stage = root.join("dist").join(&name);
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage)?;
    fs::copy(&bin, stage.join(bin.file_name().expect("file name")))?;
    for f in ["README.md", "LICENSE-MIT", "LICENSE-APACHE"] {
        fs::copy(root.join(f), stage.join(f))?;
    }

    step("packaging");
    let archive = root.join("dist").join(format!("{name}.tar.gz"));
    run(Command::new("tar").current_dir(root.join("dist")).args([
        "-czf",
        &format!("{name}.tar.gz"),
        &name,
    ]))?;
    fs::remove_dir_all(&stage)?;

    let bytes = fs::read(&archive)?;
    let digest = Sha256::digest(&bytes);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let sum = format!("{hex}  {name}.tar.gz\n");
    fs::write(
        root.join("dist").join(format!("{name}.tar.gz.sha256")),
        &sum,
    )?;

    // Signed manifest for `gemello daemon` updates.
    let info = probe(&bin);
    let manifest = gemello_supervisor::release::Manifest {
        name: "gemello".into(),
        version: VERSION.into(),
        target: triple.clone(),
        schema: info.as_ref().map_or(0, |i| i.schema),
        archive: format!("{name}.tar.gz"),
        sha256: hex.clone(),
        size: bytes.len() as u64,
        released: SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_secs() as i64,
    };
    if info.is_none() {
        eprintln!("warning: cannot run the {triple} binary here: manifest schema left at 0");
    }
    let manifest_path = root.join("dist").join(format!("{name}.json"));
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    fs::write(&manifest_path, &manifest_bytes)?;
    let signed = match signing_key()? {
        Some(secret) => {
            let sig = gemello_supervisor::release::sign(&secret, &manifest_bytes)?;
            fs::write(manifest_path.with_extension("json.sig"), sig + "\n")?;
            "signed"
        }
        None => {
            let _ = fs::remove_file(manifest_path.with_extension("json.sig"));
            "UNSIGNED (run `cargo xtask keygen`)"
        }
    };
    write_feed_index(&root.join("dist"))?;
    done(&format!(
        "{} ({:.1} MiB), manifest {signed}\n  sha256 {hex}",
        archive.display(),
        bytes.len() as f64 / 1048576.0
    ));
    Ok(())
}

/// `dist/index.json`: the manifests a release feed offers.
fn write_feed_index(dist: &Path) -> Result<()> {
    let mut manifests: Vec<String> = fs::read_dir(dist)?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("gemello-") && n.ends_with(".json"))
        .collect();
    manifests.sort();
    let index = gemello_supervisor::source::FeedIndex { manifests };
    fs::write(dist.join("index.json"), serde_json::to_vec_pretty(&index)?)?;
    Ok(())
}

fn probe(bin: &Path) -> Option<gemello_supervisor::store::BuildInfo> {
    gemello_supervisor::store::probe(bin).ok()
}

fn key_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("gemello").join("release-signing.key")
}

/// `GEMELLO_SIGNING_KEY` (base64, for CI) or the key file from `keygen`.
fn signing_key() -> Result<Option<String>> {
    if let Ok(k) = std::env::var("GEMELLO_SIGNING_KEY") {
        return Ok(Some(k));
    }
    let p = key_path();
    if p.exists() {
        return Ok(Some(fs::read_to_string(&p)?.trim().to_string()));
    }
    Ok(None)
}

fn keygen(root: &Path) -> Result<()> {
    let p = key_path();
    if p.exists() {
        bail!(
            "{} already exists: refusing to overwrite a signing key",
            p.display()
        );
    }
    let (secret, public) = gemello_supervisor::release::generate_key()?;
    fs::create_dir_all(p.parent().expect("parent"))?;
    fs::write(&p, format!("{secret}\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o600))?;
    }
    let pubfile = root.join("crates/gemello-supervisor/keys/release.pub");
    let mut keys = fs::read_to_string(&pubfile).unwrap_or_default();
    keys.push_str(&format!("{public}\n"));
    fs::write(&pubfile, keys)?;
    done(&format!(
        "secret key: {} (keep it safe, never commit it)\n  public key added to {}",
        p.display(),
        pubfile.display()
    ));
    Ok(())
}

fn host_triple() -> Result<String> {
    let out = Command::new("rustc").arg("-vV").output()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host: ").map(str::to_string))
        .context("cannot read host triple from `rustc -vV`")
}
