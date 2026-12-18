//! HUD Player UI y menú de ejemplo por defecto en plantillas 3D (cámara play character).

use rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID;
use rai_engine_core::i18n::TextValue;

use crate::engine3d::engine::State;
use crate::engine3d::ipc::{
    SavePlayerUiButtonSnapshot, SavePlayerUiObjectSnapshot, SaveUiScreenSnapshot,
};

use super::config::{
    DEFAULT_BUTTON_FONT_SIZE, DEFAULT_LIFE_BACKGROUND_COLOR, DEFAULT_LIFE_BORDER_COLOR,
    DEFAULT_LIFE_FILL_COLOR, DEFAULT_LIFE_MAX_HEALTH, DEFAULT_TEXT_COLOR, HUD_REFERENCE_HEIGHT_PX,
    HUD_REFERENCE_WIDTH_PX, PlayerUiButton, PlayerUiLifeBar, PlayerUiObject,
    default_button_size_ndc, life_bar_key_for_new, migrate_default_life_bar_key,
    source_aspect_from_ndc_rect, source_aspect_from_vertices,
};

const MENU_PANEL_ID: u32 = 3;
const MENU_TITLE_ID: u32 = 4;
const MENU_FIRST_ROW_ID: u32 = 5;
/// Primer id libre tras los reservados de la demo (crosshair 1..2, menú
/// demo 3..11): cinturón e inventario por defecto se asignan desde el
/// asignador global sin reutilizar esos ids.
const FIRST_ID_AFTER_RESERVED_DEMO: u32 = 12;

impl State {
    /// Pantalla HUD + crosshair + barra de vida si el proyecto 3D aún no tiene
    /// Player UI (idempotente); la barra también se garantiza por presencia
    /// en la pantalla por defecto ya existente.
    pub fn ensure_default_3d_player_ui(&mut self) {
        use rai_engine_core::editor_defaults::player_ui::{
            DEFAULT_3D_PLAYER_UI_SCREEN_ID, DEFAULT_3D_PLAYER_UI_SCREEN_NAME,
            DEFAULT_CROSSHAIR_FILL, DEFAULT_CROSSHAIR_H_OBJECT_ID, DEFAULT_CROSSHAIR_V_OBJECT_ID,
            default_crosshair_horizontal_vertices, default_crosshair_vertical_vertices,
        };

        let key = format!("player:{DEFAULT_3D_PLAYER_UI_SCREEN_ID}");
        let fresh = self.player_ui_player_screen_names.is_empty()
            && !self
                .player_ui_objects
                .get(&key)
                .is_some_and(|objects| !objects.is_empty());

        if fresh {
            self.player_ui_player_screen_names.insert(
                DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string(),
                DEFAULT_3D_PLAYER_UI_SCREEN_NAME.to_string(),
            );
            self.player_ui_active_player_screen_id =
                Some(DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string());
        }

        if !fresh {
            // La pantalla por defecto ya existe: solo falta garantizar su
            // barra de vida (abajo), sin tocar crosshair ni activación.
            self.ensure_default_life_bar(&key);
            self.ensure_default_belt(&key);
            self.ensure_default_inventory_menu();
            return;
        }

        let crosshair_h_vertices = default_crosshair_horizontal_vertices();
        let crosshair_v_vertices = default_crosshair_vertical_vertices();
        let objects = self.player_ui_objects.entry(key.clone()).or_default();
        objects.push(PlayerUiObject {
            id: DEFAULT_CROSSHAIR_H_OBJECT_ID,
            source_aspect: source_aspect_from_vertices(
                &crosshair_h_vertices,
                HUD_REFERENCE_WIDTH_PX,
                HUD_REFERENCE_HEIGHT_PX,
            ),
            vertices: crosshair_h_vertices,
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        });
        objects.push(PlayerUiObject {
            id: DEFAULT_CROSSHAIR_V_OBJECT_ID,
            source_aspect: source_aspect_from_vertices(
                &crosshair_v_vertices,
                HUD_REFERENCE_WIDTH_PX,
                HUD_REFERENCE_HEIGHT_PX,
            ),
            vertices: crosshair_v_vertices,
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        });
        self.player_ui_text_next_id = self
            .player_ui_text_next_id
            .max(DEFAULT_CROSSHAIR_V_OBJECT_ID.saturating_add(1));
        self.ensure_default_life_bar(&key);
        self.ensure_default_belt(&key);
        self.ensure_default_inventory_menu();
    }

