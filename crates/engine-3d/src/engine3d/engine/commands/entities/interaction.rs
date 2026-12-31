use super::super::*;

impl State {
    /// Applies an interaction config to one entity (shared by `set_interactable`
    /// and the spawn commands).
    pub(crate) fn apply_interactable_patch(
        &mut self,
        id: crate::engine3d::ecs::EntityId,
        patch: &crate::engine3d::ipc::InteractableConfig,
    ) {
        use crate::engine3d::ecs::Interactable;
        let mut cfg = self
            .world
            .get::<Interactable>(id)
            .cloned()
            .unwrap_or_default();
        crate::engine3d::config_3d::interaction::apply_interactable_config(&mut cfg, patch);
        self.world.insert(id, cfg);
    }

    /// Applies optional physics and interactable settings to a freshly created
    /// entity through the same commands the modify paths use.
    pub(crate) fn apply_spawn_overrides(
        &mut self,
        id: crate::engine3d::ecs::EntityId,
        physics_enabled: Option<bool>,
        physics_type: Option<&str>,
        interactable: Option<&crate::engine3d::ipc::InteractableConfig>,
    ) {
        if let Some(config) = interactable {
            self.apply_interactable_patch(id, config);
        }
        let wants_physics = physics_enabled.unwrap_or(physics_type.is_some());
        if !wants_physics && physics_enabled != Some(false) {
            return;
        }
        let body_type = physics_type.unwrap_or("static").to_string();
        self.handle_command(EngineCommand::Common(EngineCommandCommon::SetPhysics {
            id,
            enabled: wants_physics,
            body_type,
        }));
    }

    pub(super) fn cmd_entities_interaction(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SetInteractable {
                    id,
                    enabled,
                    key,
                    once,
                    max_distance,
                    tooltip_id,
                    tooltip_distance,
                    trigger,
                    action,
                    action_name,
                    highlight,
                    highlight_color,
                },
            )) => {
                let patch = crate::engine3d::ipc::InteractableConfig {
                    enabled,
                    key,
                    once,
                    max_distance,
                    tooltip_id,
                    tooltip_distance,
                    trigger,
                    action,
                    action_name,
                    highlight,
                    highlight_color,
                };
                self.apply_interactable_patch(id, &patch);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Entities(
                EntitiesCommand::SyncInteractionTooltips { tooltips },
            )) => {
                let registry = &mut self.interaction_tooltip_registry;
                registry.clear();
                for value in &tooltips {
                    let Some(id) = value.get("id").and_then(serde_json::Value::as_str) else {
                        continue;
                    };
                    let text = |key: &str| {
                        value
                            .get(key)
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    };
                    let key = text("key");
                    registry.insert(
                        id.to_string(),
                        crate::engine3d::config_3d::interaction::InteractionTooltip {
                            key: if key.is_empty() { "E".to_string() } else { key },
                            trigger: {
                                let trigger = text("trigger");
                                if trigger.eq_ignore_ascii_case("hold") {
                                    "hold".to_string()
                                } else {
                                    "press".to_string()
                                }
                            },
                            action: {
                                let action = text("action");
                                if action.is_empty() {
                                    "script".to_string()
                                } else {
                                    action
                                }
                            },
                            action_ref_name: {
                                let action = text("action");
                                if action == "animation" {
                                    text("animation_id")
                                } else {
                                    text("action_ref_name")
                                }
                            },
                            action_ref_source: text("action_ref_source"),
                            max_distance: text("max_distance").parse::<f32>().unwrap_or(3.5),
                            tooltip_distance: text("tooltip_distance")
                                .parse::<f32>()
                                .unwrap_or(5.0),
                            once: value
                                .get("once")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false),
                            highlight: value
                                .get("highlight")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false),
                            highlight_color: crate::engine3d::config_3d::interaction::tooltip_color(
                                value,
                            ),
                        },
                    );
                }
                // Las entidades que usaban un tooltip borrado se quedan sin él;
                // nunca se les asigna automáticamente otro.
                use crate::engine3d::ecs::Interactable;
                let ids: Vec<_> = self.world.entities().to_vec();
                for id in ids {
                    let Some(mut cfg) = self.world.get::<Interactable>(id).cloned() else {
                        continue;
                    };
                    let Some(tooltip_id) = cfg.tooltip_id.clone() else {
                        continue;
                    };
                    if !registry.contains_key(&tooltip_id) {
                        // Sin tooltip ya no hay interacción: ni prompt ni disparo,
                        // y no se le asigna otro automáticamente.
                        cfg.tooltip_id = None;
                        cfg.enabled = false;
                        self.world.insert(id, cfg);
                    }
                }
            }
            other => return Some(other),
        }
        None
    }
}
