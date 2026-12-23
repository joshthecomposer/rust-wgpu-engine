@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var shaft_volume: texture_3d<f32>;
@group(0) @binding(2) var shaft_sampler: sampler;

struct Ribbon {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) bloom: f32,
    @location(3) world_position: vec3<f32>,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>,
           @location(2) color: vec4<f32>, @location(3) bloom: f32) -> Ribbon {
    return Ribbon(camera.view_proj * vec4<f32>(position, 1.0), uv, color, bloom, position);
}

struct Output {
    @location(0) scene: vec4<f32>,
    @location(1) bright: vec4<f32>,
}

@fragment
fn fs_main(in: Ribbon) -> Output {
    let v = in.uv.y;
    let rim = smoothstep(0.76, 0.96, v);
    let body = smoothstep(0.0, 0.8, v);
    let mask = (0.28 * body + 0.72 * rim) * (1.0 - smoothstep(0.96, 1.0, v));
    let alpha = in.color.a * in.uv.x * mask;
    let rgb = in.color.rgb * (0.4 + 0.6 * rim);
    let fog = world_fog(in.world_position);
    let emission = rgb * in.bloom * alpha * fog.transmittance;
    return Output(apply_fog(vec4<f32>(rgb, alpha), fog), vec4<f32>(emission, alpha));
}
