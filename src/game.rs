#[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
use std::path::Path;
use std::ops::ControlFlow;
use std::sync::Arc;

use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

use crate::animation::animation_system;
use crate::camera::CameraUniform;
use crate::command_buffer::CommandBuffer;
use crate::config::game_config::GameConfig;
use crate::config::sound_config::SoundConfig;
use crate::config::Config;
use crate::enums_types::{CameraState, CursorMode, SoundType};
use crate::input::{self, InputState};
use crate::lights::DirLightUniform;
use crate::physics::PhysicsState;
use crate::platform::Platform;
use crate::sound::sound_manager::SoundManager;
use crate::state_machines::state_machine_system;
use crate::time::Time;
use crate::ui::game_new::parser::load_view;
use crate::ui::game_new::views::game_hud::{GameHudView, PlayerHudData};
use crate::ui::game_new::views::pause_menu_view::{PauseMenuUpdateContext, PauseMenuView};
use crate::ui::game_new::{FontSystem, UiContext, UiRenderer, UiTree};
#[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
use crate::ui::imgui::imgui_manager::ImguiManager;
use crate::ui::message_queue::{MessageQueue, UiMessage};
use crate::wgpu_backend::render_context::RenderContext;
//use crate::ui::portrait_renderer::PortraitRenderer;
use crate::wgpu_backend::renderer::Renderer;
use crate::world::{World, WorldAssets};
use crate::{
    damage_resolution_system, damage_volume_spawn_system, items, movement_system, physics,
    status_effect_system,
};
use crate::{projectile_system, toast};

const UI_ENABLED: bool = true;

#[derive(Clone, Copy, PartialEq, Eq)]
enum GamePhase {
    Title,
    WeaponRoom,
    Playing,
}

pub struct Game {
    time: Time, // delta time, alpha time, elapsed time
    pub platform: Platform,
    physics: PhysicsState,
    assets: WorldAssets,
    pub world: World, // ECS, terrain, particles, sim
    renderer: Renderer,
    sound: SoundManager,
    pub input: InputState,
    phase: GamePhase,
    intro: Option<crate::encounter_intro::EncounterIntro>,
    paused: bool,
    cursor_mode: CursorMode,
    message_queue: MessageQueue,
    pause_menu: PauseMenuView,
    game_hud: GameHudView,
    //portrait_renderer: PortraitRenderer,
    //gallery_ui: Option<UiTree>,
    custom_ui_renderer: UiRenderer,
    font_system: FontSystem,
    title_menu: UiTree,
    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
    imgui_manager: Option<ImguiManager>,
    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
    transform_gizmo: Option<crate::transform_gizmo::TransformGizmo>,
    config: GameConfig,
    config_path: String,
    sound_config: SoundConfig,
    sound_config_path: String,
    command_buffer: CommandBuffer,
}

