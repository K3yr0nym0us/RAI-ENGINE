use std::collections::HashMap;

use rhai::{AST, Dynamic, Engine, INT, Map, Scope};

use crate::i18n::{CatalogSet, LocaleId};

use super::api::{
    ScriptApiContext, ScriptEngineProfile, register_native_api, wrap_scene_source, wrap_ui_source,
    wrap_user_source,
};
use super::control::ControlScriptDispatch;
use super::entity_snapshot::EntitySnapshot;
use super::i18n::{I18nChange, ScriptI18nSnapshot};
use super::interaction::InteractionState;
use super::play_script_input::PlayScriptInput;
use super::script_cmd::ScriptCmd;

pub type ScriptResult<T> = Result<T, String>;

/// Límites de recursos por invocación de script Rhai. Protegen contra bucles
/// infinitos y asignaciones sin cota, con margen de sobra para scripts de
/// gameplay/UI normales.
const SCRIPT_MAX_OPERATIONS: u64 = 250_000;
const SCRIPT_MAX_STRING_BYTES: usize = 1024 * 1024;
const SCRIPT_MAX_ARRAY_LEN: usize = 100_000;
const SCRIPT_MAX_MAP_ENTRIES: usize = 10_000;
const SCRIPT_MAX_CALL_LEVELS: usize = 64;

struct AttachedScript {
    path: String,
    user_source: String,
    ast: AST,
    started: bool,
}

