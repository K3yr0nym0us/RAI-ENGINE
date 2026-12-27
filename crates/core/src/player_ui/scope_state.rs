//! Engine side of the scene scope: moves content in and out of the live maps and
//! applies what the scene has active.

/// Generates the scope `impl State` of an engine.
///
/// The state owns a `ui_scopes: UiScopes` field; `$ipc` is the engine's IPC
/// module and `$undo_action` its undo enum (variant `UiCopy`).
#[macro_export]
macro_rules! player_ui_scope_impl {
    ($state:ty, $ipc:ident, $undo_action:ident $(,)?) => {
        impl $state {
            fn ui_take_live(&mut self) -> $crate::player_ui::scope::UiElements {
                $crate::player_ui::scope::UiElements {
                    text_boxes: std::mem::take(&mut self.player_ui_text_boxes),
                    buttons: std::mem::take(&mut self.player_ui_buttons),
                    images: std::mem::take(&mut self.player_ui_images),
                    objects: std::mem::take(&mut self.player_ui_objects),
                    text_inputs: std::mem::take(&mut self.player_ui_text_inputs),
                    ranges: std::mem::take(&mut self.player_ui_ranges),
                    selects: std::mem::take(&mut self.player_ui_selects),
                    radios: std::mem::take(&mut self.player_ui_radios),
                    life_bars: std::mem::take(&mut self.player_ui_life_bars),
                }
            }

            fn ui_put_live(&mut self, live: $crate::player_ui::scope::UiElements) {
                self.player_ui_text_boxes = live.text_boxes;
                self.player_ui_buttons = live.buttons;
                self.player_ui_images = live.images;
                self.player_ui_objects = live.objects;
                self.player_ui_text_inputs = live.text_inputs;
                self.player_ui_ranges = live.ranges;
                self.player_ui_selects = live.selects;
                self.player_ui_radios = live.radios;
                self.player_ui_life_bars = live.life_bars;
            }

            fn ui_live(&self) -> $crate::player_ui::scope::UiElements {
                $crate::player_ui::scope::UiElements {
                    text_boxes: self.player_ui_text_boxes.clone(),
                    buttons: self.player_ui_buttons.clone(),
                    images: self.player_ui_images.clone(),
                    objects: self.player_ui_objects.clone(),
                    text_inputs: self.player_ui_text_inputs.clone(),
                    ranges: self.player_ui_ranges.clone(),
                    selects: self.player_ui_selects.clone(),
                    radios: self.player_ui_radios.clone(),
                    life_bars: self.player_ui_life_bars.clone(),
                }
            }

            /// Every element of the project, shown in this scene or not.
            pub(crate) fn ui_all_elements(&self) -> $crate::player_ui::scope::UiElements {
                self.ui_scopes.all(&self.ui_live())
            }

            /// Redistributes the content after a scene or catalog change.
            pub(crate) fn ui_arrange(&mut self) {
                let mut live = self.ui_take_live();
                self.ui_scopes.arrange(&mut live);
                self.ui_put_live(live);
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
            }

            fn ui_apply_catalog(&mut self, kind: &str) {
                let Some(all) = self.ui_scopes.catalog.get(kind) else {
                    return;
                };
                let shown = $crate::player_ui::scope::visible_screens(all, self.ui_scopes.scene);
                match kind {
                    "player" => self.sync_player_ui_screens(&shown),
                    "menu" => self.sync_ui_menus(&shown),
                    _ => {}
                }
            }

            /// Belt and life bar of a new project, active from the start.
            pub(crate) fn seed_default_overlays(&mut self) {
                use $crate::player_ui::scope::{DEFAULT_BELT_ID, DEFAULT_LIFE_ID};
                self.seed_default_belt(&format!("belt:{DEFAULT_BELT_ID}"));
                self.seed_default_life_bar(&format!("life:{DEFAULT_LIFE_ID}"));
                self.ui_scopes.current.belt = Some(DEFAULT_BELT_ID.to_string());
                self.ui_scopes.current.life = Some(DEFAULT_LIFE_ID.to_string());
                self.ui_scopes.current.inventory = Some(
                    $crate::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID
                        .to_string(),
                );
            }

            /// Runs a script HUD change on what is active only, so the other
            /// belts and life bars keep their contents.
            pub(crate) fn ui_with_active<R>(&mut self, change: impl FnOnce(&mut Self) -> R) -> R {
                let mut live = self.ui_take_live();
                let inactive = self
                    .ui_scopes
                    .inactive_keys(live.buttons.keys().chain(live.life_bars.keys()));
                let aside = live.take_keys(|key| inactive.contains(key));
                self.ui_put_live(live);
                let out = change(self);
                let mut live = self.ui_take_live();
                live.extend(&aside);
                self.ui_put_live(live);
                out
            }

            /// Puts the active HUD and inventory into effect.
            pub(crate) fn ui_apply_selection(&mut self) {
                use $crate::editor_defaults::player_ui::is_inventory_menu_screen;
                let hud = self
                    .ui_scopes
                    .current
                    .hud
                    .clone()
                    .filter(|id| self.player_ui_player_screen_names.contains_key(id));
                self.player_ui_active_player_screen_id = hud;
                let active = self.ui_scopes.current.inventory.clone();
                let inventories: Vec<String> = self
                    .player_ui_menu_screen_names
                    .iter()
                    .filter(|(id, name)| is_inventory_menu_screen(id, name))
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in inventories {
                    let enabled = active.as_ref() == Some(&id);
                    if !enabled && self.player_ui_active_menu_screen_id.as_ref() == Some(&id) {
                        self.close_ui_menu();
                    }
                    self.player_ui_menu_screen_enabled.insert(id, enabled);
                }
                self.rebuild_player_ui_overlay();
            }

            /// Takes the editor's catalog of one kind.
            pub(crate) fn set_ui_screen_catalog(
                &mut self,
                kind: &str,
                screens: &[$crate::ipc::PlayerUiScreenInfo],
            ) {
                let mut live = self.ui_take_live();
                self.ui_scopes.set_catalog(kind, screens, &mut live);
                self.ui_put_live(live);
                self.ui_apply_catalog(kind);
                self.ui_arrange();
                self.ui_apply_selection();
            }

            /// Takes the editor's choice of active elements per scene.
            pub(crate) fn set_ui_selections(
                &mut self,
                selections: &[$crate::player_ui::scope::UiSceneSelection],
            ) {
                self.ui_scopes.selections = selections.to_vec();
                self.ui_scopes.restore_selection();
                self.ui_apply_selection();
            }

            pub(crate) fn set_ui_scene(&mut self, scene: u32) {
                self.ui_scopes.set_scene(scene);
                self.player_ui_marked_elements.clear();
                self.ui_apply_catalog("menu");
                self.ui_apply_catalog("player");
                self.ui_arrange();
                self.ui_apply_selection();
            }

            pub(crate) fn drop_ui_scene(&mut self, scene: u32) {
                let mut live = self.ui_take_live();
                self.ui_scopes.drop_scene(scene, &mut live);
                self.ui_put_live(live);
                self.ui_apply_catalog("menu");
                self.ui_apply_catalog("player");
                self.ui_arrange();
                self.ui_apply_selection();
            }

            /// Back to what the scene has active (play start and stop).
            pub(crate) fn restore_ui_selection(&mut self) {
                self.ui_scopes.restore_selection();
                self.ui_apply_selection();
            }

            /// Runtime switch from a script; an empty name leaves none active.
            pub(crate) fn activate_ui_by_name(
                &mut self,
                kind: &str,
                name: &str,
            ) -> Result<(), String> {
                let slot = $crate::player_ui::scope::UiSlot::parse(kind)
                    .ok_or_else(|| format!("tipo de interfaz desconocido: {kind}"))?;
                let id = if name.is_empty() {
                    None
                } else {
                    Some(
                        self.ui_scopes
                            .find_by_name(slot, name)
                            .ok_or_else(|| format!("{kind} '{name}' no encontrado"))?,
                    )
                };
                self.ui_scopes.current.set(slot, id);
                self.ui_apply_selection();
                Ok(())
            }

            fn ui_push_copy(&mut self, copy: $crate::player_ui::scope::UiCopy) {
                self.redo_stack.clear();
                self.undo_stack.push($undo_action::UiCopy {
                    copy: Box::new(copy),
                });
                self.sync_editor_scenes_undo_dirty_to_renderer();
            }

            pub(crate) fn duplicate_player_ui_screen(
                &mut self,
                kind: &str,
                source: &str,
                screen: $crate::ipc::PlayerUiScreenInfo,
            ) {
                let all = self.ui_all_elements();
                let elements = $crate::player_ui::scope::copy_content(
                    &all,
                    &format!("{kind}:{source}"),
                    &format!("{kind}:{}", screen.id),
                    &mut self.player_ui_text_next_id,
                );
                let copy = self.toggle_ui_copy($crate::player_ui::scope::UiCopy {
                    kind: kind.to_string(),
                    screen,
                    elements,
                    present: false,
                });
                self.ui_push_copy(copy);
            }

            /// Removes or brings back a duplication; returns its inverse.
            pub(crate) fn toggle_ui_copy(
                &mut self,
                mut copy: $crate::player_ui::scope::UiCopy,
            ) -> $crate::player_ui::scope::UiCopy {
                let key = format!("{}:{}", copy.kind, copy.screen.id);
                let mut live = self.ui_take_live();
                if copy.present {
                    // Keep the edits made to the copy for a later redo.
                    copy.elements = self.ui_scopes.all(&live).take_keys(|k| k == key);
                    self.ui_scopes.drop_content(&key, &mut live);
                } else {
                    live.extend(&copy.elements);
                }
                self.ui_put_live(live);
                copy.present = !copy.present;
                let list = self.ui_scopes.catalog.entry(copy.kind.clone()).or_default();
                list.retain(|s| s.id != copy.screen.id);
                if copy.present {
                    list.push(copy.screen.clone());
                }
                self.ui_apply_catalog(&copy.kind);
                $ipc::send_event(&$ipc::EngineEvent::PlayerUiScreenCopyChanged {
                    kind: copy.kind.clone(),
                    screen_id: copy.screen.id.clone(),
                    screen: copy.present.then(|| copy.screen.clone()),
                });
                self.ui_arrange();
                self.ui_apply_selection();
                copy
            }
        }
    };
}
