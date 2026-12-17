//! Live map manifest and GLB prefab library parsing (renderer groundwork).
//!
//! A live map is described by `maps/<filename>.json` (grid placements of prefab
//! names plus spawn/objective markers) and the shared `models/map.glb` kit of
//! 1047 unit-cell prefab meshes. Gameplay coordinates match placement cells:
//! `world = (x + 0.5, y, z + 0.5)`, as confirmed by live spawn and spatula
//! positions on map 64.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

pub const GLB_MAGIC: &[u8; 4] = b"glTF";
pub const GLB_CHUNK_JSON: u32 = 0x4E4F_534A;

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    #[serde(default)]
    pub rx: u8,
    #[serde(default)]
    pub ry: u8,
    #[serde(default)]
    pub rz: u8,
}

impl Placement {
    /// Gameplay position for this prefab cell (cell centre on X/Z, Y unchanged).
    pub fn world_pos(&self) -> [f32; 3] {
        [self.x as f32 + 0.5, self.y as f32, self.z as f32 + 0.5]
    }

    pub fn quarter_turns(&self) -> [u8; 3] {
        [self.rx, self.ry, self.rz]
    }
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
pub struct ExtentAxis {
    pub min: i32,
    pub max: i32,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
pub struct MapExtents {
    pub x: ExtentAxis,
    pub y: ExtentAxis,
    pub z: ExtentAxis,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MapManifest {
    #[serde(rename = "fileVersion", default)]
    pub file_version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub skybox: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub depth: u32,
    #[serde(default)]
    pub extents: MapExtents,
    #[serde(default)]
    pub data: BTreeMap<String, Vec<Placement>>,
    #[serde(default)]
    pub modes: BTreeMap<String, bool>,
    #[serde(default)]
    pub availability: String,
}

impl MapManifest {
    pub fn parse(json: &str) -> Result<Self> {
        serde_json::from_str(json).context("invalid live map manifest JSON")
    }

    pub fn placements(&self) -> impl Iterator<Item = (&str, &Placement)> {
        self.data
            .iter()
            .flat_map(|(name, items)| items.iter().map(move |p| (name.as_str(), p)))
    }

    pub fn placement_count(&self) -> usize {
        self.data.values().map(Vec::len).sum()
    }

