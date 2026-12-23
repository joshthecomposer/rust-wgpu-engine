struct PointLightUniform {
    position_inv_radius_sq: vec4<f32>,
    radiance: vec4<f32>,
}

struct DirLightUniform {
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
    point_count: vec4<u32>,
    points: array<PointLightUniform, 16>,
}

// Soften the core and fade smoothly to zero at the edge of the light.
fn point_attenuation(dist_sq: f32, range_sq: f32) -> f32 {
    let fade = 1.0 - range_sq * range_sq;
    return fade * fade / (1.0 + dist_sq);
}
