use serde::{Deserialize, Serialize};

use super::tactics::TacticalMelee;
use crate::{config::Config, enums_types::AnimationType};

use rand::seq::SliceRandom;

#[derive(Clone, Deserialize, Serialize)]
pub struct BehaviorTree {
    pub root: NodeId,
    pub nodes: Vec<BtNode>,
}

impl BehaviorTree {
    pub fn counter_protected(&self, clip: &crate::animation::animation::Animation) -> bool {
        matches!(self.nodes.get(self.root.0), Some(BtNode::TacticalMelee(node)) if node.counter_protected(clip))
    }

    pub fn new(kind: &str) -> Self {
        match kind {
            "crawler" => BehaviorTree::load_from_file("config/enemy_bt_crawler.json"),
            "orc_sword" => BehaviorTree::load_from_file("config/enemy_bt_orc_sword.json"),
            "melee" => BehaviorTree::load_from_file("config/enemy_bt_melee.json"),
            "ranged" => BehaviorTree::load_from_file("config/enemy_bt_ranged.json"),
            _ => {
                panic!("{} is not a valid behavior tree type", kind);
            }
        }
    }

    pub fn update(&self, ctx: &mut BtContext) -> BtStatus {
        self.visit_node(&self.root, ctx)
    }

    fn visit_node(&self, id: &NodeId, ctx: &mut BtContext) -> BtStatus {
        match &self.nodes[id.0] {
            BtNode::TacticalMelee(node) => {
                ctx.desired_action = node.decide(ctx);
                BtStatus::Running
            }
            BtNode::Action(node) => self.evaluate_action(node, ctx),
            BtNode::Condition(node) => self.evaluate_condition(node, ctx),
            BtNode::Sequence(node) => self.evaluate_sequence(node, ctx),
            BtNode::Selector(node) => self.evaluate_selector(node, ctx),
            BtNode::RandomSelector(node) => self.evaluate_random_selector(node, ctx),
        }
    }

    fn evaluate_action(&self, node: &ActionNode, ctx: &mut BtContext) -> BtStatus {
        ctx.desired_action = Some(node.action);
        match node.action {
            ActionKind::Idle => BtStatus::Success,
            _ => BtStatus::Running,
        }
    }

    fn evaluate_condition(&self, node: &ConditionNode, ctx: &mut BtContext) -> BtStatus {
        match node.condition {
            ConditionKind::Within { distance } => {
                if ctx.distance <= distance {
                    BtStatus::Success
                } else {
                    BtStatus::Failure
                }
            }
            ConditionKind::ReadyToLunge => {
                if ctx.can_lunge && ctx.facing_player {
                    BtStatus::Success
                } else {
                    BtStatus::Failure
                }
            }
            ConditionKind::CanSeePlayer => {
                if ctx.can_see_player {
                    BtStatus::Success
                } else {
                    BtStatus::Failure
                }
            }
            ConditionKind::InAggroRange => {
                if ctx.is_in_aggro_range {
                    BtStatus::Success
                } else {
                    BtStatus::Failure
                }
            }
            ConditionKind::InMeleeRange => {
                if ctx.is_in_melee_range {
                    BtStatus::Success
                } else {
                    BtStatus::Failure
                }
            }
            ConditionKind::InProjectileRange => {
                if ctx.is_in_projectile_range {
                    BtStatus::Success
                } else {
                    BtStatus::Failure
                }
            }
            ConditionKind::PlayerIsAttacking => {
                if ctx.player_is_attacking {
                    BtStatus::Success
                } else {
                    BtStatus::Failure
                }
            }
        }
    }

    fn evaluate_sequence(&self, node: &SequenceNode, ctx: &mut BtContext) -> BtStatus {
        for child in &node.children {
            match self.visit_node(&child, ctx) {
                BtStatus::Success => continue,
                BtStatus::Failure => return BtStatus::Failure,
                BtStatus::Running => return BtStatus::Running,
            }
        }

        BtStatus::Success
    }

