//! UI del editor egui.

mod accordion;
/// Cuerpo de la ventana nativa de envío de animación a otro personaje.
pub(crate) mod animation_send_modal;
pub(crate) mod assistant_chat;
mod bottom_bar;
/// Cuerpo de la ventana nativa del selector de plataforma del build de juego.
pub(crate) mod build_game_modal;
mod clear_scene_modal;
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
/// Cuerpo de la ventana nativa de confirmación de borrado de escena.
pub(crate) mod delete_scene_modal;
/// Cuerpo de la ventana nativa de confirmación de borrado de pantalla UI.
pub(crate) mod delete_ui_screen_modal;
/// Entity deletion rules shared by the properties window and the viewport menu.
pub(crate) mod entity_delete;
/// Cuerpo de la ventana nativa de propiedades de entidad.
pub(crate) mod entity_properties_modal;
/// Cuerpo de la ventana nativa de confirmación de salida del editor.
pub(crate) mod exit_confirm_modal;
/// Detalle ligero de una fuente del proyecto y su uso en el HUD.
mod font_details_modal;
mod frame;
mod globalize_model_modal;
/// Cuerpo de la ventana nativa del editor de HUD.
pub(crate) mod hud_editor_modal;
pub(crate) mod interaction_tooltip_modal;
mod load_from_scene_modal;
/// Overlay de métricas sobre el viewport del motor.
pub(crate) mod metrics_overlay;
/// Cuerpo de la ventana nativa de la biblioteca de modelos.
pub(crate) mod model_library_modal;
pub(crate) mod model_split_modal;
mod number_draft;
/// Modal flotante del editor de emisores de partículas (F5), dentro del viewport.
mod particles_config_modal;
pub(crate) mod plugin_ui_modal;
/// Cuerpo de la ventana nativa del catálogo de plugins.
pub(crate) mod plugins_modal;
/// Cuerpo de la ventana nativa del selector de blueprints.
pub(crate) mod quick_build_modal;
/// Cuerpo de la ventana nativa de confirmación para borrar un recurso.
pub(crate) mod remove_asset_modal;
pub(crate) mod remove_tooltip_script_modal;
/// Cuerpo de la ventana nativa de renombrado de menú UI.
pub(crate) mod rename_ui_screen_modal;
/// Cuerpo de la ventana nativa del script Rhai de escena.
pub(crate) mod scene_script_modal;
/// Modal de cambio de escena bloqueado por cambios sin guardar.
mod scene_switch_blocked_modal;
pub(crate) mod shape_tool_modal;
pub(crate) mod sidebar_left;
pub(crate) mod sidebar_right;
/// Cuerpo de la ventana nativa de configuración de sockets.
pub(crate) mod socket_config_modal;
mod switch_scene_modal;
pub(crate) mod terraform_modal;
pub(crate) mod texture_upscale_modal;
pub(crate) mod tooltip_script_editor_modal;
mod top_bar;
pub(crate) mod ui_screen_script_modal;
/// Right-click menu of the 3D viewport.
pub(crate) mod viewport_menu;
/// Cuerpo de la ventana nativa del editor visual de lógica (nodos).
pub(crate) mod visual_script_modal;
mod vulkan_restart_modal;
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
    // escena y las sidebars, y las modales (orden superior) lo tapan.
    let ctx = ui.ctx().clone();
    assistant_chat::show(&ctx, app);
    // Modal flotante (backdrop sobre toda la ventana): tras los paneles.
    font_details_modal::show(&ctx, app);
    load_from_scene_modal::show(&ctx, app);
    globalize_model_modal::show(&ctx, app);
    switch_scene_modal::show(&ctx, app);
    scene_switch_blocked_modal::show(&ctx, app);
    clear_scene_modal::show(&ctx, app);
    vulkan_restart_modal::show(&ctx, app);
    particles_config_modal::show(&ctx, app);
    viewport_menu::show(&ctx, app);
}
