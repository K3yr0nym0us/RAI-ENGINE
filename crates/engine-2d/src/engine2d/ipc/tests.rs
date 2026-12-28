use rai_engine_core::i18n::{LocalizedText, TextId, TextValue};
use serde_json::json;

use super::{
    EngineEvent, PlayerUiButtonListItem, PlayerUiLifeBarListItem, PlayerUiTextBoxListItem,
    ProjectLoaded2dEvent, ProjectLoaded2dWorld, SavePlayerUiButtonSnapshot,
    SavePlayerUiRangeSnapshot, SavePlayerUiTextBoxSnapshot, SavePlayerUiTextInputSnapshot,
};

#[test]
fn project_loaded_2d_exposes_both_runtime_locales_without_legacy_language() {
    let event = ProjectLoaded2dEvent {
        event: "project_loaded_2d",
        activeSceneId: 1,
        sceneName: "Scene-01".to_owned(),
        entityCount: 0,
        scenes: Vec::new(),
        activeLanguage: "es".to_owned(),
        formattingLocale: "es-MX".to_owned(),
        sprites: Vec::new(),
        sounds: Vec::new(),
        fonts: Vec::new(),
        backgrounds: Vec::new(),
        hudImages: Vec::new(),
        playerUiScreens: Vec::new(),
        menuUiScreens: Vec::new(),
        blueprints: serde_json::json!([]),
        world: ProjectLoaded2dWorld {
            worldWidth: 10.0,
            worldHeight: 10.0,
            worldDepth: None,
            gridVisible: false,
            gridCellSize: 1.0,
            gravity: None,
            targetFps: 0.0,
        },
        backgroundPath: None,
        camera2d: None,
    };

    let value = serde_json::to_value(event).expect("project_loaded_2d must serialize");
    assert_eq!(value["activeLanguage"], "es");
    assert_eq!(value["formattingLocale"], "es-MX");
    assert!(value.get("language").is_none());
}

#[test]
fn preview_state_event_uses_the_editor_protocol_name() {
    let value = serde_json::to_value(EngineEvent::PreviewPlayingChanged { playing: false })
        .expect("PreviewPlayingChanged debe serializar");
    assert_eq!(value["event"], "preview_playing_changed");
    assert_eq!(value["playing"], false);
}

#[test]
fn locale_changed_event_uses_active_and_formatting_locale_names() {
    let value = serde_json::to_value(EngineEvent::LocaleChanged {
        language: "es".to_owned(),
        locale: "es-MX".to_owned(),
        epoch: 7,
    })
    .expect("LocaleChanged debe serializar");

    assert_eq!(
        value,
        json!({
            "event": "locale_changed",
            "activeLanguage": "es",
            "formattingLocale": "es-MX",
            "epoch": 7,
        })
    );
}

#[test]
fn snap_hint_event_uses_the_editor_protocol_name() {
    let value = serde_json::to_value(EngineEvent::SnapHintChanged { visible: true })
        .expect("SnapHintChanged debe serializar");
    assert_eq!(value["event"], "snap_hint_changed");
    assert_eq!(value["visible"], true);
}