impl Game {
    pub async fn new(platform: Platform, config: GameConfig) -> Self {
        let start_seconds = 0.0;
        let time = Time::new(60.0, start_seconds);

        let mut physics = PhysicsState::new();

        // Native runtime creates the winit `Window` first, then passes it via `platform.window`.
        let window = Arc::clone(
            platform
                .window
                .as_ref()
                .expect("missing window in Platform"),
        );
        let mut renderer =
            Renderer::new(window, CameraUniform::new(), DirLightUniform::new()).await;
        renderer.render_gizmos = config.render_gizmos;
        renderer.bloom_config = config.bloom;
        renderer.ao_config = config.ambient_occlusion;

        let rdr_ctx = RenderContext {
            device: &renderer.device,
            queue: &renderer.queue,
            layout: &renderer.shared_layouts.material,
        };

        let assets = WorldAssets::load(&rdr_ctx);
        let world = World::new(&assets, &mut physics, &config);

        let sound_config = SoundConfig::load_or_create_default("config/sound_config.json");

        let sound = SoundManager::new(&sound_config);

        #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
        let imgui_manager =
            match UI_ENABLED && config.debug_mode && !config.webgl_compatibility_mode {
                true => Some(ImguiManager::new(
                    &renderer.device,
                    &renderer.queue,
                    renderer.surface_view_format,
                )),
                false => None,
            };

        #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
        let transform_gizmo = imgui_manager.as_ref().map(|_| {
            crate::transform_gizmo::TransformGizmo::new(
                &renderer.device,
                renderer.surface_view_format,
            )
        });

        // Custom RON UI.
        // TODO: portrait renderer aren't ported yyet
        let mut custom_ui_renderer = UiRenderer::new(
            &renderer.device,
            &renderer.queue,
            renderer.surface_view_format,
        );
        custom_ui_renderer.set_screen_size(platform.fb_width as f32, platform.fb_height as f32);

        let mut font_system = FontSystem::new();

        let mut title_menu = load_view("resources/ui/title_menu.ron").expect("load title menu");
        // Browser tabs are closed by the user, outside the game.
        #[cfg(target_arch = "wasm32")]
        if let Some(menu) = title_menu.find_widget_mut("title_menu").and_then(|widget| {
            widget.as_any_mut().downcast_mut::<crate::ui::game_new::widgets::Column>()
        }) {
            menu.children.retain(|child| !matches!(child.id(), Some("close_gap" | "btn_close_game")));
        }
        title_menu.set_screen_size(platform.fb_width as f32, platform.fb_height as f32);

        let mut pause_menu = PauseMenuView::new(&mut font_system);
        pause_menu.set_screen_size(platform.fb_width as f32, platform.fb_height as f32);

        let mut game_hud = GameHudView::new(&mut font_system);
        game_hud.set_screen_size(platform.fb_width as f32, platform.fb_height as f32);

        //let portrait_renderer = PortraitRenderer::new();

        //let gallery_ui = if UI_ENABLED {
        //    let mut gallery_ui = load_view_or_fallback("resources/ui/gallery_view.ron");
        //    gallery_ui.set_screen_size(platform.fb_width as f32, platform.fb_height as f32);
        //    Some(gallery_ui)
        //} else {
        //    None
        //};

        Self {
            platform,
            time,
            physics,
            assets,
            world,
            renderer,
            sound,
            input: InputState::new(),
            phase: GamePhase::Title,
            intro: None,
            paused: false,
            cursor_mode: CursorMode::Hidden,
            message_queue: MessageQueue::new(),
            pause_menu,
            game_hud,
            //portrait_renderer,
            //gallery_ui,
            custom_ui_renderer,
            font_system,
            title_menu,
            #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
            imgui_manager,
            #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
            transform_gizmo,
            config,
            config_path: "config/game_config.json".to_string(),
            sound_config,
            sound_config_path: "config/sound_config.json".to_string(),
            command_buffer: CommandBuffer::default(),
        }
    }
    fn show_in_game_hud(&self) -> bool {
        UI_ENABLED
            && !self.paused
            && self.world.camera.move_state != CameraState::Gallery
            && self.world.ecs.get_player_id().is_some()
    }

    /// Portrait FBO refresh (throttled), then GPU HUD (vitals + ability bar).
    fn render_in_game_overlay(&mut self) {
        //if !self.show_in_game_hud() {
        //    return;
        //}

        //if let Some(pid) = self.world.ecs.get_player_id() {
        //    if self
        //        .portrait_renderer
        //        .should_update(self.time.elapsed as f64)
        //    {
        //        let has_anim = self.world.ecs.animators.get(pid).is_some();
        //        let shader_ty = if has_anim {
        //            ShaderType::AnimatedModel
        //        } else {
        //            ShaderType::StaticModel
        //        };
        //        if let Some(shader) = self.renderer.shaders.get_mut(&shader_ty) {
        //            self.portrait_renderer.render_portrait(
        //                &self.world.ecs,
        //                pid,
        //                shader,
        //                &self.world.lights,
        //                &self.renderer.defaults,
        //                self.renderer.cubemap_texture,
        //                self.time.elapsed as f64,
        //            );
        //        }
        //    }
        //}

        //self.custom_ui_renderer.begin();
        //self.game_hud.tree.render(&mut self.custom_ui_renderer);
        //self.custom_ui_renderer.end(&mut self.font_system);
    }

    //pub fn cursor_unlocked(&self) -> bool {
    //    self.cursor_mode == CursorMode::Normal
    //}

