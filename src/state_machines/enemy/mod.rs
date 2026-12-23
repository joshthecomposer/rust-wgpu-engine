pub mod bt_system;
pub mod crawler;
pub mod enemy_behavior_tree;
pub mod orchestrator;
mod tactics;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum EnemyAiMode {
    Idle,
    ChaseOnly,
    #[default]
    Full,
}

pub(crate) struct EnemyProfile {
    pub entity_type: &'static str,
    pub behavior_tree: &'static str,
}

impl EnemyProfile {
    pub fn for_weapon(weapon: &str) -> Self {
        match weapon {
            "OrcSword" => Self {
                entity_type: "psx_knight",
                behavior_tree: "orc_sword",
            },
            "DoubleAxe" | "Dagger" => Self {
                entity_type: "psx_knight",
                behavior_tree: "melee",
            },
            "FireStaff" | "IceStaff" | "Staff" => Self {
                entity_type: "PlagueDoctor",
                behavior_tree: "ranged",
            },
            other => panic!("Missing enemy profile for {other}"),
        }
    }
}
