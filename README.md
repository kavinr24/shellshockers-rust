# shellshockers-rust

A Rust desktop-client rewrite of Shell Shockers, built to speak the real live network protocol for speed.

## Status

Milestone 1 is working live: headless Rust network client — guest session → matchmaker region pings → `gameFound` → game server handshake (`joinGame`, `clientReady`, `eventModifier`) → 1 s ping loop → live packet decoding.

Milestone 2 active control is working live too: `requestRespawn`, live 1.2 `coords` view encoding, and 30 Hz movement samples sent in `syncMe` every 100 ms. Verified 2026-12-16 with `--move`: joined Spatula matches, respawned, and the server moved the player in the requested view direction; own `syncThem` echoed the accepted keys and view (`yaw=0.79 pitch=0.09` on the second run, 211 packets, 0 decode errors). Rendering and interactive input are next.

Research and protocol notes are in the Obsidian vault: `shell-rust-obsidian/` (start at `Welcome.md`).
Agent/project context for coding tools: `AGENTS.md`.

## Quick start

Rust 1.99+ and Python 3 (with `playwright`, `websockets`, `requests`) are needed for the tools.

```bash
# 1. Get a fresh guest session using the official web login in Chrome
python tools/get_session.py --out analysis/session.json

# 2. Build and run the Rust client
cargo build
cargo run -- --session analysis/session.json --seconds 20
```

Options: `--region uswest`, `--game-type 2` (0 FFA, 1 Teams, 2 Spatula, 3 KOTC), `--name <name>`, `--list-regions`, `--control` (respawn + `syncMe`), `--move` (hold W; implies `--control`), `--yaw <rad>`, `--pitch <rad>`.

## Tools

- `tools/capture_web.py` — capture HTTP/WebSocket traffic from a page in Chrome (Playwright).
- `tools/show_capture.py` — print WebSocket frames / interesting HTTP from a capture.
- `tools/get_session.py` — open the site, click Play, save the guest session fields from services auth.
- `tools/explore_auth.py` — inspect the Firebase/services auth replies.

Raw captures and `analysis/session.json` are git-ignored. Do not commit session data or HAR files.

## Layout

- `src/` — Rust client (`buffer`, `protocol`, `session`, `matchmaker`, `control`, `game`).
- `shell-rust-obsidian/` — context notes, protocol reference, wire captures, roadmap, session logs.
