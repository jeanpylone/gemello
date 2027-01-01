//! Project tasks, run with `cargo xtask <task>` from anywhere in the repository.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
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
    /// (Re)write `<dir>/index.json` listing the release manifests in `dir`.
    FeedIndex { dir: PathBuf },
    /// QNAP package (QPKG, x86_64) and its App Center repository file in dist/.
    /// Signed APT repository from .deb files (for GitHub Pages).
    AptRepo {
        /// Folder holding the gemello_*.deb files.
        #[arg(long, default_value = "dist")]
        debs: PathBuf,
        /// Output folder (served as https://<user>.github.io/gemello/).
        #[arg(long, default_value = "target/apt-repo")]
        out: PathBuf,
    },
    /// Debian/Ubuntu package (dist/gemello_<v>_<arch>.deb), static binary.
    Deb {
        /// x86_64-unknown-linux-musl (amd64) or aarch64-unknown-linux-musl (arm64).
        #[arg(long, default_value = "x86_64-unknown-linux-musl")]
        target: String,
    },
    Qpkg {
        /// Where the .qpkg and icons will be downloadable from (for repo.xml).
        #[arg(
            long,
            default_value = "https://github.com/jeanpylone/gemello/releases/latest/download/"
        )]
        repo_url: String,
    },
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
            forget_old_builds(&root)?;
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
        Task::FeedIndex { dir } => {
            write_feed_index(&dir)?;
            done(&format!("wrote {}", dir.join("index.json").display()));
        }
        Task::Qpkg { repo_url } => qpkg(&root, &repo_url)?,
        Task::Deb { target } => deb(&root, &target)?,
        Task::AptRepo { debs, out } => apt_repo(&root, &root.join(debs), &root.join(out))?,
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

