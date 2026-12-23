// XY is the world XZ displacement per squared local height. Z anchors the
// original base of the mesh, including after the upper part has been cut.
fn bent_position(model: mat4x4<f32>, position: vec3<f32>, bend: vec3<f32>) -> vec4<f32> {
    let world = model * vec4<f32>(position, 1.0);
    let h = max(position.y - bend.z, 0.0);
    return world + vec4<f32>(bend.x, 0.0, bend.y, 0.0) * (h * h);
}
