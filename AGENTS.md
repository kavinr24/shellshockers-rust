# Agent Context — shellshockers-rust

## What this is

A Rust desktop client rewrite of Shell Shockers that speaks the live game protocol. Milestone 1: headless Rust network client joins a public game, performs the binary handshake, decodes live packets, and keeps the ping loop alive. Milestone 2: outgoing player control — respawn, live `coords` view encoding, 30 Hz `syncMe` samples, action builders, world model, input/prediction/scripts, and a playable terminal client (`--play`). Native 3D rendering and mouse aim are next.

Full protocol notes and research live in the Obsidian vault at `shell-rust-obsidian/` (start with `Welcome.md`). Read `shell-rust-obsidian/10 Architecture/Network Protocol.md` before changing protocol code.

## Layout

- `src/` — Rust client (`buffer.rs`, `protocol.rs`, `session.rs`, `matchmaker.rs`, `control.rs`, `world.rs`, `input.rs`, `prediction.rs`, `script.rs`, `terminal.rs`, `maps.rs`, `mapdata.rs`, `game.rs`, `main.rs`)
- `tools/` — Python helpers: `capture_web.py`, `show_capture.py`, `explore_auth.py`, `get_session.py`, `capture_play.py`, `capture_input_probe.py`, `capture_view_probe.py`, `capture_action_probe.py`, `extract_map_catalog.py`, `map_assets.py`
- `analysis/` — git-ignored raw captures, downloads, and `session.json`
- `shell-rust-obsidian/` — Obsidian vault with context and notes

## Current status

Milestone 1 works live: `cargo run -- --session analysis/session.json --seconds 15` joins a public match and decodes live packets. Matchmaker needs browser-like `Origin` + `User-Agent` headers (handled in `matchmaker::connect`). Guest sessions expire; refresh with `get_session.py`.

Milestone 2 active control works live: `requestRespawn`, `coords` key from the local `unique_id`, 30 Hz samples in `syncMe`, live `syncThem` layout `keys u8, keymask u8, yaw u24, pitch u16, scale u8`. Actions are live verified with `--script` (reload, swap, grenade, melee, chat request, pause, keepAlive). `--play` is a playable terminal alpha: crossterm HUD, radar, scoreboard, feed, chat, keyboard controls, local prediction and manual respawn. Terminal UI logic is unit tested; it has not yet been visually checked in a real terminal. Protocol notes: Spatula `metaGameState` payload is 12 bytes (a trailing `0x2f` is a separate packet); `syncMe` ack ammo is for the active slot and own swaps are not echoed. Map catalog `src/maps.rs` comes from `var oi=[...]` in `shellshock.js` (116 maps); `--list-maps` prints it, `--play-type 1 --map 64` creates a private game on that map (live verified, owner replies to `requestGameOptions` with default `gameOptions`). `src/mapdata.rs` parses live map manifests (`tools/map_assets.py --map 64`) and the shared `models/map.glb` prefab kit (1,047 prefabs, 172,939 verts, 103,479 tris on map 64; 41/45 map prefab keys matched, missing four `SPECIAL.*` markers). `--inspect-map-dir` prints stats. Next: manual `--play` check, lightmap/lighting research, native wgpu renderer.

## Commands

```bash
cargo build
cargo test
python tools/get_session.py --out analysis/session.json   # fresh guest session via real browser login
cargo run -- --session analysis/session.json --seconds 20 # live join + decoded packet log
cargo run -- --session analysis/session.json --seconds 18 --move --yaw 0 --pitch 0 # respawn + live movement
cargo run --release -- --session analysis/session.json --play                 # playable terminal mode
cargo run -- --session analysis/session.json --region useast --seconds 17 --keepalive 3 \
  --script "wait 1.5; respawn; wait 1.5; yaw 0.45; hold wf 0.8; reload; wait 2; swap 1; fire 0.5; grenade 0.5; melee; chat gg"
python tools/extract_map_catalog.py analysis/raw/shellshock.js --rust src/maps.rs  # refresh maps
cargo run -- --list-maps                                                      # print map catalog
cargo run -- --play-type 1 --map 64 --region useast --seconds 8 --control --move # private map test
python tools/map_assets.py --map 64 --out analysis/maps/map64                  # fetch map assets
cargo run -- --inspect-map-dir analysis/maps/map64                             # parse manifest + GLB
```

## Rules

- No cheat/exploit features. Normal client protocol only.
- Never commit `analysis/` contents, `session.json`, or `*.har`.
- Turnstile must be solved by the real browser flow; do not bypass it.
- Commit often (plain messages, no AI attribution footer — the user's git hook strips those). Do not push unless asked.
- Update the vault (protocol notes, roadmap, session log) when you learn or change something.
- The vault folder is `shell-rust-obsidian` (renamed from `shell-rust`).
