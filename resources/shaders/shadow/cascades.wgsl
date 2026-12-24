// All shadow receivers use the same view-depth splits and overlap bands.
// Surfaces use 3x3 PCF. Fog takes one jittered sample per layer and reprojects it.
fn layer_visibility(world: vec3<f32>, layer: u32, bias: f32, filtered: bool) -> f32 {
    let p = camera.light_view_proj[layer] * vec4<f32>(world, 1.0);
    return projected_visibility(p, layer, bias * camera.cascade_bias[layer], filtered);
}

fn eye_visibility(world: vec3<f32>, matrix: mat4x4<f32>, filtered: bool) -> f32 {
    return projected_visibility(matrix * vec4<f32>(world, 1.0), 3u, 0.0007, filtered);
}

fn projected_visibility(p: vec4<f32>, layer: u32, bias: f32, filtered: bool) -> f32 {
    let uv = p.xy * vec2<f32>(0.5, -0.5) + 0.5;
    if any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0)) || p.z < 0.0 || p.z > 1.0 {
        return 1.0;
    }
    let dims = textureDimensions(shadow_map, 0);
    let pixel = vec2<i32>(uv * vec2<f32>(dims));
    let receiver = p.z - bias;
    if !filtered {
        return select(0.0, 1.0, receiver <= textureLoad(shadow_map, pixel, i32(layer), 0));
    }
    var sum = 0.0;
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            let tap = clamp(pixel + vec2<i32>(x, y), vec2<i32>(0), vec2<i32>(dims) - 1);
            sum += select(0.0, 1.0, receiver <= textureLoad(shadow_map, tap, i32(layer), 0));
        }
    }
    return sum / 9.0;
}

fn shadow_visibility(world: vec3<f32>, depth: f32, bias: f32, filtered: bool) -> f32 {
    let ends = camera.cascade_ends;
    if depth >= ends.z { return 1.0; }
    let layer = select(0u, 1u, depth >= ends.x) + select(0u, 1u, depth >= ends.y);
    let lit = layer_visibility(world, layer, bias, filtered);
    let blend = smoothstep(ends[layer] * ends.w, ends[layer], depth);
    if blend <= 0.0 { return lit; }
    var next = 1.0;
    if layer < 2u {
        next = layer_visibility(world, layer + 1u, bias, filtered);
    }
    return mix(lit, next, blend);
}
