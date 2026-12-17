//! Procedural weapon models for the live 3D client.
//!
//! Every gun is built from boxes and cylinders in gun-local space:
//! +X right, +Y up, +Z forward (toward the muzzle). The same parts draw the
//! first-person viewmodel (in camera space) and the gun held by a player egg
//! (in world space).

use crate::mapdata::MeshVertex;
use crate::render::Camera;
use glam::Vec3;

const C_BLUE: [f32; 4] = [0.04, 0.22, 0.95, 1.0];
const C_BLUE_DARK: [f32; 4] = [0.02, 0.10, 0.46, 1.0];
const C_DARK: [f32; 4] = [0.025, 0.03, 0.045, 1.0];
const C_GUNMETAL: [f32; 4] = [0.16, 0.18, 0.22, 1.0];
const C_STEEL: [f32; 4] = [0.44, 0.48, 0.54, 1.0];
const C_PURPLE: [f32; 4] = [0.24, 0.05, 0.55, 1.0];
const C_PURPLE_DARK: [f32; 4] = [0.14, 0.03, 0.34, 1.0];
const C_ORANGE: [f32; 4] = [1.0, 0.40, 0.04, 1.0];
const C_WOOD: [f32; 4] = [0.50, 0.25, 0.08, 1.0];
const C_WOOD_DARK: [f32; 4] = [0.31, 0.14, 0.05, 1.0];
const C_HAND: [f32; 4] = [0.24, 0.82, 0.18, 1.0];
const C_HAND_DARK: [f32; 4] = [0.14, 0.58, 0.10, 1.0];
const C_OLIVE: [f32; 4] = [0.25, 0.36, 0.15, 1.0];
const C_OLIVE_DARK: [f32; 4] = [0.14, 0.21, 0.08, 1.0];
const C_RED: [f32; 4] = [0.78, 0.12, 0.08, 1.0];
const C_TAN: [f32; 4] = [0.62, 0.50, 0.30, 1.0];
const C_YELLOW: [f32; 4] = [1.0, 0.82, 0.16, 1.0];
const C_LENS: [f32; 4] = [0.20, 0.66, 0.95, 1.0];

/// The seven primary guns plus the Cluck 9mm secondary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GunModel {
    EggK47,
    Scrambler,
    FreeRanger,
    Cluck9mm,
    Rpeg,
    Whipper,
    Crackshot,
}

impl GunModel {
    #[cfg(test)]
    pub const ALL: [GunModel; 7] = [
        Self::EggK47,
        Self::Scrambler,
        Self::FreeRanger,
        Self::Cluck9mm,
        Self::Rpeg,
        Self::Whipper,
        Self::Crackshot,
    ];

    /// Pick the gun model from the player's loadout class and active slot.
    pub fn from_player(class_idx: u8, active_slot: u8) -> Self {
        if active_slot == 1 {
            return Self::Cluck9mm;
        }
        match class_idx {
            1 => Self::Scrambler,
            2 => Self::FreeRanger,
            3 => Self::Cluck9mm,
            4 => Self::Rpeg,
            5 => Self::Whipper,
            6 => Self::Crackshot,
            _ => Self::EggK47,
        }
    }

    /// Barrel tip in gun-local coordinates: (right, up, forward).
    fn muzzle(self) -> [f32; 3] {
        match self {
            Self::EggK47 => [0.0, 0.035, 0.85],
            Self::Scrambler => [0.0, 0.045, 0.79],
            Self::FreeRanger => [0.0, 0.03, 0.885],
            Self::Cluck9mm => [0.0, 0.075, 0.31],
            Self::Rpeg => [0.0, 0.05, 0.775],
            Self::Whipper => [0.0, 0.045, 0.835],
            Self::Crackshot => [0.0, 0.035, 1.07],
        }
    }
}

#[derive(Clone, Copy)]
enum GunShape {
    Box,
    CylZ,
    CylX,
}

#[derive(Clone, Copy)]
struct GunPart {
    shape: GunShape,
    /// Center in gun-local space: right, up, forward.
    x: f32,
    y: f32,
    z: f32,
    sx: f32,
    sy: f32,
    sz: f32,
    color: [f32; 4],
}

struct GunBuilder {
    parts: Vec<GunPart>,
}

impl GunBuilder {
    fn new() -> Self {
        Self {
            parts: Vec::with_capacity(72),
        }
    }

    fn b(&mut self, x: f32, y: f32, z: f32, sx: f32, sy: f32, sz: f32, color: [f32; 4]) {
        self.parts.push(GunPart {
            shape: GunShape::Box,
            x,
            y,
            z,
            sx,
            sy,
            sz,
            color,
        });
    }

    /// Cylinder along the barrel axis: diameter and length.
    fn cz(&mut self, x: f32, y: f32, z: f32, diameter: f32, length: f32, color: [f32; 4]) {
        self.parts.push(GunPart {
            shape: GunShape::CylZ,
            x,
            y,
            z,
            sx: diameter,
            sy: diameter,
            sz: length,
            color,
        });
    }

    /// Sideways cylinder (drum magazine, bolt handle, hinge): diameter and length.
    fn cx(&mut self, x: f32, y: f32, z: f32, diameter: f32, length: f32, color: [f32; 4]) {
        self.parts.push(GunPart {
            shape: GunShape::CylX,
            x,
            y,
            z,
            sx: diameter,
            sy: diameter,
            sz: length,
            color,
        });
    }
}

