@group(0) @binding(0)
var<uniform> camera: CameraUniform;
@group(0) @binding(1) var shaft_volume: texture_3d<f32>;
@group(0) @binding(2) var shaft_sampler: sampler;

@group(1) @binding(0)
var env_map: texture_cube<f32>;
@group(1) @binding(1)
var env_sampler: sampler;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) tex_coords: vec3<f32>,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>) -> VertexOutput {
    var out: VertexOutput;

    // A direction (w = 0) ignores camera translation.
    let p = camera.view_proj * vec4<f32>(position, 0.0);
    // Same idea as gl_Position = vec4(pos.xy, pos.w, pos.w): NDC z → 1 (far), works with depth cleared to 1 + LessEqual.
    out.clip_position = vec4<f32>(p.x, p.y, p.w, p.w);

    out.tex_coords = position;

    return out;
}

struct FragmentOut {
	@location(0) color: vec4<f32>,
	@location(1) bright: vec4<f32>,
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOut {
    let ray = normalize(in.tex_coords);
    let sky = textureSample(env_map, env_sampler, vec3<f32>(ray.xy, -ray.z));
    let fog = ray_fog(ray, camera.fog_height.z);
    let axis = camera.light_direction_power.xyz;
    let radius = camera.disk_color_radius.w;
    let params = camera.disk_params;
    let disk = emissive_disk(ray, axis, radius, camera.disk_color_radius.rgb, params.x, params.y, params.z);
    let scene = vec4<f32>(sky.rgb * (1.0 - disk.a) + disk.rgb, 1.0);
    // Only the visible sun or moon emission feeds bloom, excluding stars and fog.
    let bright = disk.rgb * fog.transmittance * params.w;
    return FragmentOut(apply_fog(scene, fog), vec4<f32>(bright, 0.0));
}