    fn evaluate_selector(&self, node: &SelectorNode, ctx: &mut BtContext) -> BtStatus {
        for child in &node.children {
            match self.visit_node(&child, ctx) {
                BtStatus::Success => return BtStatus::Success,
                BtStatus::Failure => continue,
                BtStatus::Running => return BtStatus::Running,
            }
        }

        BtStatus::Failure
    }

    fn evaluate_random_selector(&self, node: &SelectorNode, ctx: &mut BtContext) -> BtStatus {
        let mut children = node.children.clone();

        let mut rng = rand::rng();
        children.shuffle(&mut rng);

        for child in &children {
            match self.visit_node(&child, ctx) {
                BtStatus::Success => return BtStatus::Success,
                BtStatus::Failure => continue,
                BtStatus::Running => return BtStatus::Running,
            }
        }

        BtStatus::Failure
    }

    #[allow(dead_code)]
    pub fn add_node(&mut self, node: BtNode) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(node);
        id
    }
}

impl Default for BehaviorTree {
    fn default() -> Self {
        Self {
            root: NodeId(0),
            nodes: Vec::new(),
        }
    }
}

impl Config for BehaviorTree {}

#[derive(Copy, Clone, Deserialize, Serialize)]
pub struct NodeId(pub usize);

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "node_type")]
pub enum BtNode {
    TacticalMelee(Box<TacticalMelee>),
    Action(ActionNode),
    Selector(SelectorNode),
    Sequence(SequenceNode),
    Condition(ConditionNode),
    RandomSelector(SelectorNode),
    // Inverter(InverterNode),
    // RepeatUntilFail(RepeatUntilFailNode),
}

#[derive(Clone, Deserialize, Serialize)]
pub struct SequenceNode {
    pub children: Vec<NodeId>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct SelectorNode {
    pub children: Vec<NodeId>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ActionNode {
    pub action: ActionKind,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ConditionNode {
    pub condition: ConditionKind,
}

#[derive(Debug, Deserialize, Clone, Serialize, Copy, PartialEq)]
pub enum ActionKind {
    Bite,
    Lunge,
    Observe,
    DodgeRecovery,
    StartCombo,
    Idle,
    ChasePlayer,
    AttackPlayer,
    Block,
    Dodge,
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub enum ConditionKind {
    Within { distance: f32 },
    ReadyToLunge,
    CanSeePlayer,
    InAggroRange,
    InMeleeRange,
    InProjectileRange,
    PlayerIsAttacking,
}

pub enum BtStatus {
    Success,
    Failure,
    Running,
}

#[derive(Default, Debug)]
pub struct BtContext {
    pub can_lunge: bool,
    pub can_see_player: bool,
    pub dt: f32,
    pub distance: f32,
    pub player_swing: Option<AnimationType>,
    pub action_locked: bool,
    pub staggered: bool,
    pub breakout: bool,
    pub rolling: bool,
    pub facing_player: bool,
    pub is_in_melee_range: bool,
    pub is_in_aggro_range: bool,
    pub is_in_projectile_range: bool,
    pub player_is_attacking: bool,

    pub desired_action: Option<ActionKind>,
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn weapon_trees_keep_their_existing_long_range_actions() {
    // At 10 units melee enemies pursue and staff users are already in firing range.
    for (profile, expected) in [
        ("melee", ActionKind::ChasePlayer),
        ("orc_sword", ActionKind::ChasePlayer),
        ("ranged", ActionKind::AttackPlayer),
    ] {
        let mut ctx = BtContext {
            can_see_player: true,
            distance: 10.0,
            is_in_projectile_range: true,
            is_in_aggro_range: true,
            ..Default::default()
        };
        let status = BehaviorTree::new(profile).update(&mut ctx);
        assert!(matches!(status, BtStatus::Running));
        assert_eq!(ctx.desired_action, Some(expected));
    }
}
