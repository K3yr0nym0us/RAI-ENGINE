use rai_engine_core::i18n::{LocalizedText, TextId, TextValue};
use serde_json::json;

use super::{
    PlayerUiButtonListItem, PlayerUiTextBoxListItem, ProjectLoaded3dEvent, ProjectLoaded3dWorld,
    SavePlayerUiButtonSnapshot, SavePlayerUiRangeSnapshot, SavePlayerUiTextBoxSnapshot,
    SavePlayerUiTextInputSnapshot,
};

fn world() -> ProjectLoaded3dWorld {
    ProjectLoaded3dWorld {
        worldWidth: 10.0,
        worldHeight: 10.0,
        worldDepth: None,
        worldRadius: None,
        worldCenterX: 0.0,
        worldCenterZ: 0.0,
        gridVisible: false,
        gridCellSize: 1.0,
        gravity: None,
        targetFps: 0.0,
        lightAmbient: None,
        lightIntensity: None,
        shadowDarkness: None,
        sunCycleEnabled: None,
        sunHidden: None,
        sunRiseCardinal: None,
        sunCycleDay: None,
        sunCycleNight: None,
        sunCyclePhase: None,
        graphicsTextureTier: None,
        reflectionTier: None,
        reflectionMode: None,
        rtTier: None,
        reflectionProbes: None,
        shadowTier: None,
        msaaTier: None,
        ssaaTier: None,
        taaEnabled: None,
        taaBlend: None,
        taaJitterScale: None,
        lodEnabled: None,
        lod1Distance: None,
        lod2Distance: None,
    }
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
fn project_loaded_3d_exposes_both_runtime_locales_without_legacy_language() {
    let event = ProjectLoaded3dEvent {
        event: "project_loaded_3d",
        activeSceneId: 1,
        sceneName: "Scene-01".to_owned(),
        entityCount: 0,
        scenes: Vec::new(),
        activeLanguage: "es".to_owned(),
        formattingLocale: "es-MX".to_owned(),
        models: Vec::new(),
        sounds: Vec::new(),
        fonts: Vec::new(),
        backgrounds: Vec::new(),
        hud_images: Vec::new(),
        blueprints: serde_json::json!([]),
        world: world(),
        player: None,
        config_camera: None,
        playerUiScreens: Vec::new(),
        menuUiScreens: Vec::new(),
    };

    let value = serde_json::to_value(event).expect("project_loaded_3d must serialize");
    assert_eq!(value["activeLanguage"], "es");
    assert_eq!(value["formattingLocale"], "es-MX");
    assert!(value.get("language").is_none());
}

#[test]
fn hud_snapshot_and_list_text_values_roundtrip_without_legacy_fields() {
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
        pressed_background_color: Some([0.5, 0.6, 0.7, 0.8]),
        hover_text_color: Some([0.9, 0.9, 0.9, 1.0]),
        pressed_text_color: None,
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
    assert_eq!(decoded_box.text, localized.clone());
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
    assert_eq!(button_json["pressed_text_color"], serde_json::Value::Null);
    assert_eq!(button_json["font_size"], 36.0);
    assert_eq!(button_json["padding_x"], 16.0);
    assert_eq!(button_json["padding_y"], 10.0);
    let decoded_button: SavePlayerUiButtonSnapshot =
        serde_json::from_value(button_json.clone()).unwrap();
    assert_eq!(decoded_button.text, TextValue::literal("Jugar"));
    assert_eq!(serde_json::to_value(decoded_button).unwrap(), button_json);

    let box_item = serde_json::to_value(PlayerUiTextBoxListItem {
        id: 1,
        font_path: "fonts/default.ttf".into(),
        font_name: "Default".into(),
        text: localized,
        text_color: [0.15, 0.25, 0.35, 0.85],
        font_size: 24.0,
        z_index: 1,
        locked: false,
        animations: Default::default(),
    })
    .unwrap();
    assert_eq!(
        box_item["text_color"],
        serde_json::to_value([0.15f32, 0.25, 0.35, 0.85]).unwrap()
    );
    assert_eq!(box_item["font_size"], 24.0);
    assert_eq!(
        box_item["text"],
        json!({
            "kind": "localized",
            "id": {"namespace": "player_ui", "key": "title"},
            "source": "Título"
        })
    );
    let button_item = serde_json::to_value(PlayerUiButtonListItem {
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
        pressed_background_color: None,
        hover_text_color: Some([0.9, 0.9, 0.9, 1.0]),
        pressed_text_color: Some([1.0, 1.0, 1.0, 1.0]),
        hover_sound: String::new(),
        select_sound: String::new(),
        font_size: 36.0,
        padding_x: 16.0,
        padding_y: 16.0,
        z_index: 2,
        locked: false,
        animations: Default::default(),
    })
    .unwrap();
    assert_eq!(
        button_item["hover_background_color"],
        serde_json::to_value([0.1f32, 0.2, 0.3, 0.4]).unwrap()
    );
    // Sin estado: la clave va siempre, en `null`.
    assert_eq!(
        button_item.get("pressed_background_color"),
        Some(&serde_json::Value::Null)
    );
    assert_eq!(
        button_item["pressed_text_color"],
        serde_json::to_value([1.0f32, 1.0, 1.0, 1.0]).unwrap()
    );
    assert_eq!(
        button_item["text"],
        json!({"kind": "literal", "value": "Jugar"})
    );
    assert_eq!(box_item["font_path"], "fonts/default.ttf");
    assert_eq!(button_item["shape_type"], "rect");
    assert_eq!(button_item["round"], 4.0);
    assert_eq!(
        button_item["background_color"],
        serde_json::to_value([0.09f32, 0.1, 0.14, 1.0]).unwrap()
    );
    assert_eq!(
        button_item["transparency_background"],
        serde_json::to_value(0.94f32).unwrap()
    );
    assert_eq!(button_item["font_path"], "fonts/default.ttf");
}

#[test]
fn hud_snapshot_animation_loads_as_enter_and_exit_fields_roundtrip_flat() {
    // Solo con `animation` (sin `exit_*`): se
    // carga como animación de ENTRADA y la salida queda en None.
    let enter_only = serde_json::from_value::<SavePlayerUiButtonSnapshot>(json!({
        "scope": "player",
        "screen_id": "main",
        "id": 2,
        "key": "play",
        "visible": true,
        "script_rhai": "",
        "type": "rect",
        "round": 4.0,
        "background_color": [0.0, 0.0, 0.0, 1.0],
        "texture_path": null,
        "transparency_background": 1.0,
        "text": {"kind": "literal", "value": "Jugar"},
        "text_color": [1.0, 1.0, 1.0, 1.0],
        "transparency_text": 1.0,
        "font_path": "",
        "font_name": "",
        "border_color": [1.0, 1.0, 1.0, 1.0],
        "border_weight": 1.0,
        "center_x": 0.0,
        "center_y": 0.0,
        "width": 0.2,
        "height": 0.1,
        "source_aspect": 2.0,
        "z_index": 2,
        "locked": false,
        "hover_background_color": null,
        "pressed_background_color": null,
        "hover_text_color": null,
        "pressed_text_color": null,
        "font_size": 30.0,
        "padding_x": 12.0,
        "padding_y": 12.0,
        "animation": "slide_in_from_bottom",
        "animation_duration": 1.1,
        "animation_delay": 0.2,
        "animation_loop": false,
        "exit_animation": "none",
        "exit_animation_duration": 0.6,
        "exit_animation_delay": 0.0,
        "exit_animation_loop": false
    }))
    .expect("button snapshot must load");
    assert_eq!(
        enter_only.animations.animation,
        rai_engine_core::player_ui::HudElementAnimation::SlideInFromBottom
    );
    assert_eq!(
        enter_only.animations.exit_animation,
        rai_engine_core::player_ui::HudElementAnimation::None
    );

    let mut with_exit = enter_only.clone();
    with_exit.animations.exit_animation = rai_engine_core::player_ui::HudElementAnimation::FadeOut;
    with_exit.animations.exit_animation_duration = 0.5;
    with_exit.animations.exit_animation_delay = 0.25;
    with_exit.animations.exit_animation_loop = true;
    let value = serde_json::to_value(&with_exit).unwrap();
    // Campos planos: mismo contrato JSON que el editor y los saves.
    assert_eq!(value["animation"], "slide_in_from_bottom");
    assert_eq!(value["exit_animation"], "fade_out");
    assert_eq!(value["exit_animation_duration"], 0.5);
    assert_eq!(value["exit_animation_delay"], 0.25);
    assert_eq!(value["exit_animation_loop"], true);
    let roundtrip: SavePlayerUiButtonSnapshot =
        serde_json::from_value(value).expect("exit fields must roundtrip");
    assert_eq!(roundtrip.animations, with_exit.animations);
}
