@group(0) @binding(2)
var t_surface: texture_2d<f32>;
@group(0) @binding(3)
var<uniform> material_scale: vec4<f32>; // Same order as DirLightUniform.material

// Blinn-Phong highlights over the existing diffuse lighting. A fully rough
// surface skips the highlight calculation, including the fallback material.
fn highlight(normal: vec3<f32>, view: vec3<f32>, light: vec3<f32>, gloss: f32) -> f32 {
    if (gloss <= 0.0) {
        return 0.0;
    }
    let h = light + view;
    let nh = clamp(dot(normal, h) * inverseSqrt(max(dot(h, h), 1e-6)), 0.0, 1.0);
    // Roughness scales the exponent down to one sixteenth of the selected sharpness.
    let exponent = dir_light.material.w * material_scale.w * mix(1.0 / 16.0, 1.0, gloss * gloss);
    return pow(nh, max(1.0, exponent));
}

fn shade_surface(world: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, base: vec3<f32>,
                 visibility: f32, shadow_factor: f32, selection_pulse: f32) -> vec3<f32> {
    let surface = textureSampleLevel(t_surface, s_diffuse, uv, 0.0).rg;
    // Preserve the matte fallback (nonmetal, fully rough) at every slider setting.
    let matte = surface.r == 0.0 && surface.g == 1.0;
    let settings = dir_light.material.xyz * material_scale.xyz;
    let roughness = min(surface.g * settings.x, 1.0);
    let metallic = min(surface.r * settings.y, 1.0);
    let gloss = select(1.0 - roughness, 0.0, matte || settings.z == 0.0);
    let reflectance = mix(vec3<f32>(0.04), base, metallic) * gloss * settings.z;
    let view = normalize(camera.eye_start.xyz - world);
    let sun = normalize(dir_light.direction.xyz);
    let direct = dir_light.diffuse.rgb * max(dot(normal, sun), 0.0) * shadow_factor;
    var specular = direct * dir_light.specular.rgb * highlight(normal, view, sun, gloss);
    var local = vec3<f32>(0.0);
    for (var i = 0u; i < dir_light.point_count.x; i++) {
        let light = dir_light.points[i];
        let delta = light.position_inv_radius_sq.xyz - world;
        let dist_sq = dot(delta, delta);
        let range_sq = dist_sq * light.position_inv_radius_sq.w;
        if (range_sq >= 1.0) {
            continue;
        }
        let direction = delta * inverseSqrt(max(dist_sq, 1e-6));
        let cosine = max(dot(normal, direction), 0.0);
        if cosine <= 0.0 { continue; }
        var lit = 1.0;
        if i < dir_light.point_count.y {
            // Move the receiver about one texel along its normal at grazing angles.
            let offset = normal * (0.004 * sqrt(dist_sq) * (1.0 - cosine));
            lit = point_visibility(i, offset - delta, light.position_inv_radius_sq.w);
        }
        let irradiance = light.radiance.rgb * (lit * cosine * point_attenuation(dist_sq, range_sq));
        local += irradiance;
        specular += irradiance * highlight(normal, view, direction, gloss);
    }
    let eyes = dir_light.eye_direction_strength;
    var fill = vec3<f32>(0.0);
    if (eyes.w > 0.0 && dot(normal, eyes.xyz) > 0.0) {
        let visible = eye_visibility(world, dir_light.eye_view_proj, true);
        fill = dir_light.eye_color.rgb * (eyes.w * dot(normal, eyes.xyz) * visible);
        specular += fill * highlight(normal, view, eyes.xyz, gloss);
    }
    let diffuse = ambient_light(normal) * visibility + direct + local + fill;
    var color = diffuse * base + specular * reflectance;
    if selection_pulse > 0.0 {
        let rim = 1.0 - clamp(dot(normal, view), 0.0, 1.0);
        let fresnel = 0.1 + rim * rim * rim;
        color += fresnel * vec3<f32>(2.0, 0.0, 3.5) * selection_pulse;
    }
    return color;
}

