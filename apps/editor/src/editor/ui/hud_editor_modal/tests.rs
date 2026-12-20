use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::cli::Cli;
use crate::editor::hud_editor::{self, HudElement, HudElementKind, HudNested};
use crate::editor::theme;
use rai_engine_core::player_ui::HudElementAnimation;

use super::creation::{add_button, add_object, add_range, add_text};
use super::property_rows::{animation_change_props, open_font_picker, open_texture_picker};
use super::window::{show_element_mini_in_window, show_in_window};

fn run_frame(ctx: &egui::Context, app: &mut EditorApp) {
    let _ = run_frame_with_height(ctx, app, 560.0);
}

fn run_frame_with_height(
    ctx: &egui::Context,
    app: &mut EditorApp,
    height: f32,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(420.0, height),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| show_in_window(ui, app));
    output.textures_delta.clear();
    output
}

fn text_bottom(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<f32> {
    shapes
        .iter()
        .find_map(|clipped| shape_text_bottom(&clipped.shape, needle))
}

fn shape_text_bottom(shape: &egui::Shape, needle: &str) -> Option<f32> {
    match shape {
        egui::Shape::Text(text) if text.galley.job.text.contains(needle) => {
            Some(text.pos.y + text.galley.size().y)
        }
        egui::Shape::Vec(children) => children
            .iter()
            .find_map(|child| shape_text_bottom(child, needle)),
        _ => None,
    }
}

#[test]
fn texture_picker_preserves_the_elements_current_texture() {
    let mut app = EditorApp::new(Cli::default());
    let element = HudElement {
        kind: HudElementKind::Object,
        id: 7,
        key: String::new(),
        script_rhai: String::new(),
        label: "Object".to_owned(),
        text_value: None,
        z_index: 0,
        locked: false,
        animation: HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: 0.0,
        animation_loop: false,
        exit_animation: HudElementAnimation::None,
        exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: 0.0,
        exit_animation_loop: false,
        fill_color: None,
        shape_type: String::new(),
        round: 0.0,
        background_color: None,
        transparency_background: 1.0,
        text_color: None,
        transparency_text: 1.0,
        hover_background_color: None,
        pressed_background_color: None,
        hover_text_color: None,
        pressed_text_color: None,
        border_color: None,
        border_weight: 0.0,
        font_path: String::new(),
        font_name: String::new(),
        font_size: 0.0,
        padding_x: 0.0,
        padding_y: 0.0,
        placeholder: String::new(),
        max_length: 0,
        read_only: false,
        range_value: 0.0,
        range_min: 0.0,
        range_max: 0.0,
        range_step: 0.0,
        options: Vec::new(),
        selected_index: 0,
        texture_path: Some("textures/current.png".to_owned()),
        life_max_health: 0.0,
        life_current_health: 0.0,
        life_show_text: false,
        life_active: false,
        visible: true,
        transparency_fill: 1.0,
    };

    open_texture_picker(&mut app, &element);

    assert_eq!(app.hud_editor.image_draft, "textures/current.png");
    assert!(matches!(
        app.hud_editor.nested,
        Some(HudNested::AssignTexture(7))
    ));
}

#[test]
fn open_texture_dialog_does_not_reset_the_selection_each_frame() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.open = true;
    app.hud_editor.screen_id = "main".to_owned();
    app.hud_editor.image_draft = "textures/chosen.png".to_owned();
    app.hud_editor.nested = Some(HudNested::AssignTexture(7));

    run_frame(&ctx, &mut app);
    run_frame(&ctx, &mut app);

    assert_eq!(app.hud_editor.image_draft, "textures/chosen.png");
}

