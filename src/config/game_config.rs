use crate::{config::Config, enums_types::FxaaLevels};
use serde::{Deserialize, Serialize};

/// Radius and bias are world distances. Zero strength skips the depth pass.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct AmbientOcclusionConfig {
    pub enabled: bool,
    pub strength: f32,
    pub radius: f32,
    pub bias: f32,
}

impl Default for AmbientOcclusionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            strength: 1.0,
            radius: 0.55,
            bias: 0.015,
        }
    }
}

/// Global controls for texture-driven model highlights.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct MaterialLighting {
    pub roughness: f32,
    pub metallic: f32,
    pub specular: f32,
    /// Blinn-Phong exponent at zero roughness.
    pub sharpness: f32,
}

impl Default for MaterialLighting {
    fn default() -> Self {
        Self {
            roughness: 1.0,
            metallic: 1.0,
            specular: 17.0,
            sharpness: 100.0,
        }
    }
}

/// Sky appearance only. Halo width is measured in disk radii.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct SkyDiskConfig {
    pub diameter_degrees: f32,
    pub color: glam::Vec3,
    pub brightness: f32,
    pub halo_strength: f32,
    pub halo_width: f32,
    pub bloom_strength: f32,
}

impl Default for SkyDiskConfig {
    fn default() -> Self {
        Self {
            diameter_degrees: 5.0,
            color: glam::Vec3::ONE,
            brightness: 3.2,
            halo_strength: 0.38,
            halo_width: 0.65,
            bloom_strength: 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct DirectionalLightConfig {
    /// World direction toward the light. Color is linear RGB.
    pub direction: glam::Vec3,
    pub color: glam::Vec3,
    pub intensity: f32,
}

impl Default for DirectionalLightConfig {
    fn default() -> Self {
        Self {
            direction: glam::vec3(0.8, 0.5, 0.35),
            color: glam::vec3(0.56, 0.74, 1.0),
            intensity: 1.25,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct FogConfig {
    pub color: glam::Vec3,
    pub density: f32,
    pub base_height: f32,
    pub height_falloff: f32,
    pub start_distance: f32,
    pub scattering_strength: f32,
    pub scattering_power: f32,
    pub point_light_strength: f32,
    pub shaft_strength: f32,
    pub shaft_anisotropy: f32,
    pub ambient_shadow_strength: f32,
    pub noise_strength: f32,
    pub noise_contrast: f32,
    pub noise_scale: f32,
    pub detail_strength: f32,
    pub wind_direction: glam::Vec2,
    pub wind_speed: f32,
    pub wind_enabled: bool,
    pub turbulence: f32,
    pub rolling_density: f32,
    pub drift_fraction: f32,
    pub mist_density: f32,
    pub mist_elevation: f32,
    pub mist_height: f32,
}

impl Default for FogConfig {
    fn default() -> Self {
        Self {
            color: glam::vec3(0.043, 0.058, 0.105),
            density: 0.035,
            base_height: 0.0,
            height_falloff: 0.13,
            start_distance: 5.0,
            scattering_strength: 0.48,
            scattering_power: 10.0,
            point_light_strength: 1.0,
            shaft_strength: Self::DEFAULT_SHAFT_STRENGTH,
            shaft_anisotropy: 0.55,
            ambient_shadow_strength: 0.45,
            noise_strength: 0.85,
            noise_contrast: 1.5,
            noise_scale: 0.12,
            detail_strength: 0.35,
            wind_direction: glam::vec2(1.0, 0.35),
            wind_speed: 4.0,
            wind_enabled: true,
            turbulence: 0.3,
            rolling_density: 0.0,
            drift_fraction: 1.0,
            mist_density: 0.04,
            mist_elevation: 0.0,
            mist_height: 1.5,
        }
    }
}

impl FogConfig {
    pub fn fog_velocity(&self) -> glam::Vec2 {
        self.wind_velocity() * self.drift_fraction.clamp(0.0, 1.0)
    }

    pub fn wind_velocity(&self) -> glam::Vec2 {
        if self.wind_enabled {
            self.wind_direction.normalize_or_zero() * self.wind_speed.max(0.0)
        } else {
            glam::Vec2::ZERO
        }
    }

    pub const NOISE_SIZE: u32 = 32;
    pub const DEFAULT_SHAFT_STRENGTH: f32 = 0.35;

    pub fn daylight() -> Self {
        Self {
            color: glam::vec3(0.54, 0.64, 0.82),
            density: 0.018,
            scattering_strength: 0.65,
            scattering_power: 18.0,
            mist_density: 0.012,
            ..Self::default()
        }
    }

    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
    pub fn save_presets(path: &str, night: Self, day: Self) -> std::io::Result<()> {
        GameConfig::save_fields(path, None, &[
            ("fog", serde_json::to_value(night)?),
            ("day_fog", serde_json::to_value(day)?),
        ])
    }
}

#[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
impl GameConfig {
    pub fn save_material_lighting(path: &str, material: MaterialLighting) -> std::io::Result<()> {
        Self::save_fields(path, None, &[("material_lighting", serde_json::to_value(material)?)])
    }

    pub fn save_intro(path: &str, intro: &crate::encounter_intro::IntroConfig) -> std::io::Result<()> {
        let fields = serde_json::to_value(intro)?;
        let fields: Vec<_> = fields.as_object().unwrap().iter()
            .map(|(key, value)| (key.as_str(), value.clone()))
            .collect();
        Self::save_fields(path, Some("encounter_intro"), &fields)
    }

    pub fn save_camera_shake(
        path: &str,
        intro: &crate::encounter_intro::IntroConfig,
    ) -> std::io::Result<()> {
        Self::save_fields(path, Some("encounter_intro"), &[
            ("shake_intensity", serde_json::to_value(intro.shake_intensity)?),
            ("shake_frequency_hz", serde_json::to_value(intro.shake_frequency_hz)?),
        ])
    }

    fn save_fields(
        path: &str,
        section: Option<&str>,
        fields: &[(&str, serde_json::Value)],
    ) -> std::io::Result<()> {
        use std::{fs, io, path::Path};

        // Merge into the latest file so other settings edited on disk survive.
        let mut data: serde_json::Value = serde_json::from_str(&fs::read_to_string(path)?)?;
        let settings = data.as_object_mut().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Expected a game config object")
        })?;
        let settings = match section {
            Some(key) => settings
                .entry(key)
                .or_insert_with(|| serde_json::json!({}))
                .as_object_mut()
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, format!("Expected an object for {key}"))
                })?,
            None => settings,
        };
        for (key, value) in fields {
            settings.insert((*key).into(), value.clone());
        }
        let json = serde_json::to_string_pretty(&data)? + "\n";
        serde_json::from_str::<GameConfig>(&json)?;

        // Replace the original only after the entire new file has been written.
        let temp = Path::new(path).with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&temp)?;
        let result = io::Write::write_all(&mut file, json.as_bytes());
        drop(file);
        let result = result.and_then(|_| fs::rename(&temp, path));
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}

/// Linear RGB irradiance multipliers for world-space surface normals.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct AmbientConfig {
    pub sky: glam::Vec3,
    pub horizon: glam::Vec3,
    pub ground: glam::Vec3,
    pub ibl_blend: f32,
    pub ibl_intensity: f32,
}

