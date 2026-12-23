use wgpu::util::DeviceExt;

use super::{render_context::RenderContext, texture::Texture};
use crate::assets::try_load_binary;

#[derive(Clone)]
pub struct Material {
    pub diffuse_texture: Texture,
    pub bind_group: wgpu::BindGroup,
}

impl Material {
    pub fn new(
        ctx: &RenderContext,
        diffuse_texture: Texture,
        metallic: Option<&str>,
        roughness: Option<&str>,
        multipliers: glam::Vec4,
    ) -> Self {
        let surface = surface_map(ctx, metallic, roughness);
        let params = ctx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Material lighting multipliers"),
            contents: bytemuck::bytes_of(&multipliers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: ctx.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&diffuse_texture.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&diffuse_texture.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&surface),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params.as_entire_binding(),
                },
            ],
            label: Some("Model material"),
        });
        Self {
            diffuse_texture,
            bind_group,
        }
    }
}

fn load_map(path: &str) -> Option<image::RgbImage> {
    let map = try_load_binary(path).and_then(|bytes| image::load_from_memory(&bytes).ok());
    if map.is_none() {
        eprintln!("WARN: could not load material map '{path}'");
    }
    map.map(|img| img.into_rgb8())
}

// Keep scalar maps linear and sample both with one lookup. Missing channels
// default to nonmetal and medium roughness. Unmapped models stay matte.
fn surface_map(
    ctx: &RenderContext,
    metallic: Option<&str>,
    roughness: Option<&str>,
) -> wgpu::TextureView {
    let metal = metallic.and_then(load_map);
    let rough = roughness.and_then(load_map);
    let (width, height) = metal
        .as_ref()
        .or(rough.as_ref())
        .map_or((1, 1), |img| img.dimensions());
    let rough = rough.map(|img| {
        if img.dimensions() == (width, height) {
            img
        } else {
            image::imageops::resize(&img, width, height, image::imageops::FilterType::Nearest)
        }
    });
    let default_roughness = if metal.is_some() { 128 } else { 255 };
    let mut data = Vec::with_capacity(width as usize * height as usize * 2);
    for y in 0..height {
        for x in 0..width {
            data.push(metal.as_ref().map_or(0, |img| img[(x, y)][0]));
            data.push(
                rough
                    .as_ref()
                    .map_or(default_roughness, |img| img[(x, y)][0]),
            );
        }
    }
    ctx.device
        .create_texture_with_data(
            ctx.queue,
            &wgpu::TextureDescriptor {
                label: Some("Metallic / roughness"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            Default::default(),
            &data,
        )
        .create_view(&Default::default())
}
