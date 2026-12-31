use crate::player_ui::script_hud::InventoryView;
use std::collections::HashMap;

use rhai::Engine;

use crate::i18n::{CatalogSet, LocaleId};

use super::super::api::{
    ScriptApiContext, ScriptEngineProfile, register_native_api, wrap_user_source,
};
use super::super::i18n::{I18nChange, ScriptI18nSnapshot};
use super::super::interaction::InteractionState;
use super::super::play_script_input::PlayScriptInput;
use super::super::script_state::GameState;
use super::super::script_world::ScriptWorld;
use super::{
    AttachedScript, SCRIPT_MAX_ARRAY_LEN, SCRIPT_MAX_CALL_LEVELS, SCRIPT_MAX_MAP_ENTRIES,
    SCRIPT_MAX_OPERATIONS, SCRIPT_MAX_STRING_BYTES, ScriptEngine, ScriptResult,
};

impl ScriptEngine {
    pub fn new(profile: ScriptEngineProfile) -> ScriptResult<Self> {
        let api_ctx = ScriptApiContext::new(profile);
        let mut engine = Engine::new();
        // Los scripts de UI/menú pueden encadenar varios `if/else`; el límite
        // por defecto de Rhai (32/16) es demasiado bajo para menús reales.
        engine.set_max_expr_depths(64, 64);
        engine.set_max_operations(SCRIPT_MAX_OPERATIONS);
        engine.set_max_string_size(SCRIPT_MAX_STRING_BYTES);
        engine.set_max_array_size(SCRIPT_MAX_ARRAY_LEN);
        engine.set_max_map_size(SCRIPT_MAX_MAP_ENTRIES);
        engine.set_max_call_levels(SCRIPT_MAX_CALL_LEVELS);
        register_native_api(&mut engine, &api_ctx);
        Ok(Self {
            engine,
            api_ctx,
            profile,
            scripts: HashMap::new(),
            suspended: HashMap::new(),
            control_script_cache: HashMap::new(),
            scene_ast: None,
            scene_user_source: None,
            scene_id: 0,
            scene_started: false,
            ui_script_source: None,
            ui_script_screen_id: None,
        })
    }

    pub fn profile(&self) -> ScriptEngineProfile {
        self.profile
    }

    /// Reemplaza los catálogos y la selección de idioma sin generar cambios
    /// de vuelta hacia el host y descarta cualquier cambio pendiente obsoleto.
    pub fn set_i18n(
        &self,
        catalogs: CatalogSet,
        active_language: LocaleId,
        formatting_locale: LocaleId,
    ) {
        self.api_ctx
            .i18n
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .set_i18n(catalogs, active_language, formatting_locale);
    }

    #[must_use]
    pub fn i18n_snapshot(&self) -> ScriptI18nSnapshot {
        self.api_ctx
            .i18n
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .snapshot()
    }

    #[must_use]
    pub fn drain_i18n_changes(&self) -> Vec<I18nChange> {
        self.api_ctx
            .i18n
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drain_changes()
    }

    pub fn attach_script(&mut self, entity_id: u32, path: &str, source: &str) -> ScriptResult<()> {
        let wrapped = wrap_user_source(self.profile, source);
        let ast = self
            .engine
            .compile(&wrapped)
            .map_err(|e| format!("Error compilando script '{path}': {e}"))?;
        let script = AttachedScript {
            path: path.to_string(),
            user_source: source.to_string(),
            ast,
            started: false,
        };
        let list = self.scripts.entry(entity_id).or_default();
        let Some(index) = list.iter().position(|s| s.path == path) else {
            list.push(script);
            return Ok(());
        };
        let previous = std::mem::replace(&mut list[index], script);
        if previous.started {
            self.run_on_stop(entity_id, std::slice::from_ref(&previous));
        }
        Ok(())
    }

    pub fn detach_entity(&mut self, entity_id: u32) {
        self.suspended.remove(&entity_id);
        if let Some(scripts) = self.scripts.remove(&entity_id) {
            self.run_on_stop(entity_id, &scripts);
        }
    }

    /// Stops the entity's scripts but keeps them for [`Self::reset_entity_play_state`].
    pub fn suspend_entity(&mut self, entity_id: u32) {
        if let Some(scripts) = self.scripts.remove(&entity_id) {
            self.run_on_stop(entity_id, &scripts);
            self.suspended.insert(entity_id, scripts);
        }
    }

