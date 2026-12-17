//! Live 3D game window: winit window + wgpu map scene + HUD overlay.
//!
//! The async network task owns the live `World`; this module reads snapshots
//! from `live::SharedLive`, writes mouse/keyboard input back, and draws the
//! map, player eggs, items, shots, and a 2D pixel-font HUD.

use crate::collision::CollisionGrid;
use crate::control::{
    KEY_BACK, KEY_FORWARD, KEY_JUMP, KEY_LEFT, KEY_RIGHT, KEY_SCOPE,
};
use crate::guns::{self, GunModel};
use crate::input::ImmediateAction;
use crate::live::{LiveStats, SharedLive};
use crate::mapdata::MeshVertex;
use crate::protocol::Vec3 as NetVec3;
use crate::render::{self, Camera, OverlayVertex, RenderCore, SceneData};
use crate::world::{game_mode_name, Player, World};
use anyhow::{Context, Result};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

const MOUSE_SENSITIVITY: f32 = 0.0023;
/// Eye height above the player's egg centre (`pos.y` is the egg centre).
const EYE_HEIGHT: f32 = 0.22;
/// Hard frame-rate cap for the live window.
const TARGET_FPS: f32 = 240.0;
/// Frame interval for [`TARGET_FPS`] (about 4.167 ms).
const FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 240);
/// Spin the last part of each frame wait for steady pacing.
const SPIN_WAIT: Duration = Duration::from_micros(700);

#[derive(Debug, Clone)]
struct Snapshot {
    world: World,
    joined: bool,
    alive: bool,
    predicted: Vec3,
    predicted_ready: bool,
    stats: LiveStats,
    status: String,
    finished: bool,
    error: Option<String>,
    map_error: Option<String>,
    my_id: Option<u8>,
}

impl Snapshot {
    fn take(live: &SharedLive) -> Self {
        let view = live.lock();
        Self {
            world: view.world.clone(),
            joined: view.joined,
            alive: view.alive,
            predicted: Vec3::new(
                view.predictor.predicted.x,
                view.predictor.predicted.y,
                view.predictor.predicted.z,
            ),
            predicted_ready: view.predictor.initialized,
            stats: view.stats.clone(),
            status: view.status.clone(),
            finished: view.finished,
            error: view.error.clone(),
            map_error: view.map_error.clone(),
            my_id: view.my_player_id,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct TemplateMesh {
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
}

impl TemplateMesh {
    fn sphere(rings: usize, sectors: usize) -> Self {
        let mut vertices = Vec::new();
        for ring in 0..=rings {
            let theta = ring as f32 / rings as f32 * std::f32::consts::PI;
            let y = theta.cos();
            let radius = theta.sin();
            for sector in 0..=sectors {
                let phi = sector as f32 / sectors as f32 * std::f32::consts::TAU;
                let x = radius * phi.cos();
                let z = radius * phi.sin();
                vertices.push(MeshVertex {
                    pos: [x, y, z],
                    normal: [x, y, z],
                    color: [1.0, 1.0, 1.0, 1.0],
                });
            }
        }
        let mut indices = Vec::new();
        let stride = sectors + 1;
        for ring in 0..rings {
            for sector in 0..sectors {
                let a = (ring * stride + sector) as u32;
                let b = a + stride as u32;
                indices.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
            }
        }
        Self { vertices, indices }
    }

    fn cube() -> Self {
        let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
            ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
            ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
            ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ];
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for (normal, t1, t2) in faces {
            let n = Vec3::from_array(normal);
            let a = Vec3::from_array(t1);
            let b = Vec3::from_array(t2);
            let base = vertices.len() as u32;
            for (sa, sb) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let p = (n + a * sa + b * sb) * 0.5;
                vertices.push(MeshVertex {
                    pos: p.to_array(),
                    normal: normal,
                    color: [1.0, 1.0, 1.0, 1.0],
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        Self { vertices, indices }
    }

}

fn append_template(
    out_vertices: &mut Vec<MeshVertex>,
    out_indices: &mut Vec<u32>,
    template: &TemplateMesh,
    xform: Mat4,
    color: [f32; 4],
) {
    let base = out_vertices.len() as u32;
    for vertex in &template.vertices {
        let pos = xform.transform_point3(Vec3::from_array(vertex.pos));
        let normal = xform
            .transform_vector3(Vec3::from_array(vertex.normal))
            .normalize_or(Vec3::Y);
        out_vertices.push(MeshVertex {
            pos: pos.to_array(),
            normal: normal.to_array(),
            color: [
                color[0] * vertex.color[0],
                color[1] * vertex.color[1],
                color[2] * vertex.color[2],
                color[3],
            ],
        });
    }
    out_indices.extend(template.indices.iter().map(|i| base + *i));
}

fn net_vec(v: NetVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn team_color(team: u8, id: u8) -> [f32; 4] {
    match team {
        1 => [0.08, 0.38, 1.0, 1.0],
        2 => [1.0, 0.10, 0.07, 1.0],
        _ => {
            let hue = (id as f32 * 0.37).fract();
            let (r, g, b) = hsv_to_rgb(hue, 0.75, 1.0);
            [r, g, b, 1.0]
        }
    }
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

fn item_color(kind: u8) -> [f32; 4] {
    match kind % 6 {
        0 => [1.0, 0.82, 0.18, 1.0],
        1 => [1.0, 0.45, 0.10, 1.0],
        2 => [0.20, 0.85, 1.0, 1.0],
        3 => [0.35, 1.0, 0.40, 1.0],
        4 => [0.95, 0.35, 1.0, 1.0],
        _ => [0.95, 0.95, 0.95, 1.0],
    }
}

fn append_beam(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
    cube: &TemplateMesh,
    start: Vec3,
    end: Vec3,
    half_width: f32,
    color: [f32; 4],
) {
    let delta = end - start;
    let len = delta.length();
    if len < 1e-4 {
        return;
    }
    let dir = delta / len;
    let right = dir.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(dir).normalize_or(Vec3::Y);
    let mid = (start + end) * 0.5;
    let xform = Mat4::from_cols(
        Vec4::new(right.x, right.y, right.z, 0.0) * (half_width * 2.0),
        Vec4::new(up.x, up.y, up.z, 0.0) * (half_width * 2.0),
        Vec4::new(-dir.x, -dir.y, -dir.z, 0.0) * len,
        Vec4::new(mid.x, mid.y, mid.z, 1.0),
    );
    append_template(vertices, indices, cube, xform, color);
}

// ---- 2D HUD overlay -------------------------------------------------------

struct OverlayBuilder {
    width: f32,
    height: f32,
    vertices: Vec<OverlayVertex>,
}

impl OverlayBuilder {
    fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            vertices: Vec::with_capacity(16_384),
        }
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let x0 = x / self.width * 2.0 - 1.0;
        let x1 = (x + w) / self.width * 2.0 - 1.0;
        let y0 = 1.0 - y / self.height * 2.0;
        let y1 = 1.0 - (y + h) / self.height * 2.0;
        let quad = [
            OverlayVertex { pos: [x0, y0], color },
            OverlayVertex { pos: [x0, y1], color },
            OverlayVertex { pos: [x1, y0], color },
            OverlayVertex { pos: [x1, y0], color },
            OverlayVertex { pos: [x0, y1], color },
            OverlayVertex { pos: [x1, y1], color },
        ];
        self.vertices.extend_from_slice(&quad);
    }

    fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, color: [f32; 4]) {
        self.rect(x, y, w, t, color);
        self.rect(x, y + h - t, w, t, color);
        self.rect(x, y + t, t, h - 2.0 * t, color);
        self.rect(x + w - t, y + t, t, h - 2.0 * t, color);
    }

    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, t: f32, color: [f32; 4]) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-4 {
            return;
        }
        let nx = -dy / len * t * 0.5;
        let ny = dx / len * t * 0.5;
        let to_ndc = |x: f32, y: f32| {
            [
                x / self.width * 2.0 - 1.0,
                1.0 - y / self.height * 2.0,
            ]
        };
        let a = to_ndc(x0 + nx, y0 + ny);
        let b = to_ndc(x0 - nx, y0 - ny);
        let c = to_ndc(x1 - nx, y1 - ny);
        let d = to_ndc(x1 + nx, y1 + ny);
        self.vertices.extend_from_slice(&[
            OverlayVertex { pos: a, color },
            OverlayVertex { pos: b, color },
            OverlayVertex { pos: c, color },
            OverlayVertex { pos: a, color },
            OverlayVertex { pos: c, color },
            OverlayVertex { pos: d, color },
        ]);
    }

    fn text_width(text: &str, scale: f32) -> f32 {
        text.chars().count() as f32 * 6.0 * scale
    }

    fn text(&mut self, text: &str, x: f32, y: f32, scale: f32, color: [f32; 4]) {
        let shadow = [0.0, 0.0, 0.0, 0.72 * color[3].max(0.35)];
        self.text_raw(text, x + scale.max(1.0), y + scale.max(1.0), scale, shadow);
        self.text_raw(text, x, y, scale, color);
    }

    fn text_raw(&mut self, text: &str, mut x: f32, y: f32, scale: f32, color: [f32; 4]) {
        if self.vertices.len() + text.chars().count() * 7 * 5 * 6 > 250_000 {
            return;
        }
        for ch in text.chars() {
            let upper = ch.to_ascii_uppercase();
            let glyph = glyph(upper);
            for (row, bits) in glyph.iter().enumerate() {
                if *bits == 0 {
                    continue;
                }
                for col in 0..5 {
                    if bits & (1 << (4 - col)) != 0 {
                        self.rect(
                            x + col as f32 * scale,
                            y + row as f32 * scale,
                            scale + 0.25,
                            scale + 0.25,
                            color,
                        );
                    }
                }
            }
            x += 6.0 * scale;
            if upper == ' ' {
                x -= 1.0 * scale;
            }
        }
    }

    fn text_centered(&mut self, text: &str, cx: f32, y: f32, scale: f32, color: [f32; 4]) {
        let width = Self::text_width(text, scale);
        self.text(text, cx - width * 0.5, y, scale, color);
    }

    fn text_right(&mut self, text: &str, right: f32, y: f32, scale: f32, color: [f32; 4]) {
        let width = Self::text_width(text, scale);
        self.text(text, right - width, y, scale, color);
    }
}

/// 5x7 uppercase pixel font (bit 4 is the leftmost column).
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '.' => [0, 0, 0, 0, 0, 0, 0b00100],
        ',' => [0, 0, 0, 0, 0, 0b00100, 0b01000],
        ':' => [0, 0, 0b00100, 0, 0, 0b00100, 0],
        ';' => [0, 0, 0b00100, 0, 0, 0b00100, 0b01000],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        '?' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0, 0b00100],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        '+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '\\' => [0b10000, 0b01000, 0b01000, 0b00100, 0b00010, 0b00010, 0b00001],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        ']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        '\'' => [0b00100, 0b00100, 0, 0, 0, 0, 0],
        '"' => [0b01010, 0b01010, 0, 0, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 0b11111],
        '=' => [0, 0b11111, 0, 0b11111, 0, 0, 0],
        '>' => [0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000],
        '<' => [0b00001, 0b00010, 0b00100, 0b01000, 0b00100, 0b00010, 0b00001],
        '*' => [0, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0],
        '#' => [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010],
        '%' => [0b11001, 0b11010, 0b00100, 0b00100, 0b01000, 0b10011, 0b00011],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        '@' => [0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01110],
        '|' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        _ => [0; 7],
    }
}

