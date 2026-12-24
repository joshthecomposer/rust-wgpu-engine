@group(0) @binding(15) var point_shadows: texture_depth_cube_array;
@group(0) @binding(16) var point_comparison: sampler_comparison;
@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var shadow_map: texture_depth_2d_array;
@group(0) @binding(2) var output_volume: texture_storage_3d<rgba16float, write>;
@group(0) @binding(3) var history_volume: texture_3d<f32>;
@group(0) @binding(4) var history_sampler: sampler;

struct TemporalParams {
    previous_view_proj: mat4x4<f32>,
    previous_eye_start: vec4<f32>,
    jitter_weight: vec4<f32>,
    mist_map: vec4<f32>, // XZ origin, terrain height range, inverse map width
}
@group(0) @binding(5) var<uniform> temporal: TemporalParams;
@group(0) @binding(6) var noise_lattice: texture_3d<f32>;
@group(0) @binding(7) var noise_sampler: sampler;
@group(0) @binding(8) var<uniform> lights: DirLightUniform;
@group(0) @binding(9) var output_history: texture_storage_3d<rgba8snorm, write>;

@group(0) @binding(10) var mist_map: texture_2d<f32>;

// Expand the moving density footprints vertically inside the lighting grid.
// Surface depth then clips each bank through the normal fog lookup.
fn rolling_mist(center: vec3<f32>, thickness: f32, span: f32) -> f32 {
    if camera.fog_params.z <= 0.0 { return 0.0; }
    let map = temporal.mist_map;
    let uv = (center.xz - map.xy + 0.5) * map.w;
    let field = textureSampleLevel(mist_map, history_sampler, uv, 0.0).rg;
    let ground = (field.g - 0.5) * map.z;
    let height = (center.y - ground - camera.mist.y) / thickness;
    let profile = 1.0 - smoothstep(0.0, 0.8 + field.r * 0.6, height);
    let fade = 1.0 - smoothstep(0.75, 1.0, span / camera.fog_height.w);
    return camera.fog_params.z * field.r * profile * fade;
}

// Cull once per column against the finite fog ray. Only intersecting lights
// need distance checks in the 96-step integration loop.
fn column_lights(ray: vec3<f32>) -> u32 {
    if camera.mist.w == 0.0 { return 0u; }
    let origin = camera.eye_start.xyz + ray * camera.eye_start.w;
    var mask = 0u;
    for (var i = 0u; i < lights.point_count.x; i++) {
        let sphere = lights.points[i].position_inv_radius_sq;
        let delta = sphere.xyz - origin;
        let offset = delta - ray * clamp(dot(delta, ray), 0.0, camera.fog_height.w);
        if dot(offset, offset) * sphere.w < 1.0 {
            mask |= 1u << i;
        }
    }
    return mask;
}

fn point_scattering(position: vec3<f32>, mask: u32) -> vec3<f32> {
    var remaining = mask;
    var radiance = vec3<f32>(0.0);
    while remaining != 0u {
        let index = firstTrailingBit(remaining);
        let light = lights.points[index];
        remaining &= remaining - 1u;
        let delta = light.position_inv_radius_sq.xyz - position;
        let dist_sq = dot(delta, delta);
        let range_sq = dist_sq * light.position_inv_radius_sq.w;
        if range_sq < 1.0 {
            var lit = 1.0;
            if index < lights.point_count.y {
                lit = point_visibility(index, -delta, light.position_inv_radius_sq.w);
            }
            radiance += light.radiance.rgb * (lit * point_attenuation(dist_sq, range_sq));
        }
    }
    // Isotropic scattering redistributes incident light over 4 pi steradians.
    return radiance * (camera.mist.w / 12.566371);
}

fn fog_noise_at(p: vec3<f32>) -> f32 {
    let f = fract(p);
    let texel = floor(p) + f * f * (3.0 - 2.0 * f) + 0.5;
    let uvw = texel / vec3<f32>(textureDimensions(noise_lattice, 0));
    return textureSampleLevel(noise_lattice, noise_sampler, uvw, 0.0).r * 2.0 - 1.0;
}

