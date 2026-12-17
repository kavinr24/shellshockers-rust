//! Client-side movement prediction for the local player.
//!
//! The predictor advances a dead-reckoning position from the held movement
//! keys and view yaw, using the live map collision grid. The live 3D window
//! steps it every rendered frame with the real frame time (`step_realtime`);
//! headless and terminal modes step once per 30 Hz tick (`step`).
//! Server `syncMe` acks reference an earlier local state index: the predictor
//! rewinds to the server position for that state and replays the unacked
//! inputs after it. This keeps movement smooth without pulling the player
//! backward on every late ack.

use crate::collision::{CollisionGrid, PLAYER_RADIUS};
use crate::control::{KEY_BACK, KEY_FORWARD, KEY_LEFT, KEY_RIGHT};
use crate::protocol::Vec3;
use std::collections::VecDeque;
use std::sync::Arc;

/// Measured live movement speed in world units (map cells) per second.
pub const MOVE_SPEED: f32 = 1.55;
/// Error above which the predictor counts a snap/correction.
pub const SNAP_DISTANCE: f32 = 1.0;
/// Blend factor used only by the legacy no-ack reconcile path.
pub const CORRECTION_BLEND: f32 = 0.35;
/// Kept for about 5 seconds of 240 Hz fine steps (or 40 seconds of 30 Hz steps).
const HISTORY_CAP: usize = 1200;
/// Longest fine step for real-time frame stepping (about 1.3 cm of movement).
const MAX_REALTIME_STEP: f32 = 1.0 / 120.0;

pub fn forward_from_yaw(yaw: f32) -> (f32, f32) {
    (-yaw.sin(), -yaw.cos())
}

pub fn right_from_yaw(yaw: f32) -> (f32, f32) {
    (yaw.cos(), -yaw.sin())
}

/// Horizontal velocity for the pressed movement bits and view yaw.
pub fn move_velocity(yaw: f32, keys: u8) -> (f32, f32) {
    let forward = i8::from(keys & KEY_FORWARD != 0) - i8::from(keys & KEY_BACK != 0);
    let strafe = i8::from(keys & KEY_RIGHT != 0) - i8::from(keys & KEY_LEFT != 0);
    if forward == 0 && strafe == 0 {
        return (0.0, 0.0);
    }
    let (fx, fz) = forward_from_yaw(yaw);
    let (rx, rz) = right_from_yaw(yaw);
    let mut vx = fx * forward as f32 + rx * strafe as f32;
    let mut vz = fz * forward as f32 + rz * strafe as f32;
    let len = (vx * vx + vz * vz).sqrt();
    if len > 1.0 {
        vx /= len;
        vz /= len;
    }
    (vx * MOVE_SPEED, vz * MOVE_SPEED)
}

fn simulate_step(
    from: Vec3,
    keys: u8,
    yaw: f32,
    dt: f32,
    collision: Option<&CollisionGrid>,
) -> Vec3 {
    let (vx, vz) = move_velocity(yaw, keys);
    let (dx, dz) = (vx * dt, vz * dt);
    if let Some(grid) = collision {
        grid.move_horizontal(from, dx, dz, PLAYER_RADIUS)
    } else {
        let mut out = from;
        out.x += dx;
        out.z += dz;
        out
    }
}

#[derive(Debug, Clone)]
struct HistoryStep {
    /// Local state index after this sample (wraps at 255 like the wire field).
    state_idx: u8,
    keys: u8,
    yaw: f32,
    dt: f32,
    pos: Vec3,
}

#[derive(Debug, Clone, Default)]
pub struct LocalPredictor {
    pub predicted: Vec3,
    pub server: Vec3,
    pub initialized: bool,
    pub last_error: f32,
    pub snaps: u64,
    pub steps: u64,
    /// Map collision grid, set once the live manifest is available.
    pub collision: Option<Arc<CollisionGrid>>,
    state_idx: u8,
    history: VecDeque<HistoryStep>,
    base_idx: u8,
    base_pos: Vec3,
}

impl LocalPredictor {
    pub fn reset(&mut self, pos: Vec3) {
        self.predicted = pos;
        self.server = pos;
        self.initialized = true;
        self.last_error = 0.0;
        self.state_idx = 0;
        self.base_idx = 0;
        self.base_pos = pos;
        self.history.clear();
    }

