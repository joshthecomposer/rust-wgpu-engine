use super::{animator::Animator, skellington::Bone};
use crate::{enums_types::AnimationType, util::data_structure::HashMapGetPairMut};
use glam::{Mat4, Quat};

use AnimationType::{Freefall, Idle, Jump, Run};

#[derive(Clone, Debug, Default)]
pub struct UpperBodyLayer {
    pub disabled: bool,
    // Retain the last swing during the fade back to locomotion.
    swing: Option<AnimationType>,
    pub moving: bool,
    pub air_base: Option<AnimationType>,
    weight: f32,
    mask: Vec<f32>,
}

fn resolve_mask(
    bone: &Bone,
    inherited: f32,
    spine: &[usize],
    weights: &[f32; 3],
    mask: &mut [f32],
) {
    // Lower, intermediate and top spine weights. Descendants inherit the closest joint.
    let weight = spine
        .iter()
        .position(|&id| id == bone.id)
        .map_or(inherited, |i| {
            if i + 1 == spine.len() {
                weights[2]
            } else {
                weights[i.min(1)]
            }
        })
        .clamp(0.0, 1.0);
    mask[bone.id] = weight;
    for child in &bone.children {
        resolve_mask(child, weight, spine, weights, mask);
    }
}

// Share the bend across the spine. Each joint pivots around its animated
// position, and the arms and weapon inherit the accumulated rotation.
fn tilt_spine(bone: &mut Bone, skin: &mut [Mat4], spine: &[usize], turn: Quat, parent: Mat4) {
    let mut delta = parent;
    if spine.contains(&bone.id) {
        let pivot = bone.global_transform.w_axis.truncate();
        delta *= Mat4::from_rotation_translation(turn, pivot - turn * pivot);
    }
    if delta != Mat4::IDENTITY {
        bone.global_transform = delta * bone.global_transform;
        skin[bone.id] = bone.global_transform * bone.offset;
    }
    for child in &mut bone.children {
        tilt_spine(child, skin, spine, turn, delta);
    }
}

impl Animator {
    pub(super) fn apply_aim_pitch(&mut self, root: &mut Bone, spine: &[usize], pitch: f32) {
        self.aim_pitch = 0.0;
        if pitch == 0.0 || spine.is_empty() || !self.fresh_pose {
            return;
        }
        let shooting = |clip| {
            if self.animations[&clip].projectile_frame.is_some() {
                1.0
            } else {
                0.0
            }
        };
        let weight = if let Some(swing) = self.upper_body_layer.swing {
            shooting(swing) * self.upper_body_layer.weight
        } else {
            shooting(self.current_animation) * (1.0 - self.blend_factor)
                + shooting(self.next_animation) * self.blend_factor
        };
        if weight == 0.0 {
            return;
        }
        self.aim_pitch = pitch.clamp(-30_f32.to_radians(), 35_f32.to_radians()) * weight;
        // Model forward is +Z, so a negative X rotation raises the staff.
        let turn = Quat::from_rotation_x(-self.aim_pitch / spine.len() as f32);
        let pose = &mut self
            .animations
            .get_mut(&self.current_animation)
            .unwrap()
            .current_pose;
        tilt_spine(root, pose, spine, turn, Mat4::IDENTITY);
    }

    pub fn cancel_upper_body_layer(&mut self) {
        self.upper_body_layer.swing = None;
        self.upper_body_layer.air_base = None;
        self.upper_body_layer.weight = 0.0;
    }

    pub fn playing_upper_body_layer(&self) -> bool {
        self.upper_body_layer.swing == Some(self.next_animation)
    }

    pub fn start_upper_body_layer(
        &mut self,
        skeleton: &Bone,
        spine: &[usize],
        clip: AnimationType,
    ) -> bool {
        if matches!(clip, Run | Idle | Jump | Freefall)
            || spine.is_empty()
            || self.upper_body_layer.disabled
            || ![Run, Idle, clip]
                .iter()
                .all(|k| self.animations.contains_key(k))
        {
            return false;
        }
        let layer = &mut self.upper_body_layer;
        if layer.mask.is_empty() {
            let config = serde_json::from_str(include_str!("../../config/upper_body.json"))
                .expect("invalid upper body mask");
            layer
                .mask
                .resize(self.animations[&Run].current_pose.len(), 0.0);
            resolve_mask(skeleton, 0.0, spine, &config, &mut layer.mask);
        }
        layer.swing = Some(clip);
        layer.moving = true;
        true
    }

