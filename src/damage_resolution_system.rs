use glam::{vec3, Vec3};

use crate::{
    command_buffer::{CommandBuffer, ImpulseKind, PartCmd, PartKind},
    entity_manager::EntityManager,
    enums_types::{
        AnimationType, DamagePayload, DamageSource, Knockback, LifeState, StatusEffect,
        StatusEffectHelper,
    },
    physics::{self, PhysicsState},
    util::constants::{GROUP_RAGDOLL, GROUP_TERRAIN},
};

pub fn update(em: &mut EntityManager, _dt: f32, ps: &PhysicsState, cmds: &mut CommandBuffer) {
    if let Some(pid) = em.get_player_id() {
        resolve_melee_hits_for_source(pid, em, ps, cmds);
    } else {
        //eprintln!("There is no player");
    }

    for eid in em.get_ids_for_faction("Enemy") {
        resolve_melee_hits_for_source(eid, em, ps, cmds);
    }

    let source_ids = em
        .source_ids
        .iter()
        .map(|e| (e.key(), *e.value()))
        .collect::<Vec<(usize, usize)>>();

    for entry in source_ids {
        resolve_projectile_hits_for_source(entry.0, entry.1, em, ps, cmds);
    }

    let dv_ids = em
        .damage_volumes
        .iter()
        .map(|e| e.key())
        .collect::<Vec<usize>>();

    for id in dv_ids {
        resolve_damage_volume_hits(id, em, ps, cmds, _dt);
    }
}

fn resolve_melee_hits_for_source(
    source_id: usize,
    em: &mut EntityManager,
    ps: &PhysicsState,
    cmds: &mut CommandBuffer,
) {
    if em.ragdolls.contains(source_id) || em.healths.get(source_id).is_some_and(|h| *h <= 0.0) {
        return;
    }
    let source_pill_handle = match em.physics_handles.get(source_id) {
        Some(ph) => ph.collider,
        None => {
            eprintln!("NO COLLIDERER");
            return;
        }
    };

    let active_weapon_id = match em.active_items.get(source_id) {
        Some(items) => match items.right_hand {
            Some(id) => id,
            None => return,
        },
        None => return,
    };

    let animator = match em.animators.get(source_id) {
        Some(a) => a,
        None => return,
    };

    let active = animator
        .get_next_animation()
        .and_then(|anim| anim.hurtbox_activation.as_ref())
        .is_some_and(|ha_list| ha_list.iter().any(|fa| fa.triggered.get()));

    if !active {
        if let Some(hitset) = em.hitsets.get_mut(active_weapon_id) {
            hitset.clear();
        }
        return;
    }

    let rh_w_col_handle = match em.physics_handles.get(active_weapon_id) {
        Some(ph) => ph.collider,
        None => return,
    };

    if !em.yaws.contains(source_id) {
        return;
    }

    let source_faction = match em.factions.get(source_id) {
        Some(f) => f.clone(),
        None => return,
    };

    if !matches!(source_faction.as_str(), "Player" | "Enemy") {
        return;
    }

    let payload = payload_for_source_animation(em, source_id, 1.0);

    if em
        .entity_types
        .get(active_weapon_id)
        .is_some_and(|name| !name.ends_with("Staff"))
    {
        crate::grass::cut_melee(em, ps, active_weapon_id, source_id);
    }

    for (c1, c2, i) in ps.narrow_phase.intersection_pairs_with(rh_w_col_handle) {
        if !i {
            continue;
        }

        if c1 == source_pill_handle || c2 == source_pill_handle {
            continue;
        }

        let other = if c1 == rh_w_col_handle { c2 } else { c1 };

        let Some(&victim_id) = em.collider_to_entity.get(&other) else {
            // Terrain and individual ragdoll parts have no gameplay entity mapping.
            match ps.collider_set.get(other) {
                Some(collider) => {
                    let group = collider.collision_groups().memberships.bits();
                    if !matches!(group, GROUP_TERRAIN | GROUP_RAGDOLL) {
                        eprintln!("melee collider {other:?} has no entity (group {group:#x})");
                    }
                }
                None => eprintln!("stale melee intersection with removed collider {other:?}"),
            }
            continue;
        };

        if victim_id == source_id {
            continue;
        }

        let Some(victim_faction) = em.factions.get(victim_id).cloned() else {
            continue;
        };

        if !matches!(victim_faction.as_str(), "Player" | "Enemy") {
            continue;
        }

        match (source_faction.as_str(), victim_faction.as_str()) {
            ("Player", "Player") => continue,
            ("Enemy", "Enemy") => continue,
            _ => (),
        }

        let did_insert = match em.hitsets.get_mut(active_weapon_id) {
            Some(hitset) => hitset.insert(other),
            None => return,
        };

        if !did_insert {
            continue;
        }

        if !em.physics_handles.contains(victim_id) {
            continue;
        }

        apply_damage_payload(
            em,
            cmds,
            DamageSource::Entity(source_id),
            victim_id,
            victim_faction.as_str(),
            &payload,
            ps,
        );
    }
}