    fn simulate_and_record(&mut self, dt: f32, yaw: f32, keys: u8, state_idx: u8) {
        let next = simulate_step(self.predicted, keys, yaw, dt, self.collision.as_deref());
        self.predicted = next;
        self.steps += 1;
        self.history.push_back(HistoryStep {
            state_idx,
            keys,
            yaw,
            dt,
            pos: next,
        });
        while self.history.len() > HISTORY_CAP {
            self.history.pop_front();
        }
    }

    /// Advance prediction by `dt` seconds with the given view and keys.
    /// One 30 Hz wire sample per call (used by headless and terminal modes).
    pub fn step(&mut self, dt: f32, yaw: f32, keys: u8) {
        if !self.initialized || dt <= 0.0 {
            return;
        }
        self.state_idx = self.state_idx.wrapping_add(1);
        self.simulate_and_record(dt, yaw, keys, self.state_idx);
    }

    /// Advance prediction at a finer rate between outgoing wire samples.
    /// Steps are tagged with the next sample index, so a server ack still
    /// anchors at the matching 30 Hz sample boundary.
    pub fn step_fine(&mut self, dt: f32, yaw: f32, keys: u8) {
        if !self.initialized || dt <= 0.0 {
            return;
        }
        let next_idx = self.state_idx.wrapping_add(1);
        self.simulate_and_record(dt, yaw, keys, next_idx);
    }

    /// Advance prediction by the real frame time with the given view and keys.
    ///
    /// The live window calls this once per rendered frame. `dt` is split into
    /// substeps no longer than `MAX_REALTIME_STEP` so fast frames or long
    /// hitches keep wall-clock speed and wall collision stays accurate. Each
    /// substep uses the real `dt`, so the predicted position moves at the same
    /// rate as the clock and the server, with no fixed-step drift.
    pub fn step_realtime(&mut self, dt: f32, yaw: f32, keys: u8) {
        if !self.initialized || dt <= 0.0 {
            return;
        }
        let steps = (dt / MAX_REALTIME_STEP).ceil().max(1.0) as usize;
        let sub_dt = dt / steps as f32;
        for _ in 0..steps {
            self.step_fine(sub_dt, yaw, keys);
        }
    }

    /// Close the current outgoing 30 Hz sample after its fine steps.
    pub fn advance_sample(&mut self) {
        if self.initialized {
            self.state_idx = self.state_idx.wrapping_add(1);
        }
    }

    /// Reconcile with a server position.
    ///
    /// `ack_state` is the echoed `local_state_idx` from `syncMe`: the server
    /// position belongs to the state after that many local samples. The
    /// predictor rewinds to the server position and replays unacked inputs.
    /// Returns true when the correction was large enough to count as a snap.
    pub fn reconcile(&mut self, server_pos: Vec3, ack_state: Option<u8>, force_snap: bool) -> bool {
        if !self.initialized || force_snap {
            self.reset(server_pos);
            if force_snap {
                self.snaps += 1;
            }
            return true;
        }
        self.server = server_pos;
        let Some(ack) = ack_state else {
            self.last_error = self.predicted.horizontal_distance(server_pos);
            if self.last_error > SNAP_DISTANCE {
                self.predicted = server_pos;
                self.snaps += 1;
                return true;
            }
            self.predicted.x += (server_pos.x - self.predicted.x) * CORRECTION_BLEND;
            self.predicted.y = server_pos.y;
            self.predicted.z += (server_pos.z - self.predicted.z) * CORRECTION_BLEND;
            return false;
        };

        let history_match = self.history.iter().rposition(|step| step.state_idx == ack);
        let (anchor_idx, predicted_at_ack) = if let Some(index) = history_match {
            (Some(index), self.history[index].pos)
        } else if ack == self.base_idx
            && self.history.front().map_or(true, |step| step.state_idx != ack)
        {
            (None, self.base_pos)
        } else {
            // Duplicate or stale ack: keep the current prediction, sync height.
            self.last_error = self.predicted.horizontal_distance(server_pos);
            self.predicted.y = server_pos.y;
            return false;
        };

        self.last_error = predicted_at_ack.horizontal_distance(server_pos);
        let snap = self.last_error > SNAP_DISTANCE;
        let mut pos = server_pos;
        let collision = self.collision.clone();
        match anchor_idx {
            Some(index) => {
                for step in self.history.iter_mut().skip(index + 1) {
                    pos = simulate_step(pos, step.keys, step.yaw, step.dt, collision.as_deref());
                    step.pos = pos;
                }
                self.history.drain(..=index);
            }
            None => {
                for step in self.history.iter_mut() {
                    pos = simulate_step(pos, step.keys, step.yaw, step.dt, collision.as_deref());
                    step.pos = pos;
                }
            }
        }
        self.base_idx = ack;
        self.base_pos = server_pos;
        self.predicted = pos;
        if snap {
            self.snaps += 1;
        }
        snap
    }