    fn check_settings_require_restart(&self, old_config: &GameConfig) -> bool {
        let msaa_changed = old_config.msaa_level != self.config.msaa_level;
        let debug_mode_changed = old_config.debug_mode != self.config.debug_mode;
        let compatibility_mode_changed =
            old_config.webgl_compatibility_mode != self.config.webgl_compatibility_mode;

        // log individual changes for debugging
        if msaa_changed {
            println!(
                "[DEBUG] MSAA changed: {} -> {}",
                old_config.msaa_level, self.config.msaa_level
            );
        }
        if debug_mode_changed {
            println!(
                "[DEBUG] Debug mode changed: {} -> {}",
                old_config.debug_mode, self.config.debug_mode
            );
        }
        if compatibility_mode_changed {
            println!(
                "[DEBUG] WebGL compatibility mode changed: {} -> {}",
                old_config.webgl_compatibility_mode, self.config.webgl_compatibility_mode
            );
        }

        msaa_changed || debug_mode_changed || compatibility_mode_changed
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        self.platform.fb_width = width;
        self.platform.fb_height = height;
        self.renderer.resize(width, height);
        self.custom_ui_renderer
            .set_screen_size(width as f32, height as f32);
        self.title_menu.set_screen_size(width as f32, height as f32);
        self.pause_menu.set_screen_size(width as f32, height as f32);
        self.game_hud.set_screen_size(width as f32, height as f32);
    }