fn resolve_projectile_hits_for_source(
    proj_id: usize,
    source_id: usize,
    em: &mut EntityManager,
    ps: &PhysicsState,
    cmds: &mut CommandBuffer,
) {
    let source_faction = match em.factions.get(source_id) {
        Some(f) => f.clone(),
        None => return,
    };

    if !matches!(source_faction.as_str(), "Player" | "Enemy") {
        return;
    }

    let payload = DamagePayload {
        damage: 3.0,
        status_effects: vec![],
        knockback_power: None,
    };

    let proj_col_handle = match em.physics_handles.get(proj_id) {
        Some(ph) => ph.collider,
        None => {
            eprintln!("NO COLLIDERER");
            return;
        }
    };

    for (c1, c2, i) in ps.narrow_phase.intersection_pairs_with(proj_col_handle) {
        if !i {
            continue;
        }

        let other = if c1 == proj_col_handle {
            c2
        } else if c2 == proj_col_handle {
            c1
        } else {
            continue;
        };

        let Some(&victim_id) = em.collider_to_entity.get(&other) else {
            continue;
        };

        if victim_id == source_id {
            continue;
        }

        let Some(victim_faction) = em.factions.get(victim_id).cloned() else {
            continue;
        };

        if !matches!(victim_faction.as_str(), "Player" | "Enemy") {
            continue;
        }

        match (source_faction.as_str(), victim_faction.as_str()) {
            ("Player", "Player") => continue,
            ("Enemy", "Enemy") => continue,
            _ => (),
        }

        if em.physics_handles.get(victim_id).is_none() {
            continue;
        }

        apply_damage_payload(
            em,
            cmds,
            DamageSource::Entity(source_id),
            victim_id,
            victim_faction.as_str(),
            &payload,
            ps,
        );
    }
}

fn resolve_damage_volume_hits(
    dv_id: usize,
    em: &mut EntityManager,
    ps: &PhysicsState,
    cmds: &mut CommandBuffer,
    dt: f32,
) {
    let (source, source_anim, payload) = {
        let dv = em.damage_volumes.get_mut(dv_id).unwrap();

        if dv
            .source
            .entity_id()
            .is_some_and(|id| em.ragdolls.contains(id))
        {
            return;
        }
        dv.ticker.tick_accumulator += dt;

        if dv.ticker.tick_accumulator < dv.ticker.tick_ttl {
            return;
        }

        dv.ticker.tick_accumulator -= dv.ticker.tick_ttl;
        (dv.source.clone(), dv.source_anim, dv.damage_payload.clone())
    };

    let Some(source_id) = source.entity_id() else {
        eprintln!("No entity id on damage source, world versions are not allowed yet");
        return;
    };

    let source_faction = match em.factions.get(source_id) {
        Some(f) => f.clone(),
        None => return,
    };

    if !matches!(source_faction.as_str(), "Player" | "Enemy") {
        return;
    }

    let dv_col_handle = match em.physics_handles.get(dv_id) {
        Some(ph) => ph.collider,
        None => {
            eprintln!("NO COLLIDERER");
            return;
        }
    };

    let Some(hitset) = em.hitsets.get_mut(dv_id) else {
        return;
    };
    hitset.clear();

    for (c1, c2, i) in ps.narrow_phase.intersection_pairs_with(dv_col_handle) {
        if !i {
            continue;
        }

        let other = if c1 == dv_col_handle {
            c2
        } else if c2 == dv_col_handle {
            c1
        } else {
            continue;
        };

        let Some(&victim_id) = em.collider_to_entity.get(&other) else {
            continue;
        };

        if victim_id == source_id {
            continue;
        }

        let Some(victim_faction) = em.factions.get(victim_id).cloned() else {
            continue;
        };

        if !matches!(victim_faction.as_str(), "Player" | "Enemy") {
            continue;
        }

        match (source_faction.as_str(), victim_faction.as_str()) {
            ("Player", "Player") => continue,
            ("Enemy", "Enemy") => continue,
            _ => (),
        }

        let did_insert = match em.hitsets.get_mut(dv_id) {
            Some(hitset) => hitset.insert(other),
            None => return,
        };

        if !did_insert {
            continue;
        }

        if em.physics_handles.get(victim_id).is_none() {
            continue;
        }

        let spin_hit = source_anim == AnimationType::Spin2Win
            && victim_faction == "Enemy"
            && em.healths.get(victim_id).is_some_and(|hp| *hp > 0.0);
        apply_damage_payload(
            em,
            cmds,
            source.clone(),
            victim_id,
            victim_faction.as_str(),
            &payload,
            ps,
        );
        if spin_hit && em.healths.get(victim_id).is_some_and(|hp| *hp <= 0.0) {
            if let Some(enemy) = em.enemy_controllers.get_mut(victim_id) {
                let center = em.transforms.get(source_id).unwrap().position;
                let target = em.transforms.get(victim_id).unwrap().position;
                let outward = (target - center).with_y(0.0).normalize_or_zero();
                enemy.severed_head_velocity = Some(outward.with_y(0.8) * 1.6);
            }
        }
    }
}

