//! Native 3D map renderer (wgpu + winit).
//!
//! Loads a live map folder produced by `tools/map_assets.py` (manifest JSON +
//! `map.glb`), instances every prefab placement into one static mesh, and
//! draws it in a desktop window with a free-fly camera. The same render core
//! can draw one frame offscreen to a PNG for checks.

use crate::collision::CollisionGrid;
use crate::mapdata::{MapLighting, MeshVertex, PrefabGeometry, load_manifest_dir};
use anyhow::{Context, Result, anyhow, bail};
use glam::{Mat4, Vec3};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use wgpu::util::DeviceExt as _;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

const FOV_Y: f32 = 70.0;
const NEAR: f32 = 0.05;
const FAR: f32 = 400.0;
const MOUSE_SENSITIVITY: f32 = 0.0025;
const DYNAMIC_VERTEX_CAPACITY: usize = 131_072;
const DYNAMIC_INDEX_CAPACITY: usize = 393_216;
const OVERLAY_VERTEX_CAPACITY: usize = 262_144;

/// One screen-space vertex for the 2D HUD overlay (NDC position + RGBA).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct OverlayVertex {
    pub pos: [f32; 2],
    pub color: [f32; 4],
}

/// First-person / free-fly camera. Yaw 0 looks along -Z, matching the live game.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
}

impl Camera {
    pub fn parse(text: &str) -> Result<Self> {
        let parts: Vec<f32> = text
            .split(',')
            .map(|part| part.trim().parse::<f32>())
            .collect::<std::result::Result<_, _>>()
            .with_context(|| format!("invalid --camera value {text:?} (want x,y,z,yaw,pitch)"))?;
        if parts.len() != 5 {
            bail!("--camera wants 5 comma-separated numbers: x,y,z,yaw,pitch");
        }
        Ok(Self {
            pos: Vec3::new(parts[0], parts[1], parts[2]),
            yaw: parts[3],
            pitch: parts[4].clamp(-1.5, 1.5),
        })
    }

    pub fn forward(&self) -> Vec3 {
        let cp = self.pitch.cos();
        Vec3::new(-self.yaw.sin() * cp, self.pitch.sin(), -self.yaw.cos() * cp)
    }

    pub fn forward_flat(&self) -> Vec3 {
        Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    pub fn right_flat(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin())
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.view_proj_fov(aspect, FOV_Y)
    }

    pub fn view_proj_fov(&self, aspect: f32, fov_y_deg: f32) -> Mat4 {
        let view = Mat4::look_to_rh(self.pos, self.forward(), Vec3::Y);
        let proj = Mat4::perspective_rh(
            fov_y_deg.clamp(5.0, 120.0).to_radians(),
            aspect.max(0.01),
            NEAR,
            FAR,
        );
        proj * view
    }
}

/// Static map geometry built from a manifest and the shared prefab GLB.
pub struct SceneData {
    pub name: String,
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub lighting: MapLighting,
    pub camera_start: Camera,
    pub center: Vec3,
    /// Spawn marker world positions with their facing yaw (from marker `ry`).
    pub spawns: Vec<(Vec3, f32)>,
    /// Cell collision grid from the same manifest (used by the live predictor and top-down camera).
    pub collision: CollisionGrid,
    /// Map grid size in cells and XZ footprint used by the full 2D map overlay.
    pub width: u32,
    pub depth: u32,
    pub footprint: Vec<bool>,
    pub placements_drawn: usize,
    pub missing_kinds: Vec<String>,
}

fn placement_rotation(x: u8, y: u8, z: u8) -> Mat4 {
    let quarter = std::f32::consts::FRAC_PI_2;
    Mat4::from_rotation_z(z as f32 * quarter)
        * Mat4::from_rotation_y(y as f32 * quarter)
        * Mat4::from_rotation_x(x as f32 * quarter)
}