    /// End of play: brings suspended scripts back and makes every entity script
    /// run `on_start` again next time.
    pub fn reset_entity_play_state(&mut self) {
        self.scripts.extend(self.suspended.drain());
        for script in self.scripts.values_mut().flatten() {
            script.started = false;
        }
    }

    pub fn discard_suspended_entities(&mut self) {
        self.suspended.clear();
    }

    fn run_on_stop(&mut self, entity_id: u32, scripts: &[AttachedScript]) {
        for s in scripts {
            self.run_entity_method(
                &s.path,
                &s.user_source,
                &s.ast,
                "on_stop",
                "on_stop!(entity);",
                entity_id,
                None,
            );
        }
    }

    pub fn detach_animation_scripts(&mut self, entity_id: u32) {
        let anim: Vec<AttachedScript> = self
            .scripts
            .get(&entity_id)
            .map(|scripts| {
                scripts
                    .iter()
                    .filter(|s| s.path.starts_with("$anim$::"))
                    .map(|s| AttachedScript {
                        path: s.path.clone(),
                        user_source: s.user_source.clone(),
                        ast: s.ast.clone(),
                        started: s.started,
                    })
                    .collect()
            })
            .unwrap_or_default();

        for s in &anim {
            self.run_entity_method(
                &s.path,
                &s.user_source,
                &s.ast,
                "on_stop",
                "on_stop!(entity);",
                entity_id,
                None,
            );
        }

        if let Some(scripts) = self.scripts.get_mut(&entity_id) {
            scripts.retain(|s| !s.path.starts_with("$anim$::"));
        }
    }

    pub fn entity_ids(&self) -> Vec<u32> {
        self.scripts.keys().copied().collect()
    }

    pub fn entity_has_scripts(&self, entity_id: u32) -> bool {
        self.scripts
            .get(&entity_id)
            .is_some_and(|scripts| !scripts.is_empty())
    }

    pub fn clear_control_script_cache(&mut self) {
        self.control_script_cache.clear();
    }

    pub fn set_play_script_input(&self, input: PlayScriptInput) {
        if let Ok(mut guard) = self.api_ctx.play_input.lock() {
            *guard = input;
        }
    }

    /// Forgets variables and inventory; play starts and ends with none.
    pub fn reset_game_state(&self) {
        *self
            .api_ctx
            .game
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = GameState::default();
    }

    #[must_use]
    pub fn game_state(&self) -> GameState {
        self.api_ctx
            .game
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Sets the picture of an item and returns what the HUD has to show.
    pub fn set_item_icon(&self, item_id: &str, image: &str) -> InventoryView {
        let names = self
            .api_ctx
            .item_names
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let mut state = self
            .api_ctx
            .game
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.set_icon(item_id, image);
        state.inventory_view(&names)
    }

    /// Replaces the project\x27s item catalog: item id -> display name.
    pub fn set_item_catalog(&self, items: impl IntoIterator<Item = (String, String)>) {
        *self
            .api_ctx
            .item_names
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = items.into_iter().collect();
    }

    /// Adds or updates one item of the project catalog.
    pub fn register_item(&self, id: &str, name: &str) {
        self.api_ctx
            .item_names
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.to_string(), name.to_string());
    }

    /// Display name of an item id, if registered.
    #[must_use]
    pub fn item_name(&self, item_id: &str) -> Option<String> {
        self.api_ctx
            .item_names
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(item_id)
            .cloned()
    }

    /// Returns the inventory to show in the HUD.
    pub fn restore_game_state(&self, state: GameState) -> InventoryView {
        let names = self
            .api_ctx
            .item_names
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let view = state.inventory_view(&names);
        *self
            .api_ctx
            .game
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = state;
        view
    }

    /// Drops every entity script, for when the scene that owns them is unloaded.
    pub fn clear_entity_scripts(&mut self) {
        self.scripts.clear();
        self.suspended.clear();
        self.control_script_cache.clear();
    }

    /// Publishes entity positions for `engine.get_position` and friends.
    pub fn set_world(&self, world: ScriptWorld) {
        *self
            .api_ctx
            .world
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = world;
    }

