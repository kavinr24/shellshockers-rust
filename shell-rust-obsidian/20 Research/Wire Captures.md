# Wire Captures

Raw files are in `analysis/captures/` and `analysis/raw/` (git-ignored). Regenerate with `tools/capture_web.py`.

## Capture 1: homepage (headless Chrome, 2026-12-16)

- Loaded `https://shellshock.io/` (version 1.2 in footer).
- Page opens `wss://shellshock.io/matchmaker/` automatically and sends `{"command":"regionList"}`.
- It probes all regions with `wss://<sub>.shellshock.io/game/` text `{"command":"ping"}` → `{"command":"ping"}`.
- No services auth until Play is clicked.

## Capture 2: clicked Play (`button.play-button`)

Timeline (seconds from navigation, from `analysis/captures/gamejoin2.json`):

- 3.9 s: matchmaker connected.
- 4.9–6.0 s: 6 region ping probes (uswest, useast, santiago, germany, sydney, singapore); each got `ping` in reply and closed ~5.5–6.0 s.
- 8 s: Play clicked.
- 12.86 s: `wss://shellshock.io/services/` opened for auth.
- 18.5 s: game socket `wss://egs-static-live-uswest-451s5eeo.shellshock.io/game/cats-farm-keep` opened; 2,687 binary frames recorded over ~25 s.
- Screenshot confirmed the live match loaded: map "Mud Gulch Eggmas", US West, mode Spatula ("Captula the Spatula").

### Matchmaker frames

```
sent {"command":"findGame","region":"uswest","playType":0,"gameType":2,"sessionId":"<redacted>","noobLobby":true}
recv {"command":"gameFound","region":"uswest","subdomain":"egs-static-live-uswest-451s5eeo","id":"cats-farm-keep","uuid":"mrxjqww8sg1wsoel.45901e5338717dec","private":false,"noobLobby":false}
sent ping
```

### Services frames

- First socket: `{"cmd":"auth","firebaseToken":"<redacted>","platform":"web"}` → `{"turnstileRequired":true,"siteKey":"0x4AAAAAAFyfMtSl6_C4B-Kl"}` → `{"playerOutput":{...}}` (3 frames recorded; the intermediate `cmd:"turnstile"` frame was not captured by the recorder, but the client JS sends it).
- Later sockets: `friendRequestList`, `friendListGet`, `saveLoadout`, `challengeGetDaily`.

### Game socket frame statistics

Sent binary frames:

| Opcode | Name | Count | Size |
| --- | --- | --- | --- |
| 1 | joinGame | 1 | 225 bytes |
| 47 | clientReady | 1 | 1 byte |
| 27 | eventModifier | 1 | 1 byte |
| 5 | ping | 25 | 1 byte |

Received binary frames by first opcode:

| Opcode | Name | Frames |
| --- | --- | --- |
| 3 | spawnItem | 4 (+28 inside first stacked frame) |
| 5 | ping | 25 |
| 14 | changeCharacter | 1 |
| 19 | gameJoined | 1 |
| 20 | socketReady | 1 |
| 23 | fire | 121 |
| 25 | throwGrenade | 4 |
| 27 | eventModifier | 1 |
| 28 | hitThem | 47 |
| 30 | collectItem | 4 |
| 35 | syncThem | 2417 (all 33 bytes) |
| 37 | die | 8 |
| 43 | reload | 8 |
| 44 | respawn | 9 |
| 53 | metaGameState | 1 (14 bytes) |
| 55 | explode | 4 |
| 62 | nameChecked / marker | 3 frames starting `0x3e`, always followed by `0x15` addPlayer |

The 2648-byte first post-handshake frame parsed completely as 15 `addPlayer` + 28 `spawnItem` packets (stacked). `syncThem` frames are 33 bytes: 9-byte header + 3 × 8-byte samples.

## Rust client live runs (2026-12-16)

`cargo run -- --session analysis/session.json --seconds 15` using the browser-created guest session:

- Matchmaker pings (uswest closest): uswest 175 ms, useast 503 ms, santiago 909 ms, germany 1005 ms, sydney 1042 ms, singapore 1211 ms.
- Run 1: `gameFound` id `rust-cost-foil`, map 28, mode 2; joined as player #5 `RustyEgg174` (team 2), saw 12 players. 1,429 frames / 1,496 packets in 20 s, 1 decode error (`pause` 0x0f, since added).
- Run 2 (after adding `pause`): joined map 68, mode 2 (Spatula). 1,333 frames / 1,380 packets in 15 s, **0 decode errors**, ping ~21 ms. Summary: `syncThem=1156 fire=85 hits=44 deaths=3 respawns=3 spawnItems=29 collects=5 explosions=2 reloads=7 pings=14`.
- Matchmaker rejected tokio-tungstenite's default upgrade request with close code 4444; adding `Origin: https://shellshock.io` + Chrome `User-Agent` fixed it.
- Example decoded packets: `metaGameState: team1=15 team2=0 spatula=(35.26,4.00,23.85) controlled_by=255 team=255 extra=47`; `gameJoined: player_id=3 team=2 mode=2 map_idx=68 player_limit=18 owner=false private=false`.

