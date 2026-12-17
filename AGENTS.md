# Agent Context — shellshockers-rust

## What this is

A Rust desktop client rewrite of Shell Shockers that speaks the live game protocol. Milestone 1: headless Rust network client joins a public game, performs the binary handshake, decodes live packets, and keeps the ping loop alive. Milestone 2 (in progress): outgoing player control — respawn, live `coords` view encoding, 30 Hz `syncMe` movement samples.

Full protocol notes and research live in the Obsidian vault at `shell-rust-obsidian/` (start with `Welcome.md`). Read `shell-rust-obsidian/10 Architecture/Network Protocol.md` before changing protocol code.

## Layout

- `src/` — Rust client (`buffer.rs`, `protocol.rs`, `session.rs`, `matchmaker.rs`, `control.rs`, `game.rs`, `main.rs`)
- `tools/` — Python helpers: `capture_web.py`, `show_capture.py`, `explore_auth.py`, `get_session.py`, `capture_play.py`, `capture_input_probe.py`, `capture_view_probe.py`
- `analysis/` — git-ignored raw captures, downloads, and `session.json`
- `shell-rust-obsidian/` — Obsidian vault with context and notes

## Current status

Milestone 1 works live: `cargo run -- --session analysis/session.json --seconds 15` joins a public match and decodes live packets. Matchmaker needs browser-like `Origin` + `User-Agent` headers (handled in `matchmaker::connect`). Guest sessions expire; refresh with `get_session.py`.

Milestone 2 active control works live: `cargo run -- --session analysis/session.json --seconds 18 --move --yaw 0.785 --pitch 0.09` sends `requestRespawn`, derives the `coords` key from the local `unique_id`, sends 30 Hz samples in `syncMe` every 100 ms, and the live server moves the player and broadcasts the accepted view/keys (second live run: 211 packets, 0 decode errors). Live 1.2 `syncThem` sample layout: `keys u8, keymask u8, yaw u24, pitch u16, scale u8`. Next: interactive camera/input, local prediction, combat actions.

## Commands

```bash
cargo build
cargo test
python tools/get_session.py --out analysis/session.json   # fresh guest session via real browser login
cargo run -- --session analysis/session.json --seconds 20 # live join + decoded packet log
cargo run -- --session analysis/session.json --seconds 18 --move --yaw 0 --pitch 0 # respawn + live movement
```

## Rules

- No cheat/exploit features. Normal client protocol only.
- Never commit `analysis/` contents, `session.json`, or `*.har`.
- Turnstile must be solved by the real browser flow; do not bypass it.
- Commit often (plain messages, no AI attribution footer — the user's git hook strips those). Do not push unless asked.
- Update the vault (protocol notes, roadmap, session log) when you learn or change something.
- The vault folder is `shell-rust-obsidian` (renamed from `shell-rust`).
