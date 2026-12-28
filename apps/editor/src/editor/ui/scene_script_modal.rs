//! Contenido de la ventana nativa del script Rhai de escena.
//!
//! Usa `egui_code_editor` con resaltado de sintaxis y números de línea. El código
//! se lee del último `project_state` recibido; al guardar el editor lo persiste
//! en `scene_scripts` y envía `load_scene_visual_script` al motor directamente.

use egui_code_editor::{CodeEditor, ColorTheme, Syntax};
use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::script_editors::{self, ScriptKind};
use crate::editor::theme;

use super::widgets;

/// Tema del editor alineado con la paleta del editor nativo.
pub(crate) const RAI_THEME: ColorTheme = ColorTheme {
    name: "RAI",
    dark: true,
    bg: "1f2237",
    cursor: "38bdf8",
    selection: "2c3152",
    comments: "6c757d",
    functions: "4ade80",
    keywords: "38bdf8",
    literals: "facc15",
    numerics: "c792ea",
    punctuation: "c5c9e8",
    strs: "4ade80",
    types: "0dcaf0",
    special: "ffc107",
};

/// Palabras clave de Rhai, las mismas que el tokenizer Monaco del renderer.
pub(crate) fn rhai_syntax() -> Syntax {
    Syntax::new("rhai")
        .with_comment("//")
        .with_comment_multiline(["/*", "*/"])
        .with_keywords([
            "fn", "let", "const", "if", "else", "switch", "case", "default", "loop", "while", "do",
            "for", "in", "break", "continue", "return", "throw", "try", "catch", "true", "false",
            "pub", "private", "use", "import", "as", "go_to", "print", "debug", "eval", "is",
            "match",
        ])
        .with_special([
            "engine",
            "on_scene_start",
            "on_scene_tick",
            "log",
            "entity",
            "scene",
            "vector",
            "rand",
            "sin",
            "cos",
            "time",
        ])
}

