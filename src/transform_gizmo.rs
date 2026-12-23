use crate::{camera::Camera, entity_manager::EntityManager};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};
use wgpu::util::DeviceExt;

const LENGTH_PX: f32 = 108.0;
const MAX_INSTANCES: usize = 10; // Three rings, three arrows, three planes and the center.
const RADIUS: f32 = 0.80;
const SEGMENTS: usize = 96;
const STROKE_PX: f32 = 8.0;
const HIT_PX: f32 = 10.0;
const HEAD: f32 = 0.74;
const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

#[derive(Clone, Copy)]
struct Handle {
    axis: Vec3,
    origin: Vec2,
    segment: Vec2,
    length: f32,
    depth_ratio: f32,
}

impl Handle {
    // Invert perspective division along the projected shaft. The tip and
    // pivot generally have different camera depths.
    fn offset(&self, cursor: Vec2) -> Option<f32> {
        let f = (cursor - self.origin).dot(self.segment) / self.segment.length_squared();
        let denom = self.depth_ratio + f * (1.0 - self.depth_ratio);
        // Stop before the vanishing point, where movement becomes unbounded.
        (denom > 0.1).then_some(self.length * f / denom)
    }

    fn hit_distance(&self, cursor: Vec2) -> Option<f32> {
        let t = ((cursor - self.origin).dot(self.segment) / self.segment.length_squared())
            .clamp(0.0, 1.0);
        let distance = cursor.distance(self.origin + t * self.segment);
        let tolerance = if t > 0.65 { 11.0 } else { 7.0 };
        (distance <= tolerance).then_some(distance)
    }
}

// The local ring lies in XZ. Positive rotation around +Y takes +X toward -Z.
fn circle(i: usize) -> Vec2 {
    let (sin, cos) = (i as f32 * std::f32::consts::TAU / SEGMENTS as f32).sin_cos();
    Vec2::new(cos, sin)
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Move(Vec3),
    Rotate(Vec3),
    Plane(Vec3),
    Screen,
}

// A square spans [-1, 1] in its own coordinates. Keep its projection fixed
// during a drag so the grabbed point stays under the cursor as the pivot moves.
#[derive(Clone, Copy)]
struct Square {
    tool: Tool,
    u: Vec3,
    v: Vec3,
    mvp: Mat4,
    inverse: Mat3,
}

impl Square {
    fn local(self, cursor: Vec2) -> Option<Vec2> {
        let p = self.inverse * cursor.extend(1.0);
        (p.z > 0.1).then(|| p.truncate() / p.z)
    }
}

enum Change {
    Translate(Vec3),
    Rotate(Quat),
}

enum Gesture {
    Slide {
        square: Square,
        start: Vec2,
    },
    Move {
        handle: Handle,
        start: f32,
    },
    Rotate {
        axis: Vec3,
        inverse: Mat3,
        start: f32,
    },
    EdgeOn {
        axis: Vec3,
        tangent: Vec2,
        start: Vec2,
    },
}

impl Gesture {
    fn tool(&self) -> Tool {
        match *self {
            Self::Slide { square, .. } => square.tool,
            Self::Move { handle, .. } => Tool::Move(handle.axis),
            Self::Rotate { axis, .. } | Self::EdgeOn { axis, .. } => Tool::Rotate(axis),
        }
    }

    fn delta(&self, cursor: Vec2) -> Option<Change> {
        Some(match *self {
            Self::Move { handle, start } => {
                Change::Translate(handle.axis * (handle.offset(cursor)? - start))
            }
            Self::Slide { square, start } => {
                let d = square.local(cursor)? - start;
                Change::Translate(square.u * d.x + square.v * d.y)
            }
            Self::Rotate {
                axis,
                inverse,
                start,
            } => Change::Rotate(Quat::from_axis_angle(
                axis,
                ring_angle(inverse, cursor)? - start,
            )),
            Self::EdgeOn {
                axis,
                tangent,
                start,
            } => {
                let angle = (cursor - start).dot(tangent) / (RADIUS * LENGTH_PX);
                Change::Rotate(Quat::from_axis_angle(axis, angle))
            }
        })
    }
}

fn ring_angle(inverse: Mat3, cursor: Vec2) -> Option<f32> {
    let local = inverse * cursor.extend(1.0);
    let point = local.truncate() / local.z;
    (local.z > 0.0 && point.length_squared() > 0.0025).then(|| point.y.atan2(point.x))
}