/// Cargo keeps what it built for every former version of our crates (they
/// piled up to 200 GB): removed when the version changes. Dependencies stay.
fn forget_old_builds(root: &Path) -> Result<()> {
    let stamp = root.join("target/.gemello-version");
    if !root.join("target").is_dir() || fs::read_to_string(&stamp).is_ok_and(|v| v == VERSION) {
        return Ok(());
    }
    step("removing the builds of former versions");
    for profile in ["dev", "release"] {
        let mut clean = cargo();
        clean.args(["clean", "--profile", profile]);
        for krate in [
            "gemello",
            "gemello-agent",
            "gemello-core",
            "gemello-hub",
            "gemello-proto",
            "gemello-supervisor",
        ] {
            clean.args(["--package", krate]);
        }
        // Windows does not delete a running program.
        if cfg!(not(windows)) {
            clean.args(["--package", "xtask"]);
        }
        run(&mut clean)?;
    }
    fs::write(&stamp, VERSION)?;
    Ok(())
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

/// Skipped with `GEMELLO_WEB_BUILT` (the CI builds it once): made again, it
/// would have the binary compiled again for each package.
fn web_build(root: &Path) -> Result<()> {
    if std::env::var_os("GEMELLO_WEB_BUILT").is_some() {
        if !root.join("web/build/index.html").is_file() {
            bail!("GEMELLO_WEB_BUILT is set, but web/build is empty");
        }
        return Ok(());
    }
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

const FFMPEG_LICENSE: &str = "deploy/ffmpeg/COPYING.LGPLv2.1";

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
    for f in [
        "README.md",
        "LICENSE-MIT",
        "LICENSE-APACHE",
        "THIRD-PARTY.md",
    ] {
        fs::copy(root.join(f), stage.join(f))?;
    }
    if triple.contains("linux") {
        fs::copy(root.join(FFMPEG_LICENSE), stage.join("COPYING.LGPLv2.1"))?;
        if std::env::var_os("GEMELLO_FFMPEG").is_none() {
            eprintln!(
                "warning: no ffmpeg carried (build it with deploy/ffmpeg/build.sh, then set GEMELLO_FFMPEG)"
            );
        }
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
    // Trimmed: a secret pasted with a trailing newline must still work.
    // Empty (e.g. a GitHub secret that is not set): fall through.
    if let Ok(k) = std::env::var("GEMELLO_SIGNING_KEY")
        && !k.trim().is_empty()
    {
        return Ok(Some(k.trim().to_string()));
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

/// Official QDK release used when `qbuild` is not installed (pinned digest).
const QDK_URL: &str =
    "https://github.com/qnap-dev/QDK/releases/download/v2.5.4/qdk_2.5.4_amd64.deb";
const QDK_SHA256: &str = "b6c0b95b61c11e24b9b50d76a647a7d420fdd5d31d36176e411ab8d604ff55d3";

/// `qbuild` from PATH, `$QBUILD`, or the official QDK unpacked in target/qdk.
fn qbuild(root: &Path) -> Result<PathBuf> {
    if let Some(q) = std::env::var_os("QBUILD") {
        return Ok(PathBuf::from(q));
    }
    if which("qbuild") {
        return Ok(PathBuf::from("qbuild"));
    }
    let dir = root.join("target/qdk");
    let bin = dir.join("x/usr/share/QDK/bin/qbuild");
    if bin.exists() {
        return Ok(bin);
    }
    step("downloading the QNAP Development Kit (QDK 2.5.4)");
    fs::create_dir_all(&dir)?;
    let deb = dir.join("qdk.deb");
    run(Command::new("curl")
        .args(["-fsSL", "-o"])
        .arg(&deb)
        .arg(QDK_URL))?;
    let digest: String = Sha256::digest(fs::read(&deb)?)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if digest != QDK_SHA256 {
        let _ = fs::remove_file(&deb);
        bail!("QDK download does not match its pinned SHA-256 ({digest})");
    }
    if which("dpkg-deb") {
        run(Command::new("dpkg-deb")
            .arg("-x")
            .arg(&deb)
            .arg(dir.join("x")))?;
    } else {
        // A .deb is an ar archive holding data.tar.*.
        run(Command::new("ar").arg("x").arg(&deb).current_dir(&dir))?;
        fs::create_dir_all(dir.join("x"))?;
        let data = fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("data.tar"))
            })
            .context("no data.tar in the QDK package")?;
        run(Command::new("tar")
            .arg("xf")
            .arg(&data)
            .arg("-C")
            .arg(dir.join("x")))?;
    }
    Ok(bin)
}

/// Builds the .deb with `dpkg-deb` (no other packaging tool needed).
fn deb(root: &Path, target: &str) -> Result<()> {
    let arch = match target.split('-').next() {
        Some("x86_64") => "amd64",
        Some("aarch64") => "arm64",
        _ => bail!("unsupported target for a .deb: {target}"),
    };
    web_build(root)?;
    let bin = cargo_build(root, true, Some(target))?;

    step("assembling the package tree");
    let src = root.join("deploy").join("deb");
    let tree = root.join("target").join("deb").join(arch);
    let _ = fs::remove_dir_all(&tree);
    let put = |rel: &str, from: &Path, mode: u32| -> Result<()> {
        let to = tree.join(rel);
        fs::create_dir_all(to.parent().expect("parent"))?;
        fs::copy(from, &to).with_context(|| format!("copying {}", from.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&to, fs::Permissions::from_mode(mode))?;
        }
        #[cfg(not(unix))]
        let _ = mode;
        Ok(())
    };
    put("usr/bin/gemello", &bin, 0o755)?;
    put(
        "usr/lib/systemd/system/gemello.service",
        &src.join("gemello.service"),
        0o644,
    )?;
    put(
        "usr/lib/systemd/user/gemello.service",
        &src.join("gemello-user.service"),
        0o644,
    )?;
    put("etc/default/gemello", &src.join("default"), 0o644)?;
    put(
        "usr/share/applications/gemello.desktop",
        &src.join("gemello.desktop"),
        0o644,
    )?;
    put(
        "usr/share/icons/hicolor/scalable/apps/gemello.svg",
        &root.join("deploy/brand/gemello.svg"),
        0o644,
    )?;
    let doc = "usr/share/doc/gemello";
    put(&format!("{doc}/README.md"), &root.join("README.md"), 0o644)?;
    put(
        &format!("{doc}/copyright"),
        &root.join("LICENSE-MIT"),
        0o644,
    )?;
    for f in ["THIRD-PARTY.md", FFMPEG_LICENSE] {
        let name = f.rsplit('/').next().unwrap_or(f);
        put(&format!("{doc}/{name}"), &root.join(f), 0o644)?;
    }
    for script in ["postinst", "prerm", "postrm"] {
        put(&format!("DEBIAN/{script}"), &src.join(script), 0o755)?;
    }
    fs::write(tree.join("DEBIAN/conffiles"), "/etc/default/gemello\n")?;
    // Directories 0755 whatever the umask (dpkg keeps the modes as built).
    #[cfg(unix)]
    fix_dir_modes(&tree)?;
    let size_kib = dir_size(&tree)? / 1024;
    // Debian versions: 0.2.0-beta.1 must sort before 0.2.0.
    let version = VERSION.replacen('-', "~", 1);
    fs::write(
        tree.join("DEBIAN/control"),
        format!(
            "Package: gemello
Version: {version}
Architecture: {arch}
Maintainer: Gemello <jeanpylone@users.noreply.github.com>
Installed-Size: {size_kib}
Depends: adduser
Recommends: xdg-utils, poppler-utils, openssh-client
Suggests: ffmpeg
Section: utils
Priority: optional
Homepage: https://github.com/jeanpylone/gemello
Description: duplicate finder for files, folder trees and similar photos
 Gemello indexes local disks, NAS shares and removable drives, then finds
 duplicate files, twin and included folders, and near-identical photos.
 A web interface (16 languages) shows a duplication map and builds
 reversible clean-up plans (quarantine, hard links, undo).
 .
 Agents on other machines (e.g. a NAS) send only metadata and digests over
 mutually authenticated TLS and are discovered on the local network.
"
        ),
    )?;

    step("dpkg-deb");
    let out = root
        .join("dist")
        .join(format!("gemello_{version}_{arch}.deb"));
    fs::create_dir_all(root.join("dist"))?;
    run(Command::new("dpkg-deb").args([
        "--root-owner-group",
        "-Zxz",
        "--build",
        &tree.display().to_string(),
        &out.display().to_string(),
    ]))?;
    done(&format!("{}", out.display()));
    Ok(())
}

#[cfg(unix)]
fn fix_dir_modes(dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    for e in fs::read_dir(dir)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            fix_dir_modes(&e.path())?;
        }
    }
    Ok(())
}

