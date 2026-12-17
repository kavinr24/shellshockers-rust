# Architecture

## Data flow

```
tools/get_session.py (real Chrome + official web client + Turnstile)
        |
        v
analysis/session.json  { id, firebaseId, sessionId, session }
        |
        v
Rust client
  session::Session
        |
        v
  matchmaker::find_game
    wss://shellshock.io/matchmaker/        JSON
    wss://<sub>.shellshock.io/game/ (ping) JSON probe
        |
        v
  GameFound { region, subdomain, id, uuid }
        |
        v
  game::run_game
    wss://<subdomain>.shellshock.io/game/<id>   binary frames
    protocol::Decoder <-> buffer::{Reader, Writer}
```

## Rust modules (current)

| Module | Role |
| --- | --- |
| `src/buffer.rs` | Little-endian fixed-point reader/writer: int8/16/24/32, fixed "float" (`i16 / 256`), radians, UTF-16LE strings |
| `src/protocol.rs` | `CommCode` table, packet structs, stacking-aware `Decoder` for server frames |
| `src/session.rs` | Loads the saved guest session JSON |
| `src/matchmaker.rs` | Region list, ping probes, `findGame` / `gameFound` JSON over WebSocket |
| `src/control.rs` | Live 1.2 outgoing control: `keymask`, `coords` view encoder, `coords_key`, `syncMe`, `requestRespawn`, and one-shot action builders (`swapWeapon`, reload, melee, grenade, chat, switchTeam, changeCharacter, pause, keepAlive) |
| `src/world.rs` | Live world model from server packets: players, ammo/active slot, items, shots, explosions, feed, scores, mode state (FFA/Teams/Spatula/KOTC); JSON snapshot |
| `src/input.rs` | `PlayerInput`: held movement/scope bits, fire state, view yaw/pitch, queued `ImmediateAction`, 30 Hz `OutgoingSample` |
| `src/prediction.rs` | `LocalPredictor`: dead-reckoning movement at 30 Hz, blend/snap reconciliation on `syncMe` acks |
| `src/script.rs` | `ScriptRunner`: timed live scripts (`wait`, `respawn`, `hold`, `fire`, `yaw`, `swap`, `grenade`, `melee`, `chat`, ...) |
| `src/terminal.rs` | Playable terminal mode: crossterm raw screen, HUD, radar, scoreboard, feed, chat input, key mapping; pure `render_frame` and `handle_key` tests |
| `src/maps.rs` | Generated live map catalog (116 entries) from `var oi=[...]`; `gameJoined.map_idx` lookup, `--list-maps` table |
| `src/mapdata.rs` | Live map manifest parser (placements, spawns, extents, lighting) and GLB prefab geometry decoder (`PrefabMesh`, `PrefabLibrary::parse_glb`); `--inspect-map-dir` |
| `src/assets.rs` | Runtime HTTPS client (`tokio-rustls`, `webpki-roots`): downloads and caches map manifest JSON and locates shared `models/map.glb` under `analysis/maps/` |
| `src/render.rs` | wgpu renderer core: static map instancing + vertex-colour lighting/fog shader, dynamic mesh pipeline (`render_scene`), overlay quad pipeline; offline viewer, offscreen screenshot, `open_spawn_yaw` |
| `src/scene.wgsl`, `src/overlay.wgsl` | Map/dynamic lit shader and HUD overlay shader |
| `src/live.rs` | `SharedLive`, `LiveView`, `LiveStats` shared between network task and 3D window |
| `src/liveview.rs` | Live 3D winit/wgpu window: mouse capture, WASD/actions, render-frame prediction stepping, 240 FPS frame limiter, remote eggs/items/tracers/explosions, gun rendering, bitmap-font HUD, scoreboard, chat, death/disconnect panels |
| `src/guns.rs` | Procedural gun models (30+ parts each) for the seven primaries and Cluck 9mm; first-person viewmodel, third-person held gun, muzzle flash |
| `src/game.rs` | Game socket connect, handshake, ping/keepAlive loop, input script/terminal/3D integration, shared state + motion sync, map asset fetch, manual actions, prediction reconcile, packet stats |
| `src/main.rs` | CLI (`--play`, `--play3d`, `--render`, `--screenshot`, `--camera`, `--script`, `--control`, `--move`, ...), wires network task and window together |