struct Frame {
    size: Vec2,
    length: f32,
    pivot: Vec3,
    vp: Mat4,
    handles: [Option<Handle>; 3],
    squares: [Option<Square>; 4],
}

impl Frame {
    fn new(em: &EntityManager, camera: &Camera, size: Vec2) -> Option<Self> {
        let pivot = em.transforms.get(*em.selected.last()?)?.position;
        let vp = camera.build_view_projection_matrix();
        let clip = vp * pivot.extend(1.0);
        if size.min_element() <= 0.0 || clip.w <= 0.0 || clip.z < 0.0 || clip.z > clip.w {
            return None;
        }
        let length = LENGTH_PX * 2.0 * clip.w / (size.y * camera.projection.y_axis.y);
        let pixels = size * Vec2::new(0.5, -0.5);
        let origin = size * 0.5 + pixels * clip.truncate().truncate() / clip.w;
        let mut handles = AXES.map(|axis| {
            let tip = clip + vp * (axis * length).extend(0.0);
            let segment = size * 0.5 + pixels * tip.truncate().truncate() / tip.w - origin;
            // An end-on arrow has no usable drag direction.
            (tip.w > 0.0 && tip.z >= 0.0 && segment.length() >= 12.0).then_some(Handle {
                axis,
                origin,
                segment,
                length,
                depth_ratio: tip.w / clip.w,
            })
        });
        // Draw nearer handles last in the depth-free pass.
        handles.sort_by(|a, b| {
            b.map_or(0.0, |h| h.depth_ratio)
                .total_cmp(&a.map_or(0.0, |h| h.depth_ratio))
        });
        let make_square = |tool, a: Vec3, b: Vec3| {
            let (center, half) = if tool == Tool::Screen {
                (pivot, 0.085)
            } else {
                (pivot + (a + b) * (0.30 * length), 0.15)
            };
            let u = a * (half * length);
            let v = b * (half * length);
            let mvp = vp
                * Mat4::from_cols(
                    u.extend(0.0),
                    v.extend(0.0),
                    u.cross(v).extend(0.0),
                    center.extend(1.0),
                );
            let projection = Self::pixel_projection(size, mvp.x_axis, mvp.y_axis, mvp.w_axis);
            // Suppress edge-on planes before the inverse becomes unstable.
            (projection.determinant().abs() > 0.20 * (half * LENGTH_PX).powi(2)).then(|| Square {
                tool,
                u,
                v,
                mvp,
                inverse: projection.inverse(),
            })
        };
        let view = camera.view.transpose();
        let squares = [
            make_square(Tool::Plane(Vec3::X), Vec3::Y, Vec3::Z),
            make_square(Tool::Plane(Vec3::Y), Vec3::X, Vec3::Z),
            make_square(Tool::Plane(Vec3::Z), Vec3::X, Vec3::Y),
            make_square(Tool::Screen, view.x_axis.truncate(), view.y_axis.truncate()),
        ];
        Some(Self {
            squares,
            size,
            length,
            pivot,
            vp,
            handles,
        })
    }

    fn mvp(&self, axis: Vec3) -> Mat4 {
        self.vp
            * Mat4::from_scale_rotation_translation(
                Vec3::splat(self.length),
                Quat::from_rotation_arc(Vec3::Y, axis),
                self.pivot,
            )
    }

    // Map plane coordinates to homogeneous pixels, including perspective.
    fn pixel_projection(size: Vec2, u: Vec4, v: Vec4, origin: Vec4) -> Mat3 {
        let screen = |p: Vec4| {
            Vec3::new((p.x + p.w) * size.x * 0.5, (p.w - p.y) * size.y * 0.5, p.w) / origin.w
        };
        Mat3::from_cols(screen(u), screen(v), screen(origin))
    }

    fn ring_projection(&self, axis: Vec3) -> Mat3 {
        let m = self.mvp(axis);
        Self::pixel_projection(self.size, m.x_axis * RADIUS, -m.z_axis * RADIUS, m.w_axis)
    }

