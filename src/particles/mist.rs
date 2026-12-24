use glam::{Vec2, Vec3, Vec3Swizzles};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

use crate::{config::game_config::FogConfig, entity_manager::EntityManager};

// One texel per terrain vertex. The extra border hides particle recycling
// outside the 52.5 m lighting grid, including the largest particle radius.
pub const SIZE: u32 = 128;
const HALF: f32 = SIZE as f32 * 0.5;
const COUNT: usize = 850;

struct Puff {
    pos: Vec2,
    impulse: Vec2,
    radius: f32,
    age: f32,
    lifetime: f32,
    speed: f32,
}

impl Puff {
    fn spawn(rng: &mut ChaCha8Rng, center: Vec2, prewarm: bool) -> Self {
        let lifetime = rng.random_range(10.0..25.0);
        Self {
            pos: center + Vec2::new(rng.random_range(-HALF..HALF), rng.random_range(-HALF..HALF)),
            impulse: Vec2::ZERO,
            radius: rng.random_range(1.5..4.0),
            age: if prewarm {
                rng.random_range(0.0..lifetime)
            } else {
                0.0
            },
            lifetime,
            speed: rng.random_range(0.7..1.3),
        }
    }
}

pub struct GroundMist {
    puffs: Vec<Puff>,
    rng: ChaCha8Rng,
    // R = accumulated density, G = normalized terrain height.
    pub pixels: Vec<[u8; 2]>,
    pub origin: Vec2,
    time: f32,
}

impl Default for GroundMist {
    fn default() -> Self {
        Self {
            puffs: Vec::new(),
            rng: ChaCha8Rng::seed_from_u64(794),
            pixels: vec![[0; 2]; (SIZE * SIZE) as usize],
            origin: Vec2::ZERO,
            time: 0.0,
        }
    }
}

impl GroundMist {
    pub fn update(
        &mut self,
        dt: f32,
        eye: Vec3,
        ecs: &EntityManager,
        terrain: &image::GrayImage,
        fog: FogConfig,
    ) {
        if fog.rolling_density <= 0.0 {
            return;
        }
        let center = eye.xz().floor();
        self.origin = center - HALF;
        let dt = if fog.wind_enabled { dt } else { 0.0 };
        let wind = fog.fog_velocity();
        self.time += dt * wind.length();
        let (w, h) = terrain.dimensions();
        let offset = self.origin.as_ivec2() + glam::ivec2(w as i32 / 2, h as i32 / 2);
        for (y, row) in self.pixels.chunks_exact_mut(SIZE as usize).enumerate() {
            let z = (offset.y + y as i32).clamp(0, h as i32 - 1) as u32;
            for (x, pixel) in row.iter_mut().enumerate() {
                let col = (offset.x + x as i32).clamp(0, w as i32 - 1) as u32;
                *pixel = [0, terrain.get_pixel(col, z)[0]];
            }
        }
        let actors: Vec<_> = ecs
            .player_controllers
            .iter()
            .map(|e| e.key())
            .chain(ecs.enemy_controllers.iter().map(|e| e.key()))
            .filter_map(|id| ecs.transforms.get(id))
            .map(|t| t.position)
            .filter(|p| (p.xz() - center).abs().max_element() < HALF && p.y.abs() < 4.0)
            .collect();
        if self.puffs.is_empty() {
            self.puffs
                .extend((0..COUNT).map(|_| Puff::spawn(&mut self.rng, center, true)));
        }
        let drag = (-1.6 * dt).exp();
        for puff in &mut self.puffs {
            puff.age += dt;
            if (puff.pos - center).abs().max_element() >= HALF {
                // Wrap at the hidden border, retaining age to avoid an empty leading edge.
                puff.pos =
                    self.origin + (puff.pos - self.origin).rem_euclid(Vec2::splat(2.0 * HALF));
                puff.impulse = Vec2::ZERO;
            }
            if puff.age >= puff.lifetime {
                *puff = Puff::spawn(&mut self.rng, center, false);
            }
            let t = puff.age / puff.lifetime;
            let radius = puff.radius * (1.0 + 0.5 * t);
            let mut force = Vec2::ZERO;
            for actor in &actors {
                let delta = puff.pos - actor.xz();
                let weight = (1.0 - delta.length_squared() / (radius + 1.0).powi(2)).max(0.0);
                force += delta * weight * weight;
            }
            puff.impulse = puff.impulse * drag + force.clamp_length_max(2.0) * (2.5 * (1.0 - drag));
            // Cross-axis waves give neighboring puffs a common swirling flow.
            let eddy = Vec2::new(
                (puff.pos.y * 0.48 + self.time * 0.6).sin(),
                (puff.pos.x * 0.35 - self.time * 0.4).cos(),
            );
            puff.pos +=
                dt * (wind * puff.speed + eddy * wind.length() * fog.turbulence + puff.impulse);
            let fade = (t.min(1.0 - t) * 5.0).min(1.0);
            let opacity = 150.0 * fade * fade * (3.0 - 2.0 * fade);
            let p = puff.pos - self.origin;
            let lo = (p - radius).ceil().max(Vec2::ZERO).as_ivec2();
            let hi = (p + radius)
                .floor()
                .min(Vec2::splat(SIZE as f32 - 1.0))
                .as_ivec2();
            // Compact bell kernel keeps the work bounded by the puff footprint.
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let r2 = p.distance_squared(Vec2::new(x as f32, y as f32)) / (radius * radius);
                    let weight = (1.0 - r2).max(0.0).powi(3);
                    let pixel = &mut self.pixels[y as usize * SIZE as usize + x as usize];
                    pixel[0] = pixel[0].saturating_add((weight * opacity).round() as u8);
                }
            }
        }
    }
}
