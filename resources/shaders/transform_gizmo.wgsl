struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
}

@vertex
fn vs_main(
    @location(0) position: vec3f,
    @location(1) x: vec4f,
    @location(2) y: vec4f,
    @location(3) z: vec4f,
    @location(4) translation: vec4f,
    @location(5) color: vec4f,
) -> VertexOutput {
    let mvp = mat4x4f(x, y, z, translation);
    return VertexOutput(mvp * vec4f(position, 1.0), color);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4f {
    return input.color;
}