/// Green egg hands: right hand on the grip, left hand on the fore-end.
fn add_hands(
    g: &mut GunBuilder,
    grip_x: f32,
    grip_y: f32,
    grip_z: f32,
    fore_x: f32,
    fore_y: f32,
    fore_z: f32,
) {
    g.b(grip_x - 0.03, grip_y - 0.01, grip_z, 0.145, 0.145, 0.16, C_HAND);
    g.b(grip_x - 0.04, grip_y + 0.03, grip_z + 0.045, 0.14, 0.05, 0.10, C_HAND_DARK);
    g.b(grip_x + 0.02, grip_y - 0.05, grip_z + 0.02, 0.11, 0.06, 0.14, C_HAND_DARK);
    g.b(fore_x, fore_y, fore_z, 0.16, 0.125, 0.20, C_HAND);
    g.b(fore_x + 0.055, fore_y + 0.05, fore_z + 0.02, 0.045, 0.075, 0.10, C_HAND_DARK);
    g.b(fore_x - 0.045, fore_y - 0.03, fore_z + 0.03, 0.06, 0.055, 0.13, C_HAND_DARK);
}

fn parts_for(model: GunModel) -> Vec<GunPart> {
    match model {
        GunModel::EggK47 => parts_eggk47(),
        GunModel::Scrambler => parts_scrambler(),
        GunModel::FreeRanger => parts_free_ranger(),
        GunModel::Cluck9mm => parts_cluck9mm(),
        GunModel::Rpeg => parts_rpeg(),
        GunModel::Whipper => parts_whipper(),
        GunModel::Crackshot => parts_crackshot(),
    }
}

/// EggK-47: assault rifle with blue body, purple magazine and orange accents.
fn parts_eggk47() -> Vec<GunPart> {
    let mut g = GunBuilder::new();
    // Stock: blue body, comb, dark butt plate and orange band.
    g.b(0.0, -0.02, -0.32, 0.10, 0.16, 0.30, C_BLUE_DARK);
    g.b(0.0, 0.055, -0.31, 0.085, 0.05, 0.24, C_BLUE);
    g.b(0.0, -0.02, -0.485, 0.115, 0.20, 0.035, C_DARK);
    g.b(0.0, -0.02, -0.17, 0.106, 0.166, 0.045, C_ORANGE);
    // Receiver, ejection port, charging handle and rivets.
    g.b(0.0, 0.0, 0.02, 0.13, 0.17, 0.34, C_BLUE);
    g.b(0.0, -0.10, 0.02, 0.10, 0.07, 0.26, C_BLUE_DARK);
    g.b(0.068, 0.035, 0.05, 0.012, 0.04, 0.095, C_DARK);
    g.b(0.082, 0.035, 0.11, 0.055, 0.026, 0.03, C_STEEL);
    for z in [-0.08f32, 0.13] {
        g.b(0.069, -0.04, z, 0.012, 0.022, 0.022, C_STEEL);
        g.b(-0.069, -0.04, z, 0.012, 0.022, 0.022, C_STEEL);
    }
    // Top rail with slots, rear sight and orange front sight.
    g.b(0.0, 0.105, 0.10, 0.075, 0.05, 0.40, C_DARK);
    for i in 0..6 {
        g.b(0.0, 0.133, -0.05 + i as f32 * 0.06, 0.088, 0.012, 0.028, C_GUNMETAL);
    }
    g.b(0.0, 0.16, -0.06, 0.085, 0.055, 0.06, C_DARK);
    g.b(-0.022, 0.185, -0.06, 0.022, 0.03, 0.05, C_GUNMETAL);
    g.b(0.022, 0.185, -0.06, 0.022, 0.03, 0.05, C_GUNMETAL);
    // Handguard, upper cover, vents, gas tube, barrel and muzzle brake.
    g.b(0.0, 0.01, 0.36, 0.115, 0.14, 0.30, C_BLUE);
    g.b(0.0, 0.095, 0.34, 0.09, 0.055, 0.24, C_DARK);
    for z in [0.28f32, 0.36, 0.44] {
        g.b(0.06, 0.015, z, 0.008, 0.032, 0.055, C_DARK);
    }
    g.b(0.0, 0.015, 0.515, 0.125, 0.15, 0.03, C_DARK);
    g.cz(0.0, 0.088, 0.36, 0.036, 0.30, C_STEEL);
    g.cz(0.0, 0.035, 0.64, 0.042, 0.28, C_GUNMETAL);
    g.cz(0.0, 0.035, 0.80, 0.066, 0.085, C_DARK);
    g.b(0.0, 0.095, 0.70, 0.05, 0.075, 0.045, C_DARK);
    g.b(0.0, 0.15, 0.70, 0.032, 0.06, 0.035, C_ORANGE);
    // Trigger group, curved magazine and pistol grip.
    g.b(0.0, -0.175, 0.02, 0.035, 0.015, 0.14, C_DARK);
    g.b(0.0, -0.145, 0.005, 0.02, 0.06, 0.022, C_STEEL);
    g.b(0.0, -0.21, 0.07, 0.078, 0.16, 0.15, C_PURPLE);
    g.b(0.0, -0.34, 0.11, 0.072, 0.13, 0.13, C_PURPLE_DARK);
    g.b(0.0, -0.43, 0.145, 0.078, 0.08, 0.15, C_PURPLE);
    g.b(0.0, -0.26, 0.075, 0.084, 0.014, 0.14, C_STEEL);
    g.b(0.0, -0.36, 0.115, 0.078, 0.014, 0.12, C_STEEL);
    g.b(0.0, -0.225, -0.125, 0.085, 0.20, 0.115, C_PURPLE_DARK);
    g.b(0.0, -0.17, -0.125, 0.092, 0.03, 0.12, C_DARK);
    g.b(0.0, -0.27, -0.125, 0.092, 0.03, 0.12, C_DARK);
    add_hands(&mut g, 0.0, -0.22, -0.11, -0.01, -0.085, 0.35);
    g.parts
}

