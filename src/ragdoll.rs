use crate::{
    animation::{
        humanoid::{HumanoidRig, Role},
        skellington::Bone,
    },
    command_buffer::{CommandBuffer, PartCmd, PartKind, SoundCmd, SoundKind},
    entity_manager::{glam_to_nalgebra_quat, EntityManager},
    enums_types::{LifeState, SoundType},
    physics::PhysicsState,
    util::constants::{GROUP_PLAYER, GROUP_RAGDOLL, GROUP_TERRAIN},
};
use glam::{Mat4, Quat, Vec3};
use rapier3d::prelude::*;

#[derive(Debug, Default)]
pub struct Definition {
    head: Option<usize>,
    parts: Vec<Part>,
    // Indexed by skinning ID, including sockets and other unsimulated bones.
    owners: Vec<usize>,
}

#[derive(Debug)]
struct Part {
    bone: usize,
    shape: SharedShape,
    mass: f32,
    parent: Option<(usize, JointProfile, SphericalJoint)>,
}

const AXES: [JointAxis; 3] = [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ];

#[derive(Clone, Copy, Debug)]
struct JointProfile {
    // Radians in the parent body's bind-space axes.
    min: Vec3,
    rest: Vec3,
    max: Vec3,
    stiffness: f32,
    torque: f32,
}

impl JointProfile {
    fn joint(self) -> SphericalJoint {
        let mut joint = SphericalJointBuilder::new().build();
        for (i, axis) in AXES.into_iter().enumerate() {
            joint.set_limits(axis, [self.min[i], self.max[i]]);
            joint.set_motor_max_force(axis, self.torque);
        }
        joint
    }

    fn for_bone(role: Role, side: f32) -> Self {
        // Each row is [minimum, relaxed, maximum] in degrees. The humanoid
        // bind pose faces +Z with arms extended along +/-X.
        let (x, y, z, stiffness, torque) = if role == Role::Calf {
            ([-6., 32., 135.], [-9., 0., 9.], [-6., 0., 6.], 21., 12.)
        } else if role == Role::Forearm {
            (
                [-25., 0., 25.],
                [5. * side, -48. * side, -140. * side],
                [-16., 0., 16.],
                18.,
                5.,
            )
        } else if role == Role::Thigh {
            (
                [-75., -15., 25.],
                [-20., 0., 20.],
                [-10. * side, 3. * side, 25. * side],
                35.,
                30.,
            )
        } else if role == Role::Shoulder {
            (
                [-10., 0., 10.],
                [-18. * side, -5. * side, 12. * side],
                [-12. * side, 0., 18. * side],
                55.,
                9.,
            )
        } else if role == Role::UpperArm {
            (
                [-82., 0., 82.],
                [-95. * side, -16. * side, 55. * side],
                [-100. * side, -65. * side, 78. * side],
                14.,
                9.,
            )
        } else if role == Role::Spine {
            ([-12., 4., 19.], [-16., 0., 16.], [-11., 0., 11.], 75., 32.)
        } else if matches!(role, Role::Neck | Role::Head) {
            ([-28., 8., 36.], [-42., 0., 42.], [-24., 0., 24.], 36., 8.)
        } else {
            ([-45., 0., 45.], [-35., 0., 35.], [-40., 0., 40.], 25., 10.)
        };
        let radians = |i: usize| Vec3::new(x[i], y[i], z[i]) * std::f32::consts::PI / 180.;
        Self {
            min: radians(0).min(radians(2)),
            rest: radians(1),
            max: radians(0).max(radians(2)),
            stiffness,
            torque,
        }
    }
}

struct JointDrive {
    handle: ImpulseJointHandle,
    profile: JointProfile,
    initial: Vec3,
}

// Rapier measures each spherical limit as twice the arcsine of the
// corresponding component of the shortest relative quaternion.
fn angles(frame: &Rotation<f32>, child: &RigidBody) -> Vec3 {
    let q = frame.inverse() * child.rotation();
    let v = q.coords;
    let sign = if v.w < 0. { -1. } else { 1. };
    Vec3::new(v.x, v.y, v.z).map(|x| 2. * (sign * x).clamp(-1., 1.).asin())
}