    /// Barra de vida por defecto en la esquina superior izquierda de la
    /// pantalla HUD por defecto, si aún no hay ninguna (idempotente por
    /// presencia, como el crosshair: si el usuario la borra a mano, el
    /// siguiente `ensure` la recrea). Si ya hay barras, migra la clave
    /// autogenerada histórica (`life_<id>`) a la canónica `"life"` cuando
    /// está libre (ver `migrate_default_life_bar_key` en core).
    fn ensure_default_life_bar(&mut self, key: &str) {
        let needs_create = self
            .player_ui_life_bars
            .get(key)
            .is_none_or(|bars| bars.is_empty());
        let (id, z_index) = if needs_create {
            let z_index = super::hud_layers::next_z_index_for_screen(
                self.player_ui_text_boxes.get(key).map(|v| v.as_slice()),
                self.player_ui_buttons.get(key).map(|v| v.as_slice()),
                self.player_ui_images.get(key).map(|v| v.as_slice()),
                self.player_ui_objects.get(key).map(|v| v.as_slice()),
            );
            let id = self
                .player_ui_text_next_id
                .max(FIRST_ID_AFTER_RESERVED_DEMO);
            self.player_ui_text_next_id = id.saturating_add(1);
            (id, z_index)
        } else {
            (0, 0)
        };
        let bars = self.player_ui_life_bars.entry(key.to_string()).or_default();
        ensure_default_life_bar_in(bars, id, z_index);
    }

    /// Cinturón por defecto (plantilla `belt`) en la pantalla HUD por
    /// defecto si aún no hay ninguna casilla `belt_*` (idempotente por
    /// presencia: si el usuario borra todas las casillas, el siguiente
    /// `ensure` lo recrea; un borrado parcial no se rellena).
    fn ensure_default_belt(&mut self, key: &str) {
        let has_belt = self
            .player_ui_buttons
            .get(key)
            .is_some_and(|buttons| buttons.iter().any(|button| is_belt_slot_key(&button.key)));
        if has_belt {
            // Proyectos guardados con la conversión isotrópica anterior:
            // reparar in situ las casillas aplastadas (firma exacta del
            // bug) sin tocar elementos ya corregidos ni retoques manuales.
            if let (Some(buttons), Some(texts)) = (
                self.player_ui_buttons.get_mut(key),
                self.player_ui_text_boxes.get_mut(key),
            ) {
                rai_engine_core::player_ui::repair_legacy_template_geometry(buttons, texts);
            } else if let Some(buttons) = self.player_ui_buttons.get_mut(key) {
                rai_engine_core::player_ui::repair_legacy_template_geometry(buttons, &mut []);
            }
            return;
        }
        let start_id = self
            .player_ui_text_next_id
            .max(FIRST_ID_AFTER_RESERVED_DEMO);
        let (buttons, texts) = rai_engine_core::player_ui::belt_hud_elements(start_id);
        let count = (buttons.len() + texts.len()) as u32;
        self.player_ui_text_next_id = start_id.saturating_add(count);
        self.player_ui_buttons
            .entry(key.to_string())
            .or_default()
            .extend(buttons);
        self.player_ui_text_boxes
            .entry(key.to_string())
            .or_default()
            .extend(texts);
    }

    /// Activa/desactiva el grupo Belt de la pantalla de jugador activa
    /// (`engine.set_belt_active`): casillas `belt_*` vía `visible` y sus
    /// textos-número vía alfa, en una sola operación (helper puro en core).
    /// Invisible = no se pinta ni recibe clicks, como cualquier elemento.
    pub fn set_belt_active(&mut self, active: bool) {
        let Some(key) = self
            .player_ui_active_player_screen_id
            .as_ref()
            .map(|id| format!("player:{id}"))
            .or_else(|| self.player_ui_screen_key())
        else {
            return;
        };
        if let (Some(buttons), Some(texts)) = (
            self.player_ui_buttons.get_mut(&key),
            self.player_ui_text_boxes.get_mut(&key),
        ) {
            rai_engine_core::player_ui::set_belt_group_visible(buttons, texts, active);
        } else if let Some(buttons) = self.player_ui_buttons.get_mut(&key) {
            rai_engine_core::player_ui::set_belt_group_visible(buttons, &mut [], active);
        } else {
            return;
        }
        self.rebuild_player_ui_overlay();
    }