/// Pick a cardinal facing for a spawn marker that is not blocked by solid cells
/// and leans toward the map center. Live spawn markers do not always face open
/// space with their `ry` value alone, so check nearby occupancy.
fn open_spawn_yaw(
    solid: &HashSet<(i32, i32, i32)>,
    placement: &crate::mapdata::Placement,
    center_x: f32,
    center_z: f32,
) -> f32 {
    let quarter = std::f32::consts::FRAC_PI_2;
    let dirs: [(i32, i32, f32); 4] = [
        (0, -1, 0.0),
        (1, 0, -quarter),
        (0, 1, std::f32::consts::PI),
        (-1, 0, quarter),
    ];
    let cdx = center_x - (placement.x as f32 + 0.5);
    let cdz = center_z - (placement.z as f32 + 0.5);
    let clen = (cdx * cdx + cdz * cdz).sqrt().max(1e-4);
    let mut best: Option<(i32, f32, f32)> = None;
    for (dx, dz, yaw) in dirs {
        let mut blocks = 0i32;
        for step in 1..=3 {
            for dy in 0..=1 {
                if solid.contains(&(
                    placement.x + dx * step,
                    placement.y + dy,
                    placement.z + dz * step,
                )) {
                    blocks += 4 - step;
                }
            }
        }
        let toward = (dx as f32 * cdx + dz as f32 * cdz) / clen;
        let candidate = (blocks, -toward, yaw);
        if best.is_none_or(|b| (candidate.0, candidate.1) < (b.0, b.1)) {
            best = Some(candidate);
        }
    }
    best.map(|b| b.2).unwrap_or(0.0)
}

impl SceneData {
    pub fn load(dir: &Path) -> Result<Self> {
        let manifest = load_manifest_dir(dir)?;
        let glb_path = dir.join("map.glb");
        let raw = std::fs::read(&glb_path)
            .with_context(|| format!("failed to read {}", glb_path.display()))?;
        let geometry = PrefabGeometry::parse_glb(&raw)
            .with_context(|| format!("failed to parse {}", glb_path.display()))?;
        let lighting = manifest.lighting();

        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut placements_drawn = 0usize;
        let mut missing: HashSet<String> = HashSet::new();
        let mut solid_cells: HashSet<(i32, i32, i32)> = HashSet::new();
        let mut footprint = vec![false; (manifest.width * manifest.depth) as usize];
        for (kind, placement) in manifest.placements() {
            // Marker and dynamic overlay cells are not static map geometry.
            if kind.starts_with("SPECIAL.") || kind.starts_with("DYNAMIC.") {
                continue;
            }
            if placement.x >= 0
                && placement.z >= 0
                && placement.x < manifest.width as i32
                && placement.z < manifest.depth as i32
            {
                footprint[placement.z as usize * manifest.width as usize + placement.x as usize] = true;
            }
            solid_cells.insert((placement.x, placement.y, placement.z));
            let Some(prefab) = geometry.get(kind) else {
                missing.insert(kind.to_string());
                continue;
            };
            let rot = placement_rotation(placement.rx, placement.ry, placement.rz);
            let center = Vec3::from_array(placement.world_pos());
            let xform = Mat4::from_translation(center) * rot;
            let base = vertices.len() as u32;
            for v in &prefab.vertices {
                let pos = xform.transform_point3(Vec3::from_array(v.pos)).to_array();
                let normal = rot
                    .transform_vector3(Vec3::from_array(v.normal))
                    .normalize_or(Vec3::Y)
                    .to_array();
                vertices.push(MeshVertex {
                    pos,
                    normal,
                    color: v.color,
                });
            }
            indices.extend(prefab.indices.iter().map(|i| base + *i));
            placements_drawn += 1;
        }

        let grid_center = Vec3::new(
            manifest.width as f32 * 0.5,
            manifest.height as f32 * 0.5,
            manifest.depth as f32 * 0.5,
        );
        let spawns: Vec<(Vec3, f32)> = manifest
            .team_spawns(1)
            .iter()
            .chain(manifest.team_spawns(2))
            .map(|p| {
                (
                    Vec3::from_array(p.world_pos()),
                    open_spawn_yaw(&solid_cells, p, grid_center.x, grid_center.z),
                )
            })
            .collect();
        let spawn = manifest
            .team_spawns(1)
            .first()
            .or_else(|| manifest.team_spawns(2).first())
            .map(|p| p.world_pos())
            .unwrap_or([grid_center.x, grid_center.y, grid_center.z]);
        let eye = Vec3::new(spawn[0], spawn[1] + 1.25, spawn[2]);
        let dx = grid_center.x - eye.x;
        let dz = grid_center.z - eye.z;
        let yaw = spawns
            .first()
            .map(|(_, yaw)| *yaw)
            .unwrap_or_else(|| (-dx).atan2(-dz));
        let camera_start = Camera {
            pos: eye,
            yaw,
            pitch: -0.08,
        };
        let mut missing_kinds: Vec<String> = missing.into_iter().collect();
        missing_kinds.sort();
        let collision = CollisionGrid::from_manifest(&manifest);
        Ok(Self {
            name: manifest.name,
            vertices,
            indices,
            lighting,
            camera_start,
            center: grid_center,
            spawns,
            collision,
            width: manifest.width,
            depth: manifest.depth,
            footprint,
            placements_drawn,
            missing_kinds,
        })
    }

