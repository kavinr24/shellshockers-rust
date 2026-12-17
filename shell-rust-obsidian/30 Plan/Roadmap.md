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

## M2.5 — Playable terminal alpha (done, needs manual TTY check)

- [x] `--play` mode with crossterm raw screen, HUD, radar, scoreboard, feed, chat input, keyboard controls.
- [x] Manual respawn after death, auto-respawn on join, local chat echo, 80-char chat limit.
- [x] Pure `render_frame`/`handle_key` tests and live headless checks of all actions.
- [ ] Manually run `--play` in a real terminal and check layout, key release, colors/readability, chat input.

## M3 — Combat and actions (done for live protocol)

- [x] Outgoing `fire` (held `KEY_FIRE` + `shots=1` in `syncMe` samples).
- [x] Outgoing `swapWeapon`, `reload`, `throwGrenade`, `melee`, `chat`, `pause`, `keepAlive`.
- [x] Outgoing `switchTeam`, `changeCharacter`, `requestRespawn`.
- [x] Decode all live server packets seen in captures, including `metaGameState` all modes, `hitMeHardBoiled`, `beginShellStreak`, `endShellStreak`, `updateBalance`.
- [x] Fix Spatula `metaGameState` 12-byte payload vs trailing `0x2f` packet; fix active-slot ammo acks with two-ack pending swap.

## M4 — World model and metadata (done)

- [x] World/entity store (`src/world.rs`): players, ammo, active slot, items, shots, explosions, feed, mode state (FFA, Teams, Spatula, KOTC).
- [x] JSON `--dump-state` snapshot.
- [x] Live map catalog (`src/maps.rs`, 116 entries) + `World::map_info()`, HUD/log map names.
- [ ] Server tick buffer / entity interpolation (only needed for smooth 3D rendering).

## M5 — Desktop client (next)

- [ ] Inspect one map triple: `maps/<filename>.json?hash`, `models/map.glb?v`, `maps/<filename>.lightmap?hash`.
- [ ] Renderer choice and map/asset pipeline (wgpu candidate; see [[Live Engine and WASM]]).
- [ ] Minimal 3D map viewer + free camera; then wire players/items/tracers from `World`.
- [ ] Mouse aim/capture, camera, audio.
- [ ] Menus, server/region/map picker, settings.
- [ ] Embedded/auth flow for sessions (replace the Python helper if possible).

## Recent commits

- `17a8e63` Map live action packets and add outgoing action encoders
- `60283cf` Add live world model and JSON state snapshots
- `0dbcc67` Add input state, local prediction, and live action scripts
- `250a446` Add playable terminal client with HUD, radar, chat, and live controls
- `4926fb3` Add live map catalog and show map names in logs and HUD

## Risks

- Game updates shift opcodes/layouts; re-capture and update [[Network Protocol]].
- Turnstile protection: do not bypass; use real browser flow.
- Rendering assets/maps are a much larger job than the network layer.