    /// Pantalla de menú «Inventory» por defecto (plantilla `inventory`,
    /// `open_key` TAB) si aún no hay panel de inventario ni ninguna
    /// pantalla `Inventory*` registrada (idempotente por presencia: si
    /// el usuario borra la pantalla y recarga, el `ensure` la recrea).
    pub(crate) fn ensure_default_inventory_menu(&mut self) {
        use rai_engine_core::editor_defaults::player_ui::{
            DEFAULT_INVENTORY_MENU_SCREEN_ID, DEFAULT_INVENTORY_MENU_SCREEN_NAME,
            DEFAULT_INVENTORY_OPEN_KEY, is_inventory_screen_name,
        };
        let key = format!("menu:{DEFAULT_INVENTORY_MENU_SCREEN_ID}");
        let has_panel = self
            .player_ui_buttons
            .get(&key)
            .is_some_and(|buttons| slice_has_inventory_panel(buttons));
        // El antiguo botón ficticio `inventory_close` no existe en la
        // plantilla vigente (el cierre real es TAB/ESC): eliminarlo de la
        // pantalla reservada si está presente (idempotente).
        if let Some(buttons) = self.player_ui_buttons.get_mut(&key) {
            rai_engine_core::player_ui::remove_inventory_close_button(buttons);
        }
        if has_panel {
            // Igual que el cinturón: reparar el inventario guardado con la
            // conversión isotrópica anterior (casillas aplastadas) y migrar
            // la plantilla anterior de 56 px a la geometría vigente.
            if let (Some(buttons), Some(texts)) = (
                self.player_ui_buttons.get_mut(&key),
                self.player_ui_text_boxes.get_mut(&key),
            ) {
                rai_engine_core::player_ui::repair_legacy_template_geometry(buttons, texts);
            } else if let Some(buttons) = self.player_ui_buttons.get_mut(&key) {
                rai_engine_core::player_ui::repair_legacy_template_geometry(buttons, &mut []);
            }
        }
        // Mismo upgrade para cualquier pantalla «Inventory*» registrada con
        // otro id: la reparación es idempotente y no toca retoques manuales.
        let inventory_screen_ids: Vec<String> = self
            .player_ui_menu_screen_names
            .iter()
            .filter(|(screen_id, name)| {
                screen_id.as_str() != DEFAULT_INVENTORY_MENU_SCREEN_ID
                    && is_inventory_screen_name(name)
            })
            .map(|(screen_id, _name)| screen_id.clone())
            .collect();
        for screen_id in inventory_screen_ids {
            let inventory_key = format!("menu:{screen_id}");
            if let Some(buttons) = self.player_ui_buttons.get_mut(&inventory_key) {
                rai_engine_core::player_ui::remove_inventory_close_button(buttons);
            }
            if let (Some(buttons), Some(texts)) = (
                self.player_ui_buttons.get_mut(&inventory_key),
                self.player_ui_text_boxes.get_mut(&inventory_key),
            ) {
                rai_engine_core::player_ui::repair_legacy_template_geometry(buttons, texts);
            } else if let Some(buttons) = self.player_ui_buttons.get_mut(&inventory_key) {
                rai_engine_core::player_ui::repair_legacy_template_geometry(buttons, &mut []);
            }
        }
        if !has_panel {
            let start_id = self
                .player_ui_text_next_id
                .max(FIRST_ID_AFTER_RESERVED_DEMO);
            let (buttons, texts) = rai_engine_core::player_ui::inventory_hud_elements(start_id);
            let count = (buttons.len() + texts.len()) as u32;
            self.player_ui_text_next_id = start_id.saturating_add(count);
            self.player_ui_buttons
                .entry(key.clone())
                .or_default()
                .extend(buttons);
            self.player_ui_text_boxes
                .entry(key)
                .or_default()
                .extend(texts);
        }
        // Registro best-effort: el sync desde el editor reconstruye estos
        // mapas desde su catálogo (que ya siembra la misma pantalla).
        let already_registered = self
            .player_ui_menu_screen_names
            .contains_key(DEFAULT_INVENTORY_MENU_SCREEN_ID)
            || self
                .player_ui_menu_screen_names
                .values()
                .any(|name| is_inventory_screen_name(name));
        if !already_registered {
            self.player_ui_menu_screen_names.insert(
                DEFAULT_INVENTORY_MENU_SCREEN_ID.to_string(),
                DEFAULT_INVENTORY_MENU_SCREEN_NAME.to_string(),
            );
            self.player_ui_menu_screen_scripts
                .insert(DEFAULT_INVENTORY_MENU_SCREEN_ID.to_string(), String::new());
            self.player_ui_menu_screen_open_keys.insert(
                DEFAULT_INVENTORY_MENU_SCREEN_ID.to_string(),
                DEFAULT_INVENTORY_OPEN_KEY.to_string(),
            );
        }
    }

