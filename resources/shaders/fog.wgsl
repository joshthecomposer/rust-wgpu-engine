fn ray_fog(ray: vec3<f32>, distance_to_surface: f32) -> Fog {
    let span = max(distance_to_surface - camera.eye_start.w, 0.0);
    let transmission = fog_transmission(ray, span);
    let opacity = 1.0 - transmission;
    let alignment = clamp(dot(ray, camera.light_direction_power.xyz), -1.0, 1.0);
    let halo = pow(max(alignment, 0.0), camera.light_direction_power.w);
    var scattering = camera.fog_color_density.rgb * opacity;
    var blocked = 0.0;
    if camera.fog_height.w > 0.0 && span > 0.0 {
        let clip = camera.view_proj * vec4<f32>(ray, 0.0);
        let uv = clip.xy / max(clip.w, 0.00001) * vec2<f32>(0.5, -0.5) + 0.5;
        // Slice zero is empty. Sample between the two enclosing slice boundaries.
        let depth = f32(textureDimensions(shaft_volume, 0).z);
        let t = sqrt(saturate(span / camera.fog_height.w));
        let z = (t * (depth - 1.0) + 0.5) / depth;
        let weights = textureSampleLevel(shaft_volume, shaft_sampler, vec3<f32>(uv, z), 0.0).rg;
        let g = camera.shafts.w;
        let phase = (1.0 - g*g) / (12.566371 * pow(1.0 + g*g - 2.0*g*alignment, 1.5));
        scattering += camera.shafts.rgb * phase * min(weights.x, opacity);
        blocked = min(weights.y, opacity) * camera.scattering.w;
    }
    return Fog(scattering + camera.scattering.rgb * halo * (opacity - blocked), transmission);
}

fn world_fog(position: vec3<f32>) -> Fog {
    let offset = position - camera.eye_start.xyz;
    let dist = length(offset);
    return ray_fog(offset / max(dist, 0.0001), dist);
}

fn apply_fog(color: vec4<f32>, fog: Fog) -> vec4<f32> {
    return vec4<f32>(fog.inscattering + color.rgb * fog.transmittance, color.a);
}