#[test]
fn big_modal_does_not_list_created_elements() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.open = true;
    app.hud_editor.screen_id = "main".to_owned();
    app.hud_editor.name_draft = "Main HUD".to_owned();
    app.hud_elements.items = (0..40)
        .map(|id| HudElement {
            kind: HudElementKind::Text,
            id,
            key: String::new(),
            script_rhai: String::new(),
            label: format!("Text {id}"),
            text_value: Some(rai_engine_core::i18n::TextValue::literal(format!(
                "Text {id}"
            ))),
            z_index: id as i32,
            locked: false,
            animation: HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: 0.0,
            animation_loop: false,
            exit_animation: HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: 0.0,
            exit_animation_loop: false,
            fill_color: None,
            shape_type: String::new(),
            round: 0.0,
            background_color: None,
            transparency_background: 1.0,
            text_color: None,
            transparency_text: 1.0,
            hover_background_color: None,
            pressed_background_color: None,
            hover_text_color: None,
            pressed_text_color: None,
            border_color: None,
            border_weight: 0.0,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 0.0,
            padding_x: 0.0,
            padding_y: 0.0,
            placeholder: String::new(),
            max_length: 0,
            read_only: false,
            range_value: 0.0,
            range_min: 0.0,
            range_max: 0.0,
            range_step: 0.0,
            options: Vec::new(),
            selected_index: 0,
            texture_path: None,
            life_max_health: 0.0,
            life_current_health: 0.0,
            life_show_text: false,
            life_active: false,
            visible: true,
            transparency_fill: 1.0,
        })
        .collect();

    let output = run_frame_with_height(&ctx, &mut app, 300.0);

    // La modal grande ya no lista los elementos creados: con 40 en el
    // motor no pinta ninguno («Text 39» es el último) y el contenido
    // (nombre + zona de altas) cabe sin desbordar el alto del test.
    assert!(
        text_bottom(&output.shapes, "Text 39").is_none(),
        "la modal grande no debe listar elementos creados"
    );
    assert!(
        text_bottom(&output.shapes, "Add element").is_some(),
        "la zona de altas debe seguir pintándose"
    );
    assert!(
        app.hud_editor.content_height <= 300.0,
        "sin listas el contenido debe caber: {}",
        app.hud_editor.content_height
    );
}

#[test]
fn add_button_sends_the_default_button_payload() {
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.open = true;

    add_button(&mut app);

    let pending = app.pending_engine.borrow();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["cmd"], "add_player_ui_button");
    assert_eq!(pending[0]["type"], "rect");
    assert_eq!(pending[0]["round"], 4.0);
    assert_eq!(pending[0]["backgroundColor"], "#171a24");
    assert_eq!(pending[0]["transparencyBackground"], 94.0);
    assert!(
        pending[0]["text"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert_eq!(pending[0]["textColor"], "#f5f7ff");
    assert_eq!(pending[0]["transparencyText"], 100.0);
    assert_eq!(pending[0]["fontPath"], "");
    assert_eq!(pending[0]["borderColor"], "#4085eb");
    assert_eq!(pending[0]["borderWeight"], 1.4);
    // El alta deja el pendiente para la mini-modal y la grande SIGUE
    // ABIERTA (se pueden insertar varios seguidos), sin ningún comando
    // extra: el modo edición del motor sigue activo.
    assert!(app.hud_editor.open);
    assert_eq!(
        app.hud_editor.pending_creation,
        Some((HudElementKind::Button, None))
    );
}

#[test]
fn creation_handlers_keep_the_big_modal_open_and_mark_the_pending_element() {
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.open = true;

    add_range(&mut app);

    let pending = app.pending_engine.borrow();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["cmd"], "add_player_ui_range");
    drop(pending);
    // La grande SIGUE ABIERTA tras el alta (varios seguidos sin reabrir).
    assert!(app.hud_editor.open);
    assert_eq!(
        app.hud_editor.pending_creation,
        Some((HudElementKind::Range, None))
    );

    // Objeto: activa el dibujo (ghost por puntas) con la grande abierta.
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.open = true;

    add_object(&mut app);

    assert!(app.hud_editor.open);
    assert!(app.hud_editor.object_draw_active);
    assert_eq!(
        app.hud_editor.pending_creation,
        Some((HudElementKind::Object, None))
    );
    let pending = app.pending_engine.borrow();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["cmd"], "set_player_ui_object_draw");
    assert_eq!(pending[0]["active"], true);
}