pub fn apply_joint_resistance(em: &EntityManager, ps: &mut PhysicsState) {
    for entry in em.ragdolls.iter() {
        let active = entry.value();
        // Attacks can start beyond the normal limits. Ease those stops in
        // instead of letting the solver snap the body on its first step.
        let settle = if active.is_corpse() { 0.45 } else { 0.18 };
        let grace = (1. - active.age / settle).max(0.).powi(2);
        for drive in &active.drives {
            let Some(joint) = ps.impulse_joint_set.get_mut(drive.handle, false) else {
                continue;
            };
            let a = &ps.rigid_body_set[joint.body1];
            let b = &ps.rigid_body_set[joint.body2];
            let frame = a.rotation() * joint.data.local_frame1.rotation;
            let angle = angles(&frame, b);
            let speed = frame.inverse_transform_vector(&(b.angvel() - a.angvel()));
            let p = drive.profile;
            for (i, axis) in AXES.into_iter().enumerate() {
                let lo = p.min[i];
                let hi = p.max[i];
                joint.data.set_limits(
                    axis,
                    [
                        lo + (drive.initial[i] - lo).min(0.) * grace,
                        hi + (drive.initial[i] - hi).max(0.) * grace,
                    ],
                );
                // Brake only motion toward the approaching stop. A weak
                // spring remains active throughout the range, even at rest.
                let distance = if speed[i] > 0. {
                    hi - angle[i]
                } else {
                    angle[i] - lo
                };
                let band = ((hi - lo) * 0.25).min(0.55);
                let proximity = (1. - distance / band).clamp(0., 1.);
                let damping = 1.25 * p.stiffness.sqrt() + 42. * proximity.powi(2);
                joint
                    .data
                    .set_motor_position(axis, p.rest[i], p.stiffness, damping);
            }
        }
    }
}

impl Definition {
    pub fn severed_model(
        &self,
        device: &wgpu::Device,
        model: &crate::wgpu_backend::model::Model,
    ) -> Option<crate::wgpu_backend::model::Model> {
        let head = self.head?;
        let parent = self.parts[head].parent.as_ref()?.0;
        crate::wgpu_backend::mesh_slice::split_skin(
            device,
            model,
            self.parts[head].bone as i32,
            self.parts[parent].bone as i32,
            |id| self.owners.get(id as usize) == Some(&head),
        )
    }

    pub fn crawler(root: &Bone, scale: Vec3) -> Self {
        // The body and mouth travel with the shell. Each leg has three
        // articulated segments and an end bone carried by the last segment.
        let mut def = Self::default();
        def.parts.push(Part {
            bone: root.id,
            shape: SharedShape::capsule(
                (Vec3::new(0., 0.37, -0.28) * scale).into(),
                (Vec3::new(0., 0.37, 0.28) * scale).into(),
                0.29 * scale.x,
            ),
            mass: 15.0,
            parent: None,
        });
        def.owners.resize(root.id + 1, 0);
        for child in &root.children {
            def.crawler_segment(child, scale, 0, Quat::IDENTITY);
        }
        def
    }

    fn crawler_segment(&mut self, bone: &Bone, scale: Vec3, parent: usize, parent_rest: Quat) {
        self.owners.resize(self.owners.len().max(bone.id + 1), 0);
        self.owners[bone.id] = parent;
        let Some(tip) = bone.children.first() else {
            return;
        };
        let origin = bone.offset.inverse().w_axis.truncate();
        let end = (tip.offset.inverse().w_axis.truncate() - origin) * scale;
        // Sweep the hips toward the center, wrap the knees around the
        // shell and draw the tips underneath instead of bracing on them.
        let side = origin.x.signum();
        let front = origin.z.signum();
        let (direction, stiffness, torque) = match bone.name.split('.').next().unwrap() {
            "LegFront_1" => (Vec3::new(0.04 * side, 0.12, -0.20), 680., 54.),
            "LegBack_1" => (Vec3::new(0.04 * side, 0.11, 0.11), 680., 54.),
            "LegFront_2" => (Vec3::new(0.07 * side, 0.21, 0.31), 520., 36.),
            "LegBack_2" => (Vec3::new(0.05 * side, 0.11, -0.16), 520., 36.),
            "LegFront_3" | "LegBack_3" => (Vec3::new(-0.8 * side, -1.35, -front), 760., 27.),
            _ => return,
        };
        // Rapier drives each joint relative to its already curled parent.
        let bend = Quat::from_rotation_arc(
            end.normalize(),
            parent_rest.inverse() * direction.normalize(),
        );
        // Make the folded rotation neutral so even a deep bend has a small,
        // symmetric range of motion in the joint's own axes.
        let slack = Vec3::splat(4_f32.to_radians());
        let profile = JointProfile {
            min: -slack,
            rest: Vec3::ZERO,
            max: slack,
            stiffness,
            torque,
        };
        let mut joint = profile.joint();
        joint.set_local_frame1(Isometry::from_parts(
            Translation::identity(),
            glam_to_nalgebra_quat(bend),
        ));
        let index = self.parts.len();
        self.owners[bone.id] = index;
        self.parts.push(Part {
            bone: bone.id,
            shape: SharedShape::capsule((end * 0.15).into(), (end * 0.85).into(), 0.045 * scale.x),
            mass: 0.8,
            parent: Some((parent, profile, joint)),
        });
        self.crawler_segment(tip, scale, index, parent_rest * bend);
    }

