struct CameraUniform {
    view_proj: mat4x4<f32>,
    inv_proj: mat4x4<f32>,
    light_view_proj: array<mat4x4<f32>, 3>,
    cascade_ends: vec4<f32>, // view depths and overlap start fraction
    cascade_bias: vec4<f32>, // per-layer depth scales and surface bias
    eye_start: vec4<f32>,
    fog_color_density: vec4<f32>,
    fog_height: vec4<f32>,
    light_direction_power: vec4<f32>,
    scattering: vec4<f32>,
    disk_color_radius: vec4<f32>,
    disk_params: vec4<f32>,
    ao_params: vec4<f32>, // strength, radius, bias, padding
    inv_view_proj: mat4x4<f32>,
    shafts: vec4<f32>, // directional radiance, Henyey-Greenstein anisotropy
    fog_noise: vec4<f32>, // strength, frequency, detail, turbulence
    fog_offsets: vec4<f32>, // large and small noise lattice offsets in XZ
    fog_params: vec4<f32>, // noise contrast, ambient shadow strength, rolling density, padding
    mist: vec4<f32>, // density, elevation, height, point light strength
}

struct Fog {
    inscattering: vec3<f32>,
    transmittance: f32,
}

// Integrate exponential density along the ray, starting at its lower endpoint
// for numerical stability. Nearly horizontal rays use the constant-density limit.
fn fog_optical_depth(ray: vec3<f32>, start: f32, span: f32) -> f32 {
    let start_y = camera.eye_start.y + ray.y * start;
    let rise = span * ray.y;
    let lower = start_y + min(rise, 0.0);
    let falloff = camera.fog_height.y;
    let exponent = (camera.fog_height.x - lower) * falloff;
    let density = camera.fog_color_density.w * exp(clamp(exponent, -60.0, 20.0));
    let h = abs(rise) * falloff;
    let average = select((1.0 - exp(-h)) / max(h, 0.001), 1.0 - 0.5 * h, h < 0.001);
    return density * span * average;
}

