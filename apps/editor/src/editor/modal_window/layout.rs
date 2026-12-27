use winit::window::WindowButtons;

use super::super::app::EditorApp;
use super::kinds::*;

/// Decisión de ancho manual de Plugins (flex): hay «ancho del usuario» si la
/// firma de contenido cambió recientemente se sale del modo (vuelve el
/// auto-fit); si ya estaba en manual se mantiene; si no, lo hay cuando el
/// ancho interior real difiere en >2 px del último que pidió el auto-fit
/// (redimensionado a mano entre frames). El alto nunca entra aquí.
pub(super) fn plugins_manual_width_decision(
    last_requested: Option<f64>,
    inner_width: f64,
    signature_changed: bool,
    currently_manual: bool,
) -> bool {
    if signature_changed {
        return false;
    }
    if currently_manual {
        return true;
    }
    last_requested.is_some_and(|requested| (inner_width - requested).abs() > 2.0)
}

/// ¿Redimensionable a mano (bordes)? La grande de HUD/«agregar elementos»
/// NO: tamaño fijo al abrir (`HUD_WIDTH`×`HUD_HEIGHT`, con scroll interno si
/// el contenido no cabe); su ajuste por contenido medido sigue pidiendo
/// tamaño por frame, pero en Windows una ventana no redimensionable lo
/// ignora y conserva el inicial. La mini de propiedades sí lo conserva.
pub(super) fn native_window_resizable(kind: NativeModal) -> bool {
    matches!(
        kind,
        NativeModal::SceneVisualScript
            | NativeModal::InteractionTooltip
            | NativeModal::EntityProperties
            | NativeModal::ElementConfig
            | NativeModal::UiScreenScript
            | NativeModal::Plugins
            | NativeModal::Profiler
            | NativeModal::TextureUpscale
            | NativeModal::TextureUpscaleReview
            | NativeModal::TextureUpscaleProgress
            | NativeModal::PluginUi
            | NativeModal::AssistantSettings
            // Sized from its content; fixed windows ignore the request.
            | NativeModal::WorldGen
            // Windows ignores `request_inner_size` on fixed windows.
            | NativeModal::Confirm(_)
            | NativeModal::Form(_)
    )
}

/// Botones de título habilitados. La grande de HUD va sin MAXIMIZE (sin
/// caja de maximizar ni doble-clic en el título que maximice), igual que el
/// progreso de texturas; el selector de modelos solo conserva la X.
pub(super) fn native_window_buttons(kind: NativeModal) -> WindowButtons {
    match kind {
        NativeModal::ModelPicker
        | NativeModal::ShapeTool
        | NativeModal::AssistantSettings
        | NativeModal::Confirm(_)
        | NativeModal::Form(_) => WindowButtons::CLOSE,
        NativeModal::HudEditor | NativeModal::TextureUpscaleProgress => {
            WindowButtons::CLOSE | WindowButtons::MINIMIZE
        }
        _ => WindowButtons::all(),
    }
}

pub(super) fn uses_dynamic_size(kind: NativeModal) -> bool {
    matches!(
        kind,
        NativeModal::SocketConfig
            | NativeModal::EntityProperties
            | NativeModal::InteractionTooltip
            | NativeModal::HudEditor
            | NativeModal::ElementConfig
            | NativeModal::ModelSplit
            | NativeModal::TextureUpscale
            | NativeModal::TextureUpscaleProgress
            | NativeModal::PluginUi
    )
}

pub(super) fn dynamic_content_size(
    app: &EditorApp,
    kind: NativeModal,
    base_width: f64,
    current_width: f64,
) -> (f64, f64) {
    let content_height = match kind {
        NativeModal::EntityProperties => app.entity_properties.content_height,
        NativeModal::InteractionTooltip => app.tooltip_content_height,
        NativeModal::HudEditor => app.hud_editor.content_height,
        NativeModal::ElementConfig => app.hud_editor.mini_content_height,
        NativeModal::ModelSplit => app.model_split.content_height,
        NativeModal::TextureUpscale => app.texture_upscale.content_height,
        NativeModal::TextureUpscaleProgress => app.texture_upscale.progress_content_height,
        NativeModal::PluginUi => app.plugin_ui_modal.content_height,
        _ => app.socket_config.content_height,
    };
    let width = match kind {
        NativeModal::EntityProperties => {
            f64::from(app.entity_properties.content_width).max(base_width)
        }
        NativeModal::HudEditor | NativeModal::ElementConfig => current_width.max(base_width),
        NativeModal::PluginUi => {
            let requested = f64::from(app.plugin_ui_modal.content_width);
            if app.plugin_ui_modal.resizable {
                current_width.max(base_width).max(requested)
            } else {
                requested.max(320.0)
            }
        }
        _ => base_width,
    };
    let min_height = match kind {
        NativeModal::TextureUpscaleProgress => TEXTURE_UPSCALE_PROGRESS_HEIGHT,
        _ => MIN_INNER_HEIGHT,
    };
    (width, f64::from(content_height).ceil().max(min_height))
}