pub struct ScriptEngine {
    engine: Engine,
    api_ctx: ScriptApiContext,
    profile: ScriptEngineProfile,
    scripts: HashMap<u32, Vec<AttachedScript>>,
    control_script_cache: HashMap<String, AST>,
    scene_ast: Option<AST>,
    scene_user_source: Option<String>,
    scene_id: u32,
    scene_started: bool,
    /// Script controlador de la pantalla de menú abierta.
    ui_script_source: Option<String>,
    ui_script_screen_id: Option<String>,
}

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
        self.scripts
            .entry(entity_id)
            .or_default()
            .push(AttachedScript {
                path: path.to_string(),
                user_source: source.to_string(),
                ast,
                started: false,
            });

        Ok(())
    }

    pub fn detach_entity(&mut self, entity_id: u32) {
        if let Some(scripts) = self.scripts.remove(&entity_id) {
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

    /// Ejecuta `on_interact(target, actor)` en los scripts de la entidad interactuada.
    pub fn run_interact_hook(
        &mut self,
        target_id: u32,
        actor_id: u32,
        target_snapshot: Option<&EntitySnapshot>,
        actor_snapshot: Option<&EntitySnapshot>,
    ) -> Vec<ScriptCmd> {
        let target = entity_to_dynamic(target_id, target_snapshot);
        let actor = entity_to_dynamic(actor_id, actor_snapshot);

        if let Some(scripts) = self.scripts.get(&target_id) {
            let scripts: Vec<_> = scripts
                .iter()
                .map(|s| (s.path.clone(), s.user_source.clone(), s.ast.clone()))
                .collect();
            for (path, user_source, ast) in scripts {
                if Self::source_defines_fn(&user_source, "on_interact") {
                    let cache_key = format!("{path}::on_interact::invoke");
                    let profile = self.profile;
                    match self.invoke_script_ast(
                        &cache_key,
                        &user_source,
                        "on_interact!(target, actor);",
                        move |s| wrap_user_source(profile, s),
                    ) {
                        Ok(hook_ast) => {
                            let mut scope = Scope::new();
                            scope.push("target", target.clone());
                            scope.push("actor", actor.clone());
                            if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &hook_ast) {
                                log::warn!("[scripting] on_interact '{path}': {e}");
                            }
                        }
                        Err(e) => log::warn!("[scripting] on_interact compile '{path}': {e}"),
                    }
                } else {
                    let mut scope = Scope::new();
                    if let Err(e) = self.engine.call_fn::<()>(
                        &mut scope,
                        &ast,
                        "on_interact",
                        (target.clone(), actor.clone()),
                    ) {
                        log::warn!("[scripting] on_interact '{path}': {e}");
                    }
                }
            }
        }

        self.api_ctx.drain_cmds()
    }

    /// Ejecuta `on_interact(target, actor)` de un script dado como fuente
    /// (el asignado a un tooltip), con caché por nombre.
    pub fn run_interact_source(
        &mut self,
        name: &str,
        source: &str,
        target_id: u32,
        actor_id: u32,
        target_snapshot: Option<&EntitySnapshot>,
        actor_snapshot: Option<&EntitySnapshot>,
    ) -> Vec<super::script_cmd::ScriptCmd> {
        if source.trim().is_empty() {
            return Vec::new();
        }
        let target = entity_to_dynamic(target_id, target_snapshot);
        let actor = entity_to_dynamic(actor_id, actor_snapshot);
        let cache_key = format!("tooltip::{name}::on_interact::invoke");
        let profile = self.profile;
        match self.invoke_script_ast(
            &cache_key,
            source,
            "on_interact!(target, actor);",
            move |s| wrap_user_source(profile, s),
        ) {
            Ok(ast) => {
                let mut scope = Scope::new();
                scope.push("target", target);
                scope.push("actor", actor);
                if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                    log::warn!("[scripting] tooltip on_interact '{name}': {e}");
                }
            }
            Err(e) => log::warn!("[scripting] tooltip on_interact compile '{name}': {e}"),
        }
        self.api_ctx.drain_cmds()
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

    /// Sincroniza el readback de vida por `key` para `engine.life(key)`.
    pub fn sync_life_readback(&self, values: &std::collections::HashMap<String, f32>) {
        if let Ok(mut guard) = self.api_ctx.life_values.lock() {
            *guard = values.clone();
        }
    }

    pub fn load_scene_script(&mut self, scene_id: u32, source: &str) -> ScriptResult<()> {
        self.scene_id = scene_id;
        self.scene_started = false;
        if source.trim().is_empty() {
            self.scene_ast = None;
            self.scene_user_source = None;
            return Ok(());
        }
        self.scene_user_source = Some(source.to_string());
        let wrapped = wrap_scene_source(self.profile, source);
        let ast = self
            .engine
            .compile(&wrapped)
            .map_err(|e| format!("Error compilando script de escena: {e}"))?;
        self.scene_ast = Some(ast);
        Ok(())
    }

    pub fn clear_scene_script(&mut self) {
        self.scene_ast = None;
        self.scene_user_source = None;
        self.scene_id = 0;
        self.scene_started = false;
    }

    pub fn reset_scene_play_state(&mut self) {
        self.scene_started = false;
    }

    pub fn scene_id(&self) -> u32 {
        self.scene_id
    }

    /// Carga el script Rhai de una pantalla de menú (vacío = sin script).
    pub fn load_ui_script(&mut self, screen_id: &str, source: &str) -> ScriptResult<()> {
        self.clear_ui_script();
        if source.trim().is_empty() {
            return Ok(());
        }
        let wrapped = wrap_ui_source(self.profile, source);
        self.engine
            .compile(&wrapped)
            .map_err(|e| format!("Error compilando script UI '{screen_id}': {e}"))?;
        self.ui_script_source = Some(source.to_string());
        self.ui_script_screen_id = Some(screen_id.to_string());
        Ok(())
    }

    pub fn clear_ui_script(&mut self) {
        self.ui_script_source = None;
        self.ui_script_screen_id = None;
        self.control_script_cache
            .retain(|key, _| !key.starts_with("ui::"));
    }

    pub fn clear_ui_element_script_cache(&mut self) {
        self.control_script_cache
            .retain(|key, _| !key.starts_with("ui::element::"));
    }

    pub fn run_ui_start(&mut self) -> Vec<ScriptCmd> {
        self.run_ui_method("on_ui_start", None)
    }

    pub fn run_ui_click(&mut self, key: &str) -> Vec<ScriptCmd> {
        self.run_ui_method("on_ui_click", Some(key))
    }

    pub fn run_ui_close(&mut self) -> Vec<ScriptCmd> {
        self.run_ui_method("on_ui_close", None)
    }

    /// Script opcional de un botón del menú (`fn on_click() { ... }`).
    pub fn run_ui_element_script(&mut self, path: &str, source: &str) -> Vec<ScriptCmd> {
        if source.trim().is_empty() || !Self::source_defines_fn(source, "on_click") {
            return vec![];
        }
        let cache_key = format!("ui::element::{path}::on_click::invoke");
        let profile = self.profile;
        match self.invoke_script_ast(&cache_key, source, "on_click!();", |src| {
            wrap_ui_source(profile, src)
        }) {
            Ok(ast) => {
                let mut scope = Scope::new();
                if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                    log::warn!("[scripting] on_click '{path}': {e}");
                }
            }
            Err(e) => log::warn!("[scripting] compile on_click '{path}': {e}"),
        }
        self.api_ctx.drain_cmds()
    }

    /// Script opcional de una barra de vida (`fn on_life_change(key, value, max) { ... }`),
    /// mismo contexto/globals UI que el `on_click` de botón.
    pub fn run_ui_life_change_script(
        &mut self,
        path: &str,
        source: &str,
        key: &str,
        value: f32,
        max: f32,
    ) -> Vec<ScriptCmd> {
        if source.trim().is_empty() || !Self::source_defines_fn(source, "on_life_change") {
            return vec![];
        }
        let cache_key = format!("ui::life::{path}::on_life_change::invoke");
        let profile = self.profile;
        match self.invoke_script_ast(
            &cache_key,
            source,
            "on_life_change!(key, value, max_value);",
            |src| wrap_ui_source(profile, src),
        ) {
            Ok(ast) => {
                let mut scope = Scope::new();
                scope.push("key", key.to_string());
                scope.push("value", value as f64);
                scope.push("max_value", max as f64);
                if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                    log::warn!("[scripting] on_life_change '{path}': {e}");
                }
            }
            Err(e) => log::warn!("[scripting] compile on_life_change '{path}': {e}"),
        }
        self.api_ctx.drain_cmds()
    }

    fn run_ui_method(&mut self, method: &str, key: Option<&str>) -> Vec<ScriptCmd> {
        let Some(source) = self.ui_script_source.clone() else {
            return vec![];
        };
        let screen_id = self.ui_script_screen_id.clone().unwrap_or_default();
        if !Self::source_defines_fn(&source, method) {
            return vec![];
        }

        let invoke_suffix = match key {
            Some(_) => format!("{method}!(key);"),
            None => format!("{method}!();"),
        };
        let cache_key = format!("ui::{screen_id}::{method}::invoke");
        let profile = self.profile;
        match self.invoke_script_ast(&cache_key, &source, &invoke_suffix, |src| {
            wrap_ui_source(profile, src)
        }) {
            Ok(ast) => {
                let mut scope = Scope::new();
                if let Some(key) = key {
                    scope.push("key", key.to_string());
                }
                if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                    log::warn!("[scripting] {method}: {e}");
                }
            }
            Err(e) => log::warn!("[scripting] compile {method}: {e}"),
        }
        self.api_ctx.drain_cmds()
    }

    pub fn on_scene_play_start(&mut self) -> Vec<ScriptCmd> {
        if self.scene_started || self.scene_ast.is_none() {
            return vec![];
        }
        self.scene_started = true;
        let Some(ast) = self.scene_ast.clone() else {
            return vec![];
        };
        let user_source = self.scene_user_source.clone().unwrap_or_default();
        self.run_scene_method(
            &user_source,
            &ast,
            "on_scene_start",
            "on_scene_start!();",
            None,
        );
        self.api_ctx.drain_cmds()
    }

    pub fn tick_scene_script(&mut self, dt: f32) -> Vec<ScriptCmd> {
        let Some(ast) = self.scene_ast.clone() else {
            return vec![];
        };
        let user_source = self.scene_user_source.clone().unwrap_or_default();
        self.run_scene_method(
            &user_source,
            &ast,
            "on_scene_tick",
            "on_scene_tick!(dt);",
            Some(dt),
        );
        self.api_ctx.drain_cmds()
    }

    /// Evalúa un snippet suelto de la consola Rhai del editor.
    ///
    /// Usa el preámbulo completo de UI (`wrap_ui_source`, el global de
    /// menú/HUD: superconjunto del de escena en ambos perfiles) porque la
    /// consola es global, sin `entity`/`self` de script de entidad. Devuelve
    /// el valor formateado si la expresión retorna algo (`None` para `()`)
    /// junto a los comandos encolados por la API, ya drenados para aplicar
    /// al momento. Si hay error de compilación o runtime, los comandos
    /// parciales se descartan y el error vuelve como texto (nunca panic).
    pub fn eval_console_snippet(
        &mut self,
        source: &str,
    ) -> ScriptResult<(Option<String>, Vec<ScriptCmd>)> {
        if source.trim().is_empty() {
            return Err("Consola Rhai: snippet vacío".to_string());
        }
        // Nada pendiente de ejecuciones anteriores debe mezclarse con ésta.
        let _ = self.api_ctx.drain_cmds();
        let wrapped = wrap_ui_source(self.profile, source);
        let ast = self
            .engine
            .compile(&wrapped)
            .map_err(|e| format!("Error compilando en consola Rhai: {e}"))?;
        let value = match self.engine.eval_ast::<Dynamic>(&ast) {
            Ok(value) => value,
            Err(e) => {
                let _ = self.api_ctx.drain_cmds();
                return Err(format!("Error ejecutando en consola Rhai: {e}"));
            }
        };
        let cmds = self.api_ctx.drain_cmds();
        Ok((format_console_value(&value), cmds))
    }

    fn source_defines_fn(source: &str, method: &str) -> bool {
        source.contains(&format!("fn {method}(")) || source.contains(&format!("fn {method} ("))
    }

    fn invoke_script_ast<F>(
        &mut self,
        cache_key: &str,
        user_source: &str,
        invoke_suffix: &str,
        wrap: F,
    ) -> ScriptResult<AST>
    where
        F: Fn(&str) -> String,
    {
        if let Some(ast) = self.control_script_cache.get(cache_key) {
            return Ok(ast.clone());
        }
        let exec_source = if invoke_suffix.is_empty() {
            user_source.to_string()
        } else {
            format!("{user_source}\n\n{invoke_suffix}")
        };
        let wrapped = wrap(&exec_source);
        let ast = self
            .engine
            .compile(&wrapped)
            .map_err(|e| format!("Error compilando script '{cache_key}': {e}"))?;
        self.control_script_cache
            .insert(cache_key.to_string(), ast.clone());
        Ok(ast)
    }

    fn control_ast(
        &mut self,
        path: &str,
        source: &str,
        method: &str,
        invoke_callback: bool,
    ) -> ScriptResult<AST> {
        let cache_key = if invoke_callback {
            format!("{path}::{method}::invoke")
        } else {
            path.to_string()
        };
        let invoke_suffix = if invoke_callback {
            format!("{method}!(entity, control_key);")
        } else {
            String::new()
        };
        let profile = self.profile;
        self.invoke_script_ast(&cache_key, source, &invoke_suffix, move |s| {
            wrap_user_source(profile, s)
        })
    }

    fn run_control_script_dispatch(
        &mut self,
        entity_id: u32,
        control_key: &str,
        path: &str,
        source: &str,
        snapshot: Option<&EntitySnapshot>,
        dispatch: ControlScriptDispatch,
    ) -> ScriptResult<Vec<ScriptCmd>> {
        let method = match dispatch {
            ControlScriptDispatch::WhileHeld => "on_keep",
            ControlScriptDispatch::JustPressed => "on_press",
        };
        let has_callback = Self::source_defines_fn(source, method);
        let ast = self.control_ast(path, source, method, has_callback)?;
        let entity = entity_to_dynamic(entity_id, snapshot);
        let mut scope = Scope::new();
        scope.push("entity", entity);
        scope.push("control_key", control_key.to_string());

        if let Ok(mut guard) = self.api_ctx.control_binding_key.lock() {
            *guard = control_key.to_string();
        }

        // Lua-style: ejecutar chunk (preámbulo + statements, o fn + `on_keep!(entity, control_key)`).
        let run_result = self.engine.run_ast_with_scope(&mut scope, &ast);

        if let Ok(mut guard) = self.api_ctx.control_binding_key.lock() {
            guard.clear();
        }

        if let Err(e) = run_result {
            return Err(format!("Error ejecutando control script '{path}': {e}"));
        }

        Ok(self.api_ctx.drain_cmds())
    }

    pub fn run_control_script_while_held(
        &mut self,
        entity_id: u32,
        control_key: &str,
        path: &str,
        source: &str,
        snapshot: Option<&EntitySnapshot>,
    ) -> ScriptResult<Vec<ScriptCmd>> {
        self.run_control_script_dispatch(
            entity_id,
            control_key,
            path,
            source,
            snapshot,
            ControlScriptDispatch::WhileHeld,
        )
    }

    pub fn run_control_script_just_pressed(
        &mut self,
        entity_id: u32,
        control_key: &str,
        path: &str,
        source: &str,
        snapshot: Option<&EntitySnapshot>,
    ) -> ScriptResult<Vec<ScriptCmd>> {
        self.run_control_script_dispatch(
            entity_id,
            control_key,
            path,
            source,
            snapshot,
            ControlScriptDispatch::JustPressed,
        )
    }

    pub fn run_control_script(
        &mut self,
        entity_id: u32,
        control_key: &str,
        path: &str,
        source: &str,
        snapshot: Option<&EntitySnapshot>,
    ) -> ScriptResult<Vec<ScriptCmd>> {
        self.run_control_script_while_held(entity_id, control_key, path, source, snapshot)
    }

    pub fn run_trigger_enter_hook(
        &mut self,
        trigger_id: u32,
        actor_id: u32,
        trigger_snapshot: Option<&EntitySnapshot>,
        actor_snapshot: Option<&EntitySnapshot>,
    ) -> ScriptResult<Vec<ScriptCmd>> {
        let trigger = entity_to_dynamic(trigger_id, trigger_snapshot);
        let actor = entity_to_dynamic(actor_id, actor_snapshot);

        if let Some(scripts) = self.scripts.get(&trigger_id) {
            let scripts: Vec<_> = scripts
                .iter()
                .map(|s| (s.path.clone(), s.user_source.clone(), s.ast.clone()))
                .collect();
            for (path, user_source, ast) in scripts {
                if Self::source_defines_fn(&user_source, "on_trigger_enter") {
                    let cache_key = format!("{path}::on_trigger_enter::invoke");
                    let profile = self.profile;
                    match self.invoke_script_ast(
                        &cache_key,
                        &user_source,
                        "on_trigger_enter!(trigger, actor);",
                        move |s| wrap_user_source(profile, s),
                    ) {
                        Ok(ast) => {
                            let mut scope = Scope::new();
                            scope.push("trigger", trigger.clone());
                            scope.push("actor", actor.clone());
                            if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                                log::warn!("[scripting] on_trigger_enter '{path}': {e}");
                            }
                        }
                        Err(e) => {
                            log::warn!("[scripting] on_trigger_enter compile '{path}': {e}");
                        }
                    }
                } else {
                    let mut scope = Scope::new();
                    if let Err(e) = self.engine.call_fn::<()>(
                        &mut scope,
                        &ast,
                        "on_trigger_enter",
                        (trigger.clone(), actor.clone()),
                    ) {
                        log::warn!("[scripting] on_trigger_enter '{path}': {e}");
                    }
                }
            }
        } else {
            log::warn!(
                "[trigger] entrada detectada en trigger {trigger_id} pero no tiene scripts adjuntos"
            );
        }

        Ok(self.api_ctx.drain_cmds())
    }

    pub fn tick(
        &mut self,
        dt: f32,
        snapshots: &HashMap<u32, EntitySnapshot>,
        player_ui_active_screen: Option<&str>,
    ) -> Vec<ScriptCmd> {
        if self.profile == ScriptEngineProfile::Engine3d
            && let Ok(mut guard) = self.api_ctx.player_ui_active_screen.lock()
        {
            *guard = player_ui_active_screen.map(str::to_string);
        }

        let entity_ids: Vec<u32> = self.scripts.keys().copied().collect();

        let mut pending_starts: Vec<(u32, usize)> = Vec::new();
        for entity_id in &entity_ids {
            if let Some(scripts) = self.scripts.get_mut(entity_id) {
                for (idx, script) in scripts.iter_mut().enumerate() {
                    if !script.started {
                        script.started = true;
                        pending_starts.push((*entity_id, idx));
                    }
                }
            }
        }

        for (entity_id, idx) in pending_starts {
            let snapshot = snapshots.get(&entity_id);
            let (path, user_source, ast) = {
                let script = &self.scripts.get(&entity_id).unwrap()[idx];
                (
                    script.path.clone(),
                    script.user_source.clone(),
                    script.ast.clone(),
                )
            };
            self.run_entity_method(
                &path,
                &user_source,
                &ast,
                "on_start",
                "on_start!(entity);",
                entity_id,
                snapshot,
            );
        }

        for entity_id in entity_ids {
            let snapshot = snapshots.get(&entity_id);
            let entity = entity_to_dynamic(entity_id, snapshot);

            let scripts: Vec<_> = self
                .scripts
                .get(&entity_id)
                .map(|scripts| {
                    scripts
                        .iter()
                        .map(|s| (s.path.clone(), s.user_source.clone(), s.ast.clone()))
                        .collect()
                })
                .unwrap_or_default();

            for (path, user_source, ast) in scripts {
                if Self::source_defines_fn(&user_source, "update") {
                    let cache_key = format!("{path}::update::invoke");
                    let profile = self.profile;
                    match self.invoke_script_ast(
                        &cache_key,
                        &user_source,
                        "update!(entity, dt);",
                        move |s| wrap_user_source(profile, s),
                    ) {
                        Ok(ast) => {
                            let mut scope = Scope::new();
                            scope.push("entity", entity.clone());
                            scope.push("dt", dt as f64);
                            if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                                log::warn!("[scripting] update '{path}': {e}");
                            }
                        }
                        Err(e) => log::warn!("[scripting] update compile '{path}': {e}"),
                    }
                } else {
                    let mut scope = Scope::new();
                    if let Err(e) = self.engine.call_fn::<()>(
                        &mut scope,
                        &ast,
                        "update",
                        (entity.clone(), dt as f64),
                    ) {
                        log::warn!("[scripting] update '{path}': {e}");
                    }
                }
            }
        }

        self.api_ctx.drain_cmds()
    }

    fn run_entity_method(
        &mut self,
        path: &str,
        user_source: &str,
        base_ast: &AST,
        method: &str,
        invoke_suffix: &str,
        entity_id: u32,
        snapshot: Option<&EntitySnapshot>,
    ) {
        let entity = entity_to_dynamic(entity_id, snapshot);
        if Self::source_defines_fn(user_source, method) {
            let cache_key = format!("{path}::{method}::invoke");
            let profile = self.profile;
            match self.invoke_script_ast(&cache_key, user_source, invoke_suffix, move |s| {
                wrap_user_source(profile, s)
            }) {
                Ok(ast) => {
                    let mut scope = Scope::new();
                    scope.push("entity", entity);
                    if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                        log::warn!("[scripting] {method} '{path}': {e}");
                    }
                }
                Err(e) => log::warn!("[scripting] compile {method} '{path}': {e}"),
            }
        } else {
            let mut scope = Scope::new();
            if let Err(e) = self
                .engine
                .call_fn::<()>(&mut scope, base_ast, method, (entity,))
            {
                log::warn!("[scripting] {method}: {e}");
            }
        }
    }

    fn run_scene_method(
        &mut self,
        user_source: &str,
        base_ast: &AST,
        method: &str,
        invoke_suffix: &str,
        dt: Option<f32>,
    ) {
        let cache_key = format!("scene::{method}::invoke");
        if Self::source_defines_fn(user_source, method) {
            let profile = self.profile;
            match self.invoke_script_ast(&cache_key, user_source, invoke_suffix, |src| {
                wrap_scene_source(profile, src)
            }) {
                Ok(ast) => {
                    let mut scope = Scope::new();
                    if let Some(dt) = dt {
                        scope.push("dt", dt as f64);
                    }
                    if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                        log::warn!("[scripting] {method}: {e}");
                    }
                }
                Err(e) => log::warn!("[scripting] compile {method}: {e}"),
            }
        } else {
            let mut scope = Scope::new();
            let result = if let Some(dt) = dt {
                self.engine
                    .call_fn::<()>(&mut scope, base_ast, method, (dt as f64,))
            } else {
                self.engine.call_fn::<()>(&mut scope, base_ast, method, ())
            };
            if let Err(e) = result {
                log::warn!("[scripting] {method}: {e}");
            }
        }
    }
}

