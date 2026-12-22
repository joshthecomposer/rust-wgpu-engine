use crate::{
    entity_manager::EntityManager, enums_types::LifeState,
    state_machines::enemy::enemy_behavior_tree::BtNode,
};
use imgui::{Condition, Ui};
use winit::keyboard::KeyCode;

#[derive(Default)]
pub(super) struct EnemyDebug {
    visible: bool,
    selected: Option<usize>,
    cycle: bool,
}

impl EnemyDebug {
    pub(super) fn handle_key(&mut self, key: KeyCode) {
        match key {
            KeyCode::F9 => self.visible = !self.visible,
            KeyCode::F7 if self.visible => self.cycle = true,
            _ => {}
        }
    }

    pub(super) fn draw(&mut self, ui: &Ui, em: &EntityManager, width: f32) {
        if !self.visible {
            return;
        }
        let mut ids: Vec<_> = em
            .enemy_controllers
            .iter()
            .filter(|e| e.value().life_state == LifeState::Alive)
            .map(|e| e.key())
            .collect();
        ids.sort_unstable();
        let player = em.get_player_id().and_then(|id| em.transforms.get(id));
        let distance = |id| Some(em.transforms.get(id)?.position.distance(player?.position));
        let cycle = std::mem::take(&mut self.cycle);
        ui.window("Enemy combat")
            .position([width - 12.0, 12.0], Condition::Always)
            .position_pivot([1.0, 0.0])
            .size([350.0, 0.0], Condition::Always)
            .no_inputs()
            .focus_on_appearing(false)
            .save_settings(false)
            .collapsible(false)
            .build(|| {
                ui.text_disabled("F7  Next enemy     F9  Hide");
                if ids.is_empty() {
                    self.selected = None;
                    ui.text("Waiting for enemies");
                    return;
                }
                // Keep the selection stable when enemies cross paths.
                let index = self
                    .selected
                    .and_then(|id| ids.binary_search(&id).ok())
                    .map(|i| (i + usize::from(cycle)) % ids.len())
                    .unwrap_or_else(|| {
                        (0..ids.len())
                            .min_by(|&a, &b| {
                                let d = |i: usize| distance(ids[i]).unwrap_or(f32::INFINITY);
                                d(a).total_cmp(&d(b))
                            })
                            .unwrap()
                    });
                let id = ids[index];
                self.selected = Some(id);
                let weapon = em
                    .active_items
                    .get(id)
                    .and_then(|a| a.right_hand)
                    .and_then(|w| em.entity_types.get(w))
                    .map(String::as_str)
                    .unwrap_or("Unarmed");
                ui.separator();
                ui.text_colored(
                    [1.0, 0.82, 0.42, 1.0],
                    format!("#{}   {}   ({}/{})", id, weapon, index + 1, ids.len()),
                );
                if let Some(hp) = em.healths.get(id) {
                    let max = em
                        .max_healths
                        .get(id)
                        .map(|v| format!(" / {v:.1}"))
                        .unwrap_or_default();
                    ui.text(format!("HP  {hp:.1}{max}"));
                }
                let dist = distance(id);
                if let Some(d) = dist {
                    ui.text(format!("Player distance   {d:.2} m"));
                }
                let Some(ctrl) = em.enemy_controllers.get(id) else {
                    return;
                };
                let Some(animator) = em.animators.get(id) else {
                    return;
                };
                let Some(clip) = animator.get_next_animation() else {
                    return;
                };
                let stunned = animator.in_hitstun();
                let action = if stunned {
                    "Stagger".to_owned()
                } else {
                    format!("{:?}", ctrl.current_action)
                };
                ui.separator();
                ui.text(format!("Action    {action}"));
                ui.text(format!(
                    "Clip      {:?}   frame {}",
                    animator.next_animation,
                    clip.current_segment.get()
                ));
                let active = clip
                    .hurtbox_activation
                    .as_ref()
                    .is_some_and(|windows| windows.iter().any(|w| w.triggered.get()));
                ui.text(format!(
                    "Damage window   {}",
                    if active { "ACTIVE" } else { "closed" }
                ));
                let reaction = &ctrl.reaction;
                let tree = em.behavior_trees.get(id);
                let armor = if tree.is_some_and(|tree| tree.counter_protected(clip)) {
                    "roll counter".to_owned()
                } else if reaction.armor_remaining > 0.0 {
                    format!("breakout {:.2}s", reaction.armor_remaining)
                } else if ctrl.breakout_ready() {
                    "breakout pending".to_owned()
                } else if clip.has_hyper_armor() {
                    "animation".to_owned()
                } else {
                    "off".to_owned()
                };
                ui.text(format!("Hyper armor     {armor}"));
                ui.text(format!(
                    "Staggers        {} / {}   reset {:.2}s",
                    reaction.count,
                    ctrl.stagger.max_consecutive_staggers.max(1),
                    reaction.reset_remaining
                ));
                if let Some(BtNode::TacticalMelee(node)) =
                    tree.and_then(|tree| tree.nodes.get(tree.root.0))
                {
                    ui.separator();
                    node.debug_lines(dist, stunned, |line| ui.text(line));
                }
            });
    }
}