#[test]
fn hud_snapshot_text_values_roundtrip_without_legacy_fields() {
    let localized = TextValue::Localized(LocalizedText::new(
        TextId::new("player_ui", "title"),
        "Título",
    ));
    let text_box = SavePlayerUiTextBoxSnapshot {
        scope: "player".into(),
        screen_id: "main".into(),
        id: 1,
        font_path: "fonts/default.ttf".into(),
        font_name: "Default".into(),
        text: localized.clone(),
        text_color: [0.15, 0.25, 0.35, 0.85],
        font_size: 24.0,
        center_x: 0.0,
        center_y: 0.0,
        width: 0.4,
        height: 0.1,
        source_aspect: 7.111_111,
        z_index: 1,
        locked: false,
        animations: Default::default(),
    };
    let button = SavePlayerUiButtonSnapshot {
        scope: "player".into(),
        screen_id: "main".into(),
        id: 2,
        label: "play".into(),
        role: String::new(),
        visible: true,
        script_rhai: String::new(),
        shape_type: "rect".into(),
        round: 4.0,
        background_color: [0.0, 0.0, 0.0, 1.0],
        texture_path: None,
        transparency_background: 1.0,
        text: TextValue::literal("Jugar"),
        text_color: [1.0, 1.0, 1.0, 1.0],
        transparency_text: 1.0,
        font_path: "fonts/default.ttf".into(),
        font_name: "Default".into(),
        border_color: [1.0, 1.0, 1.0, 1.0],
        border_weight: 1.0,
        center_x: 0.0,
        center_y: 0.0,
        width: 0.2,
        height: 0.1,
        source_aspect: Some(2.0),
        z_index: 2,
        locked: false,
        animations: Default::default(),
        hover_background_color: Some([0.1, 0.2, 0.3, 0.4]),
        pressed_background_color: None,
        hover_text_color: None,
        pressed_text_color: Some([1.0, 1.0, 1.0, 1.0]),
        hover_sound: String::new(),
        select_sound: String::new(),
        font_size: 36.0,
        padding_x: 16.0,
        padding_y: 10.0,
    };

    let box_json = serde_json::to_value(&text_box).unwrap();
    assert_eq!(box_json["text"], serde_json::to_value(&localized).unwrap());
    // Color/tamaño de la caja: siempre presentes en el snapshot (sin
    // defaults de rescate).
    assert_eq!(
        box_json["text_color"],
        serde_json::to_value([0.15f32, 0.25, 0.35, 0.85]).unwrap()
    );
    assert_eq!(box_json["font_size"], 24.0);
    assert!((box_json["source_aspect"].as_f64().unwrap() - 7.111_111).abs() < 1e-4);
    assert!(box_json.get("version").is_none());
    assert!(box_json["text"].get("textKey").is_none());
    let decoded_box: SavePlayerUiTextBoxSnapshot =
        serde_json::from_value(box_json.clone()).unwrap();
    assert_eq!(decoded_box.text, localized);
    assert_eq!(decoded_box.text_color, [0.15, 0.25, 0.35, 0.85]);
    assert_eq!(decoded_box.font_size, 24.0);
    assert_eq!(serde_json::to_value(decoded_box).unwrap(), box_json);

    let button_json = serde_json::to_value(&button).unwrap();
    assert_eq!(
        button_json["text"],
        json!({"kind": "literal", "value": "Jugar"})
    );
    assert!(button_json.get("version").is_none());
    assert!(button_json["text"].get("textKey").is_none());
    // Contrato actual: estados y métricas de fuente siempre presentes
    // (`None` de estado serializa como `null`, nunca se omite la clave).
    assert_eq!(
        button_json["pressed_background_color"],
        serde_json::Value::Null
    );
    assert_eq!(button_json["hover_text_color"], serde_json::Value::Null);
    assert_eq!(button_json["font_size"], 36.0);
    assert_eq!(button_json["padding_x"], 16.0);
    assert_eq!(button_json["padding_y"], 10.0);
    let decoded_button: SavePlayerUiButtonSnapshot =
        serde_json::from_value(button_json.clone()).unwrap();
    assert_eq!(decoded_button.text, TextValue::literal("Jugar"));
    assert_eq!(serde_json::to_value(decoded_button).unwrap(), button_json);
}

#[test]
fn common_snapshot_roundtrip() {
    let input = SavePlayerUiTextInputSnapshot {
        scope: "player".into(),
        screen_id: "main".into(),
        id: 3,
        label: "player_name".into(),
        visible: true,
        text: TextValue::literal("Ana"),
        placeholder: "Name".into(),
        max_length: 12,
        read_only: false,
        font_path: String::new(),
        font_name: String::new(),
        font_size: 28.0,
        padding_x: 8.0,
        padding_y: 8.0,
        center_x: 0.0,
        center_y: 0.0,
        width: 0.36,
        height: 0.09,
        source_aspect: Some(4.0),
        z_index: 3,
        locked: false,
        animations: Default::default(),
    };
    let value = serde_json::to_value(&input).unwrap();
    let decoded: SavePlayerUiTextInputSnapshot = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), value);

    let range = SavePlayerUiRangeSnapshot {
        scope: "player".into(),
        screen_id: "main".into(),
        id: 4,
        label: "volume".into(),
        visible: true,
        value: 40.0,
        min: 0.0,
        max: 100.0,
        step: 5.0,
        center_x: 0.0,
        center_y: 0.0,
        width: 0.36,
        height: 0.09,
        source_aspect: Some(4.0),
        z_index: 4,
        locked: false,
        animations: Default::default(),
    };
    let value = serde_json::to_value(&range).unwrap();
    let decoded: SavePlayerUiRangeSnapshot = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), value);
}

