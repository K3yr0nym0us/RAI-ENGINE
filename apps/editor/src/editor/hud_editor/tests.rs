use super::hud_element_props_command;
use super::*;
use crate::editor::app::EditorApp;
use crate::editor::ui::components::NumberDraft;
use crate::editor::ui_screens::UiScreenEntry;
use rai_engine_core::i18n::TextValue;
use rai_engine_core::player_ui::HudElementAnimation;
use serde_json::{Value, json};

#[test]
fn font_selector_preselects_asset_in_current_hud() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.hud_editor.open = true;
    app.hud_editor.screen_id = "hud-current".to_owned();
    app.hud_editor.font_draft = "old.ttf".to_owned();

    assert!(open_add_text_with_font(&mut app, "fonts/project.ttf"));

    assert_eq!(app.hud_editor.screen_id, "hud-current");
    assert_eq!(app.hud_editor.font_draft, "fonts/project.ttf");
    assert!(
        app.hud_editor
            .nested
            .as_ref()
            .is_some_and(|nested| matches!(nested, HudNested::SelectFont))
    );
    assert!(app.pending_engine.borrow().is_empty());
}

#[test]
fn font_selector_opens_active_hud_when_editor_is_closed() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.ui_screens.player = vec![
        UiScreenEntry {
            id: "hud-first".to_owned(),
            name: "First".to_owned(),
            active: false,
            enabled: true,
            script_rhai: String::new(),
            open_key: String::new(),
        },
        UiScreenEntry {
            id: "hud-active".to_owned(),
            name: "Active HUD".to_owned(),
            active: true,
            enabled: true,
            script_rhai: String::new(),
            open_key: String::new(),
        },
    ];

    assert!(open_add_text_with_font(&mut app, "fonts/project.ttf"));

    assert!(app.hud_editor.open);
    assert_eq!(app.hud_editor.screen_id, "hud-active");
    assert_eq!(app.hud_editor.name_draft, "Active HUD");
    assert_eq!(app.hud_editor.font_draft, "fonts/project.ttf");
    assert!(
        app.hud_editor
            .nested
            .as_ref()
            .is_some_and(|nested| matches!(nested, HudNested::SelectFont))
    );
    let pending = app.pending_engine.borrow();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["cmd"], "set_player_ui_edit_mode");
    assert_eq!(pending[0]["screen_id"], "hud-active");
}

#[test]
fn font_selector_requires_a_hud_and_a_nonempty_path() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.ui_screens.player.clear();
    app.hud_editor.font_draft = "keep.ttf".to_owned();

    assert!(!open_add_text_with_font(&mut app, "fonts/project.ttf"));
    assert!(!open_add_text_with_font(&mut app, ""));
    assert!(!app.hud_editor.open);
    assert_eq!(app.hud_editor.font_draft, "keep.ttf");
    assert!(app.hud_editor.nested.is_none());
    assert!(app.pending_engine.borrow().is_empty());
}

#[test]
fn opening_and_closing_hud_clears_transient_layout_drafts() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.hud_editor.content_height = 320.0;
    app.hud_editor.z_drafts.insert(7, NumberDraft::default());

    begin_edit(&mut app, "player", "hud-main");

    assert!(app.hud_editor.z_drafts.is_empty());
    assert_eq!(app.hud_editor.content_height, 0.0);

    app.hud_editor.content_height = 320.0;
    app.hud_editor.z_drafts.insert(7, NumberDraft::default());
    end_edit(&mut app);

    assert!(app.hud_editor.z_drafts.is_empty());
    assert_eq!(app.hud_editor.content_height, 0.0);
}

