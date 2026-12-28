use serde::Deserialize;

use crate::i18n::TextValue;
use crate::ipc::types::{
    AddPlayerUiButtonPayload, AnimScriptData, AnimationFrameData, ControlBindingsData,
    EntityRestoreAnimation, EntityRestorePhysics, EntityRestoreScript, EntityRestoreTransform,
    ItemDefinition, PlayerUiScreenInfo,
};
use crate::player_ui::{HudAnimationDirection, HudElementAnimation};

fn default_clip_loop() -> bool {
    true
}

/// Color de estado de botón: distingue «campo ausente» (sin cambio, vía
/// `default`) de «campo presente en `null`» (limpiar el estado, `Some(None)`)
/// y de un array RGBA (`Some(Some(..))`). Un `Option<Option<_>>` plano
/// colapsaría `null` y ausente en el mismo `None` exterior.
fn deserialize_optional_state_color<'de, D>(
    deserializer: D,
) -> Result<Option<Option<[f32; 4]>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let color = Option::<[f32; 4]>::deserialize(deserializer)?;
    Ok(Some(color))
}

/// Comandos IPC presentes en los motores 2D y 3D (mismo JSON `cmd`).
// La variante de props HUD creció con los elementos comunes; se mantiene
// inline como el resto de variantes (mismo criterio que en los enums de
// comando de cada motor) en vez de boxear un campo de serde.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum EngineCommandCommon {
    Ping,
    Shutdown,
    SetClearColor {
        r: f64,
        g: f64,
        b: f64,
    },
    Resize {
        width: u32,
        height: u32,
    },
    LoadModel {
        path: String,
        #[serde(default)]
        single_instance: Option<bool>,
        #[serde(default)]
        entity_category: Option<String>,
        #[serde(default)]
        kind: Option<String>,
    },
    ReplaceEntityModel {
        id: u32,
        model_id: String,
    },
    SetTransform {
        id: u32,
        #[serde(default)]
        position: Option<[f32; 3]>,
        #[serde(default)]
        position_axis: Option<AxisValue>,
        #[serde(default)]
        rotation: Option<[f32; 4]>,
        #[serde(default)]
        scale: Option<[f32; 3]>,
        #[serde(default)]
        scale_axis: Option<AxisValue>,
        #[serde(default)]
        track_undo: Option<bool>,
        #[serde(default)]
        body_rotation_only: Option<bool>,
        #[serde(default)]
        rotation_euler_delta: Option<RotationEulerDelta>,
        #[serde(default)]
        rotation_euler_degrees: Option<[f32; 3]>,
    },
    SetEntityName {
        id: u32,
        name: String,
        #[serde(default)]
        force: bool,
    },
    SetScene {
        scene: String,
        #[serde(default)]
        save_path: Option<String>,
    },
    RemoveEntity {
        id: u32,
    },
    DeselectEntity,
    SetWorldSize {
        width: f32,
        height: f32,
        #[serde(default)]
        depth: Option<f32>,
    },
    SetGravity {
        gravity: f32,
    },
    SetGridVisible {
        visible: bool,
    },
    SetGridCellSize {
        size: f32,
    },
    SetTargetFps {
        fps: u64,
    },
    SetCtrlHeld {
        held: bool,
    },
    SetPhysics {
        id: u32,
        enabled: bool,
        body_type: String,
    },
    SetActiveTool {
        tool: String,
        #[serde(default)]
        preview_path: Option<String>,
        #[serde(default)]
        preview_kind: Option<String>,
        #[serde(default)]
        preview_scale: Option<[f32; 3]>,
        #[serde(default)]
        preview_src_rect: Option<[u32; 4]>,
        #[serde(default)]
        preview_rotation: Option<[f32; 4]>,
        #[serde(default)]
        preview_name: Option<String>,
        #[serde(default)]
        preview_physics_enabled: Option<bool>,
        #[serde(default)]
        preview_physics_type: Option<String>,
        #[serde(default)]
        preview_entity_category: Option<String>,
        #[serde(default)]
        preview_blueprint_id: Option<String>,
        #[serde(default)]
        preview_blueprint: Option<serde_json::Value>,
        /// Colocar una sola entidad y desactivar la herramienta tras el click.
        /// Lo usa «Crear entidad» del sidebar; Quick Build lo deja en `false`
        /// para poder colocar varias instancias de la blueprint activa.
        #[serde(default)]
        preview_place_once: Option<bool>,
        /// `kind` con el que se registra la entidad al colocarla (`character`,
        /// `scenario`, `projectile`, `model`). Quick Build no lo envía y se
        /// mantiene `model`, como hasta ahora.
        #[serde(default)]
        preview_spawn_kind: Option<String>,
        /// Box/shape placement tool config.
        #[serde(default)]
        box_shape: Option<String>,
        #[serde(default)]
        box_width: Option<f32>,
        #[serde(default)]
        box_height: Option<f32>,
        #[serde(default)]
        box_depth: Option<f32>,
        #[serde(default)]
        box_color: Option<[f32; 4]>,
        #[serde(default)]
        box_texture_path: Option<String>,
        #[serde(default)]
        box_texture_repeat: Option<[f32; 2]>,
        #[serde(default)]
        box_steps: Option<u32>,
        #[serde(default)]
        box_collision: Option<bool>,
        #[serde(default)]
        box_snap: Option<bool>,
        #[serde(default)]
        box_yaw_deg: Option<f32>,
        #[serde(default)]
        box_rotation_deg: Option<[f32; 3]>,
        /// 0=X,1=Y,2=Z axis used by Q/E rotation while placing.
        #[serde(default)]
        box_rotation_axis: Option<u8>,
    },
    PlayAudio {
        path: String,
        loop_: bool,
    },
    StopAudio,
    SetAnimation {
        id: u32,
        /// Stable animation id; renaming keeps it.
        animation_id: String,
        /// Display only.
        name: String,
        frames: Vec<AnimationFrameData>,
        fps: u32,
        loop_: bool,
        #[serde(default)]
        flip_horizontal: bool,
        audio_id: Option<String>,
        #[serde(default)]
        logical_w: Option<u32>,
        #[serde(default)]
        logical_h: Option<u32>,
        #[serde(default)]
        scripts: Vec<AnimScriptData>,
        #[serde(default)]
        is_cancelable: bool,
        /// El clip mueve al personaje según el hueso raíz (root motion).
        #[serde(default)]
        root_motion: bool,
    },
    RemoveAnimation {
        id: u32,
        animation_id: String,
    },
    SetDefaultAnimation {
        id: u32,
        animation_id: String,
    },
    PlayAnimation {
        id: u32,
        animation_id: String,
        #[serde(rename = "loop", default = "default_clip_loop")]
        loop_: bool,
    },
    StopAnimation {
        id: u32,
    },
    QueryEntityAnimationPlayState {
        entity_id: u32,
    },
    LoadScript {
        /// Entity that owns the script.
        id: u32,
        /// Stable script id; renaming keeps it and updates `name`.
        script_id: String,
        /// Display only.
        name: String,
        source: String,
    },
    RunControlScript {
        id: u32,
        control_key: String,
        name: String,
        source: String,
    },
    SetControlBindings {
        id: u32,
        bindings: ControlBindingsData,
    },
    UnloadScript {
        id: u32,
    },
    LoadSceneVisualScript {
        scene_id: u32,
        source: String,
    },
    /// Evalúa un snippet Rhai suelto (consola del editor) con la API
    /// `engine.*` global; el resultado vuelve como `RhaiSnippetResult`.
    EvalRhaiSnippet {
        source: String,
    },
    LoadSprite {
        /// Kept when a project is loaded; a new resource gets one.
        #[serde(default)]
        id: Option<String>,
        path: String,
        name: String,
    },
    RemoveSprite {
        id: String,
    },
    GetSpritesList,
    LoadSound {
        /// Kept when a project is loaded; a new sound gets one.
        #[serde(default)]
        id: Option<String>,
        path: String,
        name: String,
    },
    RemoveSound {
        id: String,
    },
    GetSoundsList,
    /// Plays a built-in sound by id.
    PreviewBuiltinSound {
        sound: String,
    },
    LoadFont {
        /// Kept when a project is loaded; a new resource gets one.
        #[serde(default)]
        id: Option<String>,
        path: String,
        name: String,
    },
    RemoveFont {
        id: String,
    },
    GetFontsList,
    LoadHudImage {
        /// Kept when a project is loaded; a new resource gets one.
        #[serde(default)]
        id: Option<String>,
        path: String,
        name: String,
    },
    RemoveHudImage {
        id: String,
    },
    GetHudImagesList,
    LoadBackgroundAsset {
        /// Kept when a project is loaded; a new resource gets one.
        #[serde(default)]
        id: Option<String>,
        path: String,
        name: String,
    },
    RemoveBackgroundAsset {
        id: String,
    },
    /// Reports what draws with a user texture and, with `apply`, clears it.
    PurgeUserTexture {
        folder: String,
        apply: bool,
    },
    GetBackgroundsList,
    SetDebugMode {
        show: bool,
    },
    SetPreviewPlaying {
        playing: bool,
    },
    SetPlayerUiEditMode {
        active: bool,
        #[serde(default)]
        scope: Option<String>,
        #[serde(default)]
        screen_id: Option<String>,
    },
    AddPlayerUiTextBox {
        font_path: String,
    },
    RemovePlayerUiTextBox {
        #[serde(default)]
        id: Option<u32>,
    },
    AddPlayerUiButton {
        #[serde(flatten)]
        payload: AddPlayerUiButtonPayload,
    },
    /// Plantilla HUD editable sobre la pantalla en edición (`"belt"` o
    /// `"inventory"`; ver `player_ui::templates` en el core).
    AddPlayerUiTemplate {
        template: String,
    },
    RemovePlayerUiButton {
        #[serde(default)]
        id: Option<u32>,
    },
    AddPlayerUiTextInput {
        /// Ruta de fuente (`""` = fuente por defecto del motor).
        #[serde(default)]
        font_path: String,
    },
    RemovePlayerUiTextInput {
        #[serde(default)]
        id: Option<u32>,
    },
    AddPlayerUiRange,
    RemovePlayerUiRange {
        #[serde(default)]
        id: Option<u32>,
    },
    AddPlayerUiSelect,
    RemovePlayerUiSelect {
        #[serde(default)]
        id: Option<u32>,
    },
    AddPlayerUiRadioGroup,
    RemovePlayerUiRadioGroup {
        #[serde(default)]
        id: Option<u32>,
    },
    AddPlayerUiLifeBar,
    /// Authored maximum of the global player life (ignored during play).
    SetPlayerMaxLife {
        max_health: f32,
    },
    RemovePlayerUiLifeBar {
        #[serde(default)]
        id: Option<u32>,
    },
    AddPlayerUiImage {
        image_path: String,
    },
    RemovePlayerUiImage {
        #[serde(default)]
        id: Option<u32>,
    },
    SetPlayerUiObjectDraw {
        active: bool,
    },
    RemovePlayerUiObject {
        #[serde(default)]
        id: Option<u32>,
    },
    SetPlayerUiHudElementProps {
        element_kind: String,
        id: u32,
        /// Centre in NDC (screen is -1..1, +y up). Needs edit mode.
        #[serde(default)]
        center: Option<[f32; 2]>,
        /// Width and height in NDC (2 = the whole screen).
        #[serde(default)]
        size: Option<[f32; 2]>,
        #[serde(default)]
        locked: Option<bool>,
        #[serde(default)]
        z_index: Option<i32>,
        #[serde(default)]
        text: Option<TextValue>,
        /// Visibilidad del botón (solo botones).
        #[serde(default)]
        visible: Option<bool>,
        /// Etiqueta opcional del usuario (solo interfaz).
        #[serde(default)]
        label: Option<String>,
        /// Estilo de botón (solo botones): forma, ver `HudElementStyleProps`.
        #[serde(default)]
        shape_type: Option<String>,
        /// Estilo de botón: radio de esquina en píxeles.
        #[serde(default)]
        round: Option<f32>,
        /// Estilo de botón: color de fondo RGBA (el alfa vive en `color[3]`).
        #[serde(default)]
        background_color: Option<[f32; 4]>,
        /// Estilo de botón: color del texto RGBA.
        #[serde(default)]
        text_color: Option<[f32; 4]>,
        /// Estilo de botón: color del borde RGBA.
        #[serde(default)]
        border_color: Option<[f32; 4]>,
        /// Estilo de botón: grosor del borde.
        #[serde(default)]
        border_weight: Option<f32>,
        /// Estilo de botón: ruta de textura (`""` la limpia).
        #[serde(default)]
        texture_path: Option<String>,
        /// Estilo de botón: fondo en hover. Ausente = sin cambio, `null` =
        /// limpiar a «sin estado» (hereda la base), array = fijar el RGBA.
        #[serde(default, deserialize_with = "deserialize_optional_state_color")]
        hover_background_color: Option<Option<[f32; 4]>>,
        /// Estilo de botón: fondo al activar; misma semántica que el hover.
        #[serde(default, deserialize_with = "deserialize_optional_state_color")]
        pressed_background_color: Option<Option<[f32; 4]>>,
        /// Estilo de botón: texto en hover; misma semántica que el hover.
        #[serde(default, deserialize_with = "deserialize_optional_state_color")]
        hover_text_color: Option<Option<[f32; 4]>>,
        /// Estilo de botón: texto al activar; misma semántica que el hover.
        #[serde(default, deserialize_with = "deserialize_optional_state_color")]
        pressed_text_color: Option<Option<[f32; 4]>>,
        #[serde(default)]
        hover_sound: Option<String>,
        #[serde(default)]
        select_sound: Option<String>,
        /// Textos y botones: ruta de fuente registrada.
        #[serde(default)]
        font_path: Option<String>,
        /// Solo botones: tamaño de fuente (px lógicos a 1080p).
        #[serde(default)]
        font_size: Option<f32>,
        /// Solo botones: padding horizontal (px de referencia) por lado.
        #[serde(default)]
        padding_x: Option<f32>,
        /// Solo botones: padding vertical (px de referencia) por lado.
        #[serde(default)]
        padding_y: Option<f32>,
        /// Solo text input: placeholder con el valor vacío.
        #[serde(default)]
        placeholder: Option<String>,
        /// Solo text input: máximo de caracteres (`0` = sin límite).
        #[serde(default)]
        max_length: Option<u32>,
        /// Solo text input: solo lectura en play.
        #[serde(default)]
        read_only: Option<bool>,
        /// Solo range: valor actual.
        #[serde(default)]
        range_value: Option<f32>,
        /// Solo range: mínimo.
        #[serde(default)]
        range_min: Option<f32>,
        /// Solo range: máximo.
        #[serde(default)]
        range_max: Option<f32>,
        /// Solo range: paso (`0` = continuo).
        #[serde(default)]
        range_step: Option<f32>,
        /// Solo select/radio: lista completa de opciones.
        #[serde(default)]
        options: Option<Vec<String>>,
        /// Solo select/radio: índice seleccionado.
        #[serde(default)]
        selected_index: Option<usize>,
        /// Solo life bar: color del relleno RGBA (el alfa vive en `color[3]`).
        #[serde(default)]
        fill_color: Option<[f32; 4]>,
        /// Solo life bar: mostrar el texto `actual/max`.
        #[serde(default)]
        life_show_text: Option<bool>,
        /// Animación de entrada (clave `snake_case`).
        #[serde(default)]
        animation: Option<HudElementAnimation>,
        /// Duración de la animación de entrada en segundos.
        #[serde(default)]
        animation_duration: Option<f32>,
        /// Retraso de la animación de entrada en segundos.
        #[serde(default)]
        animation_delay: Option<f32>,
        /// Repetir la animación de entrada en bucle.
        #[serde(default)]
        animation_loop: Option<bool>,
        /// Animación de salida (al ocultarse/desaparecer el elemento).
        #[serde(default)]
        exit_animation: Option<HudElementAnimation>,
        /// Duración de la animación de salida en segundos.
        #[serde(default)]
        exit_animation_duration: Option<f32>,
        /// Retraso de la animación de salida en segundos.
        #[serde(default)]
        exit_animation_delay: Option<f32>,
        /// Repetir en bucle la animación de salida (igual termina y oculta al
        /// cumplir duración + retraso).
        #[serde(default)]
        exit_animation_loop: Option<bool>,
        /// Preview inmediato en edición tras aplicar los props: reproduce una
        /// vez la animación de entrada o salida elegida para este elemento y
        /// vuelve al estado estable de edición. Solo lo envía el modal al
        /// cambiar el dropdown de animación correspondiente.
        #[serde(default)]
        preview_animation: Option<HudAnimationDirection>,
    },
    /// Script Rhai opcional de una barra de vida (`fn on_life_change(...)`).
    SetPlayerUiLifeBarScript {
        scope: String,
        screen_id: String,
        id: u32,
        source: String,
    },
    /// Script Rhai opcional de un botón del menú (`fn on_click() { ... }`).
    SetPlayerUiButtonScript {
        scope: String,
        screen_id: String,
        id: u32,
        source: String,
    },
    SetPlayerUiObjectStyle {
        id: u32,
        #[serde(default)]
        fill_color: Option<[f32; 4]>,
        #[serde(default)]
        texture_path: Option<String>,
        #[serde(default)]
        clear_texture: bool,
        #[serde(default)]
        live: bool,
        #[serde(default)]
        skip_undo: bool,
    },
    /// Lists the elements of every screen with their geometry
    /// (answers `player_ui_elements`).
    ListPlayerUiElements,
    SyncPlayerUiScreens {
        screens: Vec<PlayerUiScreenInfo>,
    },
    /// Project item catalog: stable item ids with their display names.
    SetItemCatalog {
        items: Vec<ItemDefinition>,
    },
    /// Catálogo de pantallas UI Menu + scripts Rhai (solo 3D por ahora).
    SyncUiMenus {
        screens: Vec<PlayerUiScreenInfo>,
    },
    /// Catalog of the belts (`belt`) or life bars (`life`).
    SyncUiOverlays {
        kind: String,
        screens: Vec<PlayerUiScreenInfo>,
    },
    /// Active HUD, inventory, belt and life bar of every scene.
    SyncUiSelection {
        scenes: Vec<crate::player_ui::scope::UiSceneSelection>,
    },
    /// Copies a screen and its content into the new catalog entry `screen`.
    DuplicatePlayerUiScreen {
        kind: String,
        source: String,
        screen: PlayerUiScreenInfo,
    },
    Undo,
    Redo,
    ReloadAsset {
        path: String,
    },
    SetLanguage {
        language: String,
    },
    SetFormattingLocale {
        locale: String,
    },
    SetAutosave {
        enabled: bool,
    },
    ExportSaveSnapshot,
    GetDefaultSceneName {
        id: u32,
    },
    ResendAllModelClips,
    ApplyEntityRestore {
        id: u32,
        #[serde(default)]
        name: Option<String>,
        transform: EntityRestoreTransform,
        #[serde(default)]
        physics: Option<EntityRestorePhysics>,
        #[serde(default)]
        animations: Option<Vec<EntityRestoreAnimation>>,
        #[serde(default)]
        scripts: Option<Vec<EntityRestoreScript>>,
        #[serde(default)]
        control_bindings: Option<ControlBindingsData>,
        #[serde(default)]
        omit_scale: bool,
        #[serde(default)]
        skip_transform: bool,
        #[serde(default)]
        apply_initial_animation_frame: Option<bool>,
    },
}

