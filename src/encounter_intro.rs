use crate::animation::giant_reach;
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};

use crate::{camera::Camera, enums_types::CameraState, physics::PhysicsState, world::World};

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct IntroConfig {
    pub peak_wind_speed: f32,
    pub wind_fade_duration: f32,
    pub giant_start_offset_y: f32,
    pub giant_rise_duration: f32,
    pub shake_ramp_duration: f32,
    pub shake_intensity: f32,
    pub shake_frequency_hz: f32,
}

impl Default for IntroConfig {
    fn default() -> Self {
        Self {
            peak_wind_speed: 60.0,
            wind_fade_duration: 10.0,
            giant_start_offset_y: -225.0,
            giant_rise_duration: 16.0,
            shake_ramp_duration: 3.0,
            shake_intensity: 0.240,
            shake_frequency_hz: 8.179,
        }
    }
}

#[derive(Default)]
pub struct EncounterIntro {
    giant: Option<usize>,
    reach_elapsed: f32,
    shake_gain: f32,
    direction: Vec2,
    pub wind_gain: f32,
    elapsed: f32,
    pub finished: bool,
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

impl EncounterIntro {
    pub fn prepare(world: &mut World, physics: &mut PhysicsState, config: &IntroConfig) -> Self {
        let em = &mut world.ecs;
        let giant = em
            .entity_types
            .iter()
            .find(|e| e.value() == "Boss1")
            .map(|e| e.key());
        if let Some(id) = giant {
            let home = em.transforms.get(id).unwrap().position;
            em.giant_home = Some((id, home));
            let start = home + Vec3::Y * config.giant_start_offset_y;
            em.transforms.get_mut(id).unwrap().position = start;
            if let Some(prev) = em.prev_transforms.get_mut(id) {
                prev.position = start;
            }
            if let Some(handle) = em.physics_handles.get(id) {
                physics.rigid_body_set[handle.rigid_body].set_translation(start.into(), true);
            }
        }
        Self {
            giant,
            ..Self::default()
        }
    }

    pub fn wave_ready(&self) -> bool {
        self.reach_elapsed >= giant_reach::FULL_EXTENSION
    }

    pub fn throat_singing_gain(&self) -> f32 {
        const FADE_SECONDS: f32 = 4.1;
        let elapsed = self.reach_elapsed - giant_reach::FULL_EXTENSION;
        smooth((1.0 - elapsed / FADE_SECONDS).clamp(0.0, 1.0))
    }

    pub fn pose_giant(&self, em: &mut crate::entity_manager::EntityManager) {
        if let Some(id) = self.giant {
            if self.reach_elapsed > 0.0 && self.reach_elapsed < giant_reach::DURATION {
                giant_reach::apply(em, id, self.reach_elapsed);
            }
        }
    }

    /// Shake only the rendered world. Input rays and the listener use the original camera.
    pub fn render_camera(&self, camera: &Camera, config: &IntroConfig, lag: f32) -> Option<Camera> {
        if camera.move_state != CameraState::Third {
            return None;
        }

        // Sample at the interpolated simulation time rather than stepping once per frame.
        let time = (self.elapsed - lag).max(0.0);
        config.shaken_camera(
            camera,
            self.shake_gain,
            time,
            time - config.giant_rise_duration,
        )
    }
}

impl IntroConfig {
    pub fn shaken_camera(
        &self,
        camera: &Camera,
        gain: f32,
        time: f32,
        since_peak: f32,
    ) -> Option<Camera> {
        let strength = gain * self.shake_intensity.max(0.0);
        if strength <= 0.0 || self.shake_frequency_hz <= 0.0 {
            return None;
        }
        let phase = time * std::f32::consts::TAU * self.shake_frequency_hz;
        let rumble = 0.65 * phase.sin() + 0.35 * (phase * 1.73).sin();
        let roll = (phase * 0.61).sin() * 0.0015 * strength;

        // A short downward jolt and damped rebound when the giant settles.
        let since_peak = since_peak.max(0.0);
        let impact = (since_peak * 23.0).sin() * (-5.0 * since_peak).exp();
        let offset = Vec3::Y * strength * (0.018 * rumble - 0.055 * impact);
        let pitch = strength * (0.002 * (phase * 0.87).sin() + 0.005 * impact);

        let mut view = camera.clone();
        view.prev_pos += offset;
        view.position += offset;
        view.view = Mat4::from_rotation_z(roll)
            * Mat4::from_rotation_x(pitch)
            * camera.view
            * Mat4::from_translation(-offset);
        view.update_uniform();
        Some(view)
    }
}

impl EncounterIntro {
    pub fn update(
        &mut self,
        world: &mut World,
        physics: &mut PhysicsState,
        config: &IntroConfig,
        dt: f32,
    ) {
        let em = &mut world.ecs;
        if self.elapsed == 0.0 {
            // Lock the direction at pickup so moving around cannot steer the storm.
            if let Some((_, home)) = em.giant_home {
                if let Some(player) = em.get_player_id().and_then(|id| em.transforms.get(id)) {
                    self.direction = (player.position - home).xz().normalize_or_zero();
                }
            }
        }
        self.elapsed += dt;
        let rise_duration = config.giant_rise_duration.max(0.001);
        let progress = (self.elapsed / rise_duration).clamp(0.0, 1.0);
        // Lead the wind early, then ease into the final height at peak wind.
        let rise = smooth(progress + 0.4 * progress * (1.0 - progress));
        let fade_duration = config.wind_fade_duration.max(0.001);

        if let Some((id, home)) = em.giant_home {
            let position = home + Vec3::Y * (config.giant_start_offset_y * (1.0 - rise));
            if let Some(transform) = em.transforms.get_mut(id) {
                transform.position = position;
                if let Some(handle) = em.physics_handles.get(id) {
                    physics.rigid_body_set[handle.rigid_body]
                        .set_next_kinematic_translation(position.into());
                }
            }
            if rise >= 1.0 {
                em.giant_home = None;
            }
        }

        // Hold peak wind until the same wrist key that releases the first wave.
        self.reach_elapsed = (self.elapsed - rise_duration).max(0.0);
        let fade_elapsed = self.reach_elapsed - giant_reach::FULL_EXTENSION;
        self.finished =
            fade_elapsed >= fade_duration && self.reach_elapsed >= giant_reach::DURATION;
        let t = (fade_elapsed / fade_duration).clamp(0.0, 1.0);
        let fade = (1.0 - t).powi(3) * (1.0 + 3.0 * t);
        let shake_ramp = config.shake_ramp_duration.clamp(0.001, rise_duration);
        self.shake_gain = smooth((self.elapsed / shake_ramp).min(1.0)) * fade;
        self.wind_gain = smooth(progress) * fade;
        world.lights.gust = (self.wind_gain > 0.0).then_some((
            self.direction,
            config.peak_wind_speed,
            self.wind_gain,
        ));
    }
}