#[test]
fn resolve_creation_opens_the_mini_only_with_a_new_id() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.hud_editor.scope = "player".to_string();
    app.hud_editor.screen_id = "hud-main".to_string();
    app.hud_editor.pending_creation = Some((HudElementKind::Button, Some(3)));
    app.hud_elements.items = vec![HudElement {
        kind: HudElementKind::Button,
        id: 3,
        key: String::new(),
        script_rhai: String::new(),
        label: "Button".to_string(),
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
        shape_type: "rect".to_string(),
        round: 4.0,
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
        font_size: 30.0,
        padding_x: 12.0,
        padding_y: 12.0,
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
    }];

    // Lista aún sin el alta: mini sigue None y el pendiente intacto.
    resolve_creation(&mut app);
    assert_eq!(app.hud_editor.mini_element, None);
    assert_eq!(
        app.hud_editor.pending_creation,
        Some((HudElementKind::Button, Some(3)))
    );

    // Llega el alta (id 9 > techo 3): se fija la mini y su tarjeta.
    app.hud_elements.items.push(HudElement {
        id: 9,
        ..app.hud_elements.items[0].clone()
    });
    resolve_creation(&mut app);
    assert_eq!(
        app.hud_editor.mini_element,
        Some((HudElementKind::Button, 9))
    );
    assert!(
        app.hud_editor
            .open_cards
            .contains(&(HudElementKind::Button, 9))
    );
    assert_eq!(app.hud_editor.pending_creation, None);

    // Con mini fijada, resolve_creation es no-op aunque haya pendiente.
    app.hud_editor.pending_creation = Some((HudElementKind::Range, None));
    resolve_creation(&mut app);
    assert_eq!(
        app.hud_editor.mini_element,
        Some((HudElementKind::Button, 9))
    );
}

#[test]
fn escape_exits_hud_edit_only_without_draw_nested_or_text_edit() {
    use super::HudEscapeAction::*;
    let base = super::HudEscapeContext {
        hud_edit_active: true,
        object_draw_active: false,
        nested_open: false,
        text_editing: false,
    };
    assert_eq!(super::hud_escape_action(base), ExitHudEdit);
    assert_eq!(
        super::hud_escape_action(super::HudEscapeContext {
            object_draw_active: true,
            ..base
        }),
        Defer
    );
    assert_eq!(
        super::hud_escape_action(super::HudEscapeContext {
            nested_open: true,
            ..base
        }),
        Defer
    );
    assert_eq!(
        super::hud_escape_action(super::HudEscapeContext {
            text_editing: true,
            ..base
        }),
        Defer
    );
    assert_eq!(
        super::hud_escape_action(super::HudEscapeContext {
            hud_edit_active: false,
            ..base
        }),
        Ignore
    );
}

#[test]
fn close_window_hides_without_exiting_hud_edit() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    begin_edit(&mut app, "player", "hud-main");
    app.hud_editor.mini_element = Some((HudElementKind::Button, 4));
    let queued_at_begin = app.pending_engine.borrow().len();

    close_window(&mut app);

    // Ventanas ocultas, pero SIN comando de salida y con el espejo del
    // motor en true: el pill de controles HUD sigue visible hasta ESC.
    assert!(app.hud_editor.engine_edit_active);
    assert!(hud_edit_active(&app));
    assert!(!app.hud_editor.open);
    assert_eq!(app.hud_editor.mini_element, None);
    assert_eq!(app.pending_engine.borrow().len(), queued_at_begin);
    let pending = app.pending_engine.borrow();
    assert!(
        pending
            .iter()
            .all(|cmd| cmd["cmd"] != "set_player_ui_edit_mode" || cmd["active"] != false)
    );
}

#[test]
fn resolve_creation_prunes_a_mini_whose_element_left_the_list() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    begin_edit(&mut app, "player", "hud-main");
    app.hud_editor.mini_element = Some((HudElementKind::Button, 4));
    app.hud_editor
        .open_cards
        .insert((HudElementKind::Button, 4));

    // Lista autoritativa de ESTA pantalla sin el elemento (borrado por
    // otra vía): la mini se poda sin leer ids colgantes.
    app.hud_elements.scope = "player".to_owned();
    app.hud_elements.screen_id = "hud-main".to_owned();
    app.hud_elements.items.clear();
    resolve_creation(&mut app);
    assert_eq!(app.hud_editor.mini_element, None);
    assert!(app.hud_editor.open_cards.is_empty());

    // Lista de OTRA pantalla: no es autoritativa, la mini se conserva.
    app.hud_editor.mini_element = Some((HudElementKind::Button, 4));
    app.hud_elements.screen_id = "hud-other".to_owned();
    resolve_creation(&mut app);
    assert_eq!(
        app.hud_editor.mini_element,
        Some((HudElementKind::Button, 4))
    );
}

