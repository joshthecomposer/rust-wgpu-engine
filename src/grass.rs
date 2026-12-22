use crate::{
    entity_manager::EntityManager,
    enums_types::Transform,
    physics::PhysicsState,
    util::constants::{GRAVITY, GROUP_TERRAIN},
    world::{ModelId, WorldAssets},
};
use glam::{Quat, Vec3};
use rapier3d::{
    parry::{
        bounding_volume::BoundingVolume,
        query::{cast_shapes, intersection_test, ShapeCastOptions},
    },
    prelude::{Collider, Group, InteractionGroups, QueryFilter, Ray},
};

#[derive(Clone, Copy)]
pub struct Parts {
    pub root: ModelId,
    pub top: ModelId,
    pub pivot: Vec3,
}

// Render-only fragments don't consume entity IDs or enter saved world data.
pub struct Clipping {
    pub model: ModelId,
    pub prev: Transform,
    pub curr: Transform,
    pivot: Vec3,
    initial_scale: Vec3,
    velocity: Vec3,
    spin: Vec3,
    age: f32,
    landing: Option<Landing>,
}

struct Landing {
    ground: Vec3,
    height: f32,
}

pub fn cut_melee(em: &mut EntityManager, ps: &PhysicsState, weapon: usize, source: usize) {
    if em.uncut_grass.is_empty() {
        return;
    }
    let handle = em.physics_handles.get(weapon).unwrap();
    let body = &ps.rigid_body_set[handle.rigid_body];
    let blade = &ps.collider_set[handle.collider];
    let Some(offset) = blade.position_wrt_parent() else {
        return;
    };
    // The hand pose is queued after the physics step. Sample the rotation about
    // the hand as well as translation, independent of sensor collision groups.
    let start = body.position();
    let end = body.next_position();
    let poses = [0.0, 0.25, 0.5, 0.75, 1.0]
        .map(|t| start.try_lerp_slerp(end, t, 1e-6).unwrap_or(*end) * offset);
    let motion = poses[4].translation.vector - poses[0].translation.vector;
    let mut sweep_bounds = blade.shape().compute_aabb(&poses[0]);
    for pose in &poses[1..] {
        sweep_bounds.merge(&blade.shape().compute_aabb(pose));
    }
    let swing = Vec3::new(motion.x, 0.0, motion.z);
    let origin = em.transforms.get(source).unwrap().position;
    cut_matching(em, ps, origin, swing, |tuft| {
        sweep_bounds.intersects(&tuft.compute_aabb())
            && poses.iter().any(|pose| {
                intersection_test(pose, blade.shape(), tuft.position(), tuft.shape())
                    .unwrap_or(false)
            })
    });
}

pub fn cut_projectiles(em: &mut EntityManager, ps: &PhysicsState) {
    if em.uncut_grass.is_empty() || em.source_ids.is_empty() {
        return;
    }
    let projectiles: Vec<_> = em.source_ids.iter().map(|entry| entry.key()).collect();
    for id in projectiles {
        let (Some(handle), Some(prev)) = (em.physics_handles.get(id), em.prev_transforms.get(id))
        else {
            continue;
        };
        let projectile = &ps.collider_set[handle.collider];
        // Sweep the sphere over the completed step, including its first frame
        // out of the weapon. A fast shot can cross a tuft between endpoints.
        let start = (prev.position, prev.rotation).into();
        let end = projectile.position();
        let shape = projectile.shape();
        let bounds = shape.compute_swept_aabb(&start, end);
        let motion = end.translation.vector - start.translation.vector;
        let direction = Vec3::new(motion.x, 0.0, motion.z);
        cut_matching(em, ps, prev.position, direction, |tuft| {
            bounds.intersects(&tuft.compute_aabb())
                && matches!(
                    cast_shapes(
                        &start,
                        &motion,
                        shape,
                        tuft.position(),
                        &nalgebra::Vector3::zeros(),
                        tuft.shape(),
                        ShapeCastOptions::with_max_time_of_impact(1.0),
                    ),
                    Ok(Some(_))
                )
        });
    }
}

