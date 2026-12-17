# Project Context

## Goal

Rewrite Shell Shockers as a desktop client in Rust that uses the same live network protocol as the web game. The aim is a faster, native-feeling client with the same public matches, servers and accounts.

## Scope for the first version

The smallest useful version is a **headless Rust network client** that:

1. Loads a guest session created by the official web login.
2. Connects to the matchmaker, lists regions, measures ping and finds a public game.
3. Connects to the game server, does the `joinGame` handshake, sends `clientReady` and keeps the ping loop alive.
4. Decodes the live binary packets and prints game state (players, spawns, shots, deaths, chat, movement summaries).

Rendering, input, physics and UI come after the network layer is reliable.

## Rules

- No cheat or exploit features (no aimbot, wallhack, packet tampering, bot spam). This is a client rewrite, not a cheat tool.
- Guest sessions come from the normal web login in a real browser. `tools/get_session.py` clicks Play and saves the session returned by the services WebSocket. Do not bypass Cloudflare Turnstile.
- Never commit `analysis/session.json`, HAR files or raw captures. They can contain session identifiers and are git-ignored.
- Commit often with clear messages. Do not push unless asked.
- Update this vault when findings or plans change.

## Current status (2026-12-16)

- Live network analysis done: matchmaker, region probe, services auth and a full live game connection were captured.
- Python tools exist for capture, inspection and guest session bootstrap.
- Rust crate `shellshockers-rs` joins a live public game: matchmaker region list + ping probes + `gameFound`, binary `joinGame` handshake, `clientReady` + `eventModifier`, 1 s ping loop and live packet decoding.
- Active control milestone works live: `requestRespawn`, live 1.2 `coords` view encoder, 30 Hz `syncMe` samples (10 Hz sends), server `syncMe` acks and `syncThem` movement are decoded and logged. Verified 2026-12-16 with `--move --yaw 0 --pitch 0`: server moved player #14 forward until blocked, then after death auto-respawned and moved again.
- Matchmaker needs browser-like `Origin` and `User-Agent` headers; without them it closes the socket with code 4444. Guest sessions expire; refresh with `tools/get_session.py`.
- Not started: rendering, interactive input, local prediction, combat actions (fire/reload/grenade/melee/chat), full world model, menus, full game-mode coverage.

## Repo layout

| Path | Purpose |
| --- | --- |
| `Cargo.toml`, `src/` | Rust client crate |
| `tools/` | Python analysis and session helpers (Playwright, websockets) |
| `analysis/` | Local raw captures, downloads, `session.json` (git-ignored) |
| `shell-rust-obsidian/` | Obsidian vault with context and protocol notes |

## Commands

```bash
# build and test
cargo build
cargo test

# get a fresh guest session from a real browser login
python tools/get_session.py --out analysis/session.json

# run the Rust client against live servers
cargo run -- --session analysis/session.json --seconds 20

# live movement test (respawn + 30 Hz syncMe, hold W)
cargo run -- --session analysis/session.json --seconds 18 --move --yaw 0 --pitch 0

# re-capture browser traffic
python tools/capture_web.py "https://shellshock.io/" --seconds 8 --click "button.play-button" --wait-after-click 25 --out analysis/captures/gamejoin.json
python tools/show_capture.py analysis/captures/gamejoin.json --ws --frames 12
```

## Linked notes

[[Architecture]] · [[Network Protocol]] · [[Wire Captures]] · [[Roadmap]] · [[2026-12-16]]
