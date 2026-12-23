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
            let distances = triangle.map(|v| v.position[1] - height);
            clip(triangle, distances, false, None, &mut lower);
            clip(triangle, distances, true, None, &mut upper);
        }
    }
    let (min, max) = bounds(&upper);
    (
        upload(device, source, lower),
        upload(device, source, upper),
        (min + max) * 0.5,
    )
}

pub(crate) fn bounds(vertices: &[Vertex]) -> (Vec3, Vec3) {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for v in vertices {
        min = min.min(v.position.into());
        max = max.max(v.position.into());
    }
    (min, max)
}

// Cut where the two sides have equal skinning influence. Keep both halves
// in one draw, but never let a triangle follow both rigid bodies.
pub fn split_skin(
    device: &wgpu::Device,
    source: &Model,
    head: i32,
    neck: i32,
    belongs_to_head: impl Fn(i32) -> bool,
) -> Option<Model> {
    let mut vertices = Vec::with_capacity(source.indices.len());
    let mut boundary = Vec::new();
    let mut has_head = false;
    for indices in source.indices.chunks_exact(3) {
        let triangle = [indices[0], indices[1], indices[2]].map(|i| source.vertices[i as usize]);
        let distances = triangle.map(|v| {
            let mut balance = 0.0;
            for (id, weight) in v.bone_ids.into_iter().zip(v.bone_weights) {
                if id >= 0 {
                    balance += if belongs_to_head(id) { weight } else { -weight };
                }
            }
            balance
        });
        let mut body = triangle;
        for (v, distance) in body.iter_mut().zip(distances) {
            if distance == 0.0 && v.bone_ids.iter().any(|&id| belongs_to_head(id)) {
                bind_to(v, neck);
            }
            for id in &mut v.bone_ids {
                if belongs_to_head(*id) {
                    *id = neck;
                }
            }
        }
        if distances.iter().all(|d| *d <= 0.0) {
            vertices.extend(body);
            continue;
        }
        has_head = true;
        if distances.iter().any(|d| *d < 0.0) {
            clip(body, distances, false, Some(neck), &mut vertices);
        }
        let mut detached = triangle;
        for v in &mut detached {
            bind_to(v, head);
        }
        if let Some(edge) = clip(detached, distances, true, Some(head), &mut vertices) {
            boundary.push(edge);
        }
    }
    // The head's exposed edge runs in the direction needed by the neck cap.
    for [center, a, b] in crate::mesh_cap::triangle_fans(&boundary) {
        let normal = (a - center).cross(b - center).normalize();
        for (bone, face, n) in [
            (neck, [center, a, b], normal),
            (head, [center, b, a], -normal),
        ] {
            for p in face {
                let mut v = Vertex::boneless(p, n);
                bind_to(&mut v, bone);
                // Reserved unused influence marks opaque cut flesh in animated_model.wgsl.
                v.bone_ids[3] = -2;
                vertices.push(v);
            }
        }
    }
    has_head.then(|| upload(device, source, vertices))
}

fn bind_to(v: &mut Vertex, bone: i32) {
    v.bone_ids.fill(-1);
    v.bone_ids[0] = bone;
    v.bone_weights.fill(0.0);
    v.bone_weights[0] = 1.0;
}

fn clip(
    triangle: [Vertex; 3],
    distances: [f32; 3],
    above: bool,
    seam_bone: Option<i32>,
    out: &mut Vec<Vertex>,
) -> Option<[Vec3; 2]> {
    // Walk in winding order, then triangulate the resulting triangle or quad.
    let mut polygon = [triangle[0]; 4];
    let mut on_cut = [false; 4];
    let mut count = 0;
    let mut a = triangle[2];
    let mut da = distances[2];
    for (b, db) in triangle.into_iter().zip(distances) {
        if da * db < 0.0 {
            // Order skin intersections consistently across reversed edges.
            // Static cuts retain the original interpolation and attributes.
            let (a, b, da, db) = if seam_bone.is_some() && da > 0.0 {
                (b, a, db, da)
            } else {
                (a, b, da, db)
            };
            let t = da / (da - db);
            on_cut[count] = true;
            polygon[count] = Vertex {
                position: Vec3::from(a.position).lerp(b.position.into(), t).to_array(),
                normal: Vec3::from(a.normal)
                    .lerp(b.normal.into(), t)
                    .normalize_or_zero()
                    .to_array(),
                uv: Vec2::from(a.uv).lerp(b.uv.into(), t).to_array(),
                ..a
            };
            if let Some(bone) = seam_bone {
                bind_to(&mut polygon[count], bone);
            }
            count += 1;
        }
        if db == 0.0 || (db > 0.0) == above {
            on_cut[count] = db == 0.0;
            polygon[count] = b;
            count += 1;
        }
        a = b;
        da = db;
    }
    for i in 2..count {
        out.extend([polygon[0], polygon[i - 1], polygon[i]]);
    }
    if seam_bone.is_none() || !above {
        return None;
    }
    // Include cuts passing exactly through source vertices or along an edge.
    for i in 0..count {
        let j = (i + 1) % count;
        if on_cut[i] && on_cut[j] {
            return Some([polygon[i].position.into(), polygon[j].position.into()]);
        }
    }
    None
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
