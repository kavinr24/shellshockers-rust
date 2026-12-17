//! Outgoing player control packets: respawn, movement entries and the live 1.2
//! `coords` view encoder.
//!
//! The layout and encoder were recovered from live captures and the live
//! WASM client (`render_bg.wasm`, functions 614/809 and the base-36 suffix key
//! parser). See `shell-rust-obsidian/10 Architecture/Network Protocol.md`.

use crate::buffer::Writer;
use crate::protocol::CommCode;

/// Key bit for forward (`W`).
pub const KEY_FORWARD: u8 = 1;
/// Key bit for backward (`S`).
pub const KEY_BACK: u8 = 2;
/// Key bit for strafe left (`A`).
pub const KEY_LEFT: u8 = 4;
/// Key bit for strafe right (`D`).
pub const KEY_RIGHT: u8 = 8;
/// Key bit for jump (`Space`).
pub const KEY_JUMP: u8 = 16;
/// Key bit for primary fire (`MOUSE 0`).
pub const KEY_FIRE: u8 = 32;
/// Key bit for melee (`F`).
#[allow(dead_code)]
pub const KEY_MELEE: u8 = 64;
/// Key bit for scope/aim (`Shift`).
pub const KEY_SCOPE: u8 = 128;

/// Base64-like alphabet used by the `coords` view string.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Live 1.2 `keymask` byte for a sample's pressed key bits.
///
/// Each key bit maps to an XOR table entry: W=0x70, S=0x90, A=0x09, D=0x07;
/// jump and higher bits contribute 0.
pub fn keymask(keys: u8) -> u8 {
    let mut mask = 0u8;
    if keys & KEY_FORWARD != 0 {
        mask ^= 0x70;
    }
    if keys & KEY_BACK != 0 {
        mask ^= 0x90;
    }
    if keys & KEY_LEFT != 0 {
        mask ^= 0x09;
    }
    if keys & KEY_RIGHT != 0 {
        mask ^= 0x07;
    }
    mask
}

/// Derive the per-player `coords` XOR key from a player's `unique_id`.
///
/// The client parses the last four characters of its own `unique_id` as a
/// case-insensitive base-36 `u16` (overflow or bad characters give 0).
pub fn coords_key(unique_id: &str) -> u16 {
    let cleaned: Vec<char> = unique_id.chars().filter(|&c| c != '\0').collect();
    let start = cleaned.len().saturating_sub(4);
    let mut acc: u32 = 0;
    for &ch in &cleaned[start..] {
        let u = ch as u32;
        let digit = if (b'0' as u32..=b'9' as u32).contains(&u) {
            u - b'0' as u32
        } else if ch.is_ascii_alphabetic() {
            ((u - b'A' as u32) & !32) + 10
        } else {
            return 0;
        };
        if digit >= 36 {
            return 0;
        }
        let product = (acc & 0xffff) * 36;
        if product >> 16 != 0 {
            return 0;
        }
        acc = product + digit;
        if acc > 0xffff {
            return 0;
        }
    }
    acc as u16
}

/// Encode the three 16-bit words `(yaw_q, pitch_q, key ^ yaw_q)` into the
/// 8-character live 1.2 `coords` view string (WASM function 614).
pub fn encode_coords_words(yaw_q: u16, pitch_q: u16, coords_key: u16) -> String {
    let a = yaw_q as u32;
    let b = pitch_q as u32;
    let c = (coords_key ^ yaw_q) as u32;

    let y = a ^ b;
    let x = c ^ b;
    let x_lo = x & 0xff;
    let x_hi = (x >> 8) & 0xff;
    let xswap = (x_lo << 8) | x_hi;
    let c_lo = c & 0xff;
    let y_lo = y & 0xff;
    let y_hi = (y >> 8) & 0xff;
    let swap_c = ((c & 0xff) << 8) | (c >> 8);
    let diff = swap_c ^ x_lo;
    let s5 = xswap ^ y_lo;
    let v2 = (diff << 8) | c_lo;

    let ch = [
        ((c_lo ^ y_hi) >> 2) & 63,
        ((y_lo >> 4) | (((c_lo ^ y_hi) & 3) << 4)) & 63,
        (((y_lo & 15) << 2) | ((s5 >> 6) & 3)) & 63,
        s5 & 63,
        (x_lo >> 2) & 63,
        (((x_lo & 3) << 4) | ((diff >> 4) & 0x0f)) & 63,
        (v2 >> 6) & 63,
        c_lo & 63,
    ];
    ch.iter().map(|&i| ALPHABET[i as usize] as char).collect()
}

