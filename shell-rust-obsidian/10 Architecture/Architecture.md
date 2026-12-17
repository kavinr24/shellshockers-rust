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
| `src/control.rs` | Live 1.2 outgoing control: `keymask`, `coords` view encoder, `coords_key`, `syncMe` and `requestRespawn` builders |
| `src/game.rs` | Game socket connect, handshake, ping loop, respawn + 30 Hz `syncMe` loop, packet logging/stats |
| `src/main.rs` | Small CLI, wires the flow together |

## Design decisions

- **Async runtime:** Tokio + `tokio-tungstenite` with rustls (no OpenSSL dependency on Windows).
- **Binary format:** one `Reader`/`Writer` pair mirrors the official JS `CommIn`/`CommOut` exactly: signed 16-bit little-endian, fixed point instead of IEEE floats.
- **Frame decoding:** server frames can stack many packets back to back. The decoder drains a frame in a loop. If an unknown opcode or layout is hit, it returns what it parsed plus an error with offset, so the game loop can warn once and keep going.
- **Stateful decoder:** `metaGameState` layout depends on the current game mode, so `Decoder` remembers `game_mode` from `gameJoined`.
- **Session bootstrap stays in a browser:** the first login requires Cloudflare Turnstile. The Python helper uses the real web client in Chrome and saves only `{id, firebaseId, sessionId, session}`. The Rust core stays a plain network client.
- **Browser-like WebSocket headers:** `matchmaker::connect` adds `Origin: https://shellshock.io` and a normal Chrome `User-Agent`. Without them the matchmaker accepted the handshake but closed with code 4444 before `regionList`.

## Planned layers

1. **Network core** (now): join, receive, decode, keepalive, basic outgoing actions (respawn + movement + view are working live).
2. **World model:** players, positions, weapons, ammo, items, game state per mode.
3. **Input/controller:** mouse/keyboard to `syncMe` key bits and view angles.
4. **Render/audio:** native GPU renderer for maps, eggs and effects (engine choice TBD).
5. **Desktop UI:** server browser, settings, account/services (friends, loadout, shop).

## Open questions

- Which renderer/engine to use for maps and models (wgpu/custom vs. an engine).
- How to load map geometry and assets (client map files/WASM engine assets).
- Whether/when to embed a browser auth flow inside the desktop app instead of the Python helper.
- Handling game updates: pin protocol notes and add a quick capture check when packets stop decoding.

## Linked notes

[[Project Context]] · [[Network Protocol]] · [[Wire Captures]] · [[Roadmap]]
