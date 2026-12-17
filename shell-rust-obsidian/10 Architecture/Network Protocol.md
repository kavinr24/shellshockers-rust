# Network Protocol (live version 1.2)

Everything here was checked against the live client code (`https://shellshock.io/js/shellshock.js`, downloaded 2026-12-16) and against real captured traffic. Raw captures live in `analysis/captures/` and are not committed.

## 1. Services API (JSON WebSocket)

URL: `wss://shellshock.io/services/`

The web client logs in with an anonymous Firebase account, then opens a services socket:

1. Client sends:
   `{"cmd":"auth","firebaseToken":"<firebase idToken>","platform":"web"}`
2. Server may reply:
   `{"turnstileRequired":true,"siteKey":"0x4AAAAAAFyfMtSl6_C4B-Kl"}`
3. The official client solves Turnstile in the browser and sends on the same socket:
   `{"cmd":"turnstile","turnstileSiteKey":"...","platform":"web","turnstileToken":"..."}` (or a `turnstileSkipped` field if the widget fails/times out).
4. Server replies:
   `{"playerOutput":{ "id":169066174, "firebaseId":"...", "sessionId":"...", "session":9273781, ... }}`

`sessionId`, `session` and `firebaseId` are what the matchmaker and game servers need. They are saved to `analysis/session.json` by `tools/get_session.py`.

Other services commands (each usually opens its own short-lived socket) pass `sessionId` and return JSON, e.g. `friendListGet`, `friendRequestList`, `saveLoadout`, `challengeGetDaily`, `renewSession`. Client sends `ping` text every 20 s on long-lived auth sockets.

## 2. Matchmaker (JSON WebSocket)

URL: `wss://shellshock.io/matchmaker/`

1. Client sends `{ "command": "regionList" }`.
2. Server sends `{"command":"notice","notices":{"version":"1.2"}}` and `{"command":"regionList","regionList":[...]}`.
   Each region: `{"id":"uswest","sub":"egs-static-live-uswest-451s5eeo"}`.
3. Region ping probe: connect to `wss://<sub>.shellshock.io/game/`, send text `{"command":"ping"}`, server replies text `{"command":"ping"}`; RTT = ping. Close the probe socket. Client picks the lowest ping (or the selected region).
4. Client sends:
   ```json
   {"command":"findGame","region":"uswest","playType":0,"gameType":2,"sessionId":"...","noobLobby":false}
   ```
   - `playType`: 0 join public, 1 create private, 2 join private.
   - `gameType`: 0 FFA, 1 Teams, 2 Spatula, 3 King of the Coop.
   - `noobLobby` is true when lifetime kills < 12. Private create also accepts `map`.
5. Server replies:
   ```json
   {"command":"gameFound","region":"uswest","subdomain":"egs-static-live-uswest-451s5eeo","id":"cats-farm-keep","uuid":"mrxjqww8sg1wsoel.45901e5338717dec","private":false,"noobLobby":false}
   ```
   Errors come as `{"error":"..."}`.
6. Client sends matchmaker `ping` periodically; optional.

**Header requirement:** the server closes the matchmaker socket with code `4444` (no reason text) if the upgrade request lacks browser-like headers. The Rust client sends `Origin: https://shellshock.io` and a normal Chrome `User-Agent`; Python `websockets` worked without special headers, but tokio-tungstenite did not.

## 3. Game server (binary WebSocket)

URL: `wss://<subdomain>.shellshock.io/game/<id>` (if the subdomain has a dot, use it as-is; otherwise append `.shellshock.io`).

First server frame: `0x14` (`socketReady`).

Client then sends one binary `joinGame` frame:

| Field | Type | Notes |
| --- | --- | --- |
| code | u8 | `1` (`joinGame`), or `4` (`observeGame`) |
| uuid | string | from `gameFound.uuid` |
| hideBadge | u8 | 0/1 |
| classIdx | u8 | 0 = Eggk-47 class, etc. |
| playerName | string | guest-style name, e.g. `NoobCluck2` |
| session | i32 | from session JSON |
| sessionId | string | UUID from session JSON |
| firebaseId | string | from session JSON |