    // Keep the attack as the command/event target. The renderer reads the
    // combined pose from the locomotion clip, just like a normal crossfade.
    pub(super) fn update_upper_body_layer(
        &mut self,
        skeleton: &mut Bone,
        library: &super::animation::AnimationLibrary,
        dt: f32,
    ) -> bool {
        let layer = &mut self.upper_body_layer;
        let Some(clip) = layer.swing else {
            return false;
        };
        let step = dt / self.blend_time.max(0.0001);
        let base = match self.next_animation {
            target if target == clip => {
                layer.weight = (layer.weight + step).min(1.0);
                layer
                    .air_base
                    .unwrap_or(if layer.moving { Run } else { Idle })
            }
            Run | Idle | Jump | Freefall => {
                layer.weight = (layer.weight - step).max(0.0);
                self.next_animation
            }
            _ => {
                // Unmasked swings, dodges and forced reactions resume full-body playback.
                self.cancel_upper_body_layer();
                return false;
            }
        };
        self.current_animation = base;
        self.blend_factor = 0.0;
        if layer.weight == 0.0 && self.next_animation != clip {
            self.cancel_upper_body_layer();
            return false;
        }
        let (lower, swing) = self.animations.get_pair_mut(&base, &clip).unwrap();
        self.fresh_pose = lower.update_blended(
            skeleton,
            swing,
            layer.weight,
            dt,
            &library.clips[&base],
            &library.clips[&clip],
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
    use AnimationType::{OSBasic1, OSBasic2, OSBasic3};

    #[test]
    fn combat_tracks_movement_only_for_opted_in_weapons() {
        use crate::{
            command_buffer::{AnimOp, CommandBuffer},
            enums_types::{BufferedAction, CombatState, ControlState, PlayerController},
            input::InputState,
            state_machines::player::combat::combat_state_machine,
            util::constants::BASIC,
        };
        use winit::keyboard::KeyCode;

        let (mut rig, mut animator, library, _) =
            import_bone_data("resources/models/animated/Peasant1/mesh.txt", false, None);
        animator.set_current_animation(Run);
        let map: crate::config::weapon_anim_map::WeaponAnimMapHelper =
            serde_json::from_str(include_str!("../../config/weapon_anim_map.json")).unwrap();
        let mut axe = map.weapon_types["DoubleAxe"].clone();
        let mut sword = map.weapon_types["OrcSword"].clone();
        // Exercise both paths independently of the current gameplay settings.
        axe.do_upper_body_blend = true;
        sword.do_upper_body_blend = false;
        let mut ctrl = PlayerController::default();
        ctrl.control_state = ControlState::Combat;
        ctrl.combat_state = Some(CombatState::Basic);
        let mut input = InputState::new();
        let dt = 1.0 / 60.0;
        for clip in [OSBasic1, OSBasic2, OSBasic3] {
            assert_eq!(axe.layered_basic(), Some(clip));
            assert_eq!(sword.layered_basic(), None);
            axe.basic_chain.rotate_left(1);
            sword.basic_chain.rotate_left(1);
            let attack = animator.animations.get_mut(&clip).unwrap();
            attack.interrupt_frame = Some(if clip == OSBasic1 { 16 } else { 17 });
            attack.do_root_motion = true;
            assert!(animator.start_upper_body_layer(&rig, &library.rig.spine, clip));
            animator.set_next_animation(clip);
            let mut transitioned = false;
            for frame in 0..120 {
                let moving = frame != 1;
                input.keys_current.clear();
                if moving {
                    input.keys_current.insert(KeyCode::KeyW);
                }
                let mut cmds = CommandBuffer::default();
                let ready = animator.get_next_animation().unwrap().can_interrupt();
                if ready && clip != OSBasic3 {
                    ctrl.queued_action = Some(BufferedAction {
                        action: BASIC,
                        ttl: 0.21,
                    });
                }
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
                if ready {
                    if clip == OSBasic3 {
                        assert!(matches!(cmds.anim[0].op, AnimOp::SetNextAnimation(Run)));
                    } else {
                        assert!(
                            matches!(&cmds.anim[0].op, AnimOp::SetAnimFromString(s) if s == "basic")
                        );
                    }
                    transitioned = true;
                    break;
                }
                animator.update(&mut rig, &library, dt);
                assert_eq!(animator.current_animation, if moving { Run } else { Idle });
                assert_eq!(animator.next_animation, clip);
                assert!(animator.playing_upper_body_layer());
                assert!(animator.root_motion_state.active_source.is_none());
            }
            assert!(transitioned);
        }
        animator.set_next_animation(Run);
        animator.update(&mut rig, &library, dt);
        assert_eq!(animator.upper_body_layer.swing, Some(OSBasic3));
    }

    #[test]
    fn peasant_keeps_stride_and_sword_timing() {
        let (mut rig, mut animator, library, anchor) = import_bone_data(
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
        attack.reset_on_change = true;
        let dt = 1.0 / 60.0;
        animator.update(&mut rig, &library, 0.12);
        let mut run = animator.clone();
        let mut full = animator.clone();
        let mut legs = rig.clone();
        let mut body = rig.clone();
        full.upper_body_layer.disabled = true;
        assert!(!full.start_upper_body_layer(&body, &library.rig.spine, OSBasic1));
        full.set_next_animation(OSBasic1);
        assert!(animator.start_upper_body_layer(&rig, &library.rig.spine, OSBasic1));
        animator.set_next_animation(OSBasic1);
        let anchor = anchor.unwrap();
        let parent = library
            .bones
            .iter()
            .position(|bone| bone.name == "Lowerarm_R")
            .unwrap();
        let local_weapon = |s: &Bone| {
            s.global_transform_by_id(parent).unwrap().inverse()
                * s.global_transform_by_id(anchor).unwrap()
        };
        let mut saw_hit = false;
        for _ in 0..120 {
            animator.update(&mut rig, &library, dt);
            run.update(&mut legs, &library, dt);
            full.update(&mut body, &library, dt);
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
            animator.update(&mut rig, &library, dt);
            run.update(&mut legs, &library, dt);
        }
        assert!(animator.upper_body_layer.swing.is_none());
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
