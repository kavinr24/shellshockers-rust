# Live 3D Client

Status (2026-12-16): **live 3D alpha** in `--play3d` (commits `28fc887`, `532e4c4`, `3bd4851`, `1b22a48`, `00c03da`, plus collision/top-down/lighting work). This is the main path toward the desktop game replica. The terminal `--play` mode stays as a fallback and protocol tool.

## Run

```bash
python tools/get_session.py --out analysis/session.json

# public match, native window
cargo run --release -- --session analysis/session.json --play3d

# private game on a chosen map
cargo run --release -- --session analysis/session.json --region useast \
  --play-type 1 --map 64 --game-type 2 --play3d --seconds 60

# start in top-down view (or press M in game)
cargo run --release -- --session analysis/session.json --region uswest \
  --play-type 1 --map 64 --game-type 2 --play3d --topdown --seconds 45
```

Offline map checks:

```bash
./target/release/shellshockers-rs.exe --render analysis/maps/map64 \
  --screenshot analysis/x.png --camera 7,4,2,1.57,0
./target/release/shellshockers-rs.exe --render analysis/maps/map59_mazerunnerc
```

## Controls

| Input | Action |
| --- | --- |
| Click window | Capture mouse for mouse look and fire |
| Mouse | Yaw and pitch |
| `W` `A` `S` `D` | Move (held key bits to `syncMe`) |
| `Space` | Jump while alive; respawn while dead |
| LMB / `J` | Fire while held |
| `R` | Reload |
| `E` / `1` / `2` | Swap weapon / select slot |
| `Q` | Throw grenade |
| `F` | Melee |
| `V` (hold) | Scope: 35° zoom, scope mask and reticle, viewmodel hidden; also sends the scope key bit |
| `M` | Toggle top-down / first-person camera |
| `Tab` (hold) | Scoreboard (hides feed and death/capture panels) |
| `Enter` | Open chat input; `Esc` cancels, `Enter` sends |
| `Esc` | Release mouse first, then close window (or `Ctrl+C` in terminal) |

Top-down view (`M` or `--topdown`) is an over-the-shoulder 3D view: camera 8.2 units up and 3.2 back, aimed ahead of the egg, FOV 58°. It draws your blue egg, yellow base and aim dots and a `YOU` tag. Mouse X turns aim; mouse Y is ignored; scope and viewmodel are disabled; movement follows the camera yaw.

`--seconds N` disconnects the network task after N seconds; the window stays open until you close it.

## Rendering pipeline

- Stack: `wgpu 0.20` + `winit 0.30` + `glam 0.27`, `bytemuck`, `pollster`, `png`. No game engine or UI framework yet.
- Map data: `src/mapdata.rs` decodes the live GLB prefab kit (POSITION, NORMAL, COLOR_0, indices) and bakes node transforms into `PrefabMesh`; manifest placements place prefabs at cell centres `(x+0.5, y, z+0.5)` with quarter-turn rotations. It also parses `sun`, `ambient`, `fog` and `render` into `MapLighting`. Child nodes whose mesh primitives lack `COLOR_0` are collision hulls in the live GLB, not visible art; `append_prefab_node` skips them. Before this, they rendered with the white fallback colour, which caused the random white blocks/strips. Map 64 now renders 886 prefabs, 142,196 vertices, 87,552 triangles (10,608 collider vertices removed).
- Static scene: `src/render.rs` instances all non-`SPECIAL.*` manifest placements and builds one indexed static mesh (map 59: 1,026 prefabs, 510,259 vertices, 302,417 triangles). Shader `src/scene.wgsl` has a full-screen sky gradient in first person / dark slate void in top-down, hemisphere ambient, subtle world-space colour variation, soft wrap sun and tone mapping to stop white clipping, with fog.
- Collision: `src/collision.rs` builds a `CollisionGrid` from manifest placements. Solid prefab suffixes are `.full`, `.aabb`, `.obb`, `.half`; `SPECIAL.*`, `DYNAMIC.*`, `.none`, `.soft`, `.verysoft` and `.wedge` (stairs) are not blocked. Cells span XZ `[x, x+1]`, layer Y `[y-0.5, y+0.5]`; body layer is `floor(pos.y + 0.5)`. Movement resolves X then Z with a circle of radius 0.32 (`PLAYER_RADIUS`), sliding along walls and clamping to map bounds. It is horizontal only; jump/vertical physics are not implemented yet.
- Dynamic scene: `render_scene` draws remote eggs, beaks, guns, items, thin beam tracers, explosions and the first-person EggK-47 viewmodel as coloured boxes/spheres/quads on top of the static mesh. The viewmodel uses camera-space boxes with recoil, shot kick, move bob and a muzzle flash. Remote player positions are smoothed toward server `syncThem` updates each frame (`remote_pos`, exponential blend). Scope zoom uses `Camera::view_proj_fov` / `RenderCore::render_scene_fov` (70° → 35°).
- HUD: `src/liveview.rs` builds 2D overlay quads with a built-in 5×7 bitmap pixel font; shader `src/overlay.wgsl`. No external font or UI library.
- Map assets: `src/assets.rs` is a small HTTPS client (`tokio-rustls`, `webpki-roots`) that downloads the map manifest JSON and caches assets under `analysis/maps/<idx>_<filename>/`. `models/map.glb` is reused from any cached map folder. Legacy `analysis/maps/map<idx>/` folders are still found.
- Offline viewer: `--render <map dir>` opens a free-camera viewer; `--screenshot <png>` with `--camera x,y,z,yaw,pitch` renders one offscreen frame.
- `RenderCore::render_scene_fov` takes a `topdown` flag: global `params.y` selects the sky vs void background in `scene.wgsl`; sky draws before the map with depth write off.

