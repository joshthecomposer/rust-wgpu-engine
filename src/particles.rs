pub mod mist;

use glam::{vec3, Quat, Vec3, Vec4};
use rand::{rng, Rng};

use crate::{
    command_buffer::{CommandBuffer, PartKind},
    config::{
        emitter_data::{EmitterBlackboard, EmitterData, EmitterOptions, SpawnShape},
        world_data::Attachment,
        Config,
    },
    entity_manager::EntityManager,
    ribbon_trails::RibbonTrails,
};

#[derive(Debug)]
pub struct Emitter {
    pub positions: Vec<Vec3>,
    pub times_alive: Vec<f32>,
    pub lifetimes: Vec<f32>,
    pub velocities: Vec<Vec3>,
    pub rotation_speeds: Vec<f32>,
    pub rotation_offsets: Vec<f32>,

    pub count: usize,
    pub alive: bool,
    pub name: String,

    pub pps: Option<usize>,
    pub emit_accumulator: f32,
    trail_target: Option<PartKind>,
    blade_base: Option<Vec3>,
    pub origin: Vec3,
    pub options: EmitterOptions,
    pub texture_path: Option<String>,
    pub texture_has_alpha: bool,
    pub colors: Vec<Vec4>,
    pub gravity: f32,

    pub alphas: Vec<f32>,
    pub base_alphas: Vec<f32>,
    pub end_alphas: Vec<f32>,
    pub alpha_powers: Vec<f32>,

    pub scales: Vec<f32>,
    pub base_scales: Vec<f32>,
    pub end_scales: Vec<f32>,
    pub scale_powers: Vec<f32>,

    pub has_bloom: bool,
}

impl Emitter {
    pub fn new() -> Self {
        Self {
            positions: vec![],
            times_alive: vec![],
            lifetimes: vec![],
            velocities: vec![],

            rotation_speeds: vec![],
            rotation_offsets: vec![],
            count: 0,
            alive: true,
            name: String::new(),

            pps: None,
            emit_accumulator: 0.0,
            trail_target: None,
            blade_base: None,
            origin: Vec3::splat(1.0),
            options: EmitterOptions::default(),
            texture_path: None,
            texture_has_alpha: true,
            colors: vec![],
            gravity: 0.0,

            alpha_powers: vec![],
            alphas: vec![],
            base_alphas: vec![],
            end_alphas: vec![],

            scale_powers: vec![],
            scales: vec![],
            base_scales: vec![],
            end_scales: vec![],

            has_bloom: false,
        }
    }
}

// an emitter that is just being previewed in the editor
#[derive(Debug)]
pub struct StagedEmitter {
    definition: EmitterBlackboard,
    pub id: usize,
    pub emitter: Emitter,
}

pub struct ParticleSystem {
    pub mist: mist::GroundMist,
    pub ribbons: RibbonTrails,
    pub emitters: Vec<Emitter>,
    // One slot per world placement. Keep completed bursts until the world resets.
    placed: Vec<Option<Emitter>>,
    pub emitter_data: EmitterData,

    pub next_staged_id: usize,
    pub staged_emitters: Vec<StagedEmitter>,
    pub render_staged_emitters: bool,
}

impl ParticleSystem {
    pub fn new(ed_file: &str) -> Self {
        let emitter_data = EmitterData::load_from_file(ed_file);

        Self {
            mist: mist::GroundMist::default(),
            ribbons: RibbonTrails::new(),
            emitters: vec![],
            placed: vec![],
            emitter_data,

            next_staged_id: 0,
            staged_emitters: vec![],
            render_staged_emitters: false,
        }
    }

    pub fn iter_drawable(&self) -> impl Iterator<Item = &Emitter> {
        let render_staged = self.render_staged_emitters;
        let staged_iter = self
            .staged_emitters
            .iter()
            .filter(move |_| render_staged)
            .map(|s| &s.emitter);
        self.placed
            .iter()
            .flatten()
            .filter(|e| e.alive)
            .chain(self.emitters.iter())
            .chain(staged_iter)
    }

