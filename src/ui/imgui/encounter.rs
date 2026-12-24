use crate::{
    config::game_config::GameConfig,
    encounter_intro::{EncounterIntro, IntroConfig, Preview},
};
use imgui::{Condition, ImColor32, Ui};

#[derive(Default)]
pub(super) struct EncounterEditor {
    status: String,
    drag: Option<(usize, f32)>,
}

impl EncounterEditor {
    pub(super) fn draw(
        &mut self,
        ui: &Ui,
        config: &mut IntroConfig,
        path: &str,
        mut player: Option<&mut EncounterIntro>,
        weapon_room: bool,
    ) {
        let visible = ui
            .window("Encounter timeline")
            .position([0.0, 330.0], Condition::FirstUseEver)
            .size([760.0, 490.0], Condition::FirstUseEver)
            .collapsed(true, Condition::FirstUseEver)
            .build(|| {
                let live = !weapon_room && player.is_some();
                let mut time = player.as_ref().map_or(0.0, |p| p.elapsed);
                if let Some(p) = player.as_mut().filter(|_| weapon_room) {
                    let preview = p.preview.get_or_insert_with(Preview::default);
                    if ui.button(if preview.playing { "Pause" } else { "Play" }) {
                        if preview.time >= config.duration() {
                            preview.time = 0.0;
                        }
                        preview.playing = !preview.playing;
                    }
                    ui.same_line();
                    if ui.button("Restart") {
                        preview.time = 0.0;
                        preview.playing = true;
                    }
                    ui.same_line();
                    if ui.button("Stop") {
                        *preview = Preview::default();
                    }
                    ui.same_line();
                    ui.text_disabled("Silent preview  /  Pick up weapon to start live");
                    time = preview.time;
                } else if live {
                    ui.text_disabled("Live encounter  /  Timing locked");
                } else {
                    ui.text_disabled("Preview available before weapon pickup");
                }

                ui.text(format!(
                    "{time:05.2} / {:.2} s     Impact {:.2}     Full spread {:.2}     Wave {:.2}",
                    config.duration(),
                    config.giant_rise_duration,
                    config.extension(),
                    config.wave_time()
                ));
                let disabled = ui.begin_disabled(live);
                let (mut changed, seek) = self.timeline(ui, config, time, weapon_room);
                if let Some(preview) = player.as_mut().and_then(|p| p.preview.as_mut()) {
                    if let Some(t) = seek {
                        preview.time = t;
                        preview.playing = false;
                    }
                }
                ui.text_disabled(
                    "Drag ruler to seek or colored handles to retime. Wind and shake share a fade.",
                );
                ui.columns(2, "Timing", false);
                changed |= ui.slider("Rise (s)", 0.1, 60.0, &mut config.giant_rise_duration);
                changed |= ui.slider("Rise bias", -1.0, 1.0, &mut config.rise_bias);
                changed |= ui.slider(
                    "Start Y offset",
                    -500.0,
                    0.0,
                    &mut config.giant_start_offset_y,
                );
                changed |= ui.slider("Spread delay", 0.0, 30.0, &mut config.reach_delay);
                changed |= ui.slider("Spread (s)", 0.1, 60.0, &mut config.reach_duration);
                ui.next_column();
                let earliest = config.giant_rise_duration - config.extension();
                changed |= ui.slider("Wave offset", earliest, 30.0, &mut config.wave_offset);
                changed |= ui.slider("Vocal fade", 0.1, 30.0, &mut config.vocal_fade_duration);
                changed |= ui.slider("Wind fade", 0.1, 60.0, &mut config.wind_fade_duration);
                changed |= ui.slider("Peak wind", 0.0, 150.0, &mut config.peak_wind_speed);
                changed |= ui.slider("Shake ramp", 0.1, 60.0, &mut config.shake_ramp_duration);
                ui.columns(1, "Timing end", false);
                if ui.button("Sync wave to full spread") {
                    config.wave_offset = 0.0;
                    changed = true;
                }
                if changed {
                    self.status = "Unsaved changes".into();
                }
                ui.same_line();
                if ui.button("Save intro") {
                    self.status = match GameConfig::save_intro(path, config) {
                        Ok(()) => "Saved encounter intro".into(),
                        Err(e) => format!("Save failed: {e}"),
                    };
                }
                drop(disabled);
                ui.same_line();
                ui.text_wrapped(&self.status);
            });
        if visible.is_none() {
            self.drag = None;
            if let Some(preview) = player.and_then(|p| p.preview.as_mut()) {
                *preview = Preview::default();
            }
        }
    }