/// Alto objetivo de la ventana de propiedades: contenido medido (techo) con
/// suelo `MIN_INNER_HEIGHT` y tope del 90 % del alto del editor (si el tope
/// no supera el suelo, manda el contenido, como en el clamp genérico). El
/// ancho queda fuera: lo fija `content_width` (máximo entre vistas) y es
/// estable al cambiar de vista; este alto se reajusta cada frame y manda
/// también tras un redimensionado manual del usuario.
/// Clamp genérico de alto al 90 % del alto del padre (editor): si el tope no
/// supera el suelo, manda el alto pedido. El padre debe ser la ventana del
/// editor — con una ventana modal baja de padre (p. ej. el inspector en una
/// vista corta) el contenido quedaría topado muy por debajo de su alto real.
pub(super) fn fit_height_clamp(height: f64, parent_height: f64) -> f64 {
    let max_height = parent_height * 0.9;
    if max_height > MIN_INNER_HEIGHT {
        height.min(max_height)
    } else {
        height
    }
}

pub(super) fn entity_props_target_height(content_height: f64, editor_height: f64) -> f64 {
    let height = content_height.ceil().max(MIN_INNER_HEIGHT);
    let max_height = editor_height * 0.9;
    if max_height > MIN_INNER_HEIGHT {
        height.min(max_height)
    } else {
        height
    }
}

/// Windows that open at the editor's top-left corner instead of centred.
pub(super) fn opens_at_editor_corner(kind: NativeModal) -> bool {
    matches!(kind, NativeModal::ShapeTool | NativeModal::EntityProperties)
}

/// Outer position (physical px) of a corner window: the editor's corner, kept
/// on the monitor. `border` is the invisible side frame a maximized window
/// hangs off the screen with; the title bar is never cut.
pub(super) fn editor_corner_position(
    editor: (i32, i32),
    window_width: i32,
    monitor: Option<((i32, i32), i32)>,
    border: i32,
) -> (i32, i32) {
    let Some(((left, top), width)) = monitor else {
        return editor;
    };
    let x = editor
        .0
        .min(left + width - window_width + border)
        .max(left - border);
    (x, editor.1.max(top))
}

/// Initial inner height (logical px) of a window anchored at the editor's top
/// edge: the content height, capped so the outer window stays inside both the
/// editor and the monitor. The window scrolls when capped.
pub(super) fn anchored_height(
    content_height: f64,
    editor_top: f64,
    editor_height: f64,
    monitor: Option<(f64, f64)>,
    decoration_height: f64,
) -> f64 {
    let mut bottom = editor_top + editor_height;
    let mut top = editor_top;
    if let Some((monitor_top, monitor_height)) = monitor {
        top = top.max(monitor_top);
        bottom = bottom.min(monitor_top + monitor_height);
    }
    content_height.min((bottom - top - decoration_height).max(MIN_INNER_HEIGHT))
}

/// Qué ventana ocupa el slot coexistente del tooltip (nunca la principal):
/// la cadena del editor de definición con sus sub-editores. Orden espejo de
/// la antigua cadena principal (quitar script > editor de script), con el
/// grafo de nodos — abierto desde el formulario — por encima de la definición
/// y por debajo de ambos. Decisión pura para el sync del host.
pub(crate) fn tooltip_slot_kind(
    definition_open: bool,
    script_editor_open: bool,
    remove_script_pending: bool,
    tooltip_visual_open: bool,
) -> Option<NativeModal> {
    if remove_script_pending {
        Some(NativeModal::RemoveTooltipScript)
    } else if script_editor_open {
        Some(NativeModal::TooltipScriptEditor)
    } else if tooltip_visual_open && definition_open {
        // El grafo solo ocupa este slot si viene del formulario de definición;
        // el grafo de una entidad sigue por la cadena principal como siempre.
        Some(NativeModal::SceneVisualScript)
    } else if definition_open {
        Some(NativeModal::InteractionTooltip)
    } else {
        None
    }
}
