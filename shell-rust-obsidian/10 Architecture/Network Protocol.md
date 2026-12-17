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
   Captured example: `13 0e 02 02 40 12 00 00 00` → id 14, team 2, mode 2 (Spatula), map 64, limit 18, not owner, public.
2. Client sends `clientReady` (`0x2f`) and `eventModifier` (`0x1b`), each a single byte.
3. Server may send `27` (`eventModifier`) once.
4. Client sends `ping` (`0x05`) about once per second; server echoes `ping` (`0x05`). This is also the heartbeat.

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
| radU | 3 | u24 / 2,097,152 (unsigned angle) |
| string | 1+n×2 | u8 length in UTF-16 code units, then each code unit as u16 LE |
| longString | 2+n×2 | u16 length, then UTF-16LE code units |

Note: LegacyShell's older docs use a different `packFloat` scale (300); the live 1.2 client uses `/256`.

### Framing

Frames can contain **stacked packets**: several opcode+payload records back-to-back with no outer length. Read each packet completely to find the next opcode. The client reads frames until the buffer is empty.

Live 1.2 quirks found in captures:

- **`0x3e` (62) marker before `addPlayer`:** captured frames contain `3e 15 ...` where `15` is `addPlayer` (21). Some `addPlayer` packets appear without the marker. Decoder treats a lone `0x3e` followed by `0x15` as a one-byte marker and then parses `addPlayer`.
- **`syncThem` is 33 bytes**, not 30: 3 samples × 8 bytes (see below).
- **`metaGameState` in Spatula mode is 14 bytes** total including the opcode: 12 known bytes + 1 extra byte (observed `2f`), not 12+opcode.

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
| 23 | fire | `id u8, pos x/y/z float, dir x/y/z float` (14 bytes total) |
| 25 | throwGrenade | `id u8, pos x/y/z float, dir x/y/z float` (14 bytes total) |
| 27 | eventModifier | none |
| 28 | hitThem | `id u8, hp u8` |
| 29 | hitMe | `hp u8, dx float, dz float` |
| 30 | collectItem | `playerId u8, type u8, applyToWeapon u8, id u16` (6 bytes total) |
| 34 | chat | `id u8, flags u8, string` |
| 35 | syncThem | `id u8, x/y/z float, climbing u8, 3 samples × 8 bytes` (33 bytes total) |
| 36 | syncAmmo | ammo update (not yet decoded) |
| 37 | die | `killedId u8, killerId u8, u8, u8, damageCause u8` (6 bytes total) |
| 43 | reload | `id u8` (2 bytes total) |
| 44 | respawn | `id u8, seed u16, x/y/z float, primaryRounds u8, primaryStore u8, secondaryRounds u8, secondaryStore u8, grenades u8` (15 bytes total) |
| 45 | respawnDenied | none |
| 47 | clientReady | none (client → server) |
| 53 | metaGameState | mode-dependent; Spatula: `team1 u16, team2 u16, x/y/z float, controlledBy u8, controlledByTeam u8, extra u8` (14 bytes total) |
| 54 | syncMe | `id u8, u8, serverStateIdx u8, x/y/z float, climbing u8, u8, u8` (13 bytes total) |
| 55 | explode | `itemType u8, item u16, x/y/z float, damage u8, radius float` (13 bytes total) |
| 57 | musicInfo | longString |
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
  u8  controlKeys        // bit flags: Forward 1, Back 2, Left 4, Right 8, Jump 16, Fire 32, Melee 64, Scope 128
  u24 yaw                // radU: u24 / 2,097,152
  u16 pitch              // rad: u16 / 8192 - PI
  u8  scale              // observed ~90..104
  u8  reserved           // always 100 in capture; meaning not yet known
```

Older docs (yolkbot 1.5.12) expect 7-byte samples; the live 1.2 server sends 8. Position fields match; the last byte of each sample is still unidentified.

### metaGameState (53) in Spatula mode

Capture: `35 02 00 02 00 0c 01 fe 04 bb 05 ff ff 2f`
→ team1 = 2, team2 = 2, x = 0x010c/256 = 1.05, y = 0x04fe/256 = 4.99, z = 0x05bb/256 = 5.73, controlledBy = 255, controlledByTeam = 255, extra = 47.
The extra byte is probably new in 1.2 (cooldown/timer?); the decoder consumes it so stacked packets stay aligned.

## 6. Sources

- Live client JS: `https://shellshock.io/js/shellshock.js` (save to `analysis/raw/shellshock.js`)
- yolkbot 1.5.12 npm package (`analysis/raw/yolkbot/package/dist/packets/*.js`) — layouts for older/near-current packets
- LegacyShell repo/wiki (`server-game`, `src/shell/comm.js`, `wire-protocol.md`) — useful concepts, but older numeric format; do not trust its float scale
- Live captures from `tools/capture_web.py` (see [[Wire Captures]])

## Linked notes

[[Project Context]] · [[Architecture]] · [[Wire Captures]] · [[Roadmap]]