#[test]
fn hud_ipc_lists_and_text_updates_serialize_text_values() {
    let localized = TextValue::Localized(LocalizedText::new(
        TextId::new("player_ui", "title"),
        "Título",
    ));
    let event = EngineEvent::PlayerUiTextBoxesList {
        scope: "player".into(),
        screen_id: "main".into(),
        boxes: vec![PlayerUiTextBoxListItem {
            id: 1,
            font_path: "fonts/default.ttf".into(),
            font_name: "Default".into(),
            text: localized.clone(),
            text_color: [0.15, 0.25, 0.35, 0.85],
            font_size: 24.0,
            z_index: 1,
            locked: false,
            animations: Default::default(),
        }],
        buttons: vec![PlayerUiButtonListItem {
            id: 2,
            label: "play".into(),
            role: String::new(),
            script_rhai: String::new(),
            visible: true,
            text: TextValue::literal("Jugar"),
            shape_type: "rect".into(),
            round: 4.0,
            background_color: [0.09, 0.1, 0.14, 1.0],
            texture_path: None,
            transparency_background: 0.94,
            text_color: [0.96, 0.97, 1.0, 1.0],
            transparency_text: 1.0,
            font_path: "fonts/default.ttf".into(),
            font_name: "Default".into(),
            border_color: [0.25, 0.52, 0.92, 1.0],
            border_weight: 1.4,
            hover_background_color: Some([0.1, 0.2, 0.3, 0.4]),
            pressed_background_color: Some([0.5, 0.6, 0.7, 0.8]),
            hover_text_color: None,
            pressed_text_color: None,
            hover_sound: String::new(),
            select_sound: String::new(),
            font_size: 36.0,
            padding_x: 16.0,
            padding_y: 16.0,
            z_index: 2,
            locked: false,
            animations: Default::default(),
        }],
        images: Vec::new(),
        objects: Vec::new(),
        text_inputs: Vec::new(),
        ranges: Vec::new(),
        selects: Vec::new(),
        radios: Vec::new(),
        life_bars: vec![PlayerUiLifeBarListItem {
            id: 3,
            label: "life_3".into(),
            visible: true,
            script_rhai: String::new(),
            show_text: true,
            background_color: [0.09, 0.1, 0.14, 1.0],
            transparency_background: 1.0,
            fill_color: [0.16, 0.75, 0.35, 1.0],
            transparency_fill: 1.0,
            text_color: [1.0, 1.0, 1.0, 1.0],
            transparency_text: 1.0,
            border_color: [0.25, 0.52, 0.92, 1.0],
            border_weight: 1.4,
            round: 4.0,
            font_path: String::new(),
            font_name: "Default".into(),
            font_size: 30.0,
            z_index: 3,
            locked: false,
            animations: Default::default(),
        }],
    };
    let value = serde_json::to_value(event).unwrap();
    assert_eq!(
        value["boxes"][0]["text"],
        serde_json::to_value(localized).unwrap()
    );
    assert_eq!(
        value["buttons"][0]["text"],
        json!({"kind": "literal", "value": "Jugar"})
    );
    assert_eq!(value["boxes"][0]["font_path"], "fonts/default.ttf");
    assert_eq!(
        value["boxes"][0]["text_color"],
        serde_json::to_value([0.15f32, 0.25, 0.35, 0.85]).unwrap()
    );
    assert_eq!(value["boxes"][0]["font_size"], 24.0);
    assert_eq!(value["life_bars"][0]["label"], "life_3");
    assert_eq!(value["buttons"][0]["shape_type"], "rect");
    assert_eq!(value["buttons"][0]["round"], 4.0);
    assert_eq!(
        value["buttons"][0]["background_color"],
        serde_json::to_value([0.09f32, 0.1, 0.14, 1.0]).unwrap()
    );
    assert_eq!(
        value["buttons"][0]["transparency_background"],
        serde_json::to_value(0.94f32).unwrap()
    );
    assert_eq!(value["buttons"][0]["font_path"], "fonts/default.ttf");

    let update = serde_json::to_value(EngineEvent::PlayerUiTextBoxUpdated {
        id: 1,
        text: TextValue::literal("Texto editado"),
    })
    .unwrap();
    assert_eq!(
        update["text"],
        json!({"kind": "literal", "value": "Texto editado"})
    );
}
