#![allow(dead_code)]
use std::collections::HashSet;

use glam::{vec4, Vec2, Vec3, Vec4Swizzles};

use rapier3d::prelude::*;
use winit::{
    event::{ElementState, MouseButton},
    keyboard::KeyCode,
};

use crate::{
    camera::Camera,
    entity_manager::EntityManager,
    enums_types::CameraState,
    physics::PhysicsState,
    util::constants::{BASIC, DEFENSIVE, EVADE, GROUP_TERRAIN, SKILL1, SKILL2, ULTIMATE},
};

pub struct InputState {
    pub keys_current: HashSet<KeyCode>,  // Held this frame
    pub keys_previous: HashSet<KeyCode>, // held last frame

    pub mouse_current: HashSet<MouseButton>, // Held this frame
    pub mouse_previous: HashSet<MouseButton>, // held last fixed step
    pub mouse_previous_ui: HashSet<MouseButton>, // held last frame (for UI)

    pub mouse_pos_current: Vec2,

    /// Mouse scroll wheel delta for this frame (y is vertical scroll)
    pub scroll_delta: Vec2,

    pub ray_just_hit: bool,
    pub ray_pos: Vec3,

    /// True when UI consumed the mouse click (click was on UI, not game world)
    pub ui_consumed_click: bool,
}

impl InputState {
    pub fn new() -> Self {
        Self {
            keys_current: HashSet::new(),
            keys_previous: HashSet::new(),

            mouse_current: HashSet::new(),
            mouse_previous: HashSet::new(),
            mouse_previous_ui: HashSet::new(),

            mouse_pos_current: Vec2::splat(0.0),

            scroll_delta: Vec2::ZERO,

            ray_just_hit: false,
            ray_pos: Vec3::splat(0.0),
            ui_consumed_click: false,
        }
    }

    pub fn just_pressed(&self, key: KeyCode) -> bool {
        self.keys_current.contains(&key) && !self.keys_previous.contains(&key)
    }

    pub fn just_released(&self, key: KeyCode) -> bool {
        !self.keys_current.contains(&key) && self.keys_previous.contains(&key)
    }

    pub fn space_just_pressed(&self) -> bool {
        self.keys_current.contains(&KeyCode::Space) && !self.keys_previous.contains(&KeyCode::Space)
    }

    pub fn lshift_just_pressed(&self) -> bool {
        self.keys_current.contains(&KeyCode::ShiftLeft)
            && !self.keys_previous.contains(&KeyCode::ShiftLeft)
    }

    pub fn is_down(&self, key: KeyCode) -> bool {
        self.keys_current.contains(&key)
    }

    pub fn wasd_is_down(&self) -> bool {
        self.keys_current.contains(&KeyCode::KeyW)
            || self.keys_current.contains(&KeyCode::KeyS)
            || self.keys_current.contains(&KeyCode::KeyA)
            || self.keys_current.contains(&KeyCode::KeyD)
    }

    pub fn shift_is_down(&self) -> bool {
        self.keys_current.contains(&KeyCode::ShiftLeft)
    }

    pub fn set_mouse_button(&mut self, button: MouseButton, action: ElementState) {
        match action {
            ElementState::Pressed => {
                self.mouse_current.insert(button);
            }
            ElementState::Released => {
                self.mouse_current.remove(&button);
            }
        }
    }

    pub fn mouse_just_pressed(&self, b: MouseButton) -> bool {
        self.mouse_current.contains(&b) && !self.mouse_previous.contains(&b)
    }

    pub fn mouse_just_released(&self, b: MouseButton) -> bool {
        !self.mouse_current.contains(&b) && self.mouse_previous.contains(&b)
    }

    pub fn left_mouse_just_pressed(&self) -> bool {
        // Return false if UI consumed the click
        if self.ui_consumed_click {
            return false;
        }
        self.mouse_current.contains(&MouseButton::Left)
            && !self.mouse_previous.contains(&MouseButton::Left)
    }

    pub fn left_mouse_just_released(&self) -> bool {
        !self.mouse_current.contains(&MouseButton::Left)
            && self.mouse_previous.contains(&MouseButton::Left)
    }

    pub fn right_mouse_just_pressed(&self) -> bool {
        self.mouse_current.contains(&MouseButton::Right)
            && !self.mouse_previous.contains(&MouseButton::Right)
    }

    pub fn right_mouse_just_released(&self) -> bool {
        !self.mouse_current.contains(&MouseButton::Right)
            && self.mouse_previous.contains(&MouseButton::Right)
    }

    pub fn mouse_is_down(&self, b: MouseButton) -> bool {
        self.mouse_current.contains(&b)
    }

    pub fn right_mouse_is_down(&self) -> bool {
        self.mouse_current.contains(&MouseButton::Right)
    }

    pub fn update(&mut self) {
        self.keys_previous = self.keys_current.clone();
        self.mouse_previous = self.mouse_current.clone();
        // Reset scroll delta each frame
        self.scroll_delta = Vec2::ZERO;
    }

    pub fn update_ui(&mut self) {
        // Update UI-specific previous state every frame
        self.mouse_previous_ui = self.mouse_current.clone();
    }

    pub fn collect_combat_input(&self) -> Option<u32> {
        if self.left_mouse_just_pressed() {
            return Some(BASIC);
        }

        if self.lshift_just_pressed() {
            return Some(EVADE);
        }

        if self.right_mouse_just_pressed() {
            return Some(DEFENSIVE);
        }

        if self.just_pressed(KeyCode::KeyQ) {
            return Some(SKILL1);
        }

        if self.just_pressed(KeyCode::KeyE) {
            return Some(SKILL2);
        }

        if self.just_pressed(KeyCode::KeyR) {
            return Some(ULTIMATE);
        }
        None
    }
}