/// Scrambler: wood-stock double-barrel shotgun with twin barrels.
fn parts_scrambler() -> Vec<GunPart> {
    let mut g = GunBuilder::new();
    // Wood stock and grip neck.
    g.b(0.0, -0.02, -0.34, 0.105, 0.15, 0.34, C_WOOD);
    g.b(0.0, 0.055, -0.32, 0.088, 0.05, 0.26, C_WOOD);
    g.b(0.0, -0.015, -0.52, 0.12, 0.19, 0.04, C_DARK);
    g.b(0.0, -0.02, -0.16, 0.108, 0.156, 0.04, C_WOOD_DARK);
    g.b(0.0, -0.065, -0.07, 0.095, 0.11, 0.16, C_WOOD_DARK);
    // Receiver, top strap, break hinge and lever.
    g.b(0.0, 0.02, 0.06, 0.145, 0.14, 0.24, C_GUNMETAL);
    g.b(0.0, 0.098, 0.06, 0.10, 0.035, 0.22, C_STEEL);
    g.cx(0.0, -0.015, 0.175, 0.055, 0.17, C_STEEL);
    g.b(0.0, -0.07, -0.01, 0.06, 0.022, 0.15, C_STEEL);
    g.b(0.0, -0.135, -0.06, 0.03, 0.075, 0.035, C_STEEL);
    g.b(0.0, -0.115, -0.125, 0.035, 0.07, 0.03, C_GUNMETAL);
    g.b(0.0, -0.175, 0.0, 0.035, 0.015, 0.13, C_DARK);
    g.b(0.0, -0.145, -0.005, 0.02, 0.06, 0.022, C_STEEL);
    // Twin barrels with rib, clamps, muzzle rings and front bead.
    g.cz(-0.043, 0.045, 0.49, 0.075, 0.52, C_DARK);
    g.cz(0.043, 0.045, 0.49, 0.075, 0.52, C_DARK);
    g.cz(-0.043, 0.045, 0.765, 0.086, 0.035, C_GUNMETAL);
    g.cz(0.043, 0.045, 0.765, 0.086, 0.035, C_GUNMETAL);
    g.b(0.0, 0.085, 0.49, 0.028, 0.03, 0.50, C_GUNMETAL);
    g.b(0.0, 0.045, 0.44, 0.172, 0.105, 0.03, C_STEEL);
    g.b(0.0, 0.045, 0.67, 0.172, 0.105, 0.028, C_STEEL);
    g.b(0.0, 0.127, 0.745, 0.024, 0.026, 0.024, C_YELLOW);
    // Fore-end with grooves and steel cap.
    g.b(0.0, -0.06, 0.37, 0.135, 0.11, 0.26, C_WOOD);
    for z in [0.30f32, 0.36, 0.42] {
        g.b(0.0, -0.06, z, 0.139, 0.014, 0.02, C_WOOD_DARK);
    }
    g.b(0.0, -0.06, 0.505, 0.142, 0.115, 0.025, C_STEEL);
    // Two spare shells in a stock carrier (red hull, yellow brass).
    for y in [-0.015f32, 0.035] {
        g.cz(-0.068, y, -0.30, 0.042, 0.10, C_RED);
        g.cz(-0.068, y, -0.245, 0.045, 0.022, C_YELLOW);
    }
    g.b(-0.06, 0.01, -0.30, 0.025, 0.10, 0.06, C_WOOD_DARK);
    add_hands(&mut g, 0.0, -0.17, -0.10, -0.01, -0.125, 0.38);
    g.parts
}

