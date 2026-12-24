use wgpu::util::DeviceExt;

use crate::{
    camera::{Camera, CameraUniform},
    enums_types::InstanceUniform,
    lights::{Lights, PointShadow, MAX_POINT_SHADOWS},
    util::constants::{SHADOW_HEIGHT, SHADOW_WIDTH},
    wgpu_backend::{
        pipelines::{create_depth_only_pipeline, shared::SharedLayouts},
        vertex::Vertex,
    },
};

pub const SHADOW_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightSpaceUniform {
    pub light_view_proj: [[f32; 4]; 4],
}

const CASCADES: usize = 3;
const OVERLAP_START: f32 = 0.85;

pub struct ShadowLayer {
    pub view: wgpu::TextureView,
    light_buffer: wgpu::Buffer,
    pub light_bind_group: wgpu::BindGroup,
}

pub struct ShadowResources {
    pub depth_texture: wgpu::Texture,
    pub depth_view: wgpu::TextureView,
    pub cascades: [ShadowLayer; CASCADES],
    pub eye_layer: ShadowLayer,
    pub point_faces: [[ShadowLayer; 6]; MAX_POINT_SHADOWS],
    pub point_view: wgpu::TextureView,
    pub point_sampler: wgpu::Sampler,
    pub static_pipeline: wgpu::RenderPipeline,
    pub animated_pipeline: wgpu::RenderPipeline,
}

