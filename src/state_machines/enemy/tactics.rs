use super::enemy_behavior_tree::{ActionKind, BtContext};
use crate::enums_types::AnimationType;
use rand::{seq::IndexedRandom, Rng};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
enum Intent {
    CloseDistance,
    Observe,
    Single,
    Double,
    Triple,
    Dodge,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
struct Choice {
    intent: Intent,
    approach: u32,
    engagement: u32,
    melee: u32,
    cooldown: f32,
    #[serde(default)]
    recovery: [f32; 2],
}

#[derive(Clone, Deserialize, Serialize)]
pub struct TacticalMelee {
    pursuit_distance: f32,
    engagement_distance: f32,
    melee_distance: f32,
    combo_reach: f32,
    roll_counterattack_range: f32,
    #[serde(default)]
    roll_counterattack_hyper_armor: bool,
    approach_timeout: f32,
    observe_seconds: [f32; 2],
    reaction_seconds: [f32; 2],
    reaction_chance: f64,
    choices: Vec<Choice>,
    // Each enemy owns its tree. Never serialize a live fight into the profile.
    #[serde(skip)]
    memory: RefCell<Memory>,
}

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Decide,
    Observe {
        remaining: f32,
        reaction: Option<f32>,
    },
    Approach {
        intent: Intent,
        stop: f32,
        remaining: f32,
    },
    Swing {
        completed: u8,
        total: u8,
    },
    Roll,
    CounterTurn(f32),
    CounterSwing,
    Breakout,
    Recover(f32, ActionKind),
}

#[derive(Clone, Default)]
struct Memory {
    phase: Phase,
    last_swing: Option<AnimationType>,
    last_choice: Option<Intent>,
    cooldowns: [f32; 6],
}

fn sample([min, max]: [f32; 2]) -> f32 {
    rand::rng().random_range(min..=max.max(min))
}

impl TacticalMelee {
    pub(super) fn counter_protected(&self, clip: &crate::animation::animation::Animation) -> bool {
        self.roll_counterattack_hyper_armor
            && match self.memory.borrow().phase {
                Phase::CounterTurn(_) => true,
                Phase::CounterSwing => clip.has_remaining_damage_frames(),
                _ => false,
            }
    }

    fn choose(&self, memory: &Memory, distance: f32) -> Option<Intent> {
        self.choices
            .choose_weighted(&mut rand::rng(), |choice| {
                let intent = choice.intent;
                if memory.cooldowns[intent as usize] > 0.0
                    || (intent == Intent::Observe && memory.last_choice == Some(intent))
                {
                    0
                } else if distance <= self.melee_distance {
                    choice.melee
                } else if distance <= self.engagement_distance {
                    choice.engagement
                } else {
                    choice.approach
                }
            })
            .ok()
            .map(|choice| choice.intent)
    }

    fn finish(&self, m: &mut Memory, intent: Intent) -> ActionKind {
        let recovery = self
            .choices
            .iter()
            .find(|c| c.intent == intent)
            .map_or(0.0, |choice| {
                m.cooldowns[intent as usize] = choice.cooldown;
                sample(choice.recovery)
            });
        let action = if intent == Intent::Dodge {
            ActionKind::DodgeRecovery
        } else {
            ActionKind::Idle
        };
        m.phase = Phase::Recover(recovery, action);
        action
    }

    fn start_attack(m: &mut Memory, intent: Intent) -> ActionKind {
        let total = match intent {
            Intent::Triple => 3,
            Intent::Double => 2,
            _ => 1,
        };
        m.phase = Phase::Swing {
            completed: 1,
            total,
        };
        ActionKind::StartCombo
    }

    pub fn decide(&self, ctx: &BtContext) -> Option<ActionKind> {
        let m = &mut *self.memory.borrow_mut();
        for cooldown in &mut m.cooldowns {
            *cooldown = (*cooldown - ctx.dt).max(0.0);
        }
        let new_swing = ctx.player_swing.is_some() && ctx.player_swing != m.last_swing;
        m.last_swing = ctx.player_swing;

        if ctx.staggered {
            // Discard the interrupted plan. The orchestrator chooses the breakout.
            m.phase = if ctx.breakout {
                Phase::Breakout
            } else {
                Phase::Decide
            };
        }
        if ctx.breakout || ctx.action_locked {
            return None;
        }
        if !ctx.can_see_player {
            m.phase = Phase::Decide;
            return Some(ActionKind::Idle);
        }
        Some(self.advance(m, ctx, new_swing))
    }