/// Quantize a yaw/pitch view (radians) and encode it into the 8-character
/// live 1.2 `coords` view string (WASM function 809 + 614).
pub fn encode_view(yaw: f64, pitch: f64, coords_key: u16) -> String {
    let yaw_raw = (yaw / std::f64::consts::TAU * 65535.0).round();
    let yaw_q = if yaw_raw.is_nan() {
        0
    } else {
        yaw_raw.clamp(0.0, 65535.0) as u16
    };
    let pitch_raw = ((pitch + 1.5) / 3.0 * 32767.0).round();
    let pitch_q = if pitch_raw.is_nan() {
        0
    } else {
        pitch_raw.clamp(0.0, 65535.0) as u16
    };
    encode_coords_words(yaw_q, pitch_q, coords_key)
}

/// One 30 Hz movement sample sent inside `syncMe`.
#[derive(Debug, Clone)]
pub struct OutgoingSample {
    /// Pressed key bits (`KEY_FORWARD`, ...).
    pub keys: u8,
    /// Non-zero on the tick where the primary weapon fires.
    pub shots: u8,
    /// 8-character encoded view string.
    pub coords: String,
}

/// Build a live 1.2 `syncMe` frame (opcode 54, 66 bytes total).
///
/// Header: opcode, last acknowledged `serverStateIdx`, local state index
/// (starts at 0 and advances by 3 per frame). Then three 21-byte samples:
/// keys, keymask, shots, UTF-16 `coords` string (length 8), scale 100.
pub fn build_sync_me(
    prev_server_state_idx: u8,
    local_state_idx: u8,
    samples: &[OutgoingSample; 3],
) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(CommCode::SyncMe as u8);
    w.u8(prev_server_state_idx);
    w.u8(local_state_idx);
    for sample in samples {
        w.u8(sample.keys);
        w.u8(keymask(sample.keys));
        w.u8(sample.shots);
        w.string(&sample.coords);
        w.u8(100);
    }
    w.into_bytes()
}

/// Build the single-byte `requestRespawn` packet.
pub fn build_request_respawn() -> Vec<u8> {
    vec![CommCode::RequestRespawn as u8]
}

/// Build `swapWeapon` (opcode 0 + target weapon index 0/1). Live frame: `00 01`.
pub fn build_swap_weapon(weapon_idx: u8) -> Vec<u8> {
    vec![CommCode::SwapWeapon as u8, weapon_idx]
}

/// Build `melee` (opcode 24, no payload). Live frame: `18`.
pub fn build_melee() -> Vec<u8> {
    vec![CommCode::Melee as u8]
}

/// Build `throwGrenade` (opcode 25 + 2-byte fixed float power 0..1).
///
/// A normal quick throw from the live client was captured as `19 00 00`.
pub fn build_throw_grenade(power: f32) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(CommCode::ThrowGrenade as u8);
    w.float(power.clamp(0.0, 1.0));
    w.into_bytes()
}

/// Build `reload` (opcode 43, no payload). Live frame: `2b`.
pub fn build_reload() -> Vec<u8> {
    vec![CommCode::Reload as u8]
}

/// Build `chat` (opcode 34 + UTF-16 string). Guest accounts may be muted by the server.
pub fn build_chat(message: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(CommCode::Chat as u8);
    w.string(message);
    w.into_bytes()
}

/// Build `switchTeam` (opcode 13, no payload). Only works while waiting to respawn.
pub fn build_switch_team() -> Vec<u8> {
    vec![CommCode::SwitchTeam as u8]
}

/// Build `changeCharacter` (opcode 14 + class index).
pub fn build_change_character(class_idx: u8) -> Vec<u8> {
    vec![CommCode::ChangeCharacter as u8, class_idx]
}

/// Build `pause` (opcode 15, no payload).
pub fn build_pause() -> Vec<u8> {
    vec![CommCode::Pause as u8]
}

/// Build `keepAlive` (opcode 56, no payload).
pub fn build_keep_alive() -> Vec<u8> {
    vec![CommCode::KeepAlive as u8]
}

/// Build `gameOptions` (opcode 16) to answer the server's `requestGameOptions` (0x12)
/// as the private-game owner. Payload: gravity, damage, health regen, flags, 7 weapon-disabled bytes.
pub fn build_game_options(
    gravity: u8,
    damage: u8,
    health_regen: u8,
    flags: u8,
    weapons_disabled: [u8; 7],
) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(CommCode::GameOptions as u8);
    w.u8(gravity);
    w.u8(damage);
    w.u8(health_regen);
    w.u8(flags);
    for slot in weapons_disabled {
        w.u8(slot);
    }
    w.into_bytes()
}