## Design decisions

- **Async runtime:** Tokio + `tokio-tungstenite` with rustls (no OpenSSL dependency on Windows).
- **Binary format:** one `Reader`/`Writer` pair mirrors the official JS `CommIn`/`CommOut` exactly: signed 16-bit little-endian, fixed point instead of IEEE floats.
- **Frame decoding:** server frames can stack many packets back to back. The decoder drains a frame in a loop. If an unknown opcode or layout is hit, it returns what it parsed plus an error with offset, so the game loop can warn once and keep going.
- **Stateful decoder:** `metaGameState` layout depends on the current game mode, so `Decoder` remembers `game_mode` from `gameJoined`.
- **Session bootstrap stays in a browser:** the first login requires Cloudflare Turnstile. The Python helper uses the real web client in Chrome and saves only `{id, firebaseId, sessionId, session}`. The Rust core stays a plain network client.
- **Browser-like WebSocket headers:** `matchmaker::connect` adds `Origin: https://shellshock.io` and a normal Chrome `User-Agent`. Without them the matchmaker accepted the handshake but closed with code 4444 before `regionList`.
- **Play mode on crossterm:** `--play` enters raw mode + alternate screen, polls keys every 50 ms inside the Tokio select loop, redraws a padded full frame, and restores the terminal on `Drop`. Logs are suppressed in play mode with a module `LOGGING` flag so they do not corrupt the screen.
- **SyncMe active slot:** server acks report ammo for the active slot and do not echo our own swap; `World::pending_swap` waits two acks before switching slot.
- **MetaGameState Spatula length:** parser reads 12 payload bytes; leftover `0x2f` in 14-byte frames is parsed as a separate packet.
- **Native 3D client:** Tokio network task and winit/wgpu window run side by side; `SharedLive` (Mutex) carries `LiveView` snapshots one way and queued actions/inputs the other. Static map = manifest placements instanced from shared `models/map.glb` prefabs into one mesh; dynamic entities and viewmodel use a second mesh rebuilt per frame; HUD is drawn as overlay quads with a built-in 5×7 bitmap font. See [[Live 3D Client]].
- **Spawn facing:** manifest `ry` alone can face a wall, so initial camera yaw uses `open_spawn_yaw` (checks solid cells 1–3 ahead, prefers toward map centre).
- **Runtime asset cache:** `analysis/maps/<idx>_<filename>/` for downloaded manifests, reusing any cached folder's `map.glb` as the shared kit; legacy `analysis/maps/map<idx>/` is also read.

## Layer status

1. **Network core** (done): live join, decode, ping, keepAlive, all core outgoing actions.
2. **World model** (done for live play): players, ammo, items, feed, mode state, map lookup; JSON snapshot.
3. **Input/controller** (done for terminal and 3D): keyboard bits, mouse look/fire, view state, script runner, actions; local prediction (dead reckoning, no map collision yet).
4. **Playable terminal client** (alpha done, fallback): HUD, radar, scoreboard, chat, controls. See [[Playable Terminal Client]].
5. **Native 3D client** (live alpha done): wgpu 0.20 + winit 0.30 window, live manifest/GLB map rendering, instanced prefabs, vertex-colour lighting/fog, remote players/items/beams/explosions, detailed procedural gun viewmodels (first and third person), 240 FPS cap, HUD/scoreboard/chat, mouse capture, runtime map download. See [[Live 3D Client]].
6. **Direct replica polish** (next): jump/vertical physics, real egg/hat models (`models/egg.glb` needs Draco), lightmap/skybox, audio, menus/server browser, account/loadout, embedded auth.

## Open questions

- Lightmap format and how the live engine combines lightmap, skybox and vertex colour for exact map visuals.
- How to load `models/egg.glb` and weapon/item models with their textures, and what animations the live engine plays.
- How close local physics/collision must be to the live server to avoid rubber-banding near walls.
- Whether/when to embed a browser auth flow inside the desktop app instead of the Python helper.
- Handling game updates: pin protocol notes and add a quick capture check when packets stop decoding.

## Linked notes

[[Live 3D Client]] · [[Project Context]] · [[Network Protocol]] · [[Input and Prediction]] · [[Playable Terminal Client]] · [[Map Catalog]] · [[Wire Captures]] · [[Live Engine and WASM]] · [[Roadmap]]
