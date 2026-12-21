use super::{animator::Animator, skellington::Bone};
use crate::{enums_types::AnimationType, util::data_structure::HashMapGetPairMut};
use std::collections::HashMap;
use AnimationType::{Idle, OSBasic1, Run};

#[derive(Clone, Debug, Default)]
pub struct RunningStrike {
    pub disabled: bool,
    pub active: bool,
    pub moving: bool,
    weight: f32,
    mask: Vec<f32>,
}

fn resolve_mask(bone: &Bone, inherited: f32, config: &HashMap<String, f32>, mask: &mut [f32]) {
    let weight = config
        .get(&bone.name)
        .copied()
        .unwrap_or(inherited)
        .clamp(0.0, 1.0);
    mask[bone.id] = weight;
    for child in &bone.children {
        resolve_mask(child, weight, config, mask);
    }
}

impl Animator {
    pub fn cancel_running_strike(&mut self) {
        self.running_strike.active = false;
        self.running_strike.weight = 0.0;
    }

    pub fn running_strike_configured(&self) -> bool {
        self.animations
            .get(&OSBasic1)
            .is_some_and(|a| a.do_upper_body_blend)
    }

    pub fn start_running_strike(&mut self, skeleton: &Bone) -> bool {
        if !self.running_strike_configured()
            || self.running_strike.disabled
            || ![Run, Idle].iter().all(|k| self.animations.contains_key(k))
        {
            return false;
        }
        let layer = &mut self.running_strike;
        if layer.mask.is_empty() {
            let config = serde_json::from_str(include_str!("../../config/peasant_upper_body.json"))
                .expect("invalid Peasant upper body mask");
            layer
                .mask
                .resize(self.animations[&Run].current_pose.len(), 0.0);
            resolve_mask(skeleton, 0.0, &config, &mut layer.mask);
        }
        layer.active = true;
        layer.moving = true;
        true
    }

