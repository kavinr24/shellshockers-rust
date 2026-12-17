# Roadmap

## M0 — Research and tooling (done)

- [x] Open the live game in Chrome and capture HTTP + WebSocket traffic.
- [x] Map matchmaker JSON (`regionList`, ping probe, `findGame`, `gameFound`).
- [x] Map services auth and guest session fields.
- [x] Decode the binary encoding and core game opcodes.
- [x] Parse a 2,648-byte stacked frame completely (15 addPlayer + 28 spawnItem).
- [x] Capture tools and guest session helper.

## M1 — Rust headless client joins a live game (done)

- [x] Protocol buffer reader/writer with unit tests.
- [x] CommCode table and stacked-frame decoder.
- [x] Session loader.
- [x] Matchmaker: region list, ping probes, findGame.
- [x] Game socket: socketReady → joinGame → gameJoined → clientReady → ping loop.
- [x] Decode live packets and print player/event summary.
- [x] Run live and confirm a full join + decoded traffic: 1,380 packets from 1,333 frames in 15 s, 0 decode errors, ~21 ms ping (2026-12-16).

## M2 — Movement and player control (done)

- [x] Action module (`src/control.rs`): keymask, `requestRespawn`, `syncMe` builder.
- [x] `syncMe` outgoing packets with live `coords` view encoder and per-player key from own `unique_id`.
- [x] `requestRespawn` / `respawn` flow with automatic retry after death.
- [x] Decode live `syncThem` samples: keys, keymask, yaw24, pitch16, scale.
- [x] Live verify movement: server accepted view/keys and moved player #14 forward until blocked (2026-12-16).
- [x] Local movement input (`PlayerInput`), view state, queued one-shot actions and 30 Hz samples (`src/input.rs`).
- [x] Local prediction basics (`LocalPredictor`): dead reckoning, blend/snap reconciliation (`src/prediction.rs`).
- [x] Timed input/action scripts (`ScriptRunner`, `--script`) with live verification.
- [x] KeepAlive timer (optional `--keepalive`, default 5 s in `--play`) and chat action.
- [x] Decode `syncMe` ack ammo, `syncAmmo`-related active-slot behavior, `gameAction`, `gameOptions`, shell streaks, `hitMeHardBoiled`.

## M2.5 — Playable terminal alpha (done, fallback)

- [x] `--play` mode with crossterm raw screen, HUD, radar, scoreboard, feed, chat input, keyboard controls.
- [x] Manual respawn after death, auto-respawn on join, local chat echo, 80-char chat limit.
- [x] Pure `render_frame`/`handle_key` tests and live headless checks of all actions.
- [x] User tested movement and look in Windows Terminal: keys moved/looked and stopped on release (full HUD/chat not reviewed; client now focuses on the native 3D window).

## M3 — Combat and actions (done for live protocol)

- [x] Outgoing `fire` (held `KEY_FIRE` + `shots=1` in `syncMe` samples).
- [x] Outgoing `swapWeapon`, `reload`, `throwGrenade`, `melee`, `chat`, `pause`, `keepAlive`.
- [x] Outgoing `switchTeam`, `changeCharacter`, `requestRespawn`.
- [x] Decode all live server packets seen in captures, including `metaGameState` all modes, `hitMeHardBoiled`, `beginShellStreak`, `endShellStreak`, `updateBalance`.
- [x] Fix Spatula `metaGameState` 12-byte payload vs trailing `0x2f` packet; fix active-slot ammo acks with two-ack pending swap.
- [x] Private-game owner flow: decode `requestGameOptions` (`0x12`) and reply with default `gameOptions` (`0x10`, 4/4/4, flags 0, all weapons on); live verified 0 decode errors.
- [x] `--list-maps` and `--map <idx>` for `--play-type 1`; live verified private game on map 64 (Mud Gulch Eggsmas).

## M4 — World model and metadata (done)

