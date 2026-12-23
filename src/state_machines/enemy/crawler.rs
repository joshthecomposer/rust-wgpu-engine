use super::enemy_behavior_tree::ActionKind;
use crate::{
    command_buffer::{CommandBuffer, ImpulseKind, PartCmd, PartKind},
    damage_resolution_system::{apply_damage_payload, basic_payload},
    entity_manager::EntityManager,
    enums_types::{AnimationType, DamageSource, LifeState, SoundType, ANIMATION_EPSILON},
    physics::PhysicsState,
    util::constants::GROUP_TERRAIN,
    world::WorldAssets,
};
use glam::Vec3;
use rapier3d::prelude::*;

// At normal gravity this clears about 1.4 units and travels just over 7.
const FORWARD_SPEED: f32 = 6.8;
const UPWARD_SPEED: f32 = 5.3;

#[derive(Debug, Default)]
pub struct State {
    phase: Phase,
    hit: bool,
    pub cooldown: f32,
}

#[derive(Debug, Default)]
enum Phase {
    #[default]
    Ready,
    Attack,
    Airborne,
    Released,
    Tumble(f32),
    Rest(f32),
}

impl State {
    pub fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Ready)
    }
    pub fn start(&mut self) {
        self.phase = Phase::Attack;
        self.hit = false;
    }
}

