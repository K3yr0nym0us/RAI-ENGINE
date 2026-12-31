//! Worldgen plugin commands.

use serde::Deserialize;

pub(super) const COMMANDS: &[&str] = &[
    "world_gen_set_library_path",
    "world_gen_set_config",
    "world_gen_start",
    "world_gen_stop",
    "world_gen_reset",
    "world_gen_unload",
    "world_gen_scatter",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum WorldGenCommand {
    /// Plugin worldgen: ruta de `rai_worldgen_plugin.dll` instalado por el editor.
    WorldGenSetLibraryPath { path: String },
    /// Plugin worldgen: configuración del mundo (JSON camelCase de `WorldGenConfig`).
    WorldGenSetConfig { config_json: String },
    /// Plugin worldgen: planifica y encola la generación de todos los chunks activos.
    /// `replace_world` quita el suelo checker y el contenido demo al terminar, no al empezar.
    WorldGenStart {
        #[serde(default)]
        replace_world: bool,
    },
    /// Plugin worldgen: cancela la cola de chunks pendientes.
    WorldGenStop,
    /// Plugin worldgen: elimina los chunks en escena y libera el handle de la DLL.
    WorldGenReset,
    /// Plugin worldgen: suelta escena, handle y DLL (desactivar / desinstalar).
    WorldGenUnload,
    /// Plugin worldgen: distribuye un blueprint según reglas (JSON camelCase de
    /// `ScatterRules` con `blueprintId`).
    WorldGenScatter { rules_json: String },
}
