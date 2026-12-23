#![allow(clippy::useless_vec)]
use core::f32;
use std::collections::HashMap;

use glam::Vec3;

use crate::{
    animation::{animation::Animation, skellington::Bone},
    enums_types::AnimationType,
    util::data_structure::HashMapGetPairMut,
};

#[derive(Debug, Clone)]
pub struct Animator {
    pub(super) fresh_pose: bool,
    pub aim_pitch: f32,
    pub(super) foot_ik: super::foot_ik::State,
    pub upper_body_layer: super::upper_body_layer::UpperBodyLayer,
    pub current_animation: AnimationType,
    pub next_animation: AnimationType,
    pub animations: HashMap<AnimationType, Animation>,
    pub blend_factor: f32,
    pub blend_time: f32,
    pub root_motion_state: RootMotionState,
}

impl Animator {
    pub fn new() -> Self {
        Self {
            fresh_pose: false,
            aim_pitch: 0.0,
            foot_ik: Default::default(),
            upper_body_layer: Default::default(),
            current_animation: AnimationType::Idle,
            next_animation: AnimationType::Idle,
            animations: HashMap::new(),
            blend_factor: 0.0,
            blend_time: 0.14,
            root_motion_state: RootMotionState {
                root_bone: "".to_string(),
                last_root_pos: None,
                frame_root_delta: Vec3::ZERO,
                active_source: None,
            },
        }
    }

    pub fn in_hitstun(&self) -> bool {
        self.next_animation == AnimationType::Stagger
            && self
                .get_next_animation()
                .is_some_and(|clip| !clip.can_interrupt())
    }

    pub fn get_current_animation(&self) -> Option<&Animation> {
        self.animations.get(&self.current_animation)
    }

    pub fn get_next_animation(&self) -> Option<&Animation> {
        self.animations.get(&self.next_animation)
    }

    pub fn set_current_animation(&mut self, input: AnimationType) {
        if self.current_animation == input && self.next_animation == input {
            return;
        }

        self.current_animation = input.clone();
        self.next_animation = input;
        self.blend_factor = 0.0;
        self.root_motion_state.use_source(None);
    }

    pub fn set_next_animation(&mut self, input: AnimationType) {
        if !self.animations.contains_key(&input) {
            println!(
                "WARNING: passed in an animation that wasn't found: {}",
                &input
            );

            self.next_animation = self.current_animation.clone();
            self.blend_factor = 0.0;
            self.root_motion_state.use_source(None);
            return;
        }

        if self.next_animation == input {
            return;
        }

        self.next_animation = input.clone();
        self.blend_factor = 0.0;

        // New target clip means any previous root-bone position belongs to
        // a different animation source and must not be compared.
        self.root_motion_state.use_source(None);

        // Returning from an attack to an already playing jump must keep its clock.
        if self.upper_body_layer.air_base != Some(input) {
            self.reset_clip_on_change(input);
        }
    }

    pub fn reset_clip_on_change(&mut self, input: AnimationType) {
        if let Some(anim) = self.animations.get_mut(&input) {
            if anim.reset_on_change {
                anim.current_time = 0.0;
                if input == AnimationType::Jump {
                    anim.current_segment.set(0);
                }
            }
        }
    }

    pub fn update(
        &mut self,
        skellington: &mut Bone,
        library: &super::animation::AnimationLibrary,
        dt: f32,
    ) {
        self.fresh_pose = false;
        self.root_motion_state.begin_frame();
        if self.update_upper_body_layer(skellington, library, dt) {
            return;
        }

        if self.current_animation == AnimationType::Death {
            if let Some(anim) = self.animations.get(&AnimationType::Death) {
                if anim.current_time >= anim.duration {
                    return;
                }
            }
        }

        if self.current_animation != self.next_animation {
            self.blend_factor += dt / self.blend_time.max(0.0001);

            if self.blend_factor >= 1.0 {
                self.finish_blend();
            }
        }

        let curr_key = self.current_animation.clone();
        let next_key = self.next_animation.clone();

        if curr_key != next_key {
            if let Some((current, next)) = self.animations.get_pair_mut(&curr_key, &next_key) {
                self.fresh_pose = current.update_blended(
                    skellington,
                    next,
                    self.blend_factor,
                    dt,
                    &library.clips[&curr_key],
                    &library.clips[&next_key],
                    &mut self.root_motion_state,
                    None,
                );
            }
        } else if let Some(current) = self.animations.get_mut(&curr_key) {
            self.fresh_pose = current.update_single(
                skellington,
                dt,
                &library.clips[&curr_key],
                &mut self.root_motion_state,
            );
        }
    }

    fn finish_blend(&mut self) {
        self.blend_factor = 0.0;
        self.current_animation = self.next_animation.clone();

        let source = self
            .animations
            .get(&self.current_animation)
            .and_then(|anim| {
                if anim.do_root_motion {
                    Some(self.current_animation.clone())
                } else {
                    None
                }
            });

        // If the incoming animation was already the active root-motion source
        // during the blend, this preserves tracking. If not, it resets safely.
        self.root_motion_state.use_source(source);
    }
}

#[derive(Debug, Clone)]
pub struct RootMotionState {
    pub root_bone: String,
    pub last_root_pos: Option<Vec3>,
    pub frame_root_delta: Vec3,
    pub active_source: Option<AnimationType>,
}

impl RootMotionState {
    pub fn begin_frame(&mut self) {
        self.frame_root_delta = Vec3::ZERO;
    }

    pub fn reset_tracking(&mut self) {
        self.last_root_pos = None;
        self.frame_root_delta = Vec3::ZERO;
    }

    pub fn use_source(&mut self, source: Option<AnimationType>) {
        if self.active_source != source {
            self.active_source = source;
            self.reset_tracking();
        }
    }

    pub fn sample_root(
        &mut self,
        authored_root_pos: Vec3,
        loop_displacement: Vec3,
        loops_crossed: u32,
    ) {
        if let Some(last) = self.last_root_pos {
            // Root tracks restart at their authored first position when a clip
            // loops. Add one full clip displacement per crossed loop so the
            // sampled position remains continuous across that wrap.
            let unwrapped_root_pos = authored_root_pos + loop_displacement * loops_crossed as f32;
            let mut delta = unwrapped_root_pos - last;
            if self.active_source != Some(AnimationType::Lunge) {
                delta.y = 0.0;
            }
            self.frame_root_delta += delta;
        }

        self.last_root_pos = Some(authored_root_pos);
    }
}

#[cfg(test)]
mod tests {
    use super::RootMotionState;
    use glam::Vec3;

    #[test]
    fn root_motion_delta_stays_continuous_across_loop() {
        let mut state = RootMotionState {
            root_bone: "root".to_string(),
            last_root_pos: None,
            frame_root_delta: Vec3::ZERO,
            active_source: None,
        };
        let cycle_displacement = Vec3::new(0.0, 0.0, 10.0);

        state.sample_root(Vec3::ZERO, cycle_displacement, 0);
        state.begin_frame();
        state.sample_root(Vec3::new(0.0, 2.0, 9.0), cycle_displacement, 0);
        assert_eq!(state.frame_root_delta, Vec3::new(0.0, 0.0, 9.0));

        state.begin_frame();
        state.sample_root(Vec3::new(0.0, 3.0, 1.0), cycle_displacement, 1);
        assert_eq!(state.frame_root_delta, Vec3::new(0.0, 0.0, 2.0));
    }
}
