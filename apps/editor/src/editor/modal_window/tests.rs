use super::kinds::*;
use super::layout::*;
use super::work_area::{content_window_size, keep_inside, measured_width_floor};
use winit::window::WindowButtons;

#[test]
fn create_entity_window_mirrors_the_fixed_model_library_size() {
    // Mismo registro que ModelLibrary: tamaño fijo inicial, sin ajuste
    // dinámico por contenido (la rejilla scrollea dentro de la ventana).
    assert!(!uses_dynamic_size(NativeModal::ModelLibrary));
    assert!(!uses_dynamic_size(NativeModal::CreateEntity));
    assert_eq!(MODEL_LIBRARY_WIDTH, QUICKBUILD_WIDTH);
    assert_eq!(MODEL_LIBRARY_HEIGHT, QUICKBUILD_HEIGHT);
}

#[test]
fn hud_editor_window_uses_the_measured_content_height() {
    let mut app = crate::editor::app::EditorApp::new(crate::editor::cli::Cli::default());
    app.hud_editor.content_height = 287.0;

    assert!(uses_dynamic_size(NativeModal::HudEditor));
    let (width, height) = dynamic_content_size(&app, NativeModal::HudEditor, HUD_WIDTH, HUD_WIDTH);
    assert_eq!(width, HUD_WIDTH);
    assert_eq!(height, 287.0);

    let (resized_width, _) = dynamic_content_size(&app, NativeModal::HudEditor, HUD_WIDTH, 510.0);
    assert_eq!(resized_width, 510.0);
}

#[test]
fn hud_editor_window_is_fixed_size_without_maximize() {
    // La grande de «agregar elementos»: ni redimensionable ni
    // maximizable (sin caja de maximizar), pero cerrable/minimizable.
    assert!(!native_window_resizable(NativeModal::HudEditor));
    let buttons = native_window_buttons(NativeModal::HudEditor);
    assert!(buttons.contains(WindowButtons::CLOSE));
    assert!(buttons.contains(WindowButtons::MINIMIZE));
    assert!(!buttons.contains(WindowButtons::MAXIMIZE));

    // La mini de propiedades conserva su resize manual y el selector
    // de modelos sigue solo con la X.
    assert!(native_window_resizable(NativeModal::ElementConfig));
    assert_eq!(
        native_window_buttons(NativeModal::ModelPicker),
        WindowButtons::CLOSE
    );
}

#[test]
fn texture_upscale_windows_use_measured_dynamic_height() {
    let mut app = crate::editor::app::EditorApp::new(crate::editor::cli::Cli::default());
    app.texture_upscale.content_height = 318.0;
    app.texture_upscale.progress_content_height = 243.0;
    // Poison the wildcard fallback: progress must use its explicit arm.
    app.socket_config.content_height = 999.0;

    assert!(uses_dynamic_size(NativeModal::TextureUpscale));
    assert!(uses_dynamic_size(NativeModal::TextureUpscaleProgress));
    assert_eq!(
        dynamic_content_size(&app, NativeModal::TextureUpscale, 760.0, 360.0),
        (760.0, 318.0)
    );
    assert_eq!(
        dynamic_content_size(
            &app,
            NativeModal::TextureUpscaleProgress,
            TEXTURE_UPSCALE_PROGRESS_WIDTH,
            999.0
        ),
        (360.0, 243.0)
    );

    // Sin medición aún: suelo propio del progreso, nunca `MIN_INNER_HEIGHT`
    // ni el alto de `socket_config`.
    app.texture_upscale.progress_content_height = 0.0;
    let (_, height) = dynamic_content_size(
        &app,
        NativeModal::TextureUpscaleProgress,
        TEXTURE_UPSCALE_PROGRESS_WIDTH,
        999.0,
    );
    assert_eq!(height, TEXTURE_UPSCALE_PROGRESS_HEIGHT);
}

#[test]
fn entity_props_height_follows_content_with_floor_and_cap() {
    // Vista corta: el alto medido manda (sin hueco vacío debajo).
    assert_eq!(entity_props_target_height(240.2, 1000.0), 241.0);
    // Suelo de alto mínimo de ventana.
    assert_eq!(entity_props_target_height(40.0, 1000.0), MIN_INNER_HEIGHT);
    // Vista larga: tope del 90 % del alto del editor (scroll interno).
    assert_eq!(entity_props_target_height(5000.0, 1000.0), 900.0);
    // Editor diminuto (tope ≤ suelo): manda el contenido.
    assert_eq!(entity_props_target_height(300.0, 100.0), 300.0);
    // EntityProperties sigue en el conjunto dinámico (reajuste por frame).
    assert!(uses_dynamic_size(NativeModal::EntityProperties));
}

#[test]
fn interaction_tooltip_window_uses_the_measured_content_height() {
    let mut app = crate::editor::app::EditorApp::new(crate::editor::cli::Cli::default());
    app.tooltip_content_height = 512.6;

    // Dinámica por frame (no fit único): ancho = base fijada al abrir.
    assert!(uses_dynamic_size(NativeModal::InteractionTooltip));
    let (width, height) =
        dynamic_content_size(&app, NativeModal::InteractionTooltip, TOOLTIP_WIDTH, 999.0);
    assert_eq!(width, TOOLTIP_WIDTH);
    assert_eq!(height, 513.0);

    // Sin medición aún: suelo `MIN_INNER_HEIGHT`, nunca 0.
    let mut app = crate::editor::app::EditorApp::new(crate::editor::cli::Cli::default());
    app.tooltip_content_height = 0.0;
    let (_, height) =
        dynamic_content_size(&app, NativeModal::InteractionTooltip, TOOLTIP_WIDTH, 999.0);
    assert_eq!(height, MIN_INNER_HEIGHT);
}

