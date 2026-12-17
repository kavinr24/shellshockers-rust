//! Local player input state: held keys, view angles and queued live actions.

use crate::control::{
    self, KEY_BACK, KEY_FIRE, KEY_FORWARD, KEY_JUMP, KEY_LEFT, KEY_RIGHT, KEY_SCOPE, OutgoingSample,
};
use std::collections::VecDeque;
use std::f64::consts::TAU;

/// Immediate one-shot action to send to the server.
#[derive(Debug, Clone, PartialEq)]
pub enum ImmediateAction {
    Respawn,
    SwapWeapon(u8),
    Reload,
    ThrowGrenade(f32),
    Melee,
    Chat(String),
    SwitchTeam,
    Pause,
    ChangeCharacter(u8),
    KeepAlive,
}

/// Interactive state for the local player. The game loop samples this at 30 Hz
/// to build `syncMe` frames and drains queued one-shot actions.
#[derive(Debug, Clone)]
pub struct PlayerInput {
    keys: u8,
    fire: bool,
    pub yaw: f64,
    pub pitch: f64,
    actions: VecDeque<ImmediateAction>,
}

impl Default for PlayerInput {
    fn default() -> Self {
        Self::new(0.0, 0.0)
    }
}

impl PlayerInput {
    pub fn new(yaw: f64, pitch: f64) -> Self {
        Self {
            keys: 0,
            fire: false,
            yaw: normalize_yaw(yaw),
            pitch: pitch.clamp(-1.5, 1.5),
            actions: VecDeque::new(),
        }
    }

    pub fn keys(&self) -> u8 {
        self.keys & (KEY_FORWARD | KEY_BACK | KEY_LEFT | KEY_RIGHT | KEY_JUMP | KEY_SCOPE)
    }

    #[allow(dead_code)]
    pub fn fire_held(&self) -> bool {
        self.fire
    }

    #[allow(dead_code)]
    pub fn is_held(&self, bit: u8) -> bool {
        self.keys & bit != 0
    }

    pub fn set_key(&mut self, bit: u8, pressed: bool) {
        if pressed {
            self.keys |= bit;
        } else {
            self.keys &= !bit;
        }
    }

    #[allow(dead_code)]
    pub fn toggle_key(&mut self, bit: u8) {
        self.keys ^= bit;
    }

    pub fn set_fire(&mut self, held: bool) {
        self.fire = held;
    }

    /// Replace movement/scope bits and fire state (used by timed scripts).
    pub fn set_held(&mut self, keys: u8, fire: bool) {
        self.keys = keys & (KEY_FORWARD | KEY_BACK | KEY_LEFT | KEY_RIGHT | KEY_JUMP | KEY_SCOPE);
        self.fire = fire;
    }

    pub fn clear_held(&mut self) {
        self.keys = 0;
        self.fire = false;
    }

    pub fn set_view(&mut self, yaw: f64, pitch: f64) {
        self.yaw = normalize_yaw(yaw);
        self.pitch = pitch.clamp(-1.5, 1.5);
    }

    pub fn turn(&mut self, delta_yaw: f64, delta_pitch: f64) {
        self.set_view(self.yaw + delta_yaw, self.pitch + delta_pitch);
    }

    pub fn queue(&mut self, action: ImmediateAction) {
        self.actions.push_back(action);
    }

    pub fn take_actions(&mut self) -> Vec<ImmediateAction> {
        self.actions.drain(..).collect()
    }

    pub fn clear_actions(&mut self) {
        self.actions.clear();
    }

    #[allow(dead_code)]
    pub fn pending_action_count(&self) -> usize {
        self.actions.len()
    }

    /// Build one 30 Hz `syncMe` sample.
    pub fn outgoing_sample(&self, coords_key: u16) -> OutgoingSample {
        let mut keys = self.keys();
        let shots = if self.fire {
            keys |= KEY_FIRE;
            1
        } else {
            0
        };
        OutgoingSample {
            keys,
            shots,
            coords: control::encode_view(self.yaw, self.pitch, coords_key),
        }
    }
}

pub fn normalize_yaw(yaw: f64) -> f64 {
    yaw.rem_euclid(TAU)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_bits_and_fire_make_live_sample() {
        let mut input = PlayerInput::new(0.5, 0.1);
        input.set_key(KEY_FORWARD, true);
        input.set_key(KEY_RIGHT, true);
        input.set_key(KEY_JUMP, true);
        input.set_fire(true);
        let sample = input.outgoing_sample(0xdc32);
        assert_eq!(sample.keys, KEY_FORWARD | KEY_RIGHT | KEY_JUMP | KEY_FIRE);
        assert_eq!(sample.shots, 1);
        assert_eq!(sample.coords.len(), 8);
        input.set_fire(false);
        let sample = input.outgoing_sample(0xdc32);
        assert_eq!(sample.shots, 0);
        assert_eq!(sample.keys & KEY_FIRE, 0);
    }

    #[test]
    fn view_is_normalized_and_pitch_is_clamped() {
        let mut input = PlayerInput::new(-0.5, 5.0);
        assert!((input.yaw - (TAU - 0.5)).abs() < 1e-9);
        assert_eq!(input.pitch, 1.5);
        input.turn(TAU + 0.75, -10.0);
        assert!((input.yaw - 0.25).abs() < 1e-9);
        assert_eq!(input.pitch, -1.5);
    }

    #[test]
    fn actions_are_drained_in_order() {
        let mut input = PlayerInput::default();
        input.queue(ImmediateAction::Reload);
        input.queue(ImmediateAction::SwapWeapon(1));
        assert_eq!(input.pending_action_count(), 2);
        assert_eq!(
            input.take_actions(),
            vec![ImmediateAction::Reload, ImmediateAction::SwapWeapon(1)]
        );
        assert!(input.take_actions().is_empty());
    }
}
