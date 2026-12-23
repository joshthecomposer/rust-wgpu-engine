use std::mem::size_of;

use crate::{
    entity_manager::EntityManager,
    enums_types::{InstanceUniform, Transform},
    wgpu_backend::{
        model::{DrawDepthOnly, DrawModel, Model},
        pipelines::{
            create_render_pipeline,
            shared::{self, SharedLayouts},
        },
        vertex::Vertex,
    },
};

const MAX_STATIC_INSTANCES: u64 = 10_000;

pub struct StaticBatch<'a> {
    pub model: &'a Model,
    pub byte_offset: wgpu::BufferAddress,
    pub instance_count: u32,
}

pub struct StaticModelResources {
    pub pipeline: wgpu::RenderPipeline,
    pub ao_depth_pipeline: wgpu::RenderPipeline,
    pub instance_buffer: wgpu::Buffer,
}

impl StaticModelResources {
    pub fn prepare<'a>(
        &self,
        queue: &wgpu::Queue,
        em: &EntityManager,
        assets: &'a crate::world::WorldAssets,
        render_gizmos: bool,
        alpha: f32,
        scratch: &mut Vec<InstanceUniform>,
        out: &mut Vec<StaticBatch<'a>>,
    ) {
        scratch.clear();
        out.clear();

        let stride = size_of::<InstanceUniform>() as wgpu::BufferAddress;
        let mut offset: wgpu::BufferAddress = 0;

        // Both the shadow and scene passes consume these batches.
        let hidden_model = if render_gizmos {
            None
        } else {
            assets.projectile_model_id()
        };
        for (model_id, transforms) in em.static_batches(hidden_model) {
            let asset = assets.model(model_id);
            let model = &asset.model;
            let batch_start = scratch.len();
            for (prev, curr) in transforms {
                let mut instance = Transform::interpolated(prev, curr, alpha).to_instance_uniform();
                instance.emissive_strength = asset.emissive_strength;
                scratch.push(instance);
            }
            let count = scratch.len() - batch_start;
            if count == 0 {
                continue;
            }

            let bytes = bytemuck::cast_slice(&scratch[batch_start..]);
            let batch_bytes = bytes.len() as wgpu::BufferAddress;

            debug_assert!(
                offset + batch_bytes <= self.instance_buffer.size(),
                "instance_buffer too small"
            );

            queue.write_buffer(&self.instance_buffer, offset, bytes);

            out.push(StaticBatch {
                model,
                byte_offset: offset,
                instance_count: count as u32,
            });

            offset += count as wgpu::BufferAddress * stride;
        }
    }

    pub fn draw_prepared<'a>(
        &self,
        rp: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        batches: &[StaticBatch<'a>],
        lit_pass: bool,
    ) {
        let stride = size_of::<InstanceUniform>() as wgpu::BufferAddress;
        rp.set_pipeline(pipeline);

        for batch in batches {
            let end = batch.byte_offset + batch.instance_count as wgpu::BufferAddress * stride;
            rp.set_vertex_buffer(1, self.instance_buffer.slice(batch.byte_offset..end));

            if lit_pass {
                rp.draw_model_instanced(batch.model, 0..batch.instance_count);
            } else {
                rp.draw_model_depth_only(batch.model, 0..batch.instance_count);
            }
        }
    }
}

pub fn build(
    device: &wgpu::Device,
    shared: &SharedLayouts,
    scene_format: wgpu::TextureFormat,
    bright_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
) -> StaticModelResources {
    let shader_wgsl: &str = concat!(
        include_str!("../../../resources/shaders/atmosphere.wgsl"),
        include_str!("../../../resources/shaders/lights.wgsl"),
        include_str!("../../../resources/shaders/fog.wgsl"),
        include_str!("../../../resources/shaders/model/lighting.wgsl"),
        include_str!("../../../resources/shaders/model/static_model.wgsl"),
    );

    let shader = wgpu::ShaderModuleDescriptor {
        label: Some("Static Model Shader"),
        source: wgpu::ShaderSource::Wgsl(shader_wgsl.into()),
    };

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Static Model Pipeline Layout"),
        bind_group_layouts: &[
            Some(&shared.material),
            Some(&shared.camera),
            Some(&shared.dir_light),
        ],
        immediate_size: 0,
    });

    // Omit the lighting group while writing its depth texture.
    let depth_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Static AO depth layout"),
        bind_group_layouts: &[Some(&shared.material), Some(&shared.camera)],
        immediate_size: 0,
    });
    let ao_depth_pipeline = super::create_depth_only_pipeline(
        device,
        &depth_layout,
        depth_format,
        &[Vertex::desc(), InstanceUniform::desc()],
        shader.clone(),
        Some("Static AO depth"),
        Some(wgpu::Face::Back),
        Some("fs_depth"),
    );

    let scene_targets = shared::scene_color_targets(scene_format, bright_format);

    let pipeline = create_render_pipeline(
        device,
        &pipeline_layout,
        &scene_targets,
        Some(depth_format),
        &[Vertex::desc(), InstanceUniform::desc()],
        shader,
        Some("Static Model Pipeline"),
        Some(wgpu::CompareFunction::Less),
        Some(wgpu::Face::Back),
        Some(true),
    );

    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("static_instance_buffer"),
        size: MAX_STATIC_INSTANCES * size_of::<InstanceUniform>() as wgpu::BufferAddress,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
        mapped_at_creation: false,
    });

    StaticModelResources {
        pipeline,
        ao_depth_pipeline,
        instance_buffer,
    }
}