Example captured join frame: `01 21 6d 00 72 00 ...` = code 1, string length 33, UTF-16LE uuid `mrxjqww8sg1wsoel.45901e5338717dec`, hideBadge 0, class 0, name `NoobCluck2`, session i32 4497209, sessionId string `0b64e045-...`, firebaseId string `GEAmwGXK...`.

Handshake after that:

1. Server sends `gameJoined` (`0x13`) with 8 bytes after the code:
   `playerId u8, team u8, gameMode u8, mapIdx u8, playerLimit u8, isOwner u8, isPrivate u8, unused u8`.
   Captured example: `13 0e 02 02 40 12 00 00 00` → id 14, team 2, mode 2 (Spatula), map 64, limit 18, not owner, public. `map_idx` indexes the 116-entry live map catalog (`src/maps.rs`); map 64 is "Mud Gulch Eggsmas" (`mudGulchc`). See [[Map Catalog]].
2. Client sends `clientReady` (`0x2f`) and `eventModifier` (`0x1b`), each a single byte.
3. Server may send `27` (`eventModifier`) once.
4. Client sends `ping` (`0x05`) about once per second; server echoes `ping` (`0x05`). This is also the heartbeat.
5. Server sends `addPlayer` records, including the local player. The last four characters of the local player's `unique_id` are parsed as a base-36 `u16`; that value is the per-player `coords` XOR key.
6. Client sends `requestRespawn` (`0x30`); server answers `respawn` (`0x2c`). While alive the client sends `syncMe` (`0x36`) with three 30 Hz samples every 100 ms. One-shot actions (`reload`, `swapWeapon`, `melee`, `throwGrenade`, `chat`, `pause`, `switchTeam`, `changeCharacter`, `keepAlive`) can be sent as separate short frames; see below.

### Binary encoding (current client)

Source: `OutBuffer` / `InBuffer` in `shellshock.js`.

| Method | Bytes | Encoding |
| --- | --- | --- |
| int8 / int8u | 1 | masked low 8 bits |
| int16 / int16u | 2 | little-endian |
| int24 | 3 | little-endian |
| int32 | 4 | little-endian |
| float | 2 | signed int16 / 256 (fixed point, not IEEE) |
| double | 4 | signed int32 / 1,048,576 |
| rad | 2 | u16 / 8192 − π (angle) |
| radU | 3 | u24 / 2,097,152 (yaw in radians; 0..~6.28 for view yaw) |
| string | 1+n×2 | u8 length in UTF-16 code units, then each code unit as u16 LE |
| longString | 2+n×2 | u16 length, then UTF-16LE code units |

Note: LegacyShell's older docs use a different `packFloat` scale (300); the live 1.2 client uses `/256`.

### Framing

Frames can contain **stacked packets**: several opcode+payload records back-to-back with no outer length. Read each packet completely to find the next opcode. The client reads frames until the buffer is empty.

Live 1.2 quirks found in captures:

