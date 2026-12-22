use crate::{
    command_buffer::CommandBuffer,
    entity_manager::EntityManager,
    input::InputState,
    state_machines::{
        enemy::{self, bt_system},
        player::orchestrator::player_state_orchestrator,
    },
};

pub fn update(
    em: &mut EntityManager,
    assets: &crate::world::WorldAssets,
    input: &InputState,
    cmds: &mut CommandBuffer,
    dt: f32,
) {
    // Tick and expire knockbacks (used to gate locomotion/root-motion writes).
    if em.knockbacks.len() > 0 {
        let expired: Vec<usize> = em
            .knockbacks
            .iter_mut()
            .filter_map(|entry| {
                let id = entry.key();
                let kb = entry.value_mut();
                kb.ttl -= dt;
                (kb.ttl <= 0.0).then_some(id)
            })
            .collect();

        for id in expired {
            em.knockbacks.remove(id);
        }
    }

    for entry in em.enemy_controllers.iter_mut() {
        entry.value_mut().tick_reaction(dt);
    }

    player_state_orchestrator(em, assets, input, cmds, dt);

    bt_system::update(em, dt);
    enemy::orchestrator::update(em, cmds, dt);
}
