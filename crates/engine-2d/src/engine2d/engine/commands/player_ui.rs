use crate::engine2d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent, send_event};

use super::super::State;

impl State {
    pub(super) fn handle_player_ui_command(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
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
                if let Err(message) = self.add_player_ui_button(payload) {
                    send_event(&EngineEvent::Error { message });
                }
            }
            EngineCommand::Common(EngineCommandCommon::AddPlayerUiTemplate { template }) => {
                let before = self.ui_all_elements().ids();
                if let Err(message) = self.add_player_ui_template(&template) {
                    send_event(&EngineEvent::Error { message });
                } else if template == "belt" {
                    // The belt has its own globe: it starts in the scene.
                    let added: Vec<u32> = self
                        .ui_all_elements()
                        .ids()
                        .difference(&before)
                        .copied()
                        .collect();
                    self.ui_keep_in_scene(&added);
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
                match self.add_player_ui_life_bar() {
                    Ok(id) => self.ui_keep_in_scene(&[id]),
                    Err(message) => send_event(&EngineEvent::Error { message }),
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
                if let Err(message) = self.add_player_ui_image(&image_path) {
                    send_event(&EngineEvent::Error { message });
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
                key,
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
                    key,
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
            EngineCommand::Common(EngineCommandCommon::SyncPlayerUiScreens { screens }) => {
                self.set_ui_screen_catalog("player", &screens);
            }
            EngineCommand::Common(EngineCommandCommon::SyncUiMenus { screens }) => {
                self.set_ui_screen_catalog("menu", &screens);
            }
            EngineCommand::Common(EngineCommandCommon::SetPlayerUiElementScope {
                target,
                id,
                global,
            }) => {
                self.set_player_ui_element_scope(&target, id, global);
            }
            EngineCommand::Common(EngineCommandCommon::DuplicatePlayerUiScreen {
                kind,
                source,
                screen,
            }) => {
                self.duplicate_player_ui_screen(&kind, &source, screen);
            }
            EngineCommand::Common(EngineCommandCommon::DuplicatePlayerUiLifeBar { id, key }) => {
                self.duplicate_player_ui_life_bar(id, &key);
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
            EngineCommand::Common(EngineCommandCommon::SetActivePlayerUiScreen { screen_id }) => {
                match screen_id.filter(|id| !id.is_empty()) {
                    Some(id) => {
                        if let Err(message) = self.set_active_player_ui_screen(&id) {
                            send_event(&EngineEvent::Error { message });
                        }
                    }
                    None => self.clear_active_player_ui_screen(),
                }
            }
            other => return Some(other),
        }
        None
    }
}