    #[allow(dead_code)]
    pub fn error_after_reconcile(&self) -> f32 {
        self.predicted.horizontal_distance(self.server)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{KEY_FORWARD, KEY_RIGHT, KEY_SCOPE};
    use crate::mapdata::MapManifest;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    fn origin() -> Vec3 {
        Vec3 {
            x: 0.0,
            y: 5.0,
            z: 0.0,
        }
    }

    #[test]
    fn forward_follows_live_yaw_convention() {
        let (fx, fz) = forward_from_yaw(0.0);
        assert!(close(fx, 0.0) && close(fz, -1.0));
        let (fx, fz) = forward_from_yaw(std::f32::consts::FRAC_PI_2);
        assert!(close(fx, -1.0) && close(fz, 0.0));
        let (rx, rz) = right_from_yaw(0.0);
        assert!(close(rx, 1.0) && close(rz, 0.0));
    }

    #[test]
    fn steps_forward_strafe_and_diagonal_at_constant_speed() {
        let mut p = LocalPredictor::default();
        p.reset(Vec3 {
            x: 0.0,
            y: 3.0,
            z: 10.0,
        });
        p.step(1.0, 0.0, KEY_FORWARD);
        assert!(close(p.predicted.z, 10.0 - MOVE_SPEED));
        assert!(close(p.predicted.x, 0.0));
        assert!(close(p.predicted.y, 3.0));

        p.reset(Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        });
        p.step(1.0, 0.0, KEY_FORWARD | KEY_RIGHT | KEY_SCOPE);
        let dist = (p.predicted.x * p.predicted.x + p.predicted.z * p.predicted.z).sqrt();
        assert!(close(dist, MOVE_SPEED), "dist={dist}");
        assert!(p.predicted.x > 0.0 && p.predicted.z < 0.0);
    }

    #[test]
    fn ack_replays_unacked_inputs_without_stepping_back() {
        let mut p = LocalPredictor::default();
        let start = origin();
        p.reset(start);
        let dt = 1.0 / 30.0;
        for _ in 0..3 {
            p.step(dt, 0.0, KEY_FORWARD);
        }
        let after3 = p.predicted;
        assert!(after3.z < start.z);

        // The first ack names state 0: the server has not seen the 3 new
        // samples yet. Replaying them from the server position keeps the
        // player where they already are.
        assert!(!p.reconcile(start, Some(0), false));
        assert!((p.predicted.z - after3.z).abs() < 1e-4);

        // Ack state 3 matches our state-3 position: no correction, no jump.
        assert!(!p.reconcile(after3, Some(3), false));
        assert!((p.predicted.z - after3.z).abs() < 1e-4);
        assert_eq!(p.snaps, 0);

        // More steps, then ack state 3 with a slightly corrected server pos.
        for _ in 0..3 {
            p.step(dt, 0.0, KEY_FORWARD);
        }
        let after6 = p.predicted;
        let server3 = Vec3 {
            z: after3.z - 0.01,
            ..after3
        };
        assert!(!p.reconcile(server3, Some(3), false));
        let expected_tail = after6.z - after3.z;
        assert!((p.predicted.z - (server3.z + expected_tail)).abs() < 1e-4);
    }

    #[test]
    fn large_error_counts_as_snap_and_still_replays_tail() {
        let mut p = LocalPredictor::default();
        p.reset(origin());
        let dt = 1.0 / 30.0;
        for _ in 0..3 {
            p.step(dt, 0.0, KEY_FORWARD);
        }
        let after3 = p.predicted;
        let far = Vec3 {
            z: after3.z - 5.0,
            ..after3
        };
        assert!(p.reconcile(far, Some(3), false));
        assert!((p.predicted.z - far.z).abs() < 1e-4);
        assert_eq!(p.snaps, 1);
    }