#[test]
fn fit_height_clamp_uses_editor_parent_not_a_short_modal() {
    // Formulario completo (~520) con padre = editor: pasa entero.
    assert_eq!(fit_height_clamp(520.0, 1000.0), 520.0);
    // Regresión: con padre = ventana de entidad baja (380), el mismo
    // formulario quedaba topado a 342 y cortado (foto del usuario).
    assert_eq!(fit_height_clamp(520.0, 380.0), 342.0);
    // Padre diminuto (tope ≤ suelo): manda el alto pedido, como siempre.
    assert_eq!(fit_height_clamp(520.0, 100.0), 520.0);
}

#[test]
fn tooltip_slot_picks_editor_before_definition_and_never_entity() {
    use NativeModal::*;
    // Nada abierto: el slot está vacío aunque la entidad viva en el principal.
    assert_eq!(tooltip_slot_kind(false, false, false, false), None);
    // Solo la definición.
    assert_eq!(
        tooltip_slot_kind(true, false, false, false),
        Some(InteractionTooltip)
    );
    // El sub-editor sustituye solo a la de tooltip (nunca a la de entidad,
    // que ni siquiera es un candidato de este slot).
    assert_eq!(
        tooltip_slot_kind(true, true, false, false),
        Some(TooltipScriptEditor)
    );
    assert_eq!(
        tooltip_slot_kind(true, true, true, false),
        Some(RemoveTooltipScript)
    );
    assert_eq!(
        tooltip_slot_kind(true, false, false, true),
        Some(SceneVisualScript)
    );
    // Sin definición abierta no hay slot (el grafo de entidad sigue su canal).
    assert_eq!(tooltip_slot_kind(false, false, false, true), None);
}

#[test]
fn plugins_manual_width_is_respected_until_content_changes() {
    // Sin cambio de firma y ancho = el pedido por el auto-fit (±2 px de
    // cuantización): no hay resize manual.
    assert!(!plugins_manual_width_decision(
        Some(848.0),
        848.0,
        false,
        false
    ));
    assert!(!plugins_manual_width_decision(
        Some(848.0),
        849.5,
        false,
        false
    ));
    // Mismo contenido, ancho distinto del pedido: resize manual del
    // usuario → se respeta (y se mantiene aunque vuelva al ancho pedido).
    assert!(plugins_manual_width_decision(
        Some(848.0),
        640.0,
        false,
        false
    ));
    assert!(plugins_manual_width_decision(
        Some(848.0),
        848.0,
        false,
        true
    ));
    // Nueva firma de contenido (cards/instalando): sale del manual y el
    // auto-fit vuelve a mandar.
    assert!(!plugins_manual_width_decision(
        Some(848.0),
        640.0,
        true,
        true
    ));
    // Sin ancho pedido previo no hay evidencia de resize manual.
    assert!(!plugins_manual_width_decision(None, 640.0, false, false));
}

#[test]
fn anchored_height_is_capped_by_the_editor_and_the_monitor() {
    // Fits: content height untouched.
    assert_eq!(anchored_height(368.0, 0.0, 900.0, None, 32.0), 368.0);
    // Short editor: capped below its bottom edge.
    assert_eq!(anchored_height(368.0, 100.0, 300.0, None, 32.0), 268.0);
    // Editor hanging off the screen: the monitor bottom wins.
    let monitor = Some((0.0, 720.0));
    assert_eq!(anchored_height(368.0, 500.0, 600.0, monitor, 32.0), 188.0);
    // Maximized editor (top above the screen).
    assert_eq!(anchored_height(900.0, -8.0, 736.0, monitor, 32.0), 688.0);
}

#[test]
fn corner_windows_open_at_the_editor_corner_and_stay_on_the_monitor() {
    assert!(opens_at_editor_corner(NativeModal::ShapeTool));
    assert!(opens_at_editor_corner(NativeModal::EntityProperties));
    assert!(!opens_at_editor_corner(NativeModal::CreateScene));

    let monitor = Some(((0, 0), 1920));
    let at = |editor| editor_corner_position(editor, 400, monitor, 8);
    assert_eq!(at((100, 50)), (100, 50));
    // Maximized editor: invisible border kept, title bar brought on screen.
    assert_eq!(at((-8, -8)), (-8, 0));
    // Editor hanging off either side.
    assert_eq!(at((-500, 10)), (-8, 10));
    assert_eq!(at((1800, 10)), (1528, 10));
}

#[test]
fn a_content_sized_window_is_capped_to_the_screen_and_kept_inside_it() {
    assert_eq!(
        content_window_size((1111.2, 700.4), (1920.0, 1040.0)),
        (1112.0, 701.0)
    );
    // 150 % scaling on a 1366 px laptop: capped, the content scrolls.
    assert_eq!(
        content_window_size((1112.0, 700.0), (910.0, 480.0)),
        (910.0, 480.0)
    );
    assert_eq!(
        keep_inside((900, -40), (1112, 700), (0, 0), (1920, 1040)),
        (808, 0)
    );
}

#[test]
fn overflowing_content_widens_the_window_once() {
    // Laid out in a 1140 px window, the content spilled 108 px past it.
    let floor = measured_width_floor(0.0, 1140.0, 108.0);
    assert_eq!(floor, 1248.0);
    // Once it fits, the width holds instead of falling back to the estimate.
    assert_eq!(measured_width_floor(floor, 1248.0, 0.0), 1248.0);
    assert_eq!(measured_width_floor(0.0, 1140.0, -40.0), 0.0);
}
