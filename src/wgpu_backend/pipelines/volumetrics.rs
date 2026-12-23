pub struct Volumetrics {
    pipeline: wgpu::ComputePipeline,
    bindings: wgpu::BindGroup,
    pub view: wgpu::TextureView,
    groups: [u32; 2],
}

impl Volumetrics {
    pub fn new(
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        camera: &wgpu::Buffer,
        shadow: &wgpu::TextureView,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Directional fog"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../../../resources/shaders/atmosphere.wgsl"),
                    include_str!("../../../resources/shaders/volumetrics.wgsl"),
                )
                .into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Integrate directional fog"),
            layout: None,
            module: &shader,
            entry_point: Some("integrate"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self::allocate(device, config, camera, shadow, pipeline)
    }

    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        camera: &wgpu::Buffer,
        shadow: &wgpu::TextureView,
    ) {
        *self = Self::allocate(device, config, camera, shadow, self.pipeline.clone());
    }

    fn allocate(
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        camera: &wgpu::Buffer,
        shadow: &wgpu::TextureView,
        pipeline: wgpu::ComputePipeline,
    ) -> Self {
        // One column per 8x8 pixels at 1080p. Bound memory on high-DPI displays.
        let width = config.width.div_ceil(8).min(320);
        let height = config.height.div_ceil(8).min(180);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Integrated directional fog"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 65,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Directional fog inputs and volume"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(shadow),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
        Self {
            pipeline,
            bindings,
            view,
            groups: [width.div_ceil(8), height.div_ceil(8)],
        }
    }

    pub fn integrate(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Directional light shafts"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.dispatch_workgroups(self.groups[0], self.groups[1], 1);
    }
}
