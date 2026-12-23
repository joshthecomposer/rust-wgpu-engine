@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var shadow_depth: texture_depth_2d;
@group(0) @binding(2) var output_volume: texture_storage_3d<rgba16float, write>;

// Each thread marches one column, accumulating lit and occluded fog separately.
@compute @workgroup_size(8, 8)
fn integrate(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(output_volume);
    if any(id.xy >= size.xy) { return; }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size.xy);
    let ndc = uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    let world = camera.inv_view_proj * vec4<f32>(ndc, 1.0, 1.0);
    let ray = normalize(world.xyz - camera.eye_start.xyz * world.w);
    let origin = camera.eye_start.xyz + ray * camera.eye_start.w;
    let light_origin = camera.light_view_proj * vec4<f32>(origin, 1.0);
    let light_ray = camera.light_view_proj * vec4<f32>(ray, 0.0);
    let dims = vec2<f32>(textureDimensions(shadow_depth, 0));
    var weights = vec2<f32>(0.0);
    var previous = 0.0;
    var transmission = 1.0;
    textureStore(output_volume, vec3<u32>(id.xy, 0u), vec4<f32>(0.0));
    for (var i = 1u; i < size.z; i++) {
        let t = f32(i) / f32(size.z - 1u);
        let span = camera.fog_height.w * t * t;
        let next_transmission = fog_transmission(ray, span);
        let p = light_origin.xyz + light_ray.xyz * ((previous + span) * 0.5);
        let shadow_uv = p.xy * vec2<f32>(0.5, -0.5) + 0.5;
        let edge = min(shadow_uv, 1.0 - shadow_uv);
        let margin = min(min(edge.x, edge.y), min(p.z, 1.0 - p.z));
        if margin > 0.0 {
            let depth = textureLoad(shadow_depth, vec2<i32>(shadow_uv * dims), 0);
            let lit = select(0.0, 1.0, p.z <= depth + 0.0005);
            let fade = smoothstep(0.0, 0.06, margin);
            weights += vec2<f32>(lit, 1.0 - lit) * fade * max(transmission - next_transmission, 0.0);
        }
        textureStore(output_volume, vec3<u32>(id.xy, i), vec4<f32>(weights, 0.0, 0.0));
        previous = span;
        transmission = next_transmission;
    }
}
