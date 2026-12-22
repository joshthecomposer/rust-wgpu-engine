use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{config::Config, enums_types::AnimationType};

/// Configuration mapping weapon types to ability pools.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WeaponAnimMapHelper {
    pub weapon_types: HashMap<String, WeaponActionsHelper>,
}

impl Config for WeaponAnimMapHelper {}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WeaponActionsHelper {
    #[serde(default)]
    pub do_upper_body_blend: bool,
    #[serde(default)]
    pub allow_air_attacks: bool,
    pub basic_chain: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basic_trail: Option<String>,
    #[serde(skip)]
    pub basic_chain_default: Vec<String>,
    pub dash: String,
    pub block: String,
}

impl WeaponActionsHelper {
    pub fn basic_trail_for(&self, animation: &AnimationType) -> Option<&str> {
        let trail = self.basic_trail.as_deref()?;
        self.basic_chain
            .iter()
            .any(|clip| AnimationType::from_str(clip).as_ref() == Some(animation))
            .then_some(trail)
    }

    pub fn layered_basic(&self) -> Option<AnimationType> {
        if !self.do_upper_body_blend {
            return None;
        }
        AnimationType::from_str(self.basic_chain.first()?)
    }
}