impl Default for AmbientConfig {
    fn default() -> Self {
        Self {
            sky: glam::vec3(0.16, 0.21, 0.30),
            horizon: glam::vec3(0.115, 0.13, 0.155),
            ground: glam::vec3(0.085, 0.065, 0.05),
            ibl_blend: 0.5,
            ibl_intensity: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct BloomConfig {
    pub intensity: f32,
    pub scatter: f32,
    pub firefly_suppression: bool,
}

impl Default for BloomConfig {
    fn default() -> Self {
        Self {
            intensity: 0.3,
            scatter: 0.65,
            firefly_suppression: true,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct PhysicsConfig {
    #[serde(rename = "*comment*", skip_serializing_if = "Option::is_none")]
    comments: Option<serde_json::Value>,
    pub max_climb_angle: f32,
    pub ground_snap_distance: f32,
    pub ground_adhesion_strength: f32,
    pub ground_normal_y: f32,
    pub steep_surface_friction: f32,
    pub corpse_lifetime_seconds: f32,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            comments: None,
            max_climb_angle: 45.0,
            ground_snap_distance: 0.15,
            ground_adhesion_strength: 0.65,
            ground_normal_y: 0.9,
            steep_surface_friction: 0.1,
            corpse_lifetime_seconds: 120.0,
        }
    }
}

impl PhysicsConfig {
    pub fn min_climb_normal_y(&self) -> f32 {
        self.max_climb_angle.clamp(0.0, 90.0).to_radians().cos().max(0.0)
    }
}

#[derive(Deserialize, Serialize, Debug)]
pub struct GameConfig {
    pub game_title: String,
    pub cell_size: f32,
    pub win_width: f32,
    pub win_height: f32,
    pub window_mode: String,
    pub grid_height: usize,
    pub grid_width: usize,
    pub vsync: bool,
    pub debug_mode: bool,
    pub fps_counter: bool,
    pub render_gizmos: bool,
    #[serde(default)]
    pub shadow_debug: bool,
    #[serde(default)]
    pub physics: PhysicsConfig,
    #[serde(default)]
    pub ambient: AmbientConfig,
    #[serde(default)]
    pub ambient_occlusion: AmbientOcclusionConfig,
    #[serde(default)]
    pub material_lighting: MaterialLighting,
    #[serde(default)]
    pub directional_light: DirectionalLightConfig,
    #[serde(default)]
    pub moon: SkyDiskConfig,
    #[serde(default)]
    pub fog: FogConfig,
    #[serde(default = "FogConfig::daylight")]
    pub day_fog: FogConfig,
    #[serde(default)]
    pub bloom: BloomConfig,
    pub msaa_level: i32,
    pub fxaa_level: FxaaLevels,
    pub font_family: String,
    #[serde(default)]
    pub encounter_intro: crate::encounter_intro::IntroConfig,
    pub spawn_system_enabled: bool,
    #[serde(default)]
    pub webgl_compatibility_mode: bool,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            game_title: "Spaghetti Engine".to_string(),
            cell_size: 1.0,
            win_width: 2560.0,
            win_height: 1440.0,
            window_mode: "Fullscreen".to_string(),
            grid_height: 100,
            grid_width: 100,
            vsync: true,
            debug_mode: true,
            fps_counter: true,
            render_gizmos: false,
            shadow_debug: false,
            physics: PhysicsConfig::default(),
            ambient: AmbientConfig::default(),
            ambient_occlusion: AmbientOcclusionConfig::default(),
            material_lighting: MaterialLighting::default(),
            directional_light: DirectionalLightConfig::default(),
            moon: SkyDiskConfig::default(),
            fog: FogConfig::default(),
            day_fog: FogConfig::daylight(),
            bloom: BloomConfig::default(),
            msaa_level: 16,
            fxaa_level: FxaaLevels::Off,
            font_family: "Weiholmir".to_string(),
            encounter_intro: Default::default(),
            spawn_system_enabled: true,
            webgl_compatibility_mode: false,
        }
    }
}

impl Config for GameConfig {}
