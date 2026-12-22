use crate::{config::Config, enums_types::FxaaLevels};
use serde::{Deserialize, Serialize};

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
    pub bloom: BloomConfig,
    pub msaa_level: i32,
    pub fxaa_level: FxaaLevels,
    pub font_family: String,
    pub spawn_system_enabled: bool,
    #[serde(default)]
    pub webgl_compatibility_mode: bool,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            game_title: "Spaghetti Engine".to_string(),
            cell_size: 1.0,
            win_width: 1280.0,
            win_height: 720.0,
            window_mode: "Windowed".to_string(),
            grid_height: 100,
            grid_width: 100,
            vsync: true,
            debug_mode: true,
            fps_counter: true,
            render_gizmos: false,
            shadow_debug: false,
            physics: PhysicsConfig::default(),
            bloom: BloomConfig::default(),
            msaa_level: 16,
            fxaa_level: FxaaLevels::Off,
            font_family: "Weiholmir".to_string(),
            spawn_system_enabled: true,
            webgl_compatibility_mode: false,
        }
    }
}

impl Config for GameConfig {}