    // Keep the attack as the command/event target. The renderer reads the
    // combined pose from the locomotion clip, just like a normal crossfade.
    pub(super) fn update_running_strike(&mut self, skeleton: &mut Bone, dt: f32) -> bool {
        let layer = &mut self.running_strike;
        if !layer.active {
            return false;
        }
        let step = dt / self.blend_time.max(0.0001);
        let base = match self.next_animation {
            OSBasic1 => {
                layer.weight = (layer.weight + step).min(1.0);
                if layer.moving {
                    Run
                } else {
                    Idle
                }
            }
            Run | Idle => {
                layer.weight = (layer.weight - step).max(0.0);
                self.next_animation
            }
            _ => {
                // Combos, dodges and forced reactions resume full-body playback.
                self.cancel_running_strike();
                return false;
            }
        };
        self.current_animation = base;
        self.blend_factor = 0.0;
        if layer.weight == 0.0 && self.next_animation != OSBasic1 {
            layer.active = false;
            return false;
        }
        let (lower, swing) = self.animations.get_pair_mut(&base, &OSBasic1).unwrap();
        lower.update_blended(
            skeleton,
            swing,
            layer.weight,
            dt,
            base,
            OSBasic1,
            &mut self.root_motion_state,
            Some(&layer.mask),
        );
        true
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::wgpu_backend::data_loader::import_bone_data;

    #[test]
    fn combat_tracks_movement_only_for_the_layered_opener() {
        use crate::{
            command_buffer::CommandBuffer,
            enums_types::{CombatState, ControlState, PlayerController},
            input::InputState,
            state_machines::player::combat::combat_state_machine,
        };
        use winit::keyboard::KeyCode;

        let (mut rig, mut animator, _, _) =
            import_bone_data("resources/models/animated/Peasant1/mesh.txt", false, None);
        animator.set_current_animation(Run);
        animator
            .animations
            .get_mut(&OSBasic1)
            .unwrap()
            .interrupt_frame = Some(16);
        assert!(!animator.start_running_strike(&rig));
        animator
            .animations
            .get_mut(&OSBasic1)
            .unwrap()
            .do_upper_body_blend = true;
        let mut ctrl = PlayerController::default();
        ctrl.control_state = ControlState::Combat;
        ctrl.combat_state = Some(CombatState::Basic);
        let mut input = InputState::new();
        let dt = 1.0 / 60.0;
        assert!(animator.start_running_strike(&rig));
        animator.set_next_animation(OSBasic1);
        for moving in [true, false, true] {
            input.keys_current.clear();
            if moving {
                input.keys_current.insert(KeyCode::KeyW);
            }
            let mut cmds = CommandBuffer::default();
            combat_state_machine(
                &mut ctrl,
                &mut cmds,
                1,
                2,
                &mut Default::default(),
                &Default::default(),
                &input,
                &mut animator,
                dt,
            );
            assert_eq!(cmds.loco.len(), 1);
            assert!(cmds.loco[0].allow_trans);
            assert_eq!(!cmds.loco[0].intent.is_zero(), moving);
            animator.update(&mut rig, dt);
            assert_eq!(animator.current_animation, if moving { Run } else { Idle });
            assert_eq!(animator.next_animation, OSBasic1);
        }
        animator.set_next_animation(AnimationType::OSBasic2);
        animator.update(&mut rig, dt);
        assert!(!animator.running_strike.active);
    }

    #[test]
    fn peasant_keeps_stride_and_sword_timing() {
        let (mut rig, mut animator, _, anchor) = import_bone_data(
            "resources/models/animated/Peasant1/mesh.txt",
            false,
            Some("RH_WeapAnchor"),
        );
        animator.root_motion_state.root_bone = "Root".into();
        animator.set_current_animation(Run);
        // Match the animation properties applied by EntityManager after import.
        animator.animations.get_mut(&Run).unwrap().reset_on_change = false;
        let attack = animator.animations.get_mut(&OSBasic1).unwrap();
        attack.do_root_motion = true;
        attack.do_upper_body_blend = true;
        attack.reset_on_change = true;
        let dt = 1.0 / 60.0;
        animator.update(&mut rig, 0.12);
        let mut run = animator.clone();
        let mut full = animator.clone();
        let mut legs = rig.clone();
        let mut body = rig.clone();
        full.running_strike.disabled = true;
        assert!(!full.start_running_strike(&body));
        full.set_next_animation(OSBasic1);
        assert!(animator.start_running_strike(&rig));
        animator.set_next_animation(OSBasic1);
        let anchor = anchor.unwrap();
        let parent = animator.animations[&Run]
            .model_animation_join
            .iter()
            .position(|bone| bone.name == "Lowerarm_R")
            .unwrap();
        let local_weapon = |s: &Bone| {
            s.global_transform_by_id(parent).unwrap().inverse()
                * s.global_transform_by_id(anchor).unwrap()
        };
        let mut saw_hit = false;
        for _ in 0..120 {
            animator.update(&mut rig, dt);
            run.update(&mut legs, dt);
            full.update(&mut body, dt);
            assert_eq!(animator.root_motion_state.active_source, None);
            for bone in &rig.children {
                if bone.name.starts_with("Thigh") {
                    assert!(bone
                        .global_transform
                        .abs_diff_eq(legs.global_transform_by_id(bone.id).unwrap(), 1e-4));
                }
            }
            let segment = animator.get_next_animation().unwrap().current_segment.get();
            assert_eq!(
                segment,
                full.get_next_animation().unwrap().current_segment.get()
            );
            if (8..=15).contains(&segment) {
                saw_hit = true;
                assert!(local_weapon(&rig).abs_diff_eq(local_weapon(&body), 1e-4));
            }
            if segment >= 16 {
                break;
            }
        }
        assert!(saw_hit);
        animator.set_next_animation(Run);
        for _ in 0..12 {
            animator.update(&mut rig, dt);
            run.update(&mut legs, dt);
        }
        assert!(!animator.running_strike.active);
        assert_eq!(
            animator.animations[&Run].current_time,
            run.animations[&Run].current_time
        );
        assert!(rig
            .global_transform_by_id(anchor)
            .unwrap()
            .abs_diff_eq(legs.global_transform_by_id(anchor).unwrap(), 1e-4));
    }
}