    fn create_emitter(ed: &EmitterBlackboard, origin: Vec3, direction: Option<Vec3>) -> Emitter {
        let mut e = Emitter::new();
        e.name = ed.name.clone();
        e.origin = origin;
        e.gravity = ed.gravity;
        e.pps = ed.pps;
        e.options = ed.options;
        e.texture_path = ed.texture_path.clone();
        e.texture_has_alpha = ed.texture_has_alpha;
        e.has_bloom = ed.has_bloom;
        Self::calculate_particle_data(ed, origin, direction, &mut e);

        // Seed earlier emissions at their actual ages. The update loop discards
        // expired samples so longer-lived particles are represented correctly.
        if let Some(rate) = ed.pps.filter(|&r| r > 0 && ed.options.prewarm) {
            let lifetime = ed.particle_lifetime.max_element();
            for n in 1..(rate as f32 * lifetime).ceil() as usize {
                Self::calculate_particle_data(ed, origin, direction, &mut e);
                let age = n as f32 / rate as f32;
                e.times_alive[n] = age;
                let gravity = Vec3::Y * e.gravity;
                e.positions[n] += (e.velocities[n] + gravity * (age * 0.5)) * age;
                e.velocities[n] += gravity * age;
            }
        }
        e
    }

    pub fn spawn_oneshot_editor_emitter(&mut self, ed: &EmitterBlackboard, origin: Vec3) -> usize {
        let emitter = Self::create_emitter(ed, origin, Some(ed.direction));
        let current_id = self.next_staged_id;
        let staged_emitter = StagedEmitter {
            definition: ed.clone(),
            id: current_id,
            emitter,
        };
        self.staged_emitters.push(staged_emitter);
        self.next_staged_id += 1;

        current_id
    }

    fn spawn_emitter(
        &mut self,
        emitter_name: &str,
        origin: Vec3,
        direction: Option<Vec3>,
    ) -> &mut Emitter {
        let ed = &self.emitter_data.one_shot_data[emitter_name];
        self.emitters
            .push(Self::create_emitter(ed, origin, direction));
        self.emitters.last_mut().unwrap()
    }

    pub fn update_weapon_effects(
        &mut self,
        cmds: &mut CommandBuffer,
        em: &EntityManager,
        physics: &crate::physics::PhysicsState,
        dt: f32,
    ) {
        self.ribbons.update(&mut cmds.ribbons, em, physics, dt);
        // Stop emission on the first tick without a matching command. Existing
        // particles finish their lifetimes independently of the weapon.
        for e in &mut self.emitters {
            if let Some(target) = e.trail_target.filter(|kind| kind.follows_weapon()) {
                if !cmds
                    .particles
                    .iter()
                    .any(|c| c.kind == target && c.name == e.name)
                {
                    e.trail_target = None;
                    e.pps = None;
                }
            }
        }
    }

    pub fn restart_preset(&mut self, preset: &str) {
        for slot in &mut self.placed {
            if slot.as_ref().is_some_and(|e| e.name == preset) {
                *slot = None;
            }
        }
    }

    pub fn restart_placement(&mut self, index: usize) {
        if let Some(slot) = self.placed.get_mut(index) {
            *slot = None;
        }
    }

    pub fn remove_placement(&mut self, index: usize) {
        if index < self.placed.len() {
            self.placed.remove(index);
        }
    }

    fn update_placements(&mut self, em: &EntityManager, camera: Vec3, dt: f32, wind: Vec3) {
        let placements = &em.serializable_world_data.emitters;
        self.placed.resize_with(placements.len(), || None);
        for (slot, placement) in self.placed.iter_mut().zip(placements) {
            let Some(def) = self.emitter_data.one_shot_data.get(&placement.preset) else {
                *slot = None;
                continue;
            };
            let anchor = match &placement.attachment {
                Attachment::World => Some(Vec3::ZERO),
                Attachment::Camera => Some(camera),
                Attachment::CameraXZ => Some(camera.with_y(0.0)),
                Attachment::Player => em
                    .get_player_id()
                    .and_then(|id| em.transforms.get(id))
                    .map(|t| t.position),
                Attachment::Entity(name) => em
                    .names
                    .iter()
                    .find(|entry| entry.value() == name)
                    .and_then(|entry| em.transforms.get(entry.key()))
                    .map(|t| t.position),
            };
            if let Some(anchor) = anchor {
                Self::update_placement(slot, def, anchor + placement.offset, dt, wind);
            } else {
                *slot = None;
            }
        }
    }

