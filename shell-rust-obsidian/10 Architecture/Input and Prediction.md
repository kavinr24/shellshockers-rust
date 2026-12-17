# Input, Prediction and Scripts

Modules: `src/input.rs`, `src/prediction.rs`, `src/script.rs`. Added in commit `0dbcc67` and used by both `--control`/`--script` and `--play`.

## PlayerInput (`src/input.rs`)

- Holds movement/scope key bits (W=1, S=2, A=4, D=8, Space=16, Scope=128), fire hold state, view `yaw`/`pitch`, and a queue of `ImmediateAction`.
- Key bit constants also include Fire=32 and Melee=64 (definition complete; fire is sent by setting `KEY_FIRE` and `shots=1` in the sample, as captured live).
- `fire_held()` sets `KEY_FIRE` and `shots=1` in each 30 Hz `outgoing_sample`. This matches captured mouse-hold traffic: every held tick had `keys |= 32` and `shots=1`.
- Yaw is normalised to `[0, 2π)`; pitch is clamped to `[-1.5, 1.5]`.
- `ImmediateAction`: `Respawn`, `SwapWeapon(u8)`, `Reload`, `ThrowGrenade(f32)`, `Melee`, `Chat(String)`, `SwitchTeam`, `Pause`, `ChangeCharacter(u8)`, `KeepAlive`. `game::action_frame` maps each to its live wire bytes and log label.

## LocalPredictor (`src/prediction.rs`)

- Dead-reckoning horizontal prediction at 30 Hz from held movement bits and view yaw, using the live map `CollisionGrid` when loaded (`LocalPredictor.collision: Option<Arc<CollisionGrid>>`).
- Yaw convention from live data: forward = `(-sin(yaw), -cos(yaw))`, right = `(cos(yaw), -sin(yaw))`; diagonal input is normalised.
- Constants: `MOVE_SPEED = 1.55` (measured from live acks; the earlier 5.8 guess caused constant pull-back), `SNAP_DISTANCE = 1.0`, `CORRECTION_BLEND = 0.35` (legacy no-ack path only), `HISTORY_CAP = 1200` (about 5 s at 240 Hz fine steps), `MAX_REALTIME_STEP = 1/120`.
- `reset(pos)` on local respawn; `step(dt, yaw, keys)` every 30 Hz tick stores `HistoryStep { state_idx, keys, yaw, dt, pos }` with `state_idx` wrapping at 255 like the wire field. Used by headless/terminal modes.
- Live 3D mode steps prediction on the **render thread**: `liveview.rs` calls `predictor.step_realtime(dt, yaw, keys)` every rendered frame with the real frame time, split into substeps <= 1/120 s (each substep uses real `dt / steps`, not a fixed 1/120 s). `step_realtime` calls `step_fine` per substep, which tags steps with the next sample index; `advance_sample()` increments `state_idx` when the network task's 30 Hz `syncMe` tick builds a sample. The window's `sync_input` runs just before `step_realtime` in the same frame, so keys and view take effect on that frame. Acks anchor to the matching sample boundary. `LiveView.predictor` is shared; the network task only closes samples, reconciles acks, resets on respawn and sets collision. `sync_tick` uses `MissedTickBehavior::Burst` so the average send rate stays 30 Hz. World snapshots still publish every 16 ms.
- `reconcile(server_pos, Some(local_state_idx), false)` on `syncMe` acks: find the history step with that state index, rewind to the server position, replay all newer unacked steps through the same movement/collision, update their stored positions and set `predicted`. The error is measured at the acked state, not against the already-ahead prediction. Duplicate/stale acks are ignored (height still synced). Without an ack index, old blend/snap logic stays for tests.
- Ack mapping observed live: ack `L` is the server position after `L` local samples (ack 0 = start; 3 = after 3 samples); live sends 3 samples per 100 ms.
- This is not full physics (no gravity/jump/vertical collision); collision is horizontal circle-vs-cell with per-axis sliding, radius 0.32. `.wedge` stairs are not solid, so they are walk-through for now.
- Live check (2026-12-16, `--move --seconds 9`, uswest): `predErr` 0.00 at first acks, 0.07, then 0.15 with `predSnaps=0`; 970 packets, 0 decode errors. Earlier build with speed 5.8 had `predErr` 0.58–1.39 and snaps at walls. Final live-window test on map 64 showed forward movement and blocking at a wall in both top-down and first-person views.
- Input-delay pass (2026-12-16): v1 ran prediction at 30 Hz in the network task, published at 20 Hz (`ui_tick` 50 ms) with exponential camera smoothing. A 120 Hz `pred_tick` was added next, but the user still saw stutter in the local window while the web client saw smooth movement. Cause: fixed 1/120 s per-tick stepping on a jittery timer made predicted speed differ from the server, so every ack shifted the camera, and 120 Hz updates sampled at 60 Hz frames juddered; sync ticks also used Delay and lost time. Final fix: render-frame real-time `step_realtime` in the window, Burst 30 Hz sync ticks, shared `LiveView.predictor`, and a 240 FPS cap without vsync. Live log: steady `fps=240 frame_ms=4.17 max_frame_ms=4.3-6.6 ms`, `predErr` 0.00-0.10, `snaps=0` while walking. Tests: `fine_steps_replay_against_wire_sample_acks`, `realtime_steps_follow_wall_clock_time_at_any_frame_rate`, `realtime_substeps_keep_collision_and_replay_acks`; 72 tests pass.

