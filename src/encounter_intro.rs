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
    pub rise_bias: f32,
    pub reach_delay: f32,
    pub reach_duration: f32,
    pub wave_offset: f32,
    pub vocal_fade_duration: f32,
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
            rise_bias: 0.4,
            reach_delay: 0.0,
            reach_duration: giant_reach::DURATION,
            wave_offset: 0.0,
            vocal_fade_duration: 4.1,
            shake_ramp_duration: 3.0,
            shake_intensity: 0.240,
            shake_frequency_hz: 8.179,
        }
    }
}

#[derive(Default)]
pub struct Preview {
    pub time: f32,
    pub playing: bool,
}

#[derive(Default)]
pub struct EncounterIntro {
    giant: Option<usize>,
    direction: Vec2,
    pub elapsed: f32,
    pub preview: Option<Preview>,
    pub sample: IntroSample,
    wave_released: bool,
}

#[derive(Default)]
pub struct IntroSample {
    pub rise: f32,
    reach_elapsed: f32,
    pub shake_gain: f32,
    pub wind_gain: f32,
    pub vocal_gain: f32,
    pub wave_due: bool,
    pub finished: bool,
}

impl IntroConfig {
    pub fn reach_start(&self) -> f32 {
        self.giant_rise_duration.max(0.001) + self.reach_delay.max(0.0)
    }

    pub fn extension(&self) -> f32 {
        self.reach_start()
            + self.reach_duration.max(0.001) * (giant_reach::FULL_EXTENSION / giant_reach::DURATION)
    }

    pub fn wave_time(&self) -> f32 {
        (self.extension() + self.wave_offset).max(self.giant_rise_duration.max(0.001))
    }

    pub fn duration(&self) -> f32 {
        (self.reach_start() + self.reach_duration.max(0.001)).max(
            self.wave_time()
                + self
                    .wind_fade_duration
                    .max(self.vocal_fade_duration)
                    .max(0.001),
        )
    }

    /// Stateless sampling lets the editor seek without dispatching gameplay events.
    pub fn evaluate(&self, time: f32) -> IntroSample {
        let time = time.max(0.0);
        let rise_duration = self.giant_rise_duration.max(0.001);
        let progress = (time / rise_duration).min(1.0);
        let rise = smooth(progress + self.rise_bias.clamp(-1.0, 1.0) * progress * (1.0 - progress));
        let since_wave = time - self.wave_time();
        let t = (since_wave / self.wind_fade_duration.max(0.001)).clamp(0.0, 1.0);
        let fade = (1.0 - t).powi(3) * (1.0 + 3.0 * t);
        let ramp = self.shake_ramp_duration.clamp(0.001, rise_duration);
        IntroSample {
            rise,
            reach_elapsed: (time - self.reach_start()).max(0.0)
                * (giant_reach::DURATION / self.reach_duration.max(0.001)),
            shake_gain: smooth((time / ramp).min(1.0)) * fade,
            wind_gain: smooth(progress) * fade,
            vocal_gain: smooth(
                (1.0 - since_wave / self.vocal_fade_duration.max(0.001)).clamp(0.0, 1.0),
            ),
            wave_due: since_wave >= 0.0,
            finished: time >= self.duration(),
        }
    }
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
        self.wave_released
    }

    pub fn pose_giant(
        &self,
        em: &mut crate::entity_manager::EntityManager,
        assets: &crate::world::WorldAssets,
    ) {
        if let Some(id) = self.giant {
            if self.sample.reach_elapsed < giant_reach::DURATION {
                giant_reach::apply(em, assets, id, self.sample.rise, self.sample.reach_elapsed);
            }
        }
    }

    /// Shake only the rendered world. Input rays and the listener use the original camera.
    pub fn render_camera(&self, camera: &Camera, config: &IntroConfig, lag: f32) -> Option<Camera> {
        if camera.move_state != CameraState::Third && self.preview.is_none() {
            return None;
        }

        // Sample at the interpolated simulation time rather than stepping once per frame.
        let time = self
            .preview
            .as_ref()
            .map_or_else(|| (self.elapsed - lag).max(0.0), |p| p.time);
        config.shaken_camera(
            camera,
            self.sample.shake_gain,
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
        live: bool,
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
        let previewing = self.preview.is_some();
        if let Some(preview) = &mut self.preview {
            if preview.playing {
                preview.time += dt;
            }
            preview.time = preview.time.clamp(0.0, config.duration());
            if preview.time >= config.duration() {
                preview.playing = false;
            }
            self.sample = config.evaluate(preview.time);
        } else if live {
            self.elapsed += dt;
            self.sample = config.evaluate(self.elapsed);
            self.wave_released |= self.sample.wave_due;
        } else {
            // Restore the weapon room when leaving the editor.
            self.sample = config.evaluate(0.0);
        }
        let rise = self.sample.rise;
        if let Some((id, home)) = em.giant_home {
            let position = home + Vec3::Y * (config.giant_start_offset_y * (1.0 - rise));
            if let Some(transform) = em.transforms.get_mut(id) {
                transform.position = position;
                if let Some(handle) = em.physics_handles.get(id) {
                    physics.rigid_body_set[handle.rigid_body]
                        .set_next_kinematic_translation(position.into());
                }
            }
            if !previewing && rise >= 1.0 {
                em.giant_home = None;
            }
        }

        world.lights.gust = (self.sample.wind_gain > 0.0).then_some((
            self.direction,
            config.peak_wind_speed,
            self.sample.wind_gain,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_and_vocal_fade_follow_wrist_extension() {
        let config = IntroConfig::default();
        let wave = 16.0 + giant_reach::FULL_EXTENSION;
        let before = config.evaluate(wave - 0.01);
        assert!(!before.wave_due);
        assert_eq!(before.vocal_gain, 1.0);
        let at = config.evaluate(wave);
        assert!(at.wave_due);
        assert_eq!(at.vocal_gain, 1.0);
        assert!((config.evaluate(wave + 2.05).vocal_gain - 0.5).abs() < 0.0001);
        assert!(config.evaluate(wave + 4.1).vocal_gain < 0.0001);
    }
}
