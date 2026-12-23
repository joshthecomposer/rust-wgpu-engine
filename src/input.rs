#![allow(dead_code)]
use std::collections::HashSet;

use glam::{Vec2, Vec3};

use rapier3d::prelude::*;
use winit::{
    event::{ElementState, MouseButton},
    keyboard::KeyCode,
};

use crate::{
    camera::Camera,
    entity_manager::EntityManager,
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

#[cfg(all(feature = "editor_ui", not(target_arch = "wasm32")))]
pub fn select_at_cursor(
    screen_size: Vec2,
    camera: &Camera,
    em: &mut EntityManager,
    input: &mut InputState,
    physics: &mut PhysicsState,
) {
    if screen_size.min_element() <= 0.0 {
        return;
    }
    if !input.shift_is_down() {
        em.empty_selected_and_reset_bodies(physics);
    }
    let Some(query) = physics.query_pipeline.as_ref() else {
        return;
    };

    let (origin, direction) = mouse_ray_from_screen(input.mouse_pos_current, screen_size, camera);
    let ray = Ray::new(origin.into(), direction.into());
    // Temporary combat volumes and other unmapped colliders must not
    // intercept editor picks. Mapped sensors are valid selectable models.
    let selectable = |handle: ColliderHandle, collider: &Collider| {
        em.collider_to_entity.contains_key(&handle)
            || collider.collision_groups().memberships == GROUP_TERRAIN.into()
    };
    let Some((handle, toi)) = query.cast_ray(
        &physics.rigid_body_set,
        &physics.collider_set,
        &ray,
        camera.z_far,
        true,
        QueryFilter::default().predicate(&selectable),
    ) else {
        return;
    };
    if let Some(&id) = em.collider_to_entity.get(&handle) {
        if !em.selected.contains(&id) {
            em.selected.push(id);
        }
        if let Some(body) = em
            .physics_handles
            .get(id)
            .and_then(|ph| physics.rigid_body_set.get_mut(ph.rigid_body))
        {
            body.set_body_type(RigidBodyType::KinematicPositionBased, false);
        }
    } else {
        input.ray_pos = ray.point_at(toi).into();
        input.ray_just_hit = true;
    }
}

pub fn mouse_ray_from_screen(mouse_pos: Vec2, screen_size: Vec2, camera: &Camera) -> (Vec3, Vec3) {
    // Use the interpolated view for both the origin and direction.
    let ndc = (mouse_pos / screen_size * 2.0 - Vec2::ONE) * Vec2::new(1.0, -1.0);
    let view_point = camera.projection.inverse().project_point3(ndc.extend(0.0));
    let world = camera.view.inverse();
    (
        world.w_axis.truncate(),
        world.transform_vector3(view_point).normalize(),
    )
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
