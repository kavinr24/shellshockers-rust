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
| `src/mapdata.rs` | Renderer groundwork: parses live map manifest JSON (placements, spawns, extents) and `models/map.glb` prefab library (names, bounds, vertices/tris); `--inspect-map-dir` |
| `src/game.rs` | Game socket connect, handshake, ping/keepAlive loop, input script/terminal integration, manual action send, prediction reconcile, packet logging/stats |
| `src/main.rs` | Small CLI (`--play`, `--script`, `--control`, `--move`, `--keepalive`, ...), wires the flow together |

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

## Layer status

1. **Network core** (done): live join, decode, ping, keepAlive, all core outgoing actions.
2. **World model** (done for live play): players, ammo, items, feed, mode state, map lookup; JSON snapshot.
3. **Input/controller** (done for terminal): keyboard bits, view arrows, script runner, actions; local prediction (dead reckoning). Mouse aim waits for the renderer.
4. **Playable terminal client** (alpha done): HUD, radar, scoreboard, chat, controls. See [[Playable Terminal Client]].
5. **Render/audio** (next): live engine uses WASM + `models/map.glb` (1,047-prefab kit) + map JSON placements/lightmap; wgpu candidate. `tools/map_assets.py` downloads assets and `src/mapdata.rs` parses them. See [[Live Engine and WASM]].
6. **Desktop UI** (planned): server browser, settings, account/services (friends, loadout, shop), embedded auth flow.

## Open questions

- Which renderer/engine to use for maps and models (wgpu/custom vs. an engine).
- How to load map geometry and assets (client map files/WASM engine assets).
- Whether/when to embed a browser auth flow inside the desktop app instead of the Python helper.
- Handling game updates: pin protocol notes and add a quick capture check when packets stop decoding.

## Linked notes

[[Project Context]] · [[Network Protocol]] · [[Input and Prediction]] · [[Playable Terminal Client]] · [[Map Catalog]] · [[Wire Captures]] · [[Live Engine and WASM]] · [[Roadmap]]
