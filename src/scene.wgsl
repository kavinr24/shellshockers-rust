struct Globals {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    ambient: vec4<f32>,
    fog_color: vec4<f32>,
    params: vec4<f32>, // x = fog density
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
    let wrap = 0.25 + 0.75 * ndl;
    let light = globals.ambient.rgb + globals.sun_color.rgb * wrap * globals.sun_color.a;
    var col = in.color.rgb * light;

    let dist = length(in.world_pos - globals.camera_pos.xyz);
    let fog = 1.0 - exp(-pow(dist * globals.params.x, 2.0));
    col = mix(col, globals.fog_color.rgb, clamp(fog, 0.0, 0.85));

    return vec4<f32>(col, in.color.a);
}