fn payload_for_source_animation(
    em: &EntityManager,
    source_id: usize,
    fallback_damage: f32,
) -> DamagePayload {
    let Some(animator) = em.animators.get(source_id) else {
        return basic_payload(fallback_damage);
    };

    let anim_name = animator.next_animation.to_string();

    em.abilities_config
        .abilities
        .iter()
        .find(|ability| ability.animation == anim_name)
        .and_then(|ability| ability.payload.clone())
        .unwrap_or_else(|| basic_payload(fallback_damage))
}

fn basic_payload(damage: f32) -> DamagePayload {
    DamagePayload {
        damage,
        status_effects: vec![],
        knockback_power: None,
    }
}

fn apply_damage_payload(
    em: &mut EntityManager,
    cmds: &mut CommandBuffer,
    source: DamageSource,
    victim_id: usize,
    victim_faction: &str,
    payload: &DamagePayload,
    ps: &PhysicsState,
) {
    // Roll immunity applies to incoming hits, including their status effects.
    let mut rolling = false;
    if let (Some(ctrl), Some(animator)) = (
        em.player_controllers.get(victim_id),
        em.animators.get(victim_id),
    ) {
        rolling = animator.next_animation == AnimationType::Roll;
        if rolling
            && animator.get_next_animation().is_some_and(|clip| {
                clip.current_segment.get() <= ctrl.reaction.roll_invulnerable_through_frame
            })
        {
            return;
        }
    }

    let Some(health_after_damage) = apply_health_damage(em, victim_id, payload.damage) else {
        return;
    };

    for effect in &payload.status_effects {
        insert_status_effect_if_missing(em, victim_id, source.clone(), effect);
    }

    spawn_damage_particles(em, cmds, victim_id);
    // Recovery frames can take damage but never cancel or displace the roll.
    if rolling {
        return;
    }
    // A committed roll counter resists both stagger and displacement. Damage,
    // status effects and lethal hits still resolve normally.
    if health_after_damage > 0.0
        && em.behavior_trees.get(victim_id).is_some_and(|tree| {
            em.animators
                .get(victim_id)
                .and_then(|animator| animator.get_next_animation())
                .is_some_and(|clip| tree.counter_protected(clip))
        })
    {
        return;
    }
    if payload.damage > 0.0 && health_after_damage > 0.0 {
        mark_victim_damaged(em, victim_id, victim_faction);
    }
    if let Some(kb) = payload.knockback_power {
        match source {
            DamageSource::Entity(source_id) => {
                apply_knockback(em, cmds, source_id, victim_id, kb, ps);
            }
            _ => (),
        }
    }
}

fn apply_knockback(
    em: &mut EntityManager,
    cmds: &mut CommandBuffer,
    source_id: usize,
    victim_id: usize,
    kb: f32,
    ps: &PhysicsState,
) {
    let source_pos = em.transforms.get(source_id).unwrap().position;
    let victim_pos = em.transforms.get(victim_id).unwrap().position;

    let rb_handle = em.physics_handles.get(victim_id).unwrap().rigid_body;

    let dir = (victim_pos - source_pos).with_y(1.0).normalize_or_zero();
    if dir == Vec3::ZERO {
        return;
    }

    let rb = ps.rigid_body_set.get(rb_handle).unwrap();
    let v = rb.linvel();

    let desired_speed = kb / 0.7;

    let delta_v = Vec3::new(
        dir.x * desired_speed - v.x,
        0.0,
        dir.z * desired_speed - v.z,
    );

    let impulse = delta_v * rb.mass();

    em.knockbacks.insert(
        victim_id,
        Knockback {
            ttl: 0.7,
            flinch: false,
            did_particles: false,
        },
    );

    cmds.impulse(
        victim_id,
        Some(source_id),
        ImpulseKind::HitReaction,
        impulse,
    );
}

fn apply_health_damage(em: &mut EntityManager, victim_id: usize, damage: f32) -> Option<f32> {
    let health = em.healths.get_mut(victim_id)?;
    *health -= damage;
    Some(*health)
}

