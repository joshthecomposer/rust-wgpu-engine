struct HdrCompositeParams {
    exposure: f32,
    bloom_strength: f32,
    hdr_enabled: u32,
    _pad0: u32,
}

@group(0) @binding(0) var scene_hdr: texture_2d<f32>;
@group(0) @binding(1) var scene_hdr_sampler: sampler;
@group(0) @binding(2) var<uniform> params: HdrCompositeParams;
@group(0) @binding(3) var bloom_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var out: VsOut;
    // Fullscreen triangle
    let uv = vec2<f32>(
        f32((vi << 1u) & 2u),
        f32(vi & 2u),
    );
    out.uv = vec2<f32>(uv.x, 1.0 - uv.y);
    out.clip_pos = vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    var color = textureSample(scene_hdr, scene_hdr_sampler, in.uv).rgb;
    let bloom = textureSample(bloom_tex, scene_hdr_sampler, in.uv).rgb;
    color += bloom * params.bloom_strength;

    if (params.hdr_enabled != 0u) {
        color = vec3<f32>(1.0) - exp(-color * max(params.exposure, 0.0001));
    }

    return vec4<f32>(color, 1.0);
}
