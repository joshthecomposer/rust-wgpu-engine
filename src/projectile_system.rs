use glam::vec3;

use crate::{
    command_buffer::{CommandBuffer, PartCmd, PartKind},
    entity_manager::EntityManager,
    physics::PhysicsState,
};

pub struct ProjectileController {
    pub just_shot: bool,
}

impl ProjectileController {
    pub fn new() -> Self {
        Self { just_shot: false }
    }
}

pub fn update(
    em: &mut EntityManager,
    assets: &crate::world::WorldAssets,
    cmds: &mut CommandBuffer,
    ps: &mut PhysicsState,
    dt: f32,
) {
    tick_projectiles(em, dt);
    spawn_projectiles(em, assets, cmds, ps);
}

fn spawn_projectiles(
    em: &mut EntityManager,
    assets: &crate::world::WorldAssets,
    cmds: &mut CommandBuffer,
    ps: &mut PhysicsState,
) {
    // get active item ids, we don't care about anyone else in these cases.
    let ids = em
        .active_items
        .iter()
        .map(|ai| ai.value().right_hand.unwrap())
        .collect::<Vec<usize>>();

    for id in ids {
        let Some(parent_id) = em.owners.get(id).copied() else {
            eprintln!("Didn't find parent id?");
            continue;
        };

        let animator = em.animators.get(parent_id).unwrap();
        let anim = animator.get_next_animation().unwrap();

        let Some(pf) = anim.projectile_frame else {
            continue;
        };

        let Some(p_ctrl) = em.projectile_controllers.get_mut(parent_id) else {
            continue;
        };

        let on_projectile_frame = anim.current_segment.get() == pf;

        let should_spawn = on_projectile_frame && !p_ctrl.just_shot;

        p_ctrl.just_shot = on_projectile_frame;

        if !should_spawn {
            continue;
        }

        let pitch = animator.aim_pitch;
        let Some(sphere_id) = em.create_sphere_projectile_from_weapon(parent_id, id, ps, assets)
        else {
            continue;
        };

        let weapon = em.entity_types.get(id).map(String::as_str);
        if let Some(config) = weapon.and_then(|name| em.entity_type_register.get(name)) {
            if let Some(light) = config.projectile_light {
                em.point_lights.insert(sphere_id, light);
            }
            if let (Some(sound), Some(origin)) =
                (&config.projectile_launch_sound, em.world_weapon_tips.get(id))
            {
                cmds.sound3d(sound.clone(), *origin);
            }
        }
        if matches!(weapon, Some("Staff" | "FireStaff" | "IceStaff")) {
            cmds.particles.push(PartCmd {
                name: "StaffProjectileTrail".into(),
                kind: PartKind::FollowEntity(sphere_id),
                direction: glam::Vec3::Y,
            });
        }

        let yaw = em.yaws.get(parent_id).unwrap();
        // Keep the existing launch lift and horizontal aiming controls.
        let horizontal = 50.0 * pitch.cos();
        let v = vec3(
            yaw.sin() * horizontal,
            3.0 + 50.0 * pitch.sin(),
            yaw.cos() * horizontal,
        );

        cmds.impulse(
            sphere_id,
            Some(parent_id),
            crate::command_buffer::ImpulseKind::World,
            v,
        );

        cmds.sound3d_continuous(crate::enums_types::SoundType::Whee, sphere_id);
    }
}

fn tick_projectiles(em: &mut EntityManager, dt: f32) {
    let ids = em.get_ids_for_faction("Projectile");

    for id in ids {
        if let Some(lt) = em.lifetimes.get_mut(id) {
            if lt.accumulator >= lt.ttl {
                em.entity_trashcan.push(id);
                continue;
            }

            lt.accumulator += dt;
        }
    }
}
