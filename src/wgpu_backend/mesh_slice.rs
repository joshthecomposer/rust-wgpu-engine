use super::{model::Model, vertex::Vertex};
use glam::{Vec2, Vec3};
use wgpu::util::DeviceExt;

/// Split a static, open mesh at the midpoint of its local Y bounds.
/// Both pieces retain the original origin so they line up at separation.
pub fn halve(device: &wgpu::Device, source: &Model) -> (Model, Model, Vec3) {
    let (min, max) = bounds(&source.vertices);
    let height = (min.y + max.y) * 0.5;
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    for indices in source.indices.chunks_exact(3) {
        let triangle = [indices[0], indices[1], indices[2]].map(|i| source.vertices[i as usize]);
        if triangle.iter().all(|v| v.position[1] <= height) {
            lower.extend(triangle);
        } else if triangle.iter().all(|v| v.position[1] >= height) {
            upper.extend(triangle);
        } else {
            clip(triangle, height, false, &mut lower);
            clip(triangle, height, true, &mut upper);
        }
    }
    let (min, max) = bounds(&upper);
    (
        upload(device, source, lower),
        upload(device, source, upper),
        (min + max) * 0.5,
    )
}

fn bounds(vertices: &[Vertex]) -> (Vec3, Vec3) {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for v in vertices {
        min = min.min(v.position.into());
        max = max.max(v.position.into());
    }
    (min, max)
}

fn clip(triangle: [Vertex; 3], height: f32, above: bool, out: &mut Vec<Vertex>) {
    // Walk in winding order, then triangulate the resulting triangle or quad.
    let mut polygon = [triangle[0]; 4];
    let mut count = 0;
    let mut a = triangle[2];
    for b in triangle {
        let da = a.position[1] - height;
        let db = b.position[1] - height;
        if da * db < 0.0 {
            let t = da / (da - db);
            polygon[count] = Vertex {
                position: Vec3::from(a.position).lerp(b.position.into(), t).to_array(),
                normal: Vec3::from(a.normal)
                    .lerp(b.normal.into(), t)
                    .normalize_or_zero()
                    .to_array(),
                uv: Vec2::from(a.uv).lerp(b.uv.into(), t).to_array(),
                ..a
            };
            count += 1;
        }
        if db == 0.0 || (db > 0.0) == above {
            polygon[count] = b;
            count += 1;
        }
        a = b;
    }
    for i in 2..count {
        out.extend([polygon[0], polygon[i - 1], polygon[i]]);
    }
}

fn upload(device: &wgpu::Device, source: &Model, vertices: Vec<Vertex>) -> Model {
    let num_elements = vertices.len() as u32;
    let indices: Vec<_> = (0..num_elements).collect();
    Model {
        vertex_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sliced vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }),
        index_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sliced indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        }),
        vertices,
        indices,
        num_elements,
        material: source.material.clone(),
        directory: source.directory.clone(),
        full_path: source.full_path.clone(),
    }
}
