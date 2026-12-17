//! Live map manifest and GLB prefab library parsing (renderer groundwork).
//!
//! A live map is described by `maps/<filename>.json` (grid placements of prefab
//! names plus spawn/objective markers) and the shared `models/map.glb` kit of
//! 1047 unit-cell prefab meshes. Gameplay coordinates match placement cells:
//! `world = (x + 0.5, y, z + 0.5)`, as confirmed by live spawn and spatula
//! positions on map 64.

use anyhow::{Context, Result, bail};
use glam::{Mat4, Quat, Vec3};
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

fn de_f32<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NumberOrString {
        Number(f32),
        Text(String),
    }
    match NumberOrString::deserialize(deserializer)? {
        NumberOrString::Number(v) => Ok(v),
        NumberOrString::Text(s) => s.trim().parse().map_err(serde::de::Error::custom),
    }
}

fn default_fog_density() -> f32 {
    0.02
}

fn default_one() -> f32 {
    1.0
}

#[derive(Debug, Clone, Copy, Deserialize, Default, PartialEq)]
pub struct Vec3Json {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub z: f32,
}

impl Vec3Json {
    pub fn to_array(&self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MapSun {
    #[serde(default)]
    pub direction: Vec3Json,
    #[serde(default)]
    pub color: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MapFog {
    #[serde(default)]
    pub color: String,
    #[serde(default = "default_fog_density", deserialize_with = "de_f32")]
    pub density: f32,
}

impl Default for MapFog {
    fn default() -> Self {
        Self {
            color: String::new(),
            density: default_fog_density(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MapRender {
    #[serde(rename = "Indirect", default = "default_one", deserialize_with = "de_f32")]
    pub indirect: f32,
    #[serde(rename = "Diffuse", default = "default_one", deserialize_with = "de_f32")]
    pub diffuse: f32,
    #[serde(rename = "Direct", default = "default_one", deserialize_with = "de_f32")]
    pub direct: f32,
    #[serde(rename = "FogDensity", default, deserialize_with = "de_f32")]
    pub fog_density: f32,
    #[serde(rename = "AO", default, deserialize_with = "de_f32")]
    #[allow(dead_code)]
    pub ao: f32,
}

/// Render settings decoded from a live manifest (`sun`, `ambient`, `fog`, `render`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapLighting {
    pub sun_dir: [f32; 3],
    pub sun_color: [f32; 3],
    pub ambient: [f32; 3],
    pub fog_color: [f32; 3],
    pub fog_density: f32,
    pub diffuse: f32,
    pub direct: f32,
    pub indirect: f32,
}

impl Default for MapLighting {
    fn default() -> Self {
        Self {
            sun_dir: [0.4, 0.8, 0.3],
            sun_color: [1.0, 0.96, 0.9],
            ambient: [0.22, 0.25, 0.28],
            fog_color: [0.55, 0.63, 0.67],
            fog_density: 0.012,
            diffuse: 1.0,
            direct: 1.2,
            indirect: 1.0,
        }
    }
}

/// Parse `#RRGGBB` (sRGB) into linear RGB floats.
pub fn parse_hex_color(text: &str, fallback: [f32; 3]) -> [f32; 3] {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() < 6 || !hex[..6].is_ascii() {
        return fallback;
    }
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    match (parse(0..2), parse(2..4), parse(4..6)) {
        (Some(r), Some(g), Some(b)) => [
            srgb_to_linear(r as f32 / 255.0),
            srgb_to_linear(g as f32 / 255.0),
            srgb_to_linear(b as f32 / 255.0),
        ],
        _ => fallback,
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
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
    #[serde(default)]
    pub sun: MapSun,
    #[serde(default)]
    pub ambient: String,
    #[serde(default)]
    pub fog: MapFog,
    #[serde(default)]
    pub render: MapRender,
}

impl MapManifest {
    pub fn lighting(&self) -> MapLighting {
        let d = MapLighting::default();
        let dir = self.sun.direction.to_array();
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        let sun_dir = if len > 1e-5 {
            [dir[0] / len, dir[1] / len, dir[2] / len]
        } else {
            d.sun_dir
        };
        let fog_density = if self.render.fog_density > 0.0 {
            self.render.fog_density
        } else if self.fog.density > 0.0 {
            self.fog.density
        } else {
            d.fog_density
        };
        MapLighting {
            sun_dir,
            sun_color: parse_hex_color(&self.sun.color, d.sun_color),
            ambient: parse_hex_color(&self.ambient, d.ambient),
            fog_color: parse_hex_color(&self.fog.color, d.fog_color),
            fog_density,
            diffuse: self.render.diffuse,
            direct: self.render.direct,
            indirect: self.render.indirect,
        }
    }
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
    #[serde(rename = "bufferViews", default)]
    buffer_views: Vec<GltfBufferView>,
}

#[derive(Debug, Clone, Deserialize)]
struct GltfNode {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    mesh: Option<usize>,
    #[serde(default)]
    children: Vec<usize>,
    #[serde(default)]
    translation: Option<[f32; 3]>,
    #[serde(default)]
    rotation: Option<[f32; 4]>,
    #[serde(default)]
    scale: Option<[f32; 3]>,
    #[serde(default)]
    matrix: Option<Vec<f32>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct GltfMesh {
    #[serde(default)]
    primitives: Vec<GltfPrimitive>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct GltfPrimitive {
    #[serde(default)]
    attributes: BTreeMap<String, usize>,
    #[serde(default)]
    indices: Option<usize>,
    #[serde(default = "default_primitive_mode")]
    mode: u32,
}

fn default_primitive_mode() -> u32 {
    4
}

#[derive(Debug, Clone, Deserialize, Default)]
struct GltfAccessor {
    #[serde(rename = "bufferView", default)]
    buffer_view: Option<usize>,
    #[serde(rename = "byteOffset", default)]
    byte_offset: usize,
    #[serde(rename = "componentType", default)]
    component_type: u32,
    #[serde(default)]
    count: usize,
    #[serde(default)]
    normalized: bool,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    min: Option<Vec<f32>>,
    #[serde(default)]
    max: Option<Vec<f32>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct GltfBufferView {
    #[serde(default)]
    buffer: usize,
    #[serde(rename = "byteOffset", default)]
    byte_offset: usize,
    #[serde(rename = "byteLength", default)]
    byte_length: usize,
    #[serde(rename = "byteStride", default)]
    byte_stride: Option<usize>,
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
        let (root, _bin) = parse_glb_chunks(raw)?;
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

pub const GLB_CHUNK_BIN: u32 = 0x004E_4942;

/// Split a GLB container into its JSON document and BIN chunk.
fn parse_glb_chunks(raw: &[u8]) -> Result<(GltfRoot, &[u8])> {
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
    let json_len = u32::from_le_bytes(raw[12..16].try_into().unwrap()) as usize;
    let json_type = u32::from_le_bytes(raw[16..20].try_into().unwrap());
    if json_type != GLB_CHUNK_JSON {
        bail!("first GLB chunk is not JSON (type 0x{json_type:08x})");
    }
    let json_end = 20usize
        .checked_add(json_len)
        .context("GLB JSON chunk length overflow")?;
    if json_end > raw.len() {
        bail!("truncated GLB JSON chunk");
    }
    let root: GltfRoot =
        serde_json::from_slice(trim_json_chunk(&raw[20..json_end])).context("invalid GLB JSON chunk")?;
    let mut bin: &[u8] = &[];
    let mut pos = json_end;
    while pos + 8 <= raw.len() {
        let len = u32::from_le_bytes(raw[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = u32::from_le_bytes(raw[pos + 4..pos + 8].try_into().unwrap());
        let start = pos + 8;
        let end = start.checked_add(len).context("GLB chunk length overflow")?;
        if end > raw.len() {
            bail!("truncated GLB chunk at offset {pos}");
        }
        if kind == GLB_CHUNK_BIN {
            bin = &raw[start..end];
            break;
        }
        pos = end;
    }
    Ok((root, bin))
}

/// One interleaved-ready map vertex (positions in map/world units, linear color).
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

/// A baked prefab mesh: the node mesh plus all child nodes with their transforms.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrefabMesh {
    pub name: String,
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub node_count: usize,
}

/// All drawable prefabs decoded from `models/map.glb`.
#[derive(Debug, Clone, Default)]
pub struct PrefabGeometry {
    pub prefabs: BTreeMap<String, PrefabMesh>,
    pub total_vertices: usize,
    pub total_triangles: usize,
}

#[derive(Debug, Clone, Default)]
struct RawPrimitive {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    has_color: bool,
}

fn accessor_components(kind: &str) -> Result<usize> {
    Ok(match kind {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT2" => 4,
        "MAT3" => 9,
        "MAT4" => 16,
        other => bail!("unsupported glTF accessor type {other:?}"),
    })
}

/// Decode an accessor into interleaved floats (normalized integer types are scaled).
fn read_accessor_floats(root: &GltfRoot, bin: &[u8], index: usize) -> Result<Vec<f32>> {
    let acc = root
        .accessors
        .get(index)
        .with_context(|| format!("accessor {index} out of range"))?;
    let comps = accessor_components(&acc.kind)?;
    let bv = acc
        .buffer_view
        .and_then(|i| root.buffer_views.get(i))
        .with_context(|| format!("accessor {index} has no bufferView"))?;
    if bv.buffer != 0 {
        bail!("accessor {index} references buffer {} (only buffer 0 is supported)", bv.buffer);
    }
    let elem_size = match acc.component_type {
        5120 | 5121 => 1usize,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        other => bail!("unsupported accessor component type {other}"),
    };
    let tight = comps * elem_size;
    let stride = bv.byte_stride.filter(|s| *s > 0).unwrap_or(tight);
    let start = bv.byte_offset + acc.byte_offset;
    let view_end = bv.byte_offset + bv.byte_length;
    if acc.count > 0 {
        let needed = start
            .checked_add((acc.count - 1) * stride + tight)
            .context("accessor byte range overflow")?;
        if needed > bin.len() || needed > view_end.min(bin.len()) {
            bail!(
                "accessor {index} reads past its bufferView (need {needed}, view ends {view_end}, bin {})",
                bin.len()
            );
        }
    }
    let mut out = Vec::with_capacity(acc.count * comps);
    for i in 0..acc.count {
        let base = start + i * stride;
        for c in 0..comps {
            let at = base + c * elem_size;
            let value = match acc.component_type {
                5120 => {
                    let v = bin[at] as i8 as f32;
                    if acc.normalized { (v / 127.0).max(-1.0) } else { v }
                }
                5121 => {
                    let v = bin[at] as f32;
                    if acc.normalized { v / 255.0 } else { v }
                }
                5122 => {
                    let v = i16::from_le_bytes(bin[at..at + 2].try_into().unwrap()) as f32;
                    if acc.normalized { (v / 32767.0).max(-1.0) } else { v }
                }
                5123 => {
                    let v = u16::from_le_bytes(bin[at..at + 2].try_into().unwrap()) as f32;
                    if acc.normalized { v / 65535.0 } else { v }
                }
                5125 => u32::from_le_bytes(bin[at..at + 4].try_into().unwrap()) as f32,
                5126 => f32::from_le_bytes(bin[at..at + 4].try_into().unwrap()),
                _ => unreachable!(),
            };
            out.push(value);
        }
    }
    Ok(out)
}

fn read_accessor_indices(root: &GltfRoot, bin: &[u8], index: usize) -> Result<Vec<u32>> {
    let acc = root
        .accessors
        .get(index)
        .with_context(|| format!("accessor {index} out of range"))?;
    let bv = acc
        .buffer_view
        .and_then(|i| root.buffer_views.get(i))
        .with_context(|| format!("accessor {index} has no bufferView"))?;
    if bv.buffer != 0 {
        bail!("indices accessor {index} references buffer {}", bv.buffer);
    }
    let elem_size = match acc.component_type {
        5121 => 1usize,
        5123 => 2,
        5125 => 4,
        other => bail!("unsupported index component type {other}"),
    };
    let start = bv.byte_offset + acc.byte_offset;
    let needed = start
        .checked_add(acc.count.saturating_mul(elem_size))
        .context("index accessor range overflow")?;
    if needed > bin.len() || needed > bv.byte_offset + bv.byte_length {
        bail!("indices accessor {index} reads past its bufferView");
    }
    let mut out = Vec::with_capacity(acc.count);
    for i in 0..acc.count {
        let at = start + i * elem_size;
        out.push(match acc.component_type {
            5121 => bin[at] as u32,
            5123 => u16::from_le_bytes(bin[at..at + 2].try_into().unwrap()) as u32,
            5125 => u32::from_le_bytes(bin[at..at + 4].try_into().unwrap()),
            _ => unreachable!(),
        });
    }
    Ok(out)
}

fn decode_raw_primitive(root: &GltfRoot, bin: &[u8], prim: &GltfPrimitive) -> Result<Option<RawPrimitive>> {
    if prim.mode != 4 {
        return Ok(None);
    }
    let Some(&pos_idx) = prim.attributes.get("POSITION") else {
        return Ok(None);
    };
    let pos_acc = root.accessors.get(pos_idx).context("POSITION accessor out of range")?;
    let count = pos_acc.count;
    let flat_pos = read_accessor_floats(root, bin, pos_idx)?;
    let positions: Vec<[f32; 3]> = flat_pos.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let normals = match prim.attributes.get("NORMAL") {
        Some(&idx) => {
            let flat = read_accessor_floats(root, bin, idx)?;
            flat.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
        }
        None => vec![[0.0, 1.0, 0.0]; positions.len()],
    };
    let has_color = prim.attributes.contains_key("COLOR_0");
    let colors = match prim.attributes.get("COLOR_0") {
        Some(&idx) => {
            let acc = &root.accessors[idx];
            let flat = read_accessor_floats(root, bin, idx)?;
            let comps = accessor_components(&acc.kind)?;
            flat.chunks_exact(comps)
                .map(|c| match comps {
                    3 => [c[0], c[1], c[2], 1.0],
                    _ => [c[0], c[1], c[2], c[3]],
                })
                .collect()
        }
        None => vec![[0.42, 0.42, 0.42, 1.0]; positions.len()],
    };
    if normals.len() != count || colors.len() != count {
        bail!("primitive attribute counts disagree: pos={count} nrm={} col={}", normals.len(), colors.len());
    }
    let indices = match prim.indices {
        Some(idx) => read_accessor_indices(root, bin, idx)?,
        None => (0..count as u32).collect(),
    };
    Ok(Some(RawPrimitive {
        positions,
        normals,
        colors,
        indices,
        has_color,
    }))
}

fn node_local_matrix(node: &GltfNode) -> Mat4 {
    if let Some(m) = &node.matrix {
        if m.len() == 16 {
            return Mat4::from_cols_array(&m[..16].try_into().unwrap());
        }
    }
    let t = Vec3::from_array(node.translation.unwrap_or([0.0; 3]));
    let r = node
        .rotation
        .map(|q| Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize())
        .unwrap_or(Quat::IDENTITY);
    let s = Vec3::from_array(node.scale.unwrap_or([1.0, 1.0, 1.0]));
    Mat4::from_scale_rotation_translation(s, r, t)
}

fn append_prefab_node(
    root: &GltfRoot,
    raw_meshes: &[Vec<RawPrimitive>],
    idx: usize,
    parent: Mat4,
    mesh: &mut PrefabMesh,
    depth: usize,
) -> Result<()> {
    if depth > 64 {
        bail!("prefab {:?} node hierarchy is too deep", mesh.name);
    }
    let Some(node) = root.nodes.get(idx) else {
        bail!("prefab {:?} references missing node {idx}", mesh.name);
    };
    let world = parent * node_local_matrix(node);
    // Child meshes without vertex colors are collision hulls in the live GLB.
    // They are not visible art, so do not bake them into the rendered prefab.
    if depth > 0 {
        if let Some(mesh_idx) = node.mesh {
            let only_collider = raw_meshes
                .get(mesh_idx)
                .is_some_and(|prims| prims.iter().all(|p| !p.has_color));
            if only_collider {
                return Ok(());
            }
        }
    }
    if let Some(mesh_idx) = node.mesh {
        if let Some(prims) = raw_meshes.get(mesh_idx) {
            for prim in prims {
                let base = mesh.vertices.len() as u32;
                mesh.node_count += 1;
                for i in 0..prim.positions.len() {
                    let p = world.transform_point3(Vec3::from_array(prim.positions[i]));
                    let nrm = world
                        .transform_vector3(Vec3::from_array(prim.normals[i]))
                        .normalize_or(Vec3::Y);
                    mesh.vertices.push(MeshVertex {
                        pos: p.to_array(),
                        normal: nrm.to_array(),
                        color: prim.colors[i],
                    });
                    for axis in 0..3 {
                        mesh.min[axis] = mesh.min[axis].min(p[axis]);
                        mesh.max[axis] = mesh.max[axis].max(p[axis]);
                    }
                }
                mesh.indices.extend(prim.indices.iter().map(|i| base + *i));
            }
        }
    }
    for &child in &node.children {
        append_prefab_node(root, raw_meshes, child, world, mesh, depth + 1)?;
    }
    Ok(())
}

impl PrefabGeometry {
    /// Decode all named prefab nodes (with children) from a GLB container.
    pub fn parse_glb(raw: &[u8]) -> Result<Self> {
        let (root, bin) = parse_glb_chunks(raw)?;
        let mut raw_meshes: Vec<Vec<RawPrimitive>> = Vec::with_capacity(root.meshes.len());
        for mesh in &root.meshes {
            let mut prims = Vec::new();
            for prim in &mesh.primitives {
                if let Some(decoded) = decode_raw_primitive(&root, bin, prim)? {
                    prims.push(decoded);
                }
            }
            raw_meshes.push(prims);
        }
        let mut geometry = PrefabGeometry::default();
        for (root_index, node) in root.nodes.iter().enumerate() {
            let (Some(name), Some(_)) = (&node.name, node.mesh) else {
                continue;
            };
            if geometry.prefabs.contains_key(name) {
                continue;
            }
            let mut mesh = PrefabMesh {
                name: name.clone(),
                min: [f32::INFINITY; 3],
                max: [f32::NEG_INFINITY; 3],
                ..Default::default()
            };
            append_prefab_node(&root, &raw_meshes, root_index, Mat4::IDENTITY, &mut mesh, 0)?;
            if mesh.vertices.is_empty() {
                mesh.min = [0.0; 3];
                mesh.max = [0.0; 3];
            }
            geometry.total_vertices += mesh.vertices.len();
            geometry.total_triangles += mesh.indices.len() / 3;
            geometry.prefabs.insert(name.clone(), mesh);
        }
        Ok(geometry)
    }

    pub fn get(&self, name: &str) -> Option<&PrefabMesh> {
        self.prefabs.get(name)
    }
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

pub fn load_manifest_dir(dir: &Path) -> Result<MapManifest> {
    let path = find_manifest(dir)?;
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    MapManifest::parse(&raw).with_context(|| format!("failed to parse {}", path.display()))
}

pub fn find_manifest(dir: &Path) -> Result<std::path::PathBuf> {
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

    /// GLB with one triangle (mesh 0), a root node using it and a child node
    /// using the same mesh translated +2 in X.
    fn synthetic_geometry_glb() -> Vec<u8> {
        let mut bin = Vec::new();
        for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        for _ in 0..3 {
            for v in [0.0f32, 0.0, 1.0] {
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        for _ in 0..3 {
            for v in [65535u16, 0, 0, 65535] {
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        for index in [0u16, 1, 2] {
            bin.extend_from_slice(&index.to_le_bytes());
        }
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let bin_len = bin.len();
        let json = format!(
            r#"{{
                "asset": {{"version": "2.0"}},
                "nodes": [
                    {{"name": "root.prefab", "mesh": 0, "children": [1]}},
                    {{"name": "child.prefab", "mesh": 0, "translation": [2.0, 0.0, 0.0]}}
                ],
                "meshes": [
                    {{"primitives": [{{"attributes": {{"POSITION": 0, "NORMAL": 1, "COLOR_0": 2}}, "indices": 3, "mode": 4}}]}}
                ],
                "accessors": [
                    {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0]}},
                    {{"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"}},
                    {{"bufferView": 2, "componentType": 5123, "normalized": true, "count": 3, "type": "VEC4"}},
                    {{"bufferView": 3, "componentType": 5123, "count": 3, "type": "SCALAR"}}
                ],
                "bufferViews": [
                    {{"buffer": 0, "byteOffset": 0, "byteLength": 36}},
                    {{"buffer": 0, "byteOffset": 36, "byteLength": 36}},
                    {{"buffer": 0, "byteOffset": 72, "byteLength": 24}},
                    {{"buffer": 0, "byteOffset": 96, "byteLength": 6}}
                ],
                "buffers": [{{"byteLength": {bin_len}}}]
            }}"#
        );
        let mut json_bytes = json.into_bytes();
        while json_bytes.len() % 4 != 0 {
            json_bytes.push(b' ');
        }
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(GLB_MAGIC);
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&GLB_CHUNK_JSON.to_le_bytes());
        out.extend_from_slice(&json_bytes);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&GLB_CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(&bin);
        out
    }

    #[test]
    fn decodes_glb_geometry_and_bakes_child_transforms() {
        let raw = synthetic_geometry_glb();
        let geometry = PrefabGeometry::parse_glb(&raw).unwrap();
        assert_eq!(geometry.prefabs.len(), 2);
        let root = geometry.get("root.prefab").unwrap();
        assert_eq!(root.vertices.len(), 6);
        assert_eq!(root.indices, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(root.node_count, 2);
        assert_eq!(root.min, [0.0, 0.0, 0.0]);
        assert_eq!(root.max, [3.0, 1.0, 0.0]);
        assert_eq!(root.vertices[0].pos, [0.0, 0.0, 0.0]);
        assert_eq!(root.vertices[3].pos, [2.0, 0.0, 0.0]);
        assert_eq!(root.vertices[4].pos, [3.0, 0.0, 0.0]);
        assert_eq!(root.vertices[5].pos, [2.0, 1.0, 0.0]);
        assert_eq!(root.vertices[0].normal, [0.0, 0.0, 1.0]);
        assert_eq!(root.vertices[0].color, [1.0, 0.0, 0.0, 1.0]);

        // The child node is also exposed as its own prefab with its local transform.
        let child = geometry.get("child.prefab").unwrap();
        assert_eq!(child.vertices.len(), 3);
        assert_eq!(child.min, [2.0, 0.0, 0.0]);
        assert_eq!(child.max, [3.0, 1.0, 0.0]);
        assert_eq!(geometry.total_vertices, 9);
        assert_eq!(geometry.total_triangles, 3);
    }

    #[test]
    fn parses_manifest_lighting_and_colors() {
        let json = r##"{
            "sun": {"direction": {"x": 0, "y": 2, "z": 0}, "color": "#FFFFFF"},
            "ambient": "#808080",
            "fog": {"density": "0.03", "color": "#000000"},
            "render": {"FogDensity": "0.02", "Diffuse": "1.25", "Direct": "1.3", "Indirect": "0.75"}
        }"##;
        let manifest = MapManifest::parse(json).unwrap();
        let light = manifest.lighting();
        assert_close3(light.sun_dir, [0.0, 1.0, 0.0]);
        assert_close3(light.sun_color, [1.0, 1.0, 1.0]);
        assert!((light.ambient[0] - 0.2158).abs() < 0.001);
        assert_eq!(light.fog_color, [0.0, 0.0, 0.0]);
        assert!((light.fog_density - 0.02).abs() < 1e-6);
        assert!((light.diffuse - 1.25).abs() < 1e-6);
        assert!((light.direct - 1.3).abs() < 1e-6);
        assert!((light.indirect - 0.75).abs() < 1e-6);
        // Defaults apply when fields are absent.
        let default_light = MapManifest::parse("{}").unwrap().lighting();
        assert_eq!(default_light.sun_dir, MapLighting::default().sun_dir);
    }

    fn assert_close3(a: [f32; 3], b: [f32; 3]) {
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < 1e-5, "{a:?} != {b:?}");
        }
    }
}
