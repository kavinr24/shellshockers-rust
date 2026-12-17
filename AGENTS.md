# Agent Context — shellshockers-rust

## What this is

A Rust desktop client rewrite of Shell Shockers that speaks the live game protocol. First milestone: a headless Rust network client that joins a public game, performs the binary handshake, decodes live packets, and keeps the ping loop alive.

Full protocol notes and research live in the Obsidian vault at `shell-rust-obsidian/` (start with `Welcome.md`). Read `shell-rust-obsidian/10 Architecture/Network Protocol.md` before changing protocol code.

## Layout

- `src/` — Rust client (`buffer.rs`, `protocol.rs`, `session.rs`, `matchmaker.rs`, `game.rs`, `main.rs`)
- `tools/` — Python helpers: `capture_web.py`, `show_capture.py`, `explore_auth.py`, `get_session.py`
- `analysis/` — git-ignored raw captures, downloads, and `session.json`
- `shell-rust-obsidian/` — Obsidian vault with context and notes

## Current status

Milestone 1 works live: `cargo run -- --session analysis/session.json --seconds 15` joins a public match and decodes ~1,300+ packets with 0 errors. Matchmaker needs browser-like `Origin` + `User-Agent` headers (handled in `matchmaker::connect`). Next: outgoing actions/movement.

## Commands

```bash
cargo build
cargo test
python tools/get_session.py --out analysis/session.json   # fresh guest session via real browser login
cargo run -- --session analysis/session.json --seconds 20 # live join + decoded packet log
```

## Rules

- No cheat/exploit features. Normal client protocol only.
- Never commit `analysis/` contents, `session.json`, or `*.har`.
- Turnstile must be solved by the real browser flow; do not bypass it.
- Commit often (plain messages, no AI attribution footer — the user's git hook strips those). Do not push unless asked.
- Update the vault (protocol notes, roadmap, session log) when you learn or change something.
- The vault folder is `shell-rust-obsidian` (renamed from `shell-rust`).
