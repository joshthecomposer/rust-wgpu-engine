use crate::{
    entity_manager::EntityManager,
    enums_types::{AnimationType, LifeState},
    state_machines::enemy::{
        enemy_behavior_tree::{ActionKind, BtContext},
        EnemyAiMode,
    },
};

pub fn update(em: &mut EntityManager, dt: f32) {
    if em.enemy_ai_mode != EnemyAiMode::Full {
        let action = if em.enemy_ai_mode == EnemyAiMode::ChaseOnly && em.get_player_id().is_some() {
            ActionKind::ChasePlayer
        } else {
            ActionKind::Idle
        };
        for entry in em.enemy_controllers.iter_mut() {
            let ctrl = entry.value_mut();
            // Stagger breakouts can trigger attacks or dodges independently of the tree.
            ctrl.reaction = Default::default();
            ctrl.desired_action = Some(action);
        }
        return;
    }

    let player = em.get_player_id().and_then(|id| {
        let animator = em.animators.get(id)?;
        let clip = animator.get_next_animation()?;
        let frame = clip.current_segment.get();
        let windows = clip.hurtbox_activation.as_deref().unwrap_or_default();
        let active = windows.iter().any(|w| w.segment_range.contains(&frame));
        // Notice the windup, but discard pending reactions after the last active frame.
        let swing = clip
            .has_remaining_damage_frames()
            .then_some(animator.next_animation);
        Some((em.transforms.get(id)?.position, active, swing))
    });

    for id in em.get_ids_for_faction("Enemy") {
        let Some(bt) = em.behavior_trees.get(id) else {
            continue;
        };
        let Some(ctrl) = em.enemy_controllers.get_mut(id) else {
            continue;
        };
        let Some(animator) = em.animators.get(id) else {
            continue;
        };
        if ctrl.life_state != LifeState::Alive || animator.in_hitstun() {
            continue;
        }

        let mut ctx = BtContext {
            can_lunge: ctrl.crawler.as_ref().is_some_and(|c| c.cooldown <= 0.0)
                && em.grounded_states.get(id).is_some_and(|g| g.is_grounded),
            dt,
            // Some finishers allow transitions before their last damage frame.
            action_locked: animator
                .get_next_animation()
                .is_some_and(|clip| !clip.can_interrupt() || clip.has_remaining_damage_frames()),
            staggered: animator.next_animation == AnimationType::Stagger,
            rolling: animator.next_animation == AnimationType::Roll
                || animator.current_animation == AnimationType::Roll,
            breakout: ctrl.breakout_ready(),
            ..Default::default()
        };
        if let Some((position, active, swing)) = player {
            let transform = em.transforms.get(id).unwrap();
            let offset = position - transform.position;
            ctx.distance = offset.length();
            let forward = transform.rotation * glam::Vec3::Z;
            ctx.facing_player = offset
                .with_y(0.0)
                .try_normalize()
                .is_none_or(|dir| forward.dot(dir) >= 0.97);
            ctx.can_see_player = true;
            ctx.is_in_melee_range = ctx.distance <= 1.15;
            ctx.is_in_projectile_range = ctx.distance <= 25.0;
            ctx.is_in_aggro_range = true;
            ctx.player_is_attacking = active;
            ctx.player_swing = swing;
        }
        bt.update(&mut ctx);
        ctrl.desired_action = ctx.desired_action;
    }
}