#[test]
fn engine_edit_mirror_survives_window_close_and_falls_on_end_edit_and_resets() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    assert!(!app.hud_editor.engine_edit_active);

    begin_edit(&mut app, "player", "hud-main");
    assert!(app.hud_editor.engine_edit_active);
    assert!(hud_edit_active(&app));

    // Cerrar ventanas (mini y grande) NO apaga el espejo.
    app.hud_editor.mini_element = Some((HudElementKind::Button, 4));
    close_window(&mut app);
    assert!(app.hud_editor.engine_edit_active);

    // end_edit (la salida por ESC) sí lo apaga.
    end_edit(&mut app);
    assert!(!app.hud_editor.engine_edit_active);

    // Un reset global (parada del motor) también lo apaga.
    begin_edit(&mut app, "player", "hud-main");
    assert!(app.hud_editor.engine_edit_active);
    app.handle_engine_event(&json!({ "event": "stopped" }));
    assert!(!app.hud_editor.engine_edit_active);
}

#[test]
fn end_edit_reprobes_the_active_hud_list() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let active_id = app
        .ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .expect("la app siembra una pantalla HUD activa")
        .id
        .clone();

    // Edición de un menú: la caché de elementos queda con esa
    // pantalla, que no es la activa de jugador de los subs.
    begin_edit(
        &mut app,
        "menu",
        rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID,
    );
    app.pending_engine.borrow_mut().clear();

    end_edit(&mut app);

    // Al salir se repide la lista de la pantalla activa (probe).
    assert!(!app.hud_editor.engine_edit_active);
    let pending = app.pending_engine.borrow();
    assert!(
        pending.iter().any(|cmd| {
            cmd["cmd"] == "set_player_ui_edit_mode"
                && cmd["active"] == true
                && cmd["scope"] == "player"
                && cmd["screen_id"] == active_id
        }),
        "pending: {pending:?}"
    );
}

#[test]
fn begin_edit_uses_the_menu_scope_and_name() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let id = rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID;

    begin_edit(&mut app, "menu", id);

    assert_eq!(app.hud_editor.scope, "menu");
    assert_eq!(
        app.hud_editor.name_draft,
        rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_NAME
    );
    let pending = app.pending_engine.borrow();
    assert_eq!(pending[0]["scope"], "menu");
    assert_eq!(pending[0]["screen_id"], id);
}

#[test]
fn hud_elements_preserve_serialized_text_values() {
    let localized = json!({
        "kind": "localized",
        "id": {"namespace": "player_ui", "key": "title"},
        "source": "Título"
    });
    let literal = json!({"kind": "literal", "value": "Jugar"});
    let elements = HudElements::from_event(&json!({
        "scope": "player",
        "screen_id": "main",
        "boxes": [{
            "id": 1,
            "text": localized,
            "text_color": [0.2, 0.4, 0.6, 0.9],
            "font_size": 26.0,
            "z_index": 2,
            "locked": false
        }],
        "buttons": [{
            "id": 2,
            "key": "vsync",
            "script_rhai": "fn on_click() {}",
            "text": literal,
            "shape_type": "rect",
            "round": 4.0,
            "background_color": [0.09, 0.1, 0.14, 1.0],
            "transparency_background": 0.94,
            "text_color": [0.96, 0.97, 1.0, 1.0],
            "transparency_text": 1.0,
            "hover_background_color": null,
            "pressed_background_color": null,
            "hover_text_color": null,
            "pressed_text_color": null,
            "border_color": [0.25, 0.52, 0.92, 1.0],
            "border_weight": 1.4,
            "font_size": 30.0,
            "padding_x": 12.0,
            "padding_y": 12.0,
            "z_index": 3,
            "locked": true
        }]
    }));

    assert_eq!(elements.items.len(), 2);
    assert_eq!(elements.items[0].label, "Título");
    assert!(
        elements.items[0]
            .text_value
            .as_ref()
            .is_some_and(TextValue::is_localized)
    );
    // Color y tamaño de la caja desde el payload de la lista.
    assert_eq!(elements.items[0].text_color, Some([0.2, 0.4, 0.6, 0.9]));
    assert_eq!(elements.items[0].font_size, 26.0);
    assert_eq!(elements.items[1].label, "Jugar");
    assert_eq!(
        elements.items[1]
            .text_value
            .as_ref()
            .and_then(TextValue::as_literal),
        Some("Jugar")
    );
    assert_eq!(elements.items[1].key, "vsync");
    assert_eq!(elements.items[1].script_rhai, "fn on_click() {}");
    // Estados en `null` en el payload: los cuatro a None.
    assert_eq!(elements.items[1].hover_background_color, None);
    assert_eq!(elements.items[1].pressed_background_color, None);
    assert_eq!(elements.items[1].hover_text_color, None);
    assert_eq!(elements.items[1].pressed_text_color, None);
}

