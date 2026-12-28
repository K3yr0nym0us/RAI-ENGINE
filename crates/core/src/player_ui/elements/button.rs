/// Genera `impl State` + `list_buttons_for_event` para botones HUD.
#[macro_export]
macro_rules! impl_player_ui_button {
    ($state:path, $ipc:path) => {
        use $ipc::{
            AddPlayerUiButtonPayload, EngineEvent, PlayerUiButtonListItem,
            SavePlayerUiButtonSnapshot, send_event,
        };

        use super::config::{
            BOX_STACK_GAP, DEFAULT_BUTTON_FONT_SIZE, DEFAULT_BUTTON_PADDING,
            HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, PlayerUiButton,
            default_button_size_ndc, parse_hex_color_rgba, source_aspect_from_ndc_rect,
        };

        impl $state {
            pub fn add_player_ui_button(
                &mut self,
                payload: AddPlayerUiButtonPayload,
            ) -> Result<u32, String> {
                if !self.player_ui_edit_active {
                    return Err("modo edici�n UI inactivo".into());
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;

                let font_name = if payload.font_name.trim().is_empty() {
                    $crate::resource_id::name_of_path(&self.font_store, &payload.font_path)
                        .map(str::to_string)
                        .unwrap_or_default()
                } else {
                    payload.font_name
                };

                if !payload.font_path.is_empty()
                    && $crate::resource_id::name_of_path(&self.font_store, &payload.font_path)
                        .is_none()
                {
                    return Err(format!("fuente no registrada: {}", payload.font_path));
                }

                let id = self.player_ui_text_next_id;
                self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);

                let index = self.player_ui_buttons.get(&key).map_or(0, |v| v.len());
                let (w, h) = default_button_size_ndc(&payload.shape_type);
                let source_aspect = source_aspect_from_ndc_rect(
                    w,
                    h,
                    HUD_REFERENCE_WIDTH_PX,
                    HUD_REFERENCE_HEIGHT_PX,
                );
                let center_y = 0.12_f32 - index as f32 * BOX_STACK_GAP;
                let z_index = super::hud_layers::next_z_index_for_screen(
                    self.player_ui_text_boxes.get(&key).map(|v| v.as_slice()),
                    self.player_ui_buttons.get(&key).map(|v| v.as_slice()),
                    self.player_ui_images.get(&key).map(|v| v.as_slice()),
                    self.player_ui_objects.get(&key).map(|v| v.as_slice()),
                );

                let bg_alpha = payload.transparency_background;
                let text_alpha = payload.transparency_text;
                self.push_undo_player_ui_hud();

                let entry = PlayerUiButton {
                    id,
                    label: String::new(),
                    role: format!("button_{id}"),
                    visible: true,
                    script_rhai: String::new(),
                    shape_type: payload.shape_type,
                    round: payload.round,
                    background_color: parse_hex_color_rgba(&payload.background_color, bg_alpha),
                    texture_path: payload.texture_path.filter(|p| !p.is_empty()),
                    transparency_background: (bg_alpha / 100.0).clamp(0.0, 1.0),
                    text: $crate::i18n::TextValue::literal(payload.text),
                    text_color: parse_hex_color_rgba(&payload.text_color, text_alpha),
                    transparency_text: (text_alpha / 100.0).clamp(0.0, 1.0),
                    hover_background_color: None,
                    pressed_background_color: None,
                    hover_text_color: None,
                    pressed_text_color: None,
                    hover_sound: String::new(),
                    select_sound: String::new(),
                    font_path: payload.font_path,
                    font_name,
                    font_size: DEFAULT_BUTTON_FONT_SIZE,
                    padding_x: DEFAULT_BUTTON_PADDING,
                    padding_y: DEFAULT_BUTTON_PADDING,
                    border_color: parse_hex_color_rgba(&payload.border_color, 100.0),
                    border_weight: payload.border_weight.max(0.0),
                    center_x: 0.0,
                    center_y,
                    width: w,
                    height: h,
                    source_aspect,
                    z_index,
                    locked: false,
                    animation: $crate::player_ui::HudElementAnimation::None,
                    animation_duration: $crate::player_ui::DEFAULT_ANIMATION_DURATION,
                    animation_delay: $crate::player_ui::DEFAULT_ANIMATION_DELAY,
                    animation_loop: false,
                    exit_animation: $crate::player_ui::HudElementAnimation::None,
                    exit_animation_duration: $crate::player_ui::DEFAULT_ANIMATION_DURATION,
                    exit_animation_delay: $crate::player_ui::DEFAULT_ANIMATION_DELAY,
                    exit_animation_loop: false,
                };

                self.player_ui_buttons
                    .entry(key)
                    .or_default()
                    .push(entry.clone());
                self.player_ui_selected_button_id = Some(id);
                self.player_ui_marked_elements =
                    vec![$crate::player_ui::text_input::types::PlayerUiHitTarget::Button(id)];
                self.player_ui_selected_text_id = None;
                self.player_ui_selected_image_id = None;
                self.player_ui_selected_object_id = None;
                self.player_ui_text_editing_id = None;
                self.player_ui_text_drag = None;
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                send_event(&EngineEvent::PlayerUiButtonAdded {
                    id: entry.id,
                    text: entry.text.source_text().to_string(),
                    font_name: entry.font_name.clone(),
                });
                Ok(id)
            }

            pub fn remove_player_ui_button(&mut self, id: u32) -> bool {
                let Some(key) = self.player_ui_screen_key() else {
                    return false;
                };
                if !self
                    .player_ui_buttons
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|b| b.id == id))
                {
                    return false;
                }
                self.push_undo_player_ui_hud();
                let Some(list) = self.player_ui_buttons.get_mut(&key) else {
                    return false;
                };
                list.retain(|b| b.id != id);
                if self.player_ui_selected_button_id == Some(id) {
                    self.player_ui_selected_button_id = None;
                }
                self.player_ui_text_drag = None;
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                log::info!("[player-ui] bot�n eliminado: id={id}");
                true
            }

            pub fn import_player_ui_buttons_from_save(
                &mut self,
                buttons: &[SavePlayerUiButtonSnapshot],
            ) {
                self.player_ui_buttons.clear();
                for snap in buttons {
                    let key = format!("{}:{}", snap.scope, snap.screen_id);
                    self.player_ui_buttons
                        .entry(key)
                        .or_default()
                        .push(PlayerUiButton {
                            id: snap.id,
                            label: snap.label.clone(),
                            role: snap.role.clone(),
                            visible: snap.visible,
                            script_rhai: snap.script_rhai.clone(),
                            shape_type: snap.shape_type.clone(),
                            round: snap.round,
                            background_color: [
                                snap.background_color[0],
                                snap.background_color[1],
                                snap.background_color[2],
                                snap.background_color[3],
                            ],
                            texture_path: snap.texture_path.clone(),
                            transparency_background: snap.transparency_background,
                            text: snap.text.clone(),
                            text_color: [
                                snap.text_color[0],
                                snap.text_color[1],
                                snap.text_color[2],
                                snap.text_color[3],
                            ],
                            transparency_text: snap.transparency_text,
                            hover_background_color: snap.hover_background_color,
                            pressed_background_color: snap.pressed_background_color,
                            hover_text_color: snap.hover_text_color,
                            pressed_text_color: snap.pressed_text_color,
                            hover_sound: snap.hover_sound.clone(),
                            select_sound: snap.select_sound.clone(),
                            font_path: snap.font_path.clone(),
                            font_name: snap.font_name.clone(),
                            font_size: snap.font_size.clamp(
                                $crate::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                                $crate::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                            ),
                            padding_x: if snap.padding_x.is_finite() {
                                snap.padding_x.clamp(
                                    $crate::player_ui::BUTTON_PADDING_RANGE.0,
                                    $crate::player_ui::BUTTON_PADDING_RANGE.1,
                                )
                            } else {
                                DEFAULT_BUTTON_PADDING
                            },
                            padding_y: if snap.padding_y.is_finite() {
                                snap.padding_y.clamp(
                                    $crate::player_ui::BUTTON_PADDING_RANGE.0,
                                    $crate::player_ui::BUTTON_PADDING_RANGE.1,
                                )
                            } else {
                                DEFAULT_BUTTON_PADDING
                            },
                            border_color: [
                                snap.border_color[0],
                                snap.border_color[1],
                                snap.border_color[2],
                                snap.border_color[3],
                            ],
                            border_weight: snap.border_weight,
                            center_x: snap.center_x,
                            center_y: snap.center_y,
                            width: snap.width,
                            height: snap.height,
                            source_aspect: snap.source_aspect.filter(|a| *a > 0.0).unwrap_or_else(
                                || {
                                    source_aspect_from_ndc_rect(
                                        snap.width,
                                        snap.height,
                                        HUD_REFERENCE_WIDTH_PX,
                                        HUD_REFERENCE_HEIGHT_PX,
                                    )
                                },
                            ),
                            z_index: snap.z_index,
                            locked: snap.locked,
                            animation: snap.animations.animation,
                            animation_duration: snap.animations.animation_duration,
                            animation_delay: snap.animations.animation_delay,
                            animation_loop: snap.animations.animation_loop,
                            exit_animation: snap.animations.exit_animation,
                            exit_animation_duration: snap.animations.exit_animation_duration,
                            exit_animation_delay: snap.animations.exit_animation_delay,
                            exit_animation_loop: snap.animations.exit_animation_loop,
                        });
                    self.player_ui_text_next_id =
                        self.player_ui_text_next_id.max(snap.id.saturating_add(1));
                }
                // Heights stay authored; the render-time Y transform adapts them.
                if self.player_ui_edit_active {
                    self.rebuild_player_ui_overlay();
                }
            }
        }

        pub fn list_buttons_for_event(state: &$state, key: &str) -> Vec<PlayerUiButtonListItem> {
            state
                .player_ui_buttons
                .get(key)
                .map(|list| {
                    list.iter()
                        .map(|b| PlayerUiButtonListItem {
                            id: b.id,
                            label: b.label.clone(),
                            role: b.role.clone(),
                            script_rhai: b.script_rhai.clone(),
                            visible: b.visible,
                            text: b.text.clone(),
                            shape_type: b.shape_type.clone(),
                            round: b.round,
                            background_color: b.background_color,
                            texture_path: b.texture_path.clone(),
                            transparency_background: b.transparency_background,
                            text_color: b.text_color,
                            transparency_text: b.transparency_text,
                            font_path: b.font_path.clone(),
                            font_name: b.font_name.clone(),
                            border_color: b.border_color,
                            border_weight: b.border_weight,
                            hover_background_color: b.hover_background_color,
                            pressed_background_color: b.pressed_background_color,
                            hover_text_color: b.hover_text_color,
                            pressed_text_color: b.pressed_text_color,
                            hover_sound: b.hover_sound.clone(),
                            select_sound: b.select_sound.clone(),
                            font_size: b.font_size,
                            padding_x: b.padding_x,
                            padding_y: b.padding_y,
                            z_index: b.z_index,
                            locked: b.locked,
                            animations: b.animation_fields(),
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
    };
}
