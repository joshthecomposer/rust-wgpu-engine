fn ray_fog(ray: vec3<f32>, distance_to_surface: f32) -> Fog {
    let span = max(distance_to_surface - camera.eye_start.w, 0.0);
    var scattering = vec3<f32>(0.0);
    var transmission = 1.0;
    if camera.fog_height.w > 0.0 && span > 0.0 {
        let clip = camera.view_proj * vec4<f32>(ray, 0.0);
        let uv = clip.xy / max(clip.w, 0.00001) * vec2<f32>(0.5, -0.5) + 0.5;
        // Slice zero is empty. Sample between the two enclosing slice boundaries.
        let depth = f32(textureDimensions(shaft_volume, 0).z);
        let t = sqrt(saturate(span / camera.fog_height.w));
        let z = (t * (depth - 1.0) + 0.5) / depth;
        let volume = textureSampleLevel(shaft_volume, shaft_sampler, vec3<f32>(uv, z), 0.0);
        scattering = volume.rgb;
        transmission = volume.a;
    }
    // Only the part beyond the froxel grid still needs analytic height fog.
    if span > camera.fog_height.w {
        let start = camera.eye_start.w + camera.fog_height.w;
        let beyond = exp(-fog_optical_depth(ray, start, span - camera.fog_height.w));
        let alignment = saturate(dot(ray, camera.light_direction_power.xyz));
        let halo = pow(alignment, camera.light_direction_power.w);
        scattering += camera.scattering.rgb * halo * transmission * (1.0 - beyond);
        transmission *= beyond;
    }
    return Fog(scattering + camera.fog_color_density.rgb * (1.0 - transmission), transmission);
}

fn world_fog(position: vec3<f32>) -> Fog {
    let offset = position - camera.eye_start.xyz;
    let dist = length(offset);
    return ray_fog(offset / max(dist, 0.0001), dist);
}

fn apply_fog(color: vec4<f32>, fog: Fog) -> vec4<f32> {
    return vec4<f32>(fog.inscattering + color.rgb * fog.transmittance, color.a);
}