- [x] World/entity store (`src/world.rs`): players, ammo, active slot, items, shots, explosions, feed, mode state (FFA, Teams, Spatula, KOTC).
- [x] JSON `--dump-state` snapshot.
- [x] Live map catalog (`src/maps.rs`, 116 entries) + `World::map_info()`, HUD/log map names.
- [x] Map asset fetcher (`tools/map_assets.py`) and Rust parsers (`src/mapdata.rs`) for manifest placements and `models/map.glb` prefab kit; live-verified on map 64.
- [ ] Server tick buffer / entity interpolation for smooth remote-player motion.
- [x] Inspect map triple (`maps/mudGulchc.json`, `models/map.glb`, `maps/mudGulchc.lightmap`): 45 prefab keys / 1,022 placements; GLB 1,047 prefabs, 172,939 verts, 103,479 tris; unit-cell prefab bounds; world pos = cell centre `(x+0.5, y, z+0.5)`.
- [x] GLB geometry decoder in Rust (POSITION/NORMAL/COLOR_0/indices + node transforms) and manifest lighting parser (`sun`, `ambient`, `fog`, `render`).
- [x] wgpu 0.20 + winit 0.30 renderer, offline map viewer, offscreen screenshot mode (`--render`, `--screenshot`, `--camera`).
- [x] Live 3D window (`--play3d`): runtime map asset fetch/cache, static instanced map (map 64 = 886 prefabs, 152,804 verts, 92,856 tris), dynamic mesh, HUD bitmap font, mouse capture, WASD/actions, camera smoothing, spawn facing.
- [x] Live 3D verification: private map 64 movement/fire/reload/clean quit; public Teams game with 13 players, scoreboard, name tags, death overlay; uncached map 59 manifest download (1,026 prefabs, 510,259 verts, 302,417 tris).
- [x] First-person EggK-47 viewmodel (camera-space boxes, recoil, bob) and refined scoreboard columns.
- [x] Scope zoom/mask/reticle (`V`), muzzle flash, reload indicator, red damage flash, remote-player position smoothing, thinner tracers; 58 tests.
- [x] Collision grid, ack-replay prediction, top-down camera, camera height and lighting/white-spot fixes; live verified; 63 tests.
- [ ] Decode lightmap format and skybox textures; apply full lighting/AO.
- [x] Local horizontal map collision (`src/collision.rs`: solid manifest cells, circle radius 0.32, per-axis slide, map bounds) wired into prediction; jump/vertical physics and stairs still open.
- [x] Ack-replay prediction (`MOVE_SPEED=1.55`, rewind to `local_state_idx`, replay unacked inputs); live headless `predErr` 0.00–0.15, 0 snaps (was 0.58–1.39 with snaps).
- [x] Camera height fix (`EYE_HEIGHT=0.22` above egg centre) and top-down camera (`--topdown` / `M`, FOV 58, egg/base/aim dots/`YOU` tag, mouse Y ignored).
- [x] Render/lighting fix: skip uncolored child collider meshes (removes white spots/strips), sky gradient / dark slate void, hemisphere ambient, tone mapping, subtle colour variation.
- [x] Input-delay fix: 120 Hz live `step_fine` prediction, immediate `predicted` publish, 16 ms world snapshots, direct camera follow (30 Hz wire `syncMe` unchanged); `N` full-map 2D overlay, `P` focus toggle without leaving the game; `--game <link|code>` share-link join and printed share link on start; 67 tests.
- [x] Smooth live movement, 240 FPS cap and detailed guns: prediction moved to the window render frame (`LocalPredictor::step_realtime`, real frame time, substeps <= 1/120 s, history 1200, Burst 30 Hz sync ticks); surface uses Mailbox/Immediate/`AutoNoVsync` instead of Fifo with a 240 FPS sleep+spin limiter; `src/guns.rs` builds 30+ part models for all seven primaries and the Cluck 9mm (first-person viewmodel + held third-person guns, muzzle flash, cylinder/box geometry); live logs steady 240 FPS, `predErr` 0.00–0.10, 0 snaps; 72 tests.
- [ ] Local jump arc, vertical collision and stair climbing.
- [ ] Real player/item models and official gun meshes (`models/egg.glb` needs Draco decode), animations, grenade arc, hit markers.
- [ ] Audio (gunshots, footsteps, UI).
- [ ] Main menu, server/region/map picker, settings, account/loadout UI.
- [ ] Embedded/auth flow for sessions (replace the Python helper if possible).

## M5 — Desktop client (in progress)

See [[Live 3D Client]] for the current alpha, controls, architecture and known gaps.

## Recent commits

- `17a8e63` Map live action packets and add outgoing action encoders
- `60283cf` Add live world model and JSON state snapshots
- `0dbcc67` Add input state, local prediction, and live action scripts
- `250a446` Add playable terminal client with HUD, radar, chat, and live controls
- `4926fb3` Add live map catalog and show map names in logs and HUD
- `220f475` Document playable terminal client, input prediction, and map catalog in vault
- `4aa1e9a` Add --list-maps and --map for private games
- `a4c930c` Handle requestGameOptions and answer with default gameOptions
- `a3245ef` Add live map asset inspector for manifest, lightmap, and GLB prefabs
- `d354021` Parse live map manifests and GLB prefab library in Rust
- `28fc887` Decode live GLB prefab geometry and manifest lighting
- `532e4c4` Add wgpu 3D map viewer with offscreen screenshot mode
- `3bd4851` Add live 3D game window with mouse look, HUD, and live map assets
- `1b22a48` Add first-person weapon viewmodel and refine scoreboard HUD
- `b77ca3a` Document live 3D client and update vault
- `00c03da` Add scope zoom, combat feedback, and remote smoothing

## Risks

- Game updates shift opcodes/layouts; re-capture and update [[Network Protocol]].
- Turnstile protection: do not bypass; use real browser flow.
- Rendering assets/maps are a much larger job than the network layer.
