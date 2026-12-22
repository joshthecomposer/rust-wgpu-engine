use super::{humanoid::LegChain, skellington::Bone, two_bone_ik};
use crate::{
    entity_manager::EntityManager,
    enums_types::AnimationType,
    physics::PhysicsState,
    util::constants::{GROUP_PLAYER, GROUP_TERRAIN},
};
use glam::{Mat4, Quat, Vec3};
use rapier3d::prelude::{InteractionGroups, QueryFilter, Ray};

#[derive(Debug, Clone, Default)]
pub(super) struct State {
    pub(super) fresh_idle: bool,
    contacts: Option<[Contact; 2]>,
}

#[derive(Debug, Clone, Copy)]
struct Contact {
    lift: f32,
    tilt: Quat,
}

struct Leg {
    ids: [usize; 3],
    hip: Vec3,
    knee: Vec3,
    ankle: Vec3,
    contact: Contact,
}

fn sample(
    root: &Bone,
    chain: LegChain,
    world: Mat4,
    ps: &PhysicsState,
    filter: QueryFilter<'_>,
) -> Option<Leg> {
    let [Some(hip), Some(knee), Some(ankle)] = chain.ids.map(|id| {
        root.global_transform_by_id(id)
            .map(|m| (world * m).w_axis.truncate())
    }) else {
        return None;
    };
    // The bind pose stands on model Y=0. Keep the sole below the ankle.
    let sole = chain.sole_height * world.y_axis.truncate().length();
    if !(0.0..0.35).contains(&sole) {
        return None;
    }
    let origin = ankle + Vec3::Y * (0.4 - sole);
    let ray = Ray::new(origin.to_array().into(), Vec3::NEG_Y.to_array().into());
    let (_, hit) = ps.query_pipeline.as_ref()?.cast_ray_and_get_normal(
        &ps.rigid_body_set,
        &ps.collider_set,
        &ray,
        0.8,
        false,
        filter,
    )?;
    let normal = Vec3::from_slice(hit.normal.as_slice()).try_normalize()?;
    if normal.y < 0.55 {
        return None;
    }
    let slope = Quat::from_rotation_arc(Vec3::Y, normal);
    let tilt = Quat::IDENTITY.slerp(
        slope,
        (30_f32.to_radians() / normal.y.min(1.0).acos()).min(1.0),
    );
    let lift = (0.4 - hit.time_of_impact + sole * (1.0 / normal.y - 1.0)).clamp(-0.25, 0.3);
    Some(Leg {
        ids: chain.ids,
        hip,
        knee,
        ankle,
        contact: Contact { lift, tilt },
    })
}

impl Leg {
    fn corrections(
        &self,
        drop: Vec3,
        contact: Contact,
        forward: Vec3,
    ) -> Option<[(usize, Mat4); 3]> {
        let hip = self.hip + drop;
        let axis = (self.ankle - self.hip).try_normalize()?;
        let upper = self.knee - self.hip;
        let lower = self.ankle - self.knee;
        let bend = upper - axis * upper.dot(axis);
        let pole = if bend.length() > upper.length() * 0.025 {
            bend
        } else {
            forward
        };
        let target = self.ankle + Vec3::Y * contact.lift;
        let (knee, ankle) =
            two_bone_ik::solve(hip, self.knee + drop, self.ankle + drop, target, pole)?;
        let thigh = Quat::from_rotation_arc(upper.normalize(), (knee - hip).normalize());
        let calf = Quat::from_rotation_arc(lower.normalize(), (ankle - knee).normalize());
        // Each correction maps the original animated world pose directly to its solved pose.
        let delta =
            |from: Vec3, to: Vec3, q: Quat| Mat4::from_rotation_translation(q, to - q * from);
        Some([
            (self.ids[0], delta(self.hip, hip, thigh)),
            (self.ids[1], delta(self.knee, knee, calf)),
            (self.ids[2], delta(self.ankle, ankle, contact.tilt)),
        ])
    }
}

fn subtree(bone: &mut Bone, id: usize) -> Option<&mut Bone> {
    if bone.id == id {
        return Some(bone);
    }
    bone.children
        .iter_mut()
        .find_map(|child| subtree(child, id))
}

fn apply(bone: &mut Bone, skin: &mut [Mat4], inherited: Mat4, changes: &[[(usize, Mat4); 3]; 2]) {
    let delta = changes
        .iter()
        .flatten()
        .find(|(id, _)| *id == bone.id)
        .map_or(inherited, |x| x.1);
    bone.global_transform = delta * bone.global_transform;
    skin[bone.id] = bone.global_transform * bone.offset;
    for child in &mut bone.children {
        apply(child, skin, delta, changes);
    }
}

pub fn update(
    em: &mut EntityManager,
    assets: &crate::world::WorldAssets,
    ps: &PhysicsState,
    dt: f32,
) {
    for entry in em.skellingtons.iter_mut() {
        let id = entry.key();
        if em.ragdolls.contains(id) {
            continue;
        }
        let Some(animator) = em.animators.get_mut(id) else {
            continue;
        };
        let state = &mut animator.foot_ik;
        if animator.current_animation != AnimationType::Idle
            || animator.next_animation != AnimationType::Idle
            || !em.grounded_states.get(id).is_some_and(|g| g.is_grounded)
        {
            state.contacts = None;
            continue;
        }
        if !state.fresh_idle {
            continue;
        }
        let (Some(t), Some(handle), Some(clip)) = (
            em.transforms.get(id),
            em.physics_handles.get(id),
            animator.animations.get_mut(&AnimationType::Idle),
        ) else {
            continue;
        };
        let rig = &assets.animation(*em.model_ids.get(id).unwrap()).library.rig;
        let (Some(pelvis), Some(chains)) = (rig.pelvis, rig.legs) else {
            continue;
        };
        let Some(root) = subtree(entry.value_mut(), pelvis) else {
            continue;
        };
        let world = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.position);
        let filter = QueryFilter::default()
            .groups(InteractionGroups::new(
                GROUP_PLAYER.into(),
                GROUP_TERRAIN.into(),
            ))
            .exclude_rigid_body(handle.rigid_body)
            .exclude_sensors();
        let [Some(left), Some(right)] = chains.map(|chain| sample(root, chain, world, ps, filter))
        else {
            state.contacts = None;
            continue;
        };
        let mut contacts = [left.contact, right.contact];
        if let Some(previous) = state.contacts {
            let weight = 1.0 - (-20.0 * dt).exp();
            for (c, p) in contacts.iter_mut().zip(previous) {
                c.lift = p.lift + (c.lift - p.lift) * weight;
                c.tilt = p.tilt.slerp(c.tilt, weight);
            }
        }
        state.contacts = Some(contacts);
        // Lower the pelvis toward the downhill foot.
        let drop = Vec3::Y * contacts[0].lift.min(contacts[1].lift).clamp(-0.2, 0.0);
        let forward = t.rotation * Vec3::Z;
        let (Some(l), Some(r)) = (
            left.corrections(drop, contacts[0], forward),
            right.corrections(drop, contacts[1], forward),
        ) else {
            continue;
        };
        let inverse = world.inverse();
        let local = |delta| inverse * delta * world;
        let changes = [l, r].map(|leg| leg.map(|(id, m)| (id, local(m))));
        apply(
            root,
            &mut clip.current_pose,
            local(Mat4::from_translation(drop)),
            &changes,
        );
    }
}
