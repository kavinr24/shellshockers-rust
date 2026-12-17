# shellshockers-rust

A Rust desktop-client rewrite of Shell Shockers, built to speak the real live network protocol for speed.

## Status

Milestone 1 is working live: headless Rust network client — guest session → matchmaker region pings → `gameFound` → game server handshake (`joinGame`, `clientReady`, `eventModifier`) → 1 s ping loop → live packet decoding.

Milestone 2 active control is working live too: `requestRespawn`, live 1.2 `coords` view encoding, and 30 Hz movement samples sent in `syncMe` every 100 ms. Actions work live: reload, swap, grenade, melee, chat request, pause, keepAlive. `src/world.rs` builds a live world model and JSON snapshot; `src/maps.rs` maps `map_idx` to the 116 live maps.

**Native 3D live alpha (main client):** `cargo run --release -- --session analysis/session.json --play3d` opens a wgpu/winit window that joins a live match, loads the live map from the manifest and shared `models/map.glb` prefab kit, and renders it with vertex-colour lighting, tone mapping, hemisphere ambient and fog. It includes mouse capture/look, detailed first-person gun models for all seven primaries and the secondary Cluck 9mm (players also hold them in third person), a top-down camera (`M` or `--topdown`), local wall collision, render-frame local prediction with server-ack replay (no vsync, 240 FPS cap), a full-map 2D overlay (`N`), remote eggs/name tags/items/beams/explosions, crosshair, HP/shield/ammo HUD, kill feed, chat input, Tab scoreboard, death overlay and runtime map download/cache. `P` releases/recaptures the mouse without leaving the game. `--game <link|code>` joins a share link, and the client prints its own share link on start. Verified live on private map 64 (Mud Gulch Eggsmas), a public Teams game on map 64 (13 players), uncached map 59 (Maze Runner Eggsmas, fetched at runtime), and a two-client link join.

**Playable terminal alpha (fallback):** `cargo run --release -- --session analysis/session.json --play` opens a crossterm screen with HUD, radar, scoreboard, feed, chat, and live keyboard controls. Movement/look and key release were tested in Windows Terminal. The end goal is a direct desktop replica of the game; the terminal stays as tooling/fallback.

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

# 3. Native 3D live game window (public match; click to capture mouse, Esc to release/close)
cargo run --release -- --session analysis/session.json --play3d

# 4. Native 3D private game on a chosen map
cargo run --release -- --session analysis/session.json --region useast \
  --play-type 1 --map 64 --game-type 2 --play3d --seconds 60

# 4b. Start in top-down camera view (or press M in game to toggle)
cargo run --release -- --session analysis/session.json --region useast \
  --play-type 1 --map 64 --game-type 2 --play3d --topdown --seconds 60

# 4c. Join a game from a share link or game code
cargo run --release -- --session analysis/session.json --game "https://shellshock.io/#some-game-code" --play3d

# 5. Offline map viewer / screenshot
./target/release/shellshockers-rs.exe --render analysis/maps/map64 --screenshot analysis/map64.png --camera 7,4,2,1.57,0

# 6. Playable terminal mode (fallback; Esc quits; needs an interactive terminal)
cargo run --release -- --session analysis/session.json --play

# 7. Timed live action script + world snapshot
cargo run -- --session analysis/session.json --region useast --seconds 17 --keepalive 3 \
  --script "wait 1.5; respawn; wait 1.5; yaw 0.45; hold wf 0.8; reload; wait 2; swap 1; fire 0.5; grenade 0.5; melee; chat gg" \
  --dump-state analysis/script_snapshot.json
```

Options: `--region uswest`, `--game <link|code>` (join a share link such as `https://shellshock.io/#code` or a plain code), `--game-type 2` (0 FFA, 1 Teams, 2 Spatula, 3 KOTC), `--play-type 1 --map 64` (create private on a catalog map), `--list-maps`, `--inspect-map-dir <dir>`, `--name <name>`, `--list-regions`, `--play3d` (native 3D window), `--topdown` (start in top-down view; implies `--play3d`), `--play` (terminal HUD/controls), `--render <dir>`, `--screenshot <path>`, `--camera x,y,z,yaw,pitch`, `--control` (respawn + `syncMe`), `--move` (hold W; implies `--control`), `--yaw <rad>`, `--pitch <rad>`, `--script <commands>` (implies `--control`), `--keepalive <secs>`, `--dump-state <path>`.

3D controls: click the window to capture the mouse. `WASD` move, `Space` jump / respawn when dead, LMB or `J` fire, `R` reload, `E` / `1` / `2` swap or pick weapon, `Q` grenade, `F` melee, `V` hold scope, `M` toggle top-down camera, `N` toggle the full 2D map, `Tab` hold scoreboard, `Enter` chat, `P` release/recapture the mouse without leaving the game (the game stays connected), `Esc` releases the mouse first then closes the window. In top-down view mouse X turns aim and movement follows the camera; mouse Y is ignored. With `--seconds N` the network task disconnects after N seconds; close the window manually when done.

The client prints `[match] share link: https://shellshock.io/#<game-code>` when it starts. Use that link or code with `--game` to join the same match.

Map assets: the 3D client downloads and caches map manifests under `analysis/maps/<idx>_<filename>/` and reuses a cached `models/map.glb` prefab kit. For offline work, `python tools/map_assets.py --map 64 --out analysis/maps/map64` downloads manifest, lightmap and GLB; `cargo run -- --inspect-map-dir analysis/maps/map64` parses them in Rust.

Terminal play controls (fallback): `WASD` move, `Space` jump / respawn when dead, `V` scope, `J` hold fire, `R` reload, `E` swap weapon, `Q` grenade, `F` melee, `P` pause, arrows look, `T` respawn when dead, `Enter` chat, `Esc`/`Ctrl+C` quit. A terminal of at least 80x24 is recommended.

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

- `src/` — Rust client (`buffer`, `protocol`, `session`, `matchmaker`, `control`, `world`, `input`, `collision`, `prediction`, `script`, `terminal`, `maps`, `mapdata`, `assets`, `render`, `live`, `liveview`, `guns`, `game`, `main`, plus shaders `scene.wgsl`, `overlay.wgsl`).
- `shell-rust-obsidian/` — context notes, protocol reference, input/prediction notes, live 3D client and terminal notes, map catalog, engine research, wire captures, roadmap, session logs.
