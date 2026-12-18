//! HUD Player UI por defecto en proyectos 2D.

use rai_engine_core::editor_defaults::player_ui::{
    DEFAULT_2D_PLAYER_UI_SCREEN_ID, DEFAULT_2D_PLAYER_UI_SCREEN_NAME,
};

use crate::engine2d::engine::State;
use crate::engine2d::ipc::{PlayerUiScreenInfo, SaveUiScreenSnapshot};

use super::config::{
    DEFAULT_BUTTON_FONT_SIZE, DEFAULT_LIFE_BACKGROUND_COLOR, DEFAULT_LIFE_BORDER_COLOR,
    DEFAULT_LIFE_FILL_COLOR, DEFAULT_LIFE_MAX_HEALTH, DEFAULT_TEXT_COLOR, HUD_REFERENCE_HEIGHT_PX,
    HUD_REFERENCE_WIDTH_PX, PlayerUiLifeBar, default_button_size_ndc, life_bar_key_for_new,
    migrate_default_life_bar_key, source_aspect_from_ndc_rect,
};

impl State {
    /// Pantalla HUD vacía si el proyecto 2D aún no tiene Player UI (idempotente).
    /// En la pantalla por defecto ya existente se garantiza además una barra
    /// de vida arriba a la izquierda si no hay ninguna (idempotente por
    /// presencia: si el usuario la borra a mano, el siguiente `ensure` la
    /// recrea). La misma pantalla por defecto garantiza el cinturón
    /// (`belt_*`) y el proyecto garantiza la pantalla de menú «Inventory»
    /// (plantilla de inventario, `open_key` TAB), también por presencia.
    pub fn ensure_default_player_ui(&mut self) {
        let key = format!("player:{DEFAULT_2D_PLAYER_UI_SCREEN_ID}");
        let fresh = self.player_ui_player_screen_names.is_empty();

        if fresh {
            self.player_ui_player_screen_names.insert(
                DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string(),
                DEFAULT_2D_PLAYER_UI_SCREEN_NAME.to_string(),
            );
            self.player_ui_active_player_screen_id =
                Some(DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string());
        }

        let default_screen_exists = fresh
            || self
                .player_ui_player_screen_names
                .contains_key(DEFAULT_2D_PLAYER_UI_SCREEN_ID);
        if default_screen_exists {
            self.ensure_default_belt(&key);
        }
        self.ensure_default_inventory_menu();
        if default_screen_exists {
            self.ensure_default_life_bar(&key);
        }
    }

    /// Barra de vida por defecto en la pantalla HUD por defecto: la crea con
    /// la clave canónica `"life"` si aún no hay ninguna (idempotente por
    /// presencia); si ya hay barras, migra la clave autogenerada histórica
    /// (`life_<id>`) a `"life"` cuando está libre (ver core).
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
            let id = self.player_ui_text_next_id;
            self.player_ui_text_next_id = self.player_ui_text_next_id.saturating_add(1);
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
        let start_id = self.player_ui_text_next_id.max(1);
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
            let start_id = self.player_ui_text_next_id.max(1);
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

/// Casilla del cinturón de plantilla (`belt_1`..`belt_9`).
fn is_belt_slot_key(key: &str) -> bool {
    key.strip_prefix("belt_")
        .and_then(|suffix| suffix.parse::<u32>().ok())
        .is_some_and(|number| (1..=9).contains(&number))
}

/// ¿La lista contiene el panel de la plantilla de inventario?
fn slice_has_inventory_panel(buttons: &[super::PlayerUiButton]) -> bool {
    buttons.iter().any(|button| button.key == "inventory_panel")
}

pub fn default_2d_project_ui_screens_info() -> Vec<PlayerUiScreenInfo> {
    vec![PlayerUiScreenInfo {
        id: DEFAULT_2D_PLAYER_UI_SCREEN_ID.to_string(),
        name: DEFAULT_2D_PLAYER_UI_SCREEN_NAME.to_string(),
        active: true,
        enabled: true,
        script_rhai: String::new(),
        open_key: String::new(),
    }]
}

/// Pantalla de menú «Inventory» por defecto para el evento de proyecto
/// nuevo sin `.save` (mismo id/nombre/tecla que garantiza el `ensure`).
pub fn default_2d_project_menu_screens_info() -> Vec<SaveUiScreenSnapshot> {
    use rai_engine_core::editor_defaults::player_ui::{
        DEFAULT_INVENTORY_MENU_SCREEN_ID, DEFAULT_INVENTORY_MENU_SCREEN_NAME,
        DEFAULT_INVENTORY_OPEN_KEY,
    };
    vec![SaveUiScreenSnapshot {
        id: DEFAULT_INVENTORY_MENU_SCREEN_ID.to_string(),
        name: DEFAULT_INVENTORY_MENU_SCREEN_NAME.to_string(),
        active: false,
        enabled: true,
        script_rhai: String::new(),
        open_key: DEFAULT_INVENTORY_OPEN_KEY.to_string(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_life_bar_sits_top_left_at_reference_margin() {
        let bar = default_life_bar(7, 3, "life", true);
        assert_eq!(bar.key, "life");
        assert!(bar.active);
        assert_eq!(bar.max_health, 100.0);
        assert_eq!(bar.current_health, 100.0);
        assert!(bar.visible && !bar.locked);
        assert_eq!((bar.width, bar.height), (0.36, 0.09));
        // ~24 px de referencia 1080 desde el borde izquierdo/superior.
        assert!((bar.center_x - -0.795).abs() < 1e-6, "{}", bar.center_x);
        assert!((bar.center_y - 0.910_556).abs() < 1e-5, "{}", bar.center_y);
        assert_eq!(bar.z_index, 3);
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
}
