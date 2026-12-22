const FOG_COLOR = vec3<f32>(0.05, 0.05, 0.06);
const FOG_START = 5.0;
const FOG_END = 85.0;
const FOG_STRENGTH = 0.95;

// Fragment position.w is reciprocal clip w. With perspective projection,
// its reciprocal is the fragment's own positive view-space depth.
fn fog_factor(position: vec4<f32>) -> f32 {
    let distance_z = 1.0 / position.w;
    return saturate((distance_z - FOG_START) / (FOG_END - FOG_START)) * FOG_STRENGTH;
}

fn apply_fog(color: vec4<f32>, fog: f32) -> vec4<f32> {
    return vec4<f32>(mix(color.rgb, FOG_COLOR, fog), color.a);
}
