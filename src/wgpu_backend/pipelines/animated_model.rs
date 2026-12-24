use std::{mem::size_of, num::NonZeroU64};

use crate::{
    entity_manager::EntityManager,
    enums_types::{InstanceUniform, Transform},
    wgpu_backend::{
        bone_uniforms::BoneUniforms,
        model::{DrawDepthOnly, DrawModel},
        pipelines::{
            create_render_pipeline,
            shared::{self, SharedLayouts},
        },
        vertex::Vertex,
    },
};

const MAX_ANIMATED_DRAWS: u64 = 10_000;

#[derive(Clone, Copy)]
pub struct AnimatedBatch<'a> {
    draw_eyes: bool,
    palm_lights: Option<&'a wgpu::Buffer>,
    pub entity: usize,
    pub model: &'a crate::wgpu_backend::model::Model,
    pub instance_offset: wgpu::BufferAddress,
    pub bones_offset: wgpu::BufferAddress,
}

pub struct AnimatedModelResources {
    eye_vertices: wgpu::Buffer,
    eye_vertex_count: u32,
    pub pipeline: wgpu::RenderPipeline,
    pub ao_depth_pipeline: wgpu::RenderPipeline,
    pub instance_buffer: wgpu::Buffer,
    pub bones_layout: wgpu::BindGroupLayout,
    pub bones_buffer: wgpu::Buffer,
    pub bones_bind_group: wgpu::BindGroup,
}

impl AnimatedModelResources {
    pub fn prepare<'a>(
        &self,
        queue: &wgpu::Queue,
        em: &EntityManager,
        assets: &'a crate::world::WorldAssets,
        boss: &crate::lights::BossLighting,
        lighting: &mut crate::lights::DirLightUniform,
        alignment: usize,
        alpha: f32,
        selection_pulse: f32,
        out: &mut Vec<AnimatedBatch<'a>>,
    ) {
        out.clear();
        lighting.eye_direction_strength = glam::Vec4::ZERO;

        let instance_stride = size_of::<InstanceUniform>() as wgpu::BufferAddress;
        let bone_stride = (size_of::<BoneUniforms>() as wgpu::BufferAddress)
            .next_multiple_of(alignment as wgpu::BufferAddress);

        let mut instance_byte_offset: wgpu::BufferAddress = 0;
        let mut bones_byte_offset: wgpu::BufferAddress = 0;

        for entry in em.animators.iter() {
            let id = entry.key();
            let asset = assets.model(*em.model_ids.get(id).unwrap());
            let model = if em.ragdolls.get(id).is_some_and(|r| r.head_detached) {
                asset
                    .animation
                    .as_ref()
                    .and_then(|a| a.severed_model.as_ref())
                    .unwrap_or(&asset.model)
            } else {
                &asset.model
            };
            let animator = entry.value();
            let anim = animator.get_current_animation().unwrap();
            let curr = em.transforms.get(id).unwrap();
            let prev = em.prev_transforms.get(id).unwrap();

            let mut transform = Transform::interpolated(prev, curr, alpha);
            let mut emissive = asset.emissive_strength;
            let mut eyes = [0.0; 3];
            if em.entity_types.get(id).is_some_and(|name| name == "Boss1") {
                emissive *= boss.skin_gain;
                let bones = &asset.animation.as_ref().unwrap().library.bones;
                if let Some(head) = bones.iter().position(|bone| bone.name == "SRC_head") {
                    let player = em.get_player_id().and_then(|player| {
                        let curr = em.transforms.get(player)?;
                        let prev = em.prev_transforms.get(player).unwrap_or(curr);
                        Some(prev.position.lerp(curr.position, alpha))
                    });
                    let pose = anim.current_pose[head];
                    if let Some(target) = player {
                        // The bind face points down -Z. Cancel the clip's head yaw
                        // with a whole-model turn while retaining its downward tilt.
                        let facing = pose.transform_vector3(glam::Vec3::NEG_Z);
                        let dir = target - transform.position;
                        if dir.x * dir.x + dir.z * dir.z > f32::EPSILON {
                            transform.rotation = glam::Quat::from_rotation_y(
                                dir.x.atan2(dir.z) - facing.x.atan2(facing.z),
                            );
                        }
                    }
                    let center = glam::vec3(0.0, 16.465, -0.96);
                    eyes = [head as f32, center.y, boss.radius];
                    let posed = pose.transform_point3(center);
                    let source =
                        transform.position + transform.rotation * (transform.scale * posed);
                    let intensity = boss.directional * (source.y / 30.0).clamp(0.0, 1.0);
                    lighting.eye_direction_strength = (source - player.unwrap_or_default())
                        .normalize_or_zero()
                        .extend(intensity);
                }
            }
            let mut instance = transform.to_instance_uniform();
            instance.emissive_strength = emissive;
            // Animated meshes reuse the bend slot for head index, eye height and radius.
            instance.bend = eyes;
            if em.selected.contains(&id) {
                instance.selection_pulse = selection_pulse;
            }

            queue.write_buffer(
                &self.instance_buffer,
                instance_byte_offset,
                bytemuck::cast_slice(&[instance]),
            );

            queue.write_buffer(
                &self.bones_buffer,
                bones_byte_offset,
                bytemuck::cast_slice(&anim.current_pose),
            );

            let palms = asset
                .animation
                .as_ref()
                .and_then(|a| a.palm_lights.as_ref());
            if let Some(palms) = palms {
                palms.update(&transform, &anim.current_pose, lighting);
            }
            out.push(AnimatedBatch {
                palm_lights: palms
                    .filter(|_| boss.palm_brightness > 0.0)
                    .map(|p| &p.buffer),
                draw_eyes: instance.bend[2] > 0.0 && boss.shape == crate::lights::EyeShape::Spheres,
                entity: id,
                model,
                instance_offset: instance_byte_offset,
                bones_offset: bones_byte_offset,
            });

            instance_byte_offset += instance_stride;
            bones_byte_offset += bone_stride;
        }
    }

    pub fn draw_prepared<'a>(
        &self,
        rp: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        batches: &[AnimatedBatch<'a>],
        lit_pass: bool,
    ) {
        let instance_stride = size_of::<InstanceUniform>() as wgpu::BufferAddress;
        rp.set_pipeline(pipeline);

        for batch in batches {
            rp.set_vertex_buffer(
                1,
                self.instance_buffer
                    .slice(batch.instance_offset..batch.instance_offset + instance_stride),
            );

            let bones_dynamic_offset: wgpu::DynamicOffset = batch
                .bones_offset
                .try_into()
                .expect("bones slab offset fits u32");

            if lit_pass {
                rp.draw_model_animated(batch.model, &self.bones_bind_group, bones_dynamic_offset);
                if batch.draw_eyes {
                    rp.set_vertex_buffer(0, self.eye_vertices.slice(..));
                    rp.draw(0..self.eye_vertex_count, 0..1);
                }
                if let Some(palms) = batch.palm_lights {
                    rp.set_vertex_buffer(0, palms.slice(..));
                    rp.draw(0..(palms.size() / size_of::<Vertex>() as u64) as u32, 0..1);
                }
            } else {
                rp.draw_model_depth_only_animated(
                    batch.model,
                    &self.bones_bind_group,
                    bones_dynamic_offset,
                    1,
                );
            }
        }
    }
}