## ScriptRunner (`src/script.rs`)

Command string separated by `;` or newlines. Commands:

| Command | Effect |
| --- | --- |
| `wait <secs>` | Do nothing for a duration |
| `hold <keys> [secs]` | Hold key letters (`w/a/s/d/jump/fire/scope` or compact `wf` etc.) |
| `fire <secs>` | Hold fire |
| `yaw <rad>`, `turn <dyaw>`, `pitch <rad>`, `pitchby <dpitch>` | Set/turn view |
| `look <yaw> <pitch>` | Set both view angles |
| `respawn` | Queue `requestRespawn` |
| `reload`, `melee`, `pause`, `keepalive`, `team` | Queue matching one-shot action |
| `swap <0/1>`, `grenade <power>`, `class <0-6>` | Queue matching action |
| `chat <text>` | Queue chat message |

`--script` implies `--control`, disables automatic respawn retry (scripts must ask for respawn), and cannot be combined with `--play`.

### Live script verification (2026-12-16)

Command (17 s, uswest; after metaGameState fix):

```bash
cargo run -- --session analysis/session.json --region useast --seconds 17 --keepalive 3 \
  --script "wait 1.5; respawn; wait 1.5; yaw 0.45; pitch 0.05; hold wf 0.8; wait 0.5; reload; wait 2.4; swap 1; wait 0.5; fire 0.5; wait 0.8; swap 0; wait 0.5; grenade 0.5; wait 0.8; melee; wait 0.6; chat gg"
```

- Joined as player #14 on Outer Reach Eggsmas (map 68), auto-respawned, movement accepted, fired, reloaded and swapped.
- Totals: 1,010 frames, 1,058 packets, 0 decode errors, actions=7, keepAlives=3, syncSent=71, RTT ~75 ms. Server broadcast our own `throwGrenade player=14 origin=(15.2,5.3,11.9) vel=(-0.13,0.04,-0.26)`.
- Earlier longer script (23 s) on uswest ran before the two fixes: 1,395 packets, 3 decode errors from 13-byte Spatula metaGameState; found that `metaGameState` payload is variable only because a separate `0x2f` packet can follow it, and that `syncMe` ack reports the active slot's ammo.
- Death in the middle of a script cancels later samples until the next `respawn` command, as expected.

## Active weapon slot and `syncMe` ack

Live observation: after sending `swapWeapon(1)`, the server does **not** echo `swapWeapon` for the local player. Instead, the next `syncMe` ack reports the active slot's `rounds/store`. In the script run, the first ack after swap still carried primary ammo, the second ack carried secondary ammo.

`World::request_local_swap(slot)` stores `PendingSwap { slot, acks_left: 2 }`; `World::apply(SyncMe)` counts down acks, switches `active_slot` on the second ack, then writes that ack's ammo into the new slot. Server `swapWeapon` packets for the local player (if ever seen) or a local respawn/changeCharacter clear the pending swap. This avoids writing secondary ammo into the primary slot.

## Related protocol fixes

- Spatula `metaGameState` payload is 12 bytes after opcode (13 total); 14-byte frames are that packet followed by a separate `0x2f` clientReady byte. See [[Network Protocol]].
- `SyncMe` 13 bytes includes `rounds`/`store` for the active slot.

## Linked notes

[[Playable Terminal Client]] · [[Architecture]] · [[Network Protocol]] · [[Wire Captures]] · [[Roadmap]]
