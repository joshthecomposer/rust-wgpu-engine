use std::borrow::Cow;

use glam::{Quat, Vec3};
use imgui::{Drag, Ui};

use crate::{
    config::{entity_config::UiEntityTypeHelper, world_data::EntityInstance},
    entity_manager::EntityManager,
    enums_types::SoundType,
    input::InputState,
    lights::Lights,
    physics::PhysicsState,
    sound::sound_manager::SoundManager,
    state_machines::enemy::EnemyAiMode,
};

pub struct EntityEditor {
    pub fog_before_motion: [Option<crate::config::game_config::FogConfig>; 2],
    pub fog_status: String,
    pub material_status: String,
    pub entity_type_index: usize,
    pub weapon_type_index: usize,
    pub faction_index: usize,
    pub hitbox_type_index: usize,
    pub create_mode: bool,
    pub include_weapon: bool,
    pub remove_entity_type_idx: usize,

    pub new_archetype: UiEntityTypeHelper,
    pub new_faction: String,
    pub base_speed: f32,
    pub new_entity_count: i32,
}

impl EntityEditor {
    fn draw_material_lighting(&mut self, ui: &Ui, lights: &mut Lights, config_path: &str) {
        if !ui.collapsing_header("Material lighting", imgui::TreeNodeFlags::DEFAULT_OPEN) {
            return;
        }
        ui.text_wrapped("All mapped models, day and night. Higher sharpness narrows highlights.");
        let material = &mut lights.material;
        let mut changed = ui.slider("Roughness", 0.0, 5.0, &mut material.roughness);
        changed |= ui.slider("Metallic", 0.0, 10.0, &mut material.metallic);
        changed |= ui.slider("Specular intensity", 0.0, 50.0, &mut material.specular);
        changed |= ui.slider("Specular sharpness", 1.0, 512.0, &mut material.sharpness);
        if ui.button("Reset material lighting") {
            *material = Default::default();
            changed = true;
        }
        if changed {
            self.material_status = "Unsaved material changes".into();
        }
        ui.same_line();
        if ui.button("Save material lighting") {
            self.material_status = match crate::config::game_config::GameConfig::save_material_lighting(
                config_path,
                *material,
            ) {
                Ok(()) => "Saved material lighting".into(),
                Err(err) => format!("Could not save material lighting. {err}"),
            };
        }
        if !self.material_status.is_empty() {
            ui.text_wrapped(&self.material_status);
        }
    }

