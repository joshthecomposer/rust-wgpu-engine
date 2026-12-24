use crate::{physics::PhysicsState, util::constants::GROUP_TERRAIN};
use glam::Vec3;
use rapier3d::prelude::{Group, InteractionGroups, QueryFilter, Ray};
use std::collections::HashMap;

const EPS: f32 = 0.025;
const PERIOD: f32 = 1.0 / 15.0;

#[derive(Default)]
pub(super) struct Acoustics {
    listener: Vec3,
    probes: Vec<Vec3>,
    age: f32,
    refresh: bool,
    sources: HashMap<usize, Source>,
}

struct Source {
    target: f32,
    amount: f32,
}

impl Acoustics {
    pub fn begin_frame(&mut self, listener: Vec3, dt: f32) {
        self.listener = listener;
        self.age += dt;
        self.refresh = self.age >= PERIOD;
        if self.refresh {
            self.age %= PERIOD;
        }
        self.probes.clear();
    }

    pub fn forget(&mut self, id: usize) {
        self.sources.remove(&id);
    }

    pub fn continuous(&mut self, ps: &PhysicsState, id: usize, pos: Vec3, dt: f32) -> f32 {
        if self.refresh || !self.sources.contains_key(&id) {
            let target = self.trace(ps, pos);
            self.sources
                .entry(id)
                .or_insert(Source {
                    target,
                    amount: target,
                })
                .target = target;
        }
        let source = self.sources.get_mut(&id).unwrap();
        source.amount += (source.target - source.amount) * (1.0 - (-14.0 * dt).exp());
        source.amount
    }

    pub fn trace(&mut self, ps: &PhysicsState, pos: Vec3) -> f32 {
        let Some(query) = &ps.query_pipeline else {
            return 0.0;
        };
        let offset = pos - self.listener;
        let distance = offset.length();
        if distance <= 2.0 * EPS {
            return 0.0;
        }
        let direction = offset / distance;
        let filter = QueryFilter::exclude_dynamic()
            .exclude_sensors()
            .groups(InteractionGroups::new(Group::ALL, GROUP_TERRAIN.into()));
        let cast = |origin: Vec3, dir: Vec3, limit: f32| {
            query.cast_ray(
                &ps.rigid_body_set,
                &ps.collider_set,
                &Ray::new(origin.to_array().into(), dir.to_array().into()),
                limit,
                false,
                filter,
            )
        };

        // Skip endpoint contacts (especially footsteps on the floor). Trace through
        // each hit shape separately so air between distinct walls costs no energy.
        let mut origin = self.listener + direction * EPS;
        let mut remaining = distance - 2.0 * EPS;
        let mut depth = 0.0;
        for _ in 0..4 {
            let Some((handle, entry)) = cast(origin, direction, remaining) else {
                break;
            };
            let collider = &ps.collider_set[handle];
            let inside = origin + direction * (entry + EPS);
            let ray = Ray::new(inside.to_array().into(), direction.to_array().into());
            // Open meshes have no reliable exit. Treat them as a thin partition.
            let exit = collider.shape().cast_ray(
                collider.position(),
                &ray,
                (remaining - entry - EPS).max(0.0),
                false,
            );
            depth += exit.unwrap_or(0.0).min(3.0) + 0.15;
            let advance = entry + 2.0 * EPS + exit.unwrap_or(0.0);
            if advance >= remaining {
                break;
            }
            origin += direction * advance;
            remaining -= advance;
        }
        if depth == 0.0 {
            return 0.0;
        }

        // Share a spherical set of diffuse bounce points across blocked sources.
        // A miss can still sample an open doorway along the outgoing path.
        const COUNT: usize = 16;
        if self.probes.is_empty() {
            for i in 0..COUNT {
                let y = 1.0 - (2 * i + 1) as f32 / COUNT as f32;
                let r = (1.0 - y * y).sqrt();
                let (s, c) = (i as f32 * 2.3999631).sin_cos();
                let dir = Vec3::new(r * c, y, r * s);
                let travel = cast(self.listener, dir, 12.0).map_or(12.0, |(_, t)| t);
                self.probes
                    .push(self.listener + dir * (travel - EPS).max(0.0));
            }
        }
        let mut indirect = 0.0;
        for &point in &self.probes {
            let leg = pos.distance(point);
            if leg <= EPS || cast(point, (pos - point) / leg, leg - EPS).is_none() {
                indirect += distance / (self.listener.distance(point) + leg);
            }
        }
        let transmission = 0.78 * (-1.6 * depth).exp();
        (1.0 - transmission) * (1.0 - (indirect / COUNT as f32).min(0.75))
    }
}