    fn update_placement(
        slot: &mut Option<Emitter>,
        def: &EmitterBlackboard,
        origin: Vec3,
        dt: f32,
        wind: Vec3,
    ) {
        if def.pps == Some(0) {
            *slot = None;
            return;
        }
        let e = slot.get_or_insert_with(|| Self::create_emitter(def, origin, Some(def.direction)));
        if e.alive {
            e.origin = origin;
            e.pps = def.pps;
            e.has_bloom = def.has_bloom;
            Self::update_emitter(e, dt, def, origin, None, wind);
        }
    }

    pub fn update(
        &mut self,
        dt: f32,
        cmds: &mut CommandBuffer,
        em: &EntityManager,
        camera: Vec3,
        wind: glam::Vec2,
    ) {
        let wind = vec3(wind.x, 0.0, wind.y);
        self.update_placements(em, camera, dt, wind);
        // ==========================
        // evaluate commands
        // ==========================
        let partcmds = std::mem::take(&mut cmds.particles);

        for c in partcmds {
            match c.kind {
                PartKind::WeaponOrigin(id) => {
                    let Some(origin) = em.world_weapon_tips.get(id) else {
                        eprintln!("Failed to find the tip for the given weapon");
                        continue;
                    };

                    let Some(owner) = em.owners.get(id) else {
                        eprintln!("Weapon has no owner, this seems wrong...");
                        continue;
                    };

                    let yaw = em.yaws.get(*owner).unwrap();

                    let direction = vec3(yaw.sin(), 0.0, yaw.cos());

                    self.spawn_emitter(&c.name, *origin, Some(direction));
                }
                PartKind::EntityOrigin(id) | PartKind::FollowEntity(id) => {
                    let Some(trans) = em.transforms.get(id) else {
                        eprintln!("Failed to find the transform for the entity");
                        continue;
                    };

                    let emitter = self.spawn_emitter(&c.name, trans.position, Some(c.direction));
                    if matches!(c.kind, PartKind::FollowEntity(_)) {
                        emitter.trail_target = Some(c.kind);
                    }
                }
                PartKind::FollowWeaponTip(id) | PartKind::FollowWeaponLength(id) => {
                    if self
                        .emitters
                        .iter()
                        .any(|e| e.trail_target == Some(c.kind) && e.name == c.name)
                    {
                        continue;
                    }
                    let Some(&tip) = em.world_weapon_tips.get(id) else {
                        continue;
                    };
                    let Some(preset) = self.emitter_data.one_shot_data.get(&c.name) else {
                        eprintln!("Unknown weapon particle preset: {}", c.name);
                        continue;
                    };
                    if preset.pps.unwrap_or(0) == 0 {
                        continue;
                    }
                    let base = match c.kind {
                        PartKind::FollowWeaponLength(_) => {
                            em.collider_transforms.get(id).map(|t| t.position)
                        }
                        _ => None,
                    };
                    let origin = base.map_or(tip, |b| b.lerp(tip, rng().random::<f32>()));
                    let emitter = self.spawn_emitter(&c.name, origin, Some(c.direction));
                    emitter.origin = tip;
                    emitter.blade_base = base;
                    emitter.trail_target = Some(c.kind);
                }
                PartKind::WorldOrigin(pos) => {
                    self.spawn_emitter(&c.name, pos, Some(c.direction));
                }
            }
        }

        let ed = &self.emitter_data;
        for e in &mut self.emitters {
            let previous = e.origin;
            let previous_base = e.blade_base;
            if let Some(target) = e.trail_target {
                let origin = match target {
                    PartKind::FollowEntity(id) => em.transforms.get(id).map(|t| t.position),
                    PartKind::FollowWeaponTip(id) | PartKind::FollowWeaponLength(id) => {
                        if previous_base.is_some() {
                            e.blade_base = em.collider_transforms.get(id).map(|t| t.position);
                        }
                        em.transforms
                            .get(id)
                            .and_then(|_| em.world_weapon_tips.get(id).copied())
                    }
                    _ => None,
                };
                if let Some(origin) = origin {
                    e.origin = origin;
                } else {
                    e.trail_target = None;
                    e.pps = None;
                }
            }
            Self::update_emitter(e, dt, &ed.one_shot_data[&e.name], previous, previous_base, wind);
        }
        self.emitters.retain(|e| e.alive);

        for se in self.staged_emitters.iter_mut() {
            let origin = se.emitter.origin;
            Self::update_emitter(&mut se.emitter, dt, &se.definition, origin, None, wind);
        }
        self.staged_emitters.retain(|se| se.emitter.alive);
    }