    fn draw_fog(&mut self, ui: &Ui, lights: &mut Lights, config_path: &str) {
        if !ui.collapsing_header("Fog", imgui::TreeNodeFlags::DEFAULT_OPEN) {
            return;
        }
        let backup = &mut self.fog_before_motion[usize::from(lights.is_day())];
        let (name, fog) = if lights.is_day() {
            ("Day", &mut lights.day_fog)
        } else {
            ("Night", &mut lights.night_fog)
        };
        ui.text(format!("Editing {name} fog"));
        let mut changed = false;
        if ui.button("Strong motion") {
            backup.get_or_insert(*fog);
            fog.wind_enabled = true;
            fog.wind_direction = glam::vec2(1.0, 0.5);
            fog.wind_speed = 4.0;
            fog.drift_fraction = 1.0;
            fog.noise_scale = 0.18;
            fog.noise_strength = 1.0;
            fog.noise_contrast = 3.0;
            fog.detail_strength = 0.45;
            fog.turbulence = 0.7;
            fog.start_distance = 1.0;
            fog.mist_density = 0.08;
            fog.mist_height = 4.0;
            changed = true;
        }
        if let Some(original) = *backup {
            ui.same_line();
            if ui.button("Restore previous fog") {
                *fog = original;
                *backup = None;
                changed = true;
            }
        }
        changed |= ui.checkbox("Animate fog", &mut fog.wind_enabled);
        changed |= ui.slider("Wind speed", 0.0, 60.0, &mut fog.wind_speed);
        changed |= ui.slider("Fog wind fraction", 0.0, 1.0, &mut fog.drift_fraction);
        changed |= ui.slider("Wind X", -1.0, 1.0, &mut fog.wind_direction.x);
        changed |= ui.slider("Wind Z", -1.0, 1.0, &mut fog.wind_direction.y);
        changed |= ui.slider("Noise strength", 0.0, 1.0, &mut fog.noise_strength);
        changed |= ui.slider("Noise contrast", 0.1, 6.0, &mut fog.noise_contrast);
        changed |= ui.slider("Noise scale", 0.01, 0.5, &mut fog.noise_scale);
        changed |= ui.slider("Detail strength", 0.0, 1.0, &mut fog.detail_strength);
        changed |= ui.slider("Turbulence", 0.0, 1.0, &mut fog.turbulence);
        let speed = fog.fog_velocity().length();
        if speed == 0.0 {
            ui.text("Wind stopped");
        } else if fog.rolling_density <= 0.0
            && (fog.noise_strength <= 0.0 || (fog.density <= 0.0 && fog.mist_density <= 0.0))
        {
            ui.text_wrapped("Raise rolling bank density or enable noise on fog or mist.");
        } else {
            ui.text(format!(
                "Drift {speed:.2} m/s  |  {:.2} s per noise cell",
                1.0 / (speed * fog.noise_scale.max(0.001))
            ));
        }
        ui.separator();
        let mut color = fog.color.to_array();
        if ui.color_edit3("Fog color", &mut color) {
            fog.color = Vec3::from_array(color);
            changed = true;
        }
        changed |= ui.slider_config("Density", 0.0, 0.15)
            .display_format("%.4f")
            .build(&mut fog.density);
        changed |= ui.slider("Base height", -20.0, 30.0, &mut fog.base_height);
        changed |= ui.slider("Height falloff", 0.0, 1.0, &mut fog.height_falloff);
        changed |= ui.slider("Start distance", 0.0, 100.0, &mut fog.start_distance);
        changed |= ui.slider("Scattering strength", 0.0, 3.0, &mut fog.scattering_strength);
        changed |= ui.slider("Scattering power", 0.1, 100.0, &mut fog.scattering_power);
        changed |= ui.slider("Point light scattering", 0.0, 5.0, &mut fog.point_light_strength);
        changed |= ui.slider("Ambient fog shadows", 0.0, 1.0, &mut fog.ambient_shadow_strength);
        changed |= ui.slider("Light shaft strength", 0.0, 3.0, &mut fog.shaft_strength);
        changed |= ui.slider("Light shaft anisotropy", 0.0, 0.9, &mut fog.shaft_anisotropy);
        ui.separator();
        ui.text("Ground mist");
        changed |= ui.slider("Rolling bank density", 0.0, 0.2, &mut fog.rolling_density);
        changed |= ui.slider("Mist density", 0.0, 0.2, &mut fog.mist_density);
        changed |= ui.slider("Mist elevation", -20.0, 30.0, &mut fog.mist_elevation);
        changed |= ui.slider("Mist height", 0.1, 10.0, &mut fog.mist_height);
        if changed {
            self.fog_status = "Unsaved fog changes".into();
        }
        if ui.button("Save day and night fog") {
            self.fog_status = match crate::config::game_config::FogConfig::save_presets(
                config_path,
                lights.night_fog,
                lights.day_fog,
            ) {
                Ok(()) => "Saved both fog presets".into(),
                Err(err) => format!("Could not save fog settings. {err}"),
            };
        }
        if !self.fog_status.is_empty() {
            ui.text_wrapped(&self.fog_status);
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut Ui,
        em: &mut EntityManager,
        assets: &crate::world::WorldAssets,
        ps: &mut PhysicsState,
        lm: &mut Lights,
        ao: &mut crate::config::game_config::AmbientOcclusionConfig,
        config_path: &str,
        sm: &mut SoundManager,
        input: &mut InputState,
        size: &[f32; 2],
    ) {
        ui.window("Entity Editor")
            .size([500.0, size[1]], imgui::Condition::FirstUseEver)
            .position([0.0, 0.0], imgui::Condition::FirstUseEver)
            .collapsed(true, imgui::Condition::FirstUseEver)
            .build(|| {
                ui.text("Enemy AI");
                ui.same_line();
                ui.radio_button("Idle", &mut em.enemy_ai_mode, EnemyAiMode::Idle);
                ui.same_line();
                ui.radio_button("Chase only", &mut em.enemy_ai_mode, EnemyAiMode::ChaseOnly);
                ui.same_line();
                ui.radio_button("Full", &mut em.enemy_ai_mode, EnemyAiMode::Full);
                ui.separator();

                // Hoist the vars!
                let mut entity_types: Vec<String> =
                    em.entity_type_register.keys().map(|k| k.clone()).collect();

                entity_types.sort_unstable();

                let mut factions: Vec<String> = em.faction_register.iter().cloned().collect();

                factions.sort_unstable();

                let hb_types: Vec<&str> = vec![
                    "Cylinder",
                    "Pill",
                    "BoxDim",
                    "Sphere",
                    "Mesh",
                    "BoundingBox",
                ];

                let maybe_player_entry = em.factions.iter().find(|e| *e.value() == "Player");
                // ===================== Player =====================
                match maybe_player_entry {
                    Some(player) => {
                        let player_id = player.key();
                        let transform = em.transforms.get(player_id).unwrap();
                        let controller = em.player_controllers.get(player_id).unwrap();
                        let animator = em.animators.get(player_id).unwrap();

                        ui.separator();
                        ui.text("Player Data:");
                        ui.separator();
                        ui.text(format!(
                            "Position: x: {} y: {} z: {}",
                            transform.position.x, transform.position.y, transform.position.z
                        ));
                        //ui.text(format!("Player State: {}", controller.state));
                        //ui.text(format!("Attack State: {}", controller.attack_state));
                        ui.text(format!("Current Animation: {}", animator.current_animation));
                    }
                    None => (),
                }

                // ===================== Lights =====================
                ui.separator();
                ui.text("Controls for Various Lights");
                ui.separator();

                ui.text("Lighting");
                ui.same_line();
                if ui.radio_button_bool("Night", !lm.is_day()) {
                    lm.set_daylight(false);
                }
                ui.same_line();
                if ui.radio_button_bool("Day", lm.is_day()) {
                    lm.set_daylight(true);
                }

                let toggled = ui.checkbox("Ambient occlusion", &mut ao.enabled);
                if toggled && ao.enabled && ao.strength <= 0.0 {
                    ao.strength = 1.0;
                }
                if ui.slider("AO intensity", 0.0, 4.0, &mut ao.strength) {
                    ao.enabled = ao.strength > 0.0;
                }
                ui.separator();

                self.draw_material_lighting(ui, lm, config_path);
                self.draw_fog(ui, lm, config_path);
                ui.separator();
                ui.slider("Dir Light X", -1.0, 1.0, &mut lm.dir_light.direction.x);
                ui.slider("Dir Light Y", -1.0, 1.0, &mut lm.dir_light.direction.y);
                ui.slider("Dir Light Z", -1.0, 1.0, &mut lm.dir_light.direction.z);
                ui.slider("Shadow caster padding", 0.0, 100.0, &mut lm.dir_light.distance);
                ui.slider("Shadow distance", 40.0, 200.0, &mut lm.shadow_distance);

                ui.checkbox("Point light shadows", &mut lm.point_shadows);
                if ui.is_item_hovered() {
                    ui.tooltip_text("The two nearest point lights cast shadows on surfaces and in fog.");
                }
                if Drag::new("Bias Scalar")
                    .speed(0.0001)
                    .display_format("%.6f")
                    .build(ui, &mut lm.bias_scalar)
                {}

                lm.dir_light.view_pos = lm.dir_light.direction * lm.dir_light.distance;
                lm.update_uniforms();

                // ===================== Sound =====================
                ui.separator();
                ui.text("Controls Fmod Sounds");
                ui.separator();

                if ui.button("Pause") {
                    sm.stop_sound(&SoundType::Music);
                }

                if ui.button("Play") {
                    sm.play_sound_2d(SoundType::Music);
                }

                if ui.slider("Volume", 0.0, 1.0, &mut sm.master_volume) {
                    sm.set_master_volume(&SoundType::Music);
                }

                // ===================== Entity Editing =====================
                ui.separator();
                ui.text("Entity Editing");
                ui.separator();

                if ui.button("Save Entity State") {
                    em.serialize_entity_data("config/world_data.json");
                }

                for i in em.selected.iter() {
                    if let Some(trans) = em.transforms.get_mut(*i) {
                        ui.text(format!(
                            "Entity: {}, Type: {}",
                            i,
                            em.entity_types.get(*i).unwrap()
                        ));

                        let mut position = [trans.position.x, trans.position.y, trans.position.z];
                        let mut rotation = [
                            trans.rotation.x,
                            trans.rotation.y,
                            trans.rotation.z,
                            trans.rotation.w,
                        ];

                        // position
                        if Drag::new("Position")
                            .speed(0.1)
                            .build_array(ui, &mut position)
                        {};
                        trans.position = Vec3::from(position);

                        // rotation
                        if Drag::new("Rotation")
                            .speed(0.01)
                            .build_array(ui, &mut rotation)
                        {};
                        trans.rotation = Quat::from_slice(&rotation);
                    }
                }

                // ===================== Creating a Faction =====================

                {
                    ui.separator();
                    ui.text("Create A New Faction");
                    ui.separator();

                    ui.input_text("New Faction Name", &mut self.new_faction)
                        .build();

                    if ui.button("Save Faction") {
                        em.register_new_faction(&self.new_faction);
                        em.serialize_faction_register();
                        factions.push(self.new_faction.to_string());
                    }
                }

                // ===================== Placing Entities =====================
                ui.separator();
                ui.text("Placing Entities");
                ui.separator();

                ui.combo(
                    "Entity Types",
                    &mut self.entity_type_index,
                    &entity_types,
                    |s| Cow::Borrowed(&s),
                );

                ui.combo("Factions", &mut self.faction_index, &factions, |s| {
                    Cow::Borrowed(&s)
                });

                let selected_type = &entity_types[self.entity_type_index];
                let selected_faction = &factions[self.faction_index];
                let weapon_types: Vec<_> = entity_types
                    .iter()
                    .filter(|name| {
                        em.weapon_anim_map.weapon_types.contains_key(*name)
                            && em.weapon_pools_config.weapon_types.contains_key(*name)
                    })
                    .collect();
                let is_weapon = weapon_types.contains(&selected_type);
                if is_weapon {
                    ui.text("Places a pickup (Item) above the selected ground point.");
                } else if selected_faction == "Item" {
                    ui.text("Select a weapon in Entity Types to place a pickup.");
                } else {
                    ui.combo("Weapon", &mut self.weapon_type_index, &weapon_types, |s| {
                        Cow::Borrowed(s.as_str())
                    });
                    ui.checkbox("Include Weapon", &mut self.include_weapon);
                }

                ui.input_float("Base Speed", &mut self.base_speed).build();

                let speed = if self.base_speed <= 0.0 {
                    None
                } else {
                    Some(self.base_speed)
                };

                if self.create_mode {
                    for _ in 0..self.new_entity_count {
                        if is_weapon {
                            let mut instance = EntityInstance::new(
                                selected_type.clone(),
                                input.ray_pos + Vec3::Y * 0.6,
                                Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                            );
                            instance.faction = Some("Item".into());
                            em.create_weapon(&instance, ps, assets);
                            self.create_mode = false;
                            continue;
                        }
                        if selected_faction == "Item" {
                            self.create_mode = false;
                            break;
                        }
                        if selected_faction == "None" {
                            let instance = EntityInstance {
                                entity_type: selected_type.to_string(),
                                faction: None,
                                position: input.ray_pos,
                                rotation: Quat::IDENTITY,
                                weapons: None,
                                base_speed: speed,
                                jump_height: Some(1.0),
                                health: Some(100.0),
                                max_health: Some(100.0),
                                mana: Some(100.0),
                                max_mana: Some(100.0),
                                level: Some(1),
                                name: None,
                                cleanup_timer: None,
                                pickup_range: None,
                            };
                            em.create_meshless_entity(&instance);
                            self.create_mode = false;

                            continue;
                        }

                        let weapons = if self.include_weapon {
                            Some(vec![EntityInstance {
                                entity_type: weapon_types[self.weapon_type_index].clone(),
                                faction: Some("Item".to_string()),
                                position: Vec3::splat(0.0),
                                rotation: Quat::IDENTITY,
                                base_speed: None,
                                jump_height: None,
                                health: None,
                                max_health: None,
                                mana: None,
                                max_mana: None,
                                level: None,
                                name: None,
                                weapons: None,
                                cleanup_timer: None,
                                pickup_range: None,
                            }])
                        } else {
                            None
                        };

                        let instance = EntityInstance {
                            entity_type: selected_type.to_string(),
                            faction: Some(selected_faction.to_string()),
                            position: input.ray_pos,
                            rotation: Quat::IDENTITY,
                            weapons,
                            base_speed: speed,
                            jump_height: Some(1.0),
                            health: Some(100.0),
                            max_health: Some(100.0),
                            mana: Some(100.0),
                            max_mana: Some(100.0),
                            level: Some(1),
                            name: None,
                            cleanup_timer: None,
                            pickup_range: None,
                        };

                        let parent_id = em.create_mesh_entity(&instance, ps, assets);
                        em.populate_inventory(parent_id, &instance, ps, assets);
                        self.create_mode = false;
                    }
                }

                ui.input_int("How many to spawn?", &mut self.new_entity_count)
                    .build();

                if ui.checkbox("Create Mode", &mut self.create_mode) {
                    println!("Clicked Create Mode");
                }

                // ===================== Create A New Entity Type =====================
                ui.separator();
                ui.text("Create a new Entity Type");
                ui.separator();

                ui.input_text("Entity Type", &mut self.new_archetype.entity_type)
                    .build();

                if Drag::new("Rot Correction")
                    .speed(0.1)
                    .build_array(ui, &mut self.new_archetype.rot_correction)
                {};

                if Drag::new("Scale Correction")
                    .speed(0.1)
                    .build_array(ui, &mut self.new_archetype.scale_correction)
                {};

                ui.input_text("Model Data Path", &mut self.new_archetype.mesh_path)
                    .build();

                ui.input_text("Texture Path", &mut self.new_archetype.texture_path)
                    .build();

                ui.input_float("Aggro Range", &mut self.new_archetype.aggro_range)
                    .build();

                ui.input_float("Total Mass", &mut self.new_archetype.total_mass)
                    .build();

                ui.combo(
                    "Hitbox Types",
                    &mut self.hitbox_type_index,
                    &hb_types,
                    |s| Cow::Borrowed(*s),
                );

                match hb_types[self.hitbox_type_index] {
                    "Cylinder" | "Pill" => {
                        self.new_archetype.hx = 0.0;
                        self.new_archetype.hy = 0.0;
                        self.new_archetype.hz = 0.0;

                        ui.input_float("HB Radius", &mut self.new_archetype.r)
                            .build();

                        ui.input_float("HB Height", &mut self.new_archetype.h)
                            .build();
                    }
                    "BoxDim" => {
                        self.new_archetype.r = 0.0;
                        self.new_archetype.h = 0.0;

                        ui.input_float("Half X", &mut self.new_archetype.hx).build();

                        ui.input_float("Half Y", &mut self.new_archetype.hy).build();

                        ui.input_float("Half Z", &mut self.new_archetype.hz).build();
                    }
                    "Sphere" => {
                        self.new_archetype.h = 0.0;
                        self.new_archetype.hx = 0.0;
                        self.new_archetype.hy = 0.0;
                        self.new_archetype.hz = 0.0;

                        ui.input_float("HB Radius", &mut self.new_archetype.r)
                            .build();
                    }
                    "Mesh" | "BoundingBox" => {
                        self.new_archetype.r = 0.0;
                        self.new_archetype.h = 0.0;
                        self.new_archetype.hx = 0.0;
                        self.new_archetype.hy = 0.0;
                        self.new_archetype.hz = 0.0;
                    }
                    _ => {}
                }

                self.new_archetype.hitbox = hb_types[self.hitbox_type_index].to_string();

                if ui.button("Save New Entity Type") {
                    em.register_new_entity_type(&self.new_archetype);
                }

                ui.separator();
                ui.text("Remove an Entity Type Permanently");
                ui.separator();

                ui.combo(
                    "Delete a type",
                    &mut self.remove_entity_type_idx,
                    &entity_types,
                    |s| Cow::Borrowed(&s),
                );

                if ui.button("Delete") {
                    em.remove_entity_type_definition(&entity_types[self.remove_entity_type_idx]);
                    entity_types.remove(self.remove_entity_type_idx);
                }

                ui.separator();
                ui.text("Remove Instances of Entities");
                ui.separator();

                if ui.button("Destroy All Enemies") {
                    let ids = em.get_ids_for_faction("Enemy");
                    for id in ids {
                        em.entity_trashcan.push(id);
                    }
                }

                if ui.button("Destroy All Orphaned Weapons") {
                    let ids = em.get_all_orphaned_weapon_ids();
                    for id in ids {
                        em.entity_trashcan.push(id);
                    }
                }
            });
    }
}