#[test]
fn hud_props_preserve_localized_text_and_wrap_plain_text_for_literals() {
    let element = HudElement {
        kind: HudElementKind::Text,
        id: 7,
        key: String::new(),
        script_rhai: String::new(),
        label: "Título".into(),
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
    };
    let localized = json!({
        "kind": "localized",
        "id": {"namespace": "player_ui", "key": "title"},
        "source": "Título"
    });
    let command = hud_element_props_command(&element, json!({"text": localized, "locked": true}));
    assert_eq!(command["text"], localized);
    assert_eq!(command["locked"], true);

    let command = hud_element_props_command(&element, json!({"text": "Texto"}));
    assert_eq!(
        command["text"],
        json!({"kind": "literal", "value": "Texto"})
    );

    let localized_value: TextValue = serde_json::from_value(localized).unwrap();
    let mut localized_element = element.clone();
    localized_element.text_value = Some(localized_value.clone());
    let command = hud_element_props_command(
        &localized_element,
        json!({"text": "Texto plano", "locked": true}),
    );
    assert_eq!(command["text"], json!(localized_value));
    assert_eq!(command["locked"], true);

    let mut literal_element = element;
    literal_element.text_value = Some(TextValue::literal("Jugar"));
    let command = hud_element_props_command(
        &literal_element,
        json!({"animation": "fade_in", "preview_animation": "enter"}),
    );
    assert_eq!(command["animation"], "fade_in");
    assert_eq!(command["preview_animation"], "enter");
    let command = hud_element_props_command(
        &literal_element,
        json!({"exit_animation": "fade_out", "preview_animation": "exit"}),
    );
    assert_eq!(command["exit_animation"], "fade_out");
    assert_eq!(command["preview_animation"], "exit");
    let command = hud_element_props_command(&literal_element, json!({"text": "Texto"}));
    assert_eq!(
        command["text"],
        json!({"kind": "literal", "value": "Texto"})
    );
}

