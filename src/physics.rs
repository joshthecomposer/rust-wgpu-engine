use std::collections::HashMap;

use glam::{Quat, Vec3};
use nalgebra::{Vector, Vector3};
use rapier3d::prelude::*;

use crate::command_buffer::{CommandBuffer, ImpulseKind, PhysCmd, PhysOp};
use crate::config::game_config::PhysicsConfig;
use crate::util::constants::{GROUP_PLAYER, GROUP_TERRAIN};
use crate::{
    entity_manager::EntityManager,
    enums_types::{PhysicsHandle, Transform},
};

impl PhysicsHooks for PhysicsConfig {
    fn modify_solver_contacts(&self, context: &mut ContactModificationContext) {
        // Only character capsules opt in. Keep their usual grip on gentle slopes
        // and against other characters, but let the rounded foot slide up rock edges.
        if context.normal.y.abs() >= self.ground_normal_y.clamp(0.0, 1.0) {
            return;
        }

        if context.colliders[context.collider1].shape().as_trimesh().is_some()
            || context.colliders[context.collider2].shape().as_trimesh().is_some()
        {
            for contact in context.solver_contacts.iter_mut() {
                contact.friction = self.steep_surface_friction.max(0.0);
            }
        }
    }
}

pub struct PhysicsState {
    pub pipeline: PhysicsPipeline,
    pub gravity: Vector3<f32>,
    pub integration_parameters: IntegrationParameters,
    pub island_manager: IslandManager,
    pub broad_phase: BroadPhaseMultiSap,
    pub narrow_phase: NarrowPhase,
    pub rigid_body_set: RigidBodySet,
    pub collider_set: ColliderSet,
    pub impulse_joint_set: ImpulseJointSet,
    pub multibody_joint_set: MultibodyJointSet,
    pub ccd_solver: CCDSolver,
    pub query_pipeline: Option<QueryPipeline>,
    pub event_handler: (),
}

impl PhysicsState {
    pub fn new() -> Self {
        Self {
            pipeline: PhysicsPipeline::new(),
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            integration_parameters: IntegrationParameters::default(),
            island_manager: IslandManager::new(),
            broad_phase: BroadPhaseMultiSap::new(),
            narrow_phase: NarrowPhase::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            gravity: vector![0.0, -9.81, 0.0],
            ccd_solver: CCDSolver::new(),
            query_pipeline: Some(QueryPipeline::new()),
            event_handler: (),
        }
    }

    fn limit_climb(&self, character: ColliderHandle, velocity: &mut Vec3, min_y: f32) {
        let collider = &self.collider_set[character];
        let Some(capsule) = collider.shape().as_capsule() else {
            return;
        };
        let foot_center = collider.position() * capsule.segment.a;

        for pair in self.narrow_phase.contact_pairs_with(character) {
            // Rapier's normal points from collider 1 to collider 2. Orient it downhill.
            let (other, sign) = if pair.collider1 == character {
                (pair.collider2, -1.0)
            } else {
                (pair.collider1, 1.0)
            };
            // Contacts from the last physics step can outlive a despawned collider.
            let Some(surface) = self.collider_set.get(other) else {
                continue;
            };
            if !pair.has_any_active_contact || surface.shape().as_trimesh().is_none() {
                continue;
            }
            for manifold in &pair.manifolds {
                let normal = manifold.data.normal * sign;
                if normal.y < 0.0 || normal.y >= min_y || manifold.data.solver_contacts.is_empty() {
                    continue;
                }
                let horizontal = Vec3::new(normal.x, 0.0, normal.z);
                let downhill = horizontal.normalize_or_zero();
                let speed = velocity.dot(downhill);
                if speed >= 0.0 {
                    continue;
                }

                // A low lip can give the rounded foot a steep contact normal.
                // A continuous slope also intersects a horizontal ray from the
                // bottom sphere's center at radius / sin(slope angle).
                let ray = Ray::new(foot_center, (-downhill).into());
                let reach = (capsule.radius + 0.02) / horizontal.length();
                if surface.shape().cast_ray(surface.position(), &ray, reach, false).is_some() {
                    *velocity -= downhill * speed;
                }
            }
        }
    }

