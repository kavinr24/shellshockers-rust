# shellshockers-rust

A Rust desktop-client rewrite of Shell Shockers, built to speak the real live network protocol for speed.

## Status

Milestone 1 is working live: headless Rust network client — guest session → matchmaker region pings → `gameFound` → game server handshake (`joinGame`, `clientReady`, `eventModifier`) → 1 s ping loop → live packet decoding.

Milestone 2 active control is working live too: `requestRespawn`, live 1.2 `coords` view encoding, and 30 Hz movement samples sent in `syncMe` every 100 ms. Actions work live: reload, swap, grenade, melee, chat request, pause, keepAlive. `src/world.rs` builds a live world model and JSON snapshot; `src/maps.rs` maps `map_idx` to the 116 live maps.

**Playable terminal alpha:** `cargo run --release -- --session analysis/session.json --play` opens a crossterm screen with HUD, radar, scoreboard, feed, chat, and live keyboard controls (WASD, Space, V scope, J fire, R reload, E swap, Q grenade, F melee, P pause, arrows look, T/Space respawn, Enter chat, Esc quit). Underlying input/actions are live verified by timed scripts; the interactive terminal screen still needs a manual look in a real terminal. Native 3D rendering and mouse aim are next.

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

# 3. Playable terminal mode (Esc quits; needs an interactive terminal)
cargo run --release -- --session analysis/session.json --play

# 4. Timed live action script + world snapshot
cargo run -- --session analysis/session.json --region useast --seconds 17 --keepalive 3 \
  --script "wait 1.5; respawn; wait 1.5; yaw 0.45; hold wf 0.8; reload; wait 2; swap 1; fire 0.5; grenade 0.5; melee; chat gg" \
  --dump-state analysis/script_snapshot.json
```

Options: `--region uswest`, `--game-type 2` (0 FFA, 1 Teams, 2 Spatula, 3 KOTC), `--play-type 1 --map 64` (create private on a catalog map), `--list-maps`, `--inspect-map-dir <dir>`, `--name <name>`, `--list-regions`, `--play` (terminal HUD/controls), `--control` (respawn + `syncMe`), `--move` (hold W; implies `--control`), `--yaw <rad>`, `--pitch <rad>`, `--script <commands>` (implies `--control`), `--keepalive <secs>`, `--dump-state <path>`.

Map data for the upcoming renderer: `python tools/map_assets.py --map 64 --out analysis/maps/map64` downloads the live map manifest, lightmap and shared prefab GLB; `cargo run -- --inspect-map-dir analysis/maps/map64` parses them in Rust (placements, spawn markers, prefab names/bounds).

Play controls: `WASD` move, `Space` jump / respawn when dead, `V` scope, `J` hold fire, `R` reload, `E` swap weapon, `Q` grenade, `F` melee, `P` pause, arrows look, `T` respawn when dead, `Enter` chat, `Esc`/`Ctrl+C` quit. A terminal of at least 80x24 is recommended.

## Tools

- `tools/capture_web.py` — capture HTTP/WebSocket traffic from a page in Chrome (Playwright).
- `tools/show_capture.py` — print WebSocket frames / interesting HTTP from a capture.
- `tools/get_session.py` — open the site, click Play, save the guest session fields from services auth.
- `tools/explore_auth.py` — inspect the Firebase/services auth replies.
- `tools/capture_action_probe.py`, `tools/capture_input_probe.py`, `tools/capture_view_probe.py`, `tools/capture_play.py` — live browser probes for actions, input, view and play flow.
- `tools/extract_map_catalog.py` — regenerate `src/maps.rs` from `var oi=[...]` in the live `shellshock.js` (`--json` prints the catalog).
- `tools/map_assets.py` — download and inspect a map manifest, lightmap and `models/map.glb` prefab kit for the renderer.

Raw captures and `analysis/session.json` are git-ignored. Do not commit session data or HAR files.

## Layout

- `src/` — Rust client (`buffer`, `protocol`, `session`, `matchmaker`, `control`, `world`, `input`, `prediction`, `script`, `terminal`, `maps`, `mapdata`, `game`, `main`).
- `shell-rust-obsidian/` — context notes, protocol reference, input/prediction notes, playable client notes, map catalog, engine research, wire captures, roadmap, session logs.
