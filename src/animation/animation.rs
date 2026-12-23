#![allow(clippy::useless_vec)]
use core::f32;
use glam::{Mat4, Quat, Vec3};
use std::collections::HashMap;

use crate::{
    animation::{
        animator::RootMotionState,
        skellington::{Bone, BoneJoinInfo, BoneTransformTrack},
    },
    config::entity_config::WeaponEffects,
    enums_types::{AnimationType, FrameActivation, ANIMATION_EPSILON},
    sound::sound_manager::{ContinuousSound, OneShot},
};

pub struct AnimationLibrary {
    pub rig: super::humanoid::HumanoidRig,
    pub bones: Vec<BoneJoinInfo>,
    pub clips: HashMap<AnimationType, AnimationClip>,
}

pub struct AnimationClip {
    pub key: AnimationType,
    pub tracks: Vec<BoneTransformTrack>,
}

impl AnimationClip {
    fn root_loop_displacement(&self, skeleton: &Bone) -> Vec3 {
        let Some(track) = self.tracks.get(skeleton.id) else {
            return Vec3::ZERO;
        };
        let Some(first) = track.positions.first() else {
            return Vec3::ZERO;
        };
        let Some(last) = track.positions.last() else {
            return Vec3::ZERO;
        };

        *last - *first
    }
}

/// Per-entity playback state. Keyframes live in the model's animation library.
#[derive(Debug, Clone)]
pub struct Animation {
    pub duration: f32,
    pub ticks_per_second: f32,
    pub current_pose: Vec<Mat4>,

    pub current_segment: std::cell::Cell<u32>,
    pub weapon_effects: WeaponEffects,
    pub one_shots: Vec<OneShot>,
    pub continuous_sounds: Vec<ContinuousSound>,
    pub hurtbox_activation: Option<Vec<FrameActivation>>,
    pub hold_frame: Option<u32>,
    pub do_hold: bool,

    pub current_time: f32,
    pub looping: bool,

    pub lod_skip: u32,
    pub lod_counter: u32,
    pub interrupt_frame: Option<u32>,
    pub hyper_armor: Vec<[u32; 2]>,
    pub reset_on_change: bool,
    pub do_root_motion: bool,
    pub projectile_frame: Option<u32>,
}

impl Animation {
    pub fn default() -> Self {
        Self {
            duration: 0.0,
            ticks_per_second: 0.0,
            current_pose: vec![],

            current_segment: std::cell::Cell::new(0),
            weapon_effects: WeaponEffects::default(),
            one_shots: vec![],
            continuous_sounds: vec![],
            hurtbox_activation: None,
            hold_frame: None,
            do_hold: false,

            current_time: 0.0,
            looping: true,

            lod_skip: 0,
            lod_counter: 0,
            interrupt_frame: None,
            hyper_armor: Vec::new(),
            reset_on_change: true,
            do_root_motion: false,
            projectile_frame: None,
        }
    }

    /// Includes windup and gaps before the last active damage frame.
    pub fn has_remaining_damage_frames(&self) -> bool {
        self.hurtbox_activation.as_ref().is_some_and(|windows| {
            windows
                .iter()
                .any(|w| self.current_segment.get() <= *w.segment_range.end())
        })
    }

    pub fn has_hyper_armor(&self) -> bool {
        let frame = self.current_segment.get();
        self.hyper_armor
            .iter()
            .any(|&[start, end]| (start..=end).contains(&frame))
    }

    pub fn can_interrupt(&self) -> bool {
        if let Some(f) = self.interrupt_frame {
            self.current_segment.get() >= f
        } else {
            true
        }
    }

