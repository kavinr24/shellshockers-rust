//! Simple cell collision grid built from the live map manifest.
//!
//! Live prefab names end with a collision hint: `.full`, `.aabb`, `.obb` and
//! `.half` are solid; `.none`, `.soft`, `.verysoft` and `.wedge` are skipped so
//! decorations and stairs do not block movement. Prefab cells are unit cubes
//! spanning `[x, x+1]`, `[y-0.5, y+0.5]`, `[z, z+1]`.

use crate::mapdata::MapManifest;
use crate::protocol::Vec3;
use std::collections::HashSet;

/// Player body radius used against wall cells (about one third of a cell).
pub const PLAYER_RADIUS: f32 = 0.32;

#[derive(Debug, Clone, Default)]
pub struct CollisionGrid {
    width: i32,
    #[allow(dead_code)]
    height: i32,
    depth: i32,
    solid: HashSet<(i32, i32, i32)>,
    pub solids: usize,
}

/// True when a prefab name marks a solid block for horizontal movement.
pub fn is_solid_prefab(kind: &str) -> bool {
    if kind.starts_with("SPECIAL.") || kind.starts_with("DYNAMIC.") {
        return false;
    }
    let lower = kind.to_ascii_lowercase();
    if lower.ends_with(".none") || lower.ends_with(".soft") || lower.ends_with(".verysoft") {
        return false;
    }
    let last = lower.rsplit('.').next().unwrap_or("");
    matches!(last, "full" | "aabb" | "obb" | "half")
}

impl CollisionGrid {
    pub fn from_manifest(manifest: &MapManifest) -> Self {
        let mut grid = Self {
            width: manifest.width as i32,
            height: manifest.height as i32,
            depth: manifest.depth as i32,
            solid: HashSet::new(),
            solids: 0,
        };
        for (kind, placement) in manifest.placements() {
            if is_solid_prefab(kind) {
                grid.solid.insert((placement.x, placement.y, placement.z));
            }
        }
        grid.solids = grid.solid.len();
        grid
    }

    #[allow(dead_code)]
    pub fn is_solid_cell(&self, x: i32, y: i32, z: i32) -> bool {
        self.solid.contains(&(x, y, z))
    }

    /// Layer that contains the player body centre (`pos.y` is the egg centre,
    /// so the feet are near `pos.y - 0.5`).
    pub fn body_layer(y: f32) -> i32 {
        (y + 0.5).floor() as i32
    }

    /// True when the point lies inside a solid cell at its body layer.
    #[allow(dead_code)]
    pub fn point_solid(&self, p: Vec3) -> bool {
        let layer = Self::body_layer(p.y);
        self.solid
            .contains(&(p.x.floor() as i32, layer, p.z.floor() as i32))
    }

    /// True when a circle at (x, y, z) overlaps a solid cell at body height.
    #[allow(clippy::too_many_arguments)]
    pub fn circle_blocked(&self, x: f32, y: f32, z: f32, radius: f32) -> bool {
        if self.solid.is_empty() {
            return false;
        }
        let layer = Self::body_layer(y);
        let min_x = (x - radius).floor() as i32;
        let max_x = (x + radius).floor() as i32;
        let min_z = (z - radius).floor() as i32;
        let max_z = (z + radius).floor() as i32;
        for cx in min_x..=max_x {
            for cz in min_z..=max_z {
                if !self.solid.contains(&(cx, layer, cz)) {
                    continue;
                }
                // Cell cube covers [cx, cx+1] on X and [cz, cz+1] on Z.
                let nearest_x = x.clamp(cx as f32, cx as f32 + 1.0);
                let nearest_z = z.clamp(cz as f32, cz as f32 + 1.0);
                let dx = x - nearest_x;
                let dz = z - nearest_z;
                if dx * dx + dz * dz < radius * radius {
                    return true;
                }
            }
        }
        false
    }

    fn clamp_x(&self, x: f32, radius: f32) -> f32 {
        if self.width <= 0 {
            return x;
        }
        let r = radius.min(self.width as f32 * 0.45);
        x.clamp(r, self.width as f32 - r)
    }

    fn clamp_z(&self, z: f32, radius: f32) -> f32 {
        if self.depth <= 0 {
            return z;
        }
        let r = radius.min(self.depth as f32 * 0.45);
        z.clamp(r, self.depth as f32 - r)
    }

    /// Move horizontally with per-axis wall sliding. X is tried first, then Z,
    /// so the player glides along walls and never enters a solid cell.
    pub fn move_horizontal(&self, pos: Vec3, dx: f32, dz: f32, radius: f32) -> Vec3 {
        let mut out = pos;
        let next_x = self.clamp_x(out.x + dx, radius);
        if !self.circle_blocked(next_x, out.y, out.z, radius) {
            out.x = next_x;
        }
        let next_z = self.clamp_z(out.z + dz, radius);
        if !self.circle_blocked(out.x, out.y, next_z, radius) {
            out.z = next_z;
        }
        out
    }

