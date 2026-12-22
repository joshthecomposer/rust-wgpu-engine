use crate::{
    command_buffer::{AnimOp, CommandBuffer, LocoCmd, LocoIntent, LocoSpace},
    entity_manager::EntityManager,
    enums_types::{AnimationType, BufferedAction, CombatState, ControlState, LifeState, LocoState},
    input::InputState,
    state_machines::player::{
        combat::combat_state_machine,
        loco::{ability_is_ready, locomotion_state_machine, transition_to_combat, update_jump},
    },
    util::constants::{BASIC, DEFENSIVE, EVADE, SKILL1, SKILL2, ULTIMATE},
};

use winit::keyboard::KeyCode;

pub fn player_state_orchestrator(
    em: &mut EntityManager,
    assets: &crate::world::WorldAssets,
    input: &InputState,
    cmds: &mut CommandBuffer,
    dt: f32,
) {
    let Some(player_id) = em.get_player_id() else {
        return;
    };

    let Some(ctrl) = em.player_controllers.get_mut(player_id) else {
        return;
    };

    if em.healths.get(player_id).is_some_and(|h| *h <= 0.0) && ctrl.life_state == LifeState::Alive {
        ctrl.life_state = LifeState::Dying;
        em.pending_deaths.push(player_id);
    }
    if ctrl.life_state != LifeState::Alive {
        return;
    }
    let Some(animator) = em.animators.get_mut(player_id) else {
        eprintln!("Missing animator");
        return;
    };

    let weap_id = em.active_items.get(player_id).and_then(|w| w.right_hand);
    ctrl.stagger_remaining = (ctrl.stagger_remaining - dt).max(0.0);
    ctrl.stagger_resistance = (ctrl.stagger_resistance - dt).max(0.0);

    // A grounded evade takes priority even during hitstun or a committed attack.
    let rolling = animator.next_animation == AnimationType::Roll;
    let roll = animator.animations.get(&AnimationType::Roll);
    let grounded = em
        .grounded_states
        .get(player_id)
        .is_some_and(|gs| gs.is_grounded);
    let start_roll = grounded
        && input.lshift_just_pressed()
        && roll.is_some_and(|clip| {
            !rolling
                || clip.can_interrupt()
                || ctrl
                    .reaction
                    .roll_restart_frame
                    .is_some_and(|frame| clip.current_segment.get() >= frame)
        });

    // Ready skills can break hitstun, a basic swing or a held block. Keep the
    // normal input buffer while a roll or another skill is committed.
    let start_skill = !start_roll
        && grounded
        && !rolling
        && ctrl.control_state != ControlState::Locked
        && matches!(
            ctrl.combat_state,
            None | Some(CombatState::Basic | CombatState::Defensive)
        )
        && skill_just_pressed(input).is_some_and(|skill| {
            let Some(weapon) = weap_id else { return false };
            let Some(abilities) = em.weapon_abilities.get_mut(weapon) else {
                return false;
            };
            transition_to_combat(
                player_id,
                ctrl,
                cmds,
                skill,
                weapon,
                abilities,
                &em.abilities_config,
            )
        });
    if start_roll || start_skill {
        animator.cancel_upper_body_layer();
        if let Some(block) = animator.animations.get_mut(&AnimationType::Block) {
            block.do_hold = false;
        }
        if rolling {
            animator.reset_clip_on_change(AnimationType::Roll);
            animator.root_motion_state.reset_tracking();
        }
        em.knockbacks.remove(player_id);
        ctrl.stagger_remaining = 0.0;
        ctrl.queued_action = None;
        ctrl.combat_time = 0.0;
        ctrl.loco_state = LocoState::Idle;
        ctrl.particle_cmd_issued = false;
        cmds.reset_attacks(player_id, weap_id);
        if start_skill {
            return;
        }
        ctrl.control_state = ControlState::Combat;
        ctrl.combat_state = Some(CombatState::Evade);
        cmds.next_anim(player_id, AnimationType::Roll, weap_id);
        cmds.loco.push(LocoCmd {
            target: player_id,
            intent: LocoIntent::build_loco_intent(input),
            allow_trans: false,
            allow_rot: true,
            space: LocoSpace::Camera,
        });
        return;
    }
    if ctrl.stagger_remaining > 0.0 {
        return;
    }
    if rolling && weap_id.is_none() {
        if !roll.is_some_and(|clip| clip.can_interrupt()) {
            return;
        }
        ctrl.control_state = ControlState::Player;
        ctrl.combat_state = None;
        ctrl.loco_state = LocoState::Init;
    }

    let spine = &assets
        .animation(*em.model_ids.get(player_id).unwrap())
        .library
        .rig
        .spine;
    let layered_clip = weap_id
        .and_then(|id| em.weapon_helper.get(id))
        .and_then(|weapon| weapon.layered_basic())
        .filter(|clip| !spine.is_empty() && animator.animations.contains_key(clip));
    if layered_clip.is_none() {
        animator.cancel_upper_body_layer();
    } else if input.just_pressed(KeyCode::F8) {
        animator.upper_body_layer.disabled = !animator.upper_body_layer.disabled;
        println!(
            "Upper-body layer enabled: {}",
            !animator.upper_body_layer.disabled
        );
    }

    if let Some(buffered_action) = input.collect_combat_input() {
        let weapon_abilities = weap_id.and_then(|id| em.weapon_abilities.get(id));

        if ability_is_ready(buffered_action, weapon_abilities) {
            ctrl.queued_action = Some(BufferedAction {
                action: buffered_action,
                ttl: 0.21,
            });
        }
    };

    if let Some(buf) = &mut ctrl.queued_action {
        buf.ttl -= dt;
        if buf.ttl <= 0.0 {
            ctrl.queued_action = None;
        }
    }

    let skellington = em.skellingtons.get(player_id).unwrap();
    let Some(gs) = em.grounded_states.get(player_id) else {
        eprintln!("We need a grounded state for player to work right");
        return;
    };

    let trans = em.transforms.get(player_id).unwrap();
    let pos = trans.position;

    let first_command = cmds.anim.len();
    let intent = LocoIntent::build_loco_intent(input);
    let air_enabled = layered_clip.is_some()
        && !animator.upper_body_layer.disabled
        && weap_id
            .and_then(|id| em.weapon_helper.get(id))
            .is_some_and(|w| w.allow_air_attacks)
        && [AnimationType::Jump, AnimationType::Freefall]
            .iter()
            .all(|k| animator.animations.contains_key(k));
    let continuing =
        ctrl.control_state == ControlState::Combat && animator.playing_upper_body_layer();
    let in_jump = matches!(ctrl.loco_state, LocoState::Jumping | LocoState::Airborne);
    let attack_in_air = ctrl.control_state == ControlState::Player
        && in_jump
        && air_enabled
        && input.left_mouse_just_pressed();
    let jump_with_attack = !in_jump
        && air_enabled
        && gs.is_grounded
        && input.space_just_pressed()
        && (continuing
            || (ctrl.control_state == ControlState::Player
                && input.left_mouse_just_pressed()
                && matches!(ctrl.loco_state, LocoState::Idle | LocoState::Running)));

    // While layered, only the attack is sent to the animation command queue.
    let air_base = if attack_in_air || (continuing && in_jump) {
        let base = update_jump(ctrl, cmds, player_id, intent, animator, dt, gs, pos);
        let previous = animator
            .upper_body_layer
            .air_base
            .unwrap_or(animator.next_animation);
        if matches!(base, AnimationType::Jump | AnimationType::Freefall) {
            if base != previous {
                animator.reset_clip_on_change(base);
            }
            Some(base)
        } else {
            None
        }
    } else if jump_with_attack {
        ctrl.loco_state = LocoState::Jumping;
        ctrl.loco_time = 0.0;
        animator.reset_clip_on_change(AnimationType::Jump);
        Some(AnimationType::Jump)
    } else {
        None
    };
    match ctrl.control_state {
        ControlState::Player if attack_in_air || jump_with_attack => {
            let Some(weapon) = weap_id else { return };
            let Some(abilities) = em.weapon_abilities.get_mut(weapon) else {
                return;
            };
            transition_to_combat(
                player_id,
                ctrl,
                cmds,
                BASIC,
                weapon,
                abilities,
                &em.abilities_config,
            );
            ctrl.queued_action = None;
        }
        ControlState::Player => {
            let weapon_abilities = weap_id.and_then(|id| em.weapon_abilities.get_mut(id));

            locomotion_state_machine(
                ctrl,
                input,
                cmds,
                player_id,
                weap_id,
                weapon_abilities,
                &em.abilities_config,
                animator,
                dt,
                gs,
                pos,
            );
        }
        ControlState::Combat => {
            if let Some(weap_id) = weap_id {
                let Some(weapon_abilities) = em.weapon_abilities.get_mut(weap_id) else {
                    return;
                };

                if continuing {
                    animator.upper_body_layer.air_base = air_base;
                }
                combat_state_machine(
                    ctrl,
                    cmds,
                    player_id,
                    weap_id,
                    weapon_abilities,
                    &em.abilities_config,
                    input,
                    animator,
                    dt,
                );
            }
        }
        _ => (),
    }

    // Both locomotion and buffered combat can request a basic. The animation
    // system rotates the weapon chain only after this player update.
    if ctrl.combat_state != Some(CombatState::Basic)
        || !cmds.anim[first_command..].iter().any(|cmd| {
            cmd.target == player_id
                && matches!(&cmd.op, AnimOp::SetAnimFromString(action) if action == "basic")
        })
    {
        return;
    }
    let Some(clip) = layered_clip else {
        return;
    };
    if !continuing {
        animator.cancel_upper_body_layer();
        if intent.is_zero() && air_base.is_none() {
            return;
        }
    }
    if animator.start_upper_body_layer(skellington, spine, clip) {
        animator.upper_body_layer.air_base = air_base;
        animator.upper_body_layer.moving = !intent.is_zero();
        // Combat already emitted movement for a continuing swing.
        if !continuing && air_base.is_none() {
            cmds.loco.push(LocoCmd {
                target: player_id,
                intent,
                allow_trans: true,
                allow_rot: true,
                space: LocoSpace::Camera,
            });
        }
    }
}

pub fn ability_just_pressed(input: &InputState) -> Option<u32> {
    if input.left_mouse_just_pressed() {
        return Some(BASIC);
    }
    if input.right_mouse_just_pressed() {
        return Some(DEFENSIVE);
    }
    if input.just_pressed(KeyCode::ShiftLeft) {
        return Some(EVADE);
    }
    skill_just_pressed(input)
}

fn skill_just_pressed(input: &InputState) -> Option<u32> {
    if input.just_pressed(KeyCode::KeyQ) {
        return Some(SKILL1);
    }
    if input.just_pressed(KeyCode::KeyE) {
        return Some(SKILL2);
    }
    if input.just_pressed(KeyCode::KeyR) {
        return Some(ULTIMATE);
    }

    None
}