    fn update_emitter(
        emitter: &mut Emitter,
        dt: f32,
        def: &EmitterBlackboard,
        previous: Vec3,
        previous_base: Option<Vec3>,
        wind: Vec3,
    ) {
        let drift = wind * def.options.wind_response;
        let gravity = Vec3::new(0.0, emitter.gravity, 0.0);
        emitter.options = def.options;
        if let Some(pps) = emitter.pps {
            if pps > 0 && dt > 0.0 {
                emitter.emit_accumulator += dt;
                let seconds_per_particle = 1.0 / pps as f32;

                while emitter.emit_accumulator >= seconds_per_particle {
                    emitter.emit_accumulator -= seconds_per_particle;
                    // Sample the path at each emission time, even on slow frames.
                    let t = emitter.emit_accumulator / dt;
                    let tip = emitter.origin.lerp(previous, t);
                    let origin = match (emitter.blade_base, previous_base) {
                        (Some(base), Some(old)) => {
                            base.lerp(old, t).lerp(tip, rng().random::<f32>())
                        }
                        _ => tip,
                    };
                    Self::spawn_particle(emitter, def, origin);
                }
            }
        }

        // lifetime / gravity stuff
        let mut i = 0;
        while i < emitter.count {
            if emitter.times_alive[i] >= emitter.lifetimes[i] {
                let last = emitter.count - 1;

                emitter.positions.swap(i, last);
                emitter.times_alive.swap(i, last);
                emitter.lifetimes.swap(i, last);
                emitter.velocities.swap(i, last);
                emitter.rotation_speeds.swap(i, last);
                emitter.rotation_offsets.swap(i, last);

                emitter.alphas.swap(i, last);
                emitter.base_alphas.swap(i, last);
                emitter.end_alphas.swap(i, last);
                emitter.alpha_powers.swap(i, last);

                emitter.scales.swap(i, last);
                emitter.base_scales.swap(i, last);
                emitter.end_scales.swap(i, last);
                emitter.scale_powers.swap(i, last);

                emitter.colors.swap(i, last);

                emitter.count -= 1;
            } else {
                emitter.times_alive[i] += dt;
                emitter.velocities[i] += gravity * dt;
                emitter.positions[i] += (emitter.velocities[i] + drift) * dt;
                let options = emitter.options;
                let p = &mut emitter.positions[i];
                if options.turbulence != 0.0 {
                    let phase = emitter.times_alive[i] + emitter.lifetimes[i] * 5.0;
                    *p += vec3(phase.sin(), 0.4 * (phase * 0.7).cos(), (phase * 0.8).cos())
                        * options.turbulence
                        * dt;
                }
                if let SpawnShape::Box {
                    half_extents,
                    wrap_xz: true,
                } = options.shape
                {
                    for axis in [0, 2] {
                        let w = half_extents[axis].abs();
                        let offset = p[axis] - emitter.origin[axis];
                        if w > 0.0 && offset.abs() > w {
                            p[axis] = emitter.origin[axis] + (offset + w).rem_euclid(2.0 * w) - w;
                        }
                    }
                }
                i += 1;
            }
        }

        if emitter.count == 0 {
            if let Some(pps) = emitter.pps {
                if pps == 0 {
                    emitter.alive = false;
                }
            } else {
                emitter.alive = false;
            }
        }
    }