/// Free Ranger: scoped rifle with a long barrel, scope and walnut stock.
fn parts_free_ranger() -> Vec<GunPart> {
    let mut g = GunBuilder::new();
    // Walnut stock with comb, butt pad and grip neck.
    g.b(0.0, -0.02, -0.35, 0.10, 0.145, 0.36, C_WOOD);
    g.b(0.0, 0.06, -0.33, 0.086, 0.05, 0.28, C_TAN);
    g.b(0.0, -0.02, -0.545, 0.11, 0.18, 0.04, C_DARK);
    g.b(0.0, -0.03, -0.17, 0.104, 0.15, 0.04, C_WOOD_DARK);
    g.b(0.0, -0.075, -0.105, 0.095, 0.11, 0.13, C_WOOD_DARK);
    // Receiver, bolt handle, ejection port and lever loop.
    g.b(0.0, 0.02, 0.02, 0.115, 0.13, 0.30, C_GUNMETAL);
    g.cx(0.075, 0.04, -0.02, 0.04, 0.08, C_STEEL);
    g.cx(0.12, 0.035, -0.02, 0.052, 0.028, C_DARK);
    g.b(0.059, 0.045, 0.07, 0.01, 0.035, 0.09, C_DARK);
    g.b(0.0, -0.175, -0.035, 0.035, 0.016, 0.17, C_DARK);
    g.b(0.0, -0.198, -0.10, 0.03, 0.06, 0.03, C_STEEL);
    g.b(0.0, -0.14, -0.02, 0.02, 0.06, 0.022, C_STEEL);
    // Long barrel, muzzle brake, front sight and magazine tube.
    g.cz(0.0, 0.03, 0.50, 0.048, 0.66, C_DARK);
    g.cz(0.0, 0.03, 0.845, 0.07, 0.08, C_GUNMETAL);
    g.b(0.0, 0.085, 0.79, 0.022, 0.06, 0.028, C_DARK);
    g.cz(0.0, -0.02, 0.43, 0.038, 0.40, C_GUNMETAL);
    g.cz(0.0, -0.02, 0.64, 0.05, 0.03, C_STEEL);
    // Fore-end with bands and sling swivel.
    g.b(0.0, -0.035, 0.37, 0.115, 0.10, 0.36, C_WOOD);
    g.b(0.0, -0.035, 0.25, 0.119, 0.104, 0.025, C_WOOD_DARK);
    g.b(0.0, -0.035, 0.49, 0.119, 0.104, 0.025, C_WOOD_DARK);
    g.b(0.0, -0.10, 0.30, 0.03, 0.045, 0.045, C_STEEL);
    // Scope: tube, bells, lenses, turrets and rings.
    g.cz(0.0, 0.17, 0.10, 0.078, 0.44, C_DARK);
    g.cz(0.0, 0.17, 0.38, 0.112, 0.15, C_GUNMETAL);
    g.cz(0.0, 0.17, 0.46, 0.098, 0.014, C_LENS);
    g.cz(0.0, 0.17, -0.17, 0.09, 0.12, C_GUNMETAL);
    g.cz(0.0, 0.17, -0.235, 0.076, 0.012, C_LENS);
    g.b(0.0, 0.228, 0.08, 0.055, 0.052, 0.075, C_STEEL);
    g.cx(0.062, 0.17, 0.08, 0.046, 0.045, C_STEEL);
    g.b(0.0, 0.135, -0.02, 0.10, 0.12, 0.04, C_GUNMETAL);
    g.b(0.0, 0.135, 0.22, 0.10, 0.12, 0.04, C_GUNMETAL);
    add_hands(&mut g, 0.0, -0.17, -0.10, -0.01, -0.105, 0.38);
    g.parts
}

/// Cluck 9mm: compact pistol with slide serrations, rail light and a long grip.
fn parts_cluck9mm() -> Vec<GunPart> {
    let mut g = GunBuilder::new();
    // Slide with serrations, ejection port and sights.
    g.b(0.0, 0.075, 0.11, 0.075, 0.085, 0.34, C_STEEL);
    g.b(0.0, 0.04, 0.11, 0.078, 0.022, 0.32, C_GUNMETAL);
    g.b(0.04, 0.09, 0.09, 0.008, 0.032, 0.075, C_DARK);
    for z in [-0.005f32, -0.03, -0.055] {
        g.b(0.0385, 0.075, z, 0.012, 0.06, 0.012, C_DARK);
        g.b(-0.0385, 0.075, z, 0.012, 0.06, 0.012, C_DARK);
    }
    g.b(0.0, 0.13, 0.25, 0.02, 0.028, 0.024, C_DARK);
    g.b(0.0, 0.13, -0.04, 0.06, 0.028, 0.024, C_DARK);
    g.b(-0.02, 0.142, -0.04, 0.018, 0.018, 0.02, C_ORANGE);
    g.b(0.02, 0.142, -0.04, 0.018, 0.018, 0.02, C_ORANGE);
    g.cz(0.0, 0.075, 0.285, 0.042, 0.05, C_DARK);
    // Frame, accessory rail and light/laser module.
    g.b(0.0, 0.015, 0.08, 0.07, 0.05, 0.29, C_BLUE_DARK);
    g.b(0.0, -0.015, 0.13, 0.05, 0.025, 0.15, C_DARK);
    g.b(0.0, -0.058, 0.17, 0.056, 0.048, 0.095, C_GUNMETAL);
    g.cz(0.0, -0.058, 0.222, 0.028, 0.014, C_LENS);
    g.b(0.0, -0.028, 0.185, 0.03, 0.014, 0.055, C_STEEL);
    // Grip with texture bands, orange base plate and steel mag base.
    g.b(0.0, -0.14, -0.04, 0.08, 0.24, 0.125, C_BLUE);
    g.b(0.0, -0.145, -0.04, 0.086, 0.14, 0.07, C_DARK);
    for y in [-0.075f32, -0.135, -0.195] {
        g.b(0.0, y, -0.04, 0.09, 0.018, 0.125, C_BLUE_DARK);
    }
    g.b(0.0, -0.272, -0.04, 0.096, 0.028, 0.15, C_ORANGE);
    g.b(0.0, -0.29, -0.04, 0.07, 0.014, 0.11, C_STEEL);
    // Trigger guard and trigger.
    g.b(0.0, -0.065, 0.055, 0.03, 0.015, 0.13, C_DARK);
    g.b(0.0, -0.035, 0.045, 0.018, 0.05, 0.02, C_STEEL);
    g.b(0.0, -0.105, 0.05, 0.026, 0.055, 0.02, C_DARK);
    // Two-handed grip.
    g.b(-0.015, -0.145, -0.06, 0.135, 0.16, 0.155, C_HAND);
    g.b(-0.035, -0.155, -0.012, 0.12, 0.15, 0.125, C_HAND_DARK);
    g.b(-0.005, -0.10, -0.10, 0.11, 0.055, 0.12, C_HAND_DARK);
    g.b(-0.06, -0.13, 0.02, 0.05, 0.07, 0.10, C_HAND_DARK);
    g.parts
}