    fn calculate_pose(
        &mut self,
        clip: &AnimationClip,
        skeleton: &mut Bone,
        parent_transform: Mat4,
        global_inverse_transform: Mat4,
        root_motion_source: Option<AnimationType>,
        root_motion_loops_crossed: u32,
        root_motion_state: &mut RootMotionState,
    ) {
        let delta = self.current_time % self.duration;
        let (mut local_position, local_rot, local_scale) =
            self.get_bone_local_transform(clip, skeleton, delta);

        if skeleton.name == root_motion_state.root_bone {
            root_motion_state.use_source(root_motion_source.clone());

            if root_motion_source.is_some() {
                root_motion_state.sample_root(
                    local_position,
                    clip.root_loop_displacement(skeleton),
                    root_motion_loops_crossed,
                );
                local_position.x = 0.0;
                local_position.z = 0.0;
            }
            // Both impulse and root-driven lunges move the collider itself.
            if clip.key == AnimationType::Lunge {
                local_position = Vec3::ZERO;
            }
        }

        let local_transform =
            Mat4::from_scale_rotation_translation(local_scale, local_rot, local_position);
        let global_transform = parent_transform * local_transform;

        skeleton.global_transform = global_transform;

        self.current_pose[skeleton.id as usize] =
            global_inverse_transform * global_transform * skeleton.offset;

        for child in skeleton.children.iter_mut() {
            self.calculate_pose(
                clip,
                child,
                global_transform,
                global_inverse_transform,
                root_motion_source.clone(),
                root_motion_loops_crossed,
                root_motion_state,
            );
        }
    }

    // The idea is that at blend factor 0.0 we are at the self/current animation.
    // At blend factor 1.0 we are fully at the "other" animation.
    // At that point the current animation should be switched to the "other"
    pub fn calculate_pose_blended(
        &mut self,
        skeleton: &mut Bone,
        parent_transform: Mat4,
        global_inverse_transform: Mat4,
        other_animation: &mut Animation,
        blend_factor: f32,
        clip: &AnimationClip,
        next_clip: &AnimationClip,
        current_loops_crossed: u32,
        next_loops_crossed: u32,
        root_motion_state: &mut RootMotionState,
        mask: Option<&[f32]>,
    ) {
        let delta1 = self.current_time % self.duration;
        let delta2 = other_animation.current_time % other_animation.duration;

        let (pos1, rot1, scale1) = self.get_bone_local_transform(clip, skeleton, delta1);
        let (pos2, rot2, scale2) =
            other_animation.get_bone_local_transform(next_clip, skeleton, delta2);

        let weight = mask.map_or(blend_factor, |weights| blend_factor * weights[skeleton.id]);
        let mut final_pos = pos1.lerp(pos2, weight);
        let final_rot = rot1.slerp(rot2, weight);
        let final_scale = scale1.lerp(scale2, weight);

        if skeleton.name == root_motion_state.root_bone {
            // The collider carries the jump height, including during blend-out.
            if clip.key == AnimationType::Lunge || next_clip.key == AnimationType::Lunge {
                final_pos.y = 0.0;
            }
            let source = if mask.is_none() && other_animation.do_root_motion {
                Some(next_clip.key)
            } else if self.do_root_motion && next_clip.key != AnimationType::Stagger {
                // A cancelled swing must not keep driving the enemy through hitstun.
                Some(clip.key)
            } else {
                None
            };

            root_motion_state.use_source(source.clone());

            match source {
                Some(src) if src == next_clip.key => {
                    root_motion_state.sample_root(
                        pos2,
                        next_clip.root_loop_displacement(skeleton),
                        next_loops_crossed,
                    );
                }
                Some(src) if src == clip.key => {
                    root_motion_state.sample_root(
                        pos1,
                        clip.root_loop_displacement(skeleton),
                        current_loops_crossed,
                    );
                }
                _ => {}
            }

            // Important: even though root motion is sampled from one source clip,
            // the rendered blended root position should still have planar motion removed.
            if mask.is_none() || self.do_root_motion {
                final_pos.x = 0.0;
                final_pos.z = 0.0;
            }
        }

        let local_transform =
            Mat4::from_scale_rotation_translation(final_scale, final_rot, final_pos);

        let global_transform = parent_transform * local_transform;

        skeleton.global_transform = global_transform;

        self.current_pose[skeleton.id as usize] =
            global_inverse_transform * global_transform * skeleton.offset;

        for child in skeleton.children.iter_mut() {
            self.calculate_pose_blended(
                child,
                global_transform,
                global_inverse_transform,
                other_animation,
                blend_factor,
                clip,
                next_clip,
                current_loops_crossed,
                next_loops_crossed,
                root_motion_state,
                mask,
            );
        }
    }