    fn pick(&self, cursor: Vec2) -> Option<Gesture> {
        // Pick in reverse draw order so the topmost visible handle wins.
        for &square in self.squares.iter().rev().flatten() {
            if let Some(start) = square.local(cursor) {
                if start.abs().max_element() <= 1.0 {
                    return Some(Gesture::Slide { square, start });
                }
            }
        }
        if let Some((handle, _)) = self
            .handles
            .iter()
            .rev()
            .flatten()
            .filter_map(|h| Some((*h, h.hit_distance(cursor)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            return Some(Gesture::Move {
                handle,
                start: handle.offset(cursor)?,
            });
        }

        let mut best = HIT_PX;
        let mut hit = None;
        for axis in AXES {
            let projection = self.ring_projection(axis);
            let project = |i| {
                let p = projection * circle(i).extend(1.0);
                p.truncate() / p.z
            };
            let mut a = project(0);
            for i in 1..=SEGMENTS {
                let b = project(i);
                let line = b - a;
                let t = ((cursor - a).dot(line) / line.length_squared()).clamp(0.0, 1.0);
                let distance = cursor.distance(a + line * t);
                if distance <= best {
                    best = distance;
                    hit = Some((axis, projection, line));
                }
                a = b;
            }
        }
        let (axis, projection, line) = hit?;
        // Near edge-on the plane inverse is ill-conditioned. Use the
        // projected tangent at the grabbed segment for a stable linear drag.
        if projection.determinant().abs() < 0.16 * (RADIUS * LENGTH_PX).powi(2) {
            Some(Gesture::EdgeOn {
                axis,
                tangent: line.normalize(),
                start: cursor,
            })
        } else {
            let inverse = projection.inverse();
            Some(Gesture::Rotate {
                axis,
                inverse,
                start: ring_angle(inverse, cursor)?,
            })
        }
    }
}

struct Drag {
    gesture: Gesture,
    initial: Vec<(usize, Vec3, Quat)>,
}

pub struct TransformGizmo {
    drag: Option<Drag>,
    pipeline: wgpu::RenderPipeline,
    mesh: wgpu::Buffer,
    instances: wgpu::Buffer,
    ring_vertices: u32,
    square_start: u32,
    square_instance: u32,
    count: u32,
}

impl TransformGizmo {
    pub fn begin(&mut self, em: &EntityManager, camera: &Camera, size: Vec2, cursor: Vec2) -> bool {
        let Some(gesture) = Frame::new(em, camera, size).and_then(|f| f.pick(cursor)) else {
            return false;
        };
        let initial = em
            .selected
            .iter()
            .filter_map(|&id| {
                let t = em.transforms.get(id)?;
                Some((id, t.position, t.rotation))
            })
            .collect();
        self.drag = Some(Drag { gesture, initial });
        true
    }

    pub fn release(&mut self) -> bool {
        self.drag.take().is_some()
    }

    pub fn move_cursor(&mut self, em: &mut EntityManager, cursor: Vec2) {
        let Some(drag) = &self.drag else { return };
        if !em
            .selected
            .iter()
            .copied()
            .eq(drag.initial.iter().map(|p| p.0))
        {
            self.release();
            return;
        }
        let Some(delta) = drag.gesture.delta(cursor) else {
            return;
        };
        for &(id, position, rotation) in &drag.initial {
            let Some(t) = em.transforms.get_mut(id) else {
                continue;
            };
            let prev = em.prev_transforms.get_mut(id);
            match delta {
                Change::Translate(offset) => {
                    t.position = position + offset;
                    if let Some(prev) = prev {
                        prev.position = t.position;
                    }
                }
                Change::Rotate(turn) => {
                    // Pre-multiply for world axes. Each selected model spins in place.
                    let q = turn * rotation;
                    if q.length_squared() > 0.0 {
                        t.rotation = q.normalize();
                        if let Some(prev) = prev {
                            prev.rotation = t.rotation;
                        }
                    }
                }
            }
        }
    }

    pub fn prepare(
        &mut self,
        em: &EntityManager,
        camera: &Camera,
        size: Vec2,
        cursor: Option<Vec2>,
        queue: &wgpu::Queue,
    ) {
        self.count = 0;
        let Some(frame) = Frame::new(em, camera, size) else {
            self.release();
            return;
        };
        let highlight = self
            .drag
            .as_ref()
            .map(|d| d.gesture.tool())
            .or_else(|| cursor.and_then(|p| frame.pick(p)).map(|g| g.tool()));
        let mut data = [[0.0_f32; 20]; MAX_INSTANCES];
        let mut push = |tool, mvp: Mat4, color: Vec3| {
            let color = if highlight == Some(tool) {
                Vec3::new(1.0, 0.85, 0.0)
            } else {
                color
            };
            let instance = &mut data[self.count as usize];
            instance[..16].copy_from_slice(&mvp.to_cols_array());
            let opacity = if matches!(tool, Tool::Plane(_)) {
                0.85
            } else {
                1.0
            };
            instance[16..].copy_from_slice(&color.extend(opacity).to_array());
            self.count += 1;
        };
        let mut rings = AXES;
        rings.sort_by_key(|&axis| Some(Tool::Rotate(axis)) == highlight);
        for axis in rings {
            push(
                Tool::Rotate(axis),
                frame.mvp(axis),
                axis + Vec3::splat(0.025),
            );
        }
        for h in frame.handles.iter().flatten() {
            push(
                Tool::Move(h.axis),
                frame.mvp(h.axis),
                h.axis + Vec3::splat(0.025),
            );
        }
        self.square_instance = 3 + frame.handles.iter().flatten().count() as u32;
        for square in frame.squares.iter().flatten() {
            let color = if let Tool::Plane(normal) = square.tool {
                normal + Vec3::splat(0.08)
            } else {
                Vec3::ONE
            };
            push(square.tool, square.mvp, color);
        }
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&data));
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.mesh.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.draw(0..self.ring_vertices, 0..3);
        pass.draw(
            self.ring_vertices..self.square_start,
            3..self.square_instance,
        );
        pass.draw(
            self.square_start..self.square_start + 6,
            self.square_instance..self.count,
        );
    }

    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let mut vertices = ring_mesh();
        let ring_vertices = vertices.len() as u32;
        vertices.extend(arrow_mesh());
        let square_start = vertices.len() as u32;
        let a = Vec3::X + Vec3::Y;
        let b = Vec3::Y - Vec3::X;
        vertices.extend([a, b, -a, a, -a, -b]);
        let mesh = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Transform handles"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Transform instances"),
            size: MAX_INSTANCES as u64 * 80,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Transform gizmo"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../resources/shaders/transform_gizmo.wgsl").into(),
            ),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Transform gizmo"), layout: None,
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs_main"),
                buffers: &[
                    wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3] },
                    wgpu::VertexBufferLayout { array_stride: 80, step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4] },
                ], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
            multiview_mask: None, cache: None,
        });
        Self {
            pipeline,
            mesh,
            instances,
            ring_vertices,
            square_start,
            square_instance: 0,
            count: 0,
            drag: None,
        }
    }
}

