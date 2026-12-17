# Agent Context — shellshockers-rust

## What this is

A Rust desktop client rewrite of Shell Shockers that speaks the live game protocol and aims to become a direct desktop replica. The live network layer, world model, input/prediction, terminal fallback (`--play`) and a native 3D alpha (`--play3d`, wgpu + winit) are working. The 3D client renders live maps from manifest + `models/map.glb`, with mouse look, first-person viewmodel, remote players/name tags/items/effects, HUD, scoreboard, chat, death overlay and runtime map download. Next work: collision/physics, real models, lightmap/audio, menus and replica polish.

Full protocol notes and research live in the Obsidian vault at `shell-rust-obsidian/` (start with `Welcome.md`). Read `shell-rust-obsidian/10 Architecture/Network Protocol.md` before changing protocol code and `shell-rust-obsidian/10 Architecture/Live 3D Client.md` before changing the renderer or live window.

## Layout

- `src/` — Rust client (`buffer.rs`, `protocol.rs`, `session.rs`, `matchmaker.rs`, `control.rs`, `world.rs`, `input.rs`, `prediction.rs`, `script.rs`, `terminal.rs`, `maps.rs`, `mapdata.rs`, `assets.rs`, `render.rs`, `live.rs`, `liveview.rs`, `game.rs`, `main.rs`, `scene.wgsl`, `overlay.wgsl`)
- `tools/` — Python helpers: `capture_web.py`, `show_capture.py`, `explore_auth.py`, `get_session.py`, `capture_play.py`, `capture_input_probe.py`, `capture_view_probe.py`, `capture_action_probe.py`, `extract_map_catalog.py`, `map_assets.py`
- `analysis/` — git-ignored raw captures, downloads, and `session.json`
- `shell-rust-obsidian/` — Obsidian vault with context and notes

## Current status

Milestone 1 works live: `cargo run -- --session analysis/session.json --seconds 15` joins a public match and decodes live packets. Matchmaker needs browser-like `Origin` + `User-Agent` headers (handled in `matchmaker::connect`). Guest sessions expire; refresh with `get_session.py`.

Milestone 2 active control works live: `requestRespawn`, `coords` key from the local `unique_id`, 30 Hz samples in `syncMe`, live `syncThem` layout `keys u8, keymask u8, yaw u24, pitch u16, scale u8`. Actions are live verified with `--script` (reload, swap, grenade, melee, chat request, pause, keepAlive). `--play` is a playable terminal alpha/fallback (user checked movement/look key release in Windows Terminal; not the focus now). Protocol notes: Spatula `metaGameState` payload is 12 bytes (a trailing `0x2f` is a separate packet); `syncMe` ack ammo is for the active slot and own swaps are not echoed. Map catalog `src/maps.rs` comes from `var oi=[...]` in `shellshock.js` (116 maps); `--list-maps` prints it, `--play-type 1 --map 64` creates a private game on that map (owner replies to `requestGameOptions` with default `gameOptions`).

Native 3D alpha (`--play3d`) is the main path: wgpu 0.20 + winit 0.30 window, shared `SharedLive` state with the Tokio network task, live manifest + `models/map.glb` prefab geometry with vertex-colour lighting/fog, runtime HTTPS map manifest download/cache (`src/assets.rs`), remote eggs/beaks/guns/items/tracers/explosions, first-person EggK-47 viewmodel, bitmap-font HUD (HP/shield, ammo, scores, feed, ping/FPS, name tags), chat input, Tab scoreboard, death/disconnect panels, mouse capture, camera smoothing and `open_spawn_yaw`. Live verified: private map 64 movement/fire/reload/clean quit; public Teams game (13 players, scoreboard, death overlay, 0 decode errors); uncached map 59 manifest fetch (1,026 prefabs, 302,417 tris). `--render <dir>` + `--screenshot <path>` provide offline map screenshots; `--inspect-map-dir` prints stats. 57 tests pass.

Known gaps toward a direct replica: no local map collision/jump arc (server snaps near walls), primitive egg/weapon shapes (no `models/egg.glb` yet), no lightmap/skybox decode (white strips on some prefab parts), no audio, no menu/server browser/account UI, uppercase-only bitmap font, no real reload/scope/melee/grenade visuals or hit markers. Commit messages stay plain (no AI footer); do not push unless asked.

## Commands

```bash
cargo build
cargo test
python tools/get_session.py --out analysis/session.json   # fresh guest session via real browser login
cargo run -- --session analysis/session.json --seconds 20 # live join + decoded packet log
cargo run -- --session analysis/session.json --seconds 18 --move --yaw 0 --pitch 0 # respawn + live movement
cargo run --release -- --session analysis/session.json --play3d              # native 3D live window (main client)
cargo run --release -- --session analysis/session.json --region useast --play-type 1 --map 64 --game-type 2 --play3d --seconds 60 # private 3D map
cargo run --release -- --session analysis/session.json --play                 # terminal fallback
./target/release/shellshockers-rs.exe --render analysis/maps/map64 --screenshot analysis/map64.png --camera 7,4,2,1.57,0 # offline map shot
cargo run -- --session analysis/session.json --region useast --seconds 17 --keepalive 3 \
  --script "wait 1.5; respawn; wait 1.5; yaw 0.45; hold wf 0.8; reload; wait 2; swap 1; fire 0.5; grenade 0.5; melee; chat gg"
python tools/extract_map_catalog.py analysis/raw/shellshock.js --rust src/maps.rs  # refresh maps
cargo run -- --list-maps                                                      # print map catalog
cargo run -- --play-type 1 --map 64 --region useast --seconds 8 --control --move # private map test
python tools/map_assets.py --map 64 --out analysis/maps/map64                  # fetch map assets
cargo run -- --inspect-map-dir analysis/maps/map64                             # parse manifest + GLB
```

## Rules

- No cheat/exploit features. Normal client protocol only.
- Never commit `analysis/` contents, `session.json`, or `*.har`.
- Turnstile must be solved by the real browser flow; do not bypass it.
- Commit often (plain messages, no AI attribution footer — the user's git hook strips those). Do not push unless asked.
- Update the vault (protocol notes, roadmap, session log) when you learn or change something.
- The vault folder is `shell-rust-obsidian` (renamed from `shell-rust`).