    fn timeline(
        &mut self,
        ui: &Ui,
        c: &mut IntroConfig,
        time: f32,
        can_seek: bool,
    ) -> (bool, Option<f32>) {
        let [left, top] = ui.cursor_screen_pos();
        let width = ui.content_region_avail()[0].max(220.0);
        let origin = left + 104.0;
        let span = self
            .drag
            .map_or((c.duration() * 1.15).ceil(), |(_, span)| span);
        let scale = (width - 116.0) / span;
        let x = |t: f32| origin + t * scale;
        let y = |row: usize| top + 12.0 + row as f32 * 26.0;
        let bottom = y(6) + 12.0;
        ui.invisible_button("##timeline", [width, bottom - top]);
        let [mx, my] = ui.io().mouse_pos;
        let draw = ui.get_window_draw_list();
        let color = ImColor32::from_rgb;
        let aqua = color(82, 209, 189);
        let gold = color(255, 186, 86);
        let blue = color(120, 176, 255);
        let pink = color(242, 139, 175);
        for i in 0..=5 {
            let t = span * i as f32 / 5.0;
            draw.add_line([x(t), y(1) - 12.0], [x(t), bottom], color(62, 71, 86))
                .build();
            draw.add_text([x(t) - 8.0, top], color(180, 191, 210), format!("{t:.1}"));
        }
        for (i, name) in ["Rise / hit", "Spread", "Wind", "Shake", "Vocals", "Wave"]
            .iter()
            .enumerate()
        {
            draw.add_text([left, y(i + 1) - 8.0], color(215, 224, 236), name);
        }
        let wave = c.wave_time();
        let reach_end = c.reach_start() + c.reach_duration;
        draw.add_rect(
            [x(c.reach_start()), y(2) - 7.0],
            [x(reach_end), y(2) + 7.0],
            aqua,
        )
        .filled(true)
        .build();
        draw.add_line(
            [x(c.extension()), y(2) - 10.0],
            [x(c.extension()), y(2) + 10.0],
            gold,
        )
        .thickness(2.0)
        .build();
        let mut prev = None;
        for i in 0..=160 {
            let t = c.duration() * i as f32 / 160.0;
            let s = c.evaluate(t);
            let points = [s.rise, s.wind_gain, s.shake_gain, s.vocal_gain];
            if let Some((last, values)) = prev {
                for ((row, tint), (a, b)) in [(1, aqua), (3, blue), (4, blue), (5, pink)]
                    .into_iter()
                    .zip(points.into_iter().zip(values))
                {
                    draw.add_line(
                        [x(last), y(row) + 8.0 - 16.0 * b],
                        [x(t), y(row) + 8.0 - 16.0 * a],
                        tint,
                    )
                    .thickness(2.0)
                    .build();
                }
            }
            prev = Some((t, points));
        }
        let handles = [
            (1, c.giant_rise_duration, gold),
            (2, c.reach_start(), aqua),
            (2, reach_end, aqua),
            (3, wave + c.wind_fade_duration, blue),
            (4, c.shake_ramp_duration.min(c.giant_rise_duration), blue),
            (5, wave + c.vocal_fade_duration, pink),
            (6, wave, gold),
        ];
        if ui.is_item_activated() && my < y(1) - 12.0 && can_seek {
            self.drag = Some((handles.len(), span));
        }
        for (i, (row, t, tint)) in handles.into_iter().enumerate() {
            let hover = (mx - x(t)).abs() < 9.0 && (my - y(row)).abs() < 11.0;
            draw.add_circle([x(t), y(row)], if hover { 7.0 } else { 5.0 }, tint)
                .filled(true)
                .build();
            if hover && ui.is_item_activated() {
                self.drag = Some((i, span));
            }
        }
        draw.add_line([x(time), top], [x(time), bottom], color(255, 250, 235))
            .thickness(1.5)
            .build();
        if !ui.is_item_active() {
            self.drag = None;
        }
        let Some((handle, _)) = self.drag else {
            return (false, None);
        };
        let t = ((mx - origin) / scale).clamp(0.0, span);
        match handle {
            0 => c.giant_rise_duration = t.clamp(0.1, 60.0),
            1 => c.reach_delay = (t - c.giant_rise_duration).clamp(0.0, 30.0),
            2 => c.reach_duration = (t - c.reach_start()).clamp(0.1, 60.0),
            3 => c.wind_fade_duration = (t - wave).clamp(0.1, 60.0),
            4 => c.shake_ramp_duration = t.clamp(0.1, 60.0),
            5 => c.vocal_fade_duration = (t - wave).clamp(0.1, 30.0),
            6 => c.wave_offset = (t.max(c.giant_rise_duration) - c.extension()).min(30.0),
            _ => return (false, Some(t.min(c.duration()))),
        }
        (true, None)
    }
}
