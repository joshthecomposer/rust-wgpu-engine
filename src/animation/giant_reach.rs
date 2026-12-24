use glam::{Mat4, Quat, Vec3};

use super::skellington::Bone;
use crate::entity_manager::EntityManager;

// Gesture timing in seconds. The wrist is the last joint to settle.
const JOINT_TRAVEL: f32 = 3.2;
const WRIST_DELAY: f32 = 0.9;
pub const FULL_EXTENSION: f32 = WRIST_DELAY + JOINT_TRAVEL;
pub const DURATION: f32 = 10.0;

/// Overlay the reach on the fresh idle pose, leaving the other arm and head alone.
pub fn apply(em: &mut EntityManager, id: usize, seconds: f32) {
    let Some(animator) = em.animators.get_mut(id) else {
        return;
    };
    if !animator.fresh_pose || em.ragdolls.contains(id) {
        return;
    }
    let Some(root) = em.skellingtons.get_mut(id) else {
        return;
    };
    let Some(arm) = root.children.iter_mut().find(|b| b.name == "Bone.006.R") else {
        return;
    };
    let Some(clip) = animator.animations.get_mut(&animator.current_animation) else {
        return;
    };
    reach(arm, &mut clip.current_pose, Mat4::IDENTITY, seconds);
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn reach(bone: &mut Bone, skin: &mut [Mat4], parent: Mat4, seconds: f32) {
    // Boss1's bind pose has the right arm along +X and the face toward -Z.
    // Sweep forward in stages, with a slight downward angle toward the arena.
    let (sweep, drop, delay): (f32, f32, f32) = match bone.name.as_str() {
        "Bone.006.R" => (30.0, 18.0, 0.0),
        "Bone.007.R" => (56.0, 5.0, 0.45),
        "Bone.008.R" => (70.0, 9.0, WRIST_DELAY),
        _ => return,
    };
    let weight = ease((seconds - delay) / JOINT_TRAVEL) * ease((DURATION - seconds) / 3.5);
    let target =
        Quat::from_rotation_y(sweep.to_radians()) * Quat::from_rotation_z(-drop.to_radians());
    let global = parent * bone.global_transform;
    // Blend in model space so the wrist inherits elbow motion without adding
    // the elbow's rotation twice. Keep each pivot attached to its parent.
    let current = Quat::from_mat4(&(global * bone.offset)).normalize();
    let turn = current.slerp(target, weight) * current.inverse();
    let pivot = global.w_axis.truncate();
    let delta = Mat4::from_rotation_translation(turn, pivot - turn * pivot) * parent;
    bone.global_transform = delta * bone.global_transform;
    skin[bone.id] = bone.global_transform * bone.offset;
    for child in &mut bone.children {
        reach(child, skin, delta, seconds);
    }
}
