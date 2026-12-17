# Agent Context — shellshockers-rust

## What this is

A Rust desktop client rewrite of Shell Shockers that speaks the live game protocol and aims to become a direct desktop replica. The live network layer, world model, input/prediction, terminal fallback (`--play`) and a native 3D alpha (`--play3d`, wgpu + winit) are working. The 3D client renders live maps from manifest + `models/map.glb` (skipping child collider meshes), with mouse look, first-person viewmodel, top-down camera (`--topdown` / `M`), local wall collision, ack-replay prediction, remote players/name tags/items/effects, HUD, scoreboard, chat, death overlay and runtime map download. Next work: jump/vertical physics, real models, lightmap/audio, menus and replica polish.

Full protocol notes and research live in the Obsidian vault at `shell-rust-obsidian/` (start with `Welcome.md`). Read `shell-rust-obsidian/10 Architecture/Network Protocol.md` before changing protocol code and `shell-rust-obsidian/10 Architecture/Live 3D Client.md` before changing the renderer or live window.

## Layout

- `src/` — Rust client (`buffer.rs`, `protocol.rs`, `session.rs`, `matchmaker.rs`, `control.rs`, `world.rs`, `input.rs`, `collision.rs`, `prediction.rs`, `script.rs`, `terminal.rs`, `maps.rs`, `mapdata.rs`, `assets.rs`, `render.rs`, `live.rs`, `liveview.rs`, `guns.rs`, `game.rs`, `main.rs`, `scene.wgsl`, `overlay.wgsl`)
- `tools/` — Python helpers: `capture_web.py`, `show_capture.py`, `explore_auth.py`, `get_session.py`, `capture_play.py`, `capture_input_probe.py`, `capture_view_probe.py`, `capture_action_probe.py`, `extract_map_catalog.py`, `map_assets.py`
- `analysis/` — git-ignored raw captures, downloads, and `session.json`
- `shell-rust-obsidian/` — Obsidian vault with context and notes

## Current status

Milestone 1 works live: `cargo run -- --session analysis/session.json --seconds 15` joins a public match and decodes live packets. Matchmaker needs browser-like `Origin` + `User-Agent` headers (handled in `matchmaker::connect`). Guest sessions expire; refresh with `get_session.py`.

Milestone 2 active control works live: `requestRespawn`, `coords` key from the local `unique_id`, 30 Hz samples in `syncMe`, live `syncThem` layout `keys u8, keymask u8, yaw u24, pitch u16, scale u8`. Actions are live verified with `--script` (reload, swap, grenade, melee, chat request, pause, keepAlive). Prediction now uses measured speed 1.55 and rewinds/replays unacked inputs from ack `local_state_idx`; headless live test showed predErr 0.00-0.15 with 0 snaps (was 0.58-1.39). `--play` is a playable terminal alpha/fallback (user checked movement/look key release in Windows Terminal; not the focus now). Protocol notes: Spatula `metaGameState` payload is 12 bytes (a trailing `0x2f` is a separate packet); `syncMe` ack ammo is for the active slot and own swaps are not echoed. Map catalog `src/maps.rs` comes from `var oi=[...]` in `shellshock.js` (116 maps); `--list-maps` prints it, `--play-type 1 --map 64` creates a private game on that map (owner replies to `requestGameOptions` with default `gameOptions`).