fn ambient_visibility(position: vec4<f32>, normal: vec3<f32>) -> f32 {
    let strength = camera.ao_params.x;
    let radius = camera.ao_params.y;
    let bias = camera.ao_params.z;
    if (strength <= 0.0 || radius <= bias) {
        return 1.0;
    }
    let dims = vec2<f32>(textureDimensions(ao_depth));
    let slopes = vec2<f32>(camera.inv_proj[0].x, camera.inv_proj[1].y);
    let radius_px = radius * position.w * dims.y * 0.5 / slopes.y;
    // Distant surfaces have too few distinct pixels for the spiral. Fade
    // before depth rounding and repeated taps become visible as speckles.
    let footprint = smoothstep(4.0, 12.0, radius_px);
    if (footprint <= 0.0) {
        return 1.0;
    }

    // Convert pixel offsets into view-space ray slopes. Screen Y points down.
    let step_xy = vec2<f32>(2.0, -2.0) * slopes / dims;
    let ray = vec3<f32>((position.xy - dims * 0.5) * step_xy, -1.0);
    let center = ray / position.w;
    let projected = camera.view_proj * vec4<f32>(normal, 0.0);
    let n = normalize(vec3<f32>(projected.xy * slopes, -projected.w));

    // A fixed golden-angle spiral keeps the pattern stable between frames.
    const count = 24;
    var dir = vec2<f32>(1.0, 0.0);
    var blocked = 0.0;
    for (var i = 0; i < count; i++) {
        let offset = round(dir * (radius_px * (f32(i) + 0.5) / f32(count)));
        dir = mat2x2<f32>(-0.73737, 0.67549, -0.67549, -0.73737) * dir;
        // Stored depth and reciprocal clip W can disagree at the same pixel.
        if (all(offset == vec2<f32>(0.0))) {
            continue;
        }
        let pixel = position.xy + offset;
        if (any(pixel < vec2<f32>(0.0)) || any(pixel >= dims)) {
            continue;
        }
        let z = textureLoad(ao_depth, vec2<i32>(pixel), 0);
        if (z >= 1.0) {
            continue;
        }
        let depth = 1.0 / (camera.inv_proj[2].w * z + camera.inv_proj[3].w);
        let delta = (ray + vec3<f32>(offset * step_xy, 0.0)) * depth - center;
        let dist2 = dot(delta, delta);
        let cosine = max(dot(n, delta) - bias, 0.0) * inverseSqrt(max(dist2, 1e-8));
        blocked += cosine * (1.0 - smoothstep(0.0, radius * radius, dist2));
    }
    // Keep some sky fill even where several surfaces meet.
    return 1.0 - footprint * min(0.8, strength * 2.0 * blocked / f32(count));
}

fn ambient_light(n: vec3<f32>) -> vec3<f32> {
    let pole = select(dir_light.ambient_ground.rgb, dir_light.ambient_sky.rgb, n.y >= 0.0);
    let manual = mix(dir_light.ambient_horizon.rgb, pole, abs(n.y));
    let blend = dir_light.ibl_params.x;
    if (blend == 0.0) {
        return manual;
    }

    // World-space diffuse irradiance divided by pi. Clamp negative SH ringing.
    let sh = dir_light.diffuse_sh;
    let sky = sh[0].rgb + sh[1].rgb * n.x + sh[2].rgb * n.y + sh[3].rgb * n.z
        + sh[4].rgb * (n.x * n.y) + sh[5].rgb * (n.y * n.z) + sh[6].rgb * (n.z * n.x)
        + sh[7].rgb * (n.x * n.x - n.y * n.y) + sh[8].rgb * (3.0 * n.z * n.z - 1.0);
    return mix(manual, max(sky, vec3<f32>(0.0)) * dir_light.ibl_params.y, blend);
}
