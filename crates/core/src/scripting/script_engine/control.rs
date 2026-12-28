use std::collections::HashMap;

use rhai::{AST, Dynamic, EvalAltResult, INT, Map, Scope};

use super::super::api::{ScriptEngineProfile, wrap_user_source};
use super::super::control::ControlScriptDispatch;
use super::super::entity_snapshot::EntitySnapshot;
use super::super::interaction::ProjectileImpact;
use super::super::script_cmd::ScriptCmd;
use super::{ScriptEngine, ScriptResult};

impl ScriptEngine {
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
                    let cache_key = format!("{target_id}::{path}::on_interact::invoke");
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
                    ) && !is_missing_callback(&e, "on_interact")
                    {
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
    ) -> Vec<ScriptCmd> {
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

    pub(super) fn source_defines_fn(source: &str, method: &str) -> bool {
        source.contains(&format!("fn {method}(")) || source.contains(&format!("fn {method} ("))
    }

    pub(super) fn invoke_script_ast<F>(
        &mut self,
        cache_key: &str,
        user_source: &str,
        invoke_suffix: &str,
        wrap: F,
    ) -> ScriptResult<AST>
    where
        F: Fn(&str) -> String,
    {
        if let Some((cached_source, ast)) = self.control_script_cache.get(cache_key)
            && cached_source == user_source
        {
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
        self.control_script_cache.insert(
            cache_key.to_string(),
            (user_source.to_string(), ast.clone()),
        );
        Ok(ast)
    }

    pub(super) fn control_ast(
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
        let cache_path = format!("{entity_id}::{path}");
        let ast = self.control_ast(&cache_path, source, method, has_callback)?;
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
                    let cache_key = format!("{trigger_id}::{path}::on_trigger_enter::invoke");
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
                    ) && !is_missing_callback(&e, "on_trigger_enter")
                    {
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

    /// Runs `on_projectile_hit(projectile, target)` on the entity that was hit
    /// and on the projectile template. `projectile` is a map with `id`,
    /// `template_id`, `shooter_id`, `x`, `y`, `z` and `bounced`; `target` is
    /// `()` when the hit has no entity.
    pub fn run_projectile_hit_hook(
        &mut self,
        hit: &ProjectileImpact,
        target_snapshot: Option<&EntitySnapshot>,
    ) -> Vec<ScriptCmd> {
        const METHOD: &str = "on_projectile_hit";
        let projectile = Dynamic::from_map(hit.to_map());
        let target = hit
            .target_id
            .map_or(Dynamic::UNIT, |id| entity_to_dynamic(id, target_snapshot));
        let template = (hit.target_id != Some(hit.template_id)).then_some(hit.template_id);

        for owner in hit.target_id.into_iter().chain(template) {
            let Some(scripts) = self.scripts.get(&owner) else {
                continue;
            };
            let scripts: Vec<_> = scripts
                .iter()
                .filter(|s| Self::source_defines_fn(&s.user_source, METHOD))
                .map(|s| (s.path.clone(), s.user_source.clone()))
                .collect();
            for (path, user_source) in scripts {
                let cache_key = format!("{owner}::{path}::{METHOD}::invoke");
                let profile = self.profile;
                match self.invoke_script_ast(
                    &cache_key,
                    &user_source,
                    "on_projectile_hit!(projectile, target);",
                    move |s| wrap_user_source(profile, s),
                ) {
                    Ok(ast) => {
                        let mut scope = Scope::new();
                        scope.push("projectile", projectile.clone());
                        scope.push("target", target.clone());
                        if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                            log::warn!("[scripting] {METHOD} '{path}': {e}");
                        }
                    }
                    Err(e) => log::warn!("[scripting] {METHOD} compile '{path}': {e}"),
                }
            }
        }

        self.api_ctx.drain_cmds()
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
                    let cache_key = format!("{entity_id}::{path}::update::invoke");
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
                    ) && !is_missing_callback(&e, "update")
                    {
                        log::warn!("[scripting] update '{path}': {e}");
                    }
                }
            }
        }

        self.api_ctx.drain_cmds()
    }

    pub(super) fn run_entity_method(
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
            let cache_key = format!("{entity_id}::{path}::{method}::invoke");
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
                && !is_missing_callback(&e, method)
            {
                log::warn!("[scripting] {method}: {e}");
            }
        }
    }
}

/// Whether `error` only says the script does not define the callback `method`.
pub(super) fn is_missing_callback(error: &EvalAltResult, method: &str) -> bool {
    matches!(
        error,
        EvalAltResult::ErrorFunctionNotFound(signature, _)
            if signature == method || signature.starts_with(&format!("{method} ("))
    )
}

pub(super) fn entity_to_dynamic(entity_id: u32, snap: Option<&EntitySnapshot>) -> Dynamic {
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
