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
    ibl_params: vec4<f32>, // blend, intensity, padding
    diffuse_sh: array<vec4<f32>, 9>,
    point_count: vec4<u32>,
    points: array<PointLightUniform, 16>,
}

fn point_irradiance(world_position: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    var total = vec3<f32>(0.0);
    for (var i = 0u; i < dir_light.point_count.x; i++) {
        let light = dir_light.points[i];
        let delta = light.position_inv_radius_sq.xyz - world_position;
        let dist_sq = dot(delta, delta);
        let range_sq = dist_sq * light.position_inv_radius_sq.w;
        if (range_sq >= 1.0) {
            continue;
        }
        let cosine = max(dot(normal, delta), 0.0) * inverseSqrt(max(dist_sq, 1e-6));
        // Soften the core and fade smoothly to zero at the edge of the light.
        let fade = 1.0 - range_sq * range_sq;
        total += light.radiance.rgb * (cosine * fade * fade / (1.0 + dist_sq));
    }
    return total;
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