#[test]
fn hud_elements_preserve_button_and_text_styles_from_list_payload() {
    let elements = HudElements::from_event(&json!({
        "scope": "player",
        "screen_id": "main",
        "boxes": [{
            "id": 1,
            "font_path": "fonts/default.ttf",
            "font_name": "Default",
            "text": {"kind": "literal", "value": "Hola"},
            "text_color": [0.85, 0.15, 0.3, 1.0],
            "font_size": 34.0,
            "z_index": 1,
            "locked": false
        }],
        "buttons": [{
            "id": 2,
            "key": "play",
            "text": {"kind": "literal", "value": "Jugar"},
            "shape_type": "diamond",
            "round": 6.0,
            "background_color": [0.1, 0.2, 0.3, 0.9],
            "texture_path": "textures/btn.png",
            "transparency_background": 0.8,
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "transparency_text": 0.5,
            "hover_background_color": [0.1, 0.2, 0.3, 0.4],
            "pressed_background_color": [0.5, 0.6, 0.7, 0.8],
            "hover_text_color": [0.9, 0.9, 0.9, 1.0],
            "pressed_text_color": null,
            "font_path": "fonts/default.ttf",
            "font_name": "Default",
            "font_size": 42.0,
            "padding_x": 20.0,
            "padding_y": 14.0,
            "border_color": [0.25, 0.52, 0.92, 1.0],
            "border_weight": 2.0,
            "z_index": 2,
            "locked": false
        }],
        "text_inputs": [{
            "id": 3,
            "key": "player_name",
            "visible": false,
            "text": {"kind": "literal", "value": "Ana"},
            "placeholder": "Name",
            "max_length": 12,
            "read_only": true,
            "font_size": 28.0,
            "padding_x": 8.0,
            "padding_y": 6.0,
            "z_index": 3,
            "locked": true
        }],
        "ranges": [{
            "id": 4,
            "key": "volume",
            "value": 40.0,
            "min": 0.0,
            "max": 100.0,
            "step": 5.0,
            "z_index": 4,
            "locked": false
        }],
        "selects": [{
            "id": 5,
            "key": "quality",
            "options": ["Low", "High"],
            "selected": 1,
            "font_path": "fonts/default.ttf",
            "font_name": "Default",
            "font_size": 24.0,
            "padding_x": 6.0,
            "padding_y": 5.0,
            "z_index": 5,
            "locked": false
        }],
        "radios": [{
            "id": 6,
            "key": "mode",
            "options": ["A", "B"],
            "selected": 0,
            "font_path": "fonts/default.ttf",
            "font_name": "Default",
            "font_size": 20.0,
            "padding_x": 4.0,
            "padding_y": 3.0,
            "z_index": 6,
            "locked": false
        }]
    }));

    let text = &elements.items[0];
    assert_eq!(text.font_path, "fonts/default.ttf");
    assert_eq!(text.font_name, "Default");
    assert_eq!(text.text_color, Some([0.85, 0.15, 0.3, 1.0]));
    assert_eq!(text.font_size, 34.0);

    let button = &elements.items[1];
    assert_eq!(button.shape_type, "diamond");
    assert_eq!(button.round, 6.0);
    assert_eq!(button.background_color, Some([0.1, 0.2, 0.3, 0.9]));
    assert_eq!(button.texture_path.as_deref(), Some("textures/btn.png"));
    assert_eq!(button.transparency_background, 0.8);
    assert_eq!(button.text_color, Some([1.0, 1.0, 1.0, 1.0]));
    assert_eq!(button.transparency_text, 0.5);
    // Estados desde el payload; `pressed_text_color` en null = None.
    assert_eq!(button.hover_background_color, Some([0.1, 0.2, 0.3, 0.4]));
    assert_eq!(button.pressed_background_color, Some([0.5, 0.6, 0.7, 0.8]));
    assert_eq!(button.hover_text_color, Some([0.9, 0.9, 0.9, 1.0]));
    assert_eq!(button.pressed_text_color, None);
    assert_eq!(button.font_path, "fonts/default.ttf");
    assert_eq!(button.font_name, "Default");
    assert_eq!(button.font_size, 42.0);
    assert_eq!(button.padding_x, 20.0);
    assert_eq!(button.padding_y, 14.0);
    assert_eq!(button.border_color, Some([0.25, 0.52, 0.92, 1.0]));
    assert_eq!(button.border_weight, 2.0);

    let input = elements
        .items
        .iter()
        .find(|e| e.kind == HudElementKind::TextInput)
        .expect("text input desde el payload");
    assert_eq!(input.key, "player_name");
    assert_eq!(input.placeholder, "Name");
    assert_eq!(input.max_length, 12);
    assert!(input.read_only);
    assert_eq!(input.font_size, 28.0);
    assert_eq!(input.padding_x, 8.0);
    assert_eq!(input.padding_y, 6.0);

    let range = elements
        .items
        .iter()
        .find(|e| e.kind == HudElementKind::Range)
        .expect("range desde el payload");
    assert_eq!(range.key, "volume");
    assert_eq!(
        (
            range.range_value,
            range.range_min,
            range.range_max,
            range.range_step
        ),
        (40.0, 0.0, 100.0, 5.0)
    );

    let select = elements
        .items
        .iter()
        .find(|e| e.kind == HudElementKind::Select)
        .expect("select desde el payload");
    assert_eq!(select.options, ["Low", "High"]);
    assert_eq!(select.selected_index, 1);
    assert_eq!(select.font_size, 24.0);
    assert_eq!(select.padding_x, 6.0);
    assert_eq!(select.padding_y, 5.0);

    let radio = elements
        .items
        .iter()
        .find(|e| e.kind == HudElementKind::Radio)
        .expect("radio desde el payload");
    assert_eq!(radio.options, ["A", "B"]);
    assert_eq!(radio.selected_index, 0);
    assert_eq!(radio.font_size, 20.0);
    assert_eq!(radio.padding_x, 4.0);
    assert_eq!(radio.padding_y, 3.0);
}

