use crate::{
    config::Config,
    enums_types::{DamageVolume, DamageVolumeHelper},
};
use std::collections::HashMap;

use glam::{Quat, Vec3};
use rapier3d::prelude::RigidBodyType;
use serde::{Deserialize, Serialize};

use crate::enums_types::{AnimationType, HitboxShape, SoundType};

#[derive(Clone, Deserialize, Debug, Serialize)]
pub struct ItemBones {
    pub rh: usize,
    pub lh: usize,
}

#[derive(Deserialize, Debug, Serialize)]
pub struct EntityConfig {
    pub entity_types: HashMap<String, EntityTypeHelper>,
}

impl Default for EntityConfig {
    fn default() -> Self {
        Self {
            entity_types: HashMap::new(),
        }
    }
}

impl Config for EntityConfig {}

#[derive(Deserialize, Debug, Serialize, Clone)]
pub struct ItemBoneNames {
    pub rh: String,
    pub lh: String,
}

#[derive(Default, Deserialize, Debug, Serialize, Clone)]
pub struct WeaponEffects {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon_particles: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon_trail: Option<String>,
    #[serde(default)]
    pub weapon_particles_along_length: bool,
}

#[derive(Deserialize, Debug, Serialize, Clone)]
pub struct AnimationPropHelper {
    pub name: AnimationType,
    #[serde(flatten)]
    pub weapon_effects: WeaponEffects,
    pub one_shots: HashMap<SoundType, Vec<u32>>,
    #[serde(default)]
    pub continuous_sounds: Vec<SoundType>,
    #[serde(default)]
    pub hurtbox_activation: Option<Vec<Vec<u32>>>,
    #[serde(default)]
    pub hold_frame: Option<u32>,
    #[serde(default)]
    pub interrupt_frame: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hyper_armor: Option<Vec<[u32; 2]>>,
    #[serde(default = "default_true")]
    pub reset_on_change: bool,
    #[serde(default)]
    pub do_root_motion: bool,
    #[serde(default)]
    pub projectile_frame: Option<u32>,
    pub damage_volume: Option<DamageVolumeHelper>,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize, Debug, Serialize, Clone)]
pub struct EntityTypeHelper {
    pub rot_correction: Quat,
    pub rigid_body_type: Option<RigidBodyType>,
    pub scale_correction: Vec3,
    #[serde(default)]
    pub mesh_path: String,
    #[serde(default)]
    pub bone_path: Option<String>,
    #[serde(default)]
    pub animation_properties: Option<Vec<AnimationPropHelper>>,
    #[serde(default)]
    pub item_bones: Option<ItemBoneNames>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectile_light: Option<crate::lights::PointLight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectile_launch_sound: Option<SoundType>,
    /// Light attached to the entity itself, independent of any projectiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_light: Option<crate::lights::PointLight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive_strength: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stagger: Option<crate::enums_types::StaggerConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_reaction: Option<crate::enums_types::PlayerReaction>,
    pub aggro_range: Option<f32>,
    pub pickup_range: Option<f32>,
    pub hitbox: HitboxShape,
    #[serde(default)]
    pub total_mass: Option<f32>,
    #[serde(default)]
    pub root_bone: Option<String>,
}

impl Default for EntityTypeHelper {
    fn default() -> Self {
        Self {
            rot_correction: Quat::IDENTITY,
            rigid_body_type: None,
            scale_correction: Vec3::ONE,
            mesh_path: String::new(),
            bone_path: None,
            animation_properties: None,
            item_bones: None,
            projectile_light: None,
            projectile_launch_sound: None,
            point_light: None,
            emissive_strength: None,
            stagger: None,
            player_reaction: None,
            aggro_range: None,
            pickup_range: None,
            hitbox: HitboxShape::BoundingBox,
            total_mass: None,
            root_bone: None,
        }
    }
}

impl EntityTypeHelper {
    // pub fn from_ui_helper(ui_helper: &UiEntityTypeHelper) -> Self {
    //     Self {
    //         rot_correction: Quat::from_array(ui_helper.rot_correction),
    //         scale_correction: ui_helper.scale_correction.into(),
    //         mesh_path: ui_helper.mesh_path.clone(),
    //         bone_path: None,
    //         animation_properties: None,
    //         item_bones: None,
    //         aggro_range: if ui_helper.aggro_range > 0.0 {
    //             Some(ui_helper.aggro_range)
    //         } else {
    //             None
    //         },
    //         hitbox: HitboxShape::BoundingBox,
    //         total_mass: None,
    //     }
    // }
}

// This is currently for ImGUI saving a new entity type.
#[derive(Deserialize, Debug)]
pub struct UiEntityTypeHelper {
    pub entity_type: String,
    pub rot_correction: [f32; 4],
    pub scale_correction: [f32; 3],
    pub mesh_path: String,
    pub aggro_range: f32,
    pub hitbox: String,
    pub texture_path: String,
    pub total_mass: f32,

    pub r: f32,
    pub h: f32,
    pub hx: f32,
    pub hy: f32,
    pub hz: f32,
}

impl Default for UiEntityTypeHelper {
    fn default() -> Self {
        Self {
            entity_type: String::new(),
            rot_correction: [0.0, 0.0, 0.0, 1.0],
            scale_correction: [1.0, 1.0, 1.0],
            mesh_path: String::new(),
            aggro_range: 0.0,
            hitbox: String::new(),
            texture_path: String::new(),
            total_mass: 0.0,

            r: 0.0,
            h: 0.0,
            hx: 0.0,
            hy: 0.0,
            hz: 0.0,
        }
    }
}