    /// Team spawn markers. Live teams: 1 = blue, 2 = red.
    pub fn team_spawns(&self, team: u8) -> &[Placement] {
        let key = match team {
            1 => "SPECIAL.spawn-blue.none",
            2 => "SPECIAL.spawn-red.none",
            _ => return &[],
        };
        self.data.get(key).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn spatula_spawns(&self) -> &[Placement] {
        self.data
            .get("SPECIAL.spatula.none")
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

#[derive(Debug, Clone, Deserialize)]
struct GltfRoot {
    #[serde(default)]
    nodes: Vec<GltfNode>,
    #[serde(default)]
    meshes: Vec<GltfMesh>,
    #[serde(default)]
    accessors: Vec<GltfAccessor>,
}

#[derive(Debug, Clone, Deserialize)]
struct GltfNode {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    mesh: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
struct GltfMesh {
    #[serde(default)]
    primitives: Vec<GltfPrimitive>,
}

#[derive(Debug, Clone, Deserialize)]
struct GltfPrimitive {
    #[serde(default)]
    attributes: BTreeMap<String, usize>,
    #[serde(default)]
    indices: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
struct GltfAccessor {
    #[serde(default)]
    count: usize,
    #[serde(default)]
    min: Option<Vec<f32>>,
    #[serde(default)]
    max: Option<Vec<f32>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PrefabInfo {
    pub name: String,
    pub mesh_index: usize,
    pub primitives: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub min: Option<[f32; 3]>,
    pub max: Option<[f32; 3]>,
    pub has_vertex_color: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PrefabLibrary {
    pub prefabs: BTreeMap<String, PrefabInfo>,
    pub total_vertices: usize,
    pub total_triangles: usize,
}

impl PrefabLibrary {
    /// Parse a binary glTF 2.0 container and collect named mesh prefabs.
    pub fn parse_glb(raw: &[u8]) -> Result<Self> {
        if raw.len() < 20 {
            bail!("GLB is too short ({} bytes)", raw.len());
        }
        if &raw[0..4] != GLB_MAGIC {
            bail!("not a GLB file (bad magic)");
        }
        let version = u32::from_le_bytes(raw[4..8].try_into().unwrap());
        if version != 2 {
            bail!("unsupported GLB version {version}");
        }
        let declared_len = u32::from_le_bytes(raw[8..12].try_into().unwrap()) as usize;
        if declared_len > raw.len() {
            bail!(
                "truncated GLB: header says {declared_len} bytes, got {}",
                raw.len()
            );
        }
        let chunk_len = u32::from_le_bytes(raw[12..16].try_into().unwrap()) as usize;
        let chunk_type = u32::from_le_bytes(raw[16..20].try_into().unwrap());
        if chunk_type != GLB_CHUNK_JSON {
            bail!("first GLB chunk is not JSON (type 0x{chunk_type:08x})");
        }
        let json_end = 20usize
            .checked_add(chunk_len)
            .context("GLB JSON chunk length overflow")?;
        if json_end > raw.len() {
            bail!("truncated GLB JSON chunk");
        }
        let json_bytes = &raw[20..json_end];
        let trimmed = trim_json_chunk(json_bytes);
        let root: GltfRoot = serde_json::from_slice(trimmed).context("invalid GLB JSON chunk")?;
        Ok(Self::from_gltf(root))
    }

    fn from_gltf(root: GltfRoot) -> Self {
        let mut library = PrefabLibrary::default();
        for node in &root.nodes {
            let (Some(name), Some(mesh_idx)) = (&node.name, node.mesh) else {
                continue;
            };
            if library.prefabs.contains_key(name) {
                continue;
            }
            let Some(mesh) = root.meshes.get(mesh_idx) else {
                continue;
            };
            let mut vertices = 0usize;
            let mut triangles = 0usize;
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            let mut has_bounds = false;
            let mut has_vertex_color = false;
            for prim in &mesh.primitives {
                if prim.attributes.contains_key("COLOR_0") {
                    has_vertex_color = true;
                }
                if let Some(&pos_idx) = prim.attributes.get("POSITION") {
                    if let Some(accessor) = root.accessors.get(pos_idx) {
                        vertices += accessor.count;
                        if let (Some(min), Some(max)) = (&accessor.min, &accessor.max) {
                            if min.len() >= 3 && max.len() >= 3 {
                                for axis in 0..3 {
                                    lo[axis] = lo[axis].min(min[axis]);
                                    hi[axis] = hi[axis].max(max[axis]);
                                }
                                has_bounds = true;
                            }
                        }
                    }
                }
                if let Some(idx) = prim.indices {
                    if let Some(accessor) = root.accessors.get(idx) {
                        triangles += accessor.count / 3;
                    }
                }
            }
            let info = PrefabInfo {
                name: name.clone(),
                mesh_index: mesh_idx,
                primitives: mesh.primitives.len(),
                vertices,
                triangles,
                min: has_bounds.then_some(lo),
                max: has_bounds.then_some(hi),
                has_vertex_color,
            };
            library.total_vertices += vertices;
            library.total_triangles += triangles;
            library.prefabs.insert(name.clone(), info);
        }
        library
    }

    pub fn prefab(&self, name: &str) -> Option<&PrefabInfo> {
        self.prefabs.get(name)
    }

    /// Manifest keys that have no mesh in the GLB (live maps include marker-only
    /// keys such as `SPECIAL.spawn-red.none` and `SPECIAL.spatula.none`).
    pub fn missing_for_manifest<'a>(&self, manifest: &'a MapManifest) -> Vec<&'a str> {
        manifest
            .data
            .keys()
            .map(String::as_str)
            .filter(|name| !self.prefabs.contains_key(*name))
            .collect()
    }
}

fn trim_json_chunk(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len();
    while end > 0 && (bytes[end - 1] == 0 || bytes[end - 1].is_ascii_whitespace()) {
        end -= 1;
    }
    &bytes[..end]
}

/// Inspect a folder produced by `tools/map_assets.py`: manifest JSON + `map.glb`.
pub fn inspect_directory(dir: &Path) -> Result<()> {
    let manifest_path = find_manifest(dir)?;
    let manifest_raw = std::fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed to read {}", manifest_path.display()))?;
    let manifest = MapManifest::parse(&manifest_raw)
        .with_context(|| format!("failed to parse {}", manifest_path.display()))?;
    println!(
        "manifest: {} ({:?}, fileVersion={}) grid {}x{}x{} kinds={} placements={}",
        manifest.name,
        manifest_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy(),
        manifest.file_version,
        manifest.width,
        manifest.height,
        manifest.depth,
        manifest.data.len(),
        manifest.placement_count()
    );
    println!(
        "spawns: blue={} red={} spatula={} | skybox={:?} availability={:?} modes={:?} extents=x {}..{} y {}..{} z {}..{}",
        manifest.team_spawns(1).len(),
        manifest.team_spawns(2).len(),
        manifest.spatula_spawns().len(),
        manifest.skybox,
        manifest.availability,
        manifest.modes.keys().collect::<Vec<_>>(),
        manifest.extents.x.min,
        manifest.extents.x.max,
        manifest.extents.y.min,
        manifest.extents.y.max,
        manifest.extents.z.min,
        manifest.extents.z.max
    );
    if let Some((kind, placement)) = manifest.placements().next() {
        println!(
            "first placement: {kind} at {:?} quarter-turns {:?}",
            placement.world_pos(),
            placement.quarter_turns()
        );
    }
    let glb_path = dir.join("map.glb");
    if glb_path.exists() {
        let raw = std::fs::read(&glb_path)
            .with_context(|| format!("failed to read {}", glb_path.display()))?;
        let lib = PrefabLibrary::parse_glb(&raw)
            .with_context(|| format!("failed to parse {}", glb_path.display()))?;
        let missing = lib.missing_for_manifest(&manifest);
        println!(
            "prefabs: {} ({} verts, {} tris); matched {}/{}; missing={:?}",
            lib.prefabs.len(),
            lib.total_vertices,
            lib.total_triangles,
            manifest.data.len().saturating_sub(missing.len()),
            manifest.data.len(),
            missing
        );
        if let Some((kind, _)) = manifest.placements().next() {
            if let Some(prefab) = lib.prefab(kind) {
                println!(
                    "sample prefab {kind}: bounds {:?}..{:?}",
                    prefab.min, prefab.max
                );
            }
        }
    } else {
        println!("map.glb not found in {}", dir.display());
    }
    Ok(())
}

fn find_manifest(dir: &Path) -> Result<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in
        std::fs::read_dir(dir).with_context(|| format!("failed to list {}", dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && path.file_name().is_some_and(|name| name != "summary.json")
        {
            found.push(path);
        }
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => bail!("no manifest JSON found in {}", dir.display()),
        _ => bail!(
            "more than one manifest JSON found in {}: {:?}",
            dir.display(),
            found
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
        "fileVersion": 2,
        "name": "Test Gulch",
        "skybox": "default",
        "width": 16,
        "height": 9,
        "depth": 29,
        "extents": {
            "x": {"min": 18, "max": 33},
            "y": {"min": 0, "max": 8},
            "z": {"min": 10, "max": 38},
            "width": 16, "height": 9, "depth": 29
        },
        "data": {
            "generic.dirt.full": [
                {"x": 0, "y": 4, "z": 4, "ry": 2},
                {"x": 1, "y": 4, "z": 4}
            ],
            "SPECIAL.spawn-red.none": [{"x": 0, "y": 5, "z": 8, "ry": 1}],
            "SPECIAL.spawn-blue.none": [{"x": 0, "y": 5, "z": 20, "ry": 1}],
            "SPECIAL.spatula.none": [{"x": 10, "y": 7, "z": 14}],
            "generic.missing.none": []
        },
        "modes": {"FFA": true, "Teams": true, "Spatula": true, "King": false},
        "availability": "both"
    }"#;

    fn synthetic_glb() -> Vec<u8> {
        let json = r#"{
            "asset": {"version": "2.0"},
            "nodes": [
                {"name": "generic.dirt.full", "mesh": 0},
                {"name": "SPECIAL.overlay.obb", "mesh": 1}
            ],
            "meshes": [
                {"primitives": [{"attributes": {"POSITION": 0, "COLOR_0": 1}, "indices": 2}]},
                {"primitives": [{"attributes": {"POSITION": 3}}]}
            ],
            "accessors": [
                {"count": 24, "min": [-0.5, -0.5, -0.5], "max": [0.5, 0.5, 0.5]},
                {"count": 24},
                {"count": 36},
                {"count": 8, "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0]}
            ]
        }"#;
        let mut json_bytes = json.as_bytes().to_vec();
        while json_bytes.len() % 4 != 0 {
            json_bytes.push(b' ');
        }
        let total = 12 + 8 + json_bytes.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(GLB_MAGIC);
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&GLB_CHUNK_JSON.to_le_bytes());
        out.extend_from_slice(&json_bytes);
        out
    }

    #[test]
    fn parses_manifest_placements_and_spawns() {
        let manifest = MapManifest::parse(MANIFEST).unwrap();
        assert_eq!(manifest.file_version, 2);
        assert_eq!(manifest.name, "Test Gulch");
        assert_eq!(manifest.width, 16);
        assert_eq!(manifest.height, 9);
        assert_eq!(manifest.depth, 29);
        assert_eq!(manifest.extents.x.min, 18);
        assert_eq!(manifest.data.len(), 5);
        assert_eq!(manifest.placement_count(), 5);
        assert_eq!(manifest.placements().count(), 5);
        assert_eq!(manifest.team_spawns(1)[0].world_pos(), [0.5, 5.0, 20.5]);
        assert_eq!(manifest.team_spawns(2)[0].world_pos(), [0.5, 5.0, 8.5]);
        assert!(manifest.team_spawns(0).is_empty());
        assert_eq!(manifest.spatula_spawns()[0].world_pos(), [10.5, 7.0, 14.5]);
        let dirt = &manifest.data["generic.dirt.full"];
        assert_eq!(dirt[0].quarter_turns(), [0, 2, 0]);
        assert_eq!(dirt[1].quarter_turns(), [0, 0, 0]);
        assert!(*manifest.modes.get("Spatula").unwrap());
        assert!(!*manifest.modes.get("King").unwrap());
    }

    #[test]
    fn parses_glb_prefab_library_and_finds_missing_manifest_keys() {
        let raw = synthetic_glb();
        let lib = PrefabLibrary::parse_glb(&raw).unwrap();
        assert_eq!(lib.prefabs.len(), 2);
        assert_eq!(lib.total_vertices, 32);
        assert_eq!(lib.total_triangles, 12);
        let dirt = lib.prefab("generic.dirt.full").unwrap();
        assert_eq!(dirt.primitives, 1);
        assert_eq!(dirt.vertices, 24);
        assert_eq!(dirt.triangles, 12);
        assert_eq!(dirt.min, Some([-0.5, -0.5, -0.5]));
        assert_eq!(dirt.max, Some([0.5, 0.5, 0.5]));
        assert!(dirt.has_vertex_color);
        let overlay = lib.prefab("SPECIAL.overlay.obb").unwrap();
        assert!(!overlay.has_vertex_color);
        assert_eq!(overlay.triangles, 0);

        let manifest = MapManifest::parse(MANIFEST).unwrap();
        let missing = lib.missing_for_manifest(&manifest);
        assert_eq!(
            missing,
            vec![
                "SPECIAL.spatula.none",
                "SPECIAL.spawn-blue.none",
                "SPECIAL.spawn-red.none",
                "generic.missing.none"
            ]
        );
    }

    #[test]
    fn rejects_invalid_glb_inputs() {
        assert!(PrefabLibrary::parse_glb(b"not a glb").is_err());
        let mut raw = synthetic_glb();
        raw[4] = 3;
        assert!(PrefabLibrary::parse_glb(&raw).is_err());
        let raw = synthetic_glb();
        assert!(PrefabLibrary::parse_glb(&raw[..raw.len() - 4]).is_err());
    }
}
