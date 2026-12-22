# Gemello

**Find twin files *and* twin folder trees** — on your computer, your NAS or your removable drives.

Most duplicate finders compare files one by one and hand you a list of 40,000 lines.
Gemello reasons about **directory trees**: it tells you that `Photos/2019` is a copy of
`Backup/old/Photos-2019` (12 GB), that one folder is fully contained in another, or that
two folders share 92 % of their content — and shows it all on a visual map.

> 🚧 Early development (milestone M2: scanning, duplicate files, twin folders and the web UI work). See [`SPEC.md`](SPEC.md) for the design and roadmap.

## Highlights (planned)

- **Twin folders**: identical, included or similar trees (Merkle digests + MinHash).
- **Built for NAS**: a small agent runs where the data lives; only metadata and hashes travel.
- **Offline catalog**: removable drives stay searchable once unplugged.
- **Safe actions**: reviewed plans, quarantine, hardlinks, byte-by-byte verification, undo.
- **Scales to 10M+ files**, incremental rescans, a single static binary with an embedded web UI.

## Building

Requirements: Rust (stable) and Node.js 24+.

```sh
cd web && npm install && npm run build && cd ..   # web UI, embedded in the binary
cargo build --release
./target/release/gemello serve                    # http://127.0.0.1:7460
```

For UI work, run `gemello serve` and `npm run dev` in `web/` (requests to `/api` are proxied).

Docker / QNAP Container Station: see [`deploy/`](deploy/).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