fn cut_matching(
    em: &mut EntityManager,
    ps: &PhysicsState,
    origin: Vec3,
    motion: Vec3,
    hits: impl Fn(&Collider) -> bool,
) {
    em.uncut_grass.retain(|&id, parts| {
        let Some(handle) = em.physics_handles.get(id) else {
            return true;
        };
        let tuft = &ps.collider_set[handle.collider];
        if !hits(tuft) {
            return true;
        }

        let curr = em.transforms.get(id).unwrap().clone();
        let away = (curr.position - origin) * Vec3::new(1.0, 0.0, 1.0);
        let direction = motion
            .try_normalize()
            .unwrap_or_else(|| away.normalize_or_zero());
        em.model_ids.insert(id, parts.root);
        em.clippings.push(Clipping {
            model: parts.top,
            initial_scale: curr.scale,
            prev: curr.clone(),
            curr,
            pivot: parts.pivot,
            velocity: direction * 2.2 + Vec3::Y * 2.8,
            spin: Vec3::Y.cross(direction) * 8.0 + Vec3::Y * 2.0,
            age: 0.0,
            landing: None,
        });
        false
    });
}

pub fn update_clippings(em: &mut EntityManager, ps: &PhysicsState, assets: &WorldAssets, dt: f32) {
    const LIFETIME: f32 = 10.0;
    const SHRINK_TIME: f32 = 1.0;
    em.clippings.retain_mut(|piece| {
        piece.age += dt;
        if piece.age >= LIFETIME {
            return false;
        }
        piece.prev = piece.curr.clone();
        let fraction = ((LIFETIME - piece.age) / SHRINK_TIME).min(1.0);
        let center = if let Some(landing) = &piece.landing {
            // Shrink toward the surface, keeping the lowest vertex grounded.
            if fraction == 1.0 {
                return true;
            }
            landing.ground + Vec3::Y * landing.height * fraction
        } else {
            let t = &mut piece.curr;
            let center = t.position + t.rotation * (t.scale * piece.pivot);
            piece.velocity *= (-1.4 * dt).exp();
            piece.velocity.y -= GRAVITY * dt;
            t.rotation = (Quat::from_scaled_axis(piece.spin * dt) * t.rotation).normalize();
            let next = center + piece.velocity * dt;
            if piece.velocity.y <= 0.0 {
                piece.landing = landing_point(piece, ps, assets, center, next);
            }
            piece.landing.as_ref().map_or(next, |landing| {
                landing.ground + Vec3::Y * landing.height * fraction
            })
        };
        let t = &mut piece.curr;
        t.scale = piece.initial_scale * fraction;
        t.position = center - t.rotation * (t.scale * piece.pivot);
        true
    });
}

// Approximate the terrain under a small fragment by the plane at its center.
fn landing_point(
    piece: &Clipping,
    ps: &PhysicsState,
    assets: &WorldAssets,
    previous: Vec3,
    next: Vec3,
) -> Option<Landing> {
    let origin = Vec3::new(next.x, previous.y + 0.5, next.z);
    let ray = Ray::new(origin.to_array().into(), Vec3::NEG_Y.to_array().into());
    let filter = QueryFilter::default()
        .groups(InteractionGroups::new(Group::ALL, GROUP_TERRAIN.into()))
        .exclude_sensors();
    let (_, hit) = ps.query_pipeline.as_ref()?.cast_ray_and_get_normal(
        &ps.rigid_body_set,
        &ps.collider_set,
        &ray,
        origin.y - next.y + 1.0,
        false,
        filter,
    )?;
    let normal = Vec3::from_slice(hit.normal.as_slice());
    if normal.y < 0.1 {
        return None;
    }
    let ground = origin - Vec3::Y * hit.time_of_impact;
    let local_normal = (piece.curr.rotation.inverse() * normal) * piece.initial_scale;
    let lowest = assets
        .model(piece.model)
        .model
        .vertices
        .iter()
        .map(|v| (Vec3::from(v.position) - piece.pivot).dot(local_normal))
        .fold(f32::INFINITY, f32::min);
    let height = -lowest / normal.y;
    (next.y <= ground.y + height).then_some(Landing { ground, height })
}