#[test]
fn font_picker_preserves_the_elements_current_font() {
    let mut app = EditorApp::new(Cli::default());
    let element = HudElement {
        kind: HudElementKind::Text,
        id: 7,
        key: String::new(),
        script_rhai: String::new(),
        label: "Hola".to_owned(),
        text_value: None,
        z_index: 0,
        locked: false,
        animation: HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: 0.0,
        animation_loop: false,
        exit_animation: HudElementAnimation::None,
        exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: 0.0,
        exit_animation_loop: false,
        fill_color: None,
        shape_type: String::new(),
        round: 0.0,
        background_color: None,
        transparency_background: 1.0,
        text_color: None,
        transparency_text: 1.0,
        hover_background_color: None,
        pressed_background_color: None,
        hover_text_color: None,
        pressed_text_color: None,
        border_color: None,
        border_weight: 0.0,
        font_path: "fonts/current.ttf".to_owned(),
        font_name: "Current".to_owned(),
        font_size: 0.0,
        padding_x: 0.0,
        padding_y: 0.0,
        placeholder: String::new(),
        max_length: 0,
        read_only: false,
        range_value: 0.0,
        range_min: 0.0,
        range_max: 0.0,
        range_step: 0.0,
        options: Vec::new(),
        selected_index: 0,
        texture_path: None,
        life_max_health: 0.0,
        life_current_health: 0.0,
        life_show_text: false,
        life_active: false,
        visible: true,
        transparency_fill: 1.0,
    };

    open_font_picker(&mut app, &element);

    assert_eq!(app.hud_editor.font_draft, "fonts/current.ttf");
    assert!(matches!(
        app.hud_editor.nested,
        Some(HudNested::SelectFontFor(HudElementKind::Text, 7))
    ));
}

#[test]
fn add_text_without_font_sends_default_font_path() {
    let mut app = EditorApp::new(Cli::default());

    add_text(&mut app);

    let pending = app.pending_engine.borrow();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["cmd"], "add_player_ui_text_box");
    assert_eq!(pending[0]["font_path"], "");
}

fn hud_element_for_pending(kind: HudElementKind, id: u32) -> HudElement {
    HudElement {
        kind,
        id,
        key: String::new(),
        script_rhai: String::new(),
        label: String::new(),
        text_value: None,
        z_index: 0,
        locked: false,
        animation: HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: 0.0,
        animation_loop: false,
        exit_animation: HudElementAnimation::None,
        exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: 0.0,
        exit_animation_loop: false,
        fill_color: None,
        shape_type: String::new(),
        round: 0.0,
        background_color: None,
        transparency_background: 1.0,
        text_color: None,
        transparency_text: 1.0,
        hover_background_color: None,
        pressed_background_color: None,
        hover_text_color: None,
        pressed_text_color: None,
        border_color: None,
        border_weight: 0.0,
        font_path: String::new(),
        font_name: String::new(),
        font_size: 0.0,
        padding_x: 0.0,
        padding_y: 0.0,
        placeholder: String::new(),
        max_length: 0,
        read_only: false,
        range_value: 0.0,
        range_min: 0.0,
        range_max: 0.0,
        range_step: 0.0,
        options: Vec::new(),
        selected_index: 0,
        texture_path: None,
        life_max_health: 0.0,
        life_current_health: 0.0,
        life_show_text: false,
        life_active: false,
        visible: true,
        transparency_fill: 1.0,
    }
}

// La resolución por techo vive en `hud_editor::resolve_creation`
// (testeada allí a nivel app, sin saltarse el gate de la ventana).

#[test]
fn object_draw_hint_follows_toggle_lifecycle() {
    let mut app = EditorApp::new(Cli::default());
    assert!(app.placement_hint.is_none());

    hud_editor::toggle_draw(&mut app, true);
    assert!(app.placement_hint.is_some());
    assert!(app.placement_hint.as_deref().unwrap().contains("[Ctrl]"));

    app.handle_engine_event(&json!({ "event": "player_ui_object_added", "id": 3 }));
    assert!(app.placement_hint.is_none());
    assert!(!app.hud_editor.object_draw_active);
}