/// Script inicial con comentarios y callbacks, espejo de `getDefaultSceneScript`.
pub(crate) fn default_script(locale: Locale, is_3d: bool) -> &'static str {
    if is_3d {
        return match locale.as_str() {
            "es" => {
                "// Script Rhai de escena (Level Blueprint)\n\
// Callbacks disponibles:\n\
//   on_scene_start()  -> al iniciar play en esta escena\n\
//   on_scene_tick(dt) -> cada frame mientras la escena está en play\n\
//\n\
// Ejemplo de menú de configuración (User Interface > UI Menu > Settings).\n\
// La pantalla y sus filas son editables en el editor nativo de UI.\n\
//\n\
// Nota: en Rhai las funciones no capturan el mapa `engine`; llama a la API\n\
// dentro de los callbacks. Para cambiar ajustes con TAB, copia estas\n\
// llamadas al on_press de un script de control con TAB mapeado en Controls.\n\
// ─────────────────────────────────────────────────────────────────────────────\n\
\n\
fn on_scene_start() {\n\
    let preset = \"balanced\";\n\
    if preset == \"low\" {\n\
        engine.set_vsync(true);\n\
        engine.set_shadow_tier(\"low\");\n\
        engine.set_reflection_mode(\"off\");\n\
        engine.set_graphics_texture_tier(\"low\");\n\
        engine.set_taa(false);\n\
    } else if preset == \"balanced\" {\n\
        engine.set_vsync(true);\n\
        engine.set_shadow_tier(\"medium\");\n\
        engine.set_reflection_mode(\"ssr\");\n\
        engine.set_reflection_tier(\"medium\");\n\
        engine.set_graphics_texture_tier(\"medium\");\n\
        engine.set_taa(true);\n\
    } else if preset == \"high\" {\n\
        engine.set_vsync(true);\n\
        engine.set_shadow_tier(\"high\");\n\
        engine.set_reflection_mode(\"ssr\");\n\
        engine.set_reflection_tier(\"high\");\n\
        engine.set_graphics_texture_tier(\"high\");\n\
        engine.set_taa(true);\n\
    }\n\
    engine.log(\"Preset de calidad: \" + preset);\n\
}\n\
\n\
fn on_scene_tick(dt) {\n\
}\n\
\n\
// Pasos sobre el terreno: el motor llama a on_footstep con la entidad, el\n\
// pie, la posición del pie, el material bajo la bota, la velocidad y la\n\
// intensidad (correr y agacharse la modulan). Este script elige una\n\
// variación del material y la reproduce en el pie; el volumen maestro, el de\n\
// cada material, la variación de tono y la distancia máxima se ajustan en\n\
// Recursos > Sonidos > Footsteps o con engine.set_footstep_setting.\n\
fn on_footstep(event) {\n\
    let sounds = #{\n\
        \"grass\": [\"footstep_grass_1\", \"footstep_grass_2\", \"footstep_grass_3\", \"footstep_grass_4\", \"footstep_grass_5\"],\n\
        \"forest\": [\"footstep_forest_1\", \"footstep_forest_2\"],\n\
        \"dirt\": [\"footstep_dirt_1\", \"footstep_dirt_2\", \"footstep_dirt_3\"],\n\
        \"mud\": [\"footstep_mud_1\", \"footstep_mud_2\", \"footstep_mud_3\", \"footstep_mud_4\"],\n\
        \"clay\": [\"footstep_clay_1\", \"footstep_clay_2\", \"footstep_clay_3\"],\n\
        \"sand\": [\"footstep_sand_1\", \"footstep_sand_2\", \"footstep_sand_3\", \"footstep_sand_4\"],\n\
        \"rock\": [\"footstep_rock_1\", \"footstep_rock_2\", \"footstep_rock_3\", \"footstep_rock_4\"],\n\
        \"snow\": [\"footstep_snow_1\", \"footstep_snow_2\", \"footstep_snow_3\", \"footstep_snow_4\", \"footstep_snow_5\"],\n\
        \"water\": [\"footstep_water_1\", \"footstep_water_2\", \"footstep_water_3\"],\n\
        \"default\": [\"footstep_default_1\", \"footstep_default_2\", \"footstep_default_3\", \"footstep_default_4\", \"footstep_default_5\"],\n\
    };\n\
    let list = sounds[event.material];\n\
    let side = if event.foot == \"right\" { 1 } else { 0 };\n\
    let index = (event.entity + side) % list.len();\n\
    engine.play_footstep(event.material, list[index], event.x, event.y, event.z, event.intensity);\n\
}\n"
            }
            _ => {
                "// Scene Rhai script (Level Blueprint)\n\
// Available callbacks:\n\
//   on_scene_start()  -> when play starts in this scene\n\
//   on_scene_tick(dt) -> each frame while the scene is in play\n\
//\n\
// Settings menu example (User Interface > UI Menu > Settings).\n\
// The menu screen and its rows are editable in the native UI editor.\n\
//\n\
// Note: Rhai functions do not capture the `engine` map; call the API inside\n\
// the callbacks. To change settings with TAB, copy these calls into the\n\
// on_press of a control script with TAB mapped in Controls.\n\
// ─────────────────────────────────────────────────────────────────────────────\n\
\n\
fn on_scene_start() {\n\
    let preset = \"balanced\";\n\
    if preset == \"low\" {\n\
        engine.set_vsync(true);\n\
        engine.set_shadow_tier(\"low\");\n\
        engine.set_reflection_mode(\"off\");\n\
        engine.set_graphics_texture_tier(\"low\");\n\
        engine.set_taa(false);\n\
    } else if preset == \"balanced\" {\n\
        engine.set_vsync(true);\n\
        engine.set_shadow_tier(\"medium\");\n\
        engine.set_reflection_mode(\"ssr\");\n\
        engine.set_reflection_tier(\"medium\");\n\
        engine.set_graphics_texture_tier(\"medium\");\n\
        engine.set_taa(true);\n\
    } else if preset == \"high\" {\n\
        engine.set_vsync(true);\n\
        engine.set_shadow_tier(\"high\");\n\
        engine.set_reflection_mode(\"ssr\");\n\
        engine.set_reflection_tier(\"high\");\n\
        engine.set_graphics_texture_tier(\"high\");\n\
        engine.set_taa(true);\n\
    }\n\
    engine.log(\"Quality preset: \" + preset);\n\
}\n\
\n\
fn on_scene_tick(dt) {\n\
}\n\
\n\
// Terrain footsteps: the engine calls on_footstep with the entity, the foot,\n\
// the foot position, the material under it, the speed and the intensity\n\
// (running and crouching modulate it). This script chooses a variation of\n\
// the material and plays it at the foot; master and per-material volume, pitch\n\
// spread and max hearing distance are adjusted in Resources > Sounds >\n\
// Footsteps or with engine.set_footstep_setting.\n\
fn on_footstep(event) {\n\
    let sounds = #{\n\
        \"grass\": [\"footstep_grass_1\", \"footstep_grass_2\", \"footstep_grass_3\", \"footstep_grass_4\", \"footstep_grass_5\"],\n\
        \"forest\": [\"footstep_forest_1\", \"footstep_forest_2\"],\n\
        \"dirt\": [\"footstep_dirt_1\", \"footstep_dirt_2\", \"footstep_dirt_3\"],\n\
        \"mud\": [\"footstep_mud_1\", \"footstep_mud_2\", \"footstep_mud_3\", \"footstep_mud_4\"],\n\
        \"clay\": [\"footstep_clay_1\", \"footstep_clay_2\", \"footstep_clay_3\"],\n\
        \"sand\": [\"footstep_sand_1\", \"footstep_sand_2\", \"footstep_sand_3\", \"footstep_sand_4\"],\n\
        \"rock\": [\"footstep_rock_1\", \"footstep_rock_2\", \"footstep_rock_3\", \"footstep_rock_4\"],\n\
        \"snow\": [\"footstep_snow_1\", \"footstep_snow_2\", \"footstep_snow_3\", \"footstep_snow_4\", \"footstep_snow_5\"],\n\
        \"water\": [\"footstep_water_1\", \"footstep_water_2\", \"footstep_water_3\"],\n\
        \"default\": [\"footstep_default_1\", \"footstep_default_2\", \"footstep_default_3\", \"footstep_default_4\", \"footstep_default_5\"],\n\
    };\n\
    let list = sounds[event.material];\n\
    let side = if event.foot == \"right\" { 1 } else { 0 };\n\
    let index = (event.entity + side) % list.len();\n\
    engine.play_footstep(event.material, list[index], event.x, event.y, event.z, event.intensity);\n\
}\n"
            }
        };
    }
    match locale.as_str() {
        "es" => {
            "// Script Rhai de escena (Level Blueprint)\n\
// Callbacks disponibles:\n\
//   on_scene_start()  → al iniciar play en esta escena\n\
//   on_scene_tick(dt) → cada frame mientras la escena está en play\n\
//\n\
// API: engine.log(msg)\n\
// ─────────────────────────────────────────────────────────────────────────────\n\
\n\
fn on_scene_start() {\n\
    engine.log(\"Escena iniciada\");\n\
}\n\
\n\
fn on_scene_tick(dt) {\n\
}\n"
        }
        _ => {
            "// Scene Rhai script (Level Blueprint)\n\
// Available callbacks:\n\
//   on_scene_start()  → when play starts in this scene\n\
//   on_scene_tick(dt) → each frame while the scene is in play\n\
//\n\
// API: engine.log(msg)\n\
// ─────────────────────────────────────────────────────────────────────────────\n\
\n\
fn on_scene_start() {\n\
    engine.log(\"Scene started\");\n\
}\n\
\n\
fn on_scene_tick(dt) {\n\
}\n"
        }
    }
}

