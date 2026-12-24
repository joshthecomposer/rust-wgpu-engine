// RGB is HDR emission, alpha is the opaque disk's coverage.
fn emissive_disk(ray: vec3<f32>, axis: vec3<f32>, radius: f32, color: vec3<f32>,
                 brightness: f32, halo: f32, width: f32) -> vec4<f32> {
    let separation = length(ray - axis);
    let pixel = max(0.5 * fwidth(separation), 0.000001);
    if (radius <= 0.0 || brightness <= 0.0) {
        return vec4<f32>(0.0);
    }
    let edge = separation - radius;
    let coverage = 1.0 - smoothstep(-pixel, pixel, edge);
    let falloff = max(edge, 0.0) / (radius * width);
    let corona = (1.0 - coverage) * halo * exp(-falloff);
    return vec4<f32>(color * (brightness * coverage + corona), coverage);
}