    pub fn evaluate_commands(
        &mut self,
        em: &mut EntityManager,
        cb: &mut CommandBuffer,
        config: &PhysicsConfig,
    ) {
        let min_y = config.min_climb_normal_y();
        let mut by_target: HashMap<usize, Vec<PhysCmd>> = HashMap::new();
        let phys_cmds = std::mem::take(&mut cb.phys);
        for cmd in phys_cmds {
            by_target.entry(cmd.target).or_default().push(cmd);
        }

        for (target, cmds) in by_target {
            let kinds: Vec<ImpulseKind> = cmds.iter().map(|c| c.kind).collect();

            let mut kept: Vec<PhysCmd> = Vec::with_capacity(cmds.len());
            'cmds: for cmd in cmds {
                for &k in &kinds {
                    if k.cancels(cmd.kind) && k != cmd.kind {
                        continue 'cmds;
                    }
                }

                kept.push(cmd);
            }

            let Some(ph) = em.physics_handles.get(target) else {
                continue;
            };
            if em.grounded_states.contains(target) && !em.knockbacks.contains(target) {
                for cmd in &mut kept {
                    if let PhysOp::SetLinvel(velocity) = &mut cmd.op {
                        self.limit_climb(ph.collider, velocity, min_y);
                    }
                }
            }
            let Some(rb) = self.rigid_body_set.get_mut(ph.rigid_body) else {
                continue;
            };

            // Leave vertical motion to physics on jump, impulse and body-type changes.
            let adhesion_y = if rb.is_dynamic()
                && !em.knockbacks.contains(target)
                && kept.iter().all(|cmd| {
                    matches!(cmd.op, PhysOp::SetLinvel(_) | PhysOp::SetRotation(_))
                })
            {
                em.grounded_states.get(target).and_then(|gs| gs.adhesion_velocity_y)
            } else {
                None
            };

            for cmd in kept {
                match cmd.op {
                    PhysOp::SetLinvel(v) => {
                        let y = adhesion_y.unwrap_or(rb.linvel().y);
                        rb.set_linvel(vector![v.x, y, v.z], true);
                    }
                    PhysOp::ApplyImpulse(v) => rb.apply_impulse(v.into(), true),
                    PhysOp::SetRotation(q) => {
                        let uq = rapier3d::na::UnitQuaternion::from_quaternion(
                            rapier3d::na::Quaternion::new(q.w, q.x, q.y, q.z),
                        );
                        rb.set_rotation(uq, true);
                    }
                    PhysOp::Jump => {
                        let Some(jh) = em.jump_heights.get(target) else {
                            eprintln!("Tried to jump but no jump height registered");
                            continue;
                        };

                        rb.apply_impulse(jh.precalculated.unwrap(), true);
                    }
                    PhysOp::SetRbType(rbt) => {
                        rb.set_body_type(rbt, true);
                        rb.set_enabled_rotations(true, true, true, true);
                    }
                }
            }
        }
    }

    pub fn step(&mut self, config: &PhysicsConfig) {
        self.pipeline.step(
            &self.gravity,
            &self.integration_parameters,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.rigid_body_set,
            &mut self.collider_set,
            &mut self.impulse_joint_set,
            &mut self.multibody_joint_set,
            &mut self.ccd_solver,
            self.query_pipeline.as_mut(),
            config,
            &self.event_handler,
        );
    }
}

pub fn apply_delta_v(rb: &mut RigidBody, dir: glam::Vec3, dv: f32) {
    let j = dir.normalize() * (rb.mass() * dv);
    rb.apply_impulse(j.into(), true);
}

// pub fn jump_to_height(rb: &mut RigidBody, h: f32, gravity: f32) {
// let v0 = (2.0 * gravity.abs() * h).sqrt();
// let J = glam::vec3(0.0, rb.mass() * v0, 0.0);
// rb.apply_impulse(J.into(), true);
// }

pub fn sync_transforms_from_physics(em: &mut EntityManager, ps: &PhysicsState) {
    let mut updates: Vec<(usize, glam::Vec3, glam::Quat)> =
        Vec::with_capacity(em.physics_handles.len());

    for ph in em.physics_handles.iter() {
        let id = ph.key();
        let PhysicsHandle { rigid_body, .. } = *ph.value();

        if let Some(rb) = ps.rigid_body_set.get(rigid_body) {
            let iso = if rb.is_kinematic() {
                rb.next_position()
            } else {
                rb.position()
            };
            let pos = glam::Vec3::from_slice(iso.translation.vector.as_slice());
            let rot = {
                let c = iso.rotation.coords;
                glam::Quat::from_xyzw(c.x, c.y, c.z, c.w)
            };
            updates.push((id, pos, rot));
        }
    }

    // Apply to ECS transforms
    for (id, pos, rot) in updates {
        if let Some(t) = em.transforms.get_mut(id) {
            t.position = pos;
            t.rotation = rot;
            // keep existing t.scale as-is
        } else {
            panic!("SOmething didn't have a transform");
            // em.transforms.insert(
            //     id,
            //     Transform {
            //         position: pos,
            //         rotation: rot,
            //         scale: glam::Vec3::splat(1.0), // or preserve a known scale (e.g., Vec3::ONE)
            //     },
            // );
        }
    }
}