fn run_main_frame(ctx: &egui::Context, app: &mut EditorApp) {
    // El host resuelve el alta por frame ANTES de crear la ventana; el
    // test hace lo mismo y luego pinta el contenido nativo.
    hud_editor::resolve_creation(app);
    // La mini es hoy ventana nativa: su contenido corre en su propio
    // ctx vía `show_element_mini_in_window` (el test lo ejerce directo).
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(420.0, 560.0),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| show_element_mini_in_window(ui, app));
    output.textures_delta.clear();
}

fn run_mini_frame(ctx: &egui::Context, app: &mut EditorApp, height: f32) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(420.0, height),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| show_element_mini_in_window(ui, app));
    output.textures_delta.clear();
}

#[test]
fn mini_measured_height_matches_content_regardless_of_initial_window_height() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut app = EditorApp::new(Cli::default());
    app.hud_elements.items = vec![hud_element_for_pending(HudElementKind::Button, 9)];
    app.hud_editor.mini_element = Some((HudElementKind::Button, 9));

    // Primer pintado: la ventana nace a 480px (ELEMENT_CONFIG_HEIGHT).
    run_mini_frame(&ctx, &mut app, 480.0);
    let at_initial = app.hud_editor.mini_content_height;
    // La ventana dinámica se ceñiría a esa medida: repintar con el alto
    // ya ceñido debe medir lo mismo (sin hueco vacío ni recorte).
    run_mini_frame(&ctx, &mut app, at_initial);
    let fitted = app.hud_editor.mini_content_height;
    // Y partiendo de una ventana alta, la medida no depende del alto
    // heredado en el primer frame.
    run_mini_frame(&ctx, &mut app, 900.0);
    let at_tall = app.hud_editor.mini_content_height;

    assert!(at_initial.is_finite() && at_initial > 120.0);
    assert!(
        (at_initial - fitted).abs() < 1.0,
        "la medida ceñida debe ser estable: {at_initial} vs {fitted}"
    );
    assert!(
        (at_initial - at_tall).abs() < 1.0,
        "la medida no debe depender del alto inicial: {at_initial} vs {at_tall}"
    );
}

#[test]
fn right_click_on_text_paints_its_mini_card() {
    // Cadena completa del clic derecho sobre una caja de texto: la lista
    // del motor (con la caja ya presente, como emite el alta al crearla)
    // + el evento `text`/`id` abren la mini, y la búsqueda por (kind,id)
    // en `screen_elements` encuentra la caja: la tarjeta se pinta y se
    // mide (cabecera + Texto + Fuente + color + Font size/zIndex). Sin
    // la caja en la lista, la ventana nace pero el cuerpo no se pinta
    // (alto medido a cero): ese era el bug de la mini vacía.
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.scope = "player".to_string();
    app.hud_editor.screen_id = "main".to_string();
    app.hud_elements = crate::editor::hud_editor::HudElements::from_event(&json!({
        "scope": "player",
        "screen_id": "main",
        "boxes": [{
            "id": 5,
            "font_path": "",
            "font_name": "",
            "text": {"kind": "literal", "value": "Hola"},
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "font_size": 30.0,
            "z_index": 1,
            "locked": false
        }],
        "buttons": []
    }));

    app.handle_engine_event(&json!({
        "event": "player_ui_element_right_clicked",
        "element_kind": "text",
        "id": 5,
    }));
    assert_eq!(app.hud_editor.mini_element, Some((HudElementKind::Text, 5)));

    run_mini_frame(&ctx, &mut app, 480.0);
    let painted = app.hud_editor.mini_content_height;
    assert!(
        painted > 200.0,
        "la tarjeta de texto debe pintarse y medirse, no quedar vacía: {painted}"
    );
    // Repintar a la altura ya ceñida mide lo mismo (sin hueco ni recorte).
    run_mini_frame(&ctx, &mut app, painted);
    let fitted = app.hud_editor.mini_content_height;
    assert!(
        (painted - fitted).abs() < 1.0,
        "la medida ceñida debe ser estable: {painted} vs {fitted}"
    );
}

