use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::config::Config;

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
    #[serde(skip)]
    pub basic_chain_default: Vec<String>,
    pub dash: String,
    pub block: String,
}

impl WeaponActionsHelper {
    pub fn layered_basic(&self) -> Option<crate::enums_types::AnimationType> {
        if !self.do_upper_body_blend {
            return None;
        }
        crate::enums_types::AnimationType::from_str(self.basic_chain.first()?)
    }
}