pub fn push_weapon_kinematics_from_bones(em: &mut EntityManager, ps: &mut PhysicsState) {
    for wid in em.get_active_weapon_ids() {
        let parent = *em.owners.get(wid).unwrap();
        // let animator = em.animators.get(parent).unwrap();
        // let cur = animator.current_animation.clone();
        // let next = animator.next_animation.clone();
        // let blend = animator.blend_factor;

        let pt = em.transforms.get(parent).unwrap();
        let pm = glam::Mat4::from_scale_rotation_translation(pt.scale, pt.rotation, pt.position);
        let skel = em.skellingtons.get(parent).unwrap();
        let rh = em.item_bones.get(parent);

        if let (Some(ph), Some(rh)) = (em.physics_handles.get(wid), rh) {
            //let (_s, rot, pos) = m.to_scale_rotation_translation();
            let bone_m = skel.global_transform_by_id(rh.rh);

            if let Some(m) = bone_m {
                let corr = em.local_corrections.get(wid).cloned().unwrap_or(Transform {
                    position: glam::Vec3::ZERO,
                    rotation: glam::Quat::IDENTITY,
                    scale: glam::Vec3::ONE,
                });

                let corr_m = glam::Mat4::from_scale_rotation_translation(
                    corr.scale,
                    corr.rotation,
                    corr.position,
                );

                // Apply correction in bone space
                // (boneWorld * correctionLocal) -> final weapon world
                let final_m = pm * m * corr_m;

                let (_, rot, pos) = final_m.to_scale_rotation_translation();

                if let Some(t) = em.transforms.get_mut(wid) {
                    t.position = pos;
                    t.rotation = rot;
                }

                if let Some(rb) = ps.rigid_body_set.get_mut(ph.rigid_body) {
                    if rb.is_kinematic() {
                        let iso = rapier3d::na::Isometry3::from_parts(
                            rapier3d::na::Translation3::new(pos.x, pos.y, pos.z),
                            rapier3d::na::UnitQuaternion::from_quaternion(
                                rapier3d::na::Quaternion::new(rot.w, rot.x, rot.y, rot.z),
                            ),
                        );
                        rb.set_next_kinematic_position(iso);
                    }
                }
            }
        }
    }
}

pub fn push_damage_volume_kinematics(em: &mut EntityManager, ps: &mut PhysicsState) {
    let volume_ids = em
        .damage_volumes
        .iter()
        .map(|entry| entry.key())
        .collect::<Vec<_>>();

    for volume_id in volume_ids {
        let Some(volume) = em.damage_volumes.get(volume_id) else {
            continue;
        };

        let Some(source_id) = volume.source.entity_id() else {
            continue;
        };

        let Some(source_t) = em.transforms.get(source_id).cloned() else {
            em.entity_trashcan.push(volume_id);
            continue;
        };

        let Some(ph) = em.physics_handles.get(volume_id) else {
            continue;
        };

        let pos = source_t.position;
        let rot = source_t.rotation;

        if let Some(t) = em.transforms.get_mut(volume_id) {
            t.position = pos;
            t.rotation = rot;
        }

        if let Some(rb) = ps.rigid_body_set.get_mut(ph.rigid_body) {
            if rb.is_kinematic() {
                let iso = rapier3d::na::Isometry3::from_parts(
                    rapier3d::na::Translation3::new(pos.x, pos.y, pos.z),
                    rapier3d::na::UnitQuaternion::from_quaternion(rapier3d::na::Quaternion::new(
                        rot.w, rot.x, rot.y, rot.z,
                    )),
                );

                rb.set_next_kinematic_position(iso);
            }
        }
    }
}

pub fn push_static_kinematics(em: &EntityManager, ps: &mut PhysicsState) {
    for id in em.selected.iter() {
        if let Some(ph) = em.physics_handles.get(*id) {
            let rb = ps.rigid_body_set.get_mut(ph.rigid_body).unwrap();

            rb.wake_up(true);

            let gt = em.transforms.get(*id).unwrap();

            let iso = rapier3d::na::Isometry::from_parts(
                rapier3d::na::Translation3::new(gt.position.x, gt.position.y, gt.position.z),
                rapier3d::na::UnitQuaternion::from_quaternion(gt.rotation.into()),
            );

            rb.set_next_kinematic_position(iso);
        }
    }
}