## Live data flow

```text
Tokio task: matchmaker -> game socket -> protocol -> World / LocalPredictor
     |  publishes LiveView { world, pos, yaw, pitch, stats, map assets, ... }  ^
     v                                                                        | input actions + samples
  SharedLive (Mutex)  <---------------------------------------------------  winit/wgpu window (liveview.rs)
```

- `src/live.rs` holds `SharedLive`, `LiveView` and `LiveStats`, shared between the network task (`src/game.rs`) and the window (`src/liveview.rs`).
- The network task drains shared input actions at 30 Hz, sends `syncMe` samples, publishes world/prediction/stats, and auto-fetches live map assets on `gameJoined`.
- The window feeds held keys/mouse deltas into the shared input state, renders the latest snapshot each frame, and posts queued game actions (respawn, reload, swap, grenade, melee, chat).
- Camera: the player `pos.y` is the egg centre (spawn cells sit one layer above ground), so first-person eye = predicted local position + `EYE_HEIGHT` 0.22 (about 0.72 above the ground top), smoothed while alive, snapped on respawn. Initial yaw uses `open_spawn_yaw`: scores solid manifest cells 1–3 cells ahead and prefers directions toward map centre.
- The asset task publishes the `CollisionGrid` into `LiveView.collision`; `game.rs` copies it into `LocalPredictor.collision` each sync tick so prediction uses the same walls as rendering.

## Live verification (2026-12-16)

- **Private map 64 (Mud Gulch Eggsmas, useast):** window opened, map loaded from cache (886 prefabs), clear 3D view with HUD, crosshair, HP/shield bar, ammo `19 / 240`, kill feed, ping and FPS; mouse capture; W movement (`(0.5,5,20.5)` → `(1.89,4.0,20.5)`), firing (11–12 shots, server ammo echo), reload action queued, Esc ×2 clean quit; decoded 259 packets from 251 frames, 0 decode errors.
- **Public match (useast):** joined a public Teams game on map 64 (1947 packets, 0 decode errors). Scoreboard showed 13 players with team swatches and kill/death/score columns; remote name tags and team colours drew; death overlay and respawn hint worked after being killed while idle.
- **Uncached map download:** private `--map 59` (Maze Runner Eggsmas) fetched the manifest at runtime over HTTPS, loaded 1,026 prefabs / 510,259 vertices / 302,417 triangles, and picked an open spawn view.
- **Viewmodel:** live frame shows the blue EggK-47 body, dark rail, orange sight and green hands lower-right, with the HUD still readable.
- **Combat feedback (commit `00c03da`):** live window verified scope zoom with black mask and reticle over a narrow FOV, reload indicator text (`RELOADING...`) next to ammo, muzzle flash at the gun barrel, red damage flash logic on HP/shield drop, and remote interpolation (unit tested, 58 tests). Tracer beams were thinned and started 1.4 units ahead of the eye after a live frame showed thick near-camera wedges; a later live rerun hit a useast server timeout before join, so the final thin-tracer tweak was not viewed live.

## Live verification (collision, prediction, top-down, lighting)

- Headless `--control --move --seconds 9` (uswest): `predErr` 0.00 → 0.07 → 0.15, `predSnaps=0` (older build had 0.58–1.39 and snaps at walls); 970 packets, 0 decode errors.
- Live window on private map 64 (`--play3d --topdown --seconds 40`, uswest): top-down start showed the full map with clear green/gray terrain, dark slate void outside map bounds, blue egg at `YOU` with yellow base and aim dots; no white collider blocks/strips. Captures viewed after moving forward (W 1.0 s) and strafing into a wall (D 1.0 s, blocked), then toggling `M` to first-person and walking into the wall (view stopped flush at the wall, did not pass through). Log: 886 prefabs, 142,196 vertices, 87,552 triangles, 0 decode errors.
- Unit tests: 63 pass, including collision grid filtering/movement and prediction replay/stale-ack/wall tests.

## Known gaps

- Collision is horizontal only: no jump/vertical physics, stair climbing or ceiling checks; jump is only a held key bit (no local jump arc).
- Remote players are simple egg spheres + beak/gun boxes; no `models/egg.glb` yet, no leg animation, no interpolation buffer beyond the latest `syncThem`.
- No lightmap decode, skybox textures, AO or real textures; geometry uses vertex colours only. White collider child meshes are now skipped; remaining white/pale parts (icicles, snow, stockings, candy canes) are real prefabs.
- No audio, no main menu, no server/region/map picker UI yet (all via CLI flags), no account/loadout UI.
- HUD font has uppercase letters, digits and basic punctuation only; no lowercase or accented characters.
- No real reload animation, melee swing, grenade projectile arc or scope lens distortion, and no hit markers or damage numbers; explosions are simple spheres. Muzzle flash, reload text and scope zoom/mask are in.
- No text chat history log panel beyond the feed; scoreboard stats depend on live `die` packets (kills/deaths are tracked locally).
- Window stays open after `--seconds` disconnect (shows disconnected panel) until closed manually.

## Linked notes

[[Architecture]] · [[Live Engine and WASM]] · [[Map Catalog]] · [[Input and Prediction]] · [[Network Protocol]] · [[Playable Terminal Client]] · [[Roadmap]] · [[2026-12-16]]