/// Debian architectures served by the APT repository.
const APT_ARCHES: [&str; 2] = ["amd64", "arm64"];

/// A standard APT repository (`dists/stable/main`, `pool/`), signed with the
/// key in `GEMELLO_APT_KEY` (armored, for CI) or
/// `~/.config/gemello/apt-signing.asc`. Uses apt-ftparchive and gpg.
fn apt_repo(root: &Path, debs: &Path, out: &Path) -> Result<()> {
    let key = match std::env::var("GEMELLO_APT_KEY") {
        Ok(k) if !k.trim().is_empty() => k,
        _ => fs::read_to_string(key_path().with_file_name("apt-signing.asc")).context(
            "no APT signing key: set GEMELLO_APT_KEY or ~/.config/gemello/apt-signing.asc",
        )?,
    };
    let _ = fs::remove_dir_all(out);
    let pool = out.join("pool/main/g/gemello");
    fs::create_dir_all(&pool)?;
    let mut n = 0;
    for e in fs::read_dir(debs).with_context(|| format!("reading {}", debs.display()))? {
        let p = e?.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with("gemello_") && name.ends_with(".deb") {
            fs::copy(&p, pool.join(name))?;
            n += 1;
        }
    }
    if n == 0 {
        bail!("no gemello_*.deb in {}", debs.display());
    }

    step(&format!("indexing {n} package(s)"));
    let dist = out.join("dists/stable");
    for arch in APT_ARCHES {
        let dir = dist.join(format!("main/binary-{arch}"));
        fs::create_dir_all(&dir)?;
        let o = Command::new("apt-ftparchive")
            .current_dir(out)
            .args(["--arch", arch, "packages", "pool"])
            .output()
            .context("apt-ftparchive (apt-utils) is required")?;
        if !o.status.success() {
            bail!("apt-ftparchive: {}", String::from_utf8_lossy(&o.stderr));
        }
        fs::write(dir.join("Packages"), &o.stdout)?;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut gz, &o.stdout)?;
        fs::write(dir.join("Packages.gz"), gz.finish()?)?;
    }
    let release = Command::new("apt-ftparchive")
        .current_dir(out)
        .args([
            "-o",
            "APT::FTPArchive::Release::Origin=Gemello",
            "-o",
            "APT::FTPArchive::Release::Label=Gemello",
            "-o",
            "APT::FTPArchive::Release::Suite=stable",
            "-o",
            "APT::FTPArchive::Release::Codename=stable",
            "-o",
            &format!(
                "APT::FTPArchive::Release::Architectures={}",
                APT_ARCHES.join(" ")
            ),
            "-o",
            "APT::FTPArchive::Release::Components=main",
            "-o",
            "APT::FTPArchive::Release::Description=Gemello duplicate finder",
            "release",
            "dists/stable",
        ])
        .output()?;
    if !release.status.success() {
        bail!(
            "apt-ftparchive release: {}",
            String::from_utf8_lossy(&release.stderr)
        );
    }
    fs::write(dist.join("Release"), &release.stdout)?;

    step("signing");
    // A throwaway keyring: the user's own GnuPG setup is never touched.
    let home = root.join("target").join("apt-gnupg");
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&home)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700))?;
    }
    let gpg = |args: &[&str], stdin: Option<&str>| -> Result<()> {
        let mut c = Command::new("gpg");
        c.env("GNUPGHOME", &home)
            .args(["--batch", "--quiet", "--yes", "--pinentry-mode", "loopback"])
            .args(args)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        let mut child = c.spawn().context("gpg is required")?;
        if let Some(input) = stdin {
            std::io::Write::write_all(&mut child.stdin.take().expect("stdin"), input.as_bytes())?;
        }
        if !child.wait()?.success() {
            bail!("gpg {} failed", args.join(" "));
        }
        Ok(())
    };
    gpg(&["--import"], Some(&key))?;
    let rel = dist.join("Release").display().to_string();
    gpg(
        &[
            "--clearsign",
            "-o",
            &dist.join("InRelease").display().to_string(),
            &rel,
        ],
        None,
    )?;
    gpg(
        &[
            "-abs",
            "-o",
            &dist.join("Release.gpg").display().to_string(),
            &rel,
        ],
        None,
    )?;
    gpg(
        &[
            "--export",
            "-o",
            &out.join("gemello.gpg").display().to_string(),
        ],
        None,
    )?;
    let _ = fs::remove_dir_all(&home);

    fs::write(out.join("index.html"), apt_index_html())?;
    // GitHub Pages: serve files as they are (no Jekyll).
    fs::write(out.join(".nojekyll"), "")?;
    done(&format!("APT repository in {}", out.display()));
    Ok(())
}