    /// Menú de configuración de ejemplo (pantalla `menu`), editable en el editor.
    ///
    /// Es solo contenido de plantilla: los valores son texto editable y la lógica
    /// de configuración vive en el script Rhai de escena, no en el motor.
    pub fn ensure_default_3d_ui_menu(&mut self) {
        let key = menu_key();
        let has_content = self
            .player_ui_text_boxes
            .get(&key)
            .is_some_and(|list| !list.is_empty())
            || self
                .player_ui_buttons
                .get(&key)
                .is_some_and(|list| !list.is_empty())
            || self
                .player_ui_images
                .get(&key)
                .is_some_and(|list| !list.is_empty())
            || self
                .player_ui_objects
                .get(&key)
                .is_some_and(|list| !list.is_empty());
        if has_content {
            return;
        }

        let (objects, buttons) = default_3d_menu_elements();
        let max_id = objects
            .iter()
            .map(|object| object.id)
            .chain(buttons.iter().map(|button| button.id))
            .max()
            .unwrap_or(0);
        self.player_ui_text_next_id = self.player_ui_text_next_id.max(max_id.saturating_add(1));
        self.player_ui_objects
            .entry(key.clone())
            .or_default()
            .extend(objects);
        self.player_ui_buttons
            .entry(key)
            .or_default()
            .extend(buttons);
    }
}

fn menu_key() -> String {
    format!("menu:{DEFAULT_3D_MENU_SCREEN_ID}")
}

/// Casilla del cinturón de plantilla (`belt_1`..`belt_9`).
fn is_belt_slot_key(key: &str) -> bool {
    key.strip_prefix("belt_")
        .and_then(|suffix| suffix.parse::<u32>().ok())
        .is_some_and(|number| (1..=9).contains(&number))
}

/// ¿La lista contiene el panel de la plantilla de inventario?
fn slice_has_inventory_panel(buttons: &[PlayerUiButton]) -> bool {
    buttons.iter().any(|button| button.key == "inventory_panel")
}

/// Garantiza la barra por defecto en la lista de una pantalla: crea una con
/// la clave canónica `"life"` (o el fallback `life_{id}` si ya estaba ocupada)
/// cuando la lista está vacía; si ya hay barras, migra la autogenerada
/// histórica a `"life"` cuando está libre. Devuelve `true` si creó o migró.
fn ensure_default_life_bar_in(bars: &mut Vec<PlayerUiLifeBar>, id: u32, z_index: i32) -> bool {
    if bars.is_empty() {
        let key = life_bar_key_for_new(id, bars);
        bars.push(default_life_bar(id, z_index, &key, true));
        true
    } else {
        let migrated = migrate_default_life_bar_key(bars);
        let activated = super::config::ensure_active_life_bar(bars);
        migrated || activated
    }
}