/// Default live private-game settings (normal gravity/damage/regen, no flags, all weapons on).
pub fn build_default_game_options() -> Vec<u8> {
    build_game_options(4, 4, 4, 0, [0; 7])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymask_matches_captured_key_combinations() {
        assert_eq!(keymask(0), 0x00);
        assert_eq!(keymask(KEY_FORWARD), 0x70);
        assert_eq!(keymask(KEY_BACK), 0x90);
        assert_eq!(keymask(KEY_LEFT), 0x09);
        assert_eq!(keymask(KEY_RIGHT), 0x07);
        assert_eq!(keymask(KEY_FORWARD | KEY_LEFT), 0x79);
        assert_eq!(keymask(KEY_FORWARD | KEY_RIGHT), 0x77);
        assert_eq!(keymask(KEY_BACK | KEY_RIGHT), 0x97);
        assert_eq!(keymask(KEY_JUMP), 0x00);
        assert_eq!(keymask(KEY_FIRE | KEY_MELEE | KEY_SCOPE), 0x00);
        assert_eq!(keymask(KEY_JUMP | KEY_FORWARD), 0x70);
    }

    #[test]
    fn action_packets_match_live_captures() {
        assert_eq!(build_swap_weapon(1), vec![0x00, 0x01]);
        assert_eq!(build_melee(), vec![0x18]);
        assert_eq!(build_throw_grenade(0.0), vec![0x19, 0x00, 0x00]);
        assert_eq!(build_throw_grenade(1.0), vec![0x19, 0x00, 0x01]);
        assert_eq!(build_throw_grenade(9.0), vec![0x19, 0x00, 0x01]);
        assert_eq!(build_reload(), vec![0x2b]);
        assert_eq!(build_switch_team(), vec![0x0d]);
        assert_eq!(build_pause(), vec![0x0f]);
        assert_eq!(build_keep_alive(), vec![0x38]);
        assert_eq!(
            build_default_game_options(),
            vec![0x10, 4, 4, 4, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(build_change_character(3), vec![0x0e, 0x03]);
        assert_eq!(&build_chat("gg")[..], &[34, 2, b'g', 0, b'g', 0]);
    }

    #[test]
    fn coords_key_uses_last_four_base36_chars() {
        assert_eq!(coords_key("6noppoc4bk110z5"), 0xbb31);
        assert_eq!(coords_key("n26yy4gjerq17hu"), 0xdc32);
        assert_eq!(coords_key("tag17yu"), 0xde96);
        assert_eq!(coords_key("abc\0def10z5"), 0xbb31);
        assert_eq!(coords_key("invalid!"), 0);
    }

    #[test]
    fn encodes_captured_coords_words() {
        assert_eq!(encode_coords_words(0x9a79, 0x4000, 0xbb31), "knkYSGlI");
        assert_eq!(encode_coords_words(0x696f, 0x3147, 0xdc32), "BSisGq9d");
        assert_eq!(encode_coords_words(0x5a90, 0x42fc, 0xdc32), "umyoXtii");
    }

    #[test]
    fn encode_view_round_trips_captured_angles() {
        let yaw = 0x9a79 as f64 / 65535.0 * std::f64::consts::TAU;
        let pitch = 0x4000 as f64 / 32767.0 * 3.0 - 1.5;
        assert_eq!(encode_view(yaw, pitch, 0xbb31), "knkYSGlI");

        let yaw = 0x696f as f64 / 65535.0 * std::f64::consts::TAU;
        let pitch = 0x3147 as f64 / 32767.0 * 3.0 - 1.5;
        assert_eq!(encode_view(yaw, pitch, 0xdc32), "BSisGq9d");
    }

    #[test]
    fn sync_me_layout_is_66_bytes() {
        let sample = |keys, ch: char| OutgoingSample {
            keys,
            shots: 0,
            coords: std::iter::repeat(ch).take(8).collect(),
        };
        let frame = build_sync_me(
            0x2c,
            0x03,
            &[
                sample(KEY_FORWARD, 'A'),
                sample(0, 'B'),
                sample(KEY_FORWARD, 'A'),
            ],
        );
        assert_eq!(frame.len(), 66);
        assert_eq!(&frame[..3], &[54, 0x2c, 0x03]);
        assert_eq!(&frame[3..7], &[KEY_FORWARD, 0x70, 0, 8]);
        assert_eq!(&frame[7..23], &[b'A', 0].repeat(8)[..]);
        assert_eq!(frame[23], 100);
        assert_eq!(&frame[24..28], &[0, 0, 0, 8]);
        assert_eq!(&frame[28..44], &[b'B', 0].repeat(8)[..]);
        assert_eq!(frame[44], 100);
        assert_eq!(&frame[45..49], &[KEY_FORWARD, 0x70, 0, 8]);
        assert_eq!(frame[65], 100);
    }

    #[test]
    fn request_respawn_is_single_byte() {
        assert_eq!(build_request_respawn(), vec![48]);
    }
}
