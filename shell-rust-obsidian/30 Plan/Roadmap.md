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

## M2 — Movement and player control (current)

- [x] Action module (`src/control.rs`): keymask, `requestRespawn`, `syncMe` builder.
- [x] `syncMe` outgoing packets with live `coords` view encoder and per-player key from own `unique_id`.
- [x] `requestRespawn` / `respawn` flow with automatic retry after death.
- [x] Decode live `syncThem` samples: keys, keymask, yaw24, pitch16, scale.
- [x] Live verify movement: server accepted view/keys and moved player #14 forward until blocked (2026-12-16).
- [ ] Local movement/camera input and prediction basics.
- [ ] Separate `keepAlive` loop and chat action.
- [ ] Map out `syncAmmo`, `gameAction`, `gameOptions`, `beginShellStreak`, `endShellStreak`.

## M3 — Combat and actions

- [ ] Outgoing `fire`, `swapWeapon`, `reload`, `throwGrenade`, `melee`, `chat`.
- [ ] Outgoing `switchTeam`, `changeCharacter`, `requestRespawn`.
- [ ] Full decode for all remaining server packets.

## M4 — World model

- [ ] Entity/state store with server tick buffer.
- [ ] Items, collectibles, scores, game-mode state (FFA, Teams, Spatula, KOTC).
- [ ] Map metadata loading.

## M5 — Desktop client

- [ ] Renderer choice and map/asset pipeline.
- [ ] Input, camera, audio.
- [ ] Menus, server/region picker, settings.
- [ ] Embedded/auth flow for sessions (replace the Python helper if possible).

## Risks

- Game updates shift opcodes/layouts; re-capture and update [[Network Protocol]].
- Turnstile protection: do not bypass; use real browser flow.
- Rendering assets/maps are a much larger job than the network layer.
