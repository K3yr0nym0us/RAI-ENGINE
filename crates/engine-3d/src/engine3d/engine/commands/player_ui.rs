use super::*;
use rai_engine_core::player_ui::game_menu::GameMenuHost;

impl State {
    pub fn cmd_player_ui(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Common(EngineCommandCommon::SetPlayerUiEditMode {
                active,
                scope,
                screen_id,
            }) => {
                self.apply_player_ui_edit_mode(active, scope.as_deref(), screen_id.as_deref());
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiTextBox { font_path }) => {
                match self.add_player_ui_text_box(&font_path) {
                    Ok(id) => {
                        if let Some(key) = self.player_ui_text_key()
                            && let Some(entry) = self
                                .player_ui_text_boxes
                                .get(&key)
                                .and_then(|list| list.iter().find(|b| b.id == id))
                        {
                            send_event(&EngineEvent::PlayerUiTextBoxAdded {
                                id: entry.id,
                                font_path: entry.font_path.clone(),
                                font_name: entry.font_name.clone(),
                                text: entry.text.source_text().to_string(),
                                center_x: entry.center_x,
                                center_y: entry.center_y,
                                width: entry.width,
                                height: entry.height,
                            });
                        }
                    }
                    Err(message) => {
                        send_event(&EngineEvent::Error { message });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemovePlayerUiTextBox { id }) => {
                let removed_id = if let Some(box_id) = id {
                    self.remove_player_ui_text_box(box_id).then_some(box_id)
                } else {
                    self.remove_selected_player_ui_text_box()
                };
                if let Some(box_id) = removed_id {
                    send_event(&EngineEvent::PlayerUiTextBoxRemoved { id: box_id });
                }
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiButton { payload }) => {
                match self.add_player_ui_button(payload) {
                    Ok(_) => {}
                    Err(message) => {
                        send_event(&EngineEvent::Error { message });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiTemplate { template }) => {
                if let Err(message) = self.add_player_ui_template(&template) {
                    send_event(&EngineEvent::Error { message });
                }
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiTextInput { font_path }) => {
                if let Err(message) = self.add_player_ui_text_input(&font_path) {
                    send_event(&EngineEvent::Error { message });
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemovePlayerUiTextInput { id }) => {
                if let Some(id) = id {
                    self.remove_player_ui_text_input(id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiRange) => {
                if let Err(message) = self.add_player_ui_range() {
                    send_event(&EngineEvent::Error { message });
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemovePlayerUiRange { id }) => {
                if let Some(id) = id {
                    self.remove_player_ui_range(id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiSelect) => {
                if let Err(message) = self.add_player_ui_select() {
                    send_event(&EngineEvent::Error { message });
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemovePlayerUiSelect { id }) => {
                if let Some(id) = id {
                    self.remove_player_ui_select(id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiRadioGroup) => {
                if let Err(message) = self.add_player_ui_radio_group() {
                    send_event(&EngineEvent::Error { message });
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemovePlayerUiRadioGroup { id }) => {
                if let Some(id) = id {
                    self.remove_player_ui_radio_group(id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetPlayerMaxLife { max_health }) => {
                self.set_authored_max_life(max_health);
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiLifeBar) => {
                if let Err(message) = self.add_player_ui_life_bar() {
                    send_event(&EngineEvent::Error { message });
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemovePlayerUiLifeBar { id }) => {
                if let Some(id) = id {
                    self.remove_player_ui_life_bar(id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemovePlayerUiButton { id }) => {
                if let Some(button_id) = id
                    && self.remove_player_ui_button(button_id)
                {
                    send_event(&EngineEvent::PlayerUiButtonRemoved { id: button_id });
                }
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiImage { image_path }) => {
                match self.add_player_ui_image(&image_path) {
                    Ok(_) => {}
                    Err(message) => {
                        send_event(&EngineEvent::Error { message });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemovePlayerUiImage { id }) => {
                if let Some(image_id) = id {
                    let _ = self.remove_player_ui_image(image_id);
                } else {
                    let _ = self.remove_selected_player_ui_image();
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetPlayerUiObjectDraw { active }) => {
                self.set_player_ui_object_draw(active);
            }
            EngineCommand::Common(EngineCommandCommon::RemovePlayerUiObject { id }) => {
                if let Some(object_id) = id {
                    let _ = self.remove_player_ui_object(object_id);
                } else if let Some(object_id) = self.player_ui_selected_object_id {
                    let _ = self.remove_player_ui_object(object_id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::ListPlayerUiElements) => {
                send_event(&EngineEvent::PlayerUiElements {
                    elements: self.player_ui_elements(),
                });
            }
            EngineCommand::Common(EngineCommandCommon::SetPlayerUiHudElementProps {
                element_kind,
                id,
                center,
                size,
                locked,
                z_index,
                text,
                label,
                visible,
                shape_type,
                round,
                background_color,
                text_color,
                border_color,
                border_weight,
                texture_path,
                hover_background_color,
                pressed_background_color,
                hover_text_color,
                pressed_text_color,
                hover_sound,
                select_sound,
                font_path,
                font_size,
                padding_x,
                padding_y,
                placeholder,
                max_length,
                read_only,
                range_value,
                range_min,
                range_max,
                range_step,
                options,
                selected_index,
                fill_color,
                life_show_text,
                animation,
                animation_duration,
                animation_delay,
                animation_loop,
                exit_animation,
                exit_animation_duration,
                exit_animation_delay,
                exit_animation_loop,
                preview_animation,
            }) => {
                let style = rai_engine_core::player_ui::HudElementStyleProps {
                    shape_type,
                    round,
                    background_color,
                    text_color,
                    border_color,
                    border_weight,
                    texture_path,
                    hover_background_color,
                    pressed_background_color,
                    hover_text_color,
                    pressed_text_color,
                    hover_sound,
                    select_sound,
                    font_path,
                    font_size,
                    padding_x,
                    padding_y,
                    placeholder,
                    max_length,
                    read_only,
                    range_value,
                    range_min,
                    range_max,
                    range_step,
                    options,
                    selected_index,
                    fill_color,
                    life_show_text,
                    animation,
                    animation_duration,
                    animation_delay,
                    animation_loop,
                    exit_animation,
                    exit_animation_duration,
                    exit_animation_delay,
                    exit_animation_loop,
                };
                match self.set_player_ui_hud_element_props(
                    &element_kind,
                    id,
                    locked,
                    z_index,
                    text,
                    label,
                    visible,
                    &style,
                    center,
                    size,
                ) {
                    Ok(()) => {
                        if let Some(direction) = preview_animation {
                            self.start_player_ui_edit_animation_preview(
                                &element_kind,
                                id,
                                direction,
                            );
                        }
                    }
                    Err(message) => {
                        send_event(&EngineEvent::Error { message });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetPlayerUiObjectStyle {
                id,
                fill_color,
                texture_path,
                clear_texture,
                live,
                skip_undo,
            }) => {
                if let Err(message) = self.set_player_ui_object_style(
                    id,
                    fill_color,
                    texture_path,
                    clear_texture,
                    live,
                    skip_undo,
                ) {
                    send_event(&EngineEvent::Error { message });
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetPlayerUiButtonScript {
                scope,
                screen_id,
                id,
                source,
            }) => {
                let key = format!("{scope}:{screen_id}");
                if let Some(button) = self
                    .player_ui_buttons
                    .get_mut(&key)
                    .and_then(|buttons| buttons.iter_mut().find(|button| button.id == id))
                {
                    button.script_rhai = source;
                    self.script_engine.clear_ui_element_script_cache();
                    self.rebuild_player_ui_overlay();
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetPlayerUiLifeBarScript {
                scope,
                screen_id,
                id,
                source,
            }) => {
                let key = format!("{scope}:{screen_id}");
                if let Some(bar) = self
                    .player_ui_life_bars
                    .get_mut(&key)
                    .and_then(|bars| bars.iter_mut().find(|bar| bar.id == id))
                {
                    bar.script_rhai = source;
                    self.script_engine.clear_ui_element_script_cache();
                }
            }
            EngineCommand::Common(EngineCommandCommon::SyncPlayerUiScreens { screens }) => {
                self.set_ui_screen_catalog("player", &screens);
            }
            EngineCommand::Common(EngineCommandCommon::SetItemCatalog { items }) => {
                self.script_engine
                    .set_item_catalog(items.into_iter().map(|item| (item.id, item.name)));
            }
            EngineCommand::Common(EngineCommandCommon::SyncUiMenus { screens }) => {
                self.set_ui_screen_catalog("menu", &screens);
            }
            EngineCommand::Common(EngineCommandCommon::SyncUiOverlays { kind, screens }) => {
                self.set_ui_screen_catalog(&kind, &screens);
            }
            EngineCommand::Common(EngineCommandCommon::SyncUiSelection { scenes }) => {
                self.set_ui_selections(&scenes);
            }
            EngineCommand::Common(EngineCommandCommon::DuplicatePlayerUiScreen {
                kind,
                source,
                screen,
            }) => {
                self.duplicate_player_ui_screen(&kind, &source, screen);
            }
            EngineCommand::Common(EngineCommandCommon::SetPreviewPlaying { playing }) => {
                if self.preview_playing == playing {
                    return None;
                }

                if playing {
                    self.cancel_fuse_entities();
                    self.cancel_cut_entities();
                    self.deactivate_cut();
                }
                if playing && self.player_ui_edit_active {
                    self.apply_player_ui_edit_mode(false, None, None);
                }
                if !playing && self.ui_menu_open() {
                    self.dismiss_ui_menu();
                }
                self.game_menu.script_sounds.clear();

                if playing {
                    self.reset_piece_animations_for_play();
                    self.prepare_play_reset();
                    self.begin_play_session();
                }
                self.preview_playing = playing;
                if playing {
                    self.footsteps.reset_entities();
                } else {
                    self.footsteps.reset_play();
                }
                if playing {
                    self.script_hud.begin_play(
                        &self.player_ui_buttons,
                        &self.player_ui_text_boxes,
                        &self.player_ui_images,
                    );
                } else {
                    self.script_hud = Default::default();
                }
                self.script_engine.reset_game_state();
                self.reset_player_life();
                if !playing {
                    // Un menú abierto nunca sobrevive al fin de play.
                    self.player_ui_active_menu_screen_id = None;
                    self.player_ui_menu_focused_id = None;
                    self.player_ui_menu_pressed_id = None;
                    self.script_engine.clear_ui_script();
                    self.script_engine.sync_ui_menu_readback(false);
                }
                self.apply_player_ui_play_hud(playing);
                if playing {
                    self.apply_entry_state();
                }

                if playing {
                    self.clear_active_projectiles();
                    self.capture_preview_editor_snapshots();
                    self.reset_play_controller_motion();
                    self.ensure_play_character_kinematic_only();
                    // Primera persona: ojo dentro de la cabeza. El shader recorta
                    // la geometría cercana para no ver el interior del rostro.
                    self.play_camera_eye_position = self.play_character_head_world();
                    self.capture_play_camera_follow_offset();
                    self.active_tool = ActiveTool::None;
                    // Reutilizar en vez de reasignar: el frame de editor anterior puede
                    // seguir leyendo el buffer al entrar en play.
                    crate::engine3d::gizmo::write_triangles(
                        &self.vulkan,
                        &mut self.tool_overlay_buffer,
                        &[],
                    );
                    if self.pivot_edit_mode.is_some() {
                        self.pivot_edit_mode = None;
                    }
                    if self.logical_area_mode.is_some() {
                        self.logical_area_mode = None;
                    }

                    if self.selected_entity.take().is_some() || !self.selected_entities.is_empty() {
                        self.selected_entities.clear();
                        send_event(&EngineEvent::EntityDeselected);
                    }
                    if self.hovered_entity.take().is_some() {
                        send_event(&EngineEvent::EntityUnhovered);
                    }
                    self.hovered_gizmo_axis = None;
                    self.active_gizmo_axis = None;

                    self.script_engine.clear_control_script_cache();
                    self.restore_preview_editor_snapshots_on_enter();
                    self.capture_play_session_rotation_baselines();
                    self.rescue_from_terrain();
                    self.run_scene_script_on_play_start();
                    self.start_npc_ai();
                    self.apply_player_settings();
                } else {
                    self.clear_active_projectiles();
                    self.end_play_piece_animations();
                    self.script_engine.reset_scene_play_state();
                    for id in self.active_model_clips.keys().copied().collect::<Vec<_>>() {
                        self.stop_model_clip(id);
                    }
                    let active: Vec<(u32, String)> = self
                        .active_animations
                        .iter()
                        .map(|(&id, a)| (id, a.animation_id.clone()))
                        .collect();
                    self.active_animations.clear();
                    for (entity_id, anim_name) in active {
                        self.script_engine.detach_animation_scripts(entity_id);
                        self.show_first_frame_of_animation(entity_id, &anim_name);
                    }
                    self.stop_audio_internal();
                    self.stop_npc_ai();
                    self.end_play_session();
                    self.clear_preview_editor_snapshots();
                    self.reset_play_controller_motion();
                    self.sync_fps_camera_mode();
                    self.emit_play_character_view_changed(false);
                    self.finish_play_scenes();
                }

                self.execution_overlaps.clear();

                log::info!(
                    "[preview] modo {}",
                    if playing { "juego" } else { "editor" }
                );
            }
            other => return Some(other),
        }
        None
    }
}