    pub fn build(root: &Bone, scale: Vec3, rig: &HumanoidRig) -> Self {
        let mut def = Self::default();
        def.visit(root, scale, None, rig);
        def
    }

    fn visit(&mut self, bone: &Bone, scale: Vec3, parent: Option<usize>, rig: &HumanoidRig) {
        let role = rig.role(bone);
        let helper = matches!(role, Role::Helper | Role::Hand | Role::Foot);
        let head = role == Role::Head || (role == Role::Neck && bone.children.is_empty());
        let torso = parent.is_none() || matches!(role, Role::Pelvis | Role::Spine);
        // Offset is inverse bind. Keep shapes in model axes relative to the joint.
        let origin = bone.offset.inverse().w_axis.truncate();
        let end = bone
            .children
            .iter()
            .find(|c| rig.role(c) == Role::Spine)
            .or_else(|| bone.children.first())
            .map_or(Vec3::ZERO, |c| {
                (c.offset.inverse().w_axis.truncate() - origin) * scale
            });
        let length = end.length();
        let owner = if parent.is_none() || head || (!helper && length > 0.06 && length.is_finite())
        {
            let index = self.parts.len();
            if head && parent.is_some() {
                self.head = Some(index);
            }
            let shape = if head || length < 0.06 || !length.is_finite() {
                if head && role == Role::Neck {
                    SharedShape::capsule([0., 0.04, 0.].into(), [0., 0.16, 0.].into(), 0.105)
                } else {
                    SharedShape::ball(0.13)
                }
            } else {
                let radius = if torso {
                    0.125
                } else {
                    (length * 0.2).clamp(0.045, 0.095)
                };
                SharedShape::capsule(
                    (end * 0.15).to_array().into(),
                    (end * 0.85).to_array().into(),
                    radius,
                )
            };
            let parent = parent.map(|p| {
                let profile = JointProfile::for_bone(role, origin.x.signum());
                (p, profile, profile.joint())
            });
            self.parts.push(Part {
                bone: bone.id,
                shape,
                mass: if torso {
                    7.0
                } else if head {
                    4.0
                } else if role == Role::Thigh {
                    6.0
                } else if matches!(role, Role::UpperArm | Role::Forearm) {
                    1.6
                } else {
                    3.0
                },
                parent,
            });
            index
        } else {
            parent.unwrap()
        };
        if self.owners.len() <= bone.id {
            self.owners.resize(bone.id + 1, 0);
        }
        self.owners[bone.id] = owner;
        for child in &bone.children {
            self.visit(child, scale, Some(owner), rig);
        }
    }
}

pub struct Active {
    pub head_detached: bool,
    age: f32,
    // A live tumble borrows the character capsule as body zero.
    corpse_lifetime: Option<f32>,
    bodies: Vec<RigidBodyHandle>,
    drives: Vec<JointDrive>,
    bindings: Vec<(usize, Mat4)>,
    world: Mat4,
    inverse: Mat4,
}

fn matrix(body: &RigidBody) -> Mat4 {
    let q = body.rotation().coords;
    Mat4::from_rotation_translation(
        Quat::from_xyzw(q.x, q.y, q.z, q.w),
        Vec3::from_slice(body.translation().as_slice()),
    )
}

impl Active {
    pub fn is_corpse(&self) -> bool {
        self.corpse_lifetime.is_some()
    }

    pub fn remove(self, ps: &mut PhysicsState) {
        let first_owned = usize::from(!self.is_corpse());
        for body in self.bodies.into_iter().skip(first_owned) {
            ps.rigid_body_set.remove(
                body,
                &mut ps.island_manager,
                &mut ps.collider_set,
                &mut ps.impulse_joint_set,
                &mut ps.multibody_joint_set,
                true,
            );
        }
    }

    fn bind(&mut self, bone: &Bone, def: &Definition, ps: &PhysicsState) {
        let owner = def.owners[bone.id];
        let local = matrix(&ps.rigid_body_set[self.bodies[owner]]).inverse()
            * self.world
            * bone.global_transform;
        self.bindings[bone.id] = (owner, local);
        for child in &bone.children {
            self.bind(child, def, ps);
        }
    }

