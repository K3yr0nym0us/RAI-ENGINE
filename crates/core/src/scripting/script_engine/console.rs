use rhai::Dynamic;

use super::super::api::wrap_ui_source;
use super::super::script_cmd::ScriptCmd;
use super::{ScriptEngine, ScriptResult};

impl ScriptEngine {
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