// Run after sampling the pose, before Rapier steps. No steering during an attack.
pub fn update(
    em: &mut EntityManager,
    assets: &WorldAssets,
    ps: &mut PhysicsState,
    cmds: &mut CommandBuffer,
    dt: f32,
) {
    let player = em.get_player_id();
    for id in em.get_ids_for_faction("Enemy") {
        let Some(ctrl) = em.enemy_controllers.get_mut(id) else {
            continue;
        };
        let Some(state) = ctrl.crawler.as_mut() else {
            continue;
        };
        if ctrl.life_state != LifeState::Alive {
            continue;
        }
        state.cooldown = (state.cooldown - dt).max(0.);
        if !state.busy() {
            continue;
        }
        let ph = em.physics_handles.get(id).unwrap();
        let rb = &mut ps.rigid_body_set[ph.rigid_body];
        let animator = em.animators.get_mut(id).unwrap();
        let transform = em.transforms.get(id).unwrap();
        match &mut state.phase {
            Phase::Tumble(left) | Phase::Rest(left) => {
                *left -= dt;
                if *left > 0. {
                    continue;
                }
                if matches!(state.phase, Phase::Tumble(_)) {
                    // The capsule is offset above the feet. Right it about its mass center.
                    let center = *rb.center_of_mass();
                    let yaw = em.rotators.get(id).unwrap().cur_rot;
                    rb.set_angvel(Vector::zeros(), true);
                    rb.set_enabled_rotations(false, false, false, true);
                    rb.set_rotation(nalgebra::UnitQuaternion::from_quaternion(yaw.into()), true);
                    rb.set_translation(*rb.translation() + (center - rb.center_of_mass()), true);
                    rb.enable_ccd(false);
                    let col = &mut ps.collider_set[ph.collider];
                    col.set_restitution(0.);
                    col.set_restitution_combine_rule(CoefficientCombineRule::Min);
                    col.set_friction(2.);
                    if let Some(active) = em.ragdolls.remove(id) {
                        active.remove(ps);
                    }
                    animator.set_current_animation(AnimationType::Idle);
                    let template = assets.animation(*em.model_ids.get(id).unwrap());
                    animator.update(em.skellingtons.get_mut(id).unwrap(), &template.library, 0.0);
                    state.cooldown = 1.;
                }
                state.phase = Phase::Ready;
                ctrl.current_action = ActionKind::Idle;
                continue;
            }
            _ => {}
        }
        let clip = animator.get_next_animation().unwrap();
        let lunge = animator.next_animation == AnimationType::Lunge;
        let bite_active = clip
            .hurtbox_activation
            .as_ref()
            .is_some_and(|windows| windows.iter().any(|w| w.triggered.get()));
        let frame = clip.current_segment.get();
        let finished = clip.current_time >= clip.duration - ANIMATION_EPSILON;
        if lunge {
            let mut landing_point = None;
            let mut hit_player = false;
            if matches!(state.phase, Phase::Airborne | Phase::Released) {
                for pair in ps.narrow_phase.contact_pairs_with(ph.collider) {
                    if !pair.has_any_active_contact {
                        continue;
                    }
                    let other = if pair.collider1 == ph.collider {
                        pair.collider2
                    } else {
                        pair.collider1
                    };
                    if player.is_some_and(|pid| em.collider_to_entity.get(&other) == Some(&pid)) {
                        hit_player = true;
                    }
                    // A player hit can happen mid-flight. Wait for actual ground
                    // contact, ignoring the takeoff step and vertical walls.
                    if landing_point.is_none()
                        && frame > 20
                        && ps.collider_set.get(other).is_some_and(|c| {
                            c.collision_groups().memberships.bits() & GROUP_TERRAIN != 0
                        })
                    {
                        let sign = if pair.collider1 == ph.collider {
                            -1.0
                        } else {
                            1.0
                        };
                        landing_point = pair
                            .manifolds
                            .iter()
                            .filter(|m| m.data.normal.y * sign > 0.3)
                            .find_map(|m| m.data.solver_contacts.first())
                            .map(|contact| Vec3::from(contact.point.coords));
                    }
                }
            }
            if matches!(state.phase, Phase::Attack) && frame >= 16 {
                state.phase = Phase::Airborne;
                rb.enable_ccd(true);
                let col = &mut ps.collider_set[ph.collider];
                col.set_restitution(0.65);
                col.set_restitution_combine_rule(CoefficientCombineRule::Max);
                col.set_friction(0.25);
                if !clip.do_root_motion {
                    // Commit once at takeoff. Rapier owns the whole trajectory.
                    let launch =
                        transform.rotation * Vec3::Z * FORWARD_SPEED + Vec3::Y * UPWARD_SPEED;
                    let impulse = (launch - Vec3::from(*rb.linvel())) * rb.mass();
                    cmds.impulse(id, None, ImpulseKind::Action, impulse);
                    rb.set_enabled_rotations(true, true, true, true);
                    state.phase = Phase::Released;
                }
            }
            if let Some(point) = landing_point {
                cmds.sound3d(SoundType::TickLand, point);
                cmds.particles.push(PartCmd {
                    name: "DesertLand".to_string(),
                    direction: Vec3::Y,
                    kind: PartKind::WorldOrigin(point),
                });
                rb.set_enabled_rotations(true, true, true, true);
                state.phase = Phase::Tumble(1.5);
            } else if hit_player {
                rb.set_enabled_rotations(true, true, true, true);
                state.phase = Phase::Released;
            } else if clip.do_root_motion && !matches!(state.phase, Phase::Released) {
                if frame >= 38 || em.knockbacks.contains(id) {
                    rb.set_enabled_rotations(true, true, true, true);
                    state.phase = Phase::Released;
                } else {
                    let velocity =
                        transform.rotation * animator.root_motion_state.frame_root_delta / dt;
                    rb.set_linvel(velocity.into(), true);
                }
            }
            if hit_player && !state.hit {
                state.hit = true;
                if let Some(pid) = player {
                    apply_damage_payload(
                        em,
                        cmds,
                        DamageSource::Entity(id),
                        pid,
                        "Player",
                        &basic_payload(2.0),
                        ps,
                    );
                }
            }
            if landing_point.is_some() {
                crate::ragdoll::start_tumble(em, ps, id, assets);
            }
            continue;
        } else if finished {
            animator.set_next_animation(AnimationType::Idle);
            state.phase = Phase::Rest(0.3);
        }
        if state.hit || !bite_active {
            continue;
        }
        let Some(pid) = player else { continue };
        let Some(target) = em.physics_handles.get(pid) else {
            continue;
        };
        let Some(mouth) = em
            .skellingtons
            .get(id)
            .and_then(|s| s.children.iter().find(|b| b.name == "Mouth"))
        else {
            continue;
        };
        let jaw = transform.position
            + transform.rotation * (transform.scale * mouth.global_transform.w_axis.truncate());
        let collider = &ps.collider_set[target.collider];
        if collider
            .shape()
            .distance_to_point(collider.position(), &jaw.into(), true)
            <= 0.42 * transform.scale.z
        {
            state.hit = true;
            apply_damage_payload(
                em,
                cmds,
                DamageSource::Entity(id),
                pid,
                "Player",
                &basic_payload(1.0),
                ps,
            );
        }
    }
}