    fn pose(&self, bone: &mut Bone, ps: &PhysicsState, skin: &mut [Mat4]) {
        let (owner, local) = self.bindings[bone.id];
        bone.global_transform =
            self.inverse * matrix(&ps.rigid_body_set[self.bodies[owner]]) * local;
        skin[bone.id] = bone.global_transform * bone.offset;
        for child in &mut bone.children {
            self.pose(child, ps, skin);
        }
    }
}

pub fn activate(
    em: &mut EntityManager,
    assets: &crate::world::WorldAssets,
    ps: &mut PhysicsState,
    cmds: &mut CommandBuffer,
    lifetime: f32,
) {
    while let Some(id) = em.pending_deaths.pop() {
        // A lethal hit during recovery replaces the temporary joints.
        if let Some(active) = em.ragdolls.remove(id) {
            active.remove(ps);
        }
        // Release both hands before the item system enables dropped-item physics.
        em.drop_active_items(id);
        let Some(template) = em
            .model_ids
            .get(id)
            .and_then(|model| assets.model(*model).animation.as_ref())
        else {
            em.entity_trashcan.push(id);
            continue;
        };
        if let Some(c) = em.enemy_controllers.get_mut(id) {
            c.life_state = LifeState::Dead;
        }
        if let Some(c) = em.player_controllers.get_mut(id) {
            c.life_state = LifeState::Dead;
        }
        let t = em.transforms.get(id).unwrap();
        let root = em.skellingtons.get(id).unwrap();
        let world = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.position);
        if lifetime <= 0.0 {
            despawn_effects(cmds, root, world);
            em.entity_trashcan.push(id);
            continue;
        }
        start(em, ps, id, template, Some(lifetime));
    }
}

pub fn start_tumble(
    em: &mut EntityManager,
    ps: &mut PhysicsState,
    id: usize,
    assets: &crate::world::WorldAssets,
) {
    let template = assets.animation(*em.model_ids.get(id).unwrap());
    start(em, ps, id, template, None);
}

fn start(
    em: &mut EntityManager,
    ps: &mut PhysicsState,
    id: usize,
    template: &crate::world::AnimationTemplate,
    corpse_lifetime: Option<f32>,
) {
    let t = em.transforms.get(id).unwrap();
    let root = em.skellingtons.get(id).unwrap();
    let world = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.position);
    let def = &template.ragdoll;
    let tumble = corpse_lifetime.is_none();
    let head_velocity = em
        .enemy_controllers
        .get(id)
        .and_then(|enemy| enemy.severed_head_velocity)
        .filter(|_| !tumble && template.severed_model.is_some());
    let mut active = Active {
        head_detached: head_velocity.is_some(),
        age: 0.0,
        corpse_lifetime,
        drives: Vec::with_capacity(def.parts.len()),
        bodies: Vec::with_capacity(def.parts.len()),
        bindings: vec![(0, Mat4::IDENTITY); def.owners.len()],
        world,
        inverse: world.inverse(),
    };
    let mut velocity = Vector::zeros();
    if let Some(handle) = em.physics_handles.get(id) {
        let body = &mut ps.rigid_body_set[handle.rigid_body];
        velocity = *body.linvel();
        if tumble {
            active.bodies.push(handle.rigid_body);
        } else {
            body.set_enabled(false);
        }
    }
    let animator = em.animators.get(id).unwrap();
    let pose = &animator.get_current_animation().unwrap().current_pose;
    for (index, part) in def.parts.iter().enumerate().skip(active.bodies.len()) {
        let pos = world.transform_point3(
            root.global_transform_by_id(part.bone)
                .unwrap()
                .w_axis
                .truncate(),
        );
        let rot = t.rotation
            * pose[part.bone]
                .to_scale_rotation_translation()
                .1
                .normalize();
        // The borrowed root already carries the post-impact spin.
        if tumble {
            velocity = ps.rigid_body_set[active.bodies[0]].velocity_at_point(&pos.into());
        }
        let body = RigidBodyBuilder::dynamic()
            .translation(pos.to_array().into())
            .linvel(velocity)
            .angular_damping(3.0)
            .linear_damping(0.4)
            .additional_solver_iterations(6)
            .build();
        let handle = ps.rigid_body_set.insert(body);
        ps.rigid_body_set[handle].set_rotation(glam_to_nalgebra_quat(rot), true);
        let collider = ColliderBuilder::new(part.shape.clone())
            .mass(part.mass)
            .collision_groups(InteractionGroups::new(
                GROUP_RAGDOLL.into(),
                // The shell carries rolling contacts. Tucked legs must not
                // catch on terrain and lever the crawler back onto its feet.
                if tumble {
                    0
                } else {
                    GROUP_TERRAIN | GROUP_PLAYER
                }
                .into(),
            ))
            .build();
        ps.collider_set
            .insert_with_parent(collider, handle, &mut ps.rigid_body_set);
        if let Some(kick) = head_velocity.filter(|_| def.head == Some(index)) {
            let body = &mut ps.rigid_body_set[handle];
            body.set_linvel(velocity + Vector::new(kick.x, kick.y, kick.z), true);
            body.set_angvel(Vector::new(kick.z, 0.0, -kick.x) * 3.0, true);
        } else if let Some((p, profile, mut joint)) = part.parent {
            let parent = active.bodies[p];
            let a = &ps.rigid_body_set[parent];
            let b = &ps.rigid_body_set[handle];
            // Only the anchor follows the animated pose. Using its rotation
            // here would make the death frame the joint's neutral posture.
            let anchor = a
                .position()
                .inverse_transform_point(&(*b.translation()).into());
            joint.set_local_anchor1(anchor);
            let frame = a.rotation() * joint.local_frame1().rotation;
            active.drives.push(JointDrive {
                handle: ps.impulse_joint_set.insert(parent, handle, joint, true),
                profile,
                initial: angles(&frame, b),
            });
        }
        active.bodies.push(handle);
    }
    active.bind(root, def, ps);
    em.ragdolls.insert(id, active);
}