impl ShadowResources {
    pub fn build(
        device: &wgpu::Device,
        shared: &SharedLayouts,
        bones_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let shadow_size = wgpu::Extent3d {
            width: SHADOW_WIDTH as u32,
            height: SHADOW_HEIGHT as u32,
            depth_or_array_layers: CASCADES as u32 + 1,
        };

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow_depth_texture"),
            size: shadow_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SHADOW_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let point_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Point shadow cubes"),
            size: wgpu::Extent3d {
                width: 512,
                height: 512,
                depth_or_array_layers: 6 * MAX_POINT_SHADOWS as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SHADOW_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let point_view = point_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::CubeArray),
            ..Default::default()
        });
        let point_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let make_layer = |texture: &wgpu::Texture, layer: usize| {
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer as u32,
                array_layer_count: Some(1),
                ..Default::default()
            });
            let light_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("light_space_buffer"),
                contents: bytemuck::bytes_of(&LightSpaceUniform {
                    light_view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });

            let light_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("light_space_bind_group"),
                layout: &shared.light_space,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: light_buffer.as_entire_binding(),
                }],
            });

            ShadowLayer {
                view,
                light_buffer,
                light_bind_group,
            }
        };
        let cascades = std::array::from_fn(|i| make_layer(&depth_texture, i));
        let eye_layer = make_layer(&depth_texture, CASCADES);
        let point_faces = std::array::from_fn(|i| {
            std::array::from_fn(|face| make_layer(&point_texture, 6 * i + face))
        });

        let static_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("static_shadow_pipeline_layout"),
            bind_group_layouts: &[Some(&shared.light_space)],
            immediate_size: 0,
        });

        let static_pipeline = create_depth_only_pipeline(
            device,
            &static_layout,
            SHADOW_DEPTH_FORMAT,
            &[Vertex::desc(), InstanceUniform::desc()],
            wgpu::ShaderModuleDescriptor {
                label: Some("static_shadow_depth"),
                source: wgpu::ShaderSource::Wgsl(
                    concat!(
                        include_str!("../../../resources/shaders/vegetation.wgsl"),
                        include_str!("../../../resources/shaders/shadow/static_shadow_depth.wgsl"),
                    )
                    .into(),
                ),
            },
            Some("static_shadow_pipeline"),
            Some(wgpu::Face::Front),
            None,
        );

        let animated_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("animated_shadow_pipeline_layout"),
            bind_group_layouts: &[Some(&shared.light_space), Some(bones_layout)],
            immediate_size: 0,
        });

        let animated_pipeline = create_depth_only_pipeline(
            device,
            &animated_layout,
            SHADOW_DEPTH_FORMAT,
            &[Vertex::desc(), InstanceUniform::desc()],
            wgpu::ShaderModuleDescriptor {
                label: Some("animated_shadow_depth"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../../../resources/shaders/shadow/animated_shadow_depth.wgsl")
                        .into(),
                ),
            },
            Some("animated_shadow_pipeline"),
            Some(wgpu::Face::Front),
            None,
        );

        Self {
            depth_texture,
            depth_view,
            cascades,
            eye_layer,
            point_faces,
            point_view,
            point_sampler,
            static_pipeline,
            animated_pipeline,
        }
    }

    pub fn update_eye_shadow(&self, queue: &wgpu::Queue, direction: glam::Vec3) -> glam::Mat4 {
        // Cover the arena and the fog grid, keeping the distant emitter outside the map.
        let up = if direction.y.abs() > 0.99 { glam::Vec3::Z } else { glam::Vec3::Y };
        let view = glam::Mat4::look_at_rh(direction * 120.0, glam::Vec3::ZERO, up);
        let projection = glam::Mat4::orthographic_rh(-80.0, 80.0, -80.0, 80.0, 0.0, 200.0);
        let matrix = projection * view;
        queue.write_buffer(&self.eye_layer.light_buffer, 0, bytemuck::bytes_of(&matrix));
        matrix
    }

    pub fn update_points(&self, queue: &wgpu::Queue, points: &[PointShadow]) {
        use glam::{Mat4, Vec3};
        let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
        let axes = [(x, -y), (-x, -y), (y, z), (-y, -z), (z, -y), (-z, -y)];
        for (point, faces) in points.iter().zip(&self.point_faces) {
            // Match the normalized near plane in point_visibility. Flipping Y
            // matches cube UVs and reverses winding for the front-cull pipelines.
            let mut projection = Mat4::perspective_rh(
                std::f32::consts::FRAC_PI_2, 1.0, point.radius * 0.005, point.radius,
            );
            projection.y_axis.y *= -1.0;
            for (face, (direction, up)) in faces.iter().zip(axes) {
                let view = Mat4::look_to_rh(point.position, direction, up);
                queue.write_buffer(&face.light_buffer, 0, bytemuck::bytes_of(&(projection * view)));
            }
        }
    }

    pub fn lighting_bind_group(
        &self,
        device: &wgpu::Device,
        shared: &SharedLayouts,
        dir_light_buffer: &wgpu::Buffer,
        ao_depth: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lighting_bind_group"),
            layout: &shared.dir_light,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: dir_light_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(ao_depth),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.point_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.point_sampler),
                },
            ],
        })
    }

    pub fn update_cascades(
        &self,
        queue: &wgpu::Queue,
        lights: &Lights,
        camera: &Camera,
        uniform: &mut CameraUniform,
    ) {
        let end = lights.shadow_distance.min(camera.z_far);
        let splits = glam::vec4(end * (12.0 / 90.0), end * (35.0 / 90.0), end, OVERLAP_START);
        uniform.cascade_ends = splits;
        uniform.cascade_bias.w = lights.bias_scalar;
        let dir = lights.dir_light.unit_direction();
        let up = if dir.y.abs() > 0.999 {
            glam::Vec3::Z
        } else {
            glam::Vec3::Y
        };
        let rotation = glam::Mat4::look_at_rh(glam::Vec3::ZERO, -dir, up);
        let view_to_light = rotation * camera.view.inverse();
        let slope_sq =
            camera.projection.x_axis.x.recip().powi(2) + camera.projection.y_axis.y.recip().powi(2);
        let mut near = camera.z_near;
        for (i, layer) in self.cascades.iter().enumerate() {
            let far = splits[i];
            // A sphere around the eight slice corners keeps texel size stable
            // during rotation. Equalize near/far corner distances where possible.
            let center_depth = (0.5 * (near + far) * (1.0 + slope_sq)).min(far);
            let radius = ((far - center_depth).powi(2) + far * far * slope_sq).sqrt() * 1.02;
            let center = view_to_light.transform_point3(glam::vec3(0.0, 0.0, -center_depth));
            let texel = 2.0 * radius / SHADOW_WIDTH as f32;
            let xy = (center.truncate() / texel).round() * texel;
            // Extend toward the light for casters outside the camera frustum.
            let padding = lights.dir_light.distance.max(0.0);
            let depth = 2.0 * radius + padding;
            let origin = xy.extend(center.z + radius + padding);
            let projection =
                glam::Mat4::orthographic_rh(-radius, radius, -radius, radius, 0.0, depth);
            let matrix = projection * glam::Mat4::from_translation(-origin) * rotation;
            uniform.light_view_proj[i] = matrix.to_cols_array_2d();
            // Preserve the bias dial's original units (35 m wide, ~115 m deep).
            uniform.cascade_bias[i] = (2.0 * radius / 35.0) * (115.0 / depth);
            queue.write_buffer(
                &layer.light_buffer,
                0,
                bytemuck::bytes_of(&uniform.light_view_proj[i]),
            );
            near = far * OVERLAP_START;
        }
    }
}
