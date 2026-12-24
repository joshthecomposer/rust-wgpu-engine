use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::enums_types::SoundType;

#[derive(Deserialize, Serialize, Debug)]
pub struct SoundConfig {
    pub sounds: HashMap<SoundType, String>,
    pub master_volume: f32,
    pub bgm: f32,
    pub sfx: f32,
    pub voice: f32,
    pub ui: f32,
    pub ambience: f32,
}

impl Default for SoundConfig {
    fn default() -> Self {
        let mut sounds = HashMap::new();
        sounds.insert(SoundType::MooseHuff, "event:/moose3D".to_string());
        sounds.insert(SoundType::Footstep, "event:/footstep".to_string());
        sounds.insert(SoundType::TickStep, "event:/tick_step".to_string());
        sounds.insert(SoundType::TickLand, "event:/tick_land".to_string());
        sounds.insert(SoundType::Music, "event:/music".to_string());
        sounds.insert(SoundType::Ambience, "event:/ambience".to_string());
        sounds.insert(SoundType::Wind, "event:/wind".to_string());
        sounds.insert(SoundType::ThroatSinging, "event:/throat_singing".to_string());
        sounds.insert(SoundType::StartGame, "event:/start_game".to_string());
        sounds.insert(SoundType::StartWave, "event:/start_wave".to_string());
        sounds.insert(SoundType::StopRunning, "event:/stop_running".to_string());
        sounds.insert(SoundType::Jump, "event:/jump".to_string());
        sounds.insert(SoundType::Land, "event:/land".to_string());
        sounds.insert(
            SoundType::LaunchFireball,
            "event:/launch_fireball".to_string(),
        );
        sounds.insert(SoundType::Whee, "event:/whee".to_string());
        sounds.insert(SoundType::Bloop, "event:/bloop".to_string());

        Self {
            sounds,
            master_volume: 1.0,
            bgm: 1.0,
            sfx: 1.0,
            voice: 1.0,
            ui: 1.0,
            ambience: 1.0,
        }
    }
}

impl Config for SoundConfig {}