/// RPEGG: olive rocket launcher with warhead, carry handle and shoulder pad.
fn parts_rpeg() -> Vec<GunPart> {
    let mut g = GunBuilder::new();
    // Main tube with end rings, bore and warhead peeking out.
    g.cz(0.0, 0.05, 0.22, 0.20, 0.78, C_OLIVE);
    g.cz(0.0, 0.05, 0.625, 0.246, 0.07, C_OLIVE_DARK);
    g.cz(0.0, 0.05, -0.185, 0.232, 0.06, C_OLIVE_DARK);
    g.cz(0.0, 0.05, 0.662, 0.158, 0.014, C_DARK);
    g.cz(0.0, 0.05, 0.69, 0.11, 0.10, C_RED);
    g.cz(0.0, 0.05, 0.75, 0.06, 0.05, C_ORANGE);
    g.cz(0.0, 0.05, -0.235, 0.26, 0.07, C_DARK);
    // Hazard bands and blue ring.
    g.cz(0.0, 0.05, 0.02, 0.206, 0.026, C_YELLOW);
    g.cz(0.0, 0.05, 0.38, 0.206, 0.022, C_YELLOW);
    g.cz(0.0, 0.05, 0.20, 0.212, 0.014, C_BLUE);
    // Top rail, carry handle, front and rear sights.
    g.b(0.0, 0.172, 0.10, 0.06, 0.05, 0.44, C_DARK);
    g.b(0.0, 0.225, 0.10, 0.05, 0.04, 0.22, C_STEEL);
    for z in [-0.02f32, 0.22] {
        g.b(0.0, 0.20, z, 0.04, 0.075, 0.03, C_GUNMETAL);
    }
    g.b(0.0, 0.265, 0.42, 0.032, 0.10, 0.036, C_DARK);
    g.b(0.0, 0.322, 0.42, 0.026, 0.035, 0.03, C_ORANGE);
    for x in [-0.03f32, 0.03] {
        g.b(x, 0.265, -0.08, 0.02, 0.085, 0.03, C_DARK);
    }
    // Shoulder pad, side rail, trigger group, pistol grip and foregrip.
    g.b(0.0, 0.05, -0.305, 0.19, 0.19, 0.065, C_DARK);
    g.b(0.0, 0.05, -0.34, 0.16, 0.16, 0.015, C_GUNMETAL);
    g.b(-0.118, 0.05, 0.02, 0.045, 0.065, 0.20, C_STEEL);
    g.b(0.0, -0.16, -0.02, 0.085, 0.19, 0.10, C_PURPLE_DARK);
    g.b(0.0, -0.125, 0.065, 0.035, 0.015, 0.13, C_DARK);
    g.b(0.0, -0.10, 0.05, 0.02, 0.065, 0.022, C_STEEL);
    g.b(0.0, -0.145, 0.22, 0.09, 0.17, 0.10, C_DARK);
    g.b(0.0, -0.20, 0.22, 0.10, 0.035, 0.11, C_STEEL);
    add_hands(&mut g, 0.0, -0.17, -0.02, -0.01, -0.13, 0.22);
    g.parts
}

