struct CameraUniform {
    view_proj: mat4x4<f32>,
    inv_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    eye_start: vec4<f32>,
    fog_color_density: vec4<f32>,
    fog_height: vec4<f32>,
    light_direction_power: vec4<f32>,
    scattering: vec4<f32>,
    disk_color_radius: vec4<f32>,
    disk_params: vec4<f32>,
    ao_params: vec4<f32>, // strength, radius, bias, padding
}

struct Fog {
    color: vec3<f32>,
    transmittance: f32,
}

// Integrate exponential density along the ray, starting at its lower endpoint
// for numerical stability. Nearly horizontal rays use the constant-density limit.
fn ray_fog(ray: vec3<f32>, distance_to_surface: f32) -> Fog {
    let start = camera.eye_start.w;
    let span = max(distance_to_surface - start, 0.0);
    let start_y = camera.eye_start.y + ray.y * start;
    let rise = span * ray.y;
    let lower = start_y + min(rise, 0.0);
    let falloff = camera.fog_height.y;
    let exponent = (camera.fog_height.x - lower) * falloff;
    let density = camera.fog_color_density.w * exp(clamp(exponent, -60.0, 20.0));
    let h = abs(rise) * falloff;
    let average = select((1.0 - exp(-h)) / max(h, 0.001), 1.0 - 0.5 * h, h < 0.001);
    let transmission = exp(-density * span * average);

    let alignment = saturate(dot(ray, camera.light_direction_power.xyz));
    let halo = pow(alignment, camera.light_direction_power.w);
    return Fog(camera.fog_color_density.rgb + camera.scattering.rgb * halo, transmission);
}

fn world_fog(position: vec3<f32>) -> Fog {
    let offset = position - camera.eye_start.xyz;
    let dist = length(offset);
    return ray_fog(offset / max(dist, 0.0001), dist);
}

fn apply_fog(color: vec4<f32>, fog: Fog) -> vec4<f32> {
    return vec4<f32>(mix(fog.color, color.rgb, fog.transmittance), color.a);
}
