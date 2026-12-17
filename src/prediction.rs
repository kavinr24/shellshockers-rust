//! Basic client-side movement prediction for the local player.
//!
//! The predictor advances a dead-reckoning position at 30 Hz from the held
//! movement keys and view yaw. Server `syncMe` acks reconcile it: small errors
//! blend smoothly, large errors (walls, ledges, teleports) snap.

use crate::control::{KEY_BACK, KEY_FORWARD, KEY_LEFT, KEY_RIGHT};
use crate::protocol::Vec3;

/// Estimated live movement speed in world units per second.
pub const MOVE_SPEED: f32 = 5.8;
/// Error above which the predicted position snaps to the server.
pub const SNAP_DISTANCE: f32 = 1.25;
/// Blend factor applied to small server corrections per ack.
pub const CORRECTION_BLEND: f32 = 0.35;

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

#[derive(Debug, Clone, Default)]
pub struct LocalPredictor {
    pub predicted: Vec3,
    pub server: Vec3,
    pub initialized: bool,
    pub last_error: f32,
    pub snaps: u64,
    pub steps: u64,
}

impl LocalPredictor {
    pub fn reset(&mut self, pos: Vec3) {
        self.predicted = pos;
        self.server = pos;
        self.initialized = true;
        self.last_error = 0.0;
    }

    /// Advance prediction by `dt` seconds with the given view and keys.
    pub fn step(&mut self, dt: f32, yaw: f32, keys: u8) {
        if !self.initialized || dt <= 0.0 {
            return;
        }
        let (vx, vz) = move_velocity(yaw, keys);
        self.predicted.x += vx * dt;
        self.predicted.z += vz * dt;
        self.steps += 1;
    }

    /// Reconcile with a server position. Returns true when the predictor snapped.
    pub fn reconcile(&mut self, server_pos: Vec3, force_snap: bool) -> bool {
        if !self.initialized || force_snap {
            self.reset(server_pos);
            if force_snap {
                self.snaps += 1;
            }
            return true;
        }
        self.server = server_pos;
        self.last_error = self.predicted.horizontal_distance(server_pos);
        if self.last_error > SNAP_DISTANCE {
            self.predicted = server_pos;
            self.snaps += 1;
            return true;
        }
        self.predicted.x += (server_pos.x - self.predicted.x) * CORRECTION_BLEND;
        self.predicted.y = server_pos.y;
        self.predicted.z += (server_pos.z - self.predicted.z) * CORRECTION_BLEND;
        false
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

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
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
    fn reconciles_small_errors_and_snaps_large_ones() {
        let mut p = LocalPredictor::default();
        p.reset(Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        });
        p.step(0.1, 0.0, KEY_FORWARD); // predicted z = -0.58, server still at 0
        assert!(!p.reconcile(
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            },
            false
        ));
        assert!(p.snaps == 0);
        assert!(p.predicted.z < 0.0 && p.predicted.z > -0.58);

        // Run into a wall: prediction keeps going, server stays put.
        for _ in 0..20 {
            p.step(0.033, 0.0, KEY_FORWARD);
        }
        assert!(p.reconcile(
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            },
            false
        ));
        assert_eq!(p.snaps, 1);
        assert_eq!(
            p.predicted,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            }
        );
    }
}
