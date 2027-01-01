//! UI del editor egui.

mod accordion;
/// Cuerpo de la ventana nativa de envío de animación a otro personaje.
pub(crate) mod animation_send_modal;
pub(crate) mod assistant_chat;
/// Properties editor of an engine-registered blueprint in its native window.
pub(crate) mod blueprint_properties_modal;
/// Editor de los scripts de un blueprint en su ventana nativa.
pub(crate) mod blueprint_scripts_modal;
mod bottom_bar;
/// Cuerpo de la ventana nativa del selector de plataforma del build de juego.
pub(crate) mod build_game_modal;
/// Catálogo de widgets del editor. Cualquier vista nueva importa de aquí.
pub(crate) mod components;
/// Cuerpo de la ventana nativa de configuración de controles.
pub(crate) mod control_bindings_modal;
/// Cuerpo de la ventana nativa de confirmación para convertir una entidad en
/// blueprint.
pub(crate) mod convert_blueprint_modal;
/// Cuerpo de la ventana nativa de creación de entidad (tarjetas por categoría).
pub(crate) mod create_entity_modal;
/// Cuerpo de la ventana nativa de creación de escena.
pub(crate) mod create_scene_modal;
/// Cuerpo de la ventana nativa de creación de pantalla UI.
pub(crate) mod create_ui_screen_modal;
/// Geometry cut tool settings window body.
pub(crate) mod cut_modal;
/// Cuerpo de la ventana nativa de confirmación de borrado de escena.
pub(crate) mod delete_scene_modal;
/// Cuerpo de la ventana nativa de confirmación de borrado de pantalla UI.
pub(crate) mod delete_ui_screen_modal;
/// Confirmation and form dialogs, each in its own native window.
pub(crate) mod dialogs;
/// Entity deletion rules shared by the properties window and the viewport menu.
pub(crate) mod entity_delete;
/// Cuerpo de la ventana nativa de propiedades de entidad.
pub(crate) mod entity_properties_modal;
/// Cuerpo de la ventana nativa de confirmación de salida del editor.
pub(crate) mod exit_confirm_modal;
/// Detalle ligero de una fuente del proyecto y su uso en el HUD.
pub(crate) mod font_details_modal;
mod frame;
pub(crate) mod git_remote_modal;
pub(crate) mod git_text;
/// Cuerpo de la ventana nativa del editor de HUD.
pub(crate) mod hud_editor_modal;
pub(crate) mod interaction_tooltip_modal;
pub(crate) mod library_thumbnail;
pub(crate) mod load_from_scene_modal;
/// Overlay de métricas sobre el viewport del motor.
pub(crate) mod metrics_overlay;
/// Cuerpo de la ventana nativa de la biblioteca de modelos.
pub(crate) mod model_library_modal;
pub(crate) mod model_split_modal;
mod number_draft;
/// Modal flotante del editor de emisores de partículas (F5), dentro del viewport.
pub(crate) mod particles_config_modal;
pub(crate) mod piece_timeline_panel;
pub(crate) mod plugin_ui_modal;
/// Cuerpo de la ventana nativa del catálogo de plugins.
pub(crate) mod plugins_modal;
pub(crate) mod project_name_modal;
/// Cuerpo de la ventana nativa del selector de blueprints.
pub(crate) mod quick_build_modal;
/// Cuerpo de la ventana nativa de confirmación para borrar un recurso.
pub(crate) mod remove_asset_modal;
pub(crate) mod remove_tooltip_script_modal;
/// Cuerpo de la ventana nativa de renombrado de menú UI.
pub(crate) mod rename_ui_screen_modal;
/// Cuerpo de la ventana nativa del script Rhai de escena.
pub(crate) mod scene_script_modal;
pub(crate) mod sculpt_modal;
pub(crate) mod shape_tool_modal;
pub(crate) mod sidebar_left;
pub(crate) mod sidebar_right;
/// Cuerpo de la ventana nativa de configuración de sockets.
pub(crate) mod socket_config_modal;
/// Toasts de progreso de tareas en segundo plano sobre la sidebar derecha.
pub(crate) mod task_toasts;
pub(crate) mod terraform_modal;
pub(crate) mod texture_library_modal;
pub(crate) mod texture_upscale_modal;
pub(crate) mod tooltip_script_editor_modal;
mod top_bar;
pub(crate) mod ui_screen_script_modal;
/// Right-click menu of the 3D viewport.
pub(crate) mod viewport_menu;
/// Cuerpo de la ventana nativa del editor visual de lógica (nodos).
pub(crate) mod visual_script_modal;
mod widgets;
/// Cuerpo de la ventana nativa del generador de mundo.
pub(crate) mod worldgen_modal;

use crate::editor::app::EditorApp;

/// Trunca un nombre de recurso a 14 caracteres, añadiendo `…` si se recorta.
pub(crate) fn truncated_name(name: &str) -> String {
    const MAX_CHARS: usize = 14;
    if name.chars().count() > MAX_CHARS {
        format!("{}…", name.chars().take(MAX_CHARS - 1).collect::<String>())
    } else {
        name.to_string()
    }
}

pub fn show(ui: &mut egui::Ui, app: &mut EditorApp) {
    frame::show(ui, app);
    // Flotante sobre todos los paneles: el chat sigue disponible sobre la
    // escena y las sidebars.
    let ctx = ui.ctx().clone();
    if !crate::editor::diagnostics::assistant_ui_disabled() {
        let _assistant = crate::editor::host::frame_timing::span(
            crate::editor::host::frame_timing::Stage::UiAssistant,
        );
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assistant_chat::show(&ctx, app);
        }));
        if outcome.is_err() {
            crate::editor::diagnostics::disable_assistant_ui();
            crate::editor::diagnostics::breadcrumb(
                "assistant",
                "UI panic caught; assistant disabled for this session",
            );
            app.assistant.open = false;
            app.push_log(
                "[RAI-AGENT] internal UI error caught; assistant disabled for this session (see crash log)"
                    .to_string(),
                true,
            );
        }
    }
    {
        let _overlays = crate::editor::host::frame_timing::span(
            crate::editor::host::frame_timing::Stage::UiOverlays,
        );
        task_toasts::show(&ctx, app);
        viewport_menu::show(&ctx, app);
    }
}