    pub fn tick(&mut self, now_seconds: f32) -> ControlFlow<()> {
        self.time.begin_frame(now_seconds);

        // Web: winit doesn't deliver reliable `Resized` events for a CSS-sized
        // canvas, so poll its size here and resize (surface + camera aspect + UI)
        // when it changes.
        #[cfg(target_arch = "wasm32")]
        if let Some(window) = self.platform.window.clone() {
            let (cw, ch) = crate::platform::web_canvas_physical_size(&window);
            if cw != self.platform.fb_width || ch != self.platform.fb_height {
                self.resize(cw, ch);
            }
        }

        if self.phase == GamePhase::Title {
            self.platform.set_winit_cursor_mode(CursorMode::Normal);
            self.time.accumulator = 0.0;
            self.time.end_frame();
            self.title_menu.layout(&mut self.font_system);
            let mut ctx = UiContext {
                input: &self.input,
                messages: &mut self.message_queue,
            };
            self.title_menu.update(&mut ctx);
            let mut clicked = |id: &str| {
                ctx.is_click_start()
                    && self.title_menu.find_widget_mut(id)
                        .is_some_and(|button| button.rect().contains(ctx.mouse_pos()))
            };
            if clicked("btn_close_game") {
                return ControlFlow::Break(());
            }
            let play = clicked("btn_play");
            self.render();
            self.input.update_ui();
            if play {
                self.input = InputState::new();
                self.enter_world();
            }
            return ControlFlow::Continue(());
        }

        // Mouse lock / cursor mode
        let hardware_mode = if self.paused || self.world.camera.move_state == CameraState::Locked {
            CursorMode::Normal
        } else {
            self.cursor_mode
        };

        self.platform.set_winit_cursor_mode(hardware_mode);

        let mut stepped = false;

        while self.time.should_step() {
            stepped = true;
            self.time.begin_fixed_step();

            {
                for curr in self.world.ecs.transforms.iter() {
                    self.world
                        .ecs
                        .prev_transforms
                        .insert(curr.key(), curr.value().clone());
                }

                for curr in self.world.ecs.collider_transforms.iter() {
                    self.world
                        .ecs
                        .prev_collider_transforms
                        .insert(curr.key(), curr.value().clone());
                }
            }

            {
                let cam = &mut self.world.camera;
                cam.prev_pos = cam.position;
                cam.prev_forward = cam.forward;
                cam.prev_up = cam.up;
                cam.prev_target = cam.target;
            }

            let cam_basis = self.world.camera.basis_for_sim();

            if !self.paused {
                physics::grounding_solver(&mut self.world.ecs, &self.physics, &self.config.physics);

                match self.world.camera.move_state {
                    CameraState::Third | CameraState::Locked => {
                        state_machine_system::update(
                            &mut self.world.ecs,
                            &self.assets,
                            &mut self.input,
                            &mut self.command_buffer,
                            self.time.fixed_dt,
                        );
                    }
                    _ => (),
                }

                crate::ragdoll::activate(
                    &mut self.world.ecs,
                    &self.assets,
                    &mut self.physics,
                    &mut self.command_buffer,
                    self.config.physics.corpse_lifetime_seconds,
                );
                if let Some(intro) = &mut self.intro {
                    let live = self.phase == GamePhase::Playing;
                    let was_ready = intro.wave_ready();
                    if live || intro.preview.is_some() {
                        if live || self.world.camera.move_state != CameraState::Locked {
                            intro.preview = None;
                        }
                        intro.update(
                            &mut self.world,
                            &mut self.physics,
                            &self.config.encounter_intro,
                            self.time.fixed_dt,
                            live,
                        );
                    }
                    if live && !was_ready && intro.wave_ready() {
                        // The hand gesture replaces only the first wave's countdown.
                        let waves = &mut self.world.spawn_manager;
                        waves.next_round_accumulator = waves.next_round_ttl;
                    }
                }
                self.world.spawn_manager.update(
                    &mut self.world.ecs,
                    &self.assets,
                    &mut self.physics,
                    &mut self.command_buffer,
                    self.time.fixed_dt,
                    self.phase == GamePhase::Playing
                        && self.intro.as_ref().is_none_or(|intro| intro.wave_ready())
                        && self.config.spawn_system_enabled,
                );

                items::update(&mut self.world.ecs, &mut self.physics);

                // Third-person pitch describes the camera's height above its target.
                let aim_pitch = if self.world.camera.move_state == CameraState::Third {
                    -(self.world.camera.pitch as f32).to_radians()
                } else {
                    0.0
                };
                animation_system::update(
                    &mut self.world.ecs,
                    &self.assets,
                    &mut self.command_buffer,
                    aim_pitch,
                    self.time.fixed_dt,
                );

                if let Some(intro) = &self.intro {
                    intro.pose_giant(&mut self.world.ecs, &self.assets);
                }

                crate::state_machines::enemy::crawler::update(
                    &mut self.world.ecs,
                    &self.assets,
                    &mut self.physics,
                    &mut self.command_buffer,
                    self.time.fixed_dt,
                );

                projectile_system::update(
                    &mut self.world.ecs,
                    &self.assets,
                    &mut self.command_buffer,
                    &mut self.physics,
                    self.time.fixed_dt,
                );

                damage_volume_spawn_system::update(&mut self.world.ecs, &mut self.physics);

                physics::push_damage_volume_kinematics(&mut self.world.ecs, &mut self.physics);

                crate::grass::update_clippings(
                    &mut self.world.ecs,
                    &self.physics,
                    &self.assets,
                    self.time.fixed_dt,
                );
                damage_resolution_system::update(
                    &mut self.world.ecs,
                    self.time.fixed_dt,
                    &mut self.physics,
                    &mut self.command_buffer,
                );

                status_effect_system::update(
                    &mut self.world.ecs,
                    self.time.fixed_dt,
                    &mut self.command_buffer,
                );

                self.world.ecs.update(
                    &mut self.sound,
                    &mut self.physics,
                    &mut self.input,
                    self.time.fixed_dt,
                    &mut self.command_buffer,
                );

                physics::push_static_kinematics(&self.world.ecs, &mut self.physics);

                match self.world.camera.move_state {
                    CameraState::Third | CameraState::Locked => {
                        movement_system::update(
                            &mut self.world.ecs,
                            &cam_basis,
                            &mut self.command_buffer,
                            &mut self.physics,
                            self.time.fixed_dt,
                        );
                    }
                    _ => {}
                }

                self.physics.evaluate_commands(
                    &mut self.world.ecs,
                    &mut self.command_buffer,
                    &self.config.physics,
                );

                crate::ragdoll::apply_joint_resistance(&self.world.ecs, &mut self.physics);
                self.physics.step(&self.config.physics);

                physics::sync_transforms_from_physics(&mut self.world.ecs, &self.physics);
                crate::grass::cut_projectiles(&mut self.world.ecs, &self.physics);
                physics::sync_collider_transforms_with_physics(
                    &mut self.world.ecs,
                    &mut self.physics,
                );
                crate::ragdoll::update(
                    &mut self.world.ecs,
                    &self.physics,
                    &mut self.command_buffer,
                    self.time.fixed_dt,
                );
                crate::animation::foot_ik::update(
                    &mut self.world.ecs,
                    &self.assets,
                    &self.physics,
                    self.time.fixed_dt,
                );
                physics::push_weapon_kinematics_from_bones(&mut self.world.ecs, &mut self.physics);
                self.world.particles.update_weapon_effects(
                    &mut self.command_buffer,
                    &self.world.ecs,
                    &self.physics,
                    self.time.fixed_dt,
                );
            }

            self.time.end_fixed_step();
        }

        self.time.end_frame();

        self.update();
        self.render();

        if stepped {
            self.input.update();
        }

        self.input.update_ui();
        ControlFlow::Continue(())
    }