// ---- Live window ----------------------------------------------------------

struct LiveWindow {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    core: RenderCore,
    live: SharedLive,
    keys: HashSet<KeyCode>,
    captured: bool,
    mouse_fire: bool,
    yaw: f32,
    pitch: f32,
    view_initialized: bool,
    sphere: TemplateMesh,
    cube: TemplateMesh,
    loaded_map_dir: Option<PathBuf>,
    failed_map_dir: Option<PathBuf>,
    map_load_error: Option<String>,
    scene_loaded: bool,
    scene_name: String,
    collision: Option<Arc<CollisionGrid>>,
    topdown: bool,
    show_map: bool,
    scene_spawn: Camera,
    map_center: Vec3,
    map_width: u32,
    map_depth: u32,
    map_footprint: Vec<bool>,
    map_spawns: Vec<(Vec3, f32)>,
    cam_pos: Vec3,
    cam_initialized: bool,
    was_alive: bool,
    chat_active: bool,
    chat_text: String,
    remote_pos: HashMap<u8, Vec3>,
    last_shots_seen: u32,
    muzzle_flash_until: f32,
    shot_kick: f32,
    last_hp: u8,
    last_shield: u8,
    last_vitals_ready: bool,
    damage_flash_until: f32,
    reload_until: f32,
    frame_dt: f32,
    last_frame: Instant,
    next_frame: Instant,
    log_timer: f32,
    log_max_dt: f32,
    time: f32,
    fps: f32,
    fps_frames: u32,
    fps_elapsed: f32,
    windowed_title: String,
}

