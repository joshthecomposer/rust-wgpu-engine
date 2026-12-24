use crate::particles::mist::{GroundMist, SIZE};
use crate::{camera::CameraUniform, config::game_config::FogConfig};
use rand::{RngCore, SeedableRng};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TemporalParams {
    previous_view_proj: [[f32; 4]; 4],
    previous_eye_start: glam::Vec4,
    jitter_weight: glam::Vec4,
    mist_map: glam::Vec4,
}

// Eight stratified positions, centered on the cell over a full cycle.
const JITTER: [[u8; 3]; 8] = [
    [0, 4, 2],
    [4, 0, 6],
    [2, 7, 4],
    [6, 3, 0],
    [1, 1, 5],
    [5, 5, 1],
    [3, 2, 3],
    [7, 6, 7],
];

pub struct Volumetrics {
    mist: wgpu::Texture,
    noise: wgpu::TextureView,
    pipeline: wgpu::ComputePipeline,
    bindings: [wgpu::BindGroup; 2],
    pub view: wgpu::TextureView,
    temporal: wgpu::Buffer,
    previous: Option<CameraUniform>,
    frame: usize,
    history_frames: u32,
    groups: [u32; 2],
}

impl Volumetrics {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        config: &wgpu::SurfaceConfiguration,
        camera: &wgpu::Buffer,
        shadow: &super::shadows::ShadowResources,
        lights: &wgpu::Buffer,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Volumetric fog"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../../../resources/shaders/atmosphere.wgsl"),
                    include_str!("../../../resources/shaders/shadow/cascades.wgsl"),
                    include_str!("../../../resources/shaders/lights.wgsl"),
                    include_str!("../../../resources/shaders/volumetrics.wgsl"),
                )
                .into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Integrate fog"),
            layout: None,
            module: &shader,
            entry_point: Some("integrate"),
            compilation_options: Default::default(),
            cache: None,
        });
        // A repeatable lattice of random values. The shader interpolates between
        // neighboring texels, including across the wrapping edges.
        let size = FogConfig::NOISE_SIZE;
        let mut values = vec![0u8; size.pow(3) as usize];
        rand_chacha::ChaCha8Rng::seed_from_u64(731).fill_bytes(&mut values);
        let noise = device
            .create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some("Fog noise lattice"),
                    size: wgpu::Extent3d {
                        width: size,
                        height: size,
                        depth_or_array_layers: size,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D3,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                Default::default(),
                &values,
            )
            .create_view(&Default::default());
        Self::allocate(device, config, camera, shadow, lights, pipeline, noise)
    }

    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        camera: &wgpu::Buffer,
        shadow: &super::shadows::ShadowResources,
        lights: &wgpu::Buffer,
    ) {
        *self = Self::allocate(
            device,
            config,
            camera,
            shadow,
            lights,
            self.pipeline.clone(),
            self.noise.clone(),
        );
    }

    fn allocate(
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        camera: &wgpu::Buffer,
        shadow: &super::shadows::ShadowResources,
        lights: &wgpu::Buffer,
        pipeline: wgpu::ComputePipeline,
        noise: wgpu::TextureView,
    ) -> Self {
        // 6x6 pixels at 1080p. One HDR volume and two 8-bit visibility histories total ~154 MiB at most.
        let width = config.width.div_ceil(6).min(432);
        let height = config.height.div_ceil(6).min(240);
        let texture = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 97, // 96 intervals plus the empty near boundary
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D3,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::STORAGE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let view = texture("Integrated fog", wgpu::TextureFormat::Rgba16Float);
        let history = [
            texture("Fog visibility A", wgpu::TextureFormat::Rgba8Snorm),
            texture("Fog visibility B", wgpu::TextureFormat::Rgba8Snorm),
        ];
        let temporal = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fog reprojection"),
            size: size_of::<TemporalParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mist = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Rolling mist density and ground height"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mist_view = mist.create_view(&Default::default());
        let bindings = std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Volumetric fog inputs and volume"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: camera.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&shadow.depth_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&history[1 - i]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: temporal.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(&noise),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::Sampler(&repeat),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: lights.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 10,
                        resource: wgpu::BindingResource::TextureView(&mist_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 15,
                        resource: wgpu::BindingResource::TextureView(&shadow.point_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 16,
                        resource: wgpu::BindingResource::Sampler(&shadow.point_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: wgpu::BindingResource::TextureView(&history[i]),
                    },
                ],
            })
        });
        Self {
            mist,
            noise,
            pipeline,
            bindings,
            view,
            temporal,
            previous: None,
            frame: 0,
            history_frames: 0,
            groups: [width.div_ceil(8), height.div_ceil(8)],
        }
    }

    pub fn integrate(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        camera: &CameraUniform,
        mist: &GroundMist,
    ) {
        if camera.fog_height.w <= 0.0 {
            self.previous = None;
            return;
        }
        if camera.fog_params.z > 0.0 {
            queue.write_texture(
                self.mist.as_image_copy(),
                bytemuck::cast_slice(&mist.pixels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE * 2),
                    rows_per_image: None,
                },
                self.mist.size(),
            );
        }
        let history = self.previous.filter(|old| {
            old.fog_height.w == camera.fog_height.w
                && old.eye_start.w == camera.eye_start.w
                && old
                    .eye_start
                    .truncate()
                    .distance(camera.eye_start.truncate())
                    < 2.0
                && old
                    .light_direction_power
                    .truncate()
                    .dot(camera.light_direction_power.truncate())
                    > 0.9999
        });
        let previous = history.unwrap_or(*camera);
        // Ramp up after invalidation so the first jittered sample doesn't dominate.
        self.history_frames = if history.is_some() {
            (self.history_frames + 1).min(JITTER.len() as u32)
        } else {
            1
        };
        let [x, y, z] = JITTER[self.frame].map(|n| (n as f32 + 0.5) / 8.0);
        let params = TemporalParams {
            mist_map: glam::vec4(
                mist.origin.x,
                mist.origin.y,
                crate::terrain::HEIGHT_RANGE,
                1.0 / SIZE as f32,
            ),
            previous_view_proj: previous.view_proj,
            previous_eye_start: previous.eye_start,
            jitter_weight: glam::vec4(x, y, z, 1.0 - 1.0 / self.history_frames as f32),
        };
        queue.write_buffer(&self.temporal, 0, bytemuck::bytes_of(&params));
        let output = self.frame % 2;
        self.frame = (self.frame + 1) % JITTER.len();
        self.previous = Some(*camera);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Volumetric lighting"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings[output], &[]);
        pass.dispatch_workgroups(self.groups[0], self.groups[1], 1);
    }
}