/// Formatea el valor de retorno de un snippet de consola para mostrarlo
/// (`75.0` → `75`, cadena sin comillas, `()` → `None`).
fn format_console_value(value: &Dynamic) -> Option<String> {
    if value.is_unit() {
        return None;
    }
    if let Ok(value) = value.as_int() {
        return Some(value.to_string());
    }
    if let Ok(value) = value.as_float() {
        return Some(value.to_string());
    }
    if let Ok(value) = value.as_bool() {
        return Some(value.to_string());
    }
    if let Ok(value) = value.as_immutable_string_ref() {
        return Some(value.to_string());
    }
    Some(format!("{value}"))
}

fn entity_to_dynamic(entity_id: u32, snap: Option<&EntitySnapshot>) -> Dynamic {
    let mut map = Map::new();
    map.insert("id".into(), Dynamic::from(entity_id as INT));
    if let Some(s) = snap {
        map.insert("x".into(), Dynamic::from(s.x as f64));
        map.insert("y".into(), Dynamic::from(s.y as f64));
        map.insert("z".into(), Dynamic::from(s.z as f64));
        map.insert("scale_x".into(), Dynamic::from(s.scale_x as f64));
        map.insert("scale_y".into(), Dynamic::from(s.scale_y as f64));
        map.insert("facing_right".into(), Dynamic::from(s.facing_right));
        map.insert("facing_sign".into(), Dynamic::from(s.facing_sign as f64));
        let anims: rhai::Array = s
            .animations
            .iter()
            .map(|n| Dynamic::from(n.clone()))
            .collect();
        map.insert("animations".into(), Dynamic::from(anims));
    }
    Dynamic::from_map(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{
        Catalog, CatalogEntry, CatalogSet, LocaleId, MessageTemplate, PluralCategory,
    };
    use crate::scripting::api::{
        ScriptApiContext, register_native_api, wrap_scene_source, wrap_user_source,
    };

    fn compile_control(profile: ScriptEngineProfile, source: &str) -> Result<(), String> {
        let mut engine = ScriptEngine::new(profile).unwrap();
        engine
            .control_ast("test_control", source, "on_keep", false)
            .map(|_| ())
    }

    fn locale(value: &str) -> LocaleId {
        LocaleId::parse(value).expect("test locale should parse")
    }

    fn entry(source: &str, translated: &str) -> CatalogEntry {
        CatalogEntry {
            source: source.to_owned(),
            template: MessageTemplate::text(translated),
        }
    }

    fn plural_entry(source: &str, forms: &[(PluralCategory, &str)]) -> CatalogEntry {
        CatalogEntry {
            source: source.to_owned(),
            template: MessageTemplate::plural(
                forms
                    .iter()
                    .map(|(category, text)| (*category, (*text).to_owned()))
                    .collect(),
            ),
        }
    }

    fn test_catalogs() -> CatalogSet {
        let mut english = Catalog::new(locale("en"), "game");
        english.insert("hello", entry("Hello", "Hello"));
        let mut spanish = Catalog::new(locale("es"), "game");
        spanish.insert("hello", entry("Hello", "Hola"));
        CatalogSet::new(locale("en"), locale("en"), vec![english, spanish])
    }

    fn plural_catalogs() -> CatalogSet {
        let source = "{count} item";
        let mut english = Catalog::new(locale("en"), "game");
        english.insert(
            "items",
            plural_entry(
                source,
                &[
                    (PluralCategory::One, "{count} item"),
                    (PluralCategory::Other, "{count} items"),
                ],
            ),
        );

        let mut russian = Catalog::new(locale("ru"), "game");
        russian.insert(
            "items",
            plural_entry(
                source,
                &[
                    (PluralCategory::One, "{count} один"),
                    (PluralCategory::Few, "{count} мало"),
                    (PluralCategory::Many, "{count} много"),
                    (PluralCategory::Other, "{count} другое"),
                ],
            ),
        );

        let mut arabic = Catalog::new(locale("ar"), "game");
        arabic.insert(
            "items",
            plural_entry(
                source,
                &[
                    (PluralCategory::Zero, "{count} صفر"),
                    (PluralCategory::One, "{count} один"),
                    (PluralCategory::Two, "{count} два"),
                    (PluralCategory::Few, "{count} мало"),
                    (PluralCategory::Many, "{count} много"),
                    (PluralCategory::Other, "{count} другое"),
                ],
            ),
        );

        CatalogSet::new(locale("en"), locale("en"), vec![english, russian, arabic])
    }

    fn eval_entity_source(engine: &mut ScriptEngine, source: &str) -> Dynamic {
        let wrapped = wrap_user_source(engine.profile, source);
        let ast = engine
            .engine
            .compile(&wrapped)
            .expect("entity script should compile");
        engine
            .engine
            .eval_ast::<Dynamic>(&ast)
            .expect("entity script should evaluate")
    }

    #[test]
    fn preamble_only_compiles() {
        let wrapped = wrap_user_source(ScriptEngineProfile::Engine3d, "");
        let mut engine = Engine::new();
        register_native_api(
            &mut engine,
            &ScriptApiContext::new(ScriptEngineProfile::Engine3d),
        );
        engine.compile(&wrapped).expect("preamble only");
    }

    #[test]
    fn all_i18n_preambles_compile() {
        let source = r#"
engine.set_language("es");
engine.set_locale("es-MX");
let language = engine.get_language();
let locale = engine.get_locale();
let translated = tr("hello", "Hello");
let from_catalog = tr("hello");
let native = __engine_tr("hello", "Hello");
let plural = tr_n("items", 2);
let plural_with_source = tr_n("items", 2.5, "{count} items");
let formatted = tr_fmt("welcome", #{ name: "Ada" });
let formatted_with_source = tr_fmt("welcome", #{ name: "Ada" }, "Hello {name}");
"#;

        for profile in [ScriptEngineProfile::Engine2d, ScriptEngineProfile::Engine3d] {
            for wrapped in [
                wrap_user_source(profile, source),
                wrap_scene_source(profile, source),
            ] {
                let mut engine = Engine::new();
                register_native_api(&mut engine, &ScriptApiContext::new(profile));
                engine
                    .compile(&wrapped)
                    .expect("i18n preamble should compile");
            }
        }
    }

    #[test]
    fn script_language_and_locale_changes_are_immediate() {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        engine.set_i18n(test_catalogs(), locale("en"), locale("en-US"));

        let result = eval_entity_source(
            &mut engine,
            r#"
engine.set_language("es");
engine.set_locale("es-MX");
engine.get_locale() + ":" + tr("hello", "Hello")
"#,
        );

        assert_eq!(result.cast::<String>(), "es-MX:Hola");
        let snapshot = engine.i18n_snapshot();
        assert_eq!(snapshot.active_language, locale("es"));
        assert_eq!(snapshot.formatting_locale, locale("es-MX"));
    }

    #[test]
    fn tr_with_source_uses_active_language() {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        engine.set_i18n(test_catalogs(), locale("es"), locale("es-MX"));

        let result = eval_entity_source(&mut engine, r#"tr("hello", "Hello")"#);

        assert_eq!(result.cast::<String>(), "Hola");
    }

    #[test]
    fn tr_with_source_uses_catalog_fallback_then_literal_source() {
        let mut english = Catalog::new(locale("en"), "game");
        let mut spanish = Catalog::new(locale("es"), "game");
        spanish.insert("hello", entry("Hello", "Hola"));
        english.insert("literal", entry("Literal", "Literal"));
        let catalogs = CatalogSet::new(locale("en"), locale("es"), vec![english, spanish]);

        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        engine.set_i18n(catalogs, locale("fr"), locale("fr-FR"));

        let result = eval_entity_source(
            &mut engine,
            r#"[tr("hello", "Hello"), tr("literal", "Literal")]"#,
        )
        .cast::<rhai::Array>();

        assert_eq!(result[0].clone().cast::<String>(), "Hola");
        assert_eq!(result[1].clone().cast::<String>(), "Literal");
    }

    #[test]
    fn tr_without_source_uses_default_catalog_and_never_invents_missing_text() {
        let mut english = Catalog::new(locale("en"), "game");
        english.insert("hello", entry("Hello", "Hello"));
        let mut spanish = Catalog::new(locale("es"), "game");
        spanish.insert("hello", entry("Hello", "Hola"));
        let catalogs = CatalogSet::new(locale("en"), locale("fr"), vec![english, spanish]);

        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        engine.set_i18n(catalogs, locale("es"), locale("es-MX"));

        let result = eval_entity_source(&mut engine, r#"[tr("hello"), tr("missing")]"#)
            .cast::<rhai::Array>();

        assert_eq!(result[0].clone().cast::<String>(), "Hola");
        assert_eq!(result[1].clone().cast::<String>(), "");
    }

    #[test]
    fn identical_language_and_locale_are_noops() {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        engine.set_i18n(test_catalogs(), locale("en"), locale("en-US"));
        let initial = engine.i18n_snapshot();

        let _ = eval_entity_source(
            &mut engine,
            r#"
engine.set_language("EN");
engine.set_locale("en-us");
"#,
        );

        assert_eq!(engine.i18n_snapshot().epoch, initial.epoch);
        assert!(engine.drain_i18n_changes().is_empty());
    }

    #[test]
    fn authoritative_set_i18n_discards_pending_changes() {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        engine.set_i18n(test_catalogs(), locale("en"), locale("en-US"));

        let _ = eval_entity_source(
            &mut engine,
            r#"
engine.set_language("es");
engine.set_locale("es-MX");
"#,
        );
        let script_state = engine.i18n_snapshot();

        engine.set_i18n(test_catalogs(), locale("es"), locale("es-MX"));

        assert_eq!(engine.i18n_snapshot().epoch, script_state.epoch);
        assert!(engine.drain_i18n_changes().is_empty());
    }

    #[test]
    fn tr_n_selects_russian_and_arabic_plural_forms() {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        engine.set_i18n(plural_catalogs(), locale("en"), locale("en"));

        let result = eval_entity_source(
            &mut engine,
            r#"
engine.set_language("ru");
engine.set_locale("ru");
let ru = tr_n("items", 1)
    + "|" + tr_n("items", 2)
    + "|" + tr_n("items", 5)
    + "|" + tr_n("items", 1.5)
    + "|" + tr_n("items", 21, "{count} item")
    + "|" + tr_n("items", 2.5, "{count} item");
engine.set_language("ar");
engine.set_locale("ar");
let ar = tr_n("items", 0)
    + "|" + tr_n("items", 1)
    + "|" + tr_n("items", 2)
    + "|" + tr_n("items", 3)
    + "|" + tr_n("items", 11)
    + "|" + tr_n("items", 100)
    + "|" + tr_n("items", 1.5);
ru + "|" + ar
"#,
        );

        assert_eq!(
            result.cast::<String>(),
            "1 один|2 мало|5 много|1.5 другое|21 один|2.5 другое|0 صفر|1 один|2 два|3 мало|11 много|100 другое|1.5 другое"
        );
    }

    #[test]
    fn tr_n_plural_rules_use_catalog_locale_not_formatting_locale() {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        engine.set_i18n(plural_catalogs(), locale("ru"), locale("en-US"));

        let russian =
            eval_entity_source(&mut engine, r#"tr_n("items", 2) + "|" + tr_n("items", 5)"#);
        assert_eq!(russian.cast::<String>(), "2 мало|5 много");

        engine.set_i18n(plural_catalogs(), locale("ar"), locale("en"));

        let arabic =
            eval_entity_source(&mut engine, r#"tr_n("items", 2) + "|" + tr_n("items", 3)"#);
        assert_eq!(arabic.cast::<String>(), "2 два|3 мало");
    }

    #[test]
    fn tr_fmt_converts_nested_rhai_maps_and_supports_optional_source() {
        let source = "Hello {name}: {count} {ratio} {enabled} {nested}";
        let translated = "Hola {name}: {count} {ratio} {enabled} {nested}";
        let mut english = Catalog::new(locale("en"), "game");
        english.insert("welcome", entry(source, source));
        let mut spanish = Catalog::new(locale("es"), "game");
        spanish.insert("welcome", entry(source, translated));
        let catalogs = CatalogSet::new(locale("en"), locale("en"), vec![english, spanish]);

        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        engine.set_i18n(catalogs, locale("es"), locale("es"));

        let result = eval_entity_source(
            &mut engine,
            r#"
let args = #{
    name: "Ada",
    count: 3,
    ratio: 2.5,
    enabled: true,
    nested: #{ items: [1, "two", false] }
};
[
    tr_fmt("welcome", args),
    tr_fmt("welcome", args, "Hello {name}: {count} {ratio} {enabled} {nested}")
]
"#,
        )
        .cast::<rhai::Array>();

        let expected = "Hola Ada: 3 2.5 true {\"items\":[1,\"two\",false]}".to_owned();
        assert_eq!(result[0].clone().cast::<String>(), expected);
        assert_eq!(result[1].clone().cast::<String>(), expected);
    }

    #[test]
    fn i18n_changes_drain_and_epoch_increments() {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        engine.set_i18n(test_catalogs(), locale("en"), locale("en-US"));
        assert!(engine.drain_i18n_changes().is_empty());
        let initial = engine.i18n_snapshot();

        let _ = eval_entity_source(
            &mut engine,
            r#"
engine.set_language("es");
engine.set_locale("es-MX");
"#,
        );

        let snapshot = engine.i18n_snapshot();
        assert_eq!(snapshot.epoch, initial.epoch.wrapping_add(2));
        assert_eq!(
            engine.drain_i18n_changes(),
            vec![
                I18nChange::LanguageChanged {
                    language: locale("es"),
                    epoch: initial.epoch.wrapping_add(1),
                },
                I18nChange::LocaleChanged {
                    locale: locale("es-MX"),
                    epoch: initial.epoch.wrapping_add(2),
                },
            ]
        );
        assert!(engine.drain_i18n_changes().is_empty());
    }

    #[test]
    fn default_fp_move_control_compiles() {
        let source = "let WALK_SPEED = 4;\nengine.fp_set_walk_speed(WALK_SPEED);\nengine.fp_press_key(\"W\");\n";
        compile_control(ScriptEngineProfile::Engine3d, source).expect("fp move control");
    }

    #[test]
    fn control_bare_body_produces_fp_press_key() {
        use crate::scripting::ScriptCmd;
        let source = "let WALK_SPEED = 4.0;\nengine.fp_set_walk_speed(WALK_SPEED);\nengine.fp_press_key(\"W\");\n";
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let cmds = se
            .run_control_script_while_held(1, "W", "fp_move_forward", source, None)
            .expect("run bare body");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::PlayControllerPressKey { key } if key == "W")),
            "expected fp_press_key cmd, got {cmds:?}"
        );
    }

    #[test]
    fn control_bare_body_int_walk_speed_produces_fp_press_key() {
        use crate::scripting::ScriptCmd;
        let source = "let WALK_SPEED = 4;\nengine.fp_set_walk_speed(WALK_SPEED);\nengine.fp_press_key(\"S\");\n";
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let cmds = se
            .run_control_script_while_held(1, "S", "fp_move_back", source, None)
            .expect("run bare body with int walk speed");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::PlayControllerSetWalkSpeed(s) if (*s - 4.0).abs() < f32::EPSILON
            )),
            "expected walk speed cmd, got {cmds:?}"
        );
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::PlayControllerPressKey { key } if key == "S")),
            "expected fp_press_key cmd, got {cmds:?}"
        );
    }

    #[test]
    fn entity_on_start_callback_sees_engine() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_start(entity) {
    engine.log("started");
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        se.attach_script(1, "test_entity", source).expect("attach");
        let cmds = se.tick(0.016, &HashMap::new(), None);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::Log { message } if message == "started")),
            "expected log cmd from on_start, got {cmds:?}"
        );
    }

    #[test]
    fn control_on_keep_callback_produces_fp_press_key() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_keep(entity, control_key) {
    engine.fp_press_key("W");
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let cmds = se
            .run_control_script_while_held(1, "W", "fp_move_callback", source, None)
            .expect("run on_keep callback");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::PlayControllerPressKey { key } if key == "W")),
            "expected fp_press_key cmd, got {cmds:?}"
        );
    }

    #[test]
    fn entity_update_int_move_entity_produces_cmd() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn update(entity, dt) {
    engine.move_entity(entity.id, 4, 1, 0);
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        se.attach_script(1, "move_right", source).expect("attach");
        let cmds = se.tick(0.016, &HashMap::new(), None);
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::MoveEntity { id: 1, speed, dir_x, dir_y }
                    if *speed == 4.0 && *dir_x == 1.0 && *dir_y == 0.0
            )),
            "expected move_entity cmd, got {cmds:?}"
        );
    }

    #[test]
    fn control_move_control_maps_binding_key() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_keep(entity, control_key) {
    engine.move_control(entity.id, 7.0);
    engine.play_animation(entity.id, "Run");
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        let cmds = se
            .run_control_script_while_held(1, "D", "move_right", source, None)
            .expect("run move_control");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::MoveEntity { id: 1, speed, dir_x, dir_y }
                    if (*speed - 7.0).abs() < f32::EPSILON && *dir_x == 1.0 && *dir_y == 0.0
            )),
            "expected move_entity from move_control, got {cmds:?}"
        );
    }

    #[test]
    fn scene_on_scene_start_callback_sees_engine() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_scene_start() {
    engine.log("scene ready");
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        se.load_scene_script(1, source).expect("load scene");
        let cmds = se.on_scene_play_start();
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::Log { message } if message == "scene ready")),
            "expected log cmd from on_scene_start, got {cmds:?}"
        );
    }

    #[test]
    fn scene_settings_calls_emit_graphics_commands() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_scene_start() {
    engine.set_vsync(true);
    engine.set_shadow_tier("high");
    engine.set_reflection_mode("ssr");
    engine.set_reflection_tier("high");
    engine.set_graphics_texture_tier("high");
    engine.set_taa(true);
    engine.set_camera_filter("blur", true);
    engine.set_camera_filter_param("pixel_scale", 6.0);
    engine.set_camera_border_color(1.0, 0.0, 0.0, 1.0);
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        se.load_scene_script(1, source).expect("load scene");
        let cmds = se.on_scene_play_start();
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::SetShadowTier { tier } if tier == "high")),
            "expected shadow tier cmd, got {cmds:?}"
        );
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::SetReflectionMode { mode } if mode == "ssr")),
            "expected reflection mode cmd, got {cmds:?}"
        );
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::SetVsync { enabled: true })),
            "expected vsync cmd, got {cmds:?}"
        );
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::SetCameraFilter { name, enabled: true } if name == "blur"
            )),
            "expected camera filter cmd, got {cmds:?}"
        );
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::SetCameraFilterParam { name, value } if name == "pixel_scale" && *value == 6.0
            )),
            "expected camera filter param cmd, got {cmds:?}"
        );
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::SetCameraBorderColor { color } if *color == [1.0, 0.0, 0.0, 1.0]
            )),
            "expected camera border color cmd, got {cmds:?}"
        );
    }

    #[test]
    fn ui_script_callbacks_emit_ui_and_graphics_commands() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_ui_start() {
    engine.ui_set_text("vsync", "Vsync: On");
}