Native 3D alpha (`--play3d`) is the main path: wgpu 0.20 + winit 0.30 window, shared `SharedLive` state with the Tokio network task, live manifest + `models/map.glb` prefab geometry with hemisphere ambient, tone mapping and fog, runtime HTTPS map manifest download/cache (`src/assets.rs`), remote eggs/beaks/items/tracers/explosions, detailed procedural guns for all seven primaries and the secondary Cluck 9mm (`src/guns.rs`, shown both as the first-person viewmodel and held by players in third person, with recoil, bob and muzzle flash), top-down camera (`--topdown` / `M`), full-map 2D overlay (`N`), bitmap-font HUD (HP/shield, ammo, scores, feed, ping/FPS, name tags), chat input, Tab scoreboard, death/disconnect panels, mouse capture, `P` unfocus/refocus without leaving the game and `open_spawn_yaw`. Local collision uses `src/collision.rs` (manifest cells, solid prefab suffixes, player radius 0.32). Live prediction lives in `LiveView.predictor` and is stepped by the window on every rendered frame with real frame time (`LocalPredictor::step_realtime`, substeps <= 1/120 s, history cap 1200); the network task closes each 30 Hz wire sample with `advance_sample` (sync tick uses Burst to keep 30 Hz average) and reconciles acks from `local_state_idx`, replaying unacked steps. Headless/terminal modes use the 30 Hz `step` path. The live window presents without vsync (Mailbox/Immediate, Fifo fallback) and paces itself with a 240 FPS frame limiter (sleep + short spin), with a 0.25 s FPS average in the HUD and a 2 s `[live] fps=... max_frame_ms=... predErr=... snaps=...` log line. Eye height is egg center + 0.22. Child meshes without `COLOR_0` are collider hulls and are not rendered (this removed the white strips/spots). `--game <link|code>` resolves a share link via matchmaker `joinGame` (browser `joinPrivateGame`) and the client prints `https://shellshock.io/#<id>` on start. Live verified: private map 64 movement/fire/reload/clean quit; public Teams game (13 players); uncached map 59 manifest fetch; top-down view, wall collision, lighting; two-client share-link join (2 players, 0 decode errors); 2D map overlay and P unfocus viewed in map 64 window; live window now logs 240 FPS steady (`max_frame_ms` ~4.3-6.6 ms after load) with `predErr` 0.00-0.10 and 0 snaps during movement; all seven primary guns and the Cluck 9mm viewed live in private map 64; 72 tests pass. `--render <dir>` + `--screenshot <path>` provide offline map screenshots; `--inspect-map-dir` prints stats.

Known gaps toward a direct replica: no jump/vertical physics or stairs handling (horizontal collision only), primitive egg shapes (`models/egg.glb` needs Draco decode; guns are detailed procedural models, not the official meshes), no lightmap/skybox decode, no audio, no menu/server browser/account UI, uppercase-only bitmap font, no real reload/scope/melee/grenade visuals or hit markers. Do not add enemy AI, bots, aimbots, wallhacks or pathfinding that alters live human players; normal client protocol only. Commit messages stay plain (no AI footer); do not push unless asked.

## Commands

```bash
cargo build
cargo test
python tools/get_session.py --out analysis/session.json   # fresh guest session via real browser login
cargo run -- --session analysis/session.json --seconds 20 # live join + decoded packet log
cargo run -- --session analysis/session.json --seconds 18 --move --yaw 0 --pitch 0 # respawn + live movement
cargo run --release -- --session analysis/session.json --play3d              # native 3D live window (main client)
cargo run --release -- --session analysis/session.json --region useast --play-type 1 --map 64 --game-type 2 --play3d --seconds 60 # private 3D map
cargo run --release -- --session analysis/session.json --region uswest --play-type 1 --map 64 --game-type 2 --play3d --topdown --seconds 40 # top-down start
cargo run --release -- --session analysis/session.json --game "https://shellshock.io/#game-code" --play3d # join share link or code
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

- No cheat/exploit/auto-play features (no enemy pathfinding, bots, aimbots or wallhacks on live human players). Normal client protocol only.
- Never commit `analysis/` contents, `session.json`, or `*.har`.
- Turnstile must be solved by the real browser flow; do not bypass it.
- Commit often (plain messages, no AI attribution footer — the user's git hook strips those). Do not push unless asked.
- Update the vault (protocol notes, roadmap, session log) when you learn or change something.
- The vault folder is `shell-rust-obsidian` (renamed from `shell-rust`).