    /// Empty scene used while the live game joins and map assets load.
    pub fn placeholder() -> Self {
        Self {
            name: "Connecting".to_string(),
            vertices: Vec::new(),
            indices: Vec::new(),
            lighting: MapLighting::default(),
            camera_start: Camera {
                pos: Vec3::new(0.0, 2.0, 4.0),
                yaw: 0.0,
                pitch: 0.0,
            },
            center: Vec3::ZERO,
            spawns: Vec::new(),
            collision: CollisionGrid::default(),
            width: 0,
            depth: 0,
            footprint: Vec::new(),
            placements_drawn: 0,
            missing_kinds: Vec::new(),
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "{:?}: {} prefabs, {} vertices, {} triangles, missing={:?}",
            self.name,
            self.placements_drawn,
            self.vertices.len(),
            self.indices.len() / 3,
            self.missing_kinds
        )
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    ambient: [f32; 4],
    fog_color: [f32; 4],
    params: [f32; 4],
}

const VERTEX_ATTRS: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
const OVERLAY_ATTRS: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4];

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<MeshVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &VERTEX_ATTRS,
    }
}

pub(crate) struct RenderCore {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    overlay_pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    globals_buffer: wgpu::Buffer,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    dyn_vertex_buffer: wgpu::Buffer,
    dyn_index_buffer: wgpu::Buffer,
    dyn_vertex_capacity: usize,
    dyn_index_capacity: usize,
    overlay_buffer: wgpu::Buffer,
    overlay_capacity: usize,
    depth_size: (u32, u32),
    depth_view: wgpu::TextureView,
    lighting: MapLighting,
    clear_color: wgpu::Color,
}