    pub fn is_playing(&self) -> bool {
        self.phase != GamePhase::Title && !self.paused
    }

    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
    fn editor_active(&self) -> bool {
        self.is_playing() && self.world.camera.move_state == CameraState::Locked
    }

    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
    fn editor_size(&self) -> glam::Vec2 {
        glam::vec2(
            self.platform.fb_width as f32,
            self.platform.fb_height as f32,
        )
    }

    pub fn handle_window_event(&mut self, event: &WindowEvent) {
        #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
        if UI_ENABLED && self.phase != GamePhase::Title {
            if let Some(imgui_manager) = &mut self.imgui_manager {
                imgui_manager.handle_imgui_event(event);
            }
        }
        #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
        if !self.editor_active() || matches!(event, WindowEvent::Focused(false)) {
            if let Some(gizmo) = &mut self.transform_gizmo {
                gizmo.release();
            }
        }
        match event {
            WindowEvent::DroppedFile(path) =>
            {
                #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
                if let Some(imgui_manager) = &mut self.imgui_manager {
                    let path = Path::new(path);
                    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                        match ext {
                            "txt" => {
                                imgui_manager.entity_editor.new_archetype.mesh_path =
                                    path.to_string_lossy().into_owned();
                            }
                            "png" | "jpg" | "jpeg" => {
                                imgui_manager.entity_editor.new_archetype.texture_path =
                                    path.to_string_lossy().into_owned();
                                imgui_manager.particle_editor.staged_texture =
                                    path.to_string_lossy().into_owned();
                                imgui_manager.ability_editor.staged_icon =
                                    path.to_string_lossy().into_owned();
                            }
                            _ => {}
                        }
                    }
                }
            }
            WindowEvent::CloseRequested => {}

            WindowEvent::MouseWheel { delta, .. } => {
                // Capture scroll wheel delta for UI
                use winit::event::MouseScrollDelta;
                let scroll = match delta {
                    MouseScrollDelta::LineDelta(x, y) => glam::vec2(*x, *y),
                    MouseScrollDelta::PixelDelta(pos) => glam::vec2(pos.x as f32, pos.y as f32),
                };
                self.input.scroll_delta = scroll;
            }

            WindowEvent::CursorMoved { position, .. } => {
                if self.is_playing() {
                    self.world.camera.process_mouse_input_movement(*position);
                }
                self.input.mouse_pos_current = glam::vec2(position.x as f32, position.y as f32);
                #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
                if let Some(gizmo) = &mut self.transform_gizmo {
                    gizmo.move_cursor(&mut self.world.ecs, self.input.mouse_pos_current);
                }
            }

            WindowEvent::MouseInput { state, button, .. } if !self.is_playing() => {
                self.input.set_mouse_button(*button, *state);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
                let mouse_captured_by_imgui = self
                    .imgui_manager
                    .as_ref()
                    .is_some_and(|imgui_manager| imgui_manager.imgui.io().want_capture_mouse);
                #[cfg(not(all(feature = "editor_ui", not(target_arch = "wasm32"))))]
                let mouse_captured_by_imgui = false;

                // Always clear held buttons, even when the cursor crossed a UI
                // window or the camera changed modes during the press.
                if *state == ElementState::Released {
                    self.input.set_mouse_button(*button, *state);
                    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
                    if *button == winit::event::MouseButton::Left {
                        if let Some(gizmo) = &mut self.transform_gizmo {
                            gizmo.release();
                        }
                    }
                    return;
                }
                if mouse_captured_by_imgui {
                    return;
                }

                if *button == winit::event::MouseButton::Left {
                    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
                    if self.editor_active() {
                        let size = self.editor_size();
                        if let Some(gizmo) = &mut self.transform_gizmo {
                            // The viewport owns this press even if it hits empty space.
                            // Never publish it to the player's combat input.
                            if !gizmo.begin(
                                &self.world.ecs,
                                &self.world.camera,
                                size,
                                self.input.mouse_pos_current,
                            ) {
                                input::select_at_cursor(
                                    size,
                                    &self.world.camera,
                                    &mut self.world.ecs,
                                    &mut self.input,
                                    &mut self.physics,
                                );
                            }
                            return;
                        }
                    }
                    self.world
                        .ecs
                        .empty_selected_and_reset_bodies(&mut self.physics);
                }
                self.input.set_mouse_button(*button, *state);
            }

            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key,
                        state,
                        repeat,
                        ..
                    },
                ..
            } => {
                if self.phase == GamePhase::Title {
                    return;
                }
                if let PhysicalKey::Code(code) = physical_key {
                    let keycode: KeyCode = *code;

                    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
                    let keyboard_captured_by_imgui =
                        self.imgui_manager.as_ref().is_some_and(|imgui_manager| {
                            imgui_manager.imgui.io().want_capture_keyboard
                        });
                    #[cfg(not(all(feature = "editor_ui", not(target_arch = "wasm32"))))]
                    let keyboard_captured_by_imgui = false;

                    if !keyboard_captured_by_imgui {
                        input::handle_keyboard_input(keycode, *state, &mut self.input);

                        if keycode == KeyCode::Escape && *state == ElementState::Pressed {
                            self.paused = !self.paused;
                        }

                        // Camera cycling is desktop-only.
                        #[cfg(not(target_arch = "wasm32"))]
                        if keycode == KeyCode::KeyF && *state == ElementState::Pressed {
                            let maybe_player_id = self
                                .world
                                .ecs
                                .factions
                                .iter()
                                .find(|e| *e.value() == "Player");

                            self.world.camera.move_state = match self.world.camera.move_state {
                                CameraState::Free => {
                                    if maybe_player_id.is_none() {
                                        CameraState::Locked
                                    } else {
                                        CameraState::Third
                                    }
                                }
                                CameraState::Third => CameraState::Locked,
                                CameraState::Locked => CameraState::Gallery,
                                CameraState::Gallery => CameraState::Free,
                            };
                        }

                        if keycode == KeyCode::KeyG
                            && *state == ElementState::Pressed
                            && !*repeat
                            && self.is_playing()
                            && self.world.ecs.try_pickup_weapon(&mut self.physics)
                        {
                            self.phase = GamePhase::Playing;
                        }
                    }

                    // Tab toggles cursor unlock (for hovering over abilities)
                    if keycode == KeyCode::Tab && *state == ElementState::Pressed {
                        self.cursor_mode = match self.cursor_mode {
                            CursorMode::Normal => CursorMode::Hidden,
                            _ => CursorMode::Normal,
                        };
                    }
                }
            }

            _ => {}
        }
    }

    fn enter_world(&mut self) {
        // Editor saves can also contain an already-equipped player.
        self.phase = if self.world.ecs.player_main_hand_weapon().is_some() {
            GamePhase::Playing
        } else {
            self.intro = Some(crate::encounter_intro::EncounterIntro::prepare(
                &mut self.world,
                &mut self.physics,
                &self.config.encounter_intro,
            ));
            GamePhase::WeaponRoom
        };
    }

    fn reset_world(&mut self) {
        let mut physics = PhysicsState::new();
        let mut world = World::new(&self.assets, &mut physics, &self.config);
        world.lights.set_daylight(self.world.lights.is_day());
        self.intro = None;
        self.sound.stop_world_sounds();
        self.world = world;
        self.physics = physics;
        self.command_buffer = CommandBuffer::default();
    }

    pub fn update(&mut self) {
        self.world.camera.update(
            &self.world.ecs,
            self.time.dt,
            &self.physics,
            self.time.alpha,
            &self.input,
            self.platform.fb_width as f32 / self.platform.fb_height as f32,
        );
        // The web audio bridge may become ready after entering the world.
        self.sound.play_sound_2d(SoundType::Ambience);
        // Wait for the first live simulation tick before consuming a sample.
        if let Some(intro) = self.intro.as_ref().filter(|intro| intro.elapsed > 0.0) {
            self.sound.update_wind(intro.sample.wind_gain);
            // Fade the existing instance as StartWave plays.
            if intro.wave_ready() {
                let gain = intro.sample.vocal_gain;
                if gain > 0.0 && !intro.sample.finished {
                    self.sound.set_2d_gain(&SoundType::ThroatSinging, gain);
                } else {
                    self.sound.stop_sound(&SoundType::ThroatSinging);
                }
            } else {
                self.sound.play_sound_2d(SoundType::ThroatSinging);
            }
            if intro.sample.finished {
                self.intro = None;
            }
        }
        self.sound.update(
            &self.world.camera,
            &mut self.command_buffer,
            &mut self.world.ecs,
            &self.physics,
            self.time.dt,
        );
        let lights = &mut self.world.lights;
        let fog = lights.active_fog();
        if !self.paused {
            lights.advance_time(self.time.dt);
            self.world.particles.mist.update(
                self.time.dt,
                self.world.camera.position,
                &self.world.ecs,
                &self.assets.terrain_heights,
                fog,
            );
        }
        self.world.lights.update_uniforms();
        self.world.particles.update(
            self.time.dt,
            &mut self.command_buffer,
            &self.world.ecs,
            self.world.camera.position,
            fog.wind_velocity(),
        );

        if UI_ENABLED {
            // Custom GPU UI. The gallery branch stays commented out until
            // the gallery FBO / portrait FBO are ported off OpenGL.
            //
            //if self.world.camera.move_state == CameraState::Gallery {
            //    if let Some(tree) = &mut self.gallery_ui { ... }
            //} else
            if self.paused {
                let mut pause_ctx = PauseMenuUpdateContext {
                    paused: &mut self.paused,
                    render_gizmos: &mut self.renderer.render_gizmos,
                    game_config: &mut self.config,
                    sound_config: &mut self.sound_config,
                    entity_manager: &self.world.ecs,
                    message_queue: &mut self.message_queue,
                    input_state: &self.input,
                };
                self.pause_menu
                    .update(&mut pause_ctx, &mut self.font_system);
            } else if self.show_in_game_hud() {
                let data = PlayerHudData::from_entity_manager(&self.world.ecs);
                // Portrait FBO isn't ported yet; pass `0` so the HUD's
                // TextureRect renders the fallback (1x1 white) until the
                // portrait renderer registers a real texture id.
                let portrait_tex: u32 = 0;
                let mut ui_ctx = UiContext {
                    input: &self.input,
                    messages: &mut self.message_queue,
                };
                self.game_hud.update(
                    &mut self.font_system,
                    &mut ui_ctx,
                    &data,
                    self.phase == GamePhase::WeaponRoom,
                    portrait_tex,
                    &self.world.ecs,
                    self.time.dt,
                );
            }
        }

        let msgs = self.message_queue.drain();

        for msg in msgs.iter() {
            match msg {
                UiMessage::QuitToTitle => {
                    self.reset_world();
                    self.phase = GamePhase::Title;
                    self.paused = false;
                    self.cursor_mode = CursorMode::Hidden;
                    self.input = InputState {
                        mouse_pos_current: self.input.mouse_pos_current,
                        ..InputState::new()
                    };
                }
                UiMessage::RenderStagedEmitters { do_it } => {
                    self.world.particles.render_staged_emitters = *do_it;
                }
                UiMessage::ReloadWorldData => {
                    self.assets = WorldAssets::load(&RenderContext {
                        device: &self.renderer.device,
                        queue: &self.renderer.queue,
                        layout: &self.renderer.shared_layouts.material,
                    });
                    self.reset_world();
                    self.enter_world();
                    toast!(
                        Success,
                        "World Reloaded",
                        "World data has been reloaded successfully."
                    );
                }
                UiMessage::ApplySettings => {
                    //// load old config to detect changes that require restart
                    //let old_config = GameConfig::load_from_file(&self.config_path);
                    //let requires_restart = self.check_settings_require_restart(&old_config);

                    //// sync renderer state to config before saving
                    //self.config.render_gizmos = self.renderer.render_gizmos;

                    //self.paused = false;

                    //println!("[DEBUG] ApplySettings - Configs saved to disk");

                    //// show appropriate toast based on whether restart is required
                    //if requires_restart {
                    //    toast!(
                    //        Info,
                    //        "Restart Required",
                    //        "Some changes will take effect after restarting the application."
                    //    );
                    //} else {
                    //    toast!(
                    //        Success,
                    //        "Settings Applied",
                    //        "Your settings have been saved successfully."
                    //    );
                    //}
                }
                UiMessage::CancelSettings => {
                    //#[cfg(target_arch = "wasm32")]
                    //{
                    //    println!("[DEBUG] CancelSettings ignored on web");
                    //}
                    //#[cfg(not(target_arch = "wasm32"))]
                    //{
                    //    // reload configs from disk to discard changes
                    //    self.config = GameConfig::load_from_file(&self.config_path);
                    //    self.sound_config = SoundConfig::load_from_file(&self.sound_config_path);
                    //}

                    //// sync renderer state from reloaded config
                    //self.renderer.render_gizmos = self.config.render_gizmos;

                    //toast!(
                    //    Info,
                    //    "Settings Cancelled",
                    //    "Your changes have been discarded."
                    //);
                }
            }
        }
    }

    pub fn render(&mut self) {
        self.platform.window.as_ref().unwrap().request_redraw();

        self.custom_ui_renderer.begin();
        if self.phase == GamePhase::Title {
            self.title_menu.layout(&mut self.font_system);
            self.title_menu.render(&mut self.custom_ui_renderer);
        } else if UI_ENABLED {
            if self.paused {
                self.pause_menu.tree.render(&mut self.custom_ui_renderer);
            } else if self.show_in_game_hud() {
                self.game_hud.tree.render(&mut self.custom_ui_renderer);
            }
        }
        self.custom_ui_renderer.end(&mut self.font_system);
        self.custom_ui_renderer
            .prepare(&self.renderer.device, &self.renderer.queue);

        if self.phase == GamePhase::Title {
            self.renderer.render_ui_only(&self.custom_ui_renderer);
            return;
        }

        #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
        let gizmo = if self.editor_active() {
            let size = self.editor_size();
            let captured = self
                .imgui_manager
                .as_ref()
                .is_some_and(|m| m.imgui.io().want_capture_mouse);
            self.transform_gizmo.as_mut().map(|gizmo| {
                gizmo.prepare(
                    &self.world.ecs,
                    &self.world.camera,
                    size,
                    (!captured).then_some(self.input.mouse_pos_current),
                    &self.renderer.queue,
                );
                gizmo
            })
        } else {
            if let Some(gizmo) = &mut self.transform_gizmo {
                gizmo.release();
            }
            None
        };

        #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
        let prepared_imgui = if let Some(imgui_manager) = &mut self.imgui_manager {
            imgui_manager.prepare_render(
                self.platform.fb_width as f32,
                self.platform.fb_height as f32,
                self.time.dt,
                &mut self.world.lights,
                &mut self.renderer.ao_config,
                &mut self.config.encounter_intro,
                self.intro.as_mut(),
                self.phase == GamePhase::WeaponRoom,
                &self.config_path,
                &mut self.sound,
                &self.world.camera,
                &mut self.world.ecs,
                &self.assets,
                &mut self.physics,
                &mut self.input,
                &mut self.world.particles,
                &mut self.message_queue,
                &self.renderer.device,
                &self.renderer.queue,
            )
        } else {
            None
        };

        // Keep live edits across world resets, even before an explicit save.
        self.config.fog = self.world.lights.night_fog;
        self.config.day_fog = self.world.lights.day_fog;
        let custom_ui = &self.custom_ui_renderer;

        let shaken_camera = self.intro.as_ref().and_then(|intro| {
            intro.render_camera(
                &self.world.camera,
                &self.config.encounter_intro,
                (1.0 - self.time.alpha) * self.time.fixed_dt,
            )
        });
        let render_camera = shaken_camera.as_ref().unwrap_or(&self.world.camera);
        #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
        let render_camera = prepared_imgui
            .as_ref()
            .and_then(|frame| frame.preview_camera.as_ref())
            .unwrap_or(render_camera);
        self.renderer.render_world_with_overlay(
            render_camera,
            &self.world.ecs,
            &self.assets,
            self.time.alpha,
            &self.world.lights,
            &mut self.world.particles,
            Some(
                |_device: &wgpu::Device,
                 _queue: &wgpu::Queue,
                 encoder: &mut wgpu::CommandEncoder,
                 surface_view: &wgpu::TextureView| {
                    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("ui overlay pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: surface_view,
                            resolve_target: None,
                            depth_slice: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        occlusion_query_set: None,
                        timestamp_writes: None,
                        multiview_mask: None,
                    });

                    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
                    if let Some(gizmo) = gizmo {
                        gizmo.draw(&mut rpass);
                    }
                    custom_ui.render(&mut rpass);
                    #[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
                    if let Some(prepared_imgui) = &prepared_imgui {
                        if let Err(err) = prepared_imgui.render(&mut rpass) {
                            eprintln!("imgui render failed: {err}");
                        }
                    }
                },
            ),
        );
    }
}
