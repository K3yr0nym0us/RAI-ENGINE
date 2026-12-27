//! Engine side of the scene scope: moves elements in and out of the live maps.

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

            pub(crate) fn emit_player_ui_element_scopes(&self) {
                $ipc::send_event(&$ipc::EngineEvent::PlayerUiElementScopes {
                    scopes: self.ui_scopes.export(&self.ui_all_elements()),
                });
            }

            /// Redistributes the elements after a scene, catalog or HUD change.
            pub(crate) fn ui_arrange(&mut self) {
                let hud = self
                    .player_ui_active_player_screen_id
                    .as_ref()
                    .map(|id| format!("player:{id}"));
                let mut live = self.ui_take_live();
                self.ui_scopes.arrange(&mut live, hud.as_deref());
                self.ui_put_live(live);
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                self.emit_player_ui_element_scopes();
            }

            fn ui_apply_catalog(&mut self, kind: &str) {
                let scene = self.ui_scopes.scene;
                let catalog = if kind == "menu" {
                    self.ui_scopes.menu.as_deref()
                } else {
                    self.ui_scopes.player.as_deref()
                };
                let Some(shown) =
                    catalog.map(|all| $crate::player_ui::scope::visible_screens(all, scene))
                else {
                    return;
                };
                if kind == "menu" {
                    self.sync_ui_menus(&shown);
                } else {
                    self.sync_player_ui_screens(&shown);
                }
            }

            /// Takes the editor's catalog of one kind (`player` or `menu`).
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
            }

            pub(crate) fn set_ui_scene(&mut self, scene: u32) {
                self.ui_scopes.scene = scene;
                self.player_ui_marked_elements.clear();
                self.ui_apply_catalog("menu");
                self.ui_apply_catalog("player");
                self.ui_arrange();
            }

            pub(crate) fn drop_ui_scene(&mut self, scene: u32) {
                let mut live = self.ui_take_live();
                self.ui_scopes.drop_scene(scene, &mut live);
                self.ui_put_live(live);
                self.ui_apply_catalog("menu");
                self.ui_apply_catalog("player");
                self.ui_arrange();
            }

            pub(crate) fn set_player_ui_element_scope(
                &mut self,
                target: &str,
                id: Option<u32>,
                global: bool,
            ) {
                let live = self.ui_live();
                let ids = match (target, id) {
                    ("belt", _) => self
                        .player_ui_screen_key()
                        .or_else(|| {
                            self.player_ui_active_player_screen_id
                                .as_ref()
                                .map(|id| format!("player:{id}"))
                        })
                        .map(|key| live.belt_ids(&key))
                        .unwrap_or_default(),
                    ("life_bar", Some(id)) => vec![id],
                    _ => Vec::new(),
                };
                self.ui_scopes.set_global(&ids, global, &live);
                self.ui_arrange();
            }

            /// Keeps elements just added to a project screen in this scene.
            pub(crate) fn ui_keep_in_scene(&mut self, ids: &[u32]) {
                let Some(key) = self.player_ui_screen_key() else {
                    return;
                };
                self.ui_scopes.keep_in_scene(&key, ids);
                self.emit_player_ui_element_scopes();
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
                let live = self.ui_live();
                let elements = self.ui_scopes.copy_screen(
                    &live,
                    &format!("{kind}:{source}"),
                    &format!("{kind}:{}", screen.id),
                    &mut self.player_ui_text_next_id,
                );
                let copy = $crate::player_ui::scope::UiCopy {
                    screen: Some((kind.to_string(), screen)),
                    elements,
                    scopes: Vec::new(),
                    present: false,
                };
                let copy = self.toggle_ui_copy(copy);
                self.ui_push_copy(copy);
            }

            pub(crate) fn duplicate_player_ui_life_bar(&mut self, id: u32, wanted: &str) {
                let Some((key, mut bar)) =
                    self.player_ui_life_bars.iter().find_map(|(key, bars)| {
                        bars.iter()
                            .find(|bar| bar.id == id)
                            .map(|bar| (key.clone(), bar.clone()))
                    })
                else {
                    return;
                };
                let all = self.ui_all_elements();
                let taken = all
                    .life_bars
                    .values()
                    .flatten()
                    .map(|bar| bar.key.clone())
                    .collect();
                bar.id = self.player_ui_text_next_id;
                self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);
                bar.key = $crate::player_ui::scope::unique_key(wanted, &taken);
                bar.center_y -= $crate::player_ui::BOX_STACK_GAP;
                bar.z_index = bar.z_index.saturating_add(1);
                let scopes = if self.ui_scopes.screen_scope(&key).is_none() {
                    vec![$crate::player_ui::scope::UiElementScope {
                        id: bar.id,
                        scene_id: Some(self.ui_scopes.scene),
                    }]
                } else {
                    Vec::new()
                };
                let mut elements = $crate::player_ui::scope::UiElements::default();
                elements.life_bars.insert(key, vec![bar]);
                let copy = self.toggle_ui_copy($crate::player_ui::scope::UiCopy {
                    screen: None,
                    elements,
                    scopes,
                    present: false,
                });
                self.ui_push_copy(copy);
            }

            /// Removes or brings back a duplication; returns its inverse.
            pub(crate) fn toggle_ui_copy(
                &mut self,
                mut copy: $crate::player_ui::scope::UiCopy,
            ) -> $crate::player_ui::scope::UiCopy {
                let mut live = self.ui_take_live();
                if copy.present {
                    // Keep the edits made to the copy for a later redo.
                    let ids = copy.elements.ids();
                    let mut current = self.ui_scopes.all(&live);
                    let others = current.ids().difference(&ids).copied().collect();
                    current.remove_ids(&others);
                    copy.scopes = self.ui_scopes.export(&current);
                    copy.elements = current;
                    self.ui_scopes.remove_ids(&ids, &mut live);
                } else {
                    live.extend(&copy.elements);
                    for scope in &copy.scopes {
                        self.ui_scopes.elements.insert(scope.id, scope.scene_id);
                    }
                }
                self.ui_put_live(live);
                copy.present = !copy.present;
                if let Some((kind, screen)) = copy.screen.clone() {
                    let list = if kind == "menu" {
                        &mut self.ui_scopes.menu
                    } else {
                        &mut self.ui_scopes.player
                    };
                    let list = list.get_or_insert_default();
                    list.retain(|s| s.id != screen.id);
                    if copy.present {
                        list.push(screen.clone());
                    }
                    self.ui_apply_catalog(&kind);
                    $ipc::send_event(&$ipc::EngineEvent::PlayerUiScreenCopyChanged {
                        kind,
                        screen_id: screen.id.clone(),
                        screen: copy.present.then_some(screen),
                    });
                }
                self.ui_arrange();
                copy
            }
        }
    };
}