    #[test]
    fn fine_steps_replay_against_wire_sample_acks() {
        let mut p = LocalPredictor::default();
        let start = origin();
        p.reset(start);
        let fine_dt = 1.0 / 120.0;
        for _ in 0..3 {
            for _ in 0..4 {
                p.step_fine(fine_dt, 0.0, KEY_FORWARD);
            }
            p.advance_sample();
        }
        let after3 = p.predicted;
        assert!((after3.z - (start.z - MOVE_SPEED / 10.0)).abs() < 1e-4);

        // First ack names sample 0: replay all fine steps from the server start.
        assert!(!p.reconcile(start, Some(0), false));
        assert!((p.predicted.z - after3.z).abs() < 1e-4);

        // Ack sample 3 with a small server correction; unacked fine steps replay.
        for _ in 0..4 {
            p.step_fine(fine_dt, 0.0, KEY_FORWARD);
        }
        let tail = MOVE_SPEED / 30.0;
        let after_tail = p.predicted;
        let server3 = Vec3 {
            z: after3.z - 0.02,
            ..after3
        };
        assert!(!p.reconcile(server3, Some(3), false));
        assert!((p.predicted.z - (server3.z - tail)).abs() < 1e-4);
        assert!((p.predicted.z - (after_tail.z - 0.02)).abs() < 1e-4);
        assert_eq!(p.snaps, 0);
    }

    #[test]
    fn realtime_steps_follow_wall_clock_time_at_any_frame_rate() {
        for fps in [30.0f32, 60.0, 144.0, 240.0] {
            let mut p = LocalPredictor::default();
            let start = origin();
            p.reset(start);
            let dt = 1.0 / fps;
            let frames = fps.round() as usize;
            for _ in 0..frames {
                p.step_realtime(dt, 0.0, KEY_FORWARD);
            }
            let moved = start.z - p.predicted.z;
            assert!(
                (moved - MOVE_SPEED).abs() < 0.002,
                "fps={fps} moved={moved}"
            );
            // Every frame moves the same small amount (smooth camera motion).
            let before = p.predicted;
            p.step_realtime(dt, 0.0, KEY_FORWARD);
            let per_frame = before.z - p.predicted.z;
            assert!((per_frame - MOVE_SPEED * dt).abs() < 0.001, "fps={fps} per_frame={per_frame}");
        }
    }

    #[test]
    fn realtime_substeps_keep_collision_and_replay_acks() {
        let manifest = MapManifest::parse(
            r#"{"width": 4, "height": 9, "depth": 4, "data": {
                "generic.dirt.full": [{"x": 1, "y": 5, "z": 1}]
            }}"#,
        )
        .unwrap();
        let mut p = LocalPredictor::default();
        p.collision = Some(Arc::new(CollisionGrid::from_manifest(&manifest)));
        let start = Vec3 {
            x: 1.5,
            y: 5.0,
            z: 2.5,
        };
        p.reset(start);
        // A long 100 ms frame must not tunnel through the wall at z in [1, 2].
        p.step_realtime(0.1, 0.0, KEY_FORWARD);
        assert!(p.predicted.z >= 2.0 + PLAYER_RADIUS - 1e-4);
        p.advance_sample();
        assert!(!p.reconcile(start, Some(0), false));
        assert!(p.predicted.z >= 2.0 + PLAYER_RADIUS - 1e-4);
    }

    #[test]
    fn stale_ack_is_ignored_and_collision_blocks_walls() {
        let manifest = MapManifest::parse(
            r#"{"width": 4, "height": 9, "depth": 4, "data": {
                "generic.dirt.full": [{"x": 1, "y": 5, "z": 1}]
            }}"#,
        )
        .unwrap();
        let mut p = LocalPredictor::default();
        p.collision = Some(Arc::new(CollisionGrid::from_manifest(&manifest)));
        p.reset(Vec3 {
            x: 1.5,
            y: 5.0,
            z: 2.5,
        });
        for _ in 0..20 {
            p.step(1.0 / 30.0, 0.0, KEY_FORWARD);
        }
        // Wall cell (1,5,1) covers z in [1,2]; the player stops just outside
        // the radius boundary, within one 30 Hz step (~0.052) of z = 2.32.
        assert!(p.predicted.z >= 2.0 + PLAYER_RADIUS - 1e-4);
        assert!(p.predicted.z <= 2.0 + PLAYER_RADIUS + 0.06);
        // A duplicate ack for an old, pruned state does nothing.
        let before = p.predicted;
        assert!(!p.reconcile(Vec3 { z: 0.0, ..before }, Some(200), false));
        assert!((p.predicted.z - before.z).abs() < 1e-5);
    }
}
