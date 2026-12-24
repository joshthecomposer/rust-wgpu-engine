struct PointLightUniform {
    position_inv_radius_sq: vec4<f32>,
    radiance: vec4<f32>,
}

struct DirLightUniform {
    eye_direction_strength: vec4<f32>,
    eye_view_proj: mat4x4<f32>,
    eye_color: vec4<f32>, // RGB, shape (0 disk, 1 sphere, 2 light only)
    eye_params: vec4<f32>, // brightness, bloom, radius, shaft strength
    palm_params: vec4<f32>, // brightness, bloom, world radius, shaft strength
    palm_centers: array<vec4<f32>, 8>, // world position and bone scale
    palm_colors: array<vec4<f32>, 8>, // linear RGB and separation from primary
    direction: vec4<f32>,
    view_pos: vec4<f32>,
    ambient_sky: vec4<f32>,
    ambient_horizon: vec4<f32>,
    ambient_ground: vec4<f32>,
    diffuse: vec4<f32>,
    specular: vec4<f32>,
    material: vec4<f32>, // roughness, metallic, specular multipliers, sharpness
    ibl_params: vec4<f32>, // blend, intensity, padding
    diffuse_sh: array<vec4<f32>, 9>,
    point_count: vec4<u32>, // x active lights, y shadowed prefix
    points: array<PointLightUniform, 16>,
}

fn palm_reveal(scale: f32, separation: f32) -> f32 {
    return smoothstep(0.9, 1.0, scale) * smoothstep(0.25, 0.85, separation);
}

// Cube faces store perspective depth along their major axis. Normalize by
// the light radius to match update_points without another uniform.
fn point_visibility(index: u32, from_light: vec3<f32>, inv_radius_sq: f32) -> f32 {
    let d = abs(from_light);
    let depth = max(max(d.x, d.y), d.z) * sqrt(inv_radius_sq);
    let near = 0.005;
    if depth <= near { return 1.0; }
    let reference = (1.0 - near / (depth * 0.998)) / (1.0 - near);
    return textureSampleCompareLevel(point_shadows, point_comparison, from_light, i32(index), reference);
}

// Soften the core and fade smoothly to zero at the edge of the light.
fn point_attenuation(dist_sq: f32, range_sq: f32) -> f32 {
    let fade = 1.0 - range_sq * range_sq;
    return fade * fade / (1.0 + dist_sq);
}