fn insert_status_effect_if_missing(
    em: &mut EntityManager,
    victim_id: usize,
    source: DamageSource,
    effect: &StatusEffectHelper,
) {
    if em.status_effects.get(victim_id).is_none() {
        em.status_effects.insert(victim_id, Vec::new());
    }

    let effects = em.status_effects.get_mut(victim_id).unwrap();

    if effects.iter().any(|active| active.kind == effect.kind) {
        return;
    }

    effects.push(StatusEffect {
        kind: effect.kind.clone(),
        source,
        remaining: effect.remaining,
        tick_accumulator: 0.0,
        stacks: 1,
        behaviors: effect.behaviors.clone(),
    });
}

fn spawn_damage_particles(em: &EntityManager, cmds: &mut CommandBuffer, victim_id: usize) {
    let Some(t) = em.transforms.get(victim_id) else {
        return;
    };

    let Some(skellington) = em.skellingtons.get(victim_id) else {
        return;
    };

    let entity_world = glam::Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.position);
    let mut stack = Vec::new();

    for bone in &skellington.children {
        stack.push(bone);
    }

    while let Some(bone) = stack.pop() {
        let bone_world = entity_world * bone.global_transform;
        let pos = bone_world.w_axis.truncate();

        cmds.particles.push(PartCmd {
            name: "DamageBlood".to_string(),
            kind: PartKind::WorldOrigin(pos),
            direction: Vec3::Y,
        });

        for child in &bone.children {
            stack.push(child);
        }
    }
}

fn mark_victim_damaged(em: &mut EntityManager, victim_id: usize, victim_faction: &str) {
    match victim_faction {
        "Player" => {
            let Some(target_ctrl) = em.player_controllers.get_mut(victim_id) else {
                return;
            };
            let Some(animator) = em.animators.get_mut(victim_id) else {
                return;
            };
            let Some(clip) = animator.get_next_animation() else {
                return;
            };
            let attacking = clip.hurtbox_activation.is_some()
                || clip.projectile_frame.is_some()
                || matches!(
                    animator.next_animation,
                    AnimationType::Spin2Win | AnimationType::Slash | AnimationType::Slash2
                );
            if target_ctrl.stagger_resistance > 0.0
                || target_ctrl.life_state != LifeState::Alive
                || !animator.animations.contains_key(&AnimationType::Stagger)
                || (attacking
                    && clip.current_segment.get()
                        > target_ctrl.reaction.attack_interrupt_through_frame)
            {
                return;
            }
            target_ctrl.stagger_remaining = target_ctrl.reaction.stagger_seconds;
            target_ctrl.stagger_resistance = target_ctrl
                .reaction
                .stagger_resistance_seconds
                .max(target_ctrl.stagger_remaining);
            target_ctrl.queued_action = None;
            target_ctrl.combat_state = None;
            target_ctrl.combat_time = 0.0;
            target_ctrl.particle_cmd_issued = false;
            target_ctrl.control_state = crate::enums_types::ControlState::Player;
            target_ctrl.loco_state = crate::enums_types::LocoState::Init;
            animator.cancel_upper_body_layer();
            if let Some(block) = animator.animations.get_mut(&AnimationType::Block) {
                block.do_hold = false;
            }
            animator.set_next_animation(AnimationType::Stagger);
            if let Some(weapon) = em
                .active_items
                .get(victim_id)
                .and_then(|a| a.right_hand)
                .and_then(|id| em.weapon_helper.get_mut(id))
            {
                weapon.basic_chain.clone_from(&weapon.basic_chain_default);
            }
        }
        "Enemy" => {
            let Some(ctrl) = em.enemy_controllers.get_mut(victim_id) else {
                return;
            };
            let Some(animator) = em.animators.get_mut(victim_id) else {
                return;
            };
            // Decide on the impact frame. Protected hits never queue a later reaction.
            if ctrl.life_state != LifeState::Alive
                || ctrl.breakout_ready()
                || ctrl.reaction.armor_remaining > 0.0
                || !animator.animations.contains_key(&AnimationType::Stagger)
                || animator
                    .get_next_animation()
                    .is_some_and(|clip| clip.has_hyper_armor())
            {
                return;
            }

            ctrl.reaction.count += 1;
            ctrl.reaction.reset_remaining = ctrl.stagger.reset_time;
            if let Some(block) = animator.animations.get_mut(&AnimationType::Block) {
                block.do_hold = false;
            }
            // Switch the target immediately so the remaining melee checks this tick
            // cannot use the interrupted swing. Repeated hits restart the same clip.
            animator.set_next_animation(AnimationType::Stagger);
            let stagger = animator
                .animations
                .get_mut(&AnimationType::Stagger)
                .unwrap();
            stagger.current_time = 0.0;
            stagger.current_segment.set(0);
        }
        _ => (),
    }
}
