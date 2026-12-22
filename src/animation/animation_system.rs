use glam::{Quat, Vec3};

use crate::{
    command_buffer::{
        AnimOp, CombCmd, CommandBuffer, ImpulseKind, PartCmd, PartKind, RibbonCmd, SoundCmd, SoundKind,
    },
    config::entity_config::WeaponEffects,
    entity_manager::EntityManager,
    enums_types::{AnimationType, SoundType},
};

pub fn update(
    em: &mut EntityManager,
    assets: &crate::world::WorldAssets,
    cmds: &mut CommandBuffer,
    dt: f32,
) {
    // Several simulation ticks may precede one render frame. Only the last
    // weapon attachments apply, but keep every queued burst and projectile.
    cmds.particles.retain(|cmd| !cmd.kind.follows_weapon());
    let acmds = std::mem::take(&mut cmds.anim);

    for c in acmds {
        if em.ragdolls.contains(c.target) {
            continue;
        }
        let Some(animator) = em.animators.get_mut(c.target) else {
            eprintln!("Tried to find an animator for an entity that did not have one...");
            continue;
        };

        let Some(_next_anim) = animator.get_next_animation() else {
            eprintln!("Tried to find a next animation and failed...");
            continue;
        };

        let Some(curr_anim) = animator.get_current_animation() else {
            eprintln!("Tried to find a next animation and failed...");
            continue;
        };

        match c.op {
            AnimOp::ResetAttacks => {
                let Some(id) = c.weapon else {
                    eprintln!("Tried to find weapon ID but failed");
                    continue;
                };

                let Some(helper) = em.weapon_helper.get_mut(id) else {
                    eprintln!("Tried to find weapon from id {} but failed", id);
                    continue;
                };

                helper.basic_chain = helper.basic_chain_default.clone();
            }
            AnimOp::SetNextAnimation(anim) => animator.set_next_animation(anim),
            AnimOp::SetCurrentAnimation(anim) => animator.set_current_animation(anim),
            AnimOp::DoHold(anim) => {
                let Some(a) = animator.animations.get_mut(&anim) else {
                    eprintln!("Tried to find an animator for an entity that did not have one...");
                    continue;
                };

                a.do_hold = true;
            }
            AnimOp::StopHold(anim) => {
                let Some(a) = animator.animations.get_mut(&anim) else {
                    eprintln!("Tried to find an animator for an entity that did not have one...");
                    continue;
                };

                a.do_hold = false;
            }
            AnimOp::SetAnimFromString(action) => {
                let Some(id) = c.weapon else {
                    eprintln!("Tried to find weapon ID but failed");
                    continue;
                };

                let Some(helper) = em.weapon_helper.get_mut(id) else {
                    eprintln!(
                        "Tried to find weapon action helper from id {} but failed",
                        id
                    );
                    continue;
                };

                let Some(abilities) = em.weapon_abilities.get(id) else {
                    eprintln!("Tried to find abilities from id {} but failed", id);
                    continue;
                };

                let cano_anim_name = match action.as_str() {
                    "basic" => {
                        let cano_anim_name = helper.basic_chain.first().unwrap().clone();
                        helper.basic_chain.rotate_left(1);
                        cano_anim_name
                    }
                    "dash" => helper.dash.clone(),
                    "skill1" => {
                        let aid = abilities.q;
                        let conf = em.abilities_config.get(aid).unwrap();
                        let cano_anim_name = &conf.animation;

                        cano_anim_name.to_string()
                    }
                    "skill2" => {
                        let aid = abilities.e;
                        let conf = em.abilities_config.get(aid).unwrap();
                        let cano_anim_name = &conf.animation;

                        cano_anim_name.to_string()
                    }
                    "ultimate" => {
                        let aid = abilities.r;
                        let conf = em.abilities_config.get(aid).unwrap();
                        let cano_anim_name = &conf.animation;

                        cano_anim_name.to_string()
                    }
                    "block" => helper.block.clone(),
                    _ => panic!("{}", action),
                };

                animator.set_next_animation(AnimationType::from_str(&cano_anim_name).unwrap());
            }
        }
    }

    for entry in em.skellingtons.iter_mut() {
        let id = entry.key();
        if em.ragdolls.contains(id) {
            continue;
        }
        let animator = em.animators.get_mut(entry.key()).unwrap();
        let skellington = entry.value_mut();

        let template = assets.animation(*em.model_ids.get(id).unwrap());
        let previous_run = animator
            .animations
            .get(&AnimationType::Run)
            .map(|run| run.current_segment.get());
        animator.update(skellington, &template.library, dt);

        let anim = animator.get_next_animation().unwrap();

        let mut swing_active = false;
        if let Some(active_range_list) = &anim.hurtbox_activation {
            for fa in active_range_list {
                let active = fa.segment_range.contains(&anim.current_segment.get());
                fa.triggered.set(active);
                swing_active |= active;
            }
        }

        if let Some(weapon) = em.active_items.get(id).and_then(|items| items.right_hand) {
            queue_weapon_effects(&anim.weapon_effects, weapon, cmds);
            if swing_active && anim.weapon_effects.weapon_trail.is_none() {
                if let Some(name) = em
                    .weapon_helper
                    .get(weapon)
                    .and_then(|helper| helper.basic_trail_for(&animator.next_animation))
                {
                    cmds.ribbons.push(RibbonCmd {
                        weapon,
                        name: name.to_owned(),
                    });
                }
            }
        }

        // A masked swing owns the attack events while the legs keep running.
        let layered_run = animator.playing_upper_body_layer()
            && animator.current_animation == AnimationType::Run;
        let legs = layered_run.then(|| (animator.get_current_animation().unwrap(), true));
        let target = (anim, animator.next_animation == AnimationType::Run);
        for (source, running) in std::iter::once(target).chain(legs) {
            let current = source.current_segment.get();
            for os in &source.one_shots {
                let footstep = os.sound_type == SoundType::Footstep;
                if running && layered_run && !footstep {
                    continue;
                }
                let fire = if footstep && running {
                    crossed_segment(previous_run.unwrap_or(0), current, os.segment)
                } else {
                    let active = current == os.segment;
                    let was_active = os.triggered.replace(active);
                    active && !was_active
                };
                if !fire {
                    continue;
                }
                let position = em.transforms.get(id).unwrap().position;
                if footstep && em.factions.get(id).is_some_and(|f| f == "Player") {
                    cmds.sound.push(SoundCmd {
                        kind: SoundKind::PlayerFootstep(position),
                    });
                } else {
                    cmds.sound3d(os.sound_type.clone(), position);
                }
                cmds.particles.push(PartCmd {
                    name: "DesertStep".to_string(),
                    kind: PartKind::EntityOrigin(id),
                    direction: glam::Vec3::ONE,
                });
            }
        }

        let local_delta = animator.root_motion_state.frame_root_delta;

        if animator.root_motion_state.active_source.is_some() {
            let trans = em.transforms.get_mut(id).unwrap();
            let world_delta = trans.rotation * (trans.scale * local_delta);

            let vx = world_delta.x / dt;
            let vz = world_delta.z / dt;

            // During knockback, don't override physics velocity with root-motion.
            if !em.knockbacks.contains(id) {
                cmds.set_linvel(id, ImpulseKind::Action, Vec3::new(vx, 0.0, vz));
            }
        }
    }
}

