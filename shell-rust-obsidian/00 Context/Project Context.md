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
- Active control milestone works live: `requestRespawn`, live 1.2 `coords` view encoder, 30 Hz `syncMe` samples (10 Hz sends), server `syncMe` acks and `syncThem` movement are decoded and logged.
- Action coverage works live: outgoing `swapWeapon`, `reload`, `melee`, `throwGrenade`, `chat`, `pause`, `switchTeam`, `changeCharacter`, `keepAlive`; incoming melee, swap, grenade, chat, streaks, balance, hitMeHardBoiled, all four `metaGameState` variants. `src/world.rs` builds a live world model and JSON snapshot (`--dump-state`).
- **Playable terminal alpha** (`--play`): crossterm raw-mode screen with HUD, radar, scoreboard, feed, chat, keyboard movement/look/fire/reload/swap/grenade/melee/pause/respawn. Logic is unit tested (44 tests) and underlying actions are live verified by scripts; the actual interactive terminal screen has not yet been visually checked by the author.
- Live 1.2 protocol corrections: Spatula `metaGameState` payload is 12 bytes (a trailing `0x2f` in some frames is a separate packet); `syncMe` ack reports ammo for the active weapon slot, and the server does not echo our own swap, so the client switches after two acks.
- Map catalog: 116 live maps extracted into `src/maps.rs` from `var oi=[...]`; `map_idx` indexes it directly. Verified live `map_idx=59` → "Maze Runner Eggsmas"; `--list-maps` prints it, `--play-type 1 --map 64` created a private Mud Gulch Eggsmas game live (owner, 0 decode errors).
- Private-game owner flow: server sends `0x12 requestGameOptions`; client replies with `gameOptions` (`10 04 04 04 00` + 7 zero bytes); live verified.
- Map asset pipeline groundwork: `tools/map_assets.py` downloads manifest/lightmap/GLB; `src/mapdata.rs` parses live manifest placements (`SPECIAL.spawn-*`, `SPECIAL.spatula.none`, prefab keys) and `models/map.glb` prefab kit (1,047 prefabs, 172,939 verts, 103,479 tris on map 64). `--inspect-map-dir` prints parsed stats.
- Matchmaker needs browser-like `Origin` and `User-Agent` headers; without them it closes the socket with code 4444. Guest sessions expire; refresh with `tools/get_session.py`. Occasional `findGame` joins close with 4012 (game destroyed); retrying or using `--region useast` works.
- Not started: native 3D renderer/audio, mouse aim, menus, full physics/game-mode rules, account/services UI, embedded auth flow.

## Repo layout

| Path | Purpose |
| --- | --- |
| `Cargo.toml`, `src/` | Rust client crate (`game`, `world`, `input`, `prediction`, `script`, `terminal`, `maps`, `mapdata`, ...) |
| `tools/` | Python analysis/session helpers and `extract_map_catalog.py` |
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

# playable terminal mode (HUD/radar/chat/scoreboard; Esc quits)
cargo run --release -- --session analysis/session.json --play

# timed live action script + snapshot
cargo run -- --session analysis/session.json --region useast --seconds 17 --keepalive 3 \
  --script "wait 1.5; respawn; wait 1.5; yaw 0.45; hold wf 0.8; reload; wait 2; swap 1; fire 0.5; grenade 0.5; melee; chat gg" \
  --dump-state analysis/script_snapshot.json

# regenerate map catalog from downloaded live shellshock.js
python tools/extract_map_catalog.py analysis/raw/shellshock.js --rust src/maps.rs

# list maps / create private game on map 64
cargo run -- --list-maps
cargo run -- --play-type 1 --map 64 --region useast --seconds 8 --control --move

# download and inspect map assets for the renderer
python tools/map_assets.py --map 64 --out analysis/maps/map64
cargo run -- --inspect-map-dir analysis/maps/map64

# re-capture browser traffic
python tools/capture_web.py "https://shellshock.io/" --seconds 8 --click "button.play-button" --wait-after-click 25 --out analysis/captures/gamejoin.json
python tools/show_capture.py analysis/captures/gamejoin.json --ws --frames 12
```

## Linked notes

[[Architecture]] · [[Network Protocol]] · [[Input and Prediction]] · [[Playable Terminal Client]] · [[Map Catalog]] · [[Wire Captures]] · [[Live Engine and WASM]] · [[Roadmap]] · [[2026-12-16]]
