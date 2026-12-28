use rhai::Scope;

use super::super::api::{wrap_scene_source, wrap_ui_source};
use super::super::script_cmd::ScriptCmd;
use super::control::is_missing_callback;
use super::{ScriptEngine, ScriptResult};

impl ScriptEngine {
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
        self.run_ui_method("on_ui_start", &[])
    }

    pub fn run_ui_click(&mut self, id: u32) -> Vec<ScriptCmd> {
        let id = rhai::Dynamic::from_int(i64::from(id));
        self.run_ui_method("on_ui_click", &[("id", id)])
    }

    /// `fn on_ui_drop(from_id, to_id)`: a slot dragged onto another.
    pub fn run_ui_drop(&mut self, from_id: u32, to_id: u32) -> Vec<ScriptCmd> {
        self.run_ui_method(
            "on_ui_drop",
            &[
                ("from_id", rhai::Dynamic::from_int(i64::from(from_id))),
                ("to_id", rhai::Dynamic::from_int(i64::from(to_id))),
            ],
        )
    }

    /// `fn on_ui_key(key, hovered_id)`: a key pressed over a button.
    pub fn run_ui_key(&mut self, key: &str, hovered_id: u32) -> Vec<ScriptCmd> {
        self.run_ui_method(
            "on_ui_key",
            &[
                ("key", rhai::Dynamic::from(key.to_string())),
                ("hovered_id", rhai::Dynamic::from_int(i64::from(hovered_id))),
            ],
        )
    }

    pub fn run_ui_close(&mut self) -> Vec<ScriptCmd> {
        self.run_ui_method("on_ui_close", &[])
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
        id: u32,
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
            "on_life_change!(id, value, max_value);",
            |src| wrap_ui_source(profile, src),
        ) {
            Ok(ast) => {
                let mut scope = Scope::new();
                scope.push("id", i64::from(id));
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

    fn run_ui_method(&mut self, method: &str, args: &[(&str, rhai::Dynamic)]) -> Vec<ScriptCmd> {
        let Some(source) = self.ui_script_source.clone() else {
            return vec![];
        };
        let screen_id = self.ui_script_screen_id.clone().unwrap_or_default();
        if !Self::source_defines_fn(&source, method) {
            return vec![];
        }

        let names: Vec<&str> = args.iter().map(|(name, _)| *name).collect();
        let invoke_suffix = format!("{method}!({});", names.join(", "));
        let cache_key = format!("ui::{screen_id}::{method}::invoke");
        let profile = self.profile;
        match self.invoke_script_ast(&cache_key, &source, &invoke_suffix, |src| {
            wrap_ui_source(profile, src)
        }) {
            Ok(ast) => {
                let mut scope = Scope::new();
                for (name, value) in args {
                    scope.push_dynamic(name.to_string(), value.clone());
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

    /// `fn on_footstep(event)` of the scene script: a detected footstep with
    /// entity, foot, position, material, speed and intensity.
    pub fn run_scene_footstep_event(
        &mut self,
        event: &crate::footsteps::FootstepEvent,
    ) -> Vec<ScriptCmd> {
        if self.scene_ast.is_none() {
            return vec![];
        }
        let user_source = self.scene_user_source.clone().unwrap_or_default();
        if !Self::source_defines_fn(&user_source, "on_footstep") {
            return vec![];
        }
        let profile = self.profile;
        let cache_key = "scene::on_footstep::invoke";
        match self.invoke_script_ast(cache_key, &user_source, "on_footstep!(event);", |src| {
            wrap_scene_source(profile, src)
        }) {
            Ok(ast) => {
                let mut scope = Scope::new();
                scope.push("event", event.rhai_map());
                if let Err(e) = self.engine.run_ast_with_scope(&mut scope, &ast) {
                    log::warn!("[scripting] on_footstep: {e}");
                }
            }
            Err(e) => log::warn!("[scripting] compile on_footstep: {e}"),
        }
        self.api_ctx.drain_cmds()
    }

    fn run_scene_method(
        &mut self,
        user_source: &str,
        base_ast: &rhai::AST,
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
            if let Err(e) = result
                && !is_missing_callback(&e, method)
            {
                log::warn!("[scripting] {method}: {e}");
            }
        }
    }
}