// The shader expands each normal around the bind-space center.
fn append_sphere(vertices: &mut Vec<Vertex>, center: Vertex) {
    use std::f32::consts::{PI, TAU};
    const ROWS: usize = 16;
    const COLS: usize = 32;
    for row in 0..ROWS {
        for col in 0..COLS {
            for (i, j) in [(0, 0), (0, 1), (1, 0), (1, 0), (0, 1), (1, 1)] {
                let (y, r) = (PI * ((row + j) as f32 / ROWS as f32 - 0.5)).sin_cos();
                let (s, c) = (TAU * (col + i) as f32 / COLS as f32).sin_cos();
                let normal = glam::vec3(r * c, y, r * s);
                vertices.push(Vertex {
                    normal: normal.into(),
                    ..center
                });
            }
        }
    }
}

fn eye_mesh() -> Vec<Vertex> {
    let mut vertices = Vec::new();
    for x in [-0.32, 0.32] {
        let mut eye = Vertex::boneless(glam::vec3(x, 0.0, -0.96), glam::Vec3::ZERO);
        eye.bone_ids[3] = -3;
        append_sphere(&mut vertices, eye);
    }
    vertices
}

pub struct PalmLights {
    buffer: wgpu::Buffer,
    anchors: Vec<Vertex>,
}

impl PalmLights {
    fn update(
        &self,
        model: &Transform,
        pose: &[glam::Mat4],
        lighting: &mut crate::lights::DirLightUniform,
    ) {
        // Use the same bind centers and hand transforms as the sphere vertices.
        for (i, anchor) in self.anchors.iter().enumerate() {
            let [hand, primary, ..] = anchor.bone_ids;
            let bind = glam::Vec3::from_array(anchor.position);
            let matrix = pose[hand as usize];
            let center = matrix.transform_point3(bind);
            let world = model.position + model.rotation * (model.scale * center);
            let separation = if hand == primary {
                1.0
            } else {
                center.distance(pose[primary as usize].transform_point3(bind))
            };
            let [r, g, b, radius] = anchor.bone_weights;
            lighting.palm_params.z = radius * model.scale.x.abs();
            lighting.palm_centers[i] = world.extend(matrix.x_axis.truncate().length());
            lighting.palm_colors[i] = glam::vec4(r, g, b, separation);
        }
    }
}