fn apt_index_html() -> String {
    const SETUP: &str = "sudo curl -fsSLo /usr/share/keyrings/gemello.gpg https://jeanpylone.github.io/gemello/gemello.gpg
echo \"deb [signed-by=/usr/share/keyrings/gemello.gpg] https://jeanpylone.github.io/gemello stable main\" | sudo tee /etc/apt/sources.list.d/gemello.list
sudo apt update && sudo apt install gemello";
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Gemello APT repository</title>
<style>body{{font:16px/1.5 system-ui,sans-serif;max-width:760px;margin:40px auto;padding:0 16px;color:#1d2330}}
pre{{background:#f3f5f8;padding:14px;border-radius:8px;overflow-x:auto;font-size:13px}}
@media (prefers-color-scheme:dark){{body{{background:#12151b;color:#e6e9ef}}pre{{background:#1d222b}}}}</style></head>
<body><h1>Gemello APT repository</h1>
<p>Debian, Ubuntu and Raspberry Pi OS packages of <a href="https://github.com/jeanpylone/gemello">Gemello</a> (amd64, arm64). Updates then come with <code>apt upgrade</code>.</p>
<pre>{SETUP}</pre>
<p>Signing key fingerprint: <code>5055 C74B BDF5 CFE5 92BC 783F 56BE 6C85 6AAD 5FC9</code></p>
</body></html>
"#
    )
}

fn dir_size(dir: &Path) -> Result<u64> {
    let mut total = 0;
    for e in fs::read_dir(dir)? {
        let e = e?;
        let m = e.metadata()?;
        total += if m.is_dir() {
            dir_size(&e.path())?
        } else {
            m.len()
        };
    }
    Ok(total)
}

fn qpkg(root: &Path, repo_url: &str) -> Result<()> {
    const TARGET: &str = "x86_64-unknown-linux-musl";
    web_build(root)?;
    let bin = cargo_build(root, true, Some(TARGET))?;
    let qbuild = qbuild(root)?;

    step("assembling the QPKG tree");
    let src = root.join("deploy/qpkg");
    let stage = root.join("target/qpkg/Gemello");
    let _ = fs::remove_dir_all(&stage);
    for d in ["shared", "x86_64", "icons", "config"] {
        fs::create_dir_all(stage.join(d))?;
    }
    let cfg = fs::read_to_string(src.join("qpkg.cfg"))?.replace("@VERSION@", VERSION);
    fs::write(stage.join("qpkg.cfg"), cfg)?;
    fs::copy(src.join("package_routines"), stage.join("package_routines"))?;
    for f in ["gemello.sh", "gemello.conf.default"] {
        fs::copy(src.join("shared").join(f), stage.join("shared").join(f))?;
    }
    for f in ["Gemello.gif", "Gemello_gray.gif", "Gemello_80.gif"] {
        fs::copy(src.join("icons").join(f), stage.join("icons").join(f))?;
    }
    fs::copy(&bin, stage.join("x86_64/gemello"))?;
    for f in ["LICENSE-MIT", "THIRD-PARTY.md", FFMPEG_LICENSE] {
        let name = f.rsplit('/').next().unwrap_or(f);
        fs::copy(root.join(f), stage.join("shared").join(name))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for f in ["x86_64/gemello", "shared/gemello.sh"] {
            fs::set_permissions(stage.join(f), fs::Permissions::from_mode(0o755))?;
        }
    }

    step("building with qbuild");
    // qbuild only uses `pv` for a progress bar: provide a pass-through.
    let shim = root.join("target/qpkg/shim");
    fs::create_dir_all(&shim)?;
    if !which("pv") {
        fs::write(shim.join("pv"), "#!/bin/sh\nexec cat\n")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(shim.join("pv"), fs::Permissions::from_mode(0o755))?;
        }
    }
    // The QDK's own tools (qpkg_encrypt adds the package checksum) next to qbuild.
    let qdk_bin = qbuild
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|share| share.parent().unwrap_or(share).join("bin"));
    let path = std::env::join_paths([Some(shim.clone()), qdk_bin].into_iter().flatten().chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))?;
    let out = root.join("target/qpkg/build");
    let _ = fs::remove_dir_all(&out);
    let output = Command::new(&qbuild)
        .current_dir(&stage)
        .env("PATH", path)
        .args(["--root", "."])
        .arg("--build-dir")
        .arg(&out)
        .output()
        .context("running qbuild")?;
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    eprint!("{log}");
    // qbuild exits 0 even when a step fails: never ship a half-built package.
    if !output.status.success() || log.contains("command not found") || log.contains("rror") {
        bail!("qbuild failed (see output above)");
    }

    let built = fs::read_dir(&out)?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "qpkg"))
        .context("qbuild produced no .qpkg")?;
    let name = format!("Gemello_{VERSION}_x86_64.qpkg");
    let dist = root.join("dist");
    fs::create_dir_all(&dist)?;
    fs::copy(&built, dist.join(&name))?;
    let hex: String = Sha256::digest(fs::read(dist.join(&name))?)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    fs::write(
        dist.join(format!("{name}.sha256")),
        format!("{hex}  {name}\n"),
    )?;
    fs::copy(
        src.join("icons/Gemello_80.gif"),
        dist.join("Gemello_80.gif"),
    )?;
    fs::copy(
        src.join("icons/Gemello_100.png"),
        dist.join("Gemello_100.png"),
    )?;
    fs::write(dist.join("repo.xml"), repo_xml(repo_url, &name))?;
    done(&format!(
        "{} ({:.1} MiB)\n  App Center repository: {} (add its URL in App Center > Settings > App Repository)",
        dist.join(&name).display(),
        fs::metadata(dist.join(&name))?.len() as f64 / 1048576.0,
        dist.join("repo.xml").display()
    ));
    Ok(())
}

/// App Center third-party repository, in the format used by community
/// repositories (Qnapclub, MyQNAP); to be validated on a real NAS.
fn repo_xml(base: &str, qpkg: &str) -> String {
    let base = if base.ends_with('/') {
        base.to_string()
    } else {
        format!("{base}/")
    };
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<plugins>
  <cachechk>{now}</cachechk>
  <item>
    <name>Gemello</name>
    <internalName>Gemello</internalName>
    <changeLog>See https://github.com/jeanpylone/gemello/releases</changeLog>
    <category>Utilities</category>
    <type>Utilities</type>
    <icon80>{base}Gemello_80.gif</icon80>
    <icon100>{base}Gemello_100.png</icon100>
    <description>Find twin files and folder trees on your NAS, computers and removable drives. Reversible clean-up plans, duplicates across machines, signed self-updates.</description>
    <fwVersion>4.3.0</fwVersion>
    <version>{VERSION}</version>
    <platform>
      <platformID>TS-NASX86</platformID>
      <location>{base}{qpkg}</location>
    </platform>
    <publishedDate>{date}</publishedDate>
    <maintainer>The Gemello contributors</maintainer>
    <developer>The Gemello contributors</developer>
    <forumLink>https://github.com/jeanpylone/gemello</forumLink>
    <language>English</language>
  </item>
</plugins>
"#,
        date = civil_date(now)
    )
}

/// `YYYY/MM/DD` from Unix seconds (no date crate needed).
fn civil_date(secs: u64) -> String {
    let z = (secs / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}/{m:02}/{d:02}")
}

fn host_triple() -> Result<String> {
    let out = Command::new("rustc").arg("-vV").output()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host: ").map(str::to_string))
        .context("cannot read host triple from `rustc -vV`")
}