#[test]
fn mini_modal_resolves_the_pending_creation_against_the_engine_list() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.pending_creation = Some((HudElementKind::Button, Some(3)));
    app.hud_elements.items = vec![
        hud_element_for_pending(HudElementKind::Button, 3),
        hud_element_for_pending(HudElementKind::Button, 9),
    ];

    run_main_frame(&ctx, &mut app);

    assert_eq!(app.hud_editor.pending_creation, None);
    assert_eq!(
        app.hud_editor.mini_element,
        Some((HudElementKind::Button, 9))
    );
}

#[test]
fn mini_modal_opens_for_an_object_once_its_polygon_lands_in_the_list() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut app = EditorApp::new(Cli::default());
    // Dibujo aún activo al llegar la lista con el alta: la resolución
    // manda y la mini abre al completar el polígono, no al activar.
    app.hud_editor.pending_creation = Some((HudElementKind::Object, Some(1)));
    app.hud_editor.object_draw_active = true;
    app.hud_elements.items = vec![hud_element_for_pending(HudElementKind::Object, 2)];

    run_main_frame(&ctx, &mut app);

    assert_eq!(
        app.hud_editor.mini_element,
        Some((HudElementKind::Object, 2))
    );
    assert_eq!(app.hud_editor.pending_creation, None);
}

#[test]
fn cancelling_the_object_draw_aborts_the_creation_without_a_mini_modal() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut app = EditorApp::new(Cli::default());
    // Esc en el viewport: el motor cancela y el evento apaga el dibujo
    // en el editor sin que la lista traiga ningún alta nueva.
    app.hud_editor.pending_creation = Some((HudElementKind::Object, Some(1)));
    app.hud_editor.object_draw_active = false;
    app.hud_elements.items = vec![hud_element_for_pending(HudElementKind::Object, 1)];

    run_main_frame(&ctx, &mut app);

    assert_eq!(app.hud_editor.pending_creation, None);
    assert_eq!(app.hud_editor.mini_element, None);
    // Cancelar el dibujo NO sale de edición (salida solo por ESC): ningún
    // comando de salida de edición debe haberse enviado.
    let pending = app.pending_engine.borrow();
    assert!(
        pending
            .iter()
            .all(|command| !(command["cmd"] == "set_player_ui_edit_mode"
                && command["active"] == false)),
        "cancelar el dibujo no debe salir de edición: {pending:?}"
    );
}

#[test]
fn compact_hud_body_reports_content_height_instead_of_fixed_window_height() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.open = true;
    app.hud_editor.screen_id = "main".to_owned();
    app.hud_editor.name_draft = "Main HUD".to_owned();

    run_frame(&ctx, &mut app);

    assert!(app.hud_editor.content_height.is_finite());
    assert!(app.hud_editor.content_height > 120.0);
    // Medida del contenido (la zona de altas va primero), no el alto
    // fijo de la ventana de 560 px del test.
    assert!((app.hud_editor.content_height - 560.0).abs() > 1.0);
}

#[test]
fn animation_dropdown_change_requests_immediate_edit_preview() {
    let enter =
        animation_change_props("animation", "enter", HudElementAnimation::SlideInFromBottom);
    assert_eq!(enter["animation"], "slide_in_from_bottom");
    assert_eq!(enter["preview_animation"], "enter");

    let exit = animation_change_props("exit_animation", "exit", HudElementAnimation::FadeOut);
    assert_eq!(exit["exit_animation"], "fade_out");
    assert_eq!(exit["preview_animation"], "exit");

    // Elegir "None" también se envía (limpia cualquier preview activo),
    // pero sin animación que reproducir.
    let none = animation_change_props("animation", "enter", HudElementAnimation::None);
    assert_eq!(none["animation"], "none");
    assert_eq!(none["preview_animation"], "enter");
}