fn density_scale(position: vec3<f32>) -> f32 {
    let noise = camera.fog_noise;
    if noise.x == 0.0 { return 1.0; }
    let p = position * noise.y;
    let drift = camera.fog_offsets;
    let broad = fog_noise_at(p - vec3<f32>(drift.x, 0.0, drift.y));
    let fine = fog_noise_at(p * 3.0 - vec3<f32>(drift.z, 0.0, drift.w) + 13.0);
    let field = clamp((broad + noise.z * fine) * camera.fog_params.x, -1.0, 1.0);
    return 1.0 + noise.x * field;
}

fn view_ray(uv: vec2<f32>) -> vec3<f32> {
    let ndc = uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    let world = camera.inv_view_proj * vec4<f32>(ndc, 1.0, 1.0);
    return normalize(world.xyz - camera.eye_start.xyz * world.w);
}

// Reproject only shadow visibility. Fog density moves independently and
// must be integrated along the current ray each frame. Negative means invalid.
fn history_at(position: vec3<f32>, slices: f32) -> vec2<f32> {
    if temporal.jitter_weight.w == 0.0 { return vec2<f32>(-1.0); }
    let clip = temporal.previous_view_proj * vec4<f32>(position, 1.0);
    if clip.w <= 0.0 { return vec2<f32>(-1.0); }
    let uv = clip.xy / clip.w * vec2<f32>(0.5, -0.5) + 0.5;
    let span = length(position - temporal.previous_eye_start.xyz) - temporal.previous_eye_start.w;
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || span < 0.0 || span > camera.fog_height.w {
        return vec2<f32>(-1.0);
    }
    // Invert the midpoint of quadratic boundaries (i-1)^2 and i^2.
    let scaled = span / camera.fog_height.w * slices * slices;
    let z = (sqrt(max(scaled - 0.25, 0.0)) + 1.0) / (slices + 1.0);
    return textureSampleLevel(history_volume, history_sampler, vec3<f32>(uv, z), 0.0).rg;
}

fn shaft_phase(alignment: f32, g: f32) -> f32 {
    return (1.0 - g*g) / (12.566371 * pow(1.0 + g*g - 2.0*g*alignment, 1.5));
}

// Restrict each hue to rays near its own palm. Evaluate the eight angular
// profiles once per column, then share the giant's shadow map along the ray.
fn palm_scattering(ray: vec3<f32>, g: f32) -> vec3<f32> {
    let params = lights.palm_params;
    var sum = vec3<f32>(0.0);
    if params.z <= 0.0 || params.w <= 0.0 || params.x <= 0.0 || camera.scattering.w <= 0.0 {
        return sum;
    }
    for (var i = 0u; i < 8u; i++) {
        let palm = lights.palm_centers[i];
        let color = lights.palm_colors[i];
        let delta = palm.xyz - camera.eye_start.xyz;
        let depth = dot(delta, ray);
        let offset = (delta - ray * depth) / params.z;
        let d2 = dot(offset, offset);
        if depth > 0.0 && d2 < 144.0 {
            let phase = shaft_phase(clamp(depth / length(delta), 0.0, 1.0), g);
            let reveal = palm_reveal(palm.w, color.w) * smoothstep(0.0, 30.0, palm.y);
            sum += color.rgb * (reveal * phase * exp(-0.045 * d2));
        }
    }
    return sum * (params.x * 0.01 * params.w * camera.scattering.w);
}