/// Barra de vida por defecto (mismo aspecto/tamaño que el alta desde el
/// acordeón «Life»), anclada arriba a la izquierda con ~24 px de referencia
/// 1080 desde los bordes: centro `(-0.795, 0.9106)` NDC para `0.36×0.09`.
fn default_life_bar(id: u32, z_index: i32, key: &str, active: bool) -> PlayerUiLifeBar {
    let (w, h) = default_button_size_ndc("rect");
    PlayerUiLifeBar {
        id,
        key: key.to_string(),
        visible: true,
        script_rhai: String::new(),
        active,
        max_health: DEFAULT_LIFE_MAX_HEALTH,
        current_health: DEFAULT_LIFE_MAX_HEALTH,
        show_text: true,
        background_color: DEFAULT_LIFE_BACKGROUND_COLOR,
        transparency_background: 1.0,
        fill_color: DEFAULT_LIFE_FILL_COLOR,
        transparency_fill: 1.0,
        text_color: DEFAULT_TEXT_COLOR,
        transparency_text: 1.0,
        border_color: DEFAULT_LIFE_BORDER_COLOR,
        border_weight: 1.4,
        round: 4.0,
        font_path: String::new(),
        font_name: String::new(),
        font_size: DEFAULT_BUTTON_FONT_SIZE,
        center_x: -1.0 + 2.0 * 24.0 / 1920.0 + w * 0.5,
        center_y: 1.0 - 2.0 * 24.0 / 1080.0 - h * 0.5,
        width: w,
        height: h,
        source_aspect: source_aspect_from_ndc_rect(
            w,
            h,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        z_index,
        locked: false,
        animation: rai_engine_core::player_ui::HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
        exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

/// Panel, título y filas del menú de ejemplo. Ids reservados tras el crosshair.
fn default_3d_menu_elements() -> (Vec<PlayerUiObject>, Vec<PlayerUiButton>) {
    let panel_vertices = vec![[-0.47, -0.70], [0.47, -0.70], [0.47, 0.78], [-0.47, 0.78]];
    let panel = PlayerUiObject {
        id: MENU_PANEL_ID,
        source_aspect: source_aspect_from_vertices(
            &panel_vertices,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        vertices: panel_vertices,
        fill_color: [0.02, 0.03, 0.05, 0.86],
        texture_path: None,
        z_index: 0,
        locked: false,
        animation: rai_engine_core::player_ui::HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
        exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    };

    let title = menu_button(MENU_TITLE_ID, "", "SETTINGS", 0.64, 0.56, 0.13, 20, true);
    let rows = [
        ("vsync", "Vsync: On", 0.44),
        ("shadows", "Shadows: Low / Medium / High", 0.28),
        ("reflections", "Reflections: Off / SSR / RT", 0.12),
        ("textures", "Textures: Low / Medium / High", -0.04),
        ("taa", "TAA: On / Off", -0.20),
        (
            "preset",
            "Preset: TAB cycles Low -> Balanced -> High",
            -0.40,
        ),
        ("hint", "UI Menu demo - every row is editable", -0.58),
    ];
    let mut buttons = Vec::with_capacity(rows.len() + 1);
    buttons.push(title);
    for (index, (key, label, center_y)) in rows.iter().enumerate() {
        let last = index + 1 == rows.len();
        buttons.push(menu_button(
            MENU_FIRST_ROW_ID + index as u32,
            key,
            label,
            *center_y,
            if last { 0.78 } else { 0.76 },
            if last { 0.10 } else { 0.12 },
            10 + index as i32,
            false,
        ));
    }

    (vec![panel], buttons)
}

#[allow(clippy::too_many_arguments)]
fn menu_button(
    id: u32,
    key: &str,
    label: &str,
    center_y: f32,
    width: f32,
    height: f32,
    z_index: i32,
    is_title: bool,
) -> PlayerUiButton {
    let is_hint = id > MENU_FIRST_ROW_ID + 5;
    let transparent = is_title || is_hint;
    PlayerUiButton {
        id,
        key: key.to_string(),
        visible: true,
        script_rhai: String::new(),
        shape_type: "rect".to_string(),
        round: if is_title { 0.0 } else { 4.0 },
        background_color: if transparent {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            [0.09, 0.10, 0.14, 1.0]
        },
        texture_path: None,
        transparency_background: if transparent { 0.0 } else { 0.94 },
        text: TextValue::literal(label),
        text_color: if is_hint {
            [0.68, 0.72, 0.82, 1.0]
        } else {
            [0.96, 0.97, 1.0, 1.0]
        },
        transparency_text: 1.0,
        hover_background_color: None,
        pressed_background_color: None,
        hover_text_color: None,
        pressed_text_color: None,
        font_path: String::new(),
        font_name: String::new(),
        font_size: super::config::DEFAULT_BUTTON_FONT_SIZE,
        padding_x: super::config::DEFAULT_BUTTON_PADDING,
        padding_y: super::config::DEFAULT_BUTTON_PADDING,
        border_color: [0.25, 0.52, 0.92, 1.0],
        border_weight: if transparent { 0.0 } else { 1.4 },
        center_x: 0.0,
        center_y,
        width,
        height,
        source_aspect: source_aspect_from_ndc_rect(
            width,
            height,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        z_index,
        locked: false,
        animation: rai_engine_core::player_ui::HudElementAnimation::None,
        animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
        exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

fn object_snapshot(object: &PlayerUiObject) -> SavePlayerUiObjectSnapshot {
    SavePlayerUiObjectSnapshot {
        scope: "menu".to_string(),
        screen_id: DEFAULT_3D_MENU_SCREEN_ID.to_string(),
        id: object.id,
        vertices: object.vertices.clone(),
        source_aspect: object.source_aspect,
        fill_color: object.fill_color,
        texture_path: object.texture_path.clone(),
        z_index: object.z_index,
        locked: object.locked,
        animations: object.animation_fields(),
    }
}

fn button_snapshot(button: &PlayerUiButton) -> SavePlayerUiButtonSnapshot {
    SavePlayerUiButtonSnapshot {
        scope: "menu".to_string(),
        screen_id: DEFAULT_3D_MENU_SCREEN_ID.to_string(),
        id: button.id,
        key: button.key.clone(),
        visible: button.visible,
        script_rhai: button.script_rhai.clone(),
        shape_type: button.shape_type.clone(),
        round: button.round,
        background_color: button.background_color,
        texture_path: button.texture_path.clone(),
        transparency_background: button.transparency_background,
        text: button.text.clone(),
        text_color: button.text_color,
        transparency_text: button.transparency_text,
        font_path: button.font_path.clone(),
        font_name: button.font_name.clone(),
        border_color: button.border_color,
        border_weight: button.border_weight,
        center_x: button.center_x,
        center_y: button.center_y,
        width: button.width,
        height: button.height,
        source_aspect: Some(button.source_aspect),
        z_index: button.z_index,
        locked: button.locked,
        animations: button.animation_fields(),
        hover_background_color: button.hover_background_color,
        pressed_background_color: button.pressed_background_color,
        hover_text_color: button.hover_text_color,
        pressed_text_color: button.pressed_text_color,
        font_size: button.font_size,
        padding_x: button.padding_x,
        padding_y: button.padding_y,
    }
}

pub fn default_3d_project_ui_screens() -> Vec<SaveUiScreenSnapshot> {
    use rai_engine_core::editor_defaults::player_ui::{
        DEFAULT_3D_PLAYER_UI_SCREEN_ID, DEFAULT_3D_PLAYER_UI_SCREEN_NAME,
    };
    vec![SaveUiScreenSnapshot {
        id: DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string(),
        name: DEFAULT_3D_PLAYER_UI_SCREEN_NAME.to_string(),
        active: true,
        enabled: true,
        script_rhai: String::new(),
        open_key: String::new(),
    }]
}

pub fn default_3d_project_ui_objects() -> Vec<SavePlayerUiObjectSnapshot> {
    use rai_engine_core::editor_defaults::player_ui::{
        DEFAULT_3D_PLAYER_UI_SCREEN_ID, DEFAULT_CROSSHAIR_FILL, DEFAULT_CROSSHAIR_H_OBJECT_ID,
        DEFAULT_CROSSHAIR_V_OBJECT_ID, default_crosshair_horizontal_vertices,
        default_crosshair_vertical_vertices,
    };
    let crosshair_h_vertices = default_crosshair_horizontal_vertices();
    let crosshair_v_vertices = default_crosshair_vertical_vertices();
    let mut objects = vec![
        SavePlayerUiObjectSnapshot {
            scope: "player".to_string(),
            screen_id: DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string(),
            id: DEFAULT_CROSSHAIR_H_OBJECT_ID,
            source_aspect: source_aspect_from_vertices(
                &crosshair_h_vertices,
                HUD_REFERENCE_WIDTH_PX,
                HUD_REFERENCE_HEIGHT_PX,
            ),
            vertices: crosshair_h_vertices,
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animations: rai_engine_core::player_ui::HudElementAnimationFields::default(),
        },
        SavePlayerUiObjectSnapshot {
            scope: "player".to_string(),
            screen_id: DEFAULT_3D_PLAYER_UI_SCREEN_ID.to_string(),
            id: DEFAULT_CROSSHAIR_V_OBJECT_ID,
            source_aspect: source_aspect_from_vertices(
                &crosshair_v_vertices,
                HUD_REFERENCE_WIDTH_PX,
                HUD_REFERENCE_HEIGHT_PX,
            ),
            vertices: crosshair_v_vertices,
            fill_color: DEFAULT_CROSSHAIR_FILL,
            texture_path: None,
            z_index: 1000,
            locked: false,
            animations: rai_engine_core::player_ui::HudElementAnimationFields::default(),
        },
    ];
    let (menu_objects, _) = default_3d_menu_elements();
    objects.extend(menu_objects.iter().map(object_snapshot));
    objects
}

pub fn default_3d_project_ui_buttons() -> Vec<SavePlayerUiButtonSnapshot> {
    let (_, menu_buttons) = default_3d_menu_elements();
    menu_buttons.iter().map(button_snapshot).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_life_bar_sits_top_left_at_reference_margin() {
        let bar = default_life_bar(7, 1001, "life", true);
        assert_eq!(bar.key, "life");
        assert!(bar.active);
        assert_eq!(bar.max_health, 100.0);
        assert_eq!(bar.current_health, 100.0);
        assert!(bar.visible && !bar.locked);
        assert_eq!((bar.width, bar.height), (0.36, 0.09));
        // ~24 px de referencia 1080 desde el borde izquierdo/superior.
        assert!((bar.center_x - -0.795).abs() < 1e-6, "{}", bar.center_x);
        assert!((bar.center_y - 0.910_556).abs() < 1e-5, "{}", bar.center_y);
        assert_eq!(bar.z_index, 1001);
    }

    #[test]
    fn ensure_life_bar_creates_default_with_stable_life_key() {
        let mut bars: Vec<PlayerUiLifeBar> = Vec::new();
        assert!(ensure_default_life_bar_in(&mut bars, 12, 5));
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].key, "life");
        assert_eq!(bars[0].id, 12);
    }

    #[test]
    fn ensure_life_bar_migrates_autogenerated_key_idempotently() {
        let mut bars = vec![default_life_bar(12, 5, "life_12", false)];
        assert!(ensure_default_life_bar_in(&mut bars, 99, 5));
        assert_eq!(bars[0].key, "life");
        // Segunda pasada: ya es la canónica, no queda nada que migrar.
        assert!(!ensure_default_life_bar_in(&mut bars, 99, 5));
        assert_eq!(bars[0].key, "life");
    }

    #[test]
    fn ensure_life_bar_never_renames_user_keys_or_collides() {
        // Clave puesta por el usuario: intacta.
        let mut bars = vec![default_life_bar(12, 5, "salud", true)];
        assert!(!ensure_default_life_bar_in(&mut bars, 99, 5));
        assert_eq!(bars[0].key, "salud");

        // Otra barra ya usa "life": la autogenerada se queda como está.
        let mut bars = vec![
            default_life_bar(3, 5, "life", true),
            default_life_bar(12, 6, "life_12", false),
        ];
        assert!(!ensure_default_life_bar_in(&mut bars, 99, 5));
        assert_eq!(bars[1].key, "life_12");
    }

    #[test]
    fn damage_on_default_life_bar_leaves_fraction_at_half() {
        // Mismo seam que pinta la barra: el `PlayerUiLifeBar` por defecto
        // respondiendo a `engine.damage_life("life", 50)`.
        let mut bars: Vec<PlayerUiLifeBar> = Vec::new();
        ensure_default_life_bar_in(&mut bars, 12, 5);
        let bar = &mut bars[0];
        assert_eq!(bar.key, "life");
        assert_eq!(bar.damage(50.0), 50.0);
        assert_eq!(bar.current_health, 50.0);
        assert_eq!(bar.fraction(), 0.5);
    }

    #[test]
    fn damage_targets_only_the_active_life_bar() {
        use rai_engine_core::player_ui::{resolved_active_life_bar, set_active_life_bar};
        let mut bars: Vec<PlayerUiLifeBar> = Vec::new();
        ensure_default_life_bar_in(&mut bars, 12, 5);
        bars.push(default_life_bar(13, 6, "life_13", false));
        assert_eq!(bars[0].key, "life");
        assert!(bars[0].active && !bars[1].active);

        // Daño a la activa (como `damage_life("cualquier-clave", 50)`): solo ella baja.
        let active = resolved_active_life_bar(&bars).expect("hay activa").id;
        let target = bars.iter_mut().find(|b| b.id == active).expect("activa");
        assert_eq!(target.damage(50.0), 50.0);
        assert_eq!(bars[1].current_health, 100.0);

        // Tras marcar la otra como activa (radio), el mismo comando la daña a ella.
        assert!(set_active_life_bar(&mut bars, 13));
        let active = resolved_active_life_bar(&bars).expect("hay activa").id;
        assert_eq!(active, 13);
        let target = bars.iter_mut().find(|b| b.id == active).expect("activa");
        assert_eq!(target.damage(30.0), 70.0);
        assert_eq!(bars[0].current_health, 50.0);
    }

    #[test]
    fn demo_menu_keeps_editable_setting_rows_with_unique_ids() {
        let (objects, buttons) = default_3d_menu_elements();
        let labels: Vec<&str> = buttons
            .iter()
            .map(|button| button.text.source_text())
            .collect();
        assert_eq!(objects.len(), 1);
        assert!(labels.contains(&"SETTINGS"));
        assert!(labels.iter().any(|label| label.contains("Vsync")));
        assert!(labels.iter().any(|label| label.contains("Shadows")));
        assert!(labels.iter().any(|label| label.contains("Reflections")));

        let mut ids: Vec<u32> = objects
            .iter()
            .map(|object| object.id)
            .chain(buttons.iter().map(|button| button.id))
            .collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total);
    }

    #[test]
    fn belt_and_inventory_presence_helpers_match_the_templates() {
        assert!(is_belt_slot_key("belt_1"));
        assert!(is_belt_slot_key("belt_9"));
        assert!(!is_belt_slot_key("belt_0"));
        assert!(!is_belt_slot_key("belt_10"));
        assert!(!is_belt_slot_key("belt_"));
        assert!(!is_belt_slot_key("slot_1"));
        assert!(!is_belt_slot_key("inventory_panel"));

        let (belt_buttons, _) = rai_engine_core::player_ui::belt_hud_elements(50);
        assert!(belt_buttons.iter().all(|b| is_belt_slot_key(&b.key)));
        assert!(!slice_has_inventory_panel(&belt_buttons));

        let (inventory_buttons, _) = rai_engine_core::player_ui::inventory_hud_elements(50);
        assert!(slice_has_inventory_panel(&inventory_buttons));
    }

    #[test]
    fn belt_and_inventory_default_ids_start_after_the_reserved_demo() {
        use rai_engine_core::editor_defaults::player_ui::{
            DEFAULT_CROSSHAIR_H_OBJECT_ID, DEFAULT_CROSSHAIR_V_OBJECT_ID,
        };
        let (objects, buttons) = default_3d_menu_elements();
        let max_reserved = objects
            .iter()
            .map(|object| object.id)
            .chain(buttons.iter().map(|button| button.id))
            .chain([DEFAULT_CROSSHAIR_H_OBJECT_ID, DEFAULT_CROSSHAIR_V_OBJECT_ID])
            .max()
            .unwrap_or(0);
        assert!(FIRST_ID_AFTER_RESERVED_DEMO > max_reserved);
        let (belt_buttons, belt_texts) =
            rai_engine_core::player_ui::belt_hud_elements(FIRST_ID_AFTER_RESERVED_DEMO);
        let belt_ids: Vec<u32> = belt_buttons
            .iter()
            .map(|button| button.id)
            .chain(belt_texts.iter().map(|text| text.id))
            .collect();
        assert!(!belt_ids.is_empty());
        assert!(
            belt_ids
                .iter()
                .all(|id| *id >= FIRST_ID_AFTER_RESERVED_DEMO)
        );
    }
}
