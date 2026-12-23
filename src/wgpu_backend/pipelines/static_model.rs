use std::mem::size_of;

use crate::{
    entity_manager::EntityManager,
    lights::{PointShadow, MAX_POINT_SHADOWS},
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
        lights: &crate::lights::Lights,
        render_gizmos: bool,
        alpha: f32,
        selection_pulse: f32,
        scratch: &mut Vec<InstanceUniform>,
        out: &mut Vec<StaticBatch<'a>>,
        shadows: &[PointShadow],
        casters: &mut [Vec<StaticBatch<'a>>; MAX_POINT_SHADOWS],
    ) {
        scratch.clear();
        out.clear();

        let stride = size_of::<InstanceUniform>() as wgpu::BufferAddress;
        let mut nearby: [Vec<InstanceUniform>; MAX_POINT_SHADOWS] = Default::default();

        let fog = if lights.is_day() { lights.day_fog } else { lights.night_fog };
        let velocity = fog.wind_velocity();
        let wind = velocity / (3.0 + velocity.length());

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
            for (id, prev, curr) in transforms {
                let transform = Transform::interpolated(prev, curr, alpha);
                let mut instance = transform.to_instance_uniform();
                if let Some(plant) = asset.vegetation {
                    // Two waves with integer frequencies repeat across the 64 m wrap.
                    // Sample once per plant so all its vertices follow the same gust.
                    let pos = glam::vec2(transform.position.x, transform.position.z);
                    let phase = (pos - lights.wind_offset) * (std::f32::consts::TAU / 64.0);
                    let broad = phase.dot(glam::vec2(7.0, 3.0)).sin();
                    let ripple = phase.dot(glam::vec2(-5.0, 13.0)).sin();
                    let gust = wind * (0.62 + 0.32 * broad + 0.18 * ripple)
                        + wind.perp() * (0.12 * ripple);
                    let bend = gust * (plant.bend_per_height * transform.scale.y.abs());
                    instance.bend = [bend.x, bend.y, plant.base_y];
                }
                instance.emissive_strength = asset.emissive_strength;
                if id.is_some_and(|id| em.selected.contains(&id)) {
                    instance.selection_pulse = selection_pulse;
                }
                if let Some(id) = id.filter(|_| asset.emissive_strength > 0.0) {
                    if let Some(light) = em.point_lights.get(id) {
                        instance.emissive_strength *=
                            light.effect_fraction(lights.elapsed_seconds, id);
                    }
                }
                scratch.push(instance);
                for (light, instances) in shadows.iter().zip(&mut nearby) {
                    // Compact each light's casters once for all six faces.
                    let mut radius = asset.local_radius * transform.scale.abs().max_element();
                    if asset.vegetation.is_some() {
                        radius += glam::vec2(instance.bend[0], instance.bend[1]).length()
                            * (asset.local_radius - instance.bend[2]).max(0.0).powi(2);
                    }
                    if id != Some(light.owner)
                        && transform.position.distance_squared(light.position)
                            <= (light.radius + radius).powi(2)
                    {
                        instances.push(instance);
                    }
                }
            }
            let count = scratch.len() - batch_start;
            if count == 0 {
                continue;
            }

            out.push(StaticBatch {
                model,
                byte_offset: batch_start as u64 * stride,
                instance_count: count as u32,
            });
            for (instances, batches) in nearby.iter_mut().zip(casters.iter_mut()) {
                if !instances.is_empty() {
                    batches.push(StaticBatch {
                        model,
                        byte_offset: scratch.len() as u64 * stride,
                        instance_count: instances.len() as u32,
                    });
                    scratch.append(instances);
                }
            }
        }
        if !scratch.is_empty() {
            queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(scratch));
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
        include_str!("../../../resources/shaders/shadow/cascades.wgsl"),
        include_str!("../../../resources/shaders/lights.wgsl"),
        include_str!("../../../resources/shaders/fog.wgsl"),
        include_str!("../../../resources/shaders/model/lighting.wgsl"),
        include_str!("../../../resources/shaders/vegetation.wgsl"),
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
        size: MAX_STATIC_INSTANCES * (1 + MAX_POINT_SHADOWS as u64) * size_of::<InstanceUniform>() as wgpu::BufferAddress,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
        mapped_at_creation: false,
    });

    StaticModelResources {
        pipeline,
        ao_depth_pipeline,
        instance_buffer,
    }
}
