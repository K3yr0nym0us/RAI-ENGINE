/// Genera `impl State` + `list_life_bars_for_event` para barras de vida HUD.
#[macro_export]
macro_rules! impl_player_ui_life {
    ($state:path, $ipc:path) => {
        use std::collections::HashMap;

        use $ipc::{PlayerUiLifeBarListItem, SavePlayerUiLifeBarSnapshot};

        use super::config::{
            BOX_STACK_GAP, DEFAULT_BUTTON_FONT_SIZE, DEFAULT_LIFE_BACKGROUND_COLOR,
            DEFAULT_LIFE_BORDER_COLOR, DEFAULT_LIFE_FILL_COLOR, DEFAULT_LIFE_MAX_HEALTH,
            DEFAULT_TEXT_COLOR, HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX,
            LIFE_BAR_ACTIVE_READBACK_KEY, PlayerUiLifeBar, default_button_size_ndc,
            life_bar_key_for_new, resolved_active_life_bar, source_aspect_from_ndc_rect,
        };
        use super::hud_layers::next_z_index_for_screen;

        fn next_life_z_index(state: &$state, key: &str) -> i32 {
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
            consider(
                state
                    .player_ui_life_bars
                    .get(key)
                    .and_then(|v| v.iter().map(|b| b.z_index).max()),
            );
            z
        }

        impl $state {
            fn clear_life_selection(&mut self) {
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

            /// Pantallas mostradas en orden de resoluci�n de la barra activa: la de
            /// men� abierto primero; despu�s la de jugador activa. En edici�n, la de
            /// edici�n. Primera pantalla mostrada **con** barra activa gana.
            fn shown_life_screen_keys(&self) -> Vec<String> {
                let mut keys = Vec::new();
                if self.player_ui_edit_active {
                    if let Some(key) = self.player_ui_screen_key() {
                        keys.push(key);
                    }
                    return keys;
                }
                if self.preview_playing
                    && let Some(menu_id) = self.player_ui_active_menu_screen_id.as_ref()
                {
                    keys.push(format!("menu:{menu_id}"));
                }
                if let Some(player_id) = self.player_ui_active_player_screen_id.as_ref() {
                    let key = format!("player:{player_id}");
                    if !keys.contains(&key) {
                        keys.push(key);
                    }
                }
                keys
            }

            /// Barra activa resuelta: primera pantalla mostrada con barra activa
            /// (varias marcadas  menor id, ver core). Devuelve `(screen_key, bar_id)`.
            fn resolve_active_life_bar(&self) -> Option<(String, u32)> {
                for screen_key in self.shown_life_screen_keys() {
                    if let Some(list) = self.player_ui_life_bars.get(&screen_key)
                        && let Some(bar) = resolved_active_life_bar(list)
                    {
                        return Some((screen_key, bar.id));
                    }
                }
                None
            }

            /// Sincroniza el readback `engine.life(...)` con la vida de la barra
            /// activa resuelta (centinela): el getter la devuelve sea cual sea la
            /// clave que pase el script. Las entradas por clave real se conservan
            /// para callbacks internos.
            pub fn sync_life_bar_readback(&self) {
                let mut values: HashMap<String, f32> = HashMap::new();
                for list in self.player_ui_life_bars.values() {
                    for bar in list {
                        values.insert(bar.key.clone(), bar.current_health);
                    }
                }
                if let Some((screen_key, bar_id)) = self.resolve_active_life_bar()
                    && let Some(bar) = self
                        .player_ui_life_bars
                        .get(&screen_key)
                        .and_then(|list| list.iter().find(|b| b.id == bar_id))
                {
                    values.insert(
                        LIFE_BAR_ACTIVE_READBACK_KEY.to_string(),
                        bar.current_health,
                    );
                }
                self.script_engine.sync_life_readback(&values);
            }

            pub fn add_player_ui_life_bar(&mut self) -> Result<u32, String> {
                if !self.player_ui_edit_active {
                    return Err("modo edici�n UI inactivo".into());
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;
                let id = self.player_ui_text_next_id;
                self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);
                let index = self.player_ui_life_bars.get(&key).map_or(0, |v| v.len());
                let (w, h) = default_button_size_ndc("rect");
                let z_index = next_life_z_index(self, &key);
                self.push_undo_player_ui_hud();
                // Clave can�nica `"life"` si est� libre en esta pantalla (misma
                // regla que la barra por defecto); si no, fallback `life_{id}`.
                let bar_key = life_bar_key_for_new(
                    id,
                    self.player_ui_life_bars
                        .get(&key)
                        .map_or(&[][..], |v| v.as_slice()),
                );
                // Activa al nacer solo si ninguna otra de esta pantalla lo est�.
                let active = self
                    .player_ui_life_bars
                    .get(&key)
                    .is_none_or(|bars| resolved_active_life_bar(bars).is_none());
                let entry = PlayerUiLifeBar {
                    id,
                    key: bar_key,
                    visible: true,
                    script_rhai: String::new(),
                    active,
                    max_health: DEFAULT_LIFE_MAX_HEALTH,
                    current_health: DEFAULT_LIFE_MAX_HEALTH,
                    show_text: true,
                    background_color: DEFAULT_LIFE_BACKGROUND_COLOR,
                    transparency_background: 1.0,
                    fill_color: DEFAULT_LIFE_FILL_COLOR,
                    transparency_fill: 1.0,
                    text_color: DEFAULT_TEXT_COLOR,
                    transparency_text: 1.0,
                    border_color: DEFAULT_LIFE_BORDER_COLOR,
                    border_weight: 1.4,
                    round: 4.0,
                    font_path: String::new(),
                    font_name: String::new(),
                    font_size: DEFAULT_BUTTON_FONT_SIZE,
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
                    animation: $crate::player_ui::HudElementAnimation::None,
                    animation_duration: $crate::player_ui::DEFAULT_ANIMATION_DURATION,
                    animation_delay: $crate::player_ui::DEFAULT_ANIMATION_DELAY,
                    animation_loop: false,
                    exit_animation: $crate::player_ui::HudElementAnimation::None,
                    exit_animation_duration: $crate::player_ui::DEFAULT_ANIMATION_DURATION,
                    exit_animation_delay: $crate::player_ui::DEFAULT_ANIMATION_DELAY,
                    exit_animation_loop: false,
                };
                self.player_ui_life_bars.entry(key).or_default().push(entry);
                self.clear_life_selection();
                self.player_ui_selected_life_bar_id = Some(id);
                self.player_ui_marked_elements = vec![
                    $crate::player_ui::text_input::types::PlayerUiHitTarget::LifeBar(id),
                ];
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                Ok(id)
            }

            pub fn remove_player_ui_life_bar(&mut self, id: u32) -> bool {
                let Some(key) = self.player_ui_screen_key() else {
                    return false;
                };
                if !self
                    .player_ui_life_bars
                    .get(&key)
                    .is_some_and(|list| list.iter().any(|b| b.id == id))
                {
                    return false;
                }
                self.push_undo_player_ui_hud();
                let Some(list) = self.player_ui_life_bars.get_mut(&key) else {
                    return false;
                };
                list.retain(|b| b.id != id);
                if self.player_ui_selected_life_bar_id == Some(id) {
                    self.player_ui_selected_life_bar_id = None;
                }
                self.player_ui_text_drag = None;
                self.rebuild_player_ui_overlay();
                self.emit_player_ui_text_boxes_list();
                self.sync_life_bar_readback();
                true
            }

            pub fn import_player_ui_life_bars_from_save(
                &mut self,
                items: &[SavePlayerUiLifeBarSnapshot],
            ) {
                self.player_ui_life_bars.clear();
                for snap in items {
                    let key = format!("{}:{}", snap.scope, snap.screen_id);
                    let mut bar = PlayerUiLifeBar {
                        id: snap.id,
                        key: snap.key.clone(),
                        visible: snap.visible,
                        script_rhai: snap.script_rhai.clone(),
                        active: snap.active,
                        max_health: snap.max_health,
                        current_health: snap.current_health,
                        show_text: snap.show_text,
                        background_color: snap.background_color,
                        transparency_background: snap.transparency_background,
                        fill_color: snap.fill_color,
                        transparency_fill: snap.transparency_fill,
                        text_color: snap.text_color,
                        transparency_text: snap.transparency_text,
                        border_color: snap.border_color,
                        border_weight: snap.border_weight.max(0.0),
                        round: snap.round.clamp(0.0, 64.0),
                        font_path: snap.font_path.clone(),
                        font_name: snap.font_name.clone(),
                        font_size: snap.font_size.clamp(
                            $crate::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                            $crate::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                        ),
                        center_x: snap.center_x,
                        center_y: snap.center_y,
                        width: snap.width,
                        height: snap.height,
                        source_aspect: snap
                            .source_aspect
                            .filter(|a| *a > 0.0)
                            .unwrap_or_else(|| {
                                source_aspect_from_ndc_rect(
                                    snap.width,
                                    snap.height,
                                    HUD_REFERENCE_WIDTH_PX,
                                    HUD_REFERENCE_HEIGHT_PX,
                                )
                            }),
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
                    };
                    bar.sanitize_health();
                    self.player_ui_life_bars.entry(key).or_default().push(bar);
                    self.player_ui_text_next_id =
                        self.player_ui_text_next_id.max(snap.id.saturating_add(1));
                }
                // Heights stay authored; the render-time Y transform adapts them.
                self.sync_life_bar_readback();
                if self.player_ui_edit_active {
                    self.rebuild_player_ui_overlay();
                }
            }

            pub fn export_player_ui_life_bars_snapshot(&self) -> Vec<SavePlayerUiLifeBarSnapshot> {
                let mut out = Vec::new();
                for (key, items) in &self.player_ui_life_bars {
                    let Some((scope, screen_id)) = key.split_once(':') else {
                        continue;
                    };
                    for b in items {
                        out.push(SavePlayerUiLifeBarSnapshot {
                            scope: scope.to_string(),
                            screen_id: screen_id.to_string(),
                            id: b.id,
                            key: b.key.clone(),
                            visible: b.visible,
                            script_rhai: b.script_rhai.clone(),
                            active: b.active,
                            max_health: b.max_health,
                            current_health: b.current_health,
                            show_text: b.show_text,
                            background_color: b.background_color,
                            transparency_background: b.transparency_background,
                            fill_color: b.fill_color,
                            transparency_fill: b.transparency_fill,
                            text_color: b.text_color,
                            transparency_text: b.transparency_text,
                            border_color: b.border_color,
                            border_weight: b.border_weight,
                            round: b.round,
                            font_path: b.font_path.clone(),
                            font_name: b.font_name.clone(),
                            font_size: b.font_size,
                            center_x: b.center_x,
                            center_y: b.center_y,
                            width: b.width,
                            height: b.height,
                            source_aspect: Some(b.source_aspect),
                            z_index: b.z_index,
                            locked: b.locked,
                            animations: b.animation_fields(),
                        });
                    }
                }
                out.sort_by(|a, b| {
                    (a.scope.as_str(), a.screen_id.as_str(), a.id).cmp(&(
                        b.scope.as_str(),
                        b.screen_id.as_str(),
                        b.id,
                    ))
                });
                out
            }

            /// Vida actual de la barra activa resuelta.
            pub fn player_ui_life(&self) -> Option<f32> {
                let (screen_key, bar_id) = self.resolve_active_life_bar()?;
                self.player_ui_life_bars
                    .get(&screen_key)
                    .and_then(|list| list.iter().find(|b| b.id == bar_id))
                    .map(|b| b.current_health)
            }

            /// Aplica un cambio de vida sobre la barra activa resuelta (clamp
            /// `0..=max` v�a core), repinta, sincroniza el readback y ejecuta
            /// `on_life_change` con la clave real de la activa si tiene script y el
            /// valor cambi� de verdad.
            fn apply_life_change(
                &mut self,
                apply: impl FnOnce(&mut PlayerUiLifeBar) -> f32,
            ) -> Option<f32> {
                let Some((screen_key, bar_id)) = self.resolve_active_life_bar() else {
                    log::warn!(
                        "[vida] no hay barra de vida activa en la pantalla mostrada; el cambio se ignora"
                    );
                    return None;
                };
                let (value, max, script_rhai, real_key, changed) = {
                    let list = self.player_ui_life_bars.get_mut(&screen_key)?;
                    let bar = list.iter_mut().find(|b| b.id == bar_id)?;
                    let before = bar.current_health;
                    let value = apply(bar);
                    (
                        value,
                        bar.max_health,
                        bar.script_rhai.clone(),
                        bar.key.clone(),
                        value != before,
                    )
                };
                self.rebuild_player_ui_overlay();
                self.sync_life_bar_readback();
                if changed && !script_rhai.trim().is_empty() && !self.player_ui_life_callback_active
                {
                    self.player_ui_life_callback_active = true;
                    let commands = self.script_engine.run_ui_life_change_script(
                        &format!("{real_key}#{bar_id}"),
                        &script_rhai,
                        &real_key,
                        value,
                        max,
                    );
                    self.apply_script_commands(commands);
                    self.player_ui_life_callback_active = false;
                }
                Some(value)
            }

            /// `engine.damage_life(amount)`: da�a la activa con clamp `0..=max`.
            pub fn damage_life_by_key(&mut self, amount: f32) -> Option<f32> {
                self.apply_life_change(|bar| bar.damage(amount))
            }

            /// `engine.heal_life(amount)`: cura la activa con clamp `0..=max`.
            pub fn heal_life_by_key(&mut self, amount: f32) -> Option<f32> {
                self.apply_life_change(|bar| bar.heal(amount))
            }

            /// `engine.set_life(value)`: fija la activa con clamp `0..=max`.
            pub fn set_life_by_key(&mut self, value: f32) -> Option<f32> {
                self.apply_life_change(|bar| bar.set_current_health(value))
            }
        }

        pub fn list_life_bars_for_event(state: &$state, key: &str) -> Vec<PlayerUiLifeBarListItem> {
            state
                .player_ui_life_bars
                .get(key)
                .map(|list| {
                    list.iter()
                        .map(|b| PlayerUiLifeBarListItem {
                            id: b.id,
                            key: b.key.clone(),
                            visible: b.visible,
                            script_rhai: b.script_rhai.clone(),
                            active: b.active,
                            max_health: b.max_health,
                            current_health: b.current_health,
                            show_text: b.show_text,
                            background_color: b.background_color,
                            transparency_background: b.transparency_background,
                            fill_color: b.fill_color,
                            transparency_fill: b.transparency_fill,
                            text_color: b.text_color,
                            transparency_text: b.transparency_text,
                            border_color: b.border_color,
                            border_weight: b.border_weight,
                            round: b.round,
                            font_path: b.font_path.clone(),
                            font_name: b.font_name.clone(),
                            font_size: b.font_size,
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
