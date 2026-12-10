//! Barras de vida HUD (alta/baja, importación, exportación, lista para el
//! editor y daño/curación por `key` desde scripts Rhai).
//!
//! La vida vive en el propio `PlayerUiLifeBar::current_health`: en edición es
//! el valor inicial persistido; en play lo mutan `damage_life`/`heal_life`/
//! `set_life` (clamp `0..=max` siempre, vía los métodos puros del core). Sin
//! sistema de muerte/respawn: a 0 la barra simplemente queda vacía. El
//! dibujo en play/preview va por `life_render.rs` (vértices NDC + glifos).

use std::collections::HashMap;

use crate::engine2d::engine::State;
use crate::engine2d::ipc::{PlayerUiLifeBarListItem, SavePlayerUiLifeBarSnapshot};

use super::config::{
    BOX_STACK_GAP, DEFAULT_BUTTON_FONT_SIZE, DEFAULT_LIFE_BACKGROUND_COLOR,
    DEFAULT_LIFE_BORDER_COLOR, DEFAULT_LIFE_FILL_COLOR, DEFAULT_LIFE_MAX_HEALTH,
    DEFAULT_TEXT_COLOR, HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, PlayerUiLifeBar,
    default_button_size_ndc, source_aspect_from_ndc_rect,
};
use super::hud_layers::next_z_index_for_screen;

fn next_life_z_index(state: &State, key: &str) -> i32 {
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

impl State {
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

    /// Sincroniza el readback `engine.life(key)` del motor de scripts con la
    /// vida actual: primero todas las pantallas, encima la activa si la hay.
    pub fn sync_life_bar_readback(&self) {
        let mut values: HashMap<String, f32> = HashMap::new();
        for list in self.player_ui_life_bars.values() {
            for bar in list {
                values.insert(bar.key.clone(), bar.current_health);
            }
        }
        if let Some(key) = self.player_ui_screen_key()
            && let Some(list) = self.player_ui_life_bars.get(&key)
        {
            for bar in list {
                values.insert(bar.key.clone(), bar.current_health);
            }
        }
        self.script_engine.sync_life_readback(&values);
    }

    pub fn add_player_ui_life_bar(&mut self) -> Result<u32, String> {
        if !self.player_ui_edit_active {
            return Err("modo edición UI inactivo".into());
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
        let entry = PlayerUiLifeBar {
            id,
            key: format!("life_{id}"),
            visible: true,
            script_rhai: String::new(),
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
        };
        self.player_ui_life_bars.entry(key).or_default().push(entry);
        self.clear_life_selection();
        self.player_ui_selected_life_bar_id = Some(id);
        self.player_ui_marked_elements =
            vec![rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget::LifeBar(id)];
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

    pub fn import_player_ui_life_bars_from_save(&mut self, items: &[SavePlayerUiLifeBarSnapshot]) {
        self.player_ui_life_bars.clear();
        for snap in items {
            let key = format!("{}:{}", snap.scope, snap.screen_id);
            let mut bar = PlayerUiLifeBar {
                id: snap.id,
                key: snap.key.clone(),
                visible: snap.visible,
                script_rhai: snap.script_rhai.clone(),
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
                    rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                    rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                ),
                center_x: snap.center_x,
                center_y: snap.center_y,
                width: snap.width,
                height: snap.height,
                source_aspect: snap.source_aspect.filter(|a| *a > 0.0).unwrap_or_else(|| {
                    source_aspect_from_ndc_rect(
                        snap.width,
                        snap.height,
                        HUD_REFERENCE_WIDTH_PX,
                        HUD_REFERENCE_HEIGHT_PX,
                    )
                }),
                z_index: snap.z_index,
                locked: snap.locked,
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

    /// Localiza una barra por `key`: primero en la pantalla activa
    /// (edición o play), después en cualquier pantalla cargada.
    fn find_life_bar_key(&self, key: &str) -> Option<String> {
        if let Some(screen_key) = self.player_ui_screen_key()
            && self
                .player_ui_life_bars
                .get(&screen_key)
                .is_some_and(|list| list.iter().any(|b| b.key == key))
        {
            return Some(screen_key);
        }
        self.player_ui_life_bars
            .iter()
            .find(|(_, list)| list.iter().any(|b| b.key == key))
            .map(|(screen_key, _)| screen_key.clone())
    }

    /// Vida actual de una barra por `key` (`None` si no existe).
    pub fn player_ui_life(&self, key: &str) -> Option<f32> {
        let screen_key = self.find_life_bar_key(key)?;
        self.player_ui_life_bars
            .get(&screen_key)
            .and_then(|list| list.iter().find(|b| b.key == key))
            .map(|b| b.current_health)
    }

    /// Aplica un cambio de vida por `key` (clamp `0..=max` vía core), repinta,
    /// sincroniza el readback y ejecuta `on_life_change` si la barra tiene
    /// script y el valor cambió de verdad. Devuelve la vida aplicada.
    fn apply_life_change_by_key(
        &mut self,
        key: &str,
        apply: impl FnOnce(&mut PlayerUiLifeBar) -> f32,
    ) -> Option<f32> {
        let screen_key = self.find_life_bar_key(key)?;
        let (value, max, script_rhai, id, changed) = {
            let list = self.player_ui_life_bars.get_mut(&screen_key)?;
            let bar = list.iter_mut().find(|b| b.key == key)?;
            let before = bar.current_health;
            let value = apply(bar);
            (
                value,
                bar.max_health,
                bar.script_rhai.clone(),
                bar.id,
                value != before,
            )
        };
        self.rebuild_player_ui_overlay();
        self.sync_life_bar_readback();
        if changed && !script_rhai.trim().is_empty() && !self.player_ui_life_callback_active {
            self.player_ui_life_callback_active = true;
            let commands = self.script_engine.run_ui_life_change_script(
                &format!("{key}#{id}"),
                &script_rhai,
                key,
                value,
                max,
            );
            self.apply_script_commands(commands);
            self.player_ui_life_callback_active = false;
        }
        Some(value)
    }

    /// `engine.damage_life(key, amount)`: daña con clamp `0..=max`.
    pub fn damage_life_by_key(&mut self, key: &str, amount: f32) -> Option<f32> {
        self.apply_life_change_by_key(key, |bar| bar.damage(amount))
    }

    /// `engine.heal_life(key, amount)`: cura con clamp `0..=max`.
    pub fn heal_life_by_key(&mut self, key: &str, amount: f32) -> Option<f32> {
        self.apply_life_change_by_key(key, |bar| bar.heal(amount))
    }

    /// `engine.set_life(key, value)`: fija con clamp `0..=max`.
    pub fn set_life_by_key(&mut self, key: &str, value: f32) -> Option<f32> {
        self.apply_life_change_by_key(key, |bar| bar.set_current_health(value))
    }
}

pub fn list_life_bars_for_event(state: &State, key: &str) -> Vec<PlayerUiLifeBarListItem> {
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
                })
                .collect()
        })
        .unwrap_or_default()
}
