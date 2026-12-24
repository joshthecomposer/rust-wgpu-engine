#![allow(dead_code)]

use glam::{vec3, Vec3};

use crate::{
    config::game_config::{AmbientConfig, FogConfig, MaterialLighting, SkyDiskConfig},
    util::constants::WHITE,
};

/// Attached to an entity. Its transform supplies the light's world position.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct PointLight {
    /// Local offset from the entity origin. Projectiles default to their center.
    #[serde(default)]
    pub offset: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    pub radius: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<PointLightEffect>,
}

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct PointLightEffect {
    #[serde(rename = "type")]
    pub kind: LightEffectKind,
    pub period_seconds: f32,
    /// Fraction of the configured peak intensity at the dimmest point.
    pub min_fraction: f32,
}

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LightEffectKind {
    Pulse,
    Flicker,
}

impl PointLight {
    fn intensity_at(&self, seconds: f64, entity: usize) -> f32 {
        self.intensity * self.effect_fraction(seconds, entity)
    }

    pub(crate) fn effect_fraction(&self, seconds: f64, entity: usize) -> f32 {
        let Some(effect) = self.effect else {
            return 1.0;
        };
        if effect.period_seconds <= 0.0 {
            return 1.0;
        }
        let phase = std::f64::consts::TAU * seconds / f64::from(effect.period_seconds);
        let wave = match effect.kind {
            LightEffectKind::Pulse => -phase.cos(),
            LightEffectKind::Flicker => {
                // Blend different frequencies and stagger nearby lights by entity.
                let t = phase + entity as f64 * 2.4;
                0.5 * t.sin() + 0.3 * (2.37 * t).sin() + 0.2 * (4.13 * t).sin()
            }
        };
        let floor = effect.min_fraction.clamp(0.0, 1.0);
        floor + (1.0 - floor) * (0.5 + 0.5 * wave as f32)
    }
}

// Keep in sync with DirLightUniform in lights.wgsl.
const MAX_POINT_LIGHTS: usize = 16;
pub const MAX_POINT_SHADOWS: usize = 2;

#[derive(Clone, Copy, Default)]
pub struct PointShadow {
    pub owner: usize,
    pub position: Vec3,
    pub radius: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct PointLightUniform {
    position_inv_radius_sq: glam::Vec4,
    radiance: glam::Vec4,
}

pub struct DirLight {
    pub direction: Vec3,
    pub view_pos: Vec3,

    pub ambient: AmbientConfig,
    pub diffuse: Vec3,
    pub specular: Vec3,

    pub distance: f32,
}

impl DirLight {
    pub fn unit_direction(&self) -> Vec3 {
        self.direction.try_normalize().unwrap_or(Vec3::Y)
    }

    pub fn new(
        direction: Vec3,
        view_pos: Vec3,
        ambient: AmbientConfig,
        diffuse: Vec3,
        specular: Vec3,
    ) -> Self {
        Self {
            direction,
            view_pos,
            ambient,
            diffuse,
            specular,

            distance: 20.0,
        }
    }

