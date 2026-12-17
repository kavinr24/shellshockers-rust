# Map Catalog

The live client's map list is `var oi=[...]` inside `shellshock.js`. `gameJoined.map_idx` and every `addPlayer.map_idx` are zero-based indices into this array (116 entries on 2026-12-16, version 1.2).

## Fields

| Field | Live example (`map_info(64)`) | Notes |
| --- | --- | --- |
| `filename` | `mudGulchc` | Used for `maps/<filename>.json?<hash>` and `maps/<filename>.lightmap?<hash>` |
| `hash` | `az93pxklzl` | Cache-busting hash for map JSON/lightmap |
| `name` | `Mud Gulch Eggsmas` | Shown in HUD/logs/feed |
| `modes` | `FFA, Teams, Spatula, King` | Mode availability booleans |
| `availability` | `both` (or `private`) | Public/private availability flag |
| `num_players` | `14` | Map player limit |

## Known / verified indices

| Index | Filename | Name | Notes |
| --- | --- | --- | --- |
| 28 | `dirtc` | Dirt Eggsmas | Seen in early live Rust runs (`map_idx=28`) |
| 59 | `mazerunnerc` | Maze Runner Eggsmas | Live log 2026-12-16 `gameJoined map_idx=59 map="Maze Runner Eggsmas"` (hash `1epkcbe77ti`, limit 18) |
| 64 | `mudGulchc` | Mud Gulch Eggsmas | Browser capture (`map_idx=64`) |
| 68 | `outerC` | Outer Reach Eggsmas | Seen in live Rust control runs (`map_idx=68`) |
| 115 | `zoomies` | Zoomies | Last catalog entry |

Only indices 28, 59, 64, 68 and the generated catalog tests have been checked against live logs. If the live map list changes, regenerate `src/maps.rs`.

## Code

- `src/maps.rs`: generated `MAPS: [MapInfo; 116]`, `map_info(idx)` lookup and catalog tests.
- `src/world.rs`: `World::map_info()` returns the static entry for the joined match.
- `src/game.rs`: `gameJoined` log line includes `map="..."`.
- `src/terminal.rs`: HUD header shows `map #<idx> <name>`; feed says "Joined <mode> on <name> (#idx)".
- `tools/extract_map_catalog.py`: parser for `var oi=[...]`, outputs Rust or JSON.

```bash
python tools/extract_map_catalog.py analysis/raw/shellshock.js --rust src/maps.rs
python tools/extract_map_catalog.py analysis/raw/shellshock.js --json | head
```

## Live check

`cargo run -- --session analysis/session.json --region useast --seconds 7 --name MapCheck` joined map 59 and logged:

```
[game] gameJoined: player_id=5 team=1 mode=2 map_idx=59 map="Maze Runner Eggsmas" player_limit=18 owner=false private=false
[game] summary: ... packets=804 ... decodeErrors=0 ...
```

## Next

- Use `filename`/`hash` to fetch map JSON/GLB/lightmap for the renderer. See [[Live Engine and WASM]].
- Add `--map <idx>` when creating private games (`matchmaker` supports a `map` field for `playType=1`) if needed for renderer tests.

## Linked notes

[[Live Engine and WASM]] · [[Network Protocol]] · [[Architecture]] · [[Wire Captures]]
