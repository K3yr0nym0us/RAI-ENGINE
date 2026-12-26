use std::collections::HashMap;

use rhai::{AST, Engine};

use super::api::{ScriptApiContext, ScriptEngineProfile};

mod console;
mod control;
mod lifecycle;
mod scene_ui;

pub type ScriptResult<T> = Result<T, String>;

/// Límites de recursos por invocación de script Rhai. Protegen contra bucles
/// infinitos y asignaciones sin cota, con margen de sobra para scripts de
/// gameplay/UI normales.
const SCRIPT_MAX_OPERATIONS: u64 = 250_000;
const SCRIPT_MAX_STRING_BYTES: usize = 1024 * 1024;
const SCRIPT_MAX_ARRAY_LEN: usize = 100_000;
const SCRIPT_MAX_MAP_ENTRIES: usize = 10_000;
const SCRIPT_MAX_CALL_LEVELS: usize = 64;

pub(super) struct AttachedScript {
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
    /// Scripts of entities despawned during play, kept for the stop.
    suspended: HashMap<u32, Vec<AttachedScript>>,
    /// Compiled invocations by cache key, with the source each one came from.
    control_script_cache: HashMap<String, (String, AST)>,
    scene_ast: Option<AST>,
    scene_user_source: Option<String>,
    scene_id: u32,
    scene_started: bool,
    /// Script controlador de la pantalla de menú abierta.
    ui_script_source: Option<String>,
    ui_script_screen_id: Option<String>,
}

#[cfg(test)]
mod tests;