pub fn update(em: &mut EntityManager, ps: &PhysicsState, cmds: &mut CommandBuffer, dt: f32) {
    for entry in em.ragdolls.iter_mut() {
        let id = entry.key();
        let active = entry.value_mut();
        if active
            .corpse_lifetime
            .is_some_and(|limit| active.age >= limit)
        {
            continue;
        }
        if !active.is_corpse() {
            let t = em.transforms.get(id).unwrap();
            active.inverse =
                Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.position).inverse();
        }
        let root = em.skellingtons.get_mut(id).unwrap();
        let animator = em.animators.get_mut(id).unwrap();
        let clip = animator
            .animations
            .get_mut(&animator.current_animation)
            .unwrap();
        active.pose(root, ps, &mut clip.current_pose);
        active.age += dt;
        if active
            .corpse_lifetime
            .is_some_and(|limit| active.age >= limit)
        {
            despawn_effects(cmds, root, active.world);
            em.entity_trashcan.push(id);
        }
    }
}

fn despawn_effects(cmds: &mut CommandBuffer, root: &Bone, world: Mat4) {
    let position = world.transform_point3(root.global_transform.w_axis.truncate());
    cmds.sound.push(SoundCmd {
        kind: SoundKind::Sound3d(SoundType::Bloop, position),
    });
    let mut stack: Vec<_> = root.children.iter().collect();
    while let Some(bone) = stack.pop() {
        let pos = world.transform_point3(bone.global_transform.w_axis.truncate());
        cmds.particles.push(PartCmd {
            name: "BodyPoof".into(),
            kind: PartKind::WorldOrigin(pos),
            direction: Vec3::Y,
        });
        stack.extend(&bone.children);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn humanoid_leg_bodies_keep_their_joints_and_own_the_feet() {
    use crate::wgpu_backend::data_loader::import_bone_data;
    for (path, scale, thighs) in [
        (
            "resources/models/animated/Peasant1/mesh.txt",
            1.0,
            ["Thigh_L", "Thigh_R"],
        ),
        (
            "resources/models/animated/y_robot/y_robot_bc.txt",
            0.0135,
            ["mixamorig:LeftUpLeg", "mixamorig:RightUpLeg"],
        ),
    ] {
        let (root, _, library, _) = import_bone_data(path, false, None);
        let def = Definition::build(&root, Vec3::splat(scale), &library.rig);
        for (name, chain) in thighs.into_iter().zip(library.rig.legs.unwrap()) {
            let thigh = root.children.iter().find(|b| b.name == name).unwrap();
            let calf = &thigh.children[0];
            let foot = &calf.children[0];
            assert_eq!(chain.ids, [thigh.id, calf.id, foot.id]);
            let upper = def.owners[thigh.id];
            let lower = def.owners[calf.id];
            assert_eq!(def.parts[upper].bone, thigh.id);
            assert_eq!(def.parts[lower].bone, calf.id);
            let (parent, knee, _) = def.parts[lower].parent.as_ref().unwrap();
            assert_eq!(*parent, upper);
            assert!((knee.max.x.to_degrees() - 135.0).abs() < 0.001);
            assert_eq!(def.owners[foot.id], lower);
        }
    }
}