- **`0x3e` (62) marker before `addPlayer`:** captured frames contain `3e 15 ...` where `15` is `addPlayer` (21). Some `addPlayer` packets appear without the marker. Decoder treats a lone `0x3e` followed by `0x15` as a one-byte marker and then parses `addPlayer`.
- **`syncThem` samples are 8 bytes** in live 1.2: `keys u8, keymask u8, yaw radU u24, pitch rad u16, scale u8` (yolkbot 1.5's 7-byte layout has no `keymask` byte).
- **`metaGameState` Spatula frames are 13 or 14 bytes**: the packet payload is 12 bytes (13 total including opcode). Some 14-byte frames are followed by a lone `0x2f` (`clientReady`) byte. Earlier "extra byte" theory was wrong; the decoder now reads the 12-byte payload and parses any following `0x2f` as a separate `Packet::ClientReady`.

## 4. Opcodes (`CommCode`)

Enum values are assigned sequentially 0..63 in the client. Source: `shellshock.js`; values 0..61 also match yolkbot 1.5.12.

```
0  swapWeapon          16 gameOptions         32 playerInGameReward  48 requestRespawn
1  joinGame            17 gameAction          33 playerRewards       49 joinPublicGame
2  refreshGameState    18 requestGameOptions  34 chat                50 joinPrivateGame
3  spawnItem           19 gameJoined          35 syncThem            51 switchTeamFail
4  observeGame         20 socketReady         36 syncAmmo            52 expireUpgrade
5  ping                21 addPlayer           37 die                 53 metaGameState
6  bootPlayer          22 removePlayer        38 beginShellStreak    54 syncMe
7  banPlayer           23 fire                39 endShellStreak      55 explode
8  loginRequired       24 melee               40 startReload         56 keepAlive
9  gameLocked          25 throwGrenade        41 announcement        57 musicInfo
10 reportPlayer        26 info                42 updateBalance       58 hitMeHardBoiled
11 banned              27 eventModifier       43 reload              59 playerInfo
12 createPrivateGame   28 hitThem             44 respawn             60 challengeCompleted
13 switchTeam          29 hitMe               45 respawnDenied       61 eggOrgGameStats
14 changeCharacter     30 collectItem         46 pong                62 nameChecked
15 pause               31 chlgPlayerRerollInGame 47 clientReady      63 friendRequestByUniqueId
```

## 5. Server packet layouts (verified against live capture)

All layouts are payload after the opcode byte.

| Opcode | Name | Payload |
| --- | --- | --- |
| 3 | spawnItem | `id u16, type u8, x float, y float, z float` (10 bytes total) |
| 5 | ping | none (1 byte total) |
| 14 | changeCharacter | `id u8, weaponIdx u8, primary u16, secondary u16, color u8, hat u16, stamp u16, grenade u16, melee u16, stampX i8, stampY i8` (18 bytes total) |
| 15 | pause | `id u8` (2 bytes total) |
| 17 | gameAction | `action u8` (1 reset, 2 pause) |
| 19 | gameJoined | 8 × u8 (see handshake) |
| 20 | socketReady | none |
| 21 | addPlayer | see below (148–156 bytes depending on strings) |
| 22 | removePlayer | `id u8` |
| 0 | swapWeapon | `id u8, weaponIdx u8` (3 bytes total) |
| 23 | fire | `id u8, pos x/y/z float, dir x/y/z float` (14 bytes total) |
| 25 | throwGrenade | `id u8, pos x/y/z float, dir x/y/z float` (14 bytes total) |
| 27 | eventModifier | none |
| 28 | hitThem | `id u8, hp u8` |
| 29 | hitMe | `hp u8, dx float, dz float` |
| 30 | collectItem | `playerId u8, type u8, applyToWeapon u8, id u16` (6 bytes total) |
| 34 | chat | `id u8, flags u8, string` |
| 35 | syncThem | `id u8, x/y/z float, climbing u8, 3 samples × 8 bytes` (33 bytes total; see sample layout below) |
| 36 | syncAmmo | ammo update (not yet decoded) |
| 37 | die | `killedId u8, killerId u8, u8, u8, damageCause u8` (6 bytes total) |
| 43 | reload | `id u8` (2 bytes total) |
| 44 | respawn | `id u8, seed u16, x/y/z float, primaryRounds u8, primaryStore u8, secondaryRounds u8, secondaryStore u8, grenades u8` (15 bytes total) |
| 45 | respawnDenied | none |
| 47 | clientReady | none (client → server) |
| 53 | metaGameState | mode-dependent; Spatula: `team1 u16, team2 u16, x/y/z float, controlledBy u8, controlledByTeam u8` (12 payload bytes; a trailing `0x2f` byte in some frames is a separate packet) |
| 54 | syncMe | `id u8, echoedLocalStateIdx u8, serverStateIdx u8, x/y/z float, climbing u8, 0x1e, 0xf0` (13 bytes total) |
| 55 | explode | `itemType u8, item u16, x/y/z float, damage u8, radius float` (13 bytes total) |
| 57 | musicInfo | longString |
| 60 | challengeCompleted | `playerId u8, challengeId u8` (3 bytes total) |
| 4 | observeGame | client → server, same body as joinGame without session? (not verified) |

### addPlayer (21) layout

Fields in order (all from yolkbot 1.5.12; exact end verified on live frames 149/157 bytes):

`id u8`, `uniqueId string`, `name string`, `safeName string`, `charClass u8`, `team u8`, `primaryWeaponItem u16`, `secondaryWeaponItem u16`, `shellColor u8`, `hatItem u16`, `stampItem u16`, `stampPosX i8`, `stampPosY i8`, `grenadeItem u16`, `meleeItem u16`, `x float`, `y float`, `z float`, `dx float`, `dy float`, `dz float`, `yaw radU (u24)`, `pitch rad (u16)`, `score u32`, `kills u16`, `deaths u16`, `streak u16`, `totalKills u32`, `totalDeaths u32`, `bestStreak u16`, `bestOverallStreak u16`, `shield u8`, `hp u8`, `playing u8`, `weaponIdx u8`, `controlKeys u8`, `upgradeProductId u8`, `activeShellStreaks u8`, `social longString`, `hideBadge u8`, `mapIdx u8`, `isPrivate u8`, `gameModeId u8`.

Live example: `3e 15 00 10 "dnq6z6oje7aa15pi" 06 "BlzLaw" 0c "YolkCaptain1" 00 02 1c 0c b8 0b ... 00 40 00 02`
→ id 0, name `BlzLaw`, safeName `YolkCaptain1`, class 0, team 2, primary 3100 (EGGK-47), secondary 3000, hp 94, mapIdx 64, mode 2.

### syncThem (35) live layout (33 bytes)

```
u8  opcode = 35
u8  playerId
i16 x, i16 y, i16 z      // fixed floats /256
u8  climbing
repeat 3 times (8 bytes each):
  u8  controlKeys        // W=1, S=2, A=4, D=8, Space=16 (other bits exist, e.g. 0x20)
  u8  keymask            // XOR table: W=0x70, S=0x90, A=0x09, D=0x07; combinations XOR
  u24 yaw                // radU: u24 / 2,097,152 radians
  u16 pitch              // rad: u16 / 8192 - PI
  u8  scale              // usually 100
```

Live 1.2 adds the `keymask` byte to yolkbot 1.5's 7-byte sample. Example static-view sample: `00 00 0b 53 79 88 64 64` → keys 0, keymask 0, yaw 0x79530b/2^21 = 3.791 rad, pitch 0x6488/8192−π = 0.000 rad, scale 100.

### Outgoing control packets (live 1.2)

**`requestRespawn` (48)**: one byte `0x30`. Server replies with `respawn` (44) carrying spawn position and ammo; the local state indices reset (first following `syncMe` uses 0).

**`syncMe` (54)**: 66-byte frame: `36 prevServerStateIdx localStateIdx` then 3 × 21-byte samples.

```
u8  opcode = 54
u8  prevServerStateIdx     // last serverStateIdx from server syncMe reply; 0 after respawn
u8  localStateIdx           // starts 0, increments by 3 each syncMe frame
repeat 3 times (21 bytes each):
  u8  keys                   // same bit flags as syncThem
  u8  keymask                // XOR table: W=0x70, S=0x90, A=0x09, D=0x07
  u8  shots                  // 1 on a fire tick, else 0
  string coords              // length byte 8 + 8 UTF-16LE chars
  u8  100                    // scale
```

The web client builds at 30 Hz and sends every 3 ticks (100 ms). The server `syncMe` reply echoes `localStateIdx` in payload byte 1 and returns its own `serverStateIdx` in byte 2; broadcast `syncThem` for the local player shows the accepted movement and view.

**`coords` view string** (recovered from live `render_bg.wasm` functions 614/809):

1. `yaw_q = clamp(round(yaw / 2π × 65535), 0, 65535)` and `pitch_q = clamp(round((pitch + 1.5) / 3 × 32767), 0, 65535)`.
2. `coords_key` = base-36 value of the last four characters of the local player's `unique_id` (case-insensitive, `u16`; overflow or bad characters → 0). Example: unique_id ending `10z5` → key `0xbb31`; ending `17hu` → `0xdc32`.
3. Let `A = yaw_q`, `B = pitch_q`, `C = coords_key ^ yaw_q`; pack three 16-bit words into 8 characters from alphabet `ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/` (exact bit packing in `src/control.rs`, `encode_coords_words`).

Verified against 750 captured outgoing samples from three sessions (`input_probe`, `view_probe`, `play_live2`) with zero encode/decode mismatches.

### Outgoing one-shot action frames (live 1.2)

Captured with `tools/capture_action_probe.py` and checked in live script runs (`--script`):

| Action | Wire bytes | Notes |
| --- | --- | --- |
| `reload` | `2b` | Opcode 43, no payload |
| `swapWeapon` | `00 <slot 0/1>` | Opcode 0 + target slot. Server does not echo your own swap to you; `syncMe` ack shows the new active slot's ammo |
| `melee` | `18` | Opcode 24, no payload |
| `throwGrenade` | `19 <float power>` | Opcode 25 + 2-byte fixed float 0..1 (`power=0.5` → `19 00 80`, tap captured `19 00 00`, script power 0.5 broadcast by server) |
| `chat` | `22 <string>` | Opcode 34 + UTF-16 string. Guest accounts may be muted/ignored by server |
| `switchTeam` | `0d` | Opcode 13, no payload; works while waiting to respawn |
| `changeCharacter` | `0e <class 0-6>` | Opcode 14 + class index |
| `pause` | `0f` | Opcode 15, no payload |
| `keepAlive` | `38` | Opcode 56, no payload; builder live-sent on a timer with no errors |
| `gameOptions` | `10 <gravity u8> <damage u8> <regen u8> <flags u8> <7 weapon-disabled u8>` | Opcode 16, 11 payload bytes. Private-game owner replies to server `requestGameOptions` (`12`) with its settings |
| `requestRespawn` | `30` | Opcode 48, no payload |

### Private-game `requestGameOptions` (18) and `gameOptions` (16)

- A newly created private game sends a single-byte `0x12` (`requestGameOptions`) to the owner; the live JS calls `sendGameOptions()` on that event.
- The owner replies with opcode `0x10` (`gameOptions`) followed by `gravity u8, damage u8, healthRegen u8, flags u8, weaponDisabled[7] u8` (the same layout the server uses when it sends `gameOptions` back). Live defaults are `4, 4, 4, 0` and seven zero bytes (`10 04 04 04 00 00 00 00 00 00 00 00`).
- The client answers with the default when it receives `0x12`; the server echoed `gameOptions gravity=4/4 damage=4/4 regen=4/4 flags=0 disabled=[0,...]` in a live private run on map 64 with 0 decode errors. Server `GameOptions` values are logged as raw bytes (`gravity/4`, `damage/4`, `regen/4`).

Fire has no separate one-shot frame: hold fire by setting `KEY_FIRE` (32) and `shots=1` in each 30 Hz `syncMe` sample (verified in captured mouse-hold traffic).

### `syncMe` reply ammo and active slot

Live `syncMe` acks include `rounds` and `store` for the **currently active weapon slot** (not always slot 0). After the client sends `swapWeapon(1)`, the server's next ack may still describe the old slot, then the following ack describes the new slot. `World::request_local_swap` waits two acks before switching `active_slot`, so acks are stored in the right slot. Details in [[Input and Prediction]].

### metaGameState (53) in Spatula mode

Captures:
- 14-byte frame: `35 02 00 02 00 0c 01 fe 04 bb 05 ff ff 2f` → `metaGameState` (12 payload bytes) + separate `0x2f` (`clientReady`).
- 13-byte frame: `35 03 00 00 00 2e 09 00 02 6e 09 01 02` → only `metaGameState`.

Payload decode: team1 = 2, team2 = 2, x = 0x010c/256 = 1.05, y = 0x04fe/256 = 4.99, z = 0x05bb/256 = 5.73, controlledBy = 255, controlledByTeam = 255. `0x2f` is **not** part of metaGameState; the decoder now emits `MetaGameState` and then parses the leftover byte as `Packet::ClientReady`.

## 6. Sources

- Live client JS: `https://shellshock.io/js/shellshock.js` (save to `analysis/raw/shellshock.js`)
- yolkbot 1.5.12 npm package (`analysis/raw/yolkbot/package/dist/packets/*.js`) — layouts for older/near-current packets
- LegacyShell repo/wiki (`server-game`, `src/shell/comm.js`, `wire-protocol.md`) — useful concepts, but older numeric format; do not trust its float scale
- Live captures from `tools/capture_web.py` and probe tools (see [[Wire Captures]])
- Live map catalog from `var oi=[...]` in `shellshock.js`; extractor `tools/extract_map_catalog.py` (see [[Map Catalog]])
- Live engine research: `render_bg.wasm` and asset pipeline (see [[Live Engine and WASM]])

## Linked notes

[[Project Context]] · [[Architecture]] · [[Input and Prediction]] · [[Playable Terminal Client]] · [[Map Catalog]] · [[Wire Captures]] · [[Live Engine and WASM]] · [[Roadmap]]
