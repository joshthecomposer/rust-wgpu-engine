use std::collections::HashMap;

use rapier3d::prelude::Collider;

use crate::{
    animation::{animation::AnimationLibrary, animator::Animator, skellington::Bone},
    assets,
    camera::Camera,
    config::{
        entity_config::{EntityConfig, EntityTypeHelper, ItemBones},
        Config,
    },
    entity_manager::EntityManager,
    lights::Lights,
    particles::ParticleSystem,
    physics::PhysicsState,
    spawn_system::SpawnManager,
    terrain::{self, Terrain},
    wgpu_backend::{data_loader, model::Model, render_context::RenderContext},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelId(usize);

pub struct AnimationTemplate {
    pub severed_model: Option<Model>,
    pub skeleton: Bone,
    pub animator: Animator,
    pub library: AnimationLibrary,
    pub item_bones: Option<ItemBones>,
    pub ragdoll: crate::ragdoll::Definition,
}

pub struct ModelAsset {
    pub local_radius: f32,
    pub model: Model,
    pub emissive_strength: f32,
    pub animation: Option<AnimationTemplate>,
}

pub struct WorldAssets {
    pub grass_parts: HashMap<ModelId, crate::grass::Parts>,
    pub entity_types: HashMap<String, EntityTypeHelper>,
    model_ids: HashMap<String, ModelId>,
    models: Vec<ModelAsset>,
    pub terrain: ModelId,
    pub terrain_colliders: Vec<Collider>,
}

impl WorldAssets {
    pub fn projectile_model_id(&self) -> Option<ModelId> {
        self.model_ids.get("SphereProjectile").copied()
    }

    pub fn model_id(&self, name: &str) -> ModelId {
        self.model_ids[name]
    }

    pub fn model(&self, id: ModelId) -> &ModelAsset {
        &self.models[id.0]
    }

    pub fn animation(&self, id: ModelId) -> &AnimationTemplate {
        self.model(id)
            .animation
            .as_ref()
            .expect("animated entity requires a rig")
    }

    pub fn load(ctx: &RenderContext) -> Self {
        let entity_types = EntityConfig::load_from_file("config/entity_config.json").entity_types;
        let mut model_ids = HashMap::new();
        let mut models = Vec::new();
        let mut grass_parts = HashMap::new();
        for (name, ty) in &entity_types {
            if ty.mesh_path.is_empty() {
                continue;
            }

            let mut animation = ty.bone_path.as_ref().filter(|p| !p.is_empty()).map(|path| {
                let hand = ty.item_bones.as_ref().map(|bones| bones.rh.as_str());
                let (skeleton, mut animator, library, rh) =
                    data_loader::import_bone_data(path, false, hand);
                let ragdoll =
                    crate::ragdoll::Definition::build(&skeleton, ty.scale_correction, &library.rig);
                if let Some(root) = &ty.root_bone {
                    animator.root_motion_state.root_bone = root.clone();
                }
                AnimationTemplate {
                    severed_model: None,
                    skeleton,
                    animator,
                    library,
                    ragdoll,
                    item_bones: rh.map(|rh| ItemBones { rh, lh: 0 }),
                }
            });
            let bones = animation
                .as_ref()
                .map_or(&[][..], |a| a.library.bones.as_slice());
            let model = data_loader::import_model_data(&ty.mesh_path, bones, ctx);
            if let Some(template) = &mut animation {
                template.severed_model = template.ragdoll.severed_model(ctx.device, &model);
            }
            let id = ModelId(models.len());
            model_ids.insert(name.clone(), id);
            let (min, max) = crate::wgpu_backend::mesh_slice::bounds(&model.vertices);
            let local_radius = min.abs().max(max.abs()).length();
            models.push(ModelAsset {
                local_radius,
                model,
                animation,
                emissive_strength: ty.emissive_strength.unwrap_or_default().max(0.0),
            });
            if matches!(name.as_str(), "RedGrass01" | "GoldGrass01" | "Wheat") {
                // Every tuft is cut at the same local height. Share both GPU meshes.
                let (root, top, pivot) =
                    crate::wgpu_backend::mesh_slice::halve(ctx.device, &models[id.0].model);
                let mut store_part = |model| {
                    let part = ModelId(models.len());
                    models.push(ModelAsset {
                        local_radius: local_radius * 2.0, // Clipped tops have a shifted pivot.
                        model,
                        emissive_strength: 0.0,
                        animation: None,
                    });
                    part
                };
                grass_parts.insert(
                    id,
                    crate::grass::Parts {
                        root: store_part(root),
                        top: store_part(top),
                        pivot,
                    },
                );
            }
        }

        let img = assets::load_image("resources/textures/small_terrain.png")
            .expect("Failed to load terrain image")
            .to_luma8();
        let (width, height) = img.dimensions();
        let terrain = Terrain::from_height_map(2.5, width, height, &img).into_model(ctx);
        let terrain_colliders = terrain::build_terrain_colliders(&terrain, width, height, 128, 128);
        let id = ModelId(models.len());
        models.push(ModelAsset {
            local_radius: f32::INFINITY,
            model: terrain,
            emissive_strength: 0.0,
            animation: None,
        });
        Self {
            entity_types,
            models,
            model_ids,
            terrain: id,
            terrain_colliders,
            grass_parts,
        }
    }
}

pub struct World {
    pub ecs: EntityManager,
    pub camera: Camera,
    pub lights: Lights,
    pub particles: ParticleSystem,
    pub spawn_manager: SpawnManager,
}

impl World {
    pub fn new(
        assets: &WorldAssets,
        physics: &mut PhysicsState,
        config: &crate::config::game_config::GameConfig,
    ) -> Self {
        let mut ecs = EntityManager::new(10_000, assets);
        ecs.populate_entity_data(physics, assets);
        let camera = Camera::new();
        let mut lights = Lights::new();
        let source = config.directional_light;
        lights.dir_light.direction = source.direction;
        lights.dir_light.view_pos = source.direction * lights.dir_light.distance;
        lights.dir_light.diffuse = source.color.max(glam::Vec3::ZERO) * source.intensity.max(0.0);
        lights.dir_light.ambient = config.ambient;
        lights.material = config.material_lighting;
        lights.night_fog = config.fog;
        lights.day_fog = config.day_fog;
        lights.disk = config.moon;
        lights.update_uniforms();
        let particles = ParticleSystem::new("config/emitter_data.json");
        let spawn_manager = SpawnManager::new("config/round_data.json");

        Self {
            ecs,
            camera,
            lights,
            particles,
            spawn_manager,
        }
    }
}
