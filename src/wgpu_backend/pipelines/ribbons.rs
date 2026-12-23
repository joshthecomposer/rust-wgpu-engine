use super::{create_render_pipeline, effect_targets, shared::SharedLayouts};
use crate::ribbon_trails::{RibbonTrails, Sample};
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
    bloom: f32,
}

pub struct RibbonRenderer {
    pipeline: wgpu::RenderPipeline,
    vertices: Vec<Vertex>,
    buffer: Option<wgpu::Buffer>,
}

impl RibbonRenderer {
    pub fn new(
        device: &wgpu::Device,
        shared: &SharedLayouts,
        scene: wgpu::TextureFormat,
        bright: wgpu::TextureFormat,
        depth: wgpu::TextureFormat,
    ) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Ribbon layout"),
            bind_group_layouts: &[Some(&shared.camera)],
            immediate_size: 0,
        });
        let shader = wgpu::ShaderModuleDescriptor {
            label: Some("Ribbon shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../../../resources/shaders/atmosphere.wgsl"),
                    include_str!("../../../resources/shaders/fog.wgsl"),
                    include_str!("../../../resources/shaders/ribbons.wgsl"),
                )
                .into(),
            ),
        };
        let vertices = wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4, 3 => Float32],
        };
        let pipeline = create_render_pipeline(
            device,
            &layout,
            &effect_targets(scene, bright),
            Some(depth),
            &[vertices],
            shader,
            Some("Weapon ribbons"),
            Some(wgpu::CompareFunction::Less),
            None,
            Some(false),
        );
        Self {
            pipeline,
            vertices: Vec::new(),
            buffer: None,
        }
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        trails: &RibbonTrails,
        alpha: f32,
    ) {
        self.vertices.clear();
        trails.for_each_segment(alpha, |a, b, style| {
            let edge = |s: Sample, v: f32| Vertex {
                position: s.base.lerp(s.tip, v).to_array(),
                uv: [
                    (1.0 - s.age / style.lifetime)
                        .max(0.0)
                        .powf(style.fade_power),
                    v,
                ],
                color: style.color.to_array(),
                bloom: if style.has_bloom { 1.0 } else { 0.0 },
            };
            let (a0, a1, b0, b1) = (edge(a, 0.0), edge(a, 1.0), edge(b, 0.0), edge(b, 1.0));
            self.vertices.extend([a0, a1, b0, b0, a1, b1]);
        });
        if self.vertices.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(&self.vertices);
        let size = bytes.len() as u64;
        if self
            .buffer
            .as_ref()
            .is_none_or(|buffer| buffer.size() < size)
        {
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Weapon ribbon vertices"),
                size: size.next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        queue.write_buffer(self.buffer.as_ref().unwrap(), 0, bytes);
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass, camera: &wgpu::BindGroup) {
        if self.vertices.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_vertex_buffer(0, self.buffer.as_ref().unwrap().slice(..));
        pass.draw(0..self.vertices.len() as u32, 0..1);
    }
}