fn on_ui_click(key) {
    if key == "vsync" {
        engine.set_vsync(false);
        engine.ui_set_text("vsync", "Vsync: Off");
    }
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        se.load_ui_script("menu-settings", source)
            .expect("ui script");
        let start = se.run_ui_start();
        assert!(
            start.iter().any(|c| matches!(
                c,
                ScriptCmd::UiSetText { key, text } if key == "vsync" && text == "Vsync: On"
            )),
            "expected ui_set_text from on_ui_start, got {start:?}"
        );
        let click = se.run_ui_click("vsync");
        assert!(
            click
                .iter()
                .any(|c| matches!(c, ScriptCmd::SetVsync { enabled: false })),
            "expected vsync cmd from on_ui_click, got {click:?}"
        );
        assert!(
            click.iter().any(|c| matches!(
                c,
                ScriptCmd::UiSetText { key, text } if key == "vsync" && text == "Vsync: Off"
            )),
            "expected ui_set_text from on_ui_click, got {click:?}"
        );
    }

    #[test]
    fn ui_script_menu_commands_emit_expected_variants() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_ui_click(key) {
    if key == "open" { engine.ui_show_menu("menu-settings"); }
    if key == "close" { engine.ui_hide_menu(); }
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        se.load_ui_script("menu-settings", source)
            .expect("ui script");
        assert!(se.run_ui_click("open").iter().any(|c| matches!(
            c,
            ScriptCmd::UiShowMenu { screen_id } if screen_id == "menu-settings"
        )));
        assert!(
            se.run_ui_click("close")
                .iter()
                .any(|c| matches!(c, ScriptCmd::UiHideMenu))
        );
    }

    #[test]
    fn ui_element_script_on_click_emits_commands() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_click() {
    engine.set_vsync(false);
    engine.ui_set_text("vsync", "Vsync: Off");
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let cmds = se.run_ui_element_script("vsync#7", source);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::SetVsync { enabled: false })),
            "expected vsync cmd from element script, got {cmds:?}"
        );
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::UiSetText { key, text } if key == "vsync" && text == "Vsync: Off"
            )),
            "expected ui_set_text from element script, got {cmds:?}"
        );
    }

    #[test]
    fn ui_script_can_build_layout_from_rhai() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_ui_start() {
    engine.ui_add_button("open", "Open", 0.0, 0.2, 0.5, 0.12);
    engine.ui_remove_element("old");
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        se.load_ui_script("menu-settings", source)
            .expect("ui script");
        let cmds = se.run_ui_start();
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::UiAddButton { key, text, .. } if key == "open" && text == "Open"
            )),
            "expected ui_add_button, got {cmds:?}"
        );
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::UiRemoveElement { key } if key == "old"
            )),
            "expected ui_remove_element, got {cmds:?}"
        );
    }

    #[test]
    fn life_script_commands_emit_expected_variants() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_ui_start() {
    engine.damage_life(25.0);
    engine.heal_life(10.0);
    engine.set_life(50.0);
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        se.load_ui_script("hud-main", source).expect("ui script");
        let cmds = se.run_ui_start();
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 25.0)),
            "expected damage_life, got {cmds:?}"
        );
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::HealLife { amount } if *amount == 10.0)),
            "expected heal_life, got {cmds:?}"
        );
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::SetLife { value } if *value == 50.0)),
            "expected set_life, got {cmds:?}"
        );
    }

    #[test]
    fn console_snippet_drains_damage_and_returns_life_value() {
        use crate::scripting::ScriptCmd;
        for profile in [ScriptEngineProfile::Engine3d, ScriptEngineProfile::Engine2d] {
            let mut se = ScriptEngine::new(profile).unwrap();
            se.sync_life_readback(&std::collections::HashMap::from([(
                crate::player_ui::config::LIFE_BAR_ACTIVE_READBACK_KEY.to_string(),
                100.0,
            )]));
            let (value, cmds) = se
                .eval_console_snippet("engine.damage_life(25.0)")
                .expect("damage snippet");
            assert_eq!(value, None, "damage_life no retorna valor");
            assert!(
                cmds.iter()
                    .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 25.0)),
                "expected DamageLife drained, got {cmds:?}"
            );
            // El host aplica el daño y re-sincroniza el readback (centinela de
            // la activa): la consola devuelve el valor ya aplicado.
            se.sync_life_readback(&std::collections::HashMap::from([(
                crate::player_ui::config::LIFE_BAR_ACTIVE_READBACK_KEY.to_string(),
                75.0,
            )]));
            let (value, cmds) = se
                .eval_console_snippet("engine.life()")
                .expect("life snippet");
            assert_eq!(value.as_deref(), Some("75"));
            assert!(cmds.is_empty(), "life no encola comandos, got {cmds:?}");
            // Shim: la forma vieja con clave sigue leyendo la activa.
            let (value, _cmds) = se
                .eval_console_snippet("engine.life(\"life\")")
                .expect("life(key) shim snippet");
            assert_eq!(value.as_deref(), Some("75"));
            assert!(cmds.is_empty(), "life no encola comandos, got {cmds:?}");
        }
    }

    #[test]
    fn console_snippet_life_accepts_integer_literals() {
        use crate::scripting::ScriptCmd;
        // Rhai despacha los literales enteros como i64 y no los convierte a
        // f64 al llamar natives: `50` debe valer igual que `50.0`.
        for profile in [ScriptEngineProfile::Engine3d, ScriptEngineProfile::Engine2d] {
            let mut se = ScriptEngine::new(profile).unwrap();
            let (_, cmds) = se
                .eval_console_snippet("engine.damage_life(50)")
                .expect("damage_life with i64 literal");
            assert!(
                cmds.iter()
                    .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 50.0)),
                "expected DamageLife 50.0 from integer, got {cmds:?}"
            );
            let (_, cmds) = se
                .eval_console_snippet("engine.heal_life(10)")
                .expect("heal_life with i64 literal");
            assert!(
                cmds.iter()
                    .any(|c| matches!(c, ScriptCmd::HealLife { amount } if *amount == 10.0)),
                "expected HealLife 10.0 from integer, got {cmds:?}"
            );
            let (_, cmds) = se
                .eval_console_snippet("engine.set_life(75)")
                .expect("set_life with i64 literal");
            assert!(
                cmds.iter()
                    .any(|c| matches!(c, ScriptCmd::SetLife { value } if *value == 75.0)),
                "expected SetLife 75.0 from integer, got {cmds:?}"
            );
            // El float sigue yendo a su registro, sin ambigüedad.
            let (_, cmds) = se
                .eval_console_snippet("engine.damage_life(25.0)")
                .expect("damage_life with f64 literal");
            assert!(
                cmds.iter()
                    .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 25.0)),
                "expected DamageLife 25.0 from float, got {cmds:?}"
            );
            // Shim de compatibilidad: la forma vieja (clave, monto) sigue
            // drenando el mismo comando, ignorando la clave.
            let (_, cmds) = se
                .eval_console_snippet("engine.damage_life(\"life\", 50)")
                .expect("damage_life shim (clave, i64)");
            assert!(
                cmds.iter()
                    .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 50.0)),
                "expected shim DamageLife 50.0, got {cmds:?}"
            );
            let (_, cmds) = se
                .eval_console_snippet("engine.heal_life(\"cualquier\", 10.0)")
                .expect("heal_life shim (clave, f64)");
            assert!(
                cmds.iter()
                    .any(|c| matches!(c, ScriptCmd::HealLife { amount } if *amount == 10.0)),
                "expected shim HealLife 10.0, got {cmds:?}"
            );
            let (_, cmds) = se
                .eval_console_snippet("engine.set_life(\"life\", 75.0)")
                .expect("set_life shim (clave, f64)");
            assert!(
                cmds.iter()
                    .any(|c| matches!(c, ScriptCmd::SetLife { value } if *value == 75.0)),
                "expected shim SetLife 75.0, got {cmds:?}"
            );
            // No hay natives i32/u32 en la API: los ids son i64 (INT de Rhai) y
            // el literal entero les llega tal cual, sin sobrecarga.
            let (_, cmds) = se
                .eval_console_snippet("engine.stop_animation(3)")
                .expect("stop_animation with i64 literal");
            assert!(
                cmds.iter()
                    .any(|c| matches!(c, ScriptCmd::StopAnimation { id } if *id == 3)),
                "expected StopAnimation id 3, got {cmds:?}"
            );
        }
    }

    #[test]
    fn console_snippet_float_natives_accept_integers_3d() {
        use crate::scripting::ScriptCmd;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let (_, cmds) = se
            .eval_console_snippet("engine.set_camera_filter_param(\"vignette\", 2)")
            .expect("camera filter param with i64 literal");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::SetCameraFilterParam { name, value } if name == "vignette" && *value == 2.0
            )),
            "expected SetCameraFilterParam 2.0, got {cmds:?}"
        );
        let (_, cmds) = se
            .eval_console_snippet("engine.fp_set_walk_speed(3)")
            .expect("fp_set_walk_speed with i64 literal");
        assert!(
            cmds.iter().any(
                |c| matches!(c, ScriptCmd::PlayControllerSetWalkSpeed(speed) if *speed == 3.0)
            ),
            "expected walk speed 3.0, got {cmds:?}"
        );
        // Mixto int/float en un nativo de 4 floats (color RGBA).
        let (_, cmds) = se
            .eval_console_snippet("engine.set_camera_border_color(1, 0.0, 0, 1.0)")
            .expect("border color mixed int/float");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::SetCameraBorderColor { color } if *color == [1.0, 0.0, 0.0, 1.0]
            )),
            "expected border color [1,0,0,1], got {cmds:?}"
        );
        let (_, cmds) = se
            .eval_console_snippet("engine.ui_set_color(\"title\", 1, 0, 0, 1)")
            .expect("ui_set_color with i64 literals");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::UiSetColor { key, r, g, b, a }
                    if key == "title" && *r == 1.0 && *g == 0.0 && *b == 0.0 && *a == 1.0
            )),
            "expected UiSetColor 1,0,0,1, got {cmds:?}"
        );
        let (_, cmds) = se
            .eval_console_snippet("engine.ui_add_button(\"ok\", \"OK\", 1, 2, 3, 4)")
            .expect("ui_add_button with i64 literals");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::UiAddButton { key, text, center_x, center_y, width, height }
                    if key == "ok" && text == "OK" && *center_x == 1.0 && *center_y == 2.0
                        && *width == 3.0 && *height == 4.0
            )),
            "expected UiAddButton 1,2,3,4, got {cmds:?}"
        );
        let (_, cmds) = se
            .eval_console_snippet("engine.fire_projectile(1, 2, 1, 0.0, 0)")
            .expect("fire_projectile mixed int/float");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::FireProjectile { template_id, from_id, dir_x, dir_y, dir_z }
                    if *template_id == 1 && *from_id == 2 && *dir_x == 1.0 && *dir_y == 0.0 && *dir_z == 0.0
            )),
            "expected FireProjectile 1,2,1,0,0, got {cmds:?}"
        );
    }

    #[test]
    fn console_snippet_float_natives_accept_integers_2d() {
        use crate::scripting::ScriptCmd;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        let (_, cmds) = se
            .eval_console_snippet("engine.apply_kinematic_gravity(5, 1, 2.0, 3)")
            .expect("apply_kinematic_gravity mixed int/float");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::ApplyKinematicGravity { id, speed_x, jump_speed_y, gravity }
                    if *id == 5 && *speed_x == 1.0 && *jump_speed_y == 2.0 && *gravity == 3.0
            )),
            "expected ApplyKinematicGravity 5,1,2,3, got {cmds:?}"
        );
        let (_, cmds) = se
            .eval_console_snippet("engine.fire_projectile(1, 2, 1, 0.0, 0)")
            .expect("fire_projectile mixed int/float 2d");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCmd::FireProjectile { template_id, from_id, dir_x, dir_y, dir_z }
                    if *template_id == 1 && *from_id == 2 && *dir_x == 1.0 && *dir_y == 0.0 && *dir_z == 0.0
            )),
            "expected FireProjectile 2d 1,2,1,0,0, got {cmds:?}"
        );
    }

    #[test]
    fn console_snippet_errors_do_not_panic_or_leak_commands() {
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let syntax = se.eval_console_snippet("engine.damage_life(\"life\", )");
        assert!(syntax.is_err(), "syntax error must return Err");
        // Error de runtime tras encolar: lo parcial se descarta.
        let runtime = se.eval_console_snippet("engine.damage_life(\"life\", 5.0); nope()");
        assert!(runtime.is_err(), "runtime error must return Err");
        let (value, cmds) = se.eval_console_snippet("1 + 2").expect("clean snippet");
        assert_eq!(value.as_deref(), Some("3"));
        assert!(cmds.is_empty(), "no commands may leak between snippets");
        assert!(se.eval_console_snippet("  ").is_err());
    }

    #[test]
    fn life_change_script_runs_with_key_value_max_and_readback() {
        use crate::scripting::ScriptCmd;
        // El readback alimenta `engine.life(key)` dentro del callback.
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        se.sync_life_readback(&std::collections::HashMap::from([(
            crate::player_ui::config::LIFE_BAR_ACTIVE_READBACK_KEY.to_string(),
            75.0,
        )]));
        let source = r#"fn on_life_change(key, value, max) {
    if engine.life() == value && value < max {
        engine.set_life(value);
    }
}"#;
        let cmds = se.run_ui_life_change_script("life#1", source, "life", 75.0, 100.0);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::SetLife { value } if *value == 75.0)),
            "expected set_life echo with readback, got {cmds:?}"
        );
    }

    #[test]
    fn trigger_on_trigger_enter_callback_sees_engine() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_trigger_enter(trigger, actor) {
    engine.log("triggered");
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
        se.attach_script(10, "trigger_script", source)
            .expect("attach");
        let cmds = se
            .run_trigger_enter_hook(10, 20, None, None)
            .expect("trigger hook");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::Log { message } if message == "triggered")),
            "expected log cmd from on_trigger_enter, got {cmds:?}"
        );
    }

    #[test]
    fn control_on_press_callback_produces_cmd() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn on_press(entity, control_key) {
    engine.fp_press_key("SPACE");
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let cmds = se
            .run_control_script_just_pressed(1, "SPACE", "fp_jump_press", source, None)
            .expect("run on_press callback");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::PlayControllerPressKey { key } if key == "SPACE")),
            "expected fp_press_key cmd, got {cmds:?}"
        );
    }

    #[test]
    fn mouse_left_projectile_2d_control_compiles() {
        let source = r#"if engine.is_play_mode() {
    let template_id = 1;
    let mx = engine.mouse_world_x();
    let my = engine.mouse_world_y();
    let dx = mx - entity.x;
    let dy = my - entity.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq > 0.000001 {
        let len = len_sq.sqrt();
        engine.fire_projectile(template_id, entity.id, dx / len, dy / len, 0.0);
    }
}"#;
        compile_control(ScriptEngineProfile::Engine2d, source)
            .expect("mouse left 2d projectile control");
    }

    #[test]
    fn mouse_left_projectile_3d_control_compiles() {
        let source = r#"if engine.is_play_mode() {
    let template_id = 1;
    engine.fire_projectile(template_id, entity.id, engine.play_aim_dir_x(), engine.play_aim_dir_y(), engine.play_aim_dir_z());
}"#;
        compile_control(ScriptEngineProfile::Engine3d, source)
            .expect("mouse left 3d projectile control");
    }

    #[test]
    fn interact_script_toggles_particle_emitter_through_rhai_api() {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let source = r#"const FIRE_EMITTER_ID = 58828270132527105; // 0x00D1_0000_0000_0001

fn on_interact(target, actor) {
    // Todo el control vive aquí: si el emisor existe se apaga y, si no, se
    // crea sobre el cubo con el preset de fuego del motor.
    if engine.has_particle_emitter(FIRE_EMITTER_ID) {
        engine.remove_particle_emitter(FIRE_EMITTER_ID);
        engine.log("Demo · fuego apagado");
    } else {
        engine.add_particle_emitter(
            FIRE_EMITTER_ID,
            "fire",
            target.x,
            target.y + 0.85,
            target.z,
        );
        engine.log("Demo · fuego encendido");
    }
}"#;
        let snapshot = EntitySnapshot {
            id: 7,
            x: -14.5,
            y: 0.6,
            z: 2.4,
            scale_x: 1.0,
            scale_y: 1.0,
            facing_right: true,
            facing_sign: 1.0,
            animations: std::sync::Arc::from([]),
        };

        let created = engine.run_interact_source("test", source, 7, 0, Some(&snapshot), None);
        let Some(ScriptCmd::AddParticleEmitter {
            id,
            material,
            position,
        }) = created.first()
        else {
            panic!("expected AddParticleEmitter, got {created:?}");
        };
        assert_eq!(*id, 58828270132527105);
        assert_eq!(material, "fire");
        assert!((position[0] - -14.5).abs() < 1.0e-5);
        assert!((position[1] - 1.45).abs() < 1.0e-5);
        assert!((position[2] - 2.4).abs() < 1.0e-5);

        engine.set_particle_emitter_ids(vec![58828270132527105]);
        let removed = engine.run_interact_source("test", source, 7, 0, Some(&snapshot), None);
        assert!(matches!(
            removed.first(),
            Some(ScriptCmd::RemoveParticleEmitter {
                id: 58828270132527105
            })
        ));
    }

    /// Compiles Rhai control scripts from the embedded 2D demo (and optional 3D DEMO save).
    #[test]
    fn demo_save_rhai_sources_compile() {
        use std::io::Read;
        use std::path::{Path, PathBuf};

        fn collect_rhai_dir(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_rhai_dir(&path, out);
                } else if path.extension().is_some_and(|e| e == "rhai")
                    && let Ok(source) = std::fs::read_to_string(&path)
                {
                    out.push((path, source));
                }
            }
        }

        fn collect_rhai_zip(save: &Path, out: &mut Vec<(PathBuf, String)>) {
            let Ok(file) = std::fs::File::open(save) else {
                return;
            };
            let Ok(mut archive) = zip::read::ZipArchive::new(file) else {
                return;
            };
            for i in 0..archive.len() {
                let Ok(mut entry) = archive.by_index(i) else {
                    continue;
                };
                let Ok(name) = entry.name() else {
                    continue;
                };
                let name = name.into_owned();
                if !name.ends_with(".rhai") {
                    continue;
                }
                let mut source = String::new();
                if entry.read_to_string(&mut source).is_ok() {
                    out.push((PathBuf::from(name), source));
                }
            }
        }

        let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let repo = workspace_root.clone();
        let mut sources: Vec<(ScriptEngineProfile, PathBuf, String)> = Vec::new();

        let save_2d = workspace_root.join("crates/engine-2d/src/engine2d/assets/DEMO_2d.save");
        let save_3d = repo.join("DEMO_3d_FIRST_PERSON.save");
        let tmp_2d = repo.join(".tmp_demo2d");
        let tmp_3d = repo.join(".tmp_demo3d");

        let mut from_2d = Vec::new();
        if tmp_2d.is_dir() {
            collect_rhai_dir(&tmp_2d, &mut from_2d);
        } else if save_2d.is_file() {
            collect_rhai_zip(&save_2d, &mut from_2d);
        }
        let from_2d_count = from_2d.len();
        for (path, source) in from_2d {
            sources.push((ScriptEngineProfile::Engine2d, path, source));
        }

        let mut from_3d = Vec::new();
        if tmp_3d.is_dir() {
            collect_rhai_dir(&tmp_3d, &mut from_3d);
        } else if save_3d.is_file() {
            collect_rhai_zip(&save_3d, &mut from_3d);
        }
        for (path, source) in from_3d {
            sources.push((ScriptEngineProfile::Engine3d, path, source));
        }

        assert!(
            from_2d_count >= 5,
            "expected at least 5 .rhai sources from embedded DEMO_2d.save, got {from_2d_count}"
        );

        for (profile, path, source) in sources {
            let mut engine = Engine::new();
            register_native_api(&mut engine, &ScriptApiContext::new(profile));
            let wrapped = wrap_user_source(profile, &source);
            engine
                .compile(&wrapped)
                .unwrap_or_else(|e| panic!("compile {}: {e}", path.display()));
        }
    }

    #[test]
    fn play_animation_options_expose_loop_restart_and_blend() {
        use crate::scripting::ScriptCmd;
        let source = r#"fn update(entity, dt) {
    engine.play_animation(entity.id, "Run");
    engine.play_animation_loop(entity.id, "Idle", false);
    engine.play_animation_ex(entity.id, "Jump", false, true);
    engine.play_animation_blend(entity.id, "Walk", true, true, 0.2);
}"#;
        let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        se.attach_script(1, "test_entity", source).expect("attach");
        let cmds = se.tick(0.016, &HashMap::new(), None);
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::PlayAnimation { id: 1, name } if name == "Run"
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::PlayAnimationWithOptions {
                id: 1,
                name,
                loop_: false,
                restart: false,
                blend_s,
            } if name == "Idle" && *blend_s == 0.0
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::PlayAnimationWithOptions {
                id: 1,
                name,
                loop_: false,
                restart: true,
                ..
            } if name == "Jump"
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::PlayAnimationWithOptions {
                id: 1,
                name,
                loop_: true,
                restart: true,
                blend_s,
            } if name == "Walk" && (*blend_s - 0.2).abs() < 1e-5
        )));
    }

    #[test]
    fn script_limits_terminate_infinite_loop_and_unbounded_allocation() {
        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        assert_eq!(engine.engine.max_operations(), SCRIPT_MAX_OPERATIONS);
        assert_eq!(engine.engine.max_string_size(), SCRIPT_MAX_STRING_BYTES);
        assert_eq!(engine.engine.max_array_size(), SCRIPT_MAX_ARRAY_LEN);
        assert_eq!(engine.engine.max_map_size(), SCRIPT_MAX_MAP_ENTRIES);
        assert_eq!(engine.engine.max_call_levels(), SCRIPT_MAX_CALL_LEVELS);

        let loop_error = engine
            .eval_console_snippet("while true {}")
            .expect_err("infinite loop must be terminated");
        assert!(loop_error.contains("Too many operations"), "{loop_error}");

        let string_error = engine
            .eval_console_snippet(r#"let s = "x"; while true { s = s + s; }"#)
            .expect_err("unbounded string growth must be rejected");
        assert!(
            string_error.contains("too large") || string_error.contains("Too many operations"),
            "{string_error}"
        );

        let array_error = engine
            .eval_console_snippet("let a = []; while true { a.push(a.len()); }")
            .expect_err("unbounded array growth must be rejected");
        assert!(
            array_error.contains("too large") || array_error.contains("Too many operations"),
            "{array_error}"
        );
    }
}