    fn advance(&self, m: &mut Memory, ctx: &BtContext, new_swing: bool) -> ActionKind {
        use ActionKind::{ChasePlayer, Dodge, Observe};
        match m.phase {
            Phase::Swing { completed, total } => {
                if completed < total && ctx.distance <= self.combo_reach {
                    m.phase = Phase::Swing {
                        completed: completed + 1,
                        total,
                    };
                    return ActionKind::AttackPlayer;
                }
                let executed = match completed {
                    1 => Intent::Single,
                    2 => Intent::Double,
                    _ => Intent::Triple,
                };
                return self.finish(m, executed);
            }
            Phase::Roll | Phase::Breakout if ctx.rolling => {
                // Blend out before measuring range: the roll still moves during the blend.
                m.phase = Phase::Roll;
                return ActionKind::DodgeRecovery;
            }
            Phase::Roll => {
                let recovery = self.finish(m, Intent::Dodge);
                if ctx.distance > self.roll_counterattack_range {
                    return recovery;
                }
                // Commit once, even if the player retreats while we turn.
                // Bound tracking so circling the enemy cannot stall the counter.
                m.phase = Phase::CounterTurn(0.25);
                return ActionKind::DodgeRecovery;
            }
            Phase::CounterTurn(time) if !ctx.facing_player && time > ctx.dt => {
                m.phase = Phase::CounterTurn(time - ctx.dt);
                return ActionKind::DodgeRecovery;
            }
            Phase::CounterTurn(_) => {
                m.phase = Phase::CounterSwing;
                return ActionKind::StartCombo;
            }
            Phase::CounterSwing => return self.finish(m, Intent::Single),
            Phase::Breakout => return self.finish(m, Intent::Single),
            Phase::Recover(time, action) if time > ctx.dt => {
                m.phase = Phase::Recover(time - ctx.dt, action);
                return action;
            }
            _ => {}
        }

        if ctx.distance > self.pursuit_distance {
            m.phase = Phase::Decide;
            m.last_choice = None;
            return ChasePlayer;
        }
        match m.phase {
            Phase::Approach {
                intent,
                stop,
                remaining,
            } if remaining > ctx.dt => {
                if ctx.distance > stop {
                    m.phase = Phase::Approach {
                        intent,
                        stop,
                        remaining: remaining - ctx.dt,
                    };
                    return ChasePlayer;
                }
                if intent != Intent::CloseDistance {
                    return Self::start_attack(m, intent);
                }
            }
            Phase::Observe {
                remaining,
                mut reaction,
            } => {
                let threatened =
                    ctx.distance <= self.engagement_distance && ctx.player_swing.is_some();
                if !threatened {
                    reaction = None;
                } else if new_swing {
                    reaction = (m.cooldowns[Intent::Dodge as usize] == 0.0
                        && rand::rng().random_bool(self.reaction_chance.clamp(0.0, 1.0)))
                    .then(|| sample(self.reaction_seconds));
                } else if let Some(delay) = reaction {
                    if delay <= ctx.dt {
                        self.finish(m, Intent::Observe);
                        m.phase = Phase::Roll;
                        return Dodge;
                    }
                    reaction = Some(delay - ctx.dt);
                }
                if remaining > ctx.dt || reaction.is_some() {
                    m.phase = Phase::Observe {
                        remaining: remaining - ctx.dt,
                        reaction,
                    };
                    return Observe;
                }
                self.finish(m, Intent::Observe);
            }
            _ => {}
        }

        let Some(intent) = self.choose(m, ctx.distance) else {
            m.phase = Phase::Decide;
            return Observe;
        };
        m.last_choice = Some(intent);
        match intent {
            Intent::Observe => {
                m.phase = Phase::Observe {
                    remaining: sample(self.observe_seconds),
                    reaction: None,
                };
                Observe
            }
            Intent::Dodge => {
                m.phase = Phase::Roll;
                Dodge
            }
            _ if ctx.distance > self.melee_distance => {
                let stop =
                    if intent == Intent::CloseDistance && ctx.distance > self.engagement_distance {
                        self.engagement_distance
                    } else {
                        self.melee_distance
                    };
                m.phase = Phase::Approach {
                    intent,
                    stop,
                    remaining: self.approach_timeout,
                };
                ChasePlayer
            }
            _ => Self::start_attack(m, intent),
        }
    }
}

#[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
impl TacticalMelee {
    pub(crate) fn debug_lines(
        &self,
        distance: Option<f32>,
        stunned: bool,
        mut line: impl FnMut(String),
    ) {
        let m = self.memory.borrow();
        if let Some(d) = distance {
            let band = if d <= self.melee_distance {
                "Melee"
            } else if d <= self.engagement_distance {
                "Engagement"
            } else if d <= self.pursuit_distance {
                "Approach"
            } else {
                "Pursuit"
            };
            line(format!("Range     {band}"));
        }
        // Hitstun suspends tree updates and invalidates the previous plan.
        if stunned {
            line("Plan      Interrupted".into());
        } else {
            line(match m.phase {
                Phase::Decide if distance.is_some_and(|d| d > self.pursuit_distance) => {
                    "Plan      Pursue".into()
                }
                Phase::Decide => "Plan      Deciding".into(),
                Phase::Observe { remaining, .. } => {
                    format!("Observe   {:.2}s left", remaining.max(0.0))
                }
                Phase::Approach {
                    intent,
                    stop,
                    remaining,
                } => format!("Approach  {intent:?} to {stop:.2}m ({remaining:.2}s)"),
                Phase::Swing { completed, total } => {
                    format!("Combo     Swing {completed} / {total}")
                }
                Phase::Roll => "Plan      Dodge".into(),
                Phase::CounterTurn(_) => "Plan      Turn for counterattack".into(),
                Phase::CounterSwing => "Plan      Roll counterattack".into(),
                Phase::Breakout => "Plan      Breakout".into(),
                Phase::Recover(time, _) => format!("Recover   {time:.2}s left"),
            });
            if let Phase::Observe { reaction, .. } = m.phase {
                line(match reaction {
                    Some(delay) => format!("Reaction  Dodge in {delay:.2}s"),
                    None => "Reaction  None".into(),
                });
            }
        }
        line("Cooldowns".into());
        for choice in &self.choices {
            if choice.cooldown > 0.0 {
                let remaining = m.cooldowns[choice.intent as usize];
                let time = if remaining > 0.0 {
                    format!("{remaining:.2}s")
                } else {
                    "ready".into()
                };
                line(format!("  {:<12} {time}", format!("{:?}", choice.intent)));
            }
        }
    }
}