impl LiveWindow {
    fn new(event_loop: &ActiveEventLoop, live: SharedLive, start_topdown: bool) -> Result<Self> {
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Shell Shockers Rust - Connecting...")
                        .with_inner_size(LogicalSize::new(1280.0, 720.0)),
                )
                .context("failed to create window")?,
        );
        let instance = render::make_instance();
        let surface = instance
            .create_surface(window.clone())
            .context("failed to create window surface")?;
        let (adapter, device, queue) = render::request_device(&instance, Some(&surface))?;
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
        // No vsync: Fifo present mode locked the window to the monitor's 60 Hz
        // refresh. Mailbox/Immediate let the loop run at the 240 FPS cap.
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else if caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        println!("[live] present mode: {present_mode:?} (frame cap {TARGET_FPS:.0} fps)");
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);
        let placeholder = SceneData::placeholder();
        let spawn = placeholder.camera_start;
        let core = RenderCore::new(device, queue, format, &placeholder, (width, height));
        Ok(Self {
            window,
            surface,
            config,
            core,
            live,
            keys: HashSet::new(),
            captured: false,
            mouse_fire: false,
            yaw: 0.0,
            pitch: 0.0,
            view_initialized: false,
            sphere: TemplateMesh::sphere(10, 14),
            cube: TemplateMesh::cube(),
            loaded_map_dir: None,
            failed_map_dir: None,
            map_load_error: None,
            scene_loaded: false,
            scene_name: String::new(),
            collision: None,
            topdown: start_topdown,
            show_map: false,
            scene_spawn: spawn,
            map_center: Vec3::ZERO,
            map_width: 0,
            map_depth: 0,
            map_footprint: Vec::new(),
            map_spawns: Vec::new(),
            cam_pos: spawn.pos - Vec3::new(0.0, EYE_HEIGHT, 0.0),
            cam_initialized: false,
            was_alive: false,
            chat_active: false,
            chat_text: String::new(),
            remote_pos: HashMap::new(),
            last_shots_seen: 0,
            muzzle_flash_until: 0.0,
            shot_kick: 0.0,
            last_hp: 0,
            last_shield: 0,
            last_vitals_ready: false,
            damage_flash_until: 0.0,
            reload_until: 0.0,
            frame_dt: 1.0 / TARGET_FPS,
            last_frame: Instant::now(),
            next_frame: Instant::now(),
            log_timer: 0.0,
            log_max_dt: 0.0,
            time: 0.0,
            fps: 0.0,
            fps_frames: 0,
            fps_elapsed: 0.0,
            windowed_title: String::new(),
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(self.core.device(), &self.config);
        self.core.resize_depth((width, height));
    }

    fn capture_cursor(&mut self) {
        let grabbed = self
            .window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| self.window.set_cursor_grab(CursorGrabMode::Confined));
        if grabbed.is_err() {
            eprintln!("[live] could not grab the cursor; mouse look may not work");
        }
        self.window.set_cursor_visible(false);
        self.captured = true;
        println!("[live] mouse captured");
    }

    fn release_cursor(&mut self) {
        let _ = self.window.set_cursor_grab(CursorGrabMode::None);
        self.window.set_cursor_visible(true);
        self.captured = false;
        self.mouse_fire = false;
        self.keys.clear();
    }

    fn queue_action(&self, action: ImmediateAction) {
        println!("[live] queued action: {action:?}");
        self.live.lock().input.queue(action);
    }

    fn toggle_swap(&self) {
        let mut view = self.live.lock();
        let next = view
            .world
            .local()
            .map(|p| if p.active_slot == 0 { 1 } else { 0 })
            .unwrap_or(1);
        view.input.queue(ImmediateAction::SwapWeapon(next));
    }

    fn try_respawn(&self) {
        self.live.lock().input.queue(ImmediateAction::Respawn);
    }

    fn submit_chat(&mut self) {
        let text = self.chat_text.trim().to_string();
        self.chat_text.clear();
        self.chat_active = false;
        if !text.is_empty() {
            self.queue_action(ImmediateAction::Chat(text));
        }
    }

    fn sync_input(&self) {
        let (joined, alive) = {
            let view = self.live.lock();
            (view.joined, view.alive)
        };
        let active = self.captured && !self.chat_active && joined && alive;
        let mut keys = 0u8;
        if active {
            if self.keys.contains(&KeyCode::KeyW) {
                keys |= KEY_FORWARD;
            }
            if self.keys.contains(&KeyCode::KeyS) {
                keys |= KEY_BACK;
            }
            if self.keys.contains(&KeyCode::KeyA) {
                keys |= KEY_LEFT;
            }
            if self.keys.contains(&KeyCode::KeyD) {
                keys |= KEY_RIGHT;
            }
            if self.keys.contains(&KeyCode::Space) {
                keys |= KEY_JUMP;
            }
            if self.keys.contains(&KeyCode::KeyV) && !self.topdown {
                keys |= KEY_SCOPE;
            }
        }
        let fire = active && (self.mouse_fire || self.keys.contains(&KeyCode::KeyJ));
        let mut view = self.live.lock();
        view.input.set_held(keys, fire);
        view.input.set_view(self.yaw as f64, self.pitch as f64);
    }

    /// Advance local prediction by the real frame time on the render thread.
    /// The camera then moves every rendered frame instead of waiting for a
    /// fixed network-task timer (which caused uneven steps and corrections).
    fn step_prediction(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let mut view = self.live.lock();
        if view.predictor.collision.is_none() {
            if let Some(collision) = &self.collision {
                view.predictor.collision = Some(collision.clone());
            }
        }
        if !view.joined || !view.alive || !view.predictor.initialized {
            return;
        }
        let keys = view.input.keys();
        let yaw = view.input.yaw as f32;
        view.predictor.step_realtime(dt, yaw, keys);
    }

    fn update(&mut self, dt: f32) {
        self.time += dt;
        self.frame_dt = dt;
        self.shot_kick = (self.shot_kick - dt * 9.0).max(0.0);
        self.sync_input();
        self.step_prediction(dt);
        if dt > 0.0 {
            self.fps_elapsed += dt;
            self.fps_frames += 1;
            if self.fps_elapsed >= 0.25 {
                self.fps = self.fps_frames as f32 / self.fps_elapsed;
                self.fps_elapsed = 0.0;
                self.fps_frames = 0;
            }
        }
        self.log_timer += dt;
        self.log_max_dt = self.log_max_dt.max(dt);
        if self.log_timer >= 2.0 {
            self.log_timer = 0.0;
            let max_dt = std::mem::take(&mut self.log_max_dt);
            let view = self.live.lock();
            if view.joined {
                println!(
                    "[live] fps={:.0} frame_ms={:.2} max_frame_ms={:.2} predErr={:.3} snaps={}",
                    self.fps,
                    self.frame_dt * 1000.0,
                    max_dt * 1000.0,
                    view.stats.last_prediction_error,
                    view.stats.prediction_snaps
                );
            }
        }
    }

    fn ensure_scene(&mut self) {
        let (map_dir, map_error) = {
            let view = self.live.lock();
            (view.map_dir.clone(), view.map_error.clone())
        };
        if self.scene_loaded || map_error.is_some() {
            return;
        }
        let Some(dir) = map_dir else {
            return;
        };
        if self.failed_map_dir.as_ref() == Some(&dir) {
            return;
        }
        match SceneData::load(&dir) {
            Ok(scene) => {
                println!("[live] loaded {}", scene.summary());
                self.scene_name = scene.name.clone();
                self.scene_spawn = scene.camera_start;
                self.map_center = scene.center;
                self.map_width = scene.width;
                self.map_depth = scene.depth;
                self.map_footprint = scene.footprint.clone();
                self.map_spawns = scene.spawns.clone();
                self.collision = Some(Arc::new(scene.collision.clone()));
                self.core.set_scene(&scene);
                self.loaded_map_dir = Some(dir);
                self.scene_loaded = true;
                self.map_load_error = None;
                let title = format!("Shell Shockers Rust - {}", scene.name);
                if title != self.windowed_title {
                    self.window.set_title(&title);
                    self.windowed_title = title;
                }
                let mut view = self.live.lock();
                if view.status == "Loading map..." {
                    view.status = "Playing".to_string();
                }
            }
            Err(err) => {
                self.map_load_error = Some(format!("{err:#}"));
                self.failed_map_dir = Some(dir);
            }
        }
    }

    fn build_dynamic(
        &self,
        snap: &Snapshot,
        camera: &Camera,
        vertices: &mut Vec<MeshVertex>,
        indices: &mut Vec<u32>,
    ) {
        let scoped = !self.topdown
            && self.keys.contains(&KeyCode::KeyV)
            && snap.joined
            && snap.alive
            && self.captured
            && !self.chat_active;
        if snap.joined && snap.alive && self.scene_loaded && !scoped && !self.topdown {
            let firing = self.mouse_fire || self.keys.contains(&KeyCode::KeyJ);
            let moving = self.keys.iter().any(|code| {
                matches!(
                    code,
                    KeyCode::KeyW | KeyCode::KeyA | KeyCode::KeyS | KeyCode::KeyD
                )
            });
            let recoil = if firing {
                0.022 + (self.time * 42.0).sin().abs() * 0.010
            } else {
                0.0
            } + self.shot_kick * 0.045;
            let muzzle = self.time < self.muzzle_flash_until;
            let (bob_x, bob_y) = if moving {
                let t = self.time * 10.0;
                (t.sin() * 0.012, (t * 2.0).sin().abs() * 0.010)
            } else {
                (
                    (self.time * 2.0).sin() * 0.003,
                    (self.time * 2.0).cos() * 0.003,
                )
            };
            let gun_model = snap
                .world
                .local()
                .map(|player| GunModel::from_player(player.class_idx, player.active_slot))
                .unwrap_or(GunModel::EggK47);
            guns::append_viewmodel(
                vertices,
                indices,
                camera,
                gun_model,
                recoil,
                bob_x,
                bob_y,
                muzzle,
            );
        }
        for (id, player) in &snap.world.players {
            let is_me = Some(*id) == snap.my_id;
            if !player.alive || !player.playing {
                continue;
            }
            // In first person the local egg is the camera; in top-down mode
            // it is drawn as a visible character at the predicted position.
            if is_me && (!self.topdown || !snap.predicted_ready) {
                continue;
            }
            let center = if is_me {
                snap.predicted
            } else {
                net_vec(player.pos)
            };
            let yaw = if is_me { self.yaw } else { player.yaw };
            let scale_factor = (player.scale as f32 / 100.0).clamp(0.5, 2.0);
            // Player Y is the egg centre; bottom rests on the cell below.
            let body_scale = Vec3::new(0.42, 0.48, 0.42) * scale_factor;
            append_template(
                vertices,
                indices,
                &self.sphere,
                Mat4::from_scale_rotation_translation(body_scale, Quat::IDENTITY, center),
                team_color(player.team, player.id),
            );
            let forward = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
            let beak_xform = Mat4::from_translation(center + forward * 0.36 + Vec3::new(0.0, -0.05, 0.0))
                * Mat4::from_rotation_y(yaw)
                * Mat4::from_scale(Vec3::new(0.14, 0.10, 0.24));
            append_template(
                vertices,
                indices,
                &self.cube,
                beak_xform,
                [1.0, 0.42, 0.04, 1.0],
            );
            // Detailed held gun for this player's loadout and active slot.
            let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
            let gun_origin =
                center + forward * 0.40 + right * 0.38 + Vec3::new(0.0, 0.14, 0.0);
            let gun_model = GunModel::from_player(player.class_idx, player.active_slot);
            guns::append_gun_model(
                vertices,
                indices,
                gun_model,
                gun_origin,
                right,
                Vec3::Y,
                forward,
                0.60 * scale_factor,
            );
            if is_me && self.topdown {
                // Bright base marker and forward aim dots for the local egg.
                let base_y = center.y - 0.47;
                append_template(
                    vertices,
                    indices,
                    &self.cube,
                    Mat4::from_translation(Vec3::new(center.x, base_y, center.z))
                        * Mat4::from_scale(Vec3::new(0.92, 0.035, 0.92)),
                    [1.0, 0.84, 0.18, 1.0],
                );
                for step in 1..=5 {
                    let pos = center
                        + forward * (0.75 + step as f32 * 0.6)
                        + Vec3::new(0.0, 0.03 - 0.48, 0.0);
                    append_template(
                        vertices,
                        indices,
                        &self.cube,
                        Mat4::from_translation(pos)
                            * Mat4::from_rotation_y(yaw)
                            * Mat4::from_scale(Vec3::new(0.12, 0.025, 0.30)),
                        [1.0, 0.86, 0.24, 1.0],
                    );
                }
            }
        }

        for (id, item) in &snap.world.items {
            let base = net_vec(item.pos);
            let bob = (self.time * 2.2 + (*id as f32) * 0.7).sin() * 0.05;
            let xform = Mat4::from_translation(base + Vec3::new(0.0, 0.25 + bob, 0.0))
                * Mat4::from_rotation_y(self.time * 1.6 + (*id as f32) * 0.9)
                * Mat4::from_rotation_x(0.6)
                * Mat4::from_scale(Vec3::splat(0.24));
            append_template(
                vertices,
                indices,
                &self.cube,
                xform,
                item_color(item.kind),
            );
        }

        for shot in &snap.world.shots {
            let age = shot.born.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
            if age > 0.12 {
                continue;
            }
            let origin = net_vec(shot.origin);
            let dir = net_vec(shot.dir).normalize_or(Vec3::NEG_Z);
            append_beam(
                vertices,
                indices,
                &self.cube,
                origin + dir * 1.4,
                origin + dir * 30.0,
                0.006,
                [1.0, 0.72, 0.20, 1.0],
            );
        }

        for explosion in &snap.world.explosions {
            let age = explosion
                .born
                .map(|t| t.elapsed().as_secs_f32())
                .unwrap_or(9.0);
            if age > 0.45 {
                continue;
            }
            let grow = (age / 0.45).clamp(0.0, 1.0);
            let radius = (0.35 + grow * explosion.radius.max(1.0) * 0.55).min(1.6);
            let xform = Mat4::from_scale_rotation_translation(
                Vec3::splat(radius),
                Quat::IDENTITY,
                net_vec(explosion.pos),
            );
            append_template(
                vertices,
                indices,
                &self.sphere,
                xform,
                [1.0, 0.45 + 0.3 * (1.0 - grow), 0.08, 1.0],
            );
        }

        if let Some(spatula) = &snap.world.spatula {
            if spatula.controlled_by == 0 {
                let pos = net_vec(spatula.pos);
                if pos.length_squared() > 0.01 {
                    let bob = (self.time * 2.0).sin() * 0.08;
                    let xform = Mat4::from_translation(pos + Vec3::new(0.0, 0.3 + bob, 0.0))
                        * Mat4::from_rotation_y(self.time * 1.5)
                        * Mat4::from_scale(Vec3::new(0.16, 0.55, 0.16));
                    append_template(
                        vertices,
                        indices,
                        &self.cube,
                        xform,
                        [1.0, 0.82, 0.12, 1.0],
                    );
                }
            }
        }
    }

    fn build_world_map(
        &self,
        overlay: &mut OverlayBuilder,
        snap: &Snapshot,
        width: f32,
        height: f32,
        u: f32,
        cx: f32,
        cy: f32,
    ) {
        if !self.show_map || !self.scene_loaded || self.map_width == 0 || self.map_depth == 0 {
            return;
        }
        let Some(collision) = self.collision.as_deref() else {
            return;
        };
        let fs = (2.0 * u).max(1.0);
        let panel_w = width * 0.86;
        let panel_h = height * 0.92;
        let px = cx - panel_w * 0.5;
        let py = cy - panel_h * 0.5;
        overlay.rect(px, py, panel_w, panel_h, [0.012, 0.018, 0.03, 0.97]);
        overlay.outline(px, py, panel_w, panel_h, 2.0 * u, [0.28, 0.72, 0.95, 0.9]);
        let layer = if snap.predicted_ready && snap.alive {
            CollisionGrid::body_layer(snap.predicted.y)
        } else if let Some(local) = snap.world.local() {
            CollisionGrid::body_layer(local.pos.y)
        } else {
            0
        };
        let header = 32.0 * u;
        let footer = 24.0 * u;
        let title = format!(
            "WHOLE MAP - {}  (N TO CLOSE)",
            self.scene_name.to_ascii_uppercase()
        );
        overlay.text(
            &title,
            px + 14.0 * u,
            py + 10.0 * u,
            fs * 1.05,
            [1.0, 0.86, 0.25, 1.0],
        );
        overlay.text_right(
            &format!("WALLS AT LAYER Y{layer}"),
            px + panel_w - 14.0 * u,
            py + 12.0 * u,
            fs * 0.82,
            [0.82, 0.86, 0.9, 0.9],
        );
        let avail_w = panel_w - 28.0 * u;
        let avail_h = panel_h - header - footer;
        let mw_cells = self.map_width as f32;
        let md_cells = self.map_depth as f32;
        let scale = (avail_w / mw_cells).min(avail_h / md_cells);
        let map_w = mw_cells * scale;
        let map_h = md_cells * scale;
        let mx = px + 14.0 * u + (avail_w - map_w) * 0.5;
        let my = py + header + (avail_h - map_h) * 0.5;
        overlay.rect(mx, my, map_w, map_h, [0.02, 0.028, 0.04, 1.0]);
        let floor_a = [0.10, 0.19, 0.15, 1.0];
        let floor_b = [0.12, 0.22, 0.17, 1.0];
        let wall_color = [0.62, 0.69, 0.76, 1.0];
        let cell_px = scale + 0.35;
        for z in 0..self.map_depth {
            for x in 0..self.map_width {
                let idx = z as usize * self.map_width as usize + x as usize;
                let floor = self.map_footprint.get(idx).copied().unwrap_or(false);
                let wall = collision.is_solid_cell(x as i32, layer, z as i32);
                if !floor && !wall {
                    continue;
                }
                let color = if wall {
                    wall_color
                } else if (x + z) % 2 == 0 {
                    floor_a
                } else {
                    floor_b
                };
                overlay.rect(
                    mx + x as f32 * scale,
                    my + z as f32 * scale,
                    cell_px,
                    cell_px,
                    color,
                );
            }
        }
        overlay.outline(mx, my, map_w, map_h, 1.5 * u, [0.35, 0.45, 0.55, 0.9]);
        for (_, item) in &snap.world.items {
            let p = net_vec(item.pos);
            if p.x < 0.0 || p.z < 0.0 || p.x > mw_cells || p.z > md_cells {
                continue;
            }
            let sx = mx + p.x / mw_cells * map_w;
            let sy = my + p.z / md_cells * map_h;
            let s = (scale * 0.20).clamp(1.5 * u, 3.0 * u);
            let mut color = item_color(item.kind);
            color[3] = 1.0;
            overlay.rect(sx - s, sy - s, s * 2.0, s * 2.0, color);
        }
        if let Some(spatula) = &snap.world.spatula {
            if spatula.controlled_by == 0 {
                let p = net_vec(spatula.pos);
                if p.x >= 0.0
                    && p.z >= 0.0
                    && p.x <= mw_cells
                    && p.z <= md_cells
                    && p.length_squared() > 0.01
                {
                    let sx = mx + p.x / mw_cells * map_w;
                    let sy = my + p.z / md_cells * map_h;
                    let s = (scale * 0.35).clamp(2.5 * u, 5.0 * u);
                    overlay.rect(sx - s, sy - s, s * 2.0, s * 2.0, [1.0, 0.35, 0.9, 1.0]);
                    overlay.outline(
                        sx - s,
                        sy - s,
                        s * 2.0,
                        s * 2.0,
                        u,
                        [1.0, 1.0, 1.0, 1.0],
                    );
                }
            }
        }
        for (id, player) in &snap.world.players {
            let is_me = Some(*id) == snap.my_id;
            if !player.alive || !player.playing || (is_me && !snap.predicted_ready) {
                continue;
            }
            let p = if is_me {
                snap.predicted
            } else {
                net_vec(player.pos)
            };
            if p.x < 0.0 || p.z < 0.0 || p.x > mw_cells || p.z > md_cells {
                continue;
            }
            let sx = mx + p.x / mw_cells * map_w;
            let sy = my + p.z / md_cells * map_h;
            let yaw = if is_me { self.yaw } else { player.yaw };
            let (fx, fz) = (-yaw.sin(), -yaw.cos());
            let r = (scale * 0.42).clamp(3.0 * u, 6.0 * u);
            let color = if is_me {
                [0.25, 0.72, 1.0, 1.0]
            } else {
                team_color(player.team, player.id)
            };
            overlay.line(
                sx,
                sy,
                sx + fx * r * 3.0,
                sy + fz * r * 3.0,
                (1.8 * u).max(1.0),
                color,
            );
            overlay.rect(sx - r, sy - r, r * 2.0, r * 2.0, color);
            if is_me {
                overlay.outline(
                    sx - r - 1.5 * u,
                    sy - r - 1.5 * u,
                    r * 2.0 + 3.0 * u,
                    r * 2.0 + 3.0 * u,
                    1.5 * u,
                    [1.0, 1.0, 1.0, 1.0],
                );
            }
        }
        overlay.text(
            "GREEN = FLOOR   GREY = WALL   BLUE = YOU/TEAM   RED = ENEMY   YELLOW = ITEM   MAGENTA = SPATULA",
            px + 14.0 * u,
            py + panel_h - 17.0 * u,
            fs * 0.68,
            [0.82, 0.86, 0.9, 0.8],
        );
    }

    fn build_hud(
        &self,
        overlay: &mut OverlayBuilder,
        snap: &Snapshot,
        camera: &Camera,
        aspect: f32,
        width: f32,
        height: f32,
    ) {
        let u = (width / 1280.0).min(height / 720.0).max(0.5);
        let fs = (2.0 * u).max(1.0);
        let white = [1.0, 1.0, 1.0, 1.0];
        let dim = [0.82, 0.86, 0.9, 0.85];
        let yellow = [1.0, 0.82, 0.16, 1.0];
        let dark = [0.01, 0.02, 0.04, 0.78];
        let cx = width * 0.5;
        let cy = height * 0.5;
        let local = snap.world.local();
        let scoreboard_open =
            self.keys.contains(&KeyCode::Tab) && snap.joined && !self.chat_active;
        let scoped = !self.topdown
            && self.keys.contains(&KeyCode::KeyV)
            && snap.joined
            && snap.alive
            && self.captured
            && !self.chat_active;

        // Red damage flash when HP or shield drops.
        let damage_flash = ((self.damage_flash_until - self.time) / 0.35).clamp(0.0, 1.0);
        if damage_flash > 0.0 {
            overlay.rect(
                0.0,
                0.0,
                width,
                height,
                [1.0, 0.08, 0.04, 0.30 * damage_flash],
            );
        }

        // Scope mask and reticle while holding V.
        if scoped {
            let lens_h = height * 0.80;
            let lens_w = (lens_h * 1.25).min(width * 0.94);
            let lx = cx - lens_w * 0.5;
            let ly = cy - lens_h * 0.5;
            let rx = lx + lens_w;
            let by = ly + lens_h;
            let mask = [0.012, 0.016, 0.02, 0.97];
            overlay.rect(0.0, 0.0, lx, height, mask);
            overlay.rect(rx, 0.0, width - rx, height, mask);
            overlay.rect(lx, 0.0, lens_w, ly, mask);
            overlay.rect(lx, by, lens_w, height - by, mask);
            overlay.outline(lx, ly, lens_w, lens_h, 2.0 * u, [0.04, 0.05, 0.06, 1.0]);
            let line = [0.02, 0.03, 0.025, 0.92];
            let gap = 20.0 * u;
            let th = 1.5 * u;
            overlay.rect(lx, cy - th * 0.5, cx - gap - lx, th, line);
            overlay.rect(cx + gap, cy - th * 0.5, rx - cx - gap, th, line);
            overlay.rect(cx - th * 0.5, ly, th, cy - gap - ly, line);
            overlay.rect(cx - th * 0.5, cy + gap, th, by - cy - gap, line);
            // Range ticks on the lower vertical line.
            for step in 1..=4 {
                let ty = cy + gap + step as f32 * 26.0 * u;
                if ty < by - 10.0 * u {
                    let tw = (10.0 - step as f32 * 1.5) * u;
                    overlay.rect(cx - tw, ty, tw * 2.0, 1.5 * u, line);
                }
            }
            let dot = [1.0, 0.2, 0.12, 0.95];
            overlay.rect(cx - 2.0 * u, cy - 2.0 * u, 4.0 * u, 4.0 * u, dot);
        }

        // Name tags for remote players.
        if self.scene_loaded {
            let vp = camera.view_proj(aspect);
            for (id, player) in &snap.world.players {
                let is_me = Some(*id) == snap.my_id;
                if !player.alive || !player.playing {
                    continue;
                }
                if is_me && (!self.topdown || !snap.predicted_ready) {
                    continue;
                }
                let head = if is_me {
                    snap.predicted + Vec3::new(0.0, 0.72, 0.0)
                } else {
                    net_vec(player.pos) + Vec3::new(0.0, 0.78, 0.0)
                };
                let clip = vp * Vec4::new(head.x, head.y, head.z, 1.0);
                if clip.w <= 0.1 {
                    continue;
                }
                let nx = clip.x / clip.w;
                let ny = clip.y / clip.w;
                let nz = clip.z / clip.w;
                if nz < 0.0 || nx.abs() > 1.15 || ny.abs() > 1.15 {
                    continue;
                }
                let dist = (head - camera.pos).length();
                if dist > 55.0 {
                    continue;
                }
                let sx = (nx * 0.5 + 0.5) * width;
                let sy = (1.0 - (ny * 0.5 + 0.5)) * height;
                let mut color = if is_me {
                    [1.0, 0.86, 0.24, 1.0]
                } else {
                    team_color(player.team, player.id)
                };
                color[3] = 1.0;
                let label = if is_me {
                    "YOU".to_string()
                } else {
                    player.display_name()
                };
                overlay.text_centered(&label, sx, sy - 7.0 * fs, fs * 0.85, color);
            }
        }

        // Crosshair.
        if snap.joined && snap.alive && self.scene_loaded && !self.chat_active && !scoped {
            let gap = 5.0 * u;
            let len = 8.0 * u;
            let th = 2.0 * u;
            let shadow = [0.0, 0.0, 0.0, 0.65];
            for (dx, dy) in [(-1.0f32, 0.0f32), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                let x = if dx < 0.0 {
                    cx - gap - len
                } else if dx > 0.0 {
                    cx + gap
                } else {
                    cx - th * 0.5
                };
                let y = if dy < 0.0 {
                    cy - gap - len
                } else if dy > 0.0 {
                    cy + gap
                } else {
                    cy - th * 0.5
                };
                let w = if dx != 0.0 { len } else { th };
                let h = if dy != 0.0 { len } else { th };
                overlay.rect(x - 1.0, y - 1.0, w + 2.0, h + 2.0, shadow);
                overlay.rect(x, y, w, h, white);
            }
            overlay.rect(cx - 1.5 * u, cy - 1.5 * u, 3.0 * u, 3.0 * u, shadow);
            overlay.rect(cx - 1.0 * u, cy - 1.0 * u, 2.0 * u, 2.0 * u, white);
        }

        // Top bar: map/mode, team scores, ping/FPS.
        if snap.joined {
            let mode = snap
                .world
                .game_mode()
                .map(game_mode_name)
                .unwrap_or("GAME")
                .to_ascii_uppercase();
            let map_name = if self.scene_name.is_empty() {
                "LOADING MAP".to_string()
            } else {
                self.scene_name.to_ascii_uppercase()
            };
            overlay.text(
                &format!("{mode}  |  {map_name}"),
                20.0 * u,
                16.0 * u,
                fs,
                white,
            );
            let view_tag = if self.topdown {
                "TOP-DOWN [M]  |  MAP [N]"
            } else {
                "MAP [N]"
            };
            overlay.text(
                view_tag,
                20.0 * u,
                34.0 * u,
                fs * 0.72,
                dim,
            );
            let score = format!(
                "BLUE {}    RED {}",
                snap.world.team1, snap.world.team2
            );
            let score_w = OverlayBuilder::text_width(&score, fs * 1.35);
            overlay.text_centered(&score, cx, 12.0 * u, fs * 1.35, yellow);
            // Team-colored halves of the score.
            let left = cx - score_w * 0.5;
            overlay.rect(left, 12.0 * u + 7.0 * fs * 1.35 + 5.0 * u, score_w * 0.5 - 6.0 * u, 3.0 * u, team_color(1, 0));
            overlay.rect(left + score_w * 0.5 + 6.0 * u, 12.0 * u + 7.0 * fs * 1.35 + 5.0 * u, score_w * 0.5 - 6.0 * u, 3.0 * u, team_color(2, 0));
            let ping = snap
                .stats
                .last_rtt_ms
                .map(|ms| format!("{ms} MS"))
                .unwrap_or_else(|| "-- MS".to_string());
            overlay.text_right(
                &format!("PING {ping}   FPS {:.0}", self.fps),
                width - 20.0 * u,
                16.0 * u,
                fs,
                dim,
            );
        }

        // Kill/event feed on the right (hidden while the scoreboard is open).
        let feed: Vec<_> = if scoreboard_open {
            Vec::new()
        } else {
            snap.world.feed.iter().rev().take(6).collect()
        };
        for (index, entry) in feed.iter().enumerate() {
            let color = match entry.kind.as_str() {
                "die" | "explode" => [1.0, 0.38, 0.32, 0.95],
                "respawn" => [0.45, 1.0, 0.55, 0.95],
                "item" | "collect" => [1.0, 0.82, 0.3, 0.95],
                _ => [0.9, 0.92, 0.96, 0.9],
            };
            let text: String = entry.text.chars().take(52).collect();
            overlay.text_right(
                &text.to_ascii_uppercase(),
                width - 20.0 * u,
                120.0 * u + index as f32 * 16.0 * u,
                fs * 0.85,
                color,
            );
        }

        // Bottom HUD: health bar, ammo, weapon.
        if let Some(player) = local {
            let bar_w = 230.0 * u;
            let bar_h = 22.0 * u;
            let bar_x = 24.0 * u;
            let bar_y = height - 60.0 * u;
            overlay.rect(bar_x - 3.0 * u, bar_y - 3.0 * u, bar_w + 6.0 * u, bar_h + 6.0 * u, dark);
            overlay.rect(bar_x, bar_y, bar_w, bar_h, [0.08, 0.10, 0.13, 0.92]);
            let hp = (player.hp as f32 / 100.0).clamp(0.0, 1.0);
            let hp_color = if player.hp < 30 {
                [1.0, 0.20, 0.16, 1.0]
            } else {
                [0.20, 0.88, 0.35, 1.0]
            };
            overlay.rect(bar_x + 2.0 * u, bar_y + 2.0 * u, (bar_w - 4.0 * u) * hp, bar_h - 4.0 * u, hp_color);
            overlay.text(
                &format!("HP {}  SHIELD {}", player.hp, player.shield),
                bar_x + 8.0 * u,
                bar_y + 5.0 * u,
                fs,
                white,
            );

            let ammo = player.active_ammo();
            let ammo_text = format!("{} / {}", ammo.rounds, ammo.store);
            overlay.text_right(&ammo_text, width - 24.0 * u, height - 74.0 * u, fs * 1.9, yellow);
            if self.time < self.reload_until {
                overlay.text_right(
                    "RELOADING...",
                    width - 24.0 * u,
                    height - 94.0 * u,
                    fs * 0.95,
                    [1.0, 0.72, 0.25, 0.95],
                );
            }
            let weapon_line = format!(
                "{}  |  GRENADES {}  |  SLOT {}",
                player.active_weapon_name().to_ascii_uppercase(),
                player.grenades,
                player.active_slot + 1
            );
            overlay.text_right(&weapon_line, width - 24.0 * u, height - 38.0 * u, fs * 0.9, dim);

            if self.captured && !self.chat_active {
                overlay.text_centered(
                    "WASD MOVE  SPACE JUMP  LMB/J FIRE  R RELOAD  E SWAP  Q GRENADE  F MELEE  V SCOPE  M VIEW  N MAP  TAB SCORES  ENTER CHAT  P FOCUS",
                    cx,
                    height - 20.0 * u,
                    fs * 0.72,
                    [0.86, 0.90, 0.94, 0.65],
                );
            }
        }

        // Scoreboard on Tab.
        if scoreboard_open {
            let mut rows: Vec<&Player> = snap.world.players.values().collect();
            rows.sort_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then_with(|| b.kills.cmp(&a.kills))
                    .then_with(|| a.name.cmp(&b.name))
            });
            let panel_w = 680.0 * u;
            let row_h = 20.0 * u;
            let panel_h = (rows.len().min(16) as f32 + 2.4) * row_h + 24.0 * u;
            let px = cx - panel_w * 0.5;
            let py = 110.0 * u;
            overlay.rect(px, py, panel_w, panel_h, [0.01, 0.02, 0.04, 0.9]);
            overlay.outline(px, py, panel_w, panel_h, 2.0 * u, [0.25, 0.65, 0.85, 0.8]);
            overlay.text(
                &format!("SCOREBOARD - {}", snap.world.players.len()),
                px + 14.0 * u,
                py + 10.0 * u,
                fs * 1.1,
                yellow,
            );
            let col_kills = px + panel_w - 190.0 * u;
            let col_deaths = px + panel_w - 112.0 * u;
            let col_score = px + panel_w - 16.0 * u;
            let header_scale = fs * 0.82;
            overlay.text_right("KILLS", col_kills, py + 13.0 * u, header_scale, dim);
            overlay.text_right("DEATHS", col_deaths, py + 13.0 * u, header_scale, dim);
            overlay.text_right("SCORE", col_score, py + 13.0 * u, header_scale, dim);
            for (index, player) in rows.iter().take(16).enumerate() {
                let y = py + 38.0 * u + index as f32 * row_h;
                let is_me = Some(player.id) == snap.my_id;
                if is_me {
                    overlay.rect(
                        px + 6.0 * u,
                        y - 2.0 * u,
                        panel_w - 12.0 * u,
                        row_h,
                        [0.9, 0.75, 0.15, 0.18],
                    );
                }
                let color = if player.alive {
                    white
                } else {
                    [0.7, 0.72, 0.75, 0.85]
                };
                let name: String = player.display_name().chars().take(22).collect();
                let swatch = team_color(player.team, player.id);
                overlay.rect(
                    px + 14.0 * u,
                    y + 3.0 * u,
                    6.0 * u,
                    10.0 * u,
                    [swatch[0], swatch[1], swatch[2], 1.0],
                );
                overlay.text(
                    &name.to_ascii_uppercase(),
                    px + 28.0 * u,
                    y,
                    fs * 0.9,
                    color,
                );
                overlay.text_right(&player.kills.to_string(), col_kills, y, fs * 0.9, color);
                overlay.text_right(&player.deaths.to_string(), col_deaths, y, fs * 0.9, color);
                overlay.text_right(&player.score.to_string(), col_score, y, fs * 0.9, color);
            }
        }

        // Chat input box.
        if self.chat_active {
            let box_w = 560.0 * u;
            let box_h = 34.0 * u;
            let bx = cx - box_w * 0.5;
            let by = height - 108.0 * u;
            overlay.rect(bx, by, box_w, box_h, dark);
            overlay.outline(bx, by, box_w, box_h, 2.0 * u, [0.3, 0.7, 0.9, 0.9]);
            let text = format!("SAY: {}_", self.chat_text);
            overlay.text(&text, bx + 10.0 * u, by + 9.0 * u, fs, white);
        }

        if self.show_map {
            self.build_world_map(overlay, snap, width, height, u, cx, cy);
        }

        // Death / disconnect / loading / click-to-play panels.
        if !snap.joined && !snap.finished {
            overlay.text_centered(
                &snap.status.to_ascii_uppercase(),
                cx,
                cy - 20.0 * u,
                fs * 2.0,
                white,
            );
            overlay.text_centered(
                "ESC OR CLOSE WINDOW TO QUIT",
                cx,
                cy + 26.0 * u,
                fs,
                dim,
            );
        } else if let Some(err) = snap
            .map_error
            .as_ref()
            .or(self.map_load_error.as_ref())
            .filter(|_| !self.scene_loaded)
        {
            overlay.rect(cx - 420.0 * u, cy - 90.0 * u, 840.0 * u, 180.0 * u, dark);
            overlay.text_centered("MAP LOAD FAILED", cx, cy - 55.0 * u, fs * 1.8, [1.0, 0.35, 0.28, 1.0]);
            for (i, line) in wrap_text(&format!("{err:#}"), 74).into_iter().take(4).enumerate() {
                overlay.text_centered(&line, cx, cy - 18.0 * u + i as f32 * 18.0 * u, fs * 0.9, white);
            }
        } else if snap.joined && !self.scene_loaded && !snap.finished {
            overlay.text_centered("LOADING MAP...", cx, cy - 20.0 * u, fs * 2.0, white);
            if let Some(idx) = snap.world.map_idx() {
                overlay.text_centered(
                    &format!("MAP {}", idx + 1),
                    cx,
                    cy + 26.0 * u,
                    fs,
                    dim,
                );
            }
        } else if snap.finished {
            overlay.rect(cx - 360.0 * u, cy - 100.0 * u, 720.0 * u, 200.0 * u, dark);
            overlay.text_centered("DISCONNECTED", cx, cy - 62.0 * u, fs * 2.2, [1.0, 0.4, 0.32, 1.0]);
            let reason = snap
                .error
                .clone()
                .unwrap_or_else(|| snap.status.clone());
            for (i, line) in wrap_text(&reason.to_ascii_uppercase(), 64).into_iter().take(3).enumerate() {
                overlay.text_centered(&line, cx, cy - 10.0 * u + i as f32 * 18.0 * u, fs * 0.9, white);
            }
            overlay.text_centered("CLOSE WINDOW OR PRESS ESC", cx, cy + 62.0 * u, fs, dim);
        } else if !self.captured && !self.chat_active && !snap.finished && !scoreboard_open {
            let panel_w = 660.0 * u;
            let panel_h = 150.0 * u;
            overlay.rect(cx - panel_w * 0.5, cy - panel_h * 0.5, panel_w, panel_h, dark);
            overlay.outline(
                cx - panel_w * 0.5,
                cy - panel_h * 0.5,
                panel_w,
                panel_h,
                2.0 * u,
                [0.25, 0.65, 0.85, 0.8],
            );
            let heading = if snap.joined {
                "UNFOCUSED - CURSOR FREE"
            } else {
                "CLICK TO PLAY"
            };
            overlay.text_centered(heading, cx, cy - 52.0 * u, fs * 2.1, white);
            overlay.text_centered(
                "GAME STAYS CONNECTED. CLICK THE WINDOW OR PRESS P TO RESUME.",
                cx,
                cy - 12.0 * u,
                fs * 0.85,
                [1.0, 0.84, 0.3, 0.95],
            );
            overlay.text_centered(
                "WASD MOVE  SPACE JUMP  LMB/J FIRE  V SCOPE  M VIEW  N MAP  TAB SCORES  ENTER CHAT",
                cx,
                cy + 16.0 * u,
                fs * 0.85,
                dim,
            );
            overlay.text_centered(
                "P OR CLICK = FOCUS   ESC = RELEASE   ESC AGAIN OR CLOSE WINDOW = QUIT",
                cx,
                cy + 38.0 * u,
                fs * 0.75,
                dim,
            );
            if snap.joined && !snap.alive && self.scene_loaded {
                overlay.text_centered(
                    "YOU ARE DEAD - CLICK TO CAPTURE, THEN SPACE OR CLICK TO RESPAWN",
                    cx,
                    cy + 48.0 * u,
                    fs * 0.85,
                    [1.0, 0.45, 0.35, 1.0],
                );
            }
        } else if snap.joined && !snap.alive && self.scene_loaded && !snap.finished && !scoreboard_open {
            overlay.text_centered("YOU DIED", cx, cy - 46.0 * u, fs * 2.6, [1.0, 0.25, 0.2, 1.0]);
            overlay.text_centered(
                "PRESS SPACE OR CLICK TO RESPAWN",
                cx,
                cy + 6.0 * u,
                fs * 1.2,
                white,
            );
        }
    }

    fn draw(&mut self) {
        self.ensure_scene();
        let mut snap = Snapshot::take(&self.live);

        // Muzzle flash, recoil kick and damage flash from snapshot changes.
        if snap.joined && snap.alive {
            if snap.world.local_shots_seen > self.last_shots_seen {
                self.muzzle_flash_until = self.time + 0.065;
                self.shot_kick = 1.0;
            }
            self.last_shots_seen = snap.world.local_shots_seen;
            if let Some(local) = snap.world.local() {
                if self.last_vitals_ready
                    && (local.hp < self.last_hp || local.shield < self.last_shield)
                {
                    self.damage_flash_until = self.time + 0.35;
                }
                self.last_hp = local.hp;
                self.last_shield = local.shield;
                self.last_vitals_ready = true;
            }
        } else {
            self.last_shots_seen = snap.world.local_shots_seen;
            self.last_vitals_ready = false;
        }

        // Smooth remote player positions between server sync updates.
        let dt = self.frame_dt.clamp(0.0005, 0.1);
        let alpha = 1.0 - (-14.0 * dt).exp();
        self.remote_pos.retain(|id, _| {
            snap.world
                .players
                .get(id)
                .is_some_and(|p| p.alive && p.playing)
        });
        for (id, player) in snap.world.players.iter_mut() {
            if Some(*id) == snap.my_id || !player.alive || !player.playing {
                continue;
            }
            let target = net_vec(player.pos);
            let entry = self.remote_pos.entry(*id).or_insert(target);
            let diff = target - *entry;
            if diff.length() > 5.0 {
                *entry = target;
            } else {
                *entry += diff * alpha;
            }
            player.pos = NetVec3 {
                x: entry.x,
                y: entry.y,
                z: entry.z,
            };
        }

        if !self.view_initialized
            && self.scene_loaded
            && snap.joined
            && snap.alive
            && snap.predicted_ready
        {
            let p = snap.predicted;
            let spawn_yaw = self
                .map_spawns
                .iter()
                .filter(|(pos, _)| pos.distance(p) < 0.8)
                .map(|(_, yaw)| *yaw)
                .next();
            if let Some(yaw) = spawn_yaw {
                self.yaw = yaw;
            } else {
                let dx = self.map_center.x - p.x;
                let dz = self.map_center.z - p.z;
                if dx * dx + dz * dz > 0.01 {
                    self.yaw = (-dx).atan2(-dz);
                } else if let Some(local) = snap.world.local() {
                    self.yaw = local.yaw;
                }
            }
            self.pitch = 0.0;
            self.view_initialized = true;
            println!(
                "[live] view initialized at ({:.2}, {:.2}, {:.2}) yaw={:.2}",
                p.x, p.y, p.z, self.yaw
            );
        }
        let spawn_eye = self.scene_spawn.pos - Vec3::new(0.0, EYE_HEIGHT, 0.0);
        let target = if snap.predicted_ready {
            snap.predicted
        } else if let Some(local) = snap.world.local().filter(|p| p.playing) {
            net_vec(local.pos)
        } else {
            spawn_eye
        };
        if self.scene_loaded && snap.joined {
            if snap.alive {
                if !self.was_alive || !self.cam_initialized {
                    self.cam_pos = target;
                    self.cam_initialized = true;
                } else {
                    // Prediction already runs at 120 Hz; follow it directly so
                    // keyboard movement has no extra camera smoothing delay.
                    self.cam_pos = target;
                }
            } else if !self.cam_initialized {
                self.cam_pos = spawn_eye;
                self.cam_initialized = true;
            }
        } else if !self.cam_initialized {
            self.cam_pos = spawn_eye;
        }
        self.was_alive = snap.alive;

        let camera = if self.topdown {
            // Over-the-shoulder top-down camera: above and behind the egg,
            // aimed down at a point just ahead of the player.
            let forward_flat = Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos());
            let cam_back = 3.2;
            let cam_up = 8.2;
            let aim_ahead = 1.1;
            let pos = self.cam_pos + Vec3::new(0.0, cam_up, 0.0) - forward_flat * cam_back;
            let pitch = -(cam_up - 0.25).atan2(cam_back + aim_ahead);
            Camera {
                pos,
                yaw: self.yaw,
                pitch,
            }
        } else {
            Camera {
                pos: self.cam_pos + Vec3::new(0.0, EYE_HEIGHT, 0.0),
                yaw: self.yaw,
                pitch: self.pitch,
            }
        };
        let width = self.config.width.max(1) as f32;
        let height = self.config.height.max(1) as f32;
        let aspect = width / height;

        let mut dynamic_vertices = Vec::with_capacity(8192);
        let mut dynamic_indices = Vec::with_capacity(16_384);
        self.build_dynamic(&snap, &camera, &mut dynamic_vertices, &mut dynamic_indices);
        let mut overlay = OverlayBuilder::new(width, height);
        self.build_hud(&mut overlay, &snap, &camera, aspect, width, height);

        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(self.core.device(), &self.config);
                return;
            }
            Err(wgpu::SurfaceError::Timeout) => return,
            Err(err) => {
                eprintln!("[live] surface error: {err:?}");
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let scoped = !self.topdown
            && self.keys.contains(&KeyCode::KeyV)
            && snap.joined
            && snap.alive
            && self.captured
            && !self.chat_active;
        let fov = if scoped { 35.0 } else if self.topdown { 58.0 } else { 70.0 };
        self.core.render_scene_fov(
            &view,
            &camera,
            aspect,
            fov,
            self.topdown,
            &dynamic_vertices,
            &dynamic_indices,
            &overlay.vertices,
        );
        frame.present();
    }
}

fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.len() + word.len() + 1 > max_chars && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

struct LiveApp {
    live: SharedLive,
    start_topdown: bool,
    state: Option<LiveWindow>,
}

impl ApplicationHandler for LiveApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match LiveWindow::new(event_loop, self.live.clone(), self.start_topdown) {
            Ok(state) => {
                println!("[live] window open; click to capture mouse, P releases/recaptures, N opens 2D map, Esc releases, close window to quit");
                state.window.request_redraw();
                self.state = Some(state);
            }
            Err(err) => {
                eprintln!("error: {err:#}");
                let mut view = self.live.lock();
                view.error = Some(format!("{err:#}"));
                view.finished = true;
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
                state.mouse_fire = false;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if !state.captured {
                    if !state.chat_active {
                        state.capture_cursor();
                    }
                } else {
                    state.mouse_fire = true;
                    let (joined, alive) = {
                        let view = state.live.lock();
                        (view.joined, view.alive)
                    };
                    if joined && !alive {
                        state.try_respawn();
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                state.mouse_fire = false;
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                if event.state == ElementState::Pressed {
                    if state.chat_active {
                        match code {
                            KeyCode::Enter if !event.repeat => state.submit_chat(),
                            KeyCode::Escape if !event.repeat => {
                                state.chat_active = false;
                                state.chat_text.clear();
                            }
                            KeyCode::Backspace if !event.repeat => {
                                state.chat_text.pop();
                            }
                            _ => {
                                if !event.repeat {
                                    if let Some(text) = &event.text {
                                        for ch in text.chars() {
                                            if (ch.is_ascii_graphic() || ch == ' ')
                                                && state.chat_text.len() < 80
                                            {
                                                state.chat_text.push(ch);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        return;
                    }
                    if code == KeyCode::KeyP && !event.repeat {
                        if state.captured {
                            state.release_cursor();
                            println!("[live] unfocused: cursor is free, game stays connected");
                        } else {
                            state.capture_cursor();
                        }
                        return;
                    }
                    if code == KeyCode::KeyN && !event.repeat {
                        state.show_map = !state.show_map;
                        println!(
                            "[live] 2D map: {}",
                            if state.show_map { "open" } else { "closed" }
                        );
                        return;
                    }
                    if code == KeyCode::Escape {
                        if !event.repeat {
                            if state.captured {
                                state.release_cursor();
                            } else {
                                event_loop.exit();
                            }
                        }
                        return;
                    }
                    if code == KeyCode::KeyM && !event.repeat {
                        state.topdown = !state.topdown;
                        state.pitch = 0.0;
                        println!(
                            "[live] camera: {}",
                            if state.topdown { "top-down" } else { "first-person" }
                        );
                        return;
                    }
                    if code == KeyCode::Enter && !event.repeat && !state.captured {
                        // Allow chat from the paused state too.
                        state.chat_active = true;
                        state.chat_text.clear();
                        return;
                    }
                    state.keys.insert(code);
                    if !event.repeat && state.captured {
                        let (joined, alive, finished) = {
                            let view = state.live.lock();
                            (view.joined, view.alive, view.finished)
                        };
                        if joined && !finished {
                            match code {
                                KeyCode::KeyR => {
                                    state.reload_until = state.time + 1.8;
                                    state.queue_action(ImmediateAction::Reload);
                                }
                                KeyCode::KeyE => state.toggle_swap(),
                                KeyCode::Digit1 => {
                                    state.queue_action(ImmediateAction::SwapWeapon(0))
                                }
                                KeyCode::Digit2 => {
                                    state.queue_action(ImmediateAction::SwapWeapon(1))
                                }
                                KeyCode::KeyQ => {
                                    state.queue_action(ImmediateAction::ThrowGrenade(1.0))
                                }
                                KeyCode::KeyF => state.queue_action(ImmediateAction::Melee),
                                KeyCode::Space | KeyCode::KeyT if !alive => {
                                    state.try_respawn();
                                }
                                KeyCode::Enter => {
                                    state.chat_active = true;
                                    state.chat_text.clear();
                                    state.keys.clear();
                                    state.mouse_fire = false;
                                }
                                _ => {}
                            }
                        }
                    }
                } else {
                    state.keys.remove(&code);
                }
            }
            WindowEvent::RedrawRequested => state.draw(),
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
            if state.captured && !state.chat_active {
                state.yaw -= delta.0 as f32 * MOUSE_SENSITIVITY;
                if state.topdown {
                    // Top-down aims along the horizontal plane only.
                    state.pitch = 0.0;
                } else {
                    state.pitch =
                        (state.pitch - delta.1 as f32 * MOUSE_SENSITIVITY).clamp(-1.5, 1.5);
                }
            }
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        // Present mode has no vsync, so pace frames to the 240 FPS cap here.
        // Sleep most of the wait, then spin briefly for a steady interval.
        let target = state.next_frame;
        let now = Instant::now();
        if now < target {
            let remaining = target - now;
            if remaining > SPIN_WAIT {
                std::thread::sleep(remaining - SPIN_WAIT);
            }
            while Instant::now() < target {
                std::hint::spin_loop();
            }
        }
        let now = Instant::now();
        let dt = now
            .duration_since(state.last_frame)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        state.last_frame = now;
        state.next_frame += FRAME_INTERVAL;
        if state.next_frame <= now {
            // Fell behind by a full frame: restart the cadence from now.
            state.next_frame = now + FRAME_INTERVAL;
        }
        state.update(dt);
        state.window.request_redraw();
    }
}

/// Open the live 3D game window. Returns when the user closes it (or presses
/// Esc while the cursor is not captured). `start_topdown` selects the
/// over-the-shoulder top-down camera at launch; `M` toggles it in-game.
pub fn run_live_viewer(live: SharedLive, start_topdown: bool) -> Result<()> {
    let event_loop = EventLoop::new().context("failed to create event loop")?;
    let mut app = LiveApp {
        live,
        start_topdown,
        state: None,
    };
    event_loop.run_app(&mut app).context("event loop failed")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sphere_and_cube_templates_have_valid_indices() {
        let sphere = TemplateMesh::sphere(6, 8);
        assert_eq!(sphere.vertices.len(), 7 * 9);
        assert_eq!(sphere.indices.len(), 6 * 8 * 6);
        assert!(sphere.indices.iter().all(|i| (*i as usize) < sphere.vertices.len()));
        let cube = TemplateMesh::cube();
        assert_eq!(cube.vertices.len(), 24);
        assert_eq!(cube.indices.len(), 36);
        assert!(cube.indices.iter().all(|i| (*i as usize) < cube.vertices.len()));
    }

    #[test]
    fn overlay_builder_emits_ndc_quads_and_text() {
        let mut builder = OverlayBuilder::new(1280.0, 720.0);
        builder.rect(0.0, 0.0, 640.0, 360.0, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(builder.vertices.len(), 6);
        assert_eq!(builder.vertices[0].pos, [-1.0, 1.0]);
        assert_eq!(builder.vertices[5].pos, [0.0, 0.0]);
        let before = builder.vertices.len();
        builder.text("AB", 100.0, 100.0, 2.0, [1.0, 1.0, 1.0, 1.0]);
        assert!(builder.vertices.len() > before);
        assert_eq!(OverlayBuilder::text_width("ABC", 2.0), 36.0);
        assert_eq!(wrap_text("one two three four", 7), vec!["one two", "three", "four"]);
    }

    #[test]
    fn glyphs_exist_for_core_characters() {
        assert!(glyph('A').iter().any(|row| *row != 0));
        assert!(glyph('Z').iter().any(|row| *row != 0));
        assert!(glyph('7').iter().any(|row| *row != 0));
        assert!(glyph('?').iter().any(|row| *row != 0));
    }

    #[test]
    fn scope_fov_narrows_projection() {
        let camera = Camera {
            pos: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
        };
        let point = Vec4::new(1.0, 0.0, -5.0, 1.0);
        let wide = camera.view_proj_fov(16.0 / 9.0, 70.0) * point;
        let zoom = camera.view_proj_fov(16.0 / 9.0, 35.0) * point;
        let wide_x = wide.x / wide.w;
        let zoom_x = zoom.x / zoom.w;
        assert!(zoom_x.abs() > wide_x.abs() * 1.5);
        assert!((wide_y_norm(&wide) - 0.0).abs() < 1e-6);
    }

    fn wide_y_norm(v: &Vec4) -> f32 {
        v.y / v.w
    }

    #[test]
    fn beam_emits_valid_geometry() {
        let cube = TemplateMesh::cube();
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        append_beam(
            &mut vertices,
            &mut indices,
            &cube,
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, -5.0),
            0.02,
            [1.0, 1.0, 1.0, 1.0],
        );
        assert_eq!(vertices.len(), 24);
        assert_eq!(indices.len(), 36);
        assert!(indices.iter().all(|i| (*i as usize) < vertices.len()));
    }
}
