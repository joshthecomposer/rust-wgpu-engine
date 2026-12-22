use std::collections::{HashMap, VecDeque};

use glam::{Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::{
    command_buffer::RibbonCmd, config::Config, entity_manager::EntityManager, physics::PhysicsState,
};

#[derive(Default, Deserialize, Serialize)]
#[serde(transparent)]
struct RibbonData(HashMap<String, RibbonStyle>);

impl Config for RibbonData {}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
pub struct RibbonStyle {
    pub lifetime: f32,
    pub color: Vec4,
    start_offset: f32,
    end_offset: f32,
    pub fade_power: f32,
    pub has_bloom: bool,
}

#[derive(Clone, Copy)]
pub struct Sample {
    pub base: Vec3,
    pub tip: Vec3,
    pub age: f32,
}

struct Trail {
    source: Option<RibbonCmd>,
    style: RibbonStyle,
    samples: VecDeque<Sample>,
}

pub struct RibbonTrails {
    data: RibbonData,
    trails: Vec<Trail>,
    step: f32,
}

impl RibbonTrails {
    pub fn new() -> Self {
        Self {
            data: RibbonData::load_from_file("config/ribbon_data.json"),
            trails: Vec::new(),
            step: 0.0,
        }
    }

    pub fn update(
        &mut self,
        commands: &mut Vec<RibbonCmd>,
        em: &EntityManager,
        physics: &PhysicsState,
        dt: f32,
    ) {
        self.step = dt;
        for trail in &mut self.trails {
            for sample in &mut trail.samples {
                sample.age += dt;
            }
            // Keep one extra tick for render interpolation.
            while trail
                .samples
                .front()
                .is_some_and(|s| s.age > trail.style.lifetime + dt)
            {
                trail.samples.pop_front();
            }
        }
        for command in commands.drain(..) {
            let weapon = command.weapon;
            let Some(&style) = self.data.0.get(&command.name) else {
                eprintln!("Unknown ribbon preset: {}", command.name);
                continue;
            };
            let Some((base, tip)) = blade_endpoints(em, physics, weapon) else {
                continue;
            };
            let source = Some(command);
            if style.lifetime <= 0.0 {
                continue;
            }
            let trail = match self.trails.iter_mut().find(|t| t.source == source) {
                Some(trail) => trail,
                None => {
                    self.trails.push(Trail {
                        source,
                        style,
                        samples: VecDeque::new(),
                    });
                    self.trails.last_mut().unwrap()
                }
            };
            trail.samples.push_back(Sample {
                base: base.lerp(tip, style.start_offset),
                tip: base.lerp(tip, style.end_offset),
                age: 0.0,
            });
        }
        // Detached trails fade independently, even if the same weapon swings again.
        self.trails.retain_mut(|trail| {
            if trail.samples.back().is_some_and(|s| s.age > 0.0) {
                trail.source = None;
            }
            trail.samples.len() >= 2 || trail.source.is_some() && !trail.samples.is_empty()
        });
    }

    pub fn for_each_segment(&self, alpha: f32, mut emit: impl FnMut(Sample, Sample, RibbonStyle)) {
        let delay = (1.0 - alpha.clamp(0.0, 1.0)) * self.step;
        for trail in &self.trails {
            for (a, b) in trail.samples.iter().zip(trail.samples.iter().skip(1)) {
                let mut a = *a;
                let mut b = *b;
                a.age -= delay;
                b.age -= delay;
                if b.age >= trail.style.lifetime {
                    continue;
                }
                if b.age < 0.0 {
                    let t = a.age / self.step;
                    b.base = a.base.lerp(b.base, t);
                    b.tip = a.tip.lerp(b.tip, t);
                    b.age = 0.0;
                }
                emit(a, b, trail.style);
            }
        }
    }
}

// The rigid body follows the animated weapon one physics tick later. Transform
// the local bounding box with the same pose used for the visible weapon.
fn blade_endpoints(
    em: &EntityManager,
    physics: &PhysicsState,
    weapon: usize,
) -> Option<(Vec3, Vec3)> {
    let pose = em.transforms.get(weapon)?;
    let collider = physics
        .collider_set
        .get(em.physics_handles.get(weapon)?.collider)?;
    let center: Vec3 = collider.position_wrt_parent()?.translation.vector.into();
    let half = Vec3::Y * collider.shape().as_cuboid()?.half_extents.y;
    let world = |p: Vec3| pose.position + pose.rotation * (pose.scale * p);
    Some((world(center - half), world(center + half)))
}