pub fn palm_lights(
    device: &wgpu::Device,
    library: &crate::animation::animation::AnimationLibrary,
) -> PalmLights {
    use wgpu::util::DeviceExt;

    // Linear RGB, top to bottom on each side. The mirrored hands share
    // the same palm surface coordinates in the Ivory mesh's bind pose.
    let mut vertices = Vec::new();
    let mut anchors = Vec::with_capacity(8);
    let bone = |name: &str| library.bones.iter().position(|b| b.name == name);
    for (side, x, colors) in [
        (
            "r",
            5.30,
            [
                [1., 0., 0.],
                [1., 0.16, 0.],
                [1., 0.85, 0.],
                [0., 1., 0.025],
            ],
        ),
        (
            "l",
            -5.30,
            [
                [0., 0.85, 1.],
                [0., 0.06, 1.],
                [0.32, 0., 1.],
                [1., 0., 0.46],
            ],
        ),
    ] {
        let hand = format!("SRC_hand_{side}");
        let Some(primary) = bone(&hand) else { continue };
        for (prefix, [r, g, b]) in ["High", "", "Low", "Base"].into_iter().zip(colors) {
            let Some(id) = bone(&format!("{prefix}{hand}")) else {
                continue;
            };
            let mut palm = Vertex::boneless(glam::vec3(x, 10.20, -0.67), glam::Vec3::ZERO);
            // The palm shader uses the two hand IDs, RGB and sphere radius.
            palm.bone_ids = [id as i32, primary as i32, -1, -4];
            palm.bone_weights = [r, g, b, 0.19];
            anchors.push(palm);
            append_sphere(&mut vertices, palm);
        }
    }
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Boss palm spheres"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    PalmLights { buffer, anchors }
}

pub fn build(
    device: &wgpu::Device,
    shared: &SharedLayouts,
    scene_format: wgpu::TextureFormat,
    bright_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
) -> AnimatedModelResources {
    let bone_uniform_size =
        NonZeroU64::new(size_of::<BoneUniforms>() as u64).expect("BoneUniforms must be non-empty");
    let bone_buffer_size = bone_uniform_size.get() * MAX_ANIMATED_DRAWS;

    let bones_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("bone_uniform_buffer"),
        size: bone_buffer_size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let bones_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("bones_bind_group_layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: Some(bone_uniform_size),
            },
            count: None,
        }],
    });

    let bones_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bones_bind_group"),
        layout: &bones_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &bones_buffer,
                offset: 0,
                size: Some(bone_uniform_size),
            }),
        }],
    });

    let shader_wgsl: &str = concat!(
        include_str!("../../../resources/shaders/atmosphere.wgsl"),
        include_str!("../../../resources/shaders/shadow/cascades.wgsl"),
        include_str!("../../../resources/shaders/lights.wgsl"),
        include_str!("../../../resources/shaders/fog.wgsl"),
        include_str!("../../../resources/shaders/model/lighting.wgsl"),
        include_str!("../../../resources/shaders/emissive_disk.wgsl"),
        include_str!("../../../resources/shaders/model/animated_model.wgsl"),
    );

    let shader = wgpu::ShaderModuleDescriptor {
        label: Some("Animated Model Shader"),
        source: wgpu::ShaderSource::Wgsl(shader_wgsl.into()),
    };

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Animated Model Pipeline Layout"),
        bind_group_layouts: &[
            Some(&shared.material),
            Some(&shared.camera),
            Some(&bones_layout),
            Some(&shared.dir_light),
        ],
        immediate_size: 0,
    });

    // Omit the lighting group while writing its depth texture.
    let depth_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Animated AO depth layout"),
        bind_group_layouts: &[
            Some(&shared.material),
            Some(&shared.camera),
            Some(&bones_layout),
        ],
        immediate_size: 0,
    });
    let ao_depth_pipeline = super::create_depth_only_pipeline(
        device,
        &depth_layout,
        depth_format,
        &[Vertex::desc(), InstanceUniform::desc()],
        shader.clone(),
        Some("Animated AO depth"),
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
        Some("Animated Model Pipeline"),
        Some(wgpu::CompareFunction::Less),
        Some(wgpu::Face::Back),
        Some(true),
    );

    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("animated_instance_buffer"),
        size: MAX_ANIMATED_DRAWS * size_of::<InstanceUniform>() as wgpu::BufferAddress,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
        mapped_at_creation: false,
    });

    use wgpu::util::DeviceExt;
    let eyes = eye_mesh();
    let eye_vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Boss eye spheres"),
        contents: bytemuck::cast_slice(&eyes),
        usage: wgpu::BufferUsages::VERTEX,
    });
    AnimatedModelResources {
        eye_vertices,
        eye_vertex_count: eyes.len() as u32,
        pipeline,
        ao_depth_pipeline,
        instance_buffer,
        bones_layout,
        bones_buffer,
        bones_bind_group,
    }
}