#[test]
fn hud_elements_parse_enter_and_exit_animations_for_every_kind() {
    let anim = json!({
        "animation": "slide_in_from_bottom",
        "animation_duration": 0.7,
        "animation_delay": 0.1,
        "animation_loop": true,
        "exit_animation": "fade_out",
        "exit_animation_duration": 0.4,
        "exit_animation_delay": 0.05,
        "exit_animation_loop": true
    });
    let with_anim = |mut item: Value| {
        let obj = item.as_object_mut().expect("objeto");
        for (key, value) in anim.as_object().expect("anim objeto") {
            obj.insert(key.clone(), value.clone());
        }
        item
    };
    let elements = HudElements::from_event(&json!({
        "scope": "player",
        "screen_id": "main",
        "boxes": [with_anim(json!({
            "id": 1,
            "text": {"kind": "literal", "value": "Hola"},
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "font_size": 24.0,
            "z_index": 1,
            "locked": false
        }))],
        "buttons": [with_anim(json!({
            "id": 2,
            "key": "play",
            "text": {"kind": "literal", "value": "Jugar"},
            "shape_type": "rect",
            "round": 4.0,
            "background_color": [0.1, 0.2, 0.3, 0.9],
            "transparency_background": 0.9,
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "transparency_text": 1.0,
            "font_path": "",
            "font_name": "",
            "border_color": [0.25, 0.52, 0.92, 1.0],
            "border_weight": 1.4,
            "font_size": 30.0,
            "padding_x": 12.0,
            "padding_y": 12.0,
            "z_index": 2,
            "locked": false
        }))],
        "images": [with_anim(json!({
            "id": 3,
            "image_name": "Icon",
            "z_index": 3,
            "locked": false
        }))],
        "objects": [with_anim(json!({
            "id": 4,
            "fill_color": [0.2, 0.3, 0.4, 1.0],
            "z_index": 4,
            "locked": false
        }))],
        "text_inputs": [with_anim(json!({
            "id": 5,
            "key": "name",
            "visible": true,
            "text": {"kind": "literal", "value": "Ana"},
            "placeholder": "Name",
            "max_length": 12,
            "read_only": false,
            "font_path": "",
            "font_name": "",
            "font_size": 28.0,
            "padding_x": 8.0,
            "padding_y": 6.0,
            "z_index": 5,
            "locked": false
        }))],
        "ranges": [with_anim(json!({
            "id": 6,
            "key": "volume",
            "visible": true,
            "value": 40.0,
            "min": 0.0,
            "max": 100.0,
            "step": 5.0,
            "z_index": 6,
            "locked": false
        }))],
        "selects": [with_anim(json!({
            "id": 7,
            "key": "quality",
            "visible": true,
            "options": ["Low", "High"],
            "selected": 0,
            "font_path": "",
            "font_name": "",
            "font_size": 24.0,
            "padding_x": 6.0,
            "padding_y": 5.0,
            "z_index": 7,
            "locked": false
        }))],
        "radios": [with_anim(json!({
            "id": 8,
            "key": "mode",
            "visible": true,
            "options": ["A", "B"],
            "selected": 0,
            "font_path": "",
            "font_name": "",
            "font_size": 20.0,
            "padding_x": 4.0,
            "padding_y": 3.0,
            "z_index": 8,
            "locked": false
        }))],
        "life_bars": [with_anim(json!({
            "id": 9,
            "key": "life",
            "visible": true,
            "script_rhai": "",
            "active": true,
            "max_health": 100.0,
            "current_health": 100.0,
            "show_text": true,
            "background_color": [0.09, 0.1, 0.14, 1.0],
            "transparency_background": 1.0,
            "fill_color": [0.16, 0.75, 0.35, 1.0],
            "transparency_fill": 1.0,
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "transparency_text": 1.0,
            "border_color": [0.25, 0.52, 0.92, 1.0],
            "border_weight": 1.4,
            "round": 4.0,
            "font_path": "",
            "font_name": "",
            "font_size": 30.0,
            "z_index": 9,
            "locked": false
        }))]
    }));

    assert_eq!(elements.items.len(), 9);
    for element in &elements.items {
        assert_eq!(
            element.animation,
            HudElementAnimation::SlideInFromBottom,
            "{:?}",
            element.kind
        );
        assert_eq!(element.animation_duration, 0.7);
        assert_eq!(element.animation_delay, 0.1);
        assert!(element.animation_loop);
        assert_eq!(
            element.exit_animation,
            HudElementAnimation::FadeOut,
            "{:?}",
            element.kind
        );
        assert_eq!(element.exit_animation_duration, 0.4);
        assert_eq!(element.exit_animation_delay, 0.05);
        assert!(element.exit_animation_loop);
    }
}
