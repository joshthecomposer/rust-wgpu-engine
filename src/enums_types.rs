use std::{
    cell::Cell,
    fmt::{self, Display, Formatter},
    ops::RangeInclusive,
    str::FromStr,
};

use glam::{Quat, Vec3};
use rapier3d::{
    math::Vector,
    prelude::{ColliderHandle, RigidBodyHandle, RigidBodyType},
};
use serde::{Deserialize, Serialize};

use crate::state_machines::enemy::enemy_behavior_tree::ActionKind;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum FxaaLevels {
    Off,
    Low,
    Med,
    High,
}

// A struct to carry some rotation state for blending between rotations smoothly
// different than the Transform which just holds the current true simulation state
// which might be blended between cur_rot and next_rot
#[derive(Debug)]
pub struct Rotator {
    pub cur_rot: Quat,
    pub next_rot: Quat,
    pub blend_factor: f32,
    pub blend_time: f32,
}

#[derive(Debug, Clone)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Transform {
    // Builds a model matrix from a transform for an instance
    pub fn to_instance_uniform(&self) -> InstanceUniform {
        InstanceUniform {
            emissive_strength: 0.0,
            selection_pulse: 0.0,
            bend: [0.0; 3],
            model: (glam::Mat4::from_translation(self.position)
                * glam::Mat4::from_quat(self.rotation)
                * glam::Mat4::from_scale(self.scale))
            .to_cols_array_2d(),
        }
    }

    pub fn interpolated(prev: &Transform, curr: &Transform, alpha: f32) -> Self {
        Self {
            position: prev.position.lerp(curr.position, alpha),
            rotation: prev.rotation.slerp(curr.rotation, alpha),
            scale: prev.scale.lerp(curr.scale, alpha),
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstanceUniform {
    model: [[f32; 4]; 4],
    pub emissive_strength: f32,
    pub bend: [f32; 3],
    pub selection_pulse: f32,
}

impl InstanceUniform {
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::size_of::<[f32; 4]>() as wgpu::BufferAddress,
                    shader_location: 6,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::size_of::<[f32; 8]>() as wgpu::BufferAddress,
                    shader_location: 7,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::size_of::<[f32; 12]>() as wgpu::BufferAddress,
                    shader_location: 8,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::offset_of!(Self, emissive_strength) as wgpu::BufferAddress,
                    shader_location: 9,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::offset_of!(Self, bend) as wgpu::BufferAddress,
                    shader_location: 10,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::offset_of!(Self, selection_pulse) as wgpu::BufferAddress,
                    shader_location: 11,
                    format: wgpu::VertexFormat::Float32,
                },
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraState {
    Free,
    Third,
    Locked,
    Gallery,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LocoState {
    Init,
    Idle,
    Running,
    Airborne,
    Jumping,
}

#[derive(Debug, PartialEq)]
pub enum LifeState {
    Alive,
    Dying,
    Dead,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum ControlState {
    Player,
    Combat,
    Locked,
}

#[derive(Debug, PartialEq, Clone, Copy, Eq)]
pub enum CombatState {
    Basic,
    Defensive,
    Skill1,
    Skill2,
    Evade,
    Ultimate,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct BufferedAction {
    pub action: u32,
    pub ttl: f32,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(default)]
pub struct PlayerReaction {
    pub stagger_seconds: f32,
    pub stagger_resistance_seconds: f32,
    pub attack_interrupt_through_frame: u32,
    pub roll_invulnerable_through_frame: u32,
    pub roll_restart_frame: Option<u32>,
}

impl Default for PlayerReaction {
    fn default() -> Self {
        Self {
            stagger_seconds: 0.32,
            stagger_resistance_seconds: 0.65,
            attack_interrupt_through_frame: 4,
            roll_invulnerable_through_frame: 10,
            roll_restart_frame: None,
        }
    }
}

#[derive(Debug)]
pub struct PlayerController {
    pub loco_state: LocoState,
    pub loco_time: f32,

    pub combat_state: Option<CombatState>,
    pub combat_time: f32,

    pub life_state: LifeState,
    pub control_state: ControlState,

    pub jump_command_issued: bool,
    pub particle_cmd_issued: bool,
    pub impulse_cmd_issued: bool,

    pub queued_action: Option<BufferedAction>,
    pub reaction: PlayerReaction,
    pub stagger_remaining: f32,
    pub stagger_resistance: f32,
}

impl PlayerController {
    pub fn can_loco(&self) -> bool {
        self.control_state != ControlState::Locked && self.control_state != ControlState::Combat
    }
}

impl Default for PlayerController {
    fn default() -> Self {
        Self {
            loco_state: LocoState::Init,
            loco_time: 0.0,
            combat_state: None,
            combat_time: 0.0,
            life_state: LifeState::Alive,
            control_state: ControlState::Player,
            jump_command_issued: false,
            particle_cmd_issued: false,
            impulse_cmd_issued: false,
            queued_action: None,
            reaction: PlayerReaction::default(),
            stagger_remaining: 0.0,
            stagger_resistance: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(default)]
pub struct StaggerConfig {
    pub max_consecutive_staggers: u32,
    pub reset_time: f32,
    pub breakout_hyper_armor_duration: f32,
    pub dodge_chance: f64,
}

impl Default for StaggerConfig {
    fn default() -> Self {
        Self {
            max_consecutive_staggers: 3,
            reset_time: 2.5,
            breakout_hyper_armor_duration: 0.75,
            dodge_chance: 0.5,
        }
    }
}

#[derive(Debug, Default)]
pub struct StaggerState {
    pub count: u32,
    pub reset_remaining: f32,
    pub armor_remaining: f32,
}

#[derive(Debug)]
pub struct EnemyController {
    pub crawler: Option<crate::state_machines::enemy::crawler::State>,
    pub severed_head_velocity: Option<Vec3>,
    pub stagger: StaggerConfig,
    pub reaction: StaggerState,
    pub desired_action: Option<ActionKind>,
    pub current_action: ActionKind,
    pub life_state: LifeState,
    pub dying_counter: f32,
}

impl EnemyController {
    pub fn breakout_ready(&self) -> bool {
        self.reaction.count >= self.stagger.max_consecutive_staggers.max(1)
    }

    pub fn tick_reaction(&mut self, dt: f32) {
        self.reaction.armor_remaining = (self.reaction.armor_remaining - dt).max(0.0);
        self.reaction.reset_remaining = (self.reaction.reset_remaining - dt).max(0.0);
        // Once earned, the breakout survives until the final stagger recovers.
        if self.reaction.reset_remaining == 0.0 && !self.breakout_ready() {
            self.reaction.count = 0;
        }
    }
}

impl Default for EnemyController {
    fn default() -> Self {
        Self {
            severed_head_velocity: None,
            crawler: None,
            stagger: StaggerConfig::default(),
            reaction: StaggerState::default(),
            desired_action: None,
            current_action: ActionKind::Idle,
            life_state: LifeState::Alive,
            dying_counter: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Hash, Eq, Deserialize, Serialize, Copy)]
pub enum AnimationType {
    Ascend,
    Bite,
    Lunge,
    Run,
    Idle,
    Death,
    Dance,
    Slash,
    Slash2,
    Jump,
    Freefall,
    DashF,
    Block,
    Flinch,
    Basic1,
    Basic2,
    Basic3,
    OSBasic1,
    OSBasic2,
    OSBasic3,
    Roll,
    Stagger,
    Spin2Win,
    Stabby,
}

impl Display for AnimationType {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        match self {
            AnimationType::Run => write!(f, "Run"),
            AnimationType::Bite => write!(f, "Bite"),
            AnimationType::Lunge => write!(f, "Lunge"),
            AnimationType::Idle => write!(f, "Idle"),
            AnimationType::Ascend => write!(f, "Ascend"),
            AnimationType::Death => write!(f, "Death"),
            AnimationType::Dance => write!(f, "Dance"),
            AnimationType::Slash => write!(f, "Slash"),
            AnimationType::Slash2 => write!(f, "Slash2"),
            AnimationType::Jump => write!(f, "Jump"),
            AnimationType::Freefall => write!(f, "Freefall"),
            AnimationType::DashF => write!(f, "DashF"),
            AnimationType::Block => write!(f, "Block"),
            AnimationType::Flinch => write!(f, "Flinch"),
            AnimationType::Basic1 => write!(f, "Basic1"),
            AnimationType::Basic2 => write!(f, "Basic2"),
            AnimationType::Basic3 => write!(f, "Basic3"),
            AnimationType::OSBasic1 => write!(f, "OSBasic1"),
            AnimationType::OSBasic2 => write!(f, "OSBasic2"),
            AnimationType::OSBasic3 => write!(f, "OSBasic3"),
            AnimationType::Roll => write!(f, "Roll"),
            AnimationType::Stagger => write!(f, "Stagger"),
            AnimationType::Spin2Win => write!(f, "Spin2Win"),
            AnimationType::Stabby => write!(f, "Stabby"),
        }
    }
}

impl AnimationType {
    pub fn from_str(input: &str) -> Option<Self> {
        match input {
            "Run" => Some(AnimationType::Run),
            "Bite" => Some(AnimationType::Bite),
            "Lunge" => Some(AnimationType::Lunge),
            "Idle" => Some(AnimationType::Idle),
            "Ascend" => Some(AnimationType::Ascend),
            "Death" => Some(AnimationType::Death),
            "Dance" => Some(AnimationType::Dance),
            "Slash" => Some(AnimationType::Slash),
            "Jump" => Some(AnimationType::Jump),
            "Freefall" => Some(AnimationType::Freefall),
            "Slash2" => Some(AnimationType::Slash2),
            "DashF" => Some(AnimationType::DashF),
            "Block" => Some(AnimationType::Block),
            "Flinch" => Some(AnimationType::Flinch),
            "Basic1" => Some(AnimationType::Basic1),
            "Basic2" => Some(AnimationType::Basic2),
            "Basic3" => Some(AnimationType::Basic3),
            "OSBasic1" => Some(AnimationType::OSBasic1),
            "OSBasic2" => Some(AnimationType::OSBasic2),
            "OSBasic3" => Some(AnimationType::OSBasic3),
            "Roll" => Some(AnimationType::Roll),
            "Stagger" => Some(AnimationType::Stagger),
            "Spin2Win" => Some(AnimationType::Spin2Win),
            "Stabby" => Some(AnimationType::Stabby),
            _ => None,
        }
    }
}

pub struct VisualEffect {
    pub effect: Effect,
    pub ttl: f32, // Time in seconds
}

#[derive(Clone, Debug)]
pub enum Effect {
    Flashing,
}

pub struct ActiveItem {
    // TODO: what if more hands
    pub right_hand: Option<usize>,
    pub left_hand: Option<usize>,
}

pub struct Inventory {
    pub items: Vec<usize>,
}

pub struct PhysicsHandle {
    pub rigid_body: RigidBodyHandle,
    pub collider: ColliderHandle,

    // for moving things around or temporarily changing them for impulses etc.
    // we can set them to kinematic and then back to this when needed
    pub og_rb_type: RigidBodyType,
}

#[derive(Clone, Debug, PartialEq, Hash, Eq, Deserialize, Serialize)]
pub enum SoundType {
    Footstep,
    TickStep,
    TickLand,
    MooseHuff,
    Music,
    Ambience,
    Wind,
    ThroatSinging,
    StartGame,
    StartWave,
    Jump,
    Land,
    StopRunning,
    Bloop,
    Whee,
    LaunchFireball,
}

impl Display for SoundType {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        match self {
            SoundType::Footstep => write!(f, "Footstep"),
            SoundType::TickStep => write!(f, "TickStep"),
            SoundType::TickLand => write!(f, "TickLand"),
            SoundType::MooseHuff => write!(f, "MooseHuff"),
            SoundType::Music => write!(f, "Music"),
            SoundType::Ambience => write!(f, "Ambience"),
            SoundType::Wind => write!(f, "Wind"),
            SoundType::ThroatSinging => write!(f, "ThroatSinging"),
            SoundType::StartGame => write!(f, "StartGame"),
            SoundType::StartWave => write!(f, "StartWave"),
            SoundType::Jump => write!(f, "Jump"),
            SoundType::Land => write!(f, "Land"),
            SoundType::StopRunning => write!(f, "StopRunning"),
            SoundType::Bloop => write!(f, "Bloop"),
            SoundType::LaunchFireball => write!(f, "LaunchFireball"),
            SoundType::Whee => write!(f, "Whee"),
        }
    }
}

impl SoundType {
    pub fn from_str(input: &str) -> Option<Self> {
        match input {
            "Footstep" => Some(SoundType::Footstep),
            "TickStep" => Some(SoundType::TickStep),
            "TickLand" => Some(SoundType::TickLand),
            "MooseHuff" => Some(SoundType::MooseHuff),
            "Music" => Some(SoundType::Music),
            "Ambience" => Some(SoundType::Ambience),
            "Wind" => Some(SoundType::Wind),
            "ThroatSinging" => Some(SoundType::ThroatSinging),
            "StartGame" => Some(SoundType::StartGame),
            "StartWave" => Some(SoundType::StartWave),
            "Bloop" => Some(SoundType::Bloop),
            "LaunchFireball" => Some(SoundType::LaunchFireball),
            "Whee" => Some(SoundType::Whee),
            _ => panic!("Invalid SoundType passed in."),
        }
    }
}

pub const ANIMATION_EPSILON: f32 = 0.001;

#[derive(Clone, Debug, PartialEq, Hash, Eq, Deserialize)]
pub enum TextureProfile {
    BroadDefault, // For big textures like landscape/tree trunks etc.
    DecalCrisp,   // For small details like a face etc.
    AlphaMasked,  // For foliage
}

impl TextureProfile {
    pub fn from_str(input: &str) -> Option<Self> {
        match input {
            "BroadDefault" => Some(Self::BroadDefault),
            "DecalCrisp" => Some(Self::DecalCrisp),
            "AlphaMasked" => Some(Self::AlphaMasked),
            _ => panic!("Invalid TextureProfile passed in."),
        }
    }
}

impl Display for TextureProfile {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        match self {
            Self::BroadDefault => write!(f, "BroadDefault"),
            Self::AlphaMasked => write!(f, "AlphaMasked"),
            Self::DecalCrisp => write!(f, "DecalCrisp"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FrameActivation {
    pub segment_range: RangeInclusive<u32>,
    pub triggered: Cell<bool>,
}

#[derive(Clone, Debug)]
pub struct Knockback {
    pub ttl: f32, // time remaining seconds
    pub flinch: bool,
    pub did_particles: bool,
    //pub lock_rotation: bool,
}

#[derive(Deserialize, Debug, Serialize, Hash, PartialEq, Eq)]
pub enum EmitterName {
    DesertSlide,
    DesertStep,
    DamageBlood,
    BodyPoof,
    DesertLand,
}

impl Display for EmitterName {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        match self {
            EmitterName::DesertSlide => write!(f, "DesertSlide"),
            EmitterName::DesertStep => write!(f, "DesertStep"),
            EmitterName::DamageBlood => write!(f, "DamageBlood"),
            EmitterName::BodyPoof => write!(f, "BodyPoof"),
            EmitterName::DesertLand => write!(f, "DesertLand"),
        }
    }
}

pub enum EmitterType {
    OneShot,
    Continuous,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Copy, Serialize)]
#[serde(tag = "shape", rename_all = "PascalCase")]
pub enum HitboxShape {
    Cylinder { r: f32, h: f32 },
    Pill { r: f32, h: f32 },
    BoxDim { hx: f32, hy: f32, hz: f32 },
    Sphere { r: f32 },
    Mesh,        // The mesh itself is the collider
    BoundingBox, // Dynamically generated box around the mesh
}

pub struct ParseHitboxShapeError;

impl FromStr for HitboxShape {
    type Err = ParseHitboxShapeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "Cylinder" | "cylinder" => Ok(HitboxShape::Cylinder { r: 0.5, h: 1.0 }),
            "Pill" | "pill" => Ok(HitboxShape::Pill { r: 0.5, h: 1.0 }),
            "BoxDim" | "boxdim" => Ok(HitboxShape::BoxDim {
                hx: 0.5,
                hy: 0.5,
                hz: 0.5,
            }),
            "Sphere" | "sphere" => Ok(HitboxShape::Sphere { r: 0.5 }),
            "Mesh" | "mesh" => Ok(HitboxShape::Mesh),
            "BoundingBox" | "boundingbox" => Ok(HitboxShape::BoundingBox),
            _ => Err(ParseHitboxShapeError),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Hash, Eq, Serialize)]
pub enum EquipSlot {
    RHand,
    LHand,
}

#[derive(Clone, Debug, Copy)]
pub struct JumpHeight {
    pub desired: f32,
    // The precalculated impulse. This is scary because if we add or
    // take away a collider we will have to recalc this
    pub precalculated: Option<Vector<rapier3d::math::Real>>,
}

#[derive(Clone, Debug)]
pub struct GroundedState {
    pub was_grounded: bool,
    pub is_grounded: bool,
    pub just_left: bool,
    pub just_landed: bool,
    pub ray_length_grounded: f32,
    pub ray_length_airborne: f32,
    pub adhesion_velocity_y: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct DamageVolume {
    pub shape: HitboxShape,
    pub ticker: DamageTick,
    pub damage_payload: DamagePayload,
    pub offset: Vec3,

    pub source: DamageSource,
    pub source_anim: AnimationType,
}

impl DamageVolume {
    pub fn was_spawned_by(&self, source_id: usize, anim_type: AnimationType) -> bool {
        self.source.entity_id() == Some(source_id) && self.source_anim == anim_type
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DamageVolumeHelper {
    pub shape: HitboxShape,
    pub ticker: DamageTick,
    pub damage_payload: DamagePayload,
    pub offset: Vec3,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DamageTick {
    pub tick_ttl: f32,
    #[serde(default)]
    pub tick_accumulator: f32,
}

pub struct StatusEffect {
    pub kind: StatusEffectKind,
    pub source: DamageSource,
    pub remaining: f32,
    pub tick_accumulator: f32,
    pub stacks: u32,
    pub behaviors: Vec<StatusEffectBehavior>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct StatusEffectHelper {
    pub kind: StatusEffectKind,
    pub remaining: f32,
    pub behaviors: Vec<StatusEffectBehavior>,
}

#[derive(Clone, Debug)]
pub enum DamageSource {
    Entity(usize),
    World,
}

impl DamageSource {
    pub fn entity_id(&self) -> Option<usize> {
        match self {
            DamageSource::Entity(id) => Some(*id),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub enum StatusEffectKind {
    Bleed,
    Burn,
    Slow,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum StatusEffectBehavior {
    PeriodicDamage {
        damage_per_tick: f32,
        tick_interval: f32,
    },
    StatModifier {
        stat: StatKind,
        op: Operation,
        amount: f32,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum StatKind {
    MovementSpeed,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum Operation {
    Add,
    Multiply,
    Override,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DamagePayload {
    pub damage: f32,

    #[serde(default)]
    pub status_effects: Vec<StatusEffectHelper>,
    #[serde(default)]
    pub knockback_power: Option<f32>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Default)]
pub struct Counter {
    pub ttl: f32,
    pub accumulator: f32,
}

#[derive(PartialEq, Copy, Clone)]
pub enum CursorMode {
    Normal,
    Hidden,
    #[allow(dead_code)]
    Disabled,
}
