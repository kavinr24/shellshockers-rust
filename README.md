# shellshockers-rust

A Rust desktop-client rewrite of Shell Shockers, built to speak the real live network protocol for speed.

## Status

Milestone 1 is working live: headless Rust network client — guest session → matchmaker region pings → `gameFound` → game server handshake (`joinGame`, `clientReady`, `eventModifier`) → 1 s ping loop → live packet decoding.

Verified 2026-12-16: joined public Spatula matches, decoded 1,380 packets from 1,333 frames in 15 s with 0 decode errors (~21 ms ping). Rendering, input and outgoing actions are next.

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

Options: `--region uswest`, `--game-type 2` (0 FFA, 1 Teams, 2 Spatula, 3 KOTC), `--name <name>`, `--list-regions`.

## Tools

- `tools/capture_web.py` — capture HTTP/WebSocket traffic from a page in Chrome (Playwright).
- `tools/show_capture.py` — print WebSocket frames / interesting HTTP from a capture.
- `tools/get_session.py` — open the site, click Play, save the guest session fields from services auth.
- `tools/explore_auth.py` — inspect the Firebase/services auth replies.

Raw captures and `analysis/session.json` are git-ignored. Do not commit session data or HAR files.

## Layout

- `src/` — Rust client (`buffer`, `protocol`, `session`, `matchmaker`, `game`).
- `shell-rust-obsidian/` — context notes, protocol reference, wire captures, roadmap, session logs.
