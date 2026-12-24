use crate::lights::{BossLighting, EyeShape};
use imgui::{Condition, Ui};

pub(super) fn draw(ui: &Ui, boss: &mut BossLighting) {
    ui.window("Boss Controls")
        .position([0.0, 390.0], Condition::FirstUseEver)
        .size([365.0, 435.0], Condition::FirstUseEver)
        .collapsed(true, Condition::FirstUseEver)
        .build(|| {
            let mut shape = boss.shape as usize;
            if ui.combo_simple_string("Eye shape", &mut shape, &["Disks", "Spheres", "No shape"]) {
                boss.shape = [EyeShape::Disks, EyeShape::Spheres, EyeShape::None][shape];
            }
            let mut color = boss.color.to_array();
            if ui.color_edit3("Eye color", &mut color) {
                boss.color = color.into();
            }
            if ui.button("White") {
                boss.color = glam::Vec3::ONE;
            }
            ui.same_line();
            if ui.button("Amethyst") {
                boss.color = glam::vec3(0.48, 0.055, 1.0);
            }
            ui.slider("Eye brightness", 0.0, 24.0, &mut boss.brightness);
            ui.slider("Eye radius", 0.02, 0.30, &mut boss.radius);
            ui.slider("Eye bloom", 0.0, 4.0, &mut boss.bloom);
            ui.separator();
            ui.slider("Palm brightness", 0.0, 40.0, &mut boss.palm_brightness);
            ui.slider("Palm bloom", 0.0, 6.0, &mut boss.palm_bloom);
            ui.slider("Palm shafts", 0.0, 3.0, &mut boss.palm_shafts);
            ui.separator();
            ui.slider("Directional light", 0.0, 1.0, &mut boss.directional);
            ui.slider("Eye shafts", 0.0, 3.0, &mut boss.shafts);
            ui.slider("Skin emission gain", 0.0, 4.0, &mut boss.skin_gain);
            if ui.button("Reset defaults") {
                *boss = BossLighting::default();
            }
            ui.text_disabled("Live preview only");
        });
}
