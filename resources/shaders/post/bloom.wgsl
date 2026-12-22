@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var out: VsOut;
    let uv = vec2<f32>(
        f32((vi << 1u) & 2u),
        f32(vi & 2u),
    );
    out.uv = vec2<f32>(uv.x, 1.0 - uv.y);
    out.clip_pos = vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

// Weight each local average by inverse luminance to limit isolated HDR spikes.
fn weighted_group(rgb: vec3<f32>, weight: f32) -> vec4<f32> {
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec4<f32>(rgb, 1.0) * (weight / (1.0 + max(luma, 0.0)));
}

fn downsample(uv: vec2<f32>, suppress_fireflies: bool) -> vec4<f32> {
    let t = vec2<f32>(1.0) / vec2<f32>(textureDimensions(src_tex, 0));
    let a = textureSample(src_tex, src_sampler, uv).rgb;
    let b = textureSample(src_tex, src_sampler, uv + vec2<f32>(-1.0, -1.0) * t).rgb;
    let c = textureSample(src_tex, src_sampler, uv + vec2<f32>( 1.0, -1.0) * t).rgb;
    let d = textureSample(src_tex, src_sampler, uv + vec2<f32>(-1.0,  1.0) * t).rgb;
    let e = textureSample(src_tex, src_sampler, uv + vec2<f32>( 1.0,  1.0) * t).rgb;
    let f = textureSample(src_tex, src_sampler, uv + vec2<f32>(-2.0, -2.0) * t).rgb;
    let g = textureSample(src_tex, src_sampler, uv + vec2<f32>( 0.0, -2.0) * t).rgb;
    let h = textureSample(src_tex, src_sampler, uv + vec2<f32>( 2.0, -2.0) * t).rgb;
    let i = textureSample(src_tex, src_sampler, uv + vec2<f32>(-2.0,  0.0) * t).rgb;
    let j = textureSample(src_tex, src_sampler, uv + vec2<f32>( 2.0,  0.0) * t).rgb;
    let k = textureSample(src_tex, src_sampler, uv + vec2<f32>(-2.0,  2.0) * t).rgb;
    let l = textureSample(src_tex, src_sampler, uv + vec2<f32>( 0.0,  2.0) * t).rgb;
    let m = textureSample(src_tex, src_sampler, uv + vec2<f32>( 2.0,  2.0) * t).rgb;

    let center = (b + c + d + e) * 0.25;
    if (suppress_fireflies) {
        var sum = weighted_group(center, 0.5);
        sum += weighted_group((f + g + i + a) * 0.25, 0.125);
        sum += weighted_group((g + h + a + j) * 0.25, 0.125);
        sum += weighted_group((i + a + k + l) * 0.25, 0.125);
        sum += weighted_group((a + j + l + m) * 0.25, 0.125);
        return vec4<f32>(sum.rgb / sum.a, 1.0);
    }

    let color = center * 0.5 + a * 0.125
        + (f + h + k + m) * 0.03125
        + (g + i + j + l) * 0.0625;
    return vec4<f32>(color, 1.0);
}

@fragment
fn fs_prefilter(in: VsOut) -> @location(0) vec4<f32> {
    return downsample(in.uv, true);
}

@fragment
fn fs_downsample(in: VsOut) -> @location(0) vec4<f32> {
    return downsample(in.uv, false);
}

@fragment
fn fs_upsample(in: VsOut) -> @location(0) vec4<f32> {
    let t = vec2<f32>(1.0) / vec2<f32>(textureDimensions(src_tex, 0));
    let uv = in.uv;

    var color = textureSample(src_tex, src_sampler, uv + vec2<f32>(-1.0, -1.0) * t) * 0.0625;
    color += textureSample(src_tex, src_sampler, uv + vec2<f32>( 0.0, -1.0) * t) * 0.125;
    color += textureSample(src_tex, src_sampler, uv + vec2<f32>( 1.0, -1.0) * t) * 0.0625;
    color += textureSample(src_tex, src_sampler, uv + vec2<f32>(-1.0,  0.0) * t) * 0.125;
    color += textureSample(src_tex, src_sampler, uv) * 0.25;
    color += textureSample(src_tex, src_sampler, uv + vec2<f32>( 1.0,  0.0) * t) * 0.125;
    color += textureSample(src_tex, src_sampler, uv + vec2<f32>(-1.0,  1.0) * t) * 0.0625;
    color += textureSample(src_tex, src_sampler, uv + vec2<f32>( 0.0,  1.0) * t) * 0.125;
    color += textureSample(src_tex, src_sampler, uv + vec2<f32>( 1.0,  1.0) * t) * 0.0625;

    return vec4<f32>(color.rgb, 1.0);
}
