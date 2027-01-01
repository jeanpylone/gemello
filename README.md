# Gemello

**Find twin files *and* twin folder trees** — on your computer, your NAS or your removable drives.

Most duplicate finders compare files one by one and hand you a list of 40,000 lines.
Gemello reasons about **directory trees**: it tells you that `Photos/2019` is a copy of
`Backup/old/Photos-2019` (12 GB), that one folder is fully contained in another, or that
two folders share 92 % of their content — and shows it all on a visual map.

> 🚧 Early development (milestone M3: scanning, duplicate files, twin folders, the web UI and reversible clean-up plans work). See [`SPEC.md`](SPEC.md) for the design and roadmap.

## Highlights

- **Always up to date**: pick folders in the web UI; they are watched (inotify, FSEvents…)
  and changes are indexed as they happen, with a periodic rescan where watching cannot
  work (network shares, huge trees) and removable drives picked up when plugged in.
- **Twin folders**: identical or reorganised copies of whole trees, and folders
  **included** in bigger ones (renamed subsets, partial backups) — with a side-by-side
  comparison that matches files by content.
- **Duplication map**: a treemap coloured by how much of each folder exists elsewhere.
- **Across machines**: agents on a NAS or other computers send metadata and digests (a
  file's contents only when you open it) over pinned, mutually authenticated TLS; duplicates between machines are
  found and can be cleaned where the files live.
- **Safe, reversible clean-up**: reviewed plans, quarantine or hard links, byte-by-byte
  verification right before acting, undo, and a purge that re-checks every kept copy.
- **Built for big NAS volumes**: incremental rescans, bounded memory (10M+ files), static
  binaries, a QNAP package, a supervisor with signed self-updates and automatic rollback.
- **Similar photos**: the same picture resized, recompressed, rotated or lightly edited,
  found by perceptual fingerprints, with the best version highlighted.
- **16 languages**, picked from the browser (right-to-left included).
- **Zero-config network**: agents announce themselves on the LAN; pair with a short code.
- Search across every volume, thumbnails, empty folders.

## Building

Requirements: Rust (stable) and Node.js 24+. Everything goes through `cargo xtask`:

| Command | What it does |
|---|---|
| `cargo xtask build` | Web UI + release binary (`target/release/gemello`) |
| `cargo xtask run -- scan ~/Photos` | Build, then run `gemello` with arguments |
| `cargo xtask run -- serve` | Build, then start the hub: http://127.0.0.1:7460 |
| `cargo xtask dev` | Hub + UI with hot reload: http://localhost:5173 |
| `cargo xtask check` | rustfmt, clippy, tests, svelte-check (same as CI) |
| `cargo xtask fmt` | Format Rust and web sources |
| `cargo xtask dist [--target <triple>]` | Signed release (archive, manifest, signature) in `dist/` |
| `cargo xtask keygen` | Create the release signing key (secret stays in `~/.config/gemello/`) |
| `cargo xtask deb [--target <triple>]` | Debian/Ubuntu package (`dist/gemello_<v>_<arch>.deb`) |
| `cargo xtask apt-repo` | Signed APT repository from `dist/*.deb` (published on GitHub Pages) |
| `cargo xtask qpkg` | QNAP package (`dist/Gemello_<v>_x86_64.qpkg`) and App Center `repo.xml` |

A static Linux binary (`--target x86_64-unknown-linux-musl`, for Docker and NAS) needs a
musl C compiler for SQLite: `sudo apt install musl-tools`.

Docker / QNAP Container Station: see [`deploy/`](deploy/).

## Cleaning up

A **plan** keeps one copy of each twin folder / duplicate file and quarantines or
hard-links the others. Nothing changes until you apply it; every item is re-verified
(byte by byte) right before it moves, and a quarantine can be undone until purged.

```sh
gemello plan new --avoid /share/Backup --prefer /share/Photos   # build and review
gemello plan show 1
gemello plan apply 1      # quarantine (or --action hardlink when building)
gemello plan undo 1       # put everything back…
gemello plan purge 1      # …or free the space for good
```

The web UI does the same (*Plans* page) once *Allow changing files* is turned on in *Settings › System* (off by default: Gemello only reads your disks).

## Debian, Ubuntu, Raspberry Pi OS

From the APT repository (updates then come with `apt upgrade`):

```sh
sudo curl -fsSLo /usr/share/keyrings/gemello.gpg https://jeanpylone.github.io/gemello/gemello.gpg
echo "deb [signed-by=/usr/share/keyrings/gemello.gpg] https://jeanpylone.github.io/gemello stable main" \
  | sudo tee /etc/apt/sources.list.d/gemello.list
sudo apt update && sudo apt install gemello
```

Or download `gemello_<version>_amd64.deb` (or `_arm64.deb`) from the
[releases](https://github.com/jeanpylone/gemello/releases) and
`sudo apt install ./gemello_*.deb`. Then:

- **Desktop**: open *Gemello* from the applications menu — it starts the hub for your
  user (`systemctl --user`) and opens http://127.0.0.1:7460. Add your folders on the
  *Folders* page: they are scanned, then kept up to date by themselves.
- **Server / NAS**: choose hub or agent in `/etc/default/gemello`, then
  `sudo systemctl enable --now gemello` (runs as the `gemello` user; the pairing code
  or the access key is in `journalctl -u gemello`).

Build it yourself with `cargo xtask deb [--target aarch64-unknown-linux-musl]`.

## QNAP NAS

Install `Gemello_<version>_x86_64.qpkg` from App Center (*Install manually*), or add
the release's `repo.xml` as a third-party *App Repository* to get updates from App
Center. The package is not signed by QNAP yet: App Center must allow applications
without a digital signature.

The *Open* button in App Center shows the whole application; QTS administrators already
signed in open it without the access key (`QTS_SSO`). The NAS also shows its files to your
other machines: in Gemello on your computer, click *Pair* in Settings › Nodes, then accept
the request in Gemello on the NAS. Each machine fingerprints its own disks and only passes
on its own files.

To see your computer's files from the NAS as well, turn on *Show this machine's files to
other machines* in Settings › Nodes on the computer: the NAS then asks by itself, and you
accept on the computer. This opens port 7461 on the local network, for accepted machines only.

Tags, folder roles and “not a duplicate” then follow on both machines, the latest choice
winning; a box in Settings › Nodes turns this off.

Ports and first-time settings live in `gemello.conf` in the app folder. With
`INTERFACE=no`, the NAS only indexes its shares for another machine, which does the rest:
*Open* then shows a small page to approve machines and choose folders.

`gemello daemon` supervises it and installs signed updates of the program
itself (with rollback) when `UPDATE_SOURCE` points to a release feed.

## Running as a service

`gemello daemon` supervises the hub: health checks, automatic restarts, and signed
updates with a 60-second probation and automatic rollback. Drop releases built with
`cargo xtask dist` in a folder and point the daemon to it:

```sh
gemello daemon --source /path/to/releases   # updates offered in the web UI (System page)
gemello daemon --source … --auto-update     # or installed automatically
```

See [`deploy/systemd`](deploy/systemd/) and [`deploy/docker`](deploy/docker/).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

The Linux programs carry a small build of [FFmpeg](https://ffmpeg.org), under the LGPL 2.1 or later: see [THIRD-PARTY.md](THIRD-PARTY.md).