// A unit arrow along +Y, instanced for each world axis.
fn arrow_mesh() -> Vec<Vec3> {
    const SIDES: usize = 24;
    let ring = |i: usize| {
        let (s, c) = (std::f32::consts::TAU * i as f32 / SIDES as f32).sin_cos();
        Vec3::new(c, 0.0, s)
    };
    let mut vertices = Vec::new();
    let base = Vec3::Y * HEAD;
    for i in 0..SIDES {
        let (a, b) = (ring(i), ring(i + 1));
        let (u, v) = (a * 0.029, b * 0.029);
        vertices.extend([Vec3::ZERO, u, v, u, base + u, v, v, base + u, base + v]);
        let (p, q) = (base + a * 0.085, base + b * 0.085);
        vertices.extend([base, p, q, p, Vec3::Y, q]);
    }
    vertices
}

// A tube keeps the stroke thick even when looking along the ring plane.
fn ring_mesh() -> Vec<Vec3> {
    const SIDES: usize = 8;
    let mut vertices = Vec::with_capacity(SEGMENTS * SIDES * 6);
    let point = |i, j: usize| {
        let radial = circle(i);
        let (s, c) = (j as f32 * std::f32::consts::TAU / SIDES as f32).sin_cos();
        let tube = STROKE_PX * 0.5 / LENGTH_PX;
        Vec3::new(radial.x, 0.0, -radial.y) * (RADIUS + c * tube) + Vec3::Y * (s * tube)
    };
    for i in 0..SEGMENTS {
        for j in 0..SIDES {
            let a = point(i, j);
            let b = point(i + 1, j);
            let c = point(i + 1, j + 1);
            let d = point(i, j + 1);
            vertices.extend([a, b, c, a, c, d]);
        }
    }
    vertices
}
