/// Genera `impl State` + funciones de lista para elementos comunes HUD
/// (text input, range, select, radio).
#[macro_export]
macro_rules! impl_player_ui_common {
    ($state:path, $ipc:path) => {
        use $ipc::{
            PlayerUiRadioGroupListItem, PlayerUiRangeListItem, PlayerUiSelectListItem,
            PlayerUiTextInputListItem, SavePlayerUiRadioGroupSnapshot, SavePlayerUiRangeSnapshot,
            SavePlayerUiSelectSnapshot, SavePlayerUiTextInputSnapshot,
        };

        use super::config::{
            BOX_STACK_GAP, DEFAULT_BUTTON_FONT_SIZE, DEFAULT_BUTTON_PADDING,
            HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, PlayerUiRadioGroup, PlayerUiRange,
            PlayerUiSelect, PlayerUiTextInput, default_button_size_ndc, quantize_range_value,
            radio_group_height_ndc, source_aspect_from_ndc_rect,
        };
        use super::hud_layers::next_z_index_for_screen;
        use rai_engine_core::i18n::TextValue;

        fn next_common_z_index(state: &$state, key: &str) -> i32 {
            let mut z = next_z_index_for_screen(
                state.player_ui_text_boxes.get(key).map(|v| v.as_slice()),
                state.player_ui_buttons.get(key).map(|v| v.as_slice()),
                state.player_ui_images.get(key).map(|v| v.as_slice()),
                state.player_ui_objects.get(key).map(|v| v.as_slice()),
            );
            let mut consider = |value: Option<i32>| {
                if let Some(value) = value {
                    z = z.max(value.saturating_add(1));
                }
            };
            consider(
                state
                    .player_ui_text_inputs
                    .get(key)
                    .and_then(|v| v.iter().map(|b| b.z_index).max()),
            );
            consider(
                state
                    .player_ui_ranges
                    .get(key)
                    .and_then(|v| v.iter().map(|b| b.z_index).max()),
            );
            consider(
                state
                    .player_ui_selects
                    .get(key)
                    .and_then(|v| v.iter().map(|b| b.z_index).max()),
            );
            consider(
                state
                    .player_ui_radios
                    .get(key)
                    .and_then(|v| v.iter().map(|b| b.z_index).max()),
            );
            z
        }

        impl $state {
            fn clear_common_selection(&mut self) {
                self.player_ui_selected_text_id = None;
                self.player_ui_selected_button_id = None;
                self.player_ui_selected_image_id = None;
                self.player_ui_selected_object_id = None;
                self.player_ui_selected_text_input_id = None;
                self.player_ui_selected_range_id = None;
                self.player_ui_selected_select_id = None;
                self.player_ui_selected_radio_id = None;
                self.player_ui_text_editing_id = None;
                self.player_ui_text_drag = None;
            }

            pub fn add_player_ui_text_input(&mut self, font_path: &str) -> Result<u32, String> {
                if !self.player_ui_edit_active {
                    return Err("modo edición UI inactivo".into());
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;
                // Fuente vacía = fuente por defecto del motor (el render la resuelve
                // con `ensure_font("")`); una ruta no vacía debe estar registrada.
                let font_name = if font_path.trim().is_empty() {
                    String::new()
                } else {
                    match $crate::resource_id::name_of_path(&self.font_store, font_path) {
                        Some(name) => name.to_string(),
                        None => return Err(format!("fuente no registrada: {font_path}")),
                    }
                };
                let id = self.player_ui_text_next_id;
                self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);
                let index = self.player_ui_text_inputs.get(&key).map_or(0, |v| v.len());
                let (w, h) = default_button_size_ndc("rect");
                let z_index = next_common_z_index(self, &key);
                self.push_undo_player_ui_hud();
                let entry = PlayerUiTextInput {
                    id,
                    label: String::new(),
                    visible: true,
                    text: TextValue::literal(""),
                    placeholder: "Text".to_string(),
                    max_length: 0,
                    read_only: false,
                    font_path: font_path.to_string(),
                    font_name,
                    font_size: DEFAULT_BUTTON_FONT_SIZE,
                    padding_x: DEFAULT_BUTTON_PADDING,
                    padding_y: DEFAULT_BUTTON_PADDING,
                    center_x: 0.0,
                    center_y: 0.12_f32 - index as f32 * BOX_STACK_GAP,
                    width: w,
                    height: h,
                    source_aspect: source_aspect_from_ndc_rect(
                        w,
                        h,
                        HUD_REFERENCE_WIDTH_PX,
                        HUD_REFERENCE_HEIGHT_PX,
                    ),
                    z_index,
                    locked: false,
                    animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    animation_loop: false,
                    exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    exit_animation_loop: false,
                };
                self.player_ui_text_inputs
                    .entry(key)
                    .or_default()
                    .push(entry);
                self.clear_common_selection();
                self.player_ui_selected_text_input_id = Some(id);
                self.player_ui_marked_elements = vec![
                    rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::TextInput(id),
                ];
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                Ok(id)
            }

            pub fn remove_player_ui_text_input(&mut self, id: u32) -> bool {
                let Some(key) = self.player_ui_screen_key() else {
                    return false;
                };
                if !self
                    .player_ui_text_inputs
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|b| b.id == id))
                {
                    return false;
                }
                self.push_undo_player_ui_hud();
                let Some(list) = self.player_ui_text_inputs.get_mut(&key) else {
                    return false;
                };
                list.retain(|b| b.id != id);
                if self.player_ui_selected_text_input_id == Some(id) {
                    self.player_ui_selected_text_input_id = None;
                }
                self.player_ui_text_drag = None;
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                true
            }

            pub fn add_player_ui_range(&mut self) -> Result<u32, String> {
                if !self.player_ui_edit_active {
                    return Err("modo edición UI inactivo".into());
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;
                let id = self.player_ui_text_next_id;
                self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);
                let index = self.player_ui_ranges.get(&key).map_or(0, |v| v.len());
                let (w, h) = default_button_size_ndc("rect");
                let z_index = next_common_z_index(self, &key);
                self.push_undo_player_ui_hud();
                let entry = PlayerUiRange {
                    id,
                    label: String::new(),
                    visible: true,
                    value: 0.0,
                    min: 0.0,
                    max: 100.0,
                    step: 1.0,
                    center_x: 0.0,
                    center_y: 0.12_f32 - index as f32 * BOX_STACK_GAP,
                    width: w,
                    height: h,
                    source_aspect: source_aspect_from_ndc_rect(
                        w,
                        h,
                        HUD_REFERENCE_WIDTH_PX,
                        HUD_REFERENCE_HEIGHT_PX,
                    ),
                    z_index,
                    locked: false,
                    animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    animation_loop: false,
                    exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    exit_animation_loop: false,
                };
                self.player_ui_ranges.entry(key).or_default().push(entry);
                self.clear_common_selection();
                self.player_ui_selected_range_id = Some(id);
                self.player_ui_marked_elements = vec![
                    rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Range(id),
                ];
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                Ok(id)
            }

            pub fn remove_player_ui_range(&mut self, id: u32) -> bool {
                let Some(key) = self.player_ui_screen_key() else {
                    return false;
                };
                if !self
                    .player_ui_ranges
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|b| b.id == id))
                {
                    return false;
                }
                self.push_undo_player_ui_hud();
                let Some(list) = self.player_ui_ranges.get_mut(&key) else {
                    return false;
                };
                list.retain(|b| b.id != id);
                if self.player_ui_selected_range_id == Some(id) {
                    self.player_ui_selected_range_id = None;
                }
                self.player_ui_text_drag = None;
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                true
            }

            pub fn add_player_ui_select(&mut self) -> Result<u32, String> {
                if !self.player_ui_edit_active {
                    return Err("modo edición UI inactivo".into());
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;
                let id = self.player_ui_text_next_id;
                self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);
                let index = self.player_ui_selects.get(&key).map_or(0, |v| v.len());
                let (w, h) = default_button_size_ndc("rect");
                let z_index = next_common_z_index(self, &key);
                self.push_undo_player_ui_hud();
                let entry = PlayerUiSelect {
                    id,
                    label: String::new(),
                    visible: true,
                    options: vec!["Option 1".to_string(), "Option 2".to_string()],
                    selected: 0,
                    font_path: String::new(),
                    font_name: String::new(),
                    font_size: DEFAULT_BUTTON_FONT_SIZE,
                    padding_x: DEFAULT_BUTTON_PADDING,
                    padding_y: DEFAULT_BUTTON_PADDING,
                    center_x: 0.0,
                    center_y: 0.12_f32 - index as f32 * BOX_STACK_GAP,
                    width: w,
                    height: h,
                    source_aspect: source_aspect_from_ndc_rect(
                        w,
                        h,
                        HUD_REFERENCE_WIDTH_PX,
                        HUD_REFERENCE_HEIGHT_PX,
                    ),
                    z_index,
                    locked: false,
                    animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    animation_loop: false,
                    exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    exit_animation_loop: false,
                };
                self.player_ui_selects.entry(key).or_default().push(entry);
                self.clear_common_selection();
                self.player_ui_selected_select_id = Some(id);
                self.player_ui_marked_elements = vec![
                    rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Select(id),
                ];
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                Ok(id)
            }

            pub fn remove_player_ui_select(&mut self, id: u32) -> bool {
                let Some(key) = self.player_ui_screen_key() else {
                    return false;
                };
                if !self
                    .player_ui_selects
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|b| b.id == id))
                {
                    return false;
                }
                self.push_undo_player_ui_hud();
                let Some(list) = self.player_ui_selects.get_mut(&key) else {
                    return false;
                };
                list.retain(|b| b.id != id);
                if self.player_ui_selected_select_id == Some(id) {
                    self.player_ui_selected_select_id = None;
                }
                self.player_ui_text_drag = None;
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                true
            }

            pub fn add_player_ui_radio_group(&mut self) -> Result<u32, String> {
                if !self.player_ui_edit_active {
                    return Err("modo edición UI inactivo".into());
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;
                let id = self.player_ui_text_next_id;
                self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);
                let index = self.player_ui_radios.get(&key).map_or(0, |v| v.len());
                let (w, _) = default_button_size_ndc("rect");
                let options = vec!["Option 1".to_string(), "Option 2".to_string()];
                let height = radio_group_height_ndc(
                    options.len(),
                    DEFAULT_BUTTON_FONT_SIZE,
                    DEFAULT_BUTTON_PADDING,
                );
                let z_index = next_common_z_index(self, &key);
                self.push_undo_player_ui_hud();
                let entry = PlayerUiRadioGroup {
                    id,
                    label: String::new(),
                    visible: true,
                    options,
                    selected: 0,
                    font_path: String::new(),
                    font_name: String::new(),
                    font_size: DEFAULT_BUTTON_FONT_SIZE,
                    padding_x: DEFAULT_BUTTON_PADDING,
                    padding_y: DEFAULT_BUTTON_PADDING,
                    center_x: 0.0,
                    center_y: 0.12_f32 - index as f32 * BOX_STACK_GAP,
                    width: w,
                    height,
                    source_aspect: source_aspect_from_ndc_rect(
                        w,
                        height,
                        HUD_REFERENCE_WIDTH_PX,
                        HUD_REFERENCE_HEIGHT_PX,
                    ),
                    z_index,
                    locked: false,
                    animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    animation_loop: false,
                    exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
                    exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
                    exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
                    exit_animation_loop: false,
                };
                self.player_ui_radios.entry(key).or_default().push(entry);
                self.clear_common_selection();
                self.player_ui_selected_radio_id = Some(id);
                self.player_ui_marked_elements = vec![
                    rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::Radio(id),
                ];
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                Ok(id)
            }

            pub fn remove_player_ui_radio_group(&mut self, id: u32) -> bool {
                let Some(key) = self.player_ui_screen_key() else {
                    return false;
                };
                if !self
                    .player_ui_radios
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|b| b.id == id))
                {
                    return false;
                }
                self.push_undo_player_ui_hud();
                let Some(list) = self.player_ui_radios.get_mut(&key) else {
                    return false;
                };
                list.retain(|b| b.id != id);
                if self.player_ui_selected_radio_id == Some(id) {
                    self.player_ui_selected_radio_id = None;
                }
                self.player_ui_text_drag = None;
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                true
            }

            pub fn import_player_ui_text_inputs_from_save(
                &mut self,
                items: &[SavePlayerUiTextInputSnapshot],
            ) {
                self.player_ui_text_inputs.clear();
                for snap in items {
                    let key = format!("{}:{}", snap.scope, snap.screen_id);
                    self.player_ui_text_inputs
                        .entry(key)
                        .or_default()
                        .push(PlayerUiTextInput {
                            id: snap.id,
                            label: snap.label.clone(),
                            visible: snap.visible,
                            text: snap.text.clone(),
                            placeholder: snap.placeholder.clone(),
                            max_length: snap.max_length,
                            read_only: snap.read_only,
                            font_path: snap.font_path.clone(),
                            font_name: snap.font_name.clone(),
                            font_size: snap.font_size.clamp(
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                            ),
                            padding_x: snap.padding_x.max(0.0),
                            padding_y: snap.padding_y.max(0.0),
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
                if self.player_ui_edit_active {
                    self.rebuild_player_ui_overlay();
                }
            }

            pub fn import_player_ui_ranges_from_save(
                &mut self,
                items: &[SavePlayerUiRangeSnapshot],
            ) {
                self.player_ui_ranges.clear();
                for snap in items {
                    let key = format!("{}:{}", snap.scope, snap.screen_id);
                    let (min, max) = if snap.min <= snap.max {
                        (snap.min, snap.max)
                    } else {
                        (snap.max, snap.min)
                    };
                    self.player_ui_ranges
                        .entry(key)
                        .or_default()
                        .push(PlayerUiRange {
                            id: snap.id,
                            label: snap.label.clone(),
                            visible: snap.visible,
                            value: quantize_range_value(snap.value, min, max, snap.step.max(0.0)),
                            min,
                            max,
                            step: snap.step.max(0.0),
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
                if self.player_ui_edit_active {
                    self.rebuild_player_ui_overlay();
                }
            }

            pub fn import_player_ui_selects_from_save(
                &mut self,
                items: &[SavePlayerUiSelectSnapshot],
            ) {
                self.player_ui_selects.clear();
                for snap in items {
                    let key = format!("{}:{}", snap.scope, snap.screen_id);
                    let selected = if snap.options.is_empty() {
                        0
                    } else {
                        snap.selected.min(snap.options.len() - 1)
                    };
                    self.player_ui_selects
                        .entry(key)
                        .or_default()
                        .push(PlayerUiSelect {
                            id: snap.id,
                            label: snap.label.clone(),
                            visible: snap.visible,
                            options: snap.options.clone(),
                            selected,
                            font_path: snap.font_path.clone(),
                            font_name: snap.font_name.clone(),
                            font_size: snap.font_size.clamp(
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                            ),
                            padding_x: snap.padding_x.max(0.0),
                            padding_y: snap.padding_y.max(0.0),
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
                if self.player_ui_edit_active {
                    self.rebuild_player_ui_overlay();
                }
            }

            pub fn import_player_ui_radios_from_save(
                &mut self,
                items: &[SavePlayerUiRadioGroupSnapshot],
            ) {
                self.player_ui_radios.clear();
                for snap in items {
                    let key = format!("{}:{}", snap.scope, snap.screen_id);
                    let selected = if snap.options.is_empty() {
                        0
                    } else {
                        snap.selected.min(snap.options.len() - 1)
                    };
                    self.player_ui_radios
                        .entry(key)
                        .or_default()
                        .push(PlayerUiRadioGroup {
                            id: snap.id,
                            label: snap.label.clone(),
                            visible: snap.visible,
                            options: snap.options.clone(),
                            selected,
                            font_path: snap.font_path.clone(),
                            font_name: snap.font_name.clone(),
                            font_size: snap.font_size.clamp(
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                            ),
                            padding_x: snap.padding_x.max(0.0),
                            padding_y: snap.padding_y.max(0.0),
                            center_x: snap.center_x,
                            center_y: snap.center_y,
                            width: snap.width,
                            // El alto del grupo lo manda el contenido, no el aspecto.
                            height: radio_group_height_ndc(
                                snap.options.len(),
                                snap.font_size.max(0.0),
                                snap.padding_y.max(0.0),
                            ),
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
                if self.player_ui_edit_active {
                    self.rebuild_player_ui_overlay();
                }
            }
        }

        pub fn list_text_inputs_for_event(
            state: &$state,
            key: &str,
        ) -> Vec<PlayerUiTextInputListItem> {
            state
                .player_ui_text_inputs
                .get(key)
                .map(|list| {
                    list.iter()
                        .map(|b| PlayerUiTextInputListItem {
                            id: b.id,
                            label: b.label.clone(),
                            visible: b.visible,
                            text: b.text.clone(),
                            placeholder: b.placeholder.clone(),
                            max_length: b.max_length,
                            read_only: b.read_only,
                            font_path: b.font_path.clone(),
                            font_name: b.font_name.clone(),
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

        pub fn list_ranges_for_event(state: &$state, key: &str) -> Vec<PlayerUiRangeListItem> {
            state
                .player_ui_ranges
                .get(key)
                .map(|list| {
                    list.iter()
                        .map(|b| PlayerUiRangeListItem {
                            id: b.id,
                            label: b.label.clone(),
                            visible: b.visible,
                            value: b.value,
                            min: b.min,
                            max: b.max,
                            step: b.step,
                            z_index: b.z_index,
                            locked: b.locked,
                            animations: b.animation_fields(),
                        })
                        .collect()
                })
                .unwrap_or_default()
        }

        pub fn list_selects_for_event(state: &$state, key: &str) -> Vec<PlayerUiSelectListItem> {
            state
                .player_ui_selects
                .get(key)
                .map(|list| {
                    list.iter()
                        .map(|b| PlayerUiSelectListItem {
                            id: b.id,
                            label: b.label.clone(),
                            visible: b.visible,
                            options: b.options.clone(),
                            selected: b.selected,
                            font_path: b.font_path.clone(),
                            font_name: b.font_name.clone(),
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

        pub fn list_radios_for_event(state: &$state, key: &str) -> Vec<PlayerUiRadioGroupListItem> {
            state
                .player_ui_radios
                .get(key)
                .map(|list| {
                    list.iter()
                        .map(|b| PlayerUiRadioGroupListItem {
                            id: b.id,
                            label: b.label.clone(),
                            visible: b.visible,
                            options: b.options.clone(),
                            selected: b.selected,
                            font_path: b.font_path.clone(),
                            font_name: b.font_name.clone(),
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