/// Dibuja el editor en la ventana modal externa.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let Some(scene_id) = app.left_sidebar.scene_script_open else {
        return;
    };

    let locale = app.cli.locale;
    let is_3d = app.cli.context.is_3d();

    // El estado de proyecto puede llegar después de abrir la ventana. Si la
    // escena no tiene script, se usa la plantilla con comentarios por
    // defecto.
    if app.left_sidebar.scene_script_source.is_none() {
        // `scene_scripts` holds what was saved since the project was loaded.
        let stored = app
            .scene_scripts
            .get(&scene_id)
            .map(String::as_str)
            .or_else(|| {
                app.project_state
                    .scenes
                    .iter()
                    .find(|scene| {
                        scene.get("id").and_then(serde_json::Value::as_u64) == Some(scene_id)
                    })
                    .and_then(|scene| scene.get("sceneScriptRhai"))
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or_default();
        let source = if stored.trim().is_empty() {
            default_script(locale, is_3d).to_string()
        } else {
            stored.to_string()
        };
        app.left_sidebar.scene_script_source = Some(source);
    }

    script_editors::observe(app, ScriptKind::Scene);
    let error = script_editors::error(app, ScriptKind::Scene);
    let mut source = app
        .left_sidebar
        .scene_script_source
        .clone()
        .unwrap_or_default();
    let mut save = script_editors::save_shortcut(ui);
    let syntax = rhai_syntax();

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            // El original no tiene cabecera dentro del cuerpo: el titulo va en
            // la barra de la ventana. El editor ocupa todo el espacio menos el
            // boton, con scroll interno en vez de crecer.
            let editor_width = ui.available_width();
            let editor_height =
                (ui.available_height() - if error.is_some() { 80.0 } else { 46.0 }).max(240.0);
            egui::ScrollArea::vertical()
                .id_salt("scene_script_scroll")
                .max_height(editor_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    CodeEditor::default()
                        .id_source("scene_script_editor")
                        .with_rows(20)
                        .with_fontsize(13.0)
                        .with_theme(RAI_THEME)
                        .with_numlines(true)
                        .vscroll(false)
                        .desired_width(editor_width)
                        .show(ui, &mut source, &syntax);
                });

            ui.add_space(8.0);
            if widgets::modal_button(
                ui,
                icons::FLOPPY_DISK,
                tr(locale, "Save script"),
                widgets::ModalButtonStyle::Primary,
                120.0,
                true,
            ) {
                save = true;
            }
            script_editors::error_label(ui, error.as_deref());
        });

    app.left_sidebar.scene_script_source = Some(source);
    if save {
        script_editors::save(app, ScriptKind::Scene);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rai_engine_core::built_in_sounds::{BuiltInAudio, BuiltInSound};
    use rai_engine_core::scripting::{ScriptEngineProfile, check_script_syntax};

    #[test]
    fn default_3d_scene_script_compiles_and_lists_every_footstep_sound() {
        for locale in Locale::all() {
            let source = default_script(locale, true);
            assert_eq!(
                check_script_syntax(ScriptEngineProfile::Engine3d, source, true),
                None,
                "{}",
                locale.as_str()
            );
            assert!(
                source.contains("fn on_footstep(event)"),
                "{}",
                locale.as_str()
            );
            for sound in BuiltInSound::ALL {
                if matches!(sound.audio(), BuiltInAudio::Ogg(_))
                    && sound.footstep_material().is_some()
                {
                    assert!(
                        source.contains(&format!("\"{}\"", sound.id())),
                        "{} misses {}",
                        locale.as_str(),
                        sound.id()
                    );
                }
            }
        }
    }
}