pub fn handle_keyboard_input(key: KeyCode, action: ElementState, input_state: &mut InputState) {
    match action {
        ElementState::Pressed => {
            input_state.keys_current.insert(key);
        }
        ElementState::Released => {
            input_state.keys_current.remove(&key);
        }
    }
}

// pub fn handle_mouse_motion() {}

pub fn handle_mouse_input(
    button: MouseButton,
    action: ElementState,
    screen_size: Vec2,
    camera: &Camera,
    em: &mut EntityManager,
    input_state: &mut InputState,
    physics: &mut PhysicsState,
) {
    input_state.set_mouse_button(button, action);
    let cursor_pos = input_state.mouse_pos_current;
    let pressed_keys = &input_state.keys_current;
    match action {
        ElementState::Pressed => {
            if button == MouseButton::Left {
                if !pressed_keys.contains(&KeyCode::ShiftLeft) {
                    em.empty_selected_and_reset_bodies(physics);
                }

                if camera.move_state != CameraState::Locked {
                    em.empty_selected_and_reset_bodies(physics);
                    return;
                }

                let (ray_origin, ray_dir) = mouse_ray_from_screen(cursor_pos, screen_size, camera);

                let ray = Ray::new(
                    point![ray_origin.x, ray_origin.y, ray_origin.z],
                    vector![ray_dir.x, ray_dir.y, ray_dir.z],
                );
                let query_pipeline = &physics.query_pipeline.as_ref().unwrap();
                let colliders = &physics.collider_set;
                let bodies = &physics.rigid_body_set;

                let max_toi = 1000.0;
                let solid = true;

                if let Some((handle, toi)) = query_pipeline.cast_ray(
                    bodies,
                    colliders,
                    &ray,
                    max_toi,
                    solid,
                    InteractionGroups::all().into(),
                ) {
                    if let Some(&entity_id) = em.collider_to_entity.get(&handle) {
                        em.selected.push(entity_id);
                        let ph = em.physics_handles.get_mut(entity_id).unwrap();
                        let rb = physics.rigid_body_set.get_mut(ph.rigid_body).unwrap();
                        if rb.body_type() != RigidBodyType::KinematicPositionBased {
                            rb.set_body_type(RigidBodyType::KinematicPositionBased, false);
                        }
                        return;
                    }

                    let collider = physics.collider_set.get(handle).unwrap();
                    let groups = collider.collision_groups();

                    if groups.memberships & GROUP_TERRAIN.into() != 0.into() {
                        if !input_state.ray_just_hit {
                            let hit_point = ray.point_at(toi);
                            input_state.ray_pos = hit_point.into();
                            println!("HIT THE TERRAIN AT: {:?}", hit_point);
                            input_state.ray_just_hit = true;
                            return;
                        }
                    }
                }
            }
        }
        ElementState::Released => {}
    }
}

pub fn mouse_ray_from_screen(mouse_pos: Vec2, screen_size: Vec2, camera: &Camera) -> (Vec3, Vec3) {
    let (mouse_x, mouse_y) = (mouse_pos.x, mouse_pos.y);
    let (screen_w, screen_h) = (screen_size.x, screen_size.y);

    // NDC x/y; z spans the WebGPU/Vulkan depth range [0, 1] (perspective_rh).
    let x = (2.0 * mouse_x) / screen_w - 1.0;
    let y = 1.0 - (2.0 * mouse_y) / screen_h;

    let inv_proj = camera.projection.inverse();
    let inv_view = camera.view.inverse();

    let clip_near = inv_proj * vec4(x, y, 0.0, 1.0);
    let clip_far = inv_proj * vec4(x, y, 1.0, 1.0);
    let eye_near = vec4(clip_near.x / clip_near.w, clip_near.y / clip_near.w, clip_near.z / clip_near.w, 1.0);
    let eye_far = vec4(clip_far.x / clip_far.w, clip_far.y / clip_far.w, clip_far.z / clip_far.w, 1.0);
    let ray_eye = eye_far - eye_near;

    let ray_world = (inv_view * vec4(ray_eye.x, ray_eye.y, ray_eye.z, 0.0)).xyz().normalize();
    let camera_pos = camera.position;

    (camera_pos, ray_world)
}

// fn ray_hits_cylinder(
//     ray_origin: Vec3,
//     ray_dir: Vec3,
//     cyl_base: Vec3,
//     height: f32,
//     radius: f32,
// ) -> Option<f32> {
//     // Project onto XZ plane
//     let d = vec2(ray_dir.x, ray_dir.z);
//     let o = vec2(ray_origin.x - cyl_base.x, ray_origin.z - cyl_base.z);

//     let a = d.dot(d);
//     let b = 2.0 * o.dot(d);
//     let c = o.dot(o) - radius * radius;

//     let discriminant = b * b - 4.0 * a * c;
//     if discriminant < 0.0 {
//         return None;
//     }

//     let sqrt_disc = discriminant.sqrt();
//     let t1 = (-b - sqrt_disc) / (2.0 * a);
//     let t2 = (-b + sqrt_disc) / (2.0 * a);

//     for &t in &[t1, t2] {
//         if t < 0.0 {
//             continue;
//         }

//         let y = ray_origin.y + t * ray_dir.y;
//         if y >= cyl_base.y && y <= cyl_base.y + height {
//             return Some(t);
//         }
//     }

//     None
// }