// Each thread marches one column, accumulating HDR lighting and transmittance.
@compute @workgroup_size(8, 8)
fn integrate(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(output_volume);
    if any(id.xy >= size.xy) { return; }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size.xy);
    let ray = view_ray(uv);
    let jitter = temporal.jitter_weight.xyz;
    let sample_ray = view_ray((vec2<f32>(id.xy) + jitter.xy) / vec2<f32>(size.xy));
    let origin = camera.eye_start.xyz + sample_ray * camera.eye_start.w;
    let depth_per_meter = (camera.view_proj * vec4<f32>(sample_ray, 0.0)).w;
    let mask = column_lights(ray);
    let alignment = clamp(dot(ray, camera.light_direction_power.xyz), -1.0, 1.0);
    let g = camera.shafts.w;
    let phase = shaft_phase(alignment, g);
    let eyes = lights.eye_direction_strength;
    let eye_phase = shaft_phase(clamp(dot(ray, eyes.xyz), -1.0, 1.0), g);
    let eye_shafts = lights.eye_color.rgb * (eyes.w * eye_phase * lights.eye_params.w * camera.scattering.w);
    let palm_shafts = palm_scattering(ray, g);
    let has_palms = any(palm_shafts > vec3<f32>(0.0));
    let shafts = camera.shafts.rgb * phase;
    let halo = camera.scattering.rgb * pow(max(alignment, 0.0), camera.light_direction_power.w);
    var scattering = vec3<f32>(0.0);
    var previous = 0.0;
    var transmission = 1.0;
    textureStore(output_volume, vec3<u32>(id.xy, 0u), vec4<f32>(0.0, 0.0, 0.0, 1.0));
    textureStore(output_history, vec3<u32>(id.xy, 0u), vec4<f32>(-1.0));
    for (var i = 1u; i < size.z; i++) {
        let t = f32(i) / f32(size.z - 1u);
        let span = camera.fog_height.w * t * t;
        let step_length = span - previous;
        let start = camera.eye_start.w + previous;
        let center = camera.eye_start.xyz + ray * (start + 0.5 * step_length);
        let base = fog_optical_depth(ray, start, step_length);
        let density = density_scale(center);
        // Let dense patches rise and thin patches settle as the wind moves them.
        let thickness = camera.mist.z * max(0.25, 1.0 + camera.fog_noise.w * (density - 1.0));
        let height = (center.y - camera.mist.y) / thickness;
        let mist = camera.mist.x * (1.0 - smoothstep(0.0, 1.0, height));
        let rolling = rolling_mist(center, thickness, span);
        let extinction = (base + mist * step_length) * density
            + rolling * step_length * mix(1.0, density, 0.65);
        let next_transmission = transmission * exp(-extinction);
        var incident = halo + point_scattering(center, mask);
        var lit = -1.0;
        var eye_lit = -1.0;
        var ambient = camera.fog_color_density.rgb;
        if camera.scattering.w > 0.0 || camera.fog_params.y > 0.0 {
            let travel = mix(previous, span, jitter.z);
            let sample_world = origin + sample_ray * travel;
            let view_depth = (camera.eye_start.w + travel) * depth_per_meter;
            let visible = shadow_visibility(sample_world, view_depth, 0.0005, false);
            let old = history_at(center, f32(size.z - 1u));
            lit = select(visible, mix(visible, old.r, temporal.jitter_weight.w), old.r >= 0.0);
            if (eyes.w > 0.0 && (lights.eye_params.w > 0.0 || has_palms) && camera.scattering.w > 0.0) {
                let eye_visible = eye_visibility(sample_world, lights.eye_view_proj, false);
                eye_lit = select(eye_visible, mix(eye_visible, old.g, temporal.jitter_weight.w), old.g >= 0.0);
                incident += (eye_shafts + palm_shafts) * eye_lit;
            } else if has_palms {
                // With directional lighting off there is no eye shadow map.
                incident += palm_shafts;
            }
            incident += shafts * lit - halo * ((1.0 - lit) * camera.scattering.w);
            // Retain cool skylight in shadow. Fade back to analytic fog at the grid edge.
            let shade = (1.0 - lit) * camera.fog_params.y * (1.0 - smoothstep(0.9, 1.0, t));
            ambient *= 1.0 - shade * vec3<f32>(0.85, 0.72, 0.52);
        }
        scattering += (ambient + incident) * max(transmission - next_transmission, 0.0);
        textureStore(output_history, vec3<u32>(id.xy, i), vec4<f32>(lit, eye_lit, 0.0, 0.0));
        textureStore(output_volume, vec3<u32>(id.xy, i), vec4<f32>(scattering, next_transmission));
        previous = span;
        transmission = next_transmission;
    }
}