/// Whipper: drum-fed SMG with wood stock, cooling fins and a big side drum.
fn parts_whipper() -> Vec<GunPart> {
    let mut g = GunBuilder::new();
    // Wood stock with comb, butt plate and grip neck.
    g.b(0.0, -0.02, -0.36, 0.10, 0.155, 0.32, C_WOOD);
    g.b(0.0, 0.06, -0.34, 0.086, 0.05, 0.24, C_WOOD);
    g.b(0.0, -0.02, -0.53, 0.115, 0.20, 0.04, C_DARK);
    g.b(0.0, -0.02, -0.19, 0.104, 0.16, 0.035, C_WOOD_DARK);
    g.b(0.0, -0.07, -0.135, 0.095, 0.11, 0.12, C_WOOD_DARK);
    // Receiver with rounded top cover, ejection port and charging handle.
    g.b(0.0, 0.035, 0.10, 0.13, 0.14, 0.34, C_GUNMETAL);
    g.cz(0.0, 0.10, 0.10, 0.115, 0.34, C_GUNMETAL);
    g.b(0.062, 0.05, 0.09, 0.012, 0.045, 0.095, C_DARK);
    g.cx(0.082, 0.095, -0.01, 0.05, 0.034, C_STEEL);
    g.cx(0.125, 0.095, -0.01, 0.062, 0.036, C_DARK);
    g.b(0.0, 0.16, -0.03, 0.07, 0.045, 0.04, C_DARK);
    // Barrel with cooling fins, front sight and muzzle brake.
    g.cz(0.0, 0.045, 0.52, 0.048, 0.48, C_DARK);
    for z in [0.39f32, 0.45, 0.51, 0.57, 0.63] {
        g.cz(0.0, 0.045, z, 0.07, 0.02, C_GUNMETAL);
    }
    g.cz(0.0, 0.045, 0.79, 0.076, 0.075, C_GUNMETAL);
    g.cz(0.0, 0.045, 0.827, 0.06, 0.012, C_DARK);
    g.b(0.0, 0.15, 0.62, 0.026, 0.075, 0.032, C_DARK);
    g.b(0.0, 0.195, 0.62, 0.022, 0.025, 0.04, C_ORANGE);
    // Big drum magazine with side plates, blue hubs and rivets.
    g.cx(0.0, -0.115, 0.16, 0.38, 0.15, C_STEEL);
    for x in [-0.078f32, 0.078] {
        g.cx(x, -0.115, 0.16, 0.388, 0.014, C_GUNMETAL);
    }
    for x in [-0.092f32, 0.092] {
        g.cx(x, -0.115, 0.16, 0.105, 0.03, C_BLUE);
    }
    for angle in [0.0f32, 1.57, 3.14, 4.71] {
        let sy = angle.cos() * 0.14;
        let sz = angle.sin() * 0.14;
        g.b(0.086, -0.115 + sy, 0.16 + sz, 0.014, 0.028, 0.028, C_DARK);
        g.b(-0.086, -0.115 + sy, 0.16 + sz, 0.014, 0.028, 0.028, C_DARK);
    }
    g.b(0.0, -0.035, 0.16, 0.11, 0.07, 0.26, C_GUNMETAL);
    // Trigger guard, trigger and vertical foregrip.
    g.b(0.0, -0.175, 0.0, 0.035, 0.015, 0.13, C_DARK);
    g.b(0.0, -0.145, -0.005, 0.02, 0.06, 0.022, C_STEEL);
    g.b(0.0, -0.095, 0.42, 0.088, 0.18, 0.10, C_WOOD);
    g.b(0.0, -0.185, 0.42, 0.096, 0.028, 0.11, C_WOOD_DARK);
    add_hands(&mut g, 0.0, -0.21, -0.12, -0.01, -0.20, 0.42);
    g.parts
}

/// Crackshot: long bolt-action sniper rifle with a large scope and bipod.
fn parts_crackshot() -> Vec<GunPart> {
    let mut g = GunBuilder::new();
    // Long wood stock with cheek comb and recoil pad.
    g.b(0.0, -0.025, -0.36, 0.10, 0.15, 0.42, C_WOOD);
    g.b(0.0, 0.065, -0.34, 0.086, 0.05, 0.30, C_WOOD);
    g.b(0.0, -0.025, -0.585, 0.11, 0.19, 0.04, C_DARK);
    g.b(0.0, -0.075, -0.115, 0.095, 0.11, 0.14, C_WOOD_DARK);
    g.b(0.0, -0.03, -0.18, 0.104, 0.156, 0.035, C_WOOD_DARK);
    // Receiver, bolt handle, ejection port and red cocked indicator.
    g.b(0.0, 0.025, 0.02, 0.11, 0.125, 0.30, C_GUNMETAL);
    g.cx(0.075, 0.05, -0.02, 0.042, 0.09, C_STEEL);
    g.cx(0.13, 0.045, -0.02, 0.064, 0.03, C_DARK);
    g.b(0.056, 0.065, 0.07, 0.01, 0.036, 0.09, C_DARK);
    g.b(-0.056, 0.06, -0.01, 0.012, 0.022, 0.03, C_RED);
    g.b(0.0, -0.175, 0.0, 0.035, 0.016, 0.14, C_DARK);
    g.b(0.0, -0.145, 0.01, 0.02, 0.06, 0.022, C_STEEL);
    // Long heavy barrel, muzzle brake, bands and folded bipod.
    g.cz(0.0, 0.035, 0.62, 0.044, 0.80, C_DARK);
    g.cz(0.0, 0.035, 1.00, 0.078, 0.11, C_GUNMETAL);
    g.cz(0.0, 0.035, 1.02, 0.086, 0.022, C_DARK);
    for z in [0.56f32, 0.66, 0.76] {
        g.cz(0.0, 0.035, z, 0.05, 0.022, C_STEEL);
    }
    for x in [-0.028f32, 0.028] {
        g.b(x, 0.0, 0.70, 0.02, 0.024, 0.26, C_GUNMETAL);
        g.b(x, 0.005, 0.83, 0.026, 0.03, 0.03, C_STEEL);
    }
    // Wood fore-end with bands and sling stud.
    g.b(0.0, -0.04, 0.42, 0.108, 0.10, 0.40, C_WOOD);
    g.b(0.0, -0.04, 0.27, 0.112, 0.104, 0.025, C_WOOD_DARK);
    g.b(0.0, -0.04, 0.55, 0.112, 0.104, 0.025, C_WOOD_DARK);
    g.b(0.0, -0.105, 0.32, 0.03, 0.04, 0.045, C_STEEL);
    // Big scope: tube, sunshade, objective bell, lenses, turrets, rings.
    g.cz(0.0, 0.185, 0.10, 0.08, 0.50, C_DARK);
    g.cz(0.0, 0.185, 0.40, 0.125, 0.16, C_GUNMETAL);
    g.cz(0.0, 0.185, 0.492, 0.136, 0.035, C_GUNMETAL);
    g.cz(0.0, 0.185, 0.48, 0.108, 0.014, C_LENS);
    g.cz(0.0, 0.185, -0.19, 0.10, 0.13, C_GUNMETAL);
    g.cz(0.0, 0.185, -0.262, 0.084, 0.012, C_LENS);
    g.b(0.0, 0.248, 0.06, 0.058, 0.055, 0.08, C_STEEL);
    g.cx(0.067, 0.185, 0.06, 0.05, 0.05, C_STEEL);
    g.b(0.0, 0.15, -0.04, 0.105, 0.12, 0.04, C_GUNMETAL);
    g.b(0.0, 0.15, 0.24, 0.105, 0.12, 0.04, C_GUNMETAL);
    add_hands(&mut g, 0.0, -0.17, -0.085, -0.01, -0.11, 0.42);
    g.parts
}

