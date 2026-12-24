use crate::{
    entity_manager::EntityManager, enums_types::AnimationType,
    util::data_structure::HashMapGetPairMut, world::WorldAssets,
};
use glam::Mat4;

// Keep the authored encounter cues independent of the Blender clip's frame rate.
pub const FULL_EXTENSION: f32 = 4.1;
pub const DURATION: f32 = 10.0;

// Frame 1 is standing, 67 starts the split, 117 is fully open, 150 ends the hold.
fn clip_progress(rise: f32, seconds: f32) -> f32 {
    let spread = (seconds / FULL_EXTENSION).clamp(0.0, 1.0);
    let settle = ((seconds - FULL_EXTENSION) / (DURATION - FULL_EXTENSION)).clamp(0.0, 1.0);
    (66.0 * rise + 50.0 * spread + 33.0 * settle) / 149.0
}

/// Sample from encounter time so preview scrubbing and live playback agree.
/// The world transform supplies the climb. The clip supplies the skeletal pose.
pub fn apply(em: &mut EntityManager, assets: &WorldAssets, id: usize, rise: f32, seconds: f32) {
    let Some(animator) = em.animators.get_mut(id) else {
        return;
    };
    if animator.current_animation != AnimationType::Idle || em.ragdolls.contains(id) {
        return;
    }
    let (Some(root), Some(model)) = (em.skellingtons.get_mut(id), em.model_ids.get(id)) else {
        return;
    };
    let Some((idle, ascend)) = animator
        .animations
        .get_pair_mut(&AnimationType::Idle, &AnimationType::Ascend)
    else {
        return;
    };
    let clips = &assets.animation(*model).library.clips;
    ascend.current_time = ascend.duration * clip_progress(rise, seconds);
    // Ease back into the hovering idle once the hands have opened.
    let t = ((DURATION - seconds) / (DURATION - FULL_EXTENSION)).clamp(0.0, 1.0);
    idle.calculate_pose_blended(
        root,
        Mat4::IDENTITY,
        Mat4::IDENTITY,
        ascend,
        t * t * (3.0 - 2.0 * t),
        &clips[&AnimationType::Idle],
        &clips[&AnimationType::Ascend],
        0,
        0,
        &mut animator.root_motion_state,
        None,
    );
}