    fn get_bone_local_transform(
        &self,
        clip: &AnimationClip,
        skeleton: &Bone,
        delta: f32,
    ) -> (Vec3, Quat, Vec3) {
        let btt = match clip.tracks.get(skeleton.id) {
            Some(name) => name,
            _ => {
                dbg!(skeleton);
                panic!("skeleton name not found")
            }
        };

        let (segment, fraction) = get_time_fraction(&btt.position_timestamps, delta);

        self.current_segment.set(segment);

        if segment == 0 {
            // Use the first keyframe
            let position = btt.positions[0];
            let rotation = btt.rotations[0];
            let scale = btt.scales[0];

            // Mat4::from_scale_rotation_translation(scale, rotation, position)
            (position, rotation, scale)
        } else {
            // Get the two keyframes to interpolate between
            let prev_idx = segment - 1;
            let next_idx = segment.min(btt.positions.len() as u32 - 1); // Prevent out-of-bounds

            let prev_position = btt.positions[prev_idx as usize];
            let next_position = btt.positions[next_idx as usize];

            let prev_rotation = btt.rotations[prev_idx as usize];
            let next_rotation = btt.rotations[next_idx as usize];

            let prev_scale = btt.scales[prev_idx as usize];
            let next_scale = btt.scales[next_idx as usize];

            // Perform linear interpolation for position and scale
            let interpolated_position = prev_position.lerp(next_position, fraction);
            let interpolated_scale = prev_scale.lerp(next_scale, fraction);

            // Perform spherical interpolation (slerp) for rotation (bone rotation)
            let interpolated_rotation = prev_rotation.slerp(next_rotation, fraction);
            // Mat4::from_scale_rotation_translation(interpolated_scale, interpolated_rotation, interpolated_position)

            (
                interpolated_position,
                interpolated_rotation,
                interpolated_scale,
            )
        }
    }

    pub fn get_raw_global_bone_transform_by_name(
        &self,
        clip: &AnimationClip,
        bone_name: &str,
        skeleton: &Bone,
        parent_transform: Mat4,
    ) -> Option<Mat4> {
        let delta = self.current_time % self.duration;
        if skeleton.name == bone_name {
            let (pos, rot, scale) = self.get_bone_local_transform(clip, skeleton, delta);
            let local = Mat4::from_scale_rotation_translation(scale, rot, pos);
            return Some(parent_transform * local);
        }

        for child in &skeleton.children {
            let (pos, rot, scale) = self.get_bone_local_transform(clip, skeleton, delta);
            let local = Mat4::from_scale_rotation_translation(scale, rot, pos);
            let next_parent = parent_transform * local;

            if let Some(found) =
                self.get_raw_global_bone_transform_by_name(clip, bone_name, child, next_parent)
            {
                return Some(found);
            }
        }

        None
    }

    fn advance_time(&mut self, dt: f32) -> u32 {
        if self.duration <= ANIMATION_EPSILON {
            self.current_time = 0.0;
            return 0;
        }

        self.current_time += dt;

        if self.looping {
            let loops_crossed = (self.current_time / self.duration).floor() as u32;
            if loops_crossed > 0 {
                self.current_time = self.current_time.rem_euclid(self.duration);
            }
            loops_crossed
        } else {
            if self.current_time >= self.duration {
                self.current_time = self.duration - ANIMATION_EPSILON;
            }
            0
        }
    }

