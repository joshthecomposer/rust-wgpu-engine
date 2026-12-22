use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Deserialize, Debug, Serialize, Clone, Default)]
pub struct WorldData {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emitters: Vec<EmitterPlacement>,
    pub entities: Vec<EntityInstance>,
}

#[derive(Deserialize, Debug, Serialize, Clone, Default)]
pub struct EmitterPlacement {
    pub preset: String,
    #[serde(default)]
    pub attachment: Attachment,
    #[serde(default)]
    pub offset: Vec3,
}

#[derive(Deserialize, Debug, Serialize, Clone, Default)]
pub enum Attachment {
    #[default]
    World,
    Camera,
    CameraXZ,
    Player,
    Entity(String),
}

impl Config for WorldData {}

// =============================================================
// Helpers
// =============================================================
#[derive(Deserialize, Debug, Serialize, Clone)]
pub struct EntityInstance {
    pub entity_type: String,
    #[serde(default)]
    pub faction: Option<String>,
    pub position: Vec3,
    pub rotation: Quat,
    #[serde(default)]
    pub weapons: Option<Vec<EntityInstance>>,
    #[serde(default)]
    pub base_speed: Option<f32>,
    #[serde(default)]
    pub health: Option<f32>,
    #[serde(default)]
    pub max_health: Option<f32>,
    #[serde(default)]
    pub mana: Option<f32>,
    #[serde(default)]
    pub max_mana: Option<f32>,
    #[serde(default)]
    pub level: Option<u32>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub jump_height: Option<f32>,
    #[serde(default)]
    pub cleanup_timer: Option<f32>,
    #[serde(default)]
    pub pickup_range: Option<f32>,
}

impl EntityInstance {
    pub fn new(entity_type: String, position: Vec3, rotation: Quat) -> Self {
        Self {
            entity_type,
            faction: None,
            position,
            rotation,
            weapons: None,
            base_speed: None,
            health: None,
            max_health: None,
            mana: None,
            max_mana: None,
            level: None,
            name: None,
            jump_height: None,
            cleanup_timer: None,
            pickup_range: None,
        }
    }
}

// fn snap(v: f64, precision: u32) -> f64 {
//     let factor = 10f64.powi(precision as i32);
//     (v * factor).round() / factor
// }