// Include markers skipped by the tick, including across a run loop.
fn crossed_segment(previous: u32, current: u32, marker: u32) -> bool {
    if current < previous {
        marker > previous || marker <= current
    } else {
        previous < marker && marker <= current
    }
}

fn queue_weapon_effects(effects: &WeaponEffects, weapon: usize, cmds: &mut CommandBuffer) {
    if let Some(name) = &effects.weapon_particles {
        cmds.particles.push(PartCmd {
            name: name.clone(),
            kind: if effects.weapon_particles_along_length {
                PartKind::FollowWeaponLength(weapon)
            } else {
                PartKind::FollowWeaponTip(weapon)
            },
            direction: Vec3::Y,
        });
    }
    if let Some(name) = &effects.weapon_trail {
        cmds.ribbons.push(RibbonCmd {
            weapon,
            name: name.clone(),
        });
    }
}

#[test]
fn animation_weapon_effects_are_independent() {
    use crate::config::entity_config::AnimationPropHelper;
    let commands = |properties: &str| {
        let anim: AnimationPropHelper = serde_json::from_str(properties).unwrap();
        let mut cmds = CommandBuffer::default();
        queue_weapon_effects(&anim.weapon_effects, 7, &mut cmds);
        cmds
    };
    let both = commands(
        r#"{"name":"Spin2Win","one_shots":{},"weapon_particles":"embers","weapon_trail":"slash"}"#,
    );
    assert_eq!(both.particles[0].kind, PartKind::FollowWeaponTip(7));
    assert_eq!(both.particles[0].name, "embers");
    assert_eq!(
        both.ribbons,
        [RibbonCmd {
            weapon: 7,
            name: "slash".into()
        }]
    );

    let ribbon = commands(r#"{"name":"Spin2Win","one_shots":{},"weapon_trail":"slash"}"#);
    assert!(ribbon.particles.is_empty());
    assert_eq!(ribbon.ribbons, both.ribbons);

    let sparks = commands(
        r#"{"name":"Slash","one_shots":{},"weapon_particles":"embers","weapon_particles_along_length":true}"#,
    );
    assert_eq!(sparks.particles[0].kind, PartKind::FollowWeaponLength(7));
    assert!(sparks.ribbons.is_empty());
}