## Capture 3: active-control probes (2026-12-16)

- `tools/capture_play.py` (fixed to ignore short `/game/` ping-probe sockets and click the green PLAY button) produced `analysis/captures/play_live2.json` (58 `syncMe` frames).
- `tools/capture_input_probe.py` produced `analysis/captures/input_probe.json` (idle, W, S, A, D, Space, fire click, mouse move; 112 `syncMe` frames).
- `tools/capture_view_probe.py` produced `analysis/captures/view_probe.json` (80 `syncMe` frames from mouse wiggle).
- 750 outgoing sample pairs matched to server `syncThem` samples gave 0 conflicts. Recovered live 1.2 layout from captured frames and `analysis/raw/render_bg.wasm` (disassembled with `wasm-tools`):
  - Outgoing `syncMe` is 66 bytes: header + 3 × 21-byte samples (`keys, keymask, shots, coords string, 100`).
  - `keymask` XOR table: W=0x70, S=0x90, A=0x09, D=0x07 (combinations XOR, e.g. W+A=0x79, W+D=0x77, S+D=0x97).
  - Live `coords` encoder = WASM functions 614/809. `coords_key` = last four characters of the local player's `unique_id` parsed as base-36 `u16` (e.g. id ending `10z5` → `0xbb31`, `17hu` → `0xdc32`, `17yu` → `0xde96`).
  - Incoming `syncThem` sample is 8 bytes: `keys u8, keymask u8, yaw u24 / 2^21, pitch u16 / 8192 − π, scale u8`. Earlier assumption of 16-bit yaw + 24-bit pitch was wrong.
- Session expiry: stale `analysis/session.json` gives matchmaker `sessionNotFound`; refresh with `python tools/get_session.py --out analysis/session.json`.

### Rust client active-control live run

Command: `cargo run -- --session analysis/session.json --seconds 18 --move --yaw 0 --pitch 0`.

- Joined map 68, mode 2 (Spatula), as player #14 `RustyEgg146`; own `unique_id="3lv6kpcgmvem16rl"` → coords key `0xd881`.
- `requestRespawn` → `respawn` at `(0.5, 3.0, 10.5)`; 84 `syncMe` frames sent (30 Hz samples, 10 Hz sends).
- Server `syncMe` acks echoed local state indices and returned updated positions: `(0.50,3.00,10.50)` → `(0.50,3.00,10.35)` → `(0.50,3.00,10.19)` → stopped at `(0.50,3.00,9.98)` (blocked by map cover).
- Own `syncThem` broadcast showed `keys=0x01 keymask=0x70 yaw=0.00 pitch=0.00` (view accepted).
- After death, auto-respawn retried `requestRespawn` and respawned at `(6.5,3.0,9.5)`, walking to `z=8.98`.
- Run totals: 1,869 frames / 1,917 packets, `syncThem=1641 syncSent=84`, ping ~20 ms. 6 decode errors came from then-unhandled `swapWeapon` (0x00) and `challengeCompleted` (0x3c); decoders were added after the run.
- Second run after the new decoders (`--seconds 12 --move --yaw 0.785 --pitch 0.09`): joined as player #0, key 0xdf92, respawned at (6.5,7.0,11.5), 84 `syncMe` sent, server moved the player in the yaw 0.79 direction (x/z decreasing, y changed on stairs/ledges) and `self syncThem` reported `yaw=0.79 pitch=0.09 keys=0x01 keymask=0x70`. Totals: 201 frames / 211 packets, **0 decode errors**.

## Guest session helper

`tools/get_session.py` opens the site in Chrome, clicks `button.play-button`, listens for `playerOutput` on the services WebSocket and saves only `{id, firebaseId, sessionId, session, savedAt}` to `analysis/session.json`. It relies on the real browser solving Turnstile; no bypass.

Tested 2026-12-16: a fresh guest session was saved in ~20 s.

## Tools

- `tools/capture_web.py` — Playwright capture of HTTP requests/responses, console, WebSocket text/binary frames, screenshot.
- `tools/show_capture.py` — summarizes capture JSON (`--ws`, `--http`, `--console`).
- `tools/get_session.py` — browser-assisted guest session fetch.
- `tools/explore_auth.py` — experiments with Firebase anonymous sign-up; shows Turnstile is required for services auth.
- `tools/capture_play.py` — joins a live match and captures the play/respawn flow.
- `tools/capture_input_probe.py` — captures idle/WASD/Space/fire/mouse input `syncMe` samples.
- `tools/capture_view_probe.py` — captures mouse-wiggle view samples.

## Known quirks to re-check after game updates

1. `0x3e` marker before `addPlayer`.
2. 8-byte `syncThem` samples: `keys, keymask, yaw24, pitch16, scale` (scale usually 100).
3. Extra trailing byte in `metaGameState`.
4. Any new opcodes above 61 (62 `nameChecked`, 63 `friendRequestByUniqueId` exist in the 1.2 JS enum).

## Linked notes

[[Network Protocol]] · [[Project Context]] · [[Roadmap]]
