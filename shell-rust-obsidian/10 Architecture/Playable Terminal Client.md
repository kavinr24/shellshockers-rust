# Playable Terminal Client

Status (2026-12-16): **playable terminal alpha / fallback** in `src/terminal.rs` (commit `250a446`). It joins a live match, auto-respawns once, and lets a player move, look, fire, reload, swap weapons, throw grenades, melee, pause, chat, read the HUD/radar/scoreboard, and respawn after death with the keyboard. The main client is now the native 3D window: see [[Live 3D Client]].

## Run

```bash
python tools/get_session.py --out analysis/session.json
cargo run --release -- --session analysis/session.json --play
# optional: --region useast --game-type 2 --class 0 --name RustyEgg --seconds 60
```

With `--play` and no `--seconds`, the client stays in the match until `Esc` or `Ctrl+C` or the server closes the socket. Play mode turns on `control`, uses a 5 s `keepAlive` timer by default, and suppresses normal log lines so they do not draw over the screen.

## Controls

| Key | Action |
| --- | --- |
| `W` `A` `S` `D` | Move forward/back/strafe left/right (held key bits) |
| `Space` | Jump while alive; respawn while dead |
| `V` (hold) | Scope key bit (`KEY_SCOPE`) |
| `J` (hold) | Fire: every 30 Hz sample has `KEY_FIRE` and `shots=1` |
| `R` | `reload` (`43`) |
| `E` | `swapWeapon` to the other slot (`00 00/01`) |
| `Q` | `throwGrenade` with power `1.0` when grenades > 0 (`19` + fixed float) |
| `F` | `melee` (`18`) |
| `P` | `pause` (`0f`) |
| Arrow keys | Look: Left/Right change yaw by 0.10 rad, Up/Down change pitch by 0.05 rad |
| `T` | Respawn while dead |
| `Enter` | Open chat while alive; send chat while typing; respawn while dead |
| `Backspace` / `Esc` in chat | Delete char / cancel chat |
| `Esc` or `Ctrl+C` | Quit and restore the terminal |

Chat is capped at 80 characters and adds `You: <text>` to the local feed before sending `chat` (`34` + string). Names and feed text are stripped of control characters before drawing.

## Screen layout

- Header: mode, map `#index name` (from `src/maps.rs`), team scores, player count/limit, RTT, decoded packets, decode errors.
- Local lines: id, name, team, HP (+ shield), ALIVE/DEAD, active weapon and ammo, grenades, K/D/streak; next line has predicted position, yaw/pitch, slot, prediction error/snaps, sync/action counts.
- Left box: 22-unit radar centred on the local predicted position. `@` you, `T` teammate, `E` enemy, `S` Spatula carrier, `x` dead player, `*` item, `+`/`-`/`|` border.
- Right panel: top players sorted by kills/deaths/streak with class and distance; local player is always pinned in the list. Bottom rows show the Spatula carrier/position or KOTC zone state.
- Feed: last lines from `World::feed` (joins, kills, chat, pickups, explosions, respawns).
- Status/help: two control lines and a last line for connecting text, "You are down. Press T or Space to respawn.", or the chat prompt.

## Implementation notes

- `TerminalUi::enter()` requires stdin and stdout to be a TTY, enables raw mode, enters the alternate screen, hides the cursor and (on Unix) tries to push keyboard enhancement flags for key-release events. `Drop` always restores the screen, cursor and raw mode.
- `game::run_game` polls terminal events every 50 ms in the Tokio select loop and redraws a full padded frame (MoveTo(0,0), write, flush). `render_frame` is pure and unit tested (exact line count and width, HUD/radar/panel text, chat prompt, control-char stripping).
- On Windows, key release events come from the console key-up records. On terminals that do not send key-release events, movement keys can stick; use a terminal with key-release support (or Windows Terminal/conhost).
- Key handlers are pure and tested: press/release for movement/fire/scope, one-shot actions only on `KeyEventKind::Press` (key repeat ignored), chat editing, dead-state respawn, Esc/Ctrl+C quit.

## What is verified and what is not

- Verified: `cargo test` (44 tests at this milestone), live headless movement/script runs (0 decode errors), live script actions including respawn, reload, swap, grenade (own server broadcast observed), melee, chat request and keepAlive, live map name lookup.
- **User manual check (Windows Terminal):** movement and look keys worked and stopped when released. Full HUD layout, chat typing and resize behavior were not fully reviewed; the project focus moved to the native 3D window.

## Limitations / next steps

- No 3D view or crosshair yet; aiming uses arrow keys, not a mouse.
- No mouse capture; no scroll/zoom camera.
- Scope is a held key bit, not a zoomed view.
- Mouse + native 3D renderer remains the next major step: see [[Live Engine and WASM]] and [[Map Catalog]].

## Linked notes

[[Architecture]] · [[Input and Prediction]] · [[Network Protocol]] · [[Roadmap]]