    pub fn edit_staged_emitter(&mut self, id: usize, ed: &EmitterBlackboard, origin: Vec3) {
        if let Some(se) = self.staged_emitters.iter_mut().find(|se| se.id == id) {
            let emitter = &mut se.emitter;

            emitter.origin = origin;
            emitter.gravity = ed.gravity;
            emitter.name = ed.name.clone();
            emitter.texture_has_alpha = ed.texture_has_alpha;
            emitter.pps = ed.pps;
            emitter.has_bloom = ed.has_bloom;
            se.definition = ed.clone();
            emitter.texture_path = ed.texture_path.clone();
        }
    }

    fn spawn_particle(emitter: &mut Emitter, ed: &EmitterBlackboard, origin: Vec3) {
        let desired_dir = if ed.direction.length_squared() > 0.0 {
            Some(ed.direction.normalize())
        } else {
            Some(Vec3::Y)
        };

        Self::calculate_particle_data(ed, origin, desired_dir, emitter);
    }

    pub fn calculate_particle_data(
        ed: &EmitterBlackboard,
        origin: Vec3,
        direction: Option<Vec3>,
        emitter: &mut Emitter,
    ) {
        let local_up = Vec3::Y;

        let desired_dir = direction.and_then(Vec3::try_normalize).unwrap_or(Vec3::Y);

        let mut rng = rng();

        // How many particles to spawn this call?
        // - Oneshot emitters (pps == None): spawn all at once
        // - Continuous emitters (pps == Some): spawn exactly 1 per call
        let num_to_spawn = if emitter.pps.is_none() {
            ed.particle_count
        } else {
            1
        };

        for _ in 0..num_to_spawn {
            let rot = Quat::from_rotation_arc(local_up, desired_dir);

            let offset = match ed.options.shape {
                SpawnShape::Disc => {
                    let angle = if ed.angle_rand.x >= ed.angle_rand.y {
                        ed.angle_rand.x
                    } else {
                        rng.random_range(ed.angle_rand.x..=ed.angle_rand.y)
                    };
                    let radius = if ed.radius_rand.x >= ed.radius_rand.y {
                        ed.radius_rand.x
                    } else {
                        rng.random_range(ed.radius_rand.x..=ed.radius_rand.y)
                    };
                    let local = vec3(radius * angle.cos(), 0.0, radius * angle.sin());
                    rot * local
                }
                // Volumes are world-aligned regardless of the emission direction.
                SpawnShape::Box { half_extents, .. } => {
                    half_extents
                        * vec3(
                            rng.random_range(-1.0..=1.0),
                            rng.random_range(-1.0..=1.0),
                            rng.random_range(-1.0..=1.0),
                        )
                }
                SpawnShape::Sphere { radius } => {
                    let y: f32 = rng.random_range(-1.0..=1.0);
                    let a = rng.random_range(0.0..std::f32::consts::TAU);
                    let r = (1.0 - y * y).sqrt();
                    vec3(r * a.cos(), y, r * a.sin()) * radius * rng.random::<f32>().cbrt()
                }
            };
            let position = origin + offset;

            let radial_speed = if ed.radial_speed.x >= ed.radial_speed.y {
                ed.radial_speed.x
            } else {
                rng.random_range(ed.radial_speed.x..=ed.radial_speed.y)
            };

            let up_speed = if ed.up_speed.x >= ed.up_speed.y {
                ed.up_speed.x
            } else {
                rng.random_range(ed.up_speed.x..=ed.up_speed.y)
            };

            let jitter_amount = if ed.jitter.x >= ed.jitter.y {
                ed.jitter.x
            } else {
                rng.random_range(ed.jitter.x..=ed.jitter.y)
            };

            let jitter_dir = {
                let a = rng.random_range(0.0..std::f32::consts::TAU);
                vec3(a.cos(), 0.0, a.sin())
            };
            let jitter_local = jitter_dir * jitter_amount;

            let velocity = offset.normalize_or_zero() * radial_speed
                + rot * (Vec3::Y * up_speed + jitter_local);

            let lifetime = if ed.particle_lifetime.x >= ed.particle_lifetime.y {
                ed.particle_lifetime.x
            } else {
                rng.random_range(ed.particle_lifetime.x..=ed.particle_lifetime.y)
            };

            let scale = if ed.base_scale.x >= ed.base_scale.y {
                ed.base_scale.x
            } else {
                rng.random_range(ed.base_scale.x..=ed.base_scale.y)
            };

            let alpha = if ed.base_alpha.x >= ed.base_alpha.y {
                ed.base_alpha.x
            } else {
                rng.random_range(ed.base_alpha.x..=ed.base_alpha.y)
            };

            let color = if ed.colors.len() > 1 {
                ed.colors[rng.random_range(0..ed.colors.len())]
            } else {
                ed.colors[0]
            };

            // TODO: Instead allocate the right size at the beginning by multiplying the particles per second by the lifetime
            if emitter.count < emitter.positions.len() {
                let i = emitter.count;
                emitter.positions[i] = position;
                emitter.velocities[i] = velocity;
                emitter.colors[i] = color;
                emitter.lifetimes[i] = lifetime;
                emitter.times_alive[i] = 0.0;
                emitter.rotation_speeds[i] = 0.0;
                emitter.rotation_offsets[i] = 0.0;

                emitter.alphas[i] = alpha;
                emitter.base_alphas[i] = alpha;
                emitter.end_alphas[i] = alpha * ed.alpha_multiplier;
                emitter.alpha_powers[i] = ed.alpha_power;

                emitter.scales[i] = scale;
                emitter.base_scales[i] = scale;
                emitter.end_scales[i] = scale * ed.scale_multiplier;
                emitter.scale_powers[i] = ed.scale_power;
            } else {
                emitter.positions.push(position);
                emitter.velocities.push(velocity);
                emitter.colors.push(color);
                emitter.lifetimes.push(lifetime);
                emitter.times_alive.push(0.0);
                emitter.rotation_speeds.push(0.0);
                emitter.rotation_offsets.push(0.0);

                emitter.alphas.push(alpha);
                emitter.base_alphas.push(alpha);
                emitter.end_alphas.push(alpha * ed.alpha_multiplier);
                emitter.alpha_powers.push(ed.alpha_power);

                emitter.scales.push(scale);
                emitter.base_scales.push(scale);
                emitter.end_scales.push(scale * ed.scale_multiplier);
                emitter.scale_powers.push(ed.scale_power);
            }

            emitter.count += 1;
        }
    }
}

#[cfg(test)]
#[test]
fn moving_emission_origin_preserves_prewarmed_particles() {
    let def = EmitterBlackboard {
        options: EmitterOptions {
            prewarm: true,
            ..Default::default()
        },
        pps: Some(4),
        particle_lifetime: glam::Vec2::ONE,
        colors: vec![Vec4::ONE],
        ..Default::default()
    };
    let mut slot = None;
    ParticleSystem::update_placement(&mut slot, &def, Vec3::ZERO, 0.0, Vec3::ZERO);
    let e = slot.as_ref().unwrap();
    assert_eq!(e.times_alive, [0.0, 0.25, 0.5, 0.75]);
    let positions = e.positions.clone();
    ParticleSystem::update_placement(&mut slot, &def, Vec3::ONE, 0.0, Vec3::ZERO);
    let e = slot.unwrap();
    assert_eq!(e.origin, Vec3::ONE);
    assert_eq!(e.positions, positions);
}