pub fn sync_collider_transforms_with_physics(em: &mut EntityManager, ps: &mut PhysicsState) {
    for entry in em.physics_handles.iter() {
        let id = entry.key();
        let ph = entry.value();

        let collider = match ps.collider_set.get(ph.collider) {
            Some(c) => c,
            None => continue,
        };

        // Rapier gives collider *center*
        let iso: &rapier3d::na::Isometry3<f32> = collider.position();
        let t = iso.translation.vector;
        let r = iso.rotation;

        let center = Vec3::new(t.x, t.y, t.z);
        let rot = Quat::from_xyzw(r.i, r.j, r.k, r.w);

        let shape = collider.shape();

        let mut gizmo_pos = center;
        // let mut gizmo_scale = Vec3::ONE;

        if let Some(cuboid) = shape.as_cuboid() {
            let he = cuboid.half_extents;

            let local_down = Vec3::new(0.0, he.y, 0.0);

            gizmo_pos = center - rot * local_down;

            // while we're here, we record the world position of the tip of the weapon. mainly for
            // staves to launch projectiles
            let top_pos = center + rot * local_down;
            em.world_weapon_tips.insert(entry.key(), top_pos);
        }

        if let Some(cap) = shape.as_capsule() {
            let a = cap.segment.a;
            let b = cap.segment.b;
            let radius = cap.radius;

            let half_seg = 0.5 * (b - a).norm();

            let local_down = Vec3::new(0.0, half_seg + radius, 0.0);
            gizmo_pos = center - rot * local_down;
        }

        em.collider_transforms.insert(
            id,
            Transform {
                position: gizmo_pos,
                rotation: rot,
                scale: Vec3::ONE,
            },
        );
    }
}

pub fn grounding_solver(em: &mut EntityManager, ps: &PhysicsState, config: &PhysicsConfig) {
    const RAY_OFFSET: f32 = 0.02;
    let snap_distance = config.ground_snap_distance.max(0.0);
    let strength = config.ground_adhesion_strength.clamp(0.0, 1.0);
    let min_y = config.min_climb_normal_y();
    let ids = vec![
        em.get_ids_for_faction("Enemy"),
        em.get_ids_for_faction("Player"),
    ]
    .concat();

    for id in ids.iter() {
        let ph = em.physics_handles.get(*id).unwrap();
        let rb_handle = ph.rigid_body;

        let trans = em.transforms.get(*id).unwrap();
        let colliders = &ps.collider_set;
        let bodies = &ps.rigid_body_set;
        let query = ps.query_pipeline.as_ref().unwrap();
        let gs = em.grounded_states.get_mut(*id).unwrap();
        let position = trans.position;

        let ray = Ray::new(
            point![position.x, position.y + RAY_OFFSET, position.z],
            vector![0.0, -1.0, 0.0],
        );

        let filter = QueryFilter::default()
            .groups(InteractionGroups::new(
                GROUP_PLAYER.into(),
                GROUP_TERRAIN.into(),
            ))
            .exclude_rigid_body(rb_handle)
            .exclude_sensors();

        let dist = match gs.is_grounded {
            true => gs.ray_length_grounded.max(RAY_OFFSET + snap_distance),
            false => gs.ray_length_airborne,
        };

        let prev = gs.is_grounded;
        let result = query.cast_ray_and_get_normal(bodies, colliders, &ray, dist, true, filter);

        gs.is_grounded = result.is_some();
        gs.just_landed = !prev && gs.is_grounded;
        gs.just_left = prev && !gs.is_grounded;
        gs.adhesion_velocity_y = None;
        let Some((_, hit)) = result else { continue };
        let gap = (hit.time_of_impact - RAY_OFFSET).max(0.0);
        if !prev
            || gap > snap_distance
            || hit.normal.y <= 0.0
            || hit.normal.y < min_y
            || em.player_controllers.get(*id).is_some_and(|c| c.jump_command_issued)
        {
            continue;
        }

        let velocity = bodies[rb_handle].linvel();
        let normal = hit.normal;
        // Keep the vertical speed needed to travel uphill. A rounded foot sits
        // above the center ray's hit on a slope even when it touches the surface.
        let uphill = -(velocity.x * normal.x + velocity.z * normal.z) / normal.y;
        let Some(capsule) = colliders[ph.collider].shape().as_capsule() else {
            continue;
        };
        let clearance = (gap - capsule.radius * (normal.y.recip() - 1.0)).max(0.0);
        // Close small gaps gradually so a single low sample cannot launch us downward.
        let target_y = uphill.max(0.0) - (clearance / ps.integration_parameters.dt).min(1.5);
        if velocity.y > target_y {
            gs.adhesion_velocity_y = Some(velocity.y - strength * (velocity.y - target_y));
        }
    }
}
