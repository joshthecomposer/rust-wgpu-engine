use crate::{camera::Camera, config::game_config::GameConfig, encounter_intro::IntroConfig};
use imgui::{Condition, Ui};

#[derive(Default)]
pub(super) struct CameraShakeEditor {
    preview: bool,
    elapsed: f32,
    impact_at: Option<f32>,
    status: String,
}

impl CameraShakeEditor {
    pub(super) fn draw(
        &mut self,
        ui: &Ui,
        camera: &Camera,
        config: &mut IntroConfig,
        path: &str,
    ) -> Option<Camera> {
        ui.window("Camera Shake")
            .position([0.0, 100.0], Condition::FirstUseEver)
            .size([390.0, 205.0], Condition::FirstUseEver)
            .collapsed(true, Condition::FirstUseEver)
            .build(|| {
                ui.text_disabled("Encounter intro  /  Preview at peak wind");
                let mut changed = ui.slider("Intensity", 0.0, 10.0, &mut config.shake_intensity);
                changed |= ui.slider("Frequency (Hz)", 0.0, 20.0, &mut config.shake_frequency_hz);
                ui.checkbox("Preview rumble", &mut self.preview);
                ui.same_line();
                if ui.button("Trigger impact") {
                    self.impact_at = Some(self.elapsed);
                }
                if ui.button("Restore defaults") {
                    let defaults = IntroConfig::default();
                    config.shake_intensity = defaults.shake_intensity;
                    config.shake_frequency_hz = defaults.shake_frequency_hz;
                    changed = true;
                }
                if changed {
                    self.status.clear();
                }
                ui.same_line();
                if ui.button("Save shake") {
                    self.status = match GameConfig::save_camera_shake(path, config) {
                        Ok(()) => "Saved camera shake".into(),
                        Err(err) => format!("Save failed: {err}"),
                    };
                }
                if config.shake_intensity <= 0.0 || config.shake_frequency_hz <= 0.0 {
                    ui.text_disabled("Zero intensity or frequency disables shake.");
                }
                ui.text_wrapped(&self.status);
            })?;

        self.elapsed += ui.io().delta_time;
        let since_peak = self.impact_at.map_or(0.0, |start| self.elapsed - start);
        if since_peak > 1.5 {
            self.impact_at = None;
        }
        if !self.preview && self.impact_at.is_none() {
            return None;
        }
        let time = if self.preview { self.elapsed } else { 0.0 };
        config.shaken_camera(camera, 1.0, time, since_peak)
    }
}