impl RenderCore {
    pub(crate) fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        scene: &SceneData,
        size: (u32, u32),
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals bind group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map pipeline layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[vertex_layout()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_sky",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_sky",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let overlay_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("overlay.wgsl").into()),
        });
        let overlay_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay pipeline layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let overlay_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("overlay pipeline"),
            layout: Some(&overlay_layout),
            vertex: wgpu::VertexState {
                module: &overlay_shader,
                entry_point: "vs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<OverlayVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &OVERLAY_ATTRS,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &overlay_shader,
                entry_point: "fs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let dyn_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dynamic vertices"),
            size: (DYNAMIC_VERTEX_CAPACITY * std::mem::size_of::<MeshVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let dyn_index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dynamic indices"),
            size: (DYNAMIC_INDEX_CAPACITY * std::mem::size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let overlay_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("overlay vertices"),
            size: (OVERLAY_VERTEX_CAPACITY * std::mem::size_of::<OverlayVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("map vertices"),
            contents: bytemuck::cast_slice(&scene.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let fallback_indices = [0u32, 0, 0];
        let index_data: &[u32] = if scene.indices.is_empty() {
            &fallback_indices
        } else {
            &scene.indices
        };
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("map indices"),
            contents: bytemuck::cast_slice(index_data),
            usage: wgpu::BufferUsages::INDEX,
        });
        let depth_view = create_depth_view(&device, size);
        let fc = scene.lighting.fog_color;
        RenderCore {
            device,
            queue,
            pipeline,
            sky_pipeline,
            overlay_pipeline,
            bind_group,
            globals_buffer,
            vertex_buffer,
            index_buffer,
            index_count: scene.indices.len() as u32,
            dyn_vertex_buffer,
            dyn_index_buffer,
            dyn_vertex_capacity: DYNAMIC_VERTEX_CAPACITY,
            dyn_index_capacity: DYNAMIC_INDEX_CAPACITY,
            overlay_buffer,
            overlay_capacity: OVERLAY_VERTEX_CAPACITY,
            depth_size: size,
            depth_view,
            lighting: scene.lighting,
            clear_color: wgpu::Color {
                r: fc[0] as f64,
                g: fc[1] as f64,
                b: fc[2] as f64,
                a: 1.0,
            },
        }
    }

    pub(crate) fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Swap the static map geometry after the live join tells us the map index.
    pub(crate) fn set_scene(&mut self, scene: &SceneData) {
        let vertex_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("map vertices"),
                contents: bytemuck::cast_slice(&scene.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let fallback_indices = [0u32, 0, 0];
        let index_data: &[u32] = if scene.indices.is_empty() {
            &fallback_indices
        } else {
            &scene.indices
        };
        let index_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("map indices"),
                contents: bytemuck::cast_slice(index_data),
                usage: wgpu::BufferUsages::INDEX,
            });
        self.vertex_buffer = vertex_buffer;
        self.index_buffer = index_buffer;
        self.index_count = scene.indices.len() as u32;
        self.lighting = scene.lighting;
        let fc = scene.lighting.fog_color;
        self.clear_color = wgpu::Color {
            r: fc[0] as f64,
            g: fc[1] as f64,
            b: fc[2] as f64,
            a: 1.0,
        };
    }

    pub(crate) fn resize_depth(&mut self, size: (u32, u32)) {
        if size.0 == 0 || size.1 == 0 || size == self.depth_size {
            return;
        }
        self.depth_view = create_depth_view(&self.device, size);
        self.depth_size = size;
    }

    fn write_globals(&self, camera: &Camera, aspect: f32, fov_y_deg: f32, topdown: bool) {
        let l = self.lighting;
        let len = (l.sun_dir[0] * l.sun_dir[0]
            + l.sun_dir[1] * l.sun_dir[1]
            + l.sun_dir[2] * l.sun_dir[2])
            .sqrt()
            .max(1e-5);
        let sun = [l.sun_dir[0] / len, l.sun_dir[1] / len, l.sun_dir[2] / len];
        let indirect = l.indirect.max(0.2);
        let ambient = [
            l.ambient[0] + 0.20 * indirect,
            l.ambient[1] + 0.23 * indirect,
            l.ambient[2] + 0.28 * indirect,
        ];
        let sun_strength = l.direct.max(0.1) * l.diffuse.max(0.1);
        let g = Globals {
            view_proj: camera.view_proj_fov(aspect, fov_y_deg).to_cols_array_2d(),
            camera_pos: [camera.pos.x, camera.pos.y, camera.pos.z, 1.0],
            sun_dir: [sun[0], sun[1], sun[2], 0.0],
            sun_color: [
                l.sun_color[0],
                l.sun_color[1],
                l.sun_color[2],
                sun_strength,
            ],
            ambient: [ambient[0], ambient[1], ambient[2], 1.0],
            fog_color: [l.fog_color[0], l.fog_color[1], l.fog_color[2], 1.0],
            params: [
                l.fog_density.max(0.0),
                if topdown { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
        };
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&g));
    }

    /// Draw the map, optional dynamic meshes, and the 2D HUD overlay.
    pub(crate) fn render_scene(
        &self,
        view: &wgpu::TextureView,
        camera: &Camera,
        aspect: f32,
        dynamic_vertices: &[MeshVertex],
        dynamic_indices: &[u32],
        overlay: &[OverlayVertex],
    ) {
        self.render_scene_fov(
            view,
            camera,
            aspect,
            FOV_Y,
            false,
            dynamic_vertices,
            dynamic_indices,
            overlay,
        );
    }

    /// Draw a frame with a custom vertical field of view (used for scope zoom).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_scene_fov(
        &self,
        view: &wgpu::TextureView,
        camera: &Camera,
        aspect: f32,
        fov_y_deg: f32,
        topdown: bool,
        dynamic_vertices: &[MeshVertex],
        dynamic_indices: &[u32],
        overlay: &[OverlayVertex],
    ) {
        self.write_globals(camera, aspect, fov_y_deg, topdown);
        let mut dyn_index_count = 0u32;
        if !dynamic_vertices.is_empty()
            && !dynamic_indices.is_empty()
            && dynamic_vertices.len() <= self.dyn_vertex_capacity
            && dynamic_indices.len() <= self.dyn_index_capacity
        {
            self.queue.write_buffer(
                &self.dyn_vertex_buffer,
                0,
                bytemuck::cast_slice(dynamic_vertices),
            );
            self.queue.write_buffer(
                &self.dyn_index_buffer,
                0,
                bytemuck::cast_slice(dynamic_indices),
            );
            dyn_index_count = dynamic_indices.len() as u32;
        }
        let overlay_count = overlay.len().min(self.overlay_capacity) as u32;
        if overlay_count > 0 {
            self.queue.write_buffer(
                &self.overlay_buffer,
                0,
                bytemuck::cast_slice(&overlay[..overlay_count as usize]),
            );
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("scene encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(self.clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.index_count, 0, 0..1);
            if dyn_index_count > 0 {
                pass.set_vertex_buffer(0, self.dyn_vertex_buffer.slice(..));
                pass.set_index_buffer(
                    self.dyn_index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..dyn_index_count, 0, 0..1);
            }
        }
        if overlay_count > 0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.overlay_pipeline);
            pass.set_vertex_buffer(0, self.overlay_buffer.slice(..));
            pass.draw(0..overlay_count, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
    }

    fn render_to_view(&self, view: &wgpu::TextureView, camera: &Camera, aspect: f32) {
        self.render_scene(view, camera, aspect, &[], &[], &[]);
    }
}

