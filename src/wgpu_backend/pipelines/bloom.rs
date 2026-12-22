use crate::config::game_config::BloomConfig;

const REFERENCE_LEVELS: usize = 6;
const MAX_BLOOM_MIPS: usize = REFERENCE_LEVELS + 2;

pub struct BloomResources {
    _texture: wgpu::Texture,
    _sampler: wgpu::Sampler,
    _bind_group_layout: wgpu::BindGroupLayout,
    source_bind_group: wgpu::BindGroup,
    mip_bind_groups: Vec<wgpu::BindGroup>,
    mips: Vec<wgpu::TextureView>,
    level_shift: f32,
    prefilter_pipeline: wgpu::RenderPipeline,
    downsample_pipeline: wgpu::RenderPipeline,
    upsample_pipeline: wgpu::RenderPipeline,
}

impl BloomResources {
    pub fn output_view(&self) -> &wgpu::TextureView {
        &self.mips[0]
    }

    pub fn render(&self, encoder: &mut wgpu::CommandEncoder, config: BloomConfig) {
        for mip_index in 0..self.mips.len() {
            let bind_group = if mip_index == 0 {
                &self.source_bind_group
            } else {
                &self.mip_bind_groups[mip_index - 1]
            };

            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom_downsample"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.mips[mip_index],
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_pipeline(if mip_index == 0 && config.firefly_suppression {
                &self.prefilter_pipeline
            } else {
                &self.downsample_pipeline
            });
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        let weights = level_weights(self.level_shift, config.scatter, self.mips.len());
        let mut accumulated = weights[self.mips.len() - 1];
        for mip_index in (1..self.mips.len()).rev() {
            // The source already holds the weighted mean of all coarser levels.
            let total = accumulated + weights[mip_index - 1];
            let blend = if total > 0.0 { accumulated / total } else { 0.0 };
            accumulated = total;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom_upsample"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.mips[mip_index - 1],
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.upsample_pipeline);
            pass.set_blend_constant(wgpu::Color {
                r: blend as f64,
                g: blend as f64,
                b: blend as f64,
                a: 1.0,
            });
            pass.set_bind_group(0, &self.mip_bind_groups[mip_index], &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

pub fn build(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    source_view: &wgpu::TextureView,
) -> BloomResources {
    let base_width = (width / 2).max(1);
    let base_height = (height / 2).max(1);
    // A doubling of render height moves each blur radius one mip coarser.
    let level_shift = (height.max(1) as f32 / 1080.0).log2().min(2.0);
    let requested = (REFERENCE_LEVELS as f32 + level_shift.ceil()).max(1.0) as u32;
    let mip_count = requested.min(base_width.max(base_height).ilog2() + 1);

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bloom_mip_chain"),
        size: wgpu::Extent3d {
            width: base_width,
            height: base_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });

    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("bloom_sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });

    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("bloom_bind_group_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });

    let mips = (0..mip_count)
        .map(|level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("bloom_mip_view"),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        })
        .collect::<Vec<_>>();

    let source_bind_group = make_bind_group(
        device,
        &bind_group_layout,
        source_view,
        &sampler,
        Some("bloom_source_bind_group"),
    );

    let mip_bind_groups = mips
        .iter()
        .map(|mip| {
            make_bind_group(
                device,
                &bind_group_layout,
                mip,
                &sampler,
                Some("bloom_mip_bind_group"),
            )
        })
        .collect();

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("bloom_shader"),
        source: wgpu::ShaderSource::Wgsl(
            include_str!("../../../resources/shaders/post/bloom.wgsl").into(),
        ),
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("bloom_pipeline_layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });

    let prefilter_pipeline =
        create_bloom_pipeline(device, &pipeline_layout, &shader, "fs_prefilter", format, None);
    let downsample_pipeline =
        create_bloom_pipeline(device, &pipeline_layout, &shader, "fs_downsample", format, None);
    let upsample_pipeline = create_bloom_pipeline(
        device,
        &pipeline_layout,
        &shader,
        "fs_upsample",
        format,
        Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Constant,
                dst_factor: wgpu::BlendFactor::OneMinusConstant,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        }),
    );

    BloomResources {
        _texture: texture,
        _sampler: sampler,
        _bind_group_layout: bind_group_layout,
        source_bind_group,
        mip_bind_groups,
        mips,
        level_shift,
        prefilter_pipeline,
        downsample_pipeline,
        upsample_pipeline,
    }
}

fn make_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    label: Option<&str>,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label,
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn create_bloom_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    fragment_entry: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment_entry),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn level_weights(shift: f32, scatter: f32, count: usize) -> [f32; MAX_BLOOM_MIPS] {
    let mut weights = [0.0; MAX_BLOOM_MIPS];
    let mut weight = 1.0;
    let scatter = scatter.clamp(0.0, 1.0);
    for level in 0..REFERENCE_LEVELS {
        // Split fractional shifts between adjacent mips to avoid jumps on resize.
        let position = (level as f32 + shift).clamp(0.0, (count - 1) as f32);
        let lower = position.floor() as usize;
        let upper = position.ceil() as usize;
        weights[lower] += weight * (1.0 - position.fract());
        weights[upper] += weight * position.fract();
        weight *= scatter;
    }
    weights
}
