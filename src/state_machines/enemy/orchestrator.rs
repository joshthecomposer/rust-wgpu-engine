use glam::Quat;
use rand::Rng;

use crate::{
    command_buffer::{CommandBuffer, ImpulseKind, LocoCmd, LocoIntent, LocoSpace},
    entity_manager::EntityManager,
    enums_types::{AnimationType, LifeState},
    state_machines::enemy::enemy_behavior_tree::ActionKind,
};

pub fn update(em: &mut EntityManager, cmds: &mut CommandBuffer, _dt: f32) {
    let enemy_ids = em.get_ids_for_faction("Enemy");

    let player_id = em.get_player_id();

    for eid in enemy_ids {
        let Some(animator) = em.animators.get_mut(eid) else {
            eprintln!("Missing animator");
            continue;
        };

        let Some(anim) = animator.get_next_animation() else {
            eprintln!("Anim not found!");
            return;
        };

        let anim_name = animator.next_animation;

        let Some(ctrl) = em.enemy_controllers.get_mut(eid) else {
            continue;
        };

        if em.healths.get(eid).is_some_and(|h| *h <= 0.0) && ctrl.life_state == LifeState::Alive {
            ctrl.life_state = LifeState::Dying;
            em.pending_deaths.push(eid);
        }
        if ctrl.life_state != LifeState::Alive {
            continue;
        }
        if animator.in_hitstun() {
            continue;
        }

        let weap_id = em.active_items.get(eid).and_then(|w| w.right_hand);
        if ctrl.crawler.as_ref().is_some_and(|state| state.busy()) {
            if anim_name == AnimationType::Bite && anim.current_segment.get() < 20 {
                face_player(&em.transforms, cmds, eid, player_id);
            }
            continue;
        }
        let mut desired_action = ctrl.desired_action;
        if ctrl.breakout_ready() {
            ctrl.reaction = Default::default();
            // Use the same weapon lookup and action execution as the regular AI.
            if let Some(weapon) = weap_id
                .filter(|id| em.weapon_abilities.contains(*id))
                .and_then(|id| em.weapon_helper.get(id))
            {
                let available = |name: &str| {
                    AnimationType::from_str(name)
                        .is_some_and(|clip| animator.animations.contains_key(&clip))
                };
                let can_roll = available(&weapon.dash);
                let can_attack = weapon
                    .basic_chain
                    .first()
                    .is_some_and(|name| available(name));
                if can_roll || can_attack {
                    let dodge = can_roll
                        && (!can_attack
                            || em
                                .rng
                                .random_bool(ctrl.stagger.dodge_chance.clamp(0.0, 1.0)));
                    desired_action = Some(if dodge {
                        ActionKind::Dodge
                    } else {
                        ActionKind::AttackPlayer
                    });
                    ctrl.reaction.armor_remaining = ctrl.stagger.breakout_hyper_armor_duration;
                }
            }
        }
        let leaving_block =
            ctrl.current_action == ActionKind::Block && desired_action != Some(ActionKind::Block);

        if leaving_block {
            cmds.set_anim_hold(eid, AnimationType::Block, false, weap_id);
        }

        let can_switch_action = anim.can_interrupt() || leaving_block;

        let next_action = if can_switch_action {
            desired_action
        } else {
            Some(ctrl.current_action)
        };

        match next_action {
            Some(action @ (ActionKind::Bite | ActionKind::Lunge)) => {
                let Some(state) = ctrl.crawler.as_mut() else {
                    continue;
                };
                cmds.set_linvel(eid, ImpulseKind::Locomotion, glam::Vec3::ZERO);
                let attack = if action == ActionKind::Lunge {
                    AnimationType::Lunge
                } else {
                    AnimationType::Bite
                };
                state.start();
                ctrl.current_action = action;
                face_player(&em.transforms, cmds, eid, player_id);
                cmds.next_anim(eid, attack, None);
            }
            Some(action @ (ActionKind::Idle | ActionKind::Observe | ActionKind::DodgeRecovery)) => {
                cmds.next_anim(eid, AnimationType::Idle, weap_id);
                ctrl.current_action = action;
                // Turning during the outgoing roll would redirect its root motion.
                if animator.current_animation == AnimationType::Roll {
                    continue;
                }
                // Stop the approach without overriding knockback or root motion.
                cmds.loco.push(LocoCmd {
                    target: eid,
                    intent: LocoIntent { x: 0.0, z: 0.0 },
                    allow_trans: true,
                    allow_rot: false,
                    space: LocoSpace::World,
                });
                if action != ActionKind::Idle {
                    face_player(&em.transforms, cmds, eid, player_id);
                }
            }
            Some(ActionKind::ChasePlayer) => {
                if anim.can_interrupt() {
                    if let Some(pid) = player_id {
                        let ptrans = em.transforms.get(pid).unwrap();
                        let etrans = em.transforms.get(eid).unwrap();
                        em.destinations.insert(eid, ptrans.position);
                        cmds.next_anim(eid, AnimationType::Run, weap_id);
                        ctrl.current_action = ActionKind::ChasePlayer;

                        let intent =
                            LocoIntent::build_ai_loco_intent(etrans.position, ptrans.position);

                        if !intent.is_zero() {
                            cmds.loco.push(LocoCmd {
                                target: eid,
                                intent,
                                allow_trans: true,
                                allow_rot: true,
                                space: LocoSpace::World,
                            });
                        }
                    }
                }
            }
            Some(ActionKind::StartCombo | ActionKind::AttackPlayer) => {
                if anim.can_interrupt() {
                    if next_action == Some(ActionKind::StartCombo) {
                        cmds.reset_attacks(eid, weap_id);
                    }
                    cmds.next_anim_from_lookup(eid, "basic".to_string(), weap_id);
                    ctrl.current_action = ActionKind::AttackPlayer;
                }

                if next_action == Some(ActionKind::StartCombo)
                    || matches!(
                        anim_name,
                        AnimationType::Stagger
                            | AnimationType::Basic1
                            | AnimationType::Basic2
                            | AnimationType::Basic3
                            | AnimationType::OSBasic1
                            | AnimationType::OSBasic2
                            | AnimationType::OSBasic3
                    )
                {
                    if let Some(pid) = player_id {
                        em.destinations
                            .insert(eid, em.transforms.get(pid).unwrap().position);
                    }
                    face_player(&em.transforms, cmds, eid, player_id);
                }
            }
            Some(ActionKind::Block) => {
                ctrl.current_action = ActionKind::Block;

                if animator.next_animation != AnimationType::Block && anim.can_interrupt() {
                    cmds.next_anim(eid, AnimationType::Block, weap_id);
                }

                if let Some(block_anim) = animator.animations.get(&AnimationType::Block) {
                    match block_anim.hold_frame {
                        Some(hold_frame) => {
                            if block_anim.current_segment.get() >= hold_frame {
                                cmds.set_anim_hold(eid, AnimationType::Block, true, weap_id);
                            }
                        }
                        None => {
                            cmds.set_anim_hold(eid, AnimationType::Block, true, weap_id);
                        }
                    }
                }
            }
            Some(ActionKind::Dodge) => {
                if anim.can_interrupt() {
                    if let Some(pid) = player_id {
                        let ppos = em.transforms.get(pid).unwrap().position;
                        let en_pos = em.transforms.get(eid).unwrap().position;
                        let mut away = en_pos - ppos;
                        away.y = 0.0;
                        if away.length_squared() > 1e-6 {
                            let away = away.normalize();
                            let yaw = f32::atan2(away.x, away.z);
                            let q = Quat::from_rotation_y(yaw);
                            let t = em.transforms.get_mut(eid).unwrap();
                            t.rotation = q;
                            if let Some(r) = em.rotators.get_mut(eid) {
                                r.cur_rot = q;
                                r.next_rot = q;
                                r.blend_factor = 0.0;
                            }
                            cmds.set_rot(eid, ImpulseKind::Locomotion, q);
                        }
                    }
                    cmds.next_anim_from_lookup(eid, "dash".to_string(), weap_id);
                    ctrl.current_action = ActionKind::Dodge;
                }
            }
            None => {}
        }
    }
}

fn face_player(
    transforms: &crate::sparse_set::SparseSet<crate::enums_types::Transform>,
    cmds: &mut CommandBuffer,
    eid: usize,
    player: Option<usize>,
) {
    let Some(pid) = player else { return };
    let pos = transforms.get(eid).unwrap().position;
    let target = transforms.get(pid).unwrap().position;
    if pos.distance_squared(target) <= 1e-6 {
        return;
    }
    let intent = LocoIntent::build_ai_loco_intent(pos, target);
    if !intent.is_zero() {
        cmds.loco.push(LocoCmd {
            target: eid,
            intent,
            allow_trans: false,
            allow_rot: true,
            space: LocoSpace::World,
        });
    }
}