pub(crate) fn create_depth_view(device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth"),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

pub(crate) fn make_instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        flags: wgpu::InstanceFlags::default(),
        dx12_shader_compiler: wgpu::Dx12Compiler::default(),
        gles_minor_version: wgpu::Gles3MinorVersion::default(),
    })
}

pub(crate) fn request_device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'static>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let high = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: surface,
        force_fallback_adapter: false,
    }));
    let adapter = match high {
        Some(adapter) => adapter,
        None => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: surface,
            force_fallback_adapter: true,
        }))
        .context("no usable graphics adapter (GPU or software fallback)")?,
    };
    let info = adapter.get_info();
    println!(
        "[render] adapter: {} ({:?}, {:?})",
        info.name, info.backend, info.device_type
    );
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("shellshockers device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults(),
        },
        None,
    ))
    .context("failed to create graphics device")?;
    Ok((adapter, device, queue))
}

/// Render one frame without a window and save it as an RGBA PNG.
pub fn render_screenshot(
    scene: &SceneData,
    camera: &Camera,
    width: u32,
    height: u32,
    path: &Path,
) -> Result<()> {
    if width == 0 || height == 0 {
        bail!("screenshot size must be non-zero");
    }
    let instance = make_instance();
    let (_adapter, device, queue) = request_device(&instance, None)?;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let core = RenderCore::new(device, queue, format, scene, (width, height));
    let texture = core.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("screenshot target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    core.render_to_view(&view, camera, width as f32 / height as f32);

    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let bytes_per_row = unpadded.div_ceil(align) * align;
    let readback = core.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("screenshot readback"),
        size: (bytes_per_row * height) as wgpu::BufferAddress,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = core
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("screenshot copy"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &readback,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    core.queue.submit(Some(encoder.finish()));

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    core.device.poll(wgpu::Maintain::Wait);
    rx.recv()
        .context("screenshot readback channel closed")?
        .map_err(|e| anyhow!("screenshot readback failed: {e:?}"))?;
    let mapped = slice.get_mapped_range();
    let mut pixels = Vec::with_capacity((unpadded * height) as usize);
    for row in 0..height {
        let start = (row * bytes_per_row) as usize;
        pixels.extend_from_slice(&mapped[start..start + unpadded as usize]);
    }
    drop(mapped);
    readback.unmap();

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
    }
    let file = std::fs::File::create(path)
        .with_context(|| format!("failed to create {}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().context("failed to write PNG header")?;
    writer
        .write_image_data(&pixels)
        .context("failed to write PNG data")?;
    Ok(())
}

struct WindowState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    core: RenderCore,
    camera: Camera,
    keys: HashSet<KeyCode>,
    captured: bool,
    speed: f32,
    last_frame: Instant,
}

impl WindowState {
    fn new(event_loop: &ActiveEventLoop, scene: &SceneData, camera: Camera) -> Result<Self> {
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title(format!("Shell Shockers Rust - {}", scene.name))
                        .with_inner_size(LogicalSize::new(1280.0, 720.0)),
                )
                .context("failed to create window")?,
        );
        let instance = make_instance();
        let surface = instance
            .create_surface(window.clone())
            .context("failed to create window surface")?;
        let (adapter, device, queue) = request_device(&instance, Some(&surface))?;
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let core = RenderCore::new(device, queue, format, scene, (width, height));
        Ok(Self {
            window,
            surface,
            config,
            core,
            camera,
            keys: HashSet::new(),
            captured: false,
            speed: 6.0,
            last_frame: Instant::now(),
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.core.device, &self.config);
        self.core.resize_depth((width, height));
    }

    fn capture_cursor(&mut self) {
        let grabbed = self
            .window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| self.window.set_cursor_grab(CursorGrabMode::Confined));
        if grabbed.is_err() {
            eprintln!("[render] could not grab the cursor; mouse look may not work");
        }
        self.window.set_cursor_visible(false);
        self.captured = true;
    }

    fn release_cursor(&mut self) {
        let _ = self.window.set_cursor_grab(CursorGrabMode::None);
        self.window.set_cursor_visible(true);
        self.captured = false;
    }

    fn update(&mut self, dt: f32) {
        let mut dir = Vec3::ZERO;
        if self.keys.contains(&KeyCode::KeyW) {
            dir += self.camera.forward_flat();
        }
        if self.keys.contains(&KeyCode::KeyS) {
            dir -= self.camera.forward_flat();
        }
        if self.keys.contains(&KeyCode::KeyD) {
            dir += self.camera.right_flat();
        }
        if self.keys.contains(&KeyCode::KeyA) {
            dir -= self.camera.right_flat();
        }
        if self.keys.contains(&KeyCode::Space) {
            dir += Vec3::Y;
        }
        if self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ControlLeft) {
            dir -= Vec3::Y;
        }
        if dir.length_squared() > 0.0 {
            self.camera.pos += dir.normalize() * self.speed * dt;
        }
    }

    fn render(&mut self) {
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.core.device, &self.config);
                return;
            }
            Err(wgpu::SurfaceError::Timeout) => return,
            Err(err) => {
                eprintln!("[render] surface error: {err:?}");
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        self.core.render_to_view(&view, &self.camera, aspect);
        frame.present();
    }
}

