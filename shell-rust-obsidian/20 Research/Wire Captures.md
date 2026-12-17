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
- Example decoded packets (old log format before the metaGameState fix): `metaGameState: team1=15 team2=0 spatula=(35.26,4.00,23.85) controlled_by=255 team=255 extra=47`; `gameJoined: player_id=3 team=2 mode=2 map_idx=68 player_limit=18 owner=false private=false`.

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

## Capture 4: live action probe (2026-12-16)

- `tools/capture_action_probe.py` joined a live match in the real browser and pressed R (reload), E (swap), Q (grenade), F (melee), Enter chat, etc. Captures in `analysis/captures/action_probe.json` and `action_probe2.json` (git-ignored).
- Outgoing frames observed: `reload` = `2b`; `swapWeapon` = `00 00/01`; `melee` = `18`; `throwGrenade` = `19` + fixed float power; `pause` = `0f`; `chat` = `22` + string; `requestRespawn` = `30`.
- Holding mouse fire: every 30 Hz `syncMe` sample had `keys |= 32` and `shots=1`. Key bits seen: Forward 1, Back 2, Left 4, Right 8, Jump 16, Fire 32, Melee 64, Scope 128.
- Incoming frames captured in the same session: `syncMe` 13 bytes (`36 id echoedLocal serverIdx x/y/z fixed floats climbing rounds store`); `melee` (`18 id`); `swapWeapon` (`00 id slot`); `throwGrenade` (`19 id x/y/z float vel x/y/z float`); `beginShellStreak` (`26 id streak`); `endShellStreak` (`27 id streak`); `chat` (`22 id flags string`); `pause` (`0f id`); `switchTeam` (`0d id team`); `hitMeHardBoiled` (`shield u8, hp u8, dx float, dz float`).
- Shell streak bits: HardBoiled 1, EggBreaker 2, Restock 4, OverHeal 8, DoubleEggs 16, MiniEgg 32 (from yolkbot).
- Weapon classes 0..6 (yolkbot): EggK-47 30/240, Scrambler 2/24, Free Ranger 15/60, Cluck 9mm 15/60, RPEGG 1/3, Whipper 40/200, Crackshot 1/12; secondary Cluck 9mm 15/60.

### Rust client active-control live run

Command: `cargo run -- --session analysis/session.json --seconds 18 --move --yaw 0 --pitch 0`.

- Joined map 68, mode 2 (Spatula), as player #14 `RustyEgg146`; own `unique_id="3lv6kpcgmvem16rl"` → coords key `0xd881`.
- `requestRespawn` → `respawn` at `(0.5, 3.0, 10.5)`; 84 `syncMe` frames sent (30 Hz samples, 10 Hz sends).
- Server `syncMe` acks echoed local state indices and returned updated positions: `(0.50,3.00,10.50)` → `(0.50,3.00,10.35)` → `(0.50,3.00,10.19)` → stopped at `(0.50,3.00,9.98)` (blocked by map cover).
- Own `syncThem` broadcast showed `keys=0x01 keymask=0x70 yaw=0.00 pitch=0.00` (view accepted).
- After death, auto-respawn retried `requestRespawn` and respawned at `(6.5,3.0,9.5)`, walking to `z=8.98`.
- Run totals: 1,869 frames / 1,917 packets, `syncThem=1641 syncSent=84`, ping ~20 ms. 6 decode errors came from then-unhandled `swapWeapon` (0x00) and `challengeCompleted` (0x3c); decoders were added after the run.
- Second run after the new decoders (`--seconds 12 --move --yaw 0.785 --pitch 0.09`): joined as player #0, key 0xdf92, respawned at (6.5,7.0,11.5), 84 `syncMe` sent, server moved the player in the yaw 0.79 direction (x/z decreasing, y changed on stairs/ledges) and `self syncThem` reported `yaw=0.79 pitch=0.09 keys=0x01 keymask=0x70`. Totals: 201 frames / 211 packets, **0 decode errors**.

## Rust client scripts, terminal groundwork and live checks (2026-12-16, later)

- World model run (`60283cf`): 8 s Spatula run, 771 packets, 0 decode errors; snapshot had 15 players, 44 items, 3 shots, local pos `(20.34,3.0,2.50)`, ammo `30/240`, alive true.
- Script run 1 (23 s, uswest): `respawn`, `yaw 0.45`, `pitch 0.05`, `hold wf 1.0`, `reload`, `swap 1`, `fire 0.4`, `reload`, `swap 0`, `grenade 0.5`, `melee`, `chat gg`, `hold a 0.7`; 1,348 frames / 1,395 packets; 3 decode errors, all from 13-byte Spatula `metaGameState` (a separate `0x2f` byte was being consumed as part of it). Acks showed ammo switching active slot after swap.
- Fixed Spatula `metaGameState` parsing (12-byte payload; trailing `0x2f` is a separate `clientReady` packet) and `syncMe` active-slot ammo handling (two-ack pending swap).
- Script run 2 (17 s, useast): 1,010 frames / 1,058 packets, **0 decode errors**, 7 actions, 3 keepAlives, 71 sync frames; own `throwGrenade player=14` broadcast observed. Details in [[Input and Prediction]].
- Plain `--control --move` check after loop changes: 1,153 frames / 1,227 packets, **0 decode errors**, 76 sync frames, 16 prediction snaps (walked into walls), RTT ~82 ms.
- Map check run (7 s, useast): joined `map_idx=59 map="Maze Runner Eggsmas"`; 744 frames / 804 packets, **0 decode errors**. Map catalog in [[Map Catalog]].
- Private map run 1 (`--play-type 1 --map 64`, 8 s, useast): matched private game on Mud Gulch Eggsmas, joined as owner `player_id=0`, `private=true`, `map_idx=64`; 134 frames / 149 packets, **1 decode error** from previously unhandled `0x12` (`requestGameOptions`) sent to the owner.
- Added `Packet::RequestGameOptions` + default `gameOptions` reply. Private map run 2: 136 frames / 152 packets, **0 decode errors**; server sent `requestGameOptions`, client replied `10 04 04 04 00 x7`, server echoed `gameOptions gravity=4/4 damage=4/4 regen=4/4 flags=0 disabled=[0,...]`; respawned at `(4.5,4.0,20.5)`, 54 sync frames sent.
- Map asset fetch (`tools/map_assets.py --map 64`): manifest 30,931 bytes, lightmap 426,588 bytes, `models/map.glb` 6,773,756 bytes (1,047 prefab meshes, 172,939 verts, 103,479 tris). Rust `--inspect-map-dir` parsed the same folder: 45 prefab keys, 1,022 placements, 41/45 matched; missing keys are the four marker-only `SPECIAL.*` entries. Details in [[Live Engine and WASM]].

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
3. Spatula `metaGameState`: 12-byte payload; some 14-byte frames append a separate `0x2f` packet (not extra meta data).
4. `syncMe` ack ammo belongs to the active weapon slot; own swap is not echoed.
5. Any new opcodes above 61 (62 `nameChecked`, 63 `friendRequestByUniqueId` exist in the 1.2 JS enum).
6. Occasional `findGame` result closes immediately with code 4012 (`gameDestroyUser` = matched game ended); retry or another region fixes it.

## Linked notes

[[Network Protocol]] · [[Project Context]] · [[Input and Prediction]] · [[Playable Terminal Client]] · [[Map Catalog]] · [[Live Engine and WASM]] · [[Roadmap]]