    pub fn update_single(
        &mut self,
        skellington: &mut Bone,
        dt: f32,
        clip: &AnimationClip,
        root_motion_state: &mut RootMotionState,
    ) -> bool {
        if let Some(hold_frame) = self.hold_frame {
            if self.current_segment.get() == hold_frame && self.do_hold {
                return false;
            }
        }

        let loops_crossed = self.advance_time(dt);

        let skip = self.lod_skip;

        if skip > 0 {
            self.lod_counter = self.lod_counter.wrapping_add(1);

            if (self.lod_counter % (skip + 1)) != 0 {
                return false;
            }
        }

        let root_motion_source = if self.do_root_motion {
            Some(clip.key)
        } else {
            None
        };

        self.calculate_pose(
            clip,
            skellington,
            Mat4::IDENTITY,
            Mat4::IDENTITY,
            root_motion_source,
            loops_crossed,
            root_motion_state,
        );
        true
    }

    pub fn update_blended(
        &mut self,
        skellington: &mut Bone,
        other_animation: &mut Animation,
        blend_factor: f32,
        dt: f32,
        clip: &AnimationClip,
        next_clip: &AnimationClip,
        root_motion_state: &mut RootMotionState,
        mask: Option<&[f32]>,
    ) -> bool {
        if let Some(hold_frame) = self.hold_frame {
            if self.current_segment.get() == hold_frame && self.do_hold {
                return false;
            }
        }

        let current_loops_crossed = self.advance_time(dt);
        let next_loops_crossed = other_animation.advance_time(dt);

        let skip = self.lod_skip;

        if skip > 0 {
            self.lod_counter = self.lod_counter.wrapping_add(1);

            if (self.lod_counter % (skip + 1)) != 0 {
                return false;
            }
        }

        self.calculate_pose_blended(
            skellington,
            Mat4::IDENTITY,
            Mat4::IDENTITY,
            other_animation,
            blend_factor,
            clip,
            next_clip,
            current_loops_crossed,
            next_loops_crossed,
            root_motion_state,
            mask,
        );
        true
    }
}

pub fn get_time_fraction(times: &[f32], dt: f32) -> (u32, f32) {
    let mut segment = 0;

    while segment + 1 < times.len() && dt > times[segment] {
        segment += 1;
    }
    segment = segment.min(times.len() - 1);

    if segment == 0 {
        return (0, 0.0); // avoid accessing times[-1]... maybe this isn't the best
    }

    let start = times[segment - 1];
    let end = times[segment];
    let frac = (dt - start) / (end - start);

    (segment as u32, frac)
}

//pub fn get_time_fraction(times: &[f32], dt: f32) -> (u32, f32) {
//    let mut segment = 0;
//
//    while dt > times[segment] {
//        segment += 1;
//    }
//
//    if segment == 0 {
//        return (0, 0.0); // avoid accessing times[-1]... maybe this isn't the best
//    }
//
//    let start = times[segment - 1];
//    let end = times[segment];
//    let frac = (dt - start) / (end - start);
//
//    (segment as u32, frac)
//}

#[cfg(test)]
mod tests {
    use super::Animation;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn spawned_clip_has_independent_playback() {
        let (_, animator, library, _) = crate::wgpu_backend::data_loader::import_bone_data(
            "resources/models/animated/Peasant1/mesh.txt",
            false,
            None,
        );
        let template = &animator.animations[&crate::enums_types::AnimationType::Idle];
        let mut clip = template.clone();
        assert!(!library.clips[&crate::enums_types::AnimationType::Idle]
            .tracks
            .is_empty());
        clip.advance_time(0.01);
        clip.current_segment.set(1);
        clip.current_pose[0] = glam::Mat4::ZERO;
        assert_eq!(template.current_time, 0.0);
        assert_eq!(template.current_segment.get(), 0);
        assert_ne!(template.current_pose[0], clip.current_pose[0]);
    }

    #[test]
    fn looping_time_preserves_remainder_and_reports_wrap() {
        let mut animation = Animation::default();
        animation.duration = 0.7;
        animation.current_time = 0.69;

        let loops_crossed = animation.advance_time(0.02);

        assert_eq!(loops_crossed, 1);
        assert!((animation.current_time - 0.01).abs() < 0.00001);
    }
}
