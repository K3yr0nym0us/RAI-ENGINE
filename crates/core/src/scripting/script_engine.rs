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

/// Compiles a script without running it. Returns the line (1-based, in the
/// user's text) and the description of the first syntax error.
pub fn check_script_syntax(
    profile: ScriptEngineProfile,
    source: &str,
    scene: bool,
) -> Option<(usize, String)> {
    use super::api::{wrap_scene_source, wrap_user_source};
    let wrapped = if scene {
        wrap_scene_source(profile, source)
    } else {
        wrap_user_source(profile, source)
    };
    // The wrapper puts the engine preamble in front of the user's text.
    let preamble_lines = wrapped[..wrapped.len() - source.len()]
        .matches('\n')
        .count();
    let mut engine = rhai::Engine::new();
    engine.set_max_expr_depths(64, 64);
    let error = engine.compile(&wrapped).err()?;
    let line = error.1.line().unwrap_or(0);
    Some((
        line.saturating_sub(preamble_lines).max(1),
        error.0.to_string(),
    ))
}

#[cfg(test)]
mod syntax_tests {
    use super::*;

    #[test]
    fn reports_the_line_in_the_user_text() {
        for profile in [ScriptEngineProfile::Engine2d, ScriptEngineProfile::Engine3d] {
            for scene in [false, true] {
                let ok = "fn on_keep(entity) {\n}\n";
                assert_eq!(check_script_syntax(profile, ok, scene), None);
                let broken = "let a = 1;\nlet b = ;\n";
                let (line, _) = check_script_syntax(profile, broken, scene).unwrap();
                assert_eq!(line, 2);
            }
        }
    }
}
