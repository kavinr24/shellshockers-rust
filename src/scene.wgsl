struct Globals {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    ambient: vec4<f32>,
    fog_color: vec4<f32>,
    params: vec4<f32>, // x = fog density, y = top-down view flag
};

@group(0) @binding(0) var<uniform> globals: Globals;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) screen: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = globals.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.normal = in.normal;
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let l = normalize(globals.sun_dir.xyz);
    let ndl = max(dot(n, l), 0.0);
    let hemi = 0.5 + 0.5 * n.y;
    // Hemisphere sky fill, even when the manifest ambient is black.
    let sky_amb = globals.ambient.rgb * 0.5 + vec3<f32>(0.085, 0.11, 0.15) * hemi;
    let sun = globals.sun_color.rgb * globals.sun_color.a * (0.18 + 0.82 * ndl);
    // Small world-space variation gives flat vertex colours more surface detail.
    let variation = 0.94
        + 0.06 * sin(in.world_pos.x * 2.7 + in.world_pos.y * 1.9)
            * sin(in.world_pos.z * 2.3 - in.world_pos.y * 1.3);
    var col = in.color.rgb * (sky_amb + sun) * variation;
    // Downward faces stay darker so shapes read clearly.
    col *= mix(0.78, 1.0, hemi);

    let dist = length(in.world_pos - globals.camera_pos.xyz);
    let fog = 1.0 - exp(-pow(dist * globals.params.x, 2.0));
    col = mix(col, globals.fog_color.rgb * 0.85, clamp(fog, 0.0, 0.82));

    // Tone map so bright prefab colours do not clip into random white spots.
    col = max(col, vec3<f32>(0.0)) * 1.08;
    col = col / (col + vec3<f32>(0.72));
    col = col * 1.16;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), in.color.a);
}

// Full-screen background: blue sky gradient in first person, dark slate void
// when looking down in top-down mode. This keeps map holes and edges distinct
// from real ground geometry.
@vertex
fn vs_sky(@builtin(vertex_index) index: u32) -> SkyOut {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: SkyOut;
    let p = corners[index];
    out.clip = vec4<f32>(p, 1.0, 1.0);
    out.screen = p;
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let t = clamp(in.screen.y * 0.5 + 0.5, 0.0, 1.0);
    let fog = globals.fog_color.rgb;
    let horizon = mix(fog, vec3<f32>(0.48, 0.66, 0.92), 0.5);
    let zenith = vec3<f32>(0.07, 0.21, 0.52);
    var sky = mix(horizon, zenith, smoothstep(0.5, 1.0, t));
    let haze = exp(-abs(t - 0.5) * 16.0);
    sky = mix(sky, horizon * 1.05, haze * 0.4);
    // Below the horizon is dark void, not fog-coloured ground.
    let below = smoothstep(0.45, 0.5, t);
    sky = mix(vec3<f32>(0.018, 0.027, 0.045), sky, below);

    let radius = clamp(length(in.screen) * 0.65, 0.0, 1.0);
    let void_floor = mix(vec3<f32>(0.035, 0.05, 0.075), vec3<f32>(0.012, 0.018, 0.03), radius);
    let col = mix(sky, void_floor, clamp(globals.params.y, 0.0, 1.0));
    return vec4<f32>(col, 1.0);
}