/// Delta de rotación Euler (grados) — usado por `set_transform` en 3D; ignorado en 2D.
#[derive(Debug, Deserialize, Clone)]
pub struct RotationEulerDelta {
    pub axis: u8,
    pub degrees: f32,
}

/// Un eje de posición/escala — usado por `set_transform` en 3D; ignorado en 2D.
#[derive(Debug, Deserialize, Clone)]
pub struct AxisValue {
    pub axis: u8,
    pub value: f32,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::EngineCommandCommon;

    #[test]
    fn set_language_uses_the_language_field_without_a_legacy_alias() {
        let command = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_language",
            "language": "es"
        }))
        .expect("set_language must deserialize");

        assert!(matches!(
            command,
            EngineCommandCommon::SetLanguage { language } if language == "es"
        ));
        assert!(
            serde_json::from_value::<EngineCommandCommon>(json!({
                "cmd": "set_locale",
                "locale": "es"
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<EngineCommandCommon>(json!({
                "cmd": "set_language",
                "locale": "es"
            }))
            .is_err()
        );
    }

    #[test]
    fn hud_props_deserialize_serialized_text_value() {
        let command = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_player_ui_hud_element_props",
            "element_kind": "text",
            "id": 3,
            "text": {
                "kind": "localized",
                "id": {"namespace": "player_ui", "key": "title"},
                "source": "Título"
            }
        }))
        .expect("HUD props must deserialize");

        assert!(matches!(
            command,
            EngineCommandCommon::SetPlayerUiHudElementProps {
                element_kind,
                id,
                text: Some(text),
                ..
            } if element_kind == "text" && id == 3 && text.is_localized()
        ));
    }

    #[test]
    fn hud_props_deserialize_button_style_fields() {
        let command = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_player_ui_hud_element_props",
            "element_kind": "button",
            "id": 5,
            "shape_type": "circle",
            "round": 6.0,
            "background_color": [0.1, 0.2, 0.3, 0.9],
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "border_color": [0.25, 0.52, 0.92, 1.0],
            "border_weight": 1.4,
            "texture_path": "",
            "font_path": "fonts/default.ttf",
            "font_size": 42.0,
            "padding_x": 12.0,
            "padding_y": 9.0
        }))
        .expect("HUD button style props must deserialize");

        assert!(matches!(
            command,
            EngineCommandCommon::SetPlayerUiHudElementProps {
                element_kind,
                id,
                shape_type: Some(shape),
                round: Some(round),
                background_color: Some(background),
                text_color: Some(text),
                border_color: Some(border),
                border_weight: Some(weight),
                texture_path: Some(texture),
                font_path: Some(font),
                font_size: Some(42.0),
                padding_x: Some(12.0),
                padding_y: Some(9.0),
                ..
            } if element_kind == "button"
                && id == 5
                && shape == "circle"
                && round == 6.0
                && background == [0.1, 0.2, 0.3, 0.9]
                && text == [1.0, 1.0, 1.0, 1.0]
                && border == [0.25, 0.52, 0.92, 1.0]
                && weight == 1.4
                && texture.is_empty()
                && font == "fonts/default.ttf"
        ));

        // Props parciales sin campos de estilo: sin cambio en ambos
        // (semántica actual del comando: ausente = sin cambio).
        let old = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_player_ui_hud_element_props",
            "element_kind": "button",
            "id": 5
        }))
        .expect("partial HUD props must deserialize");
        assert!(matches!(
            old,
            EngineCommandCommon::SetPlayerUiHudElementProps {
                font_size: None,
                padding_x: None,
                padding_y: None,
                ..
            }
        ));
    }

    #[test]
    fn hud_props_deserialize_animation_fields() {
        let command = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_player_ui_hud_element_props",
            "element_kind": "image",
            "id": 9,
            "animation": "slide_in_from_bottom",
            "animation_duration": 1.2,
            "animation_delay": 0.25,
            "animation_loop": true
        }))
        .expect("HUD animation props must deserialize");
        assert!(matches!(
            command,
            EngineCommandCommon::SetPlayerUiHudElementProps {
                animation: Some(crate::player_ui::HudElementAnimation::SlideInFromBottom),
                animation_duration: Some(1.2),
                animation_delay: Some(0.25),
                animation_loop: Some(true),
                ..
            }
        ));
    }

    #[test]
    fn hud_props_state_colors_distinguish_absent_null_and_value() {
        // Sin campos de estado: sin cambio en los cuatro (ausente = sin cambio).
        let absent = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_player_ui_hud_element_props",
            "element_kind": "button",
            "id": 5
        }))
        .expect("partial HUD props must deserialize");
        assert!(matches!(
            absent,
            EngineCommandCommon::SetPlayerUiHudElementProps {
                hover_background_color: None,
                pressed_background_color: None,
                hover_text_color: None,
                pressed_text_color: None,
                hover_sound: None,
                select_sound: None,
                ..
            }
        ));

        // `null` explícito: limpiar el estado a «sin color» (Some(None)).
        let cleared = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_player_ui_hud_element_props",
            "element_kind": "button",
            "id": 5,
            "hover_background_color": null,
            "pressed_text_color": null
        }))
        .expect("clearing state colors must deserialize");
        assert!(matches!(
            cleared,
            EngineCommandCommon::SetPlayerUiHudElementProps {
                hover_background_color: Some(None),
                pressed_background_color: None,
                hover_text_color: None,
                pressed_text_color: Some(None),
                ..
            }
        ));

        // Array RGBA: fijar el color de estado.
        let set = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_player_ui_hud_element_props",
            "element_kind": "button",
            "id": 5,
            "hover_background_color": [0.1, 0.2, 0.3, 0.4],
            "pressed_background_color": [0.5, 0.6, 0.7, 0.8],
            "hover_text_color": [0.9, 0.9, 0.9, 1.0],
            "pressed_text_color": [1.0, 1.0, 1.0, 1.0]
        }))
        .expect("setting state colors must deserialize");
        assert!(matches!(
            set,
            EngineCommandCommon::SetPlayerUiHudElementProps {
                hover_background_color: Some(Some(hover_bg)),
                pressed_background_color: Some(Some(pressed_bg)),
                hover_text_color: Some(Some(hover_text)),
                pressed_text_color: Some(Some(pressed_text)),
                ..
            } if hover_bg == [0.1, 0.2, 0.3, 0.4]
                && pressed_bg == [0.5, 0.6, 0.7, 0.8]
                && hover_text == [0.9, 0.9, 0.9, 1.0]
                && pressed_text == [1.0, 1.0, 1.0, 1.0]
        ));
    }

    #[test]
    fn hud_props_deserialize_exit_animation_fields() {
        let command = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_player_ui_hud_element_props",
            "element_kind": "life_bar",
            "id": 12,
            "exit_animation": "fade_out",
            "exit_animation_duration": 0.8,
            "exit_animation_delay": 0.1,
            "exit_animation_loop": true
        }))
        .expect("HUD exit animation props must deserialize");
        assert!(matches!(
            command,
            EngineCommandCommon::SetPlayerUiHudElementProps {
                exit_animation: Some(crate::player_ui::HudElementAnimation::FadeOut),
                exit_animation_duration: Some(0.8),
                exit_animation_delay: Some(0.1),
                exit_animation_loop: Some(true),
                animation: None,
                ..
            }
        ));
    }

    #[test]
    fn hud_props_deserialize_edit_preview_animation_direction() {
        for (phase, expected) in [
            ("enter", crate::player_ui::HudAnimationDirection::Enter),
            ("exit", crate::player_ui::HudAnimationDirection::Exit),
        ] {
            let command = serde_json::from_value::<EngineCommandCommon>(json!({
                "cmd": "set_player_ui_hud_element_props",
                "element_kind": "button",
                "id": 2,
                "animation": "fade_in",
                "preview_animation": phase
            }))
            .expect("preview_animation debe deserializar");
            assert!(matches!(
                command,
                EngineCommandCommon::SetPlayerUiHudElementProps {
                    animation: Some(crate::player_ui::HudElementAnimation::FadeIn),
                    preview_animation: Some(direction),
                    ..
                } if direction == expected
            ));
        }
        let no_preview = serde_json::from_value::<EngineCommandCommon>(json!({
            "cmd": "set_player_ui_hud_element_props",
            "element_kind": "button",
            "id": 2,
            "z_index": 1
        }))
        .expect("props sin preview deben deserializar");
        assert!(matches!(
            no_preview,
            EngineCommandCommon::SetPlayerUiHudElementProps {
                preview_animation: None,
                ..
            }
        ));
    }
}