struct ViewerApp {
    scene: SceneData,
    start_camera: Option<Camera>,
    state: Option<WindowState>,
}

impl ApplicationHandler for ViewerApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let camera = self.start_camera.unwrap_or(self.scene.camera_start);
        match WindowState::new(event_loop, &self.scene, camera) {
            Ok(state) => {
                println!(
                    "[render] window open; click to capture mouse, WASD move, Space/Shift up/down, wheel speed, Esc release/quit"
                );
                state.window.request_redraw();
                self.state = Some(state);
            }
            Err(err) => {
                eprintln!("error: {err:#}");
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => state.resize(size.width, size.height),
            WindowEvent::Focused(false) => {
                if state.captured {
                    state.release_cursor();
                }
                state.keys.clear();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if !state.captured {
                    state.capture_cursor();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(pos) => pos.y as f32 / 40.0,
                };
                state.speed = (state.speed * (1.0 + steps * 0.12).clamp(0.5, 2.0)).clamp(1.0, 40.0);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match (code, event.state) {
                        (KeyCode::Escape, ElementState::Pressed) if !event.repeat => {
                            if state.captured {
                                state.release_cursor();
                            } else {
                                event_loop.exit();
                            }
                        }
                        (_, ElementState::Pressed) => {
                            state.keys.insert(code);
                        }
                        (_, ElementState::Released) => {
                            state.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => state.render(),
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let DeviceEvent::MouseMotion { delta } = event {
            if state.captured {
                state.camera.yaw -= delta.0 as f32 * MOUSE_SENSITIVITY;
                state.camera.pitch =
                    (state.camera.pitch - delta.1 as f32 * MOUSE_SENSITIVITY).clamp(-1.5, 1.5);
            }
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(state) = self.state.as_mut() {
            let now = Instant::now();
            let dt = now
                .duration_since(state.last_frame)
                .as_secs_f32()
                .min(0.1);
            state.last_frame = now;
            state.update(dt);
            state.window.request_redraw();
        }
    }
}

/// Open the interactive map viewer window.
pub fn run_viewer(scene: SceneData, camera: Option<Camera>) -> Result<()> {
    let event_loop = EventLoop::new().context("failed to create event loop")?;
    let mut app = ViewerApp {
        scene,
        start_camera: camera,
        state: None,
    };
    event_loop.run_app(&mut app).context("event loop failed")?;
    Ok(())
}