    /// Camera-safe line test: sample from `from` toward `to` and return the
    /// fraction (0..=1) reached before entering a solid cell.
    #[allow(dead_code)]
    pub fn clear_fraction(&self, from: Vec3, to: Vec3) -> f32 {
        if self.solid.is_empty() {
            return 1.0;
        }
        let steps = 16;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let p = Vec3 {
                x: from.x + (to.x - from.x) * t,
                y: from.y + (to.y - from.y) * t,
                z: from.z + (to.z - from.z) * t,
            };
            if self.point_solid(p) || self.circle_blocked(p.x, p.y, p.z, 0.15) {
                return ((i - 1) as f32 / steps as f32).max(0.15);
            }
        }
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
        "width": 4,
        "height": 9,
        "depth": 4,
        "data": {
            "generic.grass.full": [{"x": 1, "y": 4, "z": 1}],
            "castle.brick-small.aabb": [{"x": 1, "y": 5, "z": 1}],
            "christmas.garland01.none": [{"x": 1, "y": 5, "z": 2}],
            "castle.stairs.wedge": [{"x": 2, "y": 5, "z": 2}],
            "town.fire-escape.ladder.soft": [{"x": 2, "y": 5, "z": 1}],
            "SPECIAL.spawn-blue.none": [{"x": 0, "y": 5, "z": 2}]
        }
    }"#;

    fn grid() -> CollisionGrid {
        let manifest = MapManifest::parse(MANIFEST).unwrap();
        CollisionGrid::from_manifest(&manifest)
    }

    #[test]
    fn classifies_solid_and_decoration_prefabs() {
        assert!(is_solid_prefab("generic.grass.full"));
        assert!(is_solid_prefab("castle.brick-small.aabb"));
        assert!(is_solid_prefab("christmas.candycanelean.obb"));
        assert!(!is_solid_prefab("christmas.garland01.none"));
        assert!(!is_solid_prefab("castle.stairs.wedge"));
        assert!(!is_solid_prefab("town.fire-escape.ladder.soft"));
        assert!(!is_solid_prefab("christmas.tree-small.full.verysoft"));
        assert!(!is_solid_prefab("SPECIAL.spawn-blue.none"));
        assert!(!is_solid_prefab("DYNAMIC.capture-zone.none"));
    }

    #[test]
    fn builds_grid_and_blocks_walls_but_not_decorations() {
        let grid = grid();
        assert_eq!(grid.solids, 2);
        assert!(grid.is_solid_cell(1, 5, 1));
        assert!(!grid.is_solid_cell(1, 5, 2));
        // Body layer for y = 5.0 is cell layer 5.
        assert_eq!(CollisionGrid::body_layer(5.0), 5);
        assert_eq!(CollisionGrid::body_layer(4.0), 4);

        // At (1.5, 5.0, 2.5), moving toward the wall cell z=1 is blocked.
        let start = Vec3 { x: 1.5, y: 5.0, z: 2.5 };
        let moved = grid.move_horizontal(start, 0.0, -0.4, PLAYER_RADIUS);
        assert!((moved.z - 2.5).abs() < 1e-6);
        // Moving X while clear slides along.
        let side = grid.move_horizontal(start, -0.4, 0.0, PLAYER_RADIUS);
        assert!((side.x - 1.1).abs() < 1e-5);

        // Decoration cell (1,5,2) does not block.
        assert!(!grid.circle_blocked(1.5, 5.0, 2.5, PLAYER_RADIUS));
        // Wedge/stairs cell (2,5,2) does not block.
        assert!(!grid.circle_blocked(2.5, 5.0, 2.5, PLAYER_RADIUS));
    }

    #[test]
    fn clamps_to_map_bounds_and_reports_clear_fraction() {
        let grid = grid();
        // Outside the 4x4 grid walls still block only non-solid cells; bounds clamp movement.
        let start = Vec3 { x: 3.2, y: 5.0, z: 3.2 };
        let moved = grid.move_horizontal(start, 2.0, 2.0, PLAYER_RADIUS);
        assert!((moved.x - (4.0 - PLAYER_RADIUS)).abs() < 1e-5);
        assert!((moved.z - (4.0 - PLAYER_RADIUS)).abs() < 1e-5);

        let from = Vec3 { x: 1.5, y: 5.0, z: 3.0 };
        let to = Vec3 { x: 1.5, y: 5.0, z: 0.5 };
        let frac = grid.clear_fraction(from, to);
        assert!(frac < 1.0 && frac > 0.0);
    }
}