    /// Changes the published world in place.
    pub fn update_world(&self, update: impl FnOnce(&mut ScriptWorld)) {
        update(
            &mut self
                .api_ctx
                .world
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
    }

    /// Publica el estado de interacción para que la API Rhai lo lea.
    pub fn set_interaction_state(&self, state: InteractionState) {
        if let Ok(mut guard) = self.api_ctx.interaction.lock() {
            *guard = state;
        }
    }

    /// Publica los ids vivos de emisores para `engine.has_particle_emitter(id)`.
    pub fn set_particle_emitter_ids(&self, ids: Vec<u64>) {
        if let Ok(mut guard) = self.api_ctx.particle_emitters.lock() {
            *guard = ids;
        }
    }

    /// Publica ids y parámetros de los emisores vivos (3D).
    pub fn set_particle_emitters(&self, emitters: Vec<(u64, serde_json::Value)>) {
        let mut ids = Vec::with_capacity(emitters.len());
        let mut params = std::collections::HashMap::with_capacity(emitters.len());
        for (id, value) in emitters {
            ids.push(id);
            params.insert(id, value);
        }
        self.set_particle_emitter_ids(ids);
        if let Ok(mut guard) = self.api_ctx.particle_emitter_params.lock() {
            *guard = params;
        }
    }

    /// Publishes each material's default emitter parameters once (or after a
    /// script engine reset) for `get_particle_emitter` right after an add.
    pub fn set_particle_emitter_defaults(&self, defaults: Vec<(String, serde_json::Value)>) {
        if let Ok(mut guard) = self.api_ctx.particle_emitter_defaults.lock() {
            guard.clear();
            guard.extend(defaults);
        }
    }

    /// Publica la mezcla de pasos para `engine.footstep_settings()`.
    pub fn set_footstep_settings(&self, settings: crate::footsteps::FootstepSettings) {
        *self
            .api_ctx
            .footstep_settings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = settings;
    }

    pub fn sync_graphics_texture_tier_readback(&self, tier: &str) {
        if self.profile != ScriptEngineProfile::Engine3d {
            return;
        }
        if let Ok(mut guard) = self.api_ctx.graphics_texture_tier.lock() {
            *guard = tier.to_string();
        }
    }

    pub fn sync_reflection_tier_readback(&self, tier: &str) {
        if self.profile != ScriptEngineProfile::Engine3d {
            return;
        }
        if let Ok(mut guard) = self.api_ctx.reflection_tier.lock() {
            *guard = tier.to_string();
        }
    }

    pub fn sync_shadow_tier_readback(&self, tier: &str) {
        if self.profile != ScriptEngineProfile::Engine3d {
            return;
        }
        if let Ok(mut guard) = self.api_ctx.shadow_tier.lock() {
            *guard = tier.to_string();
        }
    }

    pub fn sync_reflection_mode_readback(&self, mode: &str) {
        if self.profile != ScriptEngineProfile::Engine3d {
            return;
        }
        if let Ok(mut guard) = self.api_ctx.reflection_mode.lock() {
            *guard = mode.to_string();
        }
    }

    pub fn sync_vsync_readback(&self, enabled: bool) {
        if self.profile != ScriptEngineProfile::Engine3d {
            return;
        }
        if let Ok(mut guard) = self.api_ctx.vsync_enabled.lock() {
            *guard = enabled;
        }
    }

    pub fn sync_taa_readback(&self, enabled: bool) {
        if self.profile != ScriptEngineProfile::Engine3d {
            return;
        }
        if let Ok(mut guard) = self.api_ctx.taa_enabled.lock() {
            *guard = enabled;
        }
    }

    pub fn sync_ui_menu_readback(&self, open: bool) {
        if let Ok(mut guard) = self.api_ctx.ui_menu_open.lock() {
            *guard = open;
        }
    }

    pub fn sync_ui_sound_readback(
        &self,
        sounds: std::collections::HashMap<(String, String), String>,
    ) {
        if let Ok(mut guard) = self.api_ctx.ui_menu_sounds.lock() {
            *guard = sounds;
        }
    }

    /// Sincroniza el readback de vida por `key` para `engine.life(key)`.
    pub fn sync_ui_slot_readback(&self, slots: &std::collections::HashMap<u32, u32>) {
        if let Ok(mut guard) = self.api_ctx.ui_menu_slots.lock() {
            *guard = slots.clone();
        }
    }

    pub fn sync_life_readback(&self, values: &std::collections::HashMap<String, f32>) {
        if let Ok(mut guard) = self.api_ctx.life_values.lock() {
            *guard = values.clone();
        }
    }

    pub fn reset_scene_play_state(&mut self) {
        self.scene_started = false;
    }

    pub fn scene_id(&self) -> u32 {
        self.scene_id
    }
}