// ---- Geometry emission ----------------------------------------------------

fn push_box(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
    center: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    sx: f32,
    sy: f32,
    sz: f32,
    color: [f32; 4],
) {
    let back = -forward;
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    for (normal, t1, t2) in faces {
        let n = Vec3::from_array(normal);
        let a = Vec3::from_array(t1);
        let b = Vec3::from_array(t2);
        let world_normal = (right * n.x + up * n.y + back * n.z)
            .normalize_or(Vec3::Y)
            .to_array();
        let base = vertices.len() as u32;
        for (sa, sb) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = (n + a * sa + b * sb) * 0.5;
            let pos = center
                + right * (p.x * sx)
                + up * (p.y * sy)
                + back * (p.z * sz);
            vertices.push(MeshVertex {
                pos: pos.to_array(),
                normal: world_normal,
                color,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_cylinder(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
    center: Vec3,
    axis: Vec3,
    length: f32,
    diameter: f32,
    u_hint: Vec3,
    color: [f32; 4],
) {
    let axis = axis.normalize_or(Vec3::NEG_Z);
    let u = (u_hint - axis * u_hint.dot(axis)).normalize_or(Vec3::X);
    let v = axis.cross(u);
    let radius = diameter * 0.5;
    let half = length * 0.5;
    let segments = 14usize;
    let tau = std::f32::consts::TAU;
    // Curved side wall with smooth radial normals.
    let side_base = vertices.len() as u32;
    for i in 0..=segments {
        let theta = i as f32 / segments as f32 * tau;
        let dir = u * theta.cos() + v * theta.sin();
        let normal = dir.to_array();
        for sign in [-1.0f32, 1.0] {
            vertices.push(MeshVertex {
                pos: (center + axis * (half * sign) + dir * radius).to_array(),
                normal,
                color,
            });
        }
    }
    for i in 0..segments {
        let a = side_base + (i * 2) as u32;
        let b = a + 2;
        let top_a = a + 1;
        let top_b = b + 1;
        indices.extend_from_slice(&[a, b, top_a, b, top_b, top_a]);
    }
    // Flat end caps.
    for (sign, flip) in [(-1.0f32, true), (1.0, false)] {
        let cap_center = center + axis * (half * sign);
        let normal = (axis * sign).to_array();
        let base = vertices.len() as u32;
        vertices.push(MeshVertex {
            pos: cap_center.to_array(),
            normal,
            color,
        });
        for i in 0..=segments {
            let theta = i as f32 / segments as f32 * tau;
            let dir = u * theta.cos() + v * theta.sin();
            vertices.push(MeshVertex {
                pos: (cap_center + dir * radius).to_array(),
                normal,
                color,
            });
        }
        for i in 0..segments {
            let a = base + 1 + i as u32;
            let b = a + 1;
            if flip {
                indices.extend_from_slice(&[base, b, a]);
            } else {
                indices.extend_from_slice(&[base, a, b]);
            }
        }
    }
}

fn push_sphere(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
    center: Vec3,
    radius: f32,
    color: [f32; 4],
) {
    let rings = 5usize;
    let sectors = 8usize;
    let base = vertices.len() as u32;
    for ring in 0..=rings {
        let theta = ring as f32 / rings as f32 * std::f32::consts::PI;
        let y = theta.cos();
        let r = theta.sin();
        for sector in 0..=sectors {
            let phi = sector as f32 / sectors as f32 * std::f32::consts::TAU;
            let x = r * phi.cos();
            let z = r * phi.sin();
            vertices.push(MeshVertex {
                pos: (center + Vec3::new(x, y, z) * radius).to_array(),
                normal: [x, y, z],
                color,
            });
        }
    }
    let stride = sectors + 1;
    for ring in 0..rings {
        for sector in 0..sectors {
            let a = base + (ring * stride + sector) as u32;
            let b = a + stride as u32;
            indices.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
        }
    }
}

/// Append one gun model and return its muzzle position in world space.
#[allow(clippy::too_many_arguments)]
pub fn append_gun_model(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
    model: GunModel,
    origin: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    scale: f32,
) -> Vec3 {
    let parts = parts_for(model);
    for part in &parts {
        let center = origin
            + right * (part.x * scale)
            + up * (part.y * scale)
            + forward * (part.z * scale);
        match part.shape {
            GunShape::Box => push_box(
                vertices,
                indices,
                center,
                right,
                up,
                forward,
                part.sx * scale,
                part.sy * scale,
                part.sz * scale,
                part.color,
            ),
            GunShape::CylZ => push_cylinder(
                vertices,
                indices,
                center,
                forward,
                part.sz * scale,
                part.sx * scale,
                right,
                part.color,
            ),
            GunShape::CylX => push_cylinder(
                vertices,
                indices,
                center,
                right,
                part.sz * scale,
                part.sx * scale,
                up,
                part.color,
            ),
        }
    }
    let m = model.muzzle();
    origin + right * (m[0] * scale) + up * (m[1] * scale) + forward * (m[2] * scale)
}

/// Bright muzzle flash: hot core and crossed flame petals at the barrel tip.
fn append_gun_flash(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
    muzzle: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    scale: f32,
) {
    let hot = [1.0, 0.90, 0.36, 1.0];
    let flame = [1.0, 0.50, 0.08, 1.0];
    let s = scale.max(0.35);
    push_sphere(vertices, indices, muzzle + forward * (0.03 * s), 0.08 * s, hot);
    for (sx, sy, sz, offset, color) in [
        (0.30, 0.045, 0.12, 0.13, flame),
        (0.045, 0.30, 0.12, 0.13, flame),
        (0.14, 0.14, 0.05, 0.21, hot),
        (0.08, 0.08, 0.22, 0.07, flame),
    ] {
        push_box(
            vertices,
            indices,
            muzzle + forward * (offset * s),
            right,
            up,
            forward,
            sx * s,
            sy * s,
            sz * s,
            color,
        );
    }
}

/// First-person gun at the lower right of the camera.
#[allow(clippy::too_many_arguments)]
pub fn append_viewmodel(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
    camera: &Camera,
    model: GunModel,
    recoil: f32,
    bob_x: f32,
    bob_y: f32,
    muzzle: bool,
) {
    let forward = camera.forward();
    let right = camera.right_flat();
    let up = right.cross(forward).normalize_or(Vec3::Y);
    // The pistol has no stock, so hold it farther forward to keep it compact.
    let forward_offset = match model {
        GunModel::Cluck9mm => 0.80,
        _ => 0.58,
    };
    let origin = camera.pos
        + right * (0.30 + bob_x)
        + up * (-0.27 + bob_y)
        + forward * (forward_offset - recoil);
    let muzzle_pos = append_gun_model(vertices, indices, model, origin, right, up, forward, 1.0);
    if muzzle {
        append_gun_flash(vertices, indices, muzzle_pos, right, up, forward, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_gun_model_has_detailed_valid_geometry() {
        for model in GunModel::ALL {
            let parts = parts_for(model);
            assert!(parts.len() >= 30, "{model:?} has only {} parts", parts.len());
            let mut vertices = Vec::new();
            let mut indices = Vec::new();
            let muzzle = append_gun_model(
                &mut vertices,
                &mut indices,
                model,
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::X,
                Vec3::Y,
                Vec3::NEG_Z,
                0.58,
            );
            assert!(!vertices.is_empty());
            assert!(indices.iter().all(|i| (*i as usize) < vertices.len()));
            assert!(muzzle.z < -0.1, "{model:?} muzzle={muzzle:?}");
        }
    }

    #[test]
    fn viewmodel_sits_in_front_lower_right_for_all_guns() {
        let camera = Camera {
            pos: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
        };
        for model in GunModel::ALL {
            let mut vertices = Vec::new();
            let mut indices = Vec::new();
            append_viewmodel(
                &mut vertices,
                &mut indices,
                &camera,
                model,
                0.0,
                0.0,
                0.0,
                true,
            );
            assert!(indices.iter().all(|i| (*i as usize) < vertices.len()));
            // The viewmodel sits in front of the camera (negative Z at yaw 0).
            assert!(vertices.iter().any(|v| v.pos[2] < -0.2));
            assert!(vertices.iter().any(|v| v.pos[0] > 0.0 && v.pos[1] < 0.0));
        }
    }

    #[test]
    fn gun_model_follows_class_and_active_slot() {
        assert_eq!(GunModel::from_player(0, 0), GunModel::EggK47);
        assert_eq!(GunModel::from_player(1, 0), GunModel::Scrambler);
        assert_eq!(GunModel::from_player(2, 0), GunModel::FreeRanger);
        assert_eq!(GunModel::from_player(3, 0), GunModel::Cluck9mm);
        assert_eq!(GunModel::from_player(4, 0), GunModel::Rpeg);
        assert_eq!(GunModel::from_player(5, 0), GunModel::Whipper);
        assert_eq!(GunModel::from_player(6, 0), GunModel::Crackshot);
        assert_eq!(GunModel::from_player(9, 0), GunModel::EggK47);
        for class_idx in 0..=6 {
            assert_eq!(GunModel::from_player(class_idx, 1), GunModel::Cluck9mm);
        }
    }
}