    pub fn default_white() -> Self {
        let direction = vec3(0.722, 1.0, 0.33);
        // let direction = vec3(0.0, 1.0, 0.0);
        // let view_pos = direction * 32.0;
        let distance = 32.797;
        let view_pos = direction * distance;
        Self {
            direction,
            view_pos,

            ambient: AmbientConfig::default(),
            diffuse: WHITE,
            specular: WHITE,

            distance,
        }
    }
}

struct AlternateLighting {
    light: DirLight,
    disk: SkyDiskConfig,
}

impl AlternateLighting {
    fn daylight() -> Self {
        let mut light = DirLight::default_white();
        light.direction = vec3(0.72, 0.82, 0.35);
        light.view_pos = light.direction * light.distance;
        light.diffuse = vec3(1.0, 0.84, 0.65) * 2.0;
        // Lift the shaded faces so AO stays visible under the warm sky.
        light.ambient = AmbientConfig {
            sky: vec3(0.47, 0.61, 0.82),
            horizon: vec3(0.36, 0.40, 0.48),
            ground: vec3(0.26, 0.21, 0.16),
            ibl_blend: 0.35,
            ibl_intensity: 3.0,
        };
        Self {
            light,
            disk: SkyDiskConfig {
                diameter_degrees: 3.5,
                color: vec3(1.0, 0.87, 0.58),
                brightness: 9.0,
                halo_strength: 1.8,
                halo_width: 1.2,
                bloom_strength: 0.75,
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
pub enum EyeShape {
    Disks,
    Spheres,
    None,
}

pub struct BossLighting {
    pub color: Vec3,
    pub shape: EyeShape,
    pub brightness: f32,
    pub bloom: f32,
    pub palm_brightness: f32,
    pub palm_bloom: f32,
    pub palm_shafts: f32,
    pub radius: f32,
    pub shafts: f32,
    pub directional: f32,
    pub skin_gain: f32,
}

impl Default for BossLighting {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            shape: EyeShape::Spheres,
            brightness: 8.0,
            bloom: 1.25,
            palm_brightness: 14.0,
            palm_bloom: 2.5,
            palm_shafts: 1.0,
            radius: 0.13,
            shafts: 0.75,
            directional: 0.14,
            skin_gain: 1.0,
        }
    }
}

pub struct Lights {
    pub boss: BossLighting,
    pub elapsed_seconds: f64,
    pub wind_offset: glam::Vec2,
    pub fog_offsets: glam::Vec4,
    pub dir_light: DirLight,
    pub material: MaterialLighting,
    // Runtime direction, peak speed and blend weight. Keep editor presets intact.
    pub gust: Option<(glam::Vec2, f32, f32)>,
    pub night_fog: FogConfig,
    pub day_fog: FogConfig,
    pub disk: SkyDiskConfig,
    daylight: bool,
    alternate: AlternateLighting,

    pub point_shadows: bool,
    pub shadow_distance: f32,

    pub bias_scalar: f32,

    pub dir_light_uniform: DirLightUniform,
}

impl Lights {
    pub fn new() -> Self {
        Self {
            elapsed_seconds: 0.0,
            boss: BossLighting::default(),
            wind_offset: glam::Vec2::ZERO,
            fog_offsets: glam::Vec4::ZERO,
            dir_light: DirLight::default_white(),
            material: MaterialLighting::default(),
            gust: None,
            night_fog: FogConfig::default(),
            day_fog: FogConfig::daylight(),
            disk: Default::default(),
            daylight: false,
            alternate: AlternateLighting::daylight(),

            point_shadows: true,
            shadow_distance: 90.0,

            bias_scalar: 0.002,
            dir_light_uniform: DirLightUniform::new(),
        }
    }

    pub fn is_day(&self) -> bool {
        self.daylight
    }

    pub fn active_fog(&self) -> FogConfig {
        let mut fog = if self.daylight { self.day_fog } else { self.night_fog };
        if let Some((direction, peak, weight)) = self.gust {
            if direction != glam::Vec2::ZERO {
                fog.wind_direction = direction;
            }
            fog.wind_speed += (peak - fog.wind_speed) * weight;
            fog.drift_fraction += (1.0 - fog.drift_fraction) * weight;
        }
        fog
    }

    pub fn advance_time(&mut self, dt: f32) {
        self.elapsed_seconds += f64::from(dt);
        let fog = self.active_fog();
        // Vegetation follows world-space travel independently of the fog noise scale.
        let displacement = fog.wind_velocity() * dt;
        self.wind_offset = (self.wind_offset + displacement)
            .rem_euclid(glam::Vec2::splat(64.0));
        let travel = fog.fog_velocity() * dt * fog.noise_scale.max(0.001);
        let detail = (travel + travel.perp() * fog.turbulence.clamp(0.0, 1.0)) * 3.0;
        let step = glam::vec4(travel.x, travel.y, detail.x, detail.y);
        self.fog_offsets = (self.fog_offsets + step)
            .rem_euclid(glam::Vec4::splat(FogConfig::NOISE_SIZE as f32));
    }

    pub fn set_daylight(&mut self, daylight: bool) {
        if self.daylight == daylight {
            return;
        }
        // Keep ImGui edits to each light when switching back and forth.
        std::mem::swap(&mut self.dir_light, &mut self.alternate.light);
        std::mem::swap(&mut self.disk, &mut self.alternate.disk);
        self.daylight = daylight;
        self.update_uniforms();
    }

    pub fn update_uniforms(&mut self) {
        self.dir_light_uniform.direction = self.dir_light.unit_direction().extend(1.0);
        self.dir_light_uniform.view_pos = self.dir_light.view_pos.extend(1.0);
        self.dir_light_uniform.material = self.material.as_uniform();
        let ambient = self.dir_light.ambient;
        self.dir_light_uniform.ambient_sky = ambient.sky.extend(0.0);
        self.dir_light_uniform.ambient_horizon = ambient.horizon.extend(0.0);
        self.dir_light_uniform.ambient_ground = ambient.ground.extend(0.0);
        self.dir_light_uniform.ibl_params = glam::vec4(
            ambient.ibl_blend.clamp(0.0, 1.0),
            ambient.ibl_intensity.max(0.0),
            0.0,
            0.0,
        );
        self.dir_light_uniform.diffuse = self.dir_light.diffuse.extend(1.0);
        self.dir_light_uniform.specular = self.dir_light.specular.extend(1.0);
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DirLightUniform {
    pub eye_direction_strength: glam::Vec4,
    pub eye_view_proj: glam::Mat4,
    pub eye_color: glam::Vec4,
    pub eye_params: glam::Vec4,
    pub palm_params: glam::Vec4,
    pub palm_centers: [glam::Vec4; 8],
    pub palm_colors: [glam::Vec4; 8],
    direction: glam::Vec4,
    view_pos: glam::Vec4,
    ambient_sky: glam::Vec4,
    ambient_horizon: glam::Vec4,
    ambient_ground: glam::Vec4,
    diffuse: glam::Vec4,
    specular: glam::Vec4,
    material: glam::Vec4,
    ibl_params: glam::Vec4,
    pub diffuse_sh: [glam::Vec4; 9],
    point_count: [u32; 4],
    points: [PointLightUniform; MAX_POINT_LIGHTS],
}

impl MaterialLighting {
    fn as_uniform(&self) -> glam::Vec4 {
        glam::vec4(
            self.roughness.max(0.0),
            self.metallic.max(0.0),
            self.specular.max(0.0),
            self.sharpness.clamp(1.0, 512.0),
        )
    }
}

impl DirLightUniform {
    pub fn new() -> Self {
        Self {
            eye_direction_strength: glam::Vec4::ZERO,
            eye_view_proj: glam::Mat4::IDENTITY,
            eye_color: glam::Vec4::ZERO,
            eye_params: glam::Vec4::ZERO,
            palm_params: glam::Vec4::ZERO,
            palm_centers: [glam::Vec4::ZERO; 8],
            palm_colors: [glam::Vec4::ZERO; 8],
            direction: glam::Vec4::ZERO,
            view_pos: glam::Vec4::ZERO,
            ambient_sky: glam::Vec4::ZERO,
            ambient_horizon: glam::Vec4::ZERO,
            ambient_ground: glam::Vec4::ZERO,
            diffuse: glam::Vec4::ZERO,
            specular: glam::Vec4::ZERO,
            material: MaterialLighting::default().as_uniform(),
            ibl_params: glam::Vec4::ZERO,
            diffuse_sh: [glam::Vec4::ZERO; 9],
            point_count: [0; 4],
            points: [PointLightUniform::default(); MAX_POINT_LIGHTS],
        }
    }

    pub fn gather_points(
        &mut self,
        em: &crate::entity_manager::EntityManager,
        eye: Vec3,
        alpha: f32,
        seconds: f64,
        shadows: &mut [PointShadow],
    ) -> usize {
        // Keep the closest lights if a crowded fight exceeds the uniform budget.
        let mut distances = [f32::INFINITY; MAX_POINT_LIGHTS];
        let mut count = 0;
        for entry in em.point_lights.iter() {
            let light = entry.value();
            if light.radius <= 0.0 || light.intensity <= 0.0 {
                continue;
            }
            let Some(curr) = em.transforms.get(entry.key()) else {
                continue;
            };
            let prev = em.prev_transforms.get(entry.key()).unwrap_or(curr);
            let mut position = prev.position.lerp(curr.position, alpha);
            if light.offset != Vec3::ZERO {
                let rotation = prev.rotation.slerp(curr.rotation, alpha);
                position += rotation * (prev.scale.lerp(curr.scale, alpha) * light.offset);
            }
            let distance = position.distance_squared(eye);
            let index = distances.partition_point(|&d| d <= distance);
            if index == MAX_POINT_LIGHTS {
                continue;
            }
            let end = count.min(MAX_POINT_LIGHTS - 1);
            distances.copy_within(index..end, index + 1);
            self.points.copy_within(index..end, index + 1);
            distances[index] = distance;
            if index < shadows.len() {
                shadows.copy_within(index..shadows.len() - 1, index + 1);
                shadows[index] = PointShadow {
                    owner: entry.key(),
                    position,
                    radius: light.radius,
                };
            }
            self.points[index] = PointLightUniform {
                position_inv_radius_sq: position.extend(1.0 / (light.radius * light.radius)),
                radiance: (light.color * light.intensity_at(seconds, entry.key())).extend(0.0),
            };
            count = (count + 1).min(MAX_POINT_LIGHTS);
        }
        self.point_count[0] = count as u32;
        self.point_count[1] = count.min(shadows.len()) as u32;
        count
    }
}
