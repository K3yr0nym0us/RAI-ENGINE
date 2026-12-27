use super::config::{
    DEFAULT_BUTTON_FONT_SIZE, DEFAULT_LIFE_BACKGROUND_COLOR, DEFAULT_LIFE_BORDER_COLOR,
    DEFAULT_LIFE_FILL_COLOR, DEFAULT_TEXT_COLOR, HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX,
    PlayerUiButton, PlayerUiLifeBar, default_button_size_ndc, life_bar_key_for_new,
    migrate_default_life_bar_key, source_aspect_from_ndc_rect,
};

/// Casilla del cintur�n de plantilla (`belt_1`..`belt_9`).
pub fn is_belt_slot_key(key: &str) -> bool {
    key.strip_prefix("belt_")
        .and_then(|suffix| suffix.parse::<u32>().ok())
        .is_some_and(|number| (1..=9).contains(&number))
}

/// �La lista contiene el panel de la plantilla de inventario?
pub fn slice_has_inventory_panel(buttons: &[PlayerUiButton]) -> bool {
    buttons.iter().any(|button| button.key == "inventory_panel")
}

/// Garantiza la barra por defecto en la lista de una pantalla: crea una con
/// la clave can�nica `"life"` (o el fallback `life_{id}` si ya estaba ocupada)
/// cuando la lista est� vac�a; si ya hay barras, migra la autogenerada
/// hist�rica a `"life"` cuando est� libre. Devuelve `true` si cre� o migr�.
pub fn ensure_default_life_bar_in(bars: &mut Vec<PlayerUiLifeBar>, id: u32, z_index: i32) -> bool {
    if bars.is_empty() {
        let key = life_bar_key_for_new(id, bars);
        bars.push(default_life_bar(id, z_index, &key));
        true
    } else {
        migrate_default_life_bar_key(bars)
    }
}

/// Barra de vida por defecto (mismo aspecto/tama�o que el alta desde el
/// acorde�n �Life�), anclada arriba a la izquierda con ~24 px de referencia
/// 1080 desde los bordes: centro `(-0.795, 0.9106)` NDC para `0.36�0.09`.
pub fn default_life_bar(id: u32, z_index: i32, key: &str) -> PlayerUiLifeBar {
    let (w, h) = default_button_size_ndc("rect");
    PlayerUiLifeBar {
        id,
        key: key.to_string(),
        visible: true,
        script_rhai: String::new(),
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
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: crate::player_ui::HudElementAnimation::None,
        exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

/// Genera en el motor los m�todos compartidos de HUD por defecto (life bar,
/// cintur�n, inventario y `set_belt_active`). Los m�todos engine-espec�ficos
/// (`ensure_default_*_player_ui` / bootstrap de proyecto) quedan locales.
#[macro_export]
macro_rules! impl_player_ui_default_hud {
    ($state:ty, $id_floor:expr) => {
        impl $state {
            /// Barra de vida por defecto en la pantalla HUD por defecto: la crea con
            /// la clave can�nica `"life"` si a�n no hay ninguna (idempotente por
            /// presencia); si ya hay barras, migra la clave autogenerada hist�rica
            /// (`life_<id>`) a `"life"` cuando est� libre (ver core).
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
                    let id = self.player_ui_text_next_id.max($id_floor);
                    self.player_ui_text_next_id = id.saturating_add(1);
                    (id, z_index)
                } else {
                    (0, 0)
                };
                let bars = self.player_ui_life_bars.entry(key.to_string()).or_default();
                $crate::player_ui::defaults::ensure_default_life_bar_in(bars, id, z_index);
            }

            /// Cintur�n por defecto (plantilla `belt`) en la pantalla HUD por
            /// defecto si a�n no hay ninguna casilla `belt_*` (idempotente por
            /// presencia: si el usuario borra todas las casillas, el siguiente
            /// `ensure` lo recrea; un borrado parcial no se rellena).
            fn ensure_default_belt(&mut self, key: &str) {
                let has_belt = self.player_ui_buttons.get(key).is_some_and(|buttons| {
                    buttons
                        .iter()
                        .any(|button| $crate::player_ui::defaults::is_belt_slot_key(&button.key))
                });
                if has_belt {
                    // Proyectos guardados con la conversi�n isotr�pica anterior:
                    // reparar in situ las casillas aplastadas (firma exacta del
                    // bug) sin tocar elementos ya corregidos ni retoques manuales.
                    if let (Some(buttons), Some(texts)) = (
                        self.player_ui_buttons.get_mut(key),
                        self.player_ui_text_boxes.get_mut(key),
                    ) {
                        $crate::player_ui::repair_legacy_template_geometry(buttons, texts);
                    } else if let Some(buttons) = self.player_ui_buttons.get_mut(key) {
                        $crate::player_ui::repair_legacy_template_geometry(buttons, &mut []);
                    }
                    return;
                }
                let start_id = self.player_ui_text_next_id.max($id_floor);
                let (buttons, texts) = $crate::player_ui::belt_hud_elements(start_id);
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
            /// (`engine.set_belt_active`): casillas `belt_*` v�a `visible` y sus
            /// textos-n�mero v�a alfa, en una sola operaci�n (helper puro en core).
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
                    $crate::player_ui::set_belt_group_visible(buttons, texts, active);
                } else if let Some(buttons) = self.player_ui_buttons.get_mut(&key) {
                    $crate::player_ui::set_belt_group_visible(buttons, &mut [], active);
                } else {
                    return;
                }
                self.rebuild_player_ui_overlay();
            }

            /// Pantalla de men� �Inventory� por defecto (plantilla `inventory`,
            /// `open_key` TAB) si a�n no hay panel de inventario ni ninguna
            /// pantalla `Inventory*` registrada. Los elementos borrados de una
            /// pantalla registrada no se vuelven a sembrar; si el usuario borra
            /// la pantalla entera y recarga, el `ensure` la recrea.
            pub(crate) fn ensure_default_inventory_menu(&mut self) {
                use $crate::editor_defaults::player_ui::{
                    DEFAULT_INVENTORY_MENU_SCREEN_ID, DEFAULT_INVENTORY_MENU_SCREEN_NAME,
                    DEFAULT_INVENTORY_OPEN_KEY, is_inventory_screen_name,
                };
                let key = format!("menu:{DEFAULT_INVENTORY_MENU_SCREEN_ID}");
                let has_panel = self.player_ui_buttons.get(&key).is_some_and(|buttons| {
                    $crate::player_ui::defaults::slice_has_inventory_panel(buttons)
                });
                // El antiguo bot�n ficticio `inventory_close` no existe en la
                // plantilla vigente (el cierre real es TAB/ESC): eliminarlo de la
                // pantalla reservada si est� presente (idempotente).
                if let Some(buttons) = self.player_ui_buttons.get_mut(&key) {
                    $crate::player_ui::remove_inventory_close_button(buttons);
                }
                if has_panel {
                    // Igual que el cintur�n: reparar el inventario guardado con la
                    // conversi�n isotr�pica anterior (casillas aplastadas) y migrar
                    // la plantilla anterior de 56 px a la geometr�a vigente.
                    if let (Some(buttons), Some(texts)) = (
                        self.player_ui_buttons.get_mut(&key),
                        self.player_ui_text_boxes.get_mut(&key),
                    ) {
                        $crate::player_ui::repair_legacy_template_geometry(buttons, texts);
                    } else if let Some(buttons) = self.player_ui_buttons.get_mut(&key) {
                        $crate::player_ui::repair_legacy_template_geometry(buttons, &mut []);
                    }
                }
                // Mismo upgrade para cualquier pantalla �Inventory*� registrada con
                // otro id: la reparaci�n es idempotente y no toca retoques manuales.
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
                        $crate::player_ui::remove_inventory_close_button(buttons);
                    }
                    if let (Some(buttons), Some(texts)) = (
                        self.player_ui_buttons.get_mut(&inventory_key),
                        self.player_ui_text_boxes.get_mut(&inventory_key),
                    ) {
                        $crate::player_ui::repair_legacy_template_geometry(buttons, texts);
                    } else if let Some(buttons) = self.player_ui_buttons.get_mut(&inventory_key) {
                        $crate::player_ui::repair_legacy_template_geometry(buttons, &mut []);
                    }
                }
                // A registered screen was already seeded: whatever is missing
                // from it was deleted by the user. Loaders must sync the saved
                // menus before calling this.
                let already_registered = self
                    .player_ui_menu_screen_names
                    .contains_key(DEFAULT_INVENTORY_MENU_SCREEN_ID)
                    || self
                        .player_ui_menu_screen_names
                        .values()
                        .any(|name| is_inventory_screen_name(name));
                if !has_panel && !already_registered {
                    let start_id = self.player_ui_text_next_id.max($id_floor);
                    let (buttons, texts) = $crate::player_ui::inventory_hud_elements(start_id);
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
                // mapas desde su cat�logo (que ya siembra la misma pantalla).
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
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_life_bar_sits_top_left_at_reference_margin() {
        let bar = default_life_bar(7, 3, "life");
        assert_eq!(bar.key, "life");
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
        let mut bars = vec![default_life_bar(12, 5, "life_12")];
        assert!(ensure_default_life_bar_in(&mut bars, 99, 5));
        assert_eq!(bars[0].key, "life");
        // Segunda pasada: ya es la can�nica, no queda nada que migrar.
        assert!(!ensure_default_life_bar_in(&mut bars, 99, 5));
        assert_eq!(bars[0].key, "life");
    }

    #[test]
    fn ensure_life_bar_never_renames_user_keys_or_collides() {
        // Clave puesta por el usuario: intacta.
        let mut bars = vec![default_life_bar(12, 5, "salud")];
        assert!(!ensure_default_life_bar_in(&mut bars, 99, 5));
        assert_eq!(bars[0].key, "salud");

        // Otra barra ya usa "life": la autogenerada se queda como est�.
        let mut bars = vec![
            default_life_bar(3, 5, "life"),
            default_life_bar(12, 6, "life_12"),
        ];
        assert!(!ensure_default_life_bar_in(&mut bars, 99, 5));
        assert_eq!(bars[1].key, "life_12");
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

        let (belt_buttons, _) = crate::player_ui::belt_hud_elements(50);
        assert!(belt_buttons.iter().all(|b| is_belt_slot_key(&b.key)));
        assert!(!slice_has_inventory_panel(&belt_buttons));

        let (inventory_buttons, _) = crate::player_ui::inventory_hud_elements(50);
        assert!(slice_has_inventory_panel(&inventory_buttons));
    }
}

#[cfg(test)]
mod inventory_seed_tests {
    mod harness {
        mod hud_layers {
            pub use crate::player_ui::hud_layers::next_z_index_for_screen;
        }

        pub mod state {
            use std::collections::HashMap;

            use crate::player_ui::{
                PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject, PlayerUiTextBox,
            };

            #[derive(Default)]
            pub struct State {
                pub player_ui_buttons: HashMap<String, Vec<PlayerUiButton>>,
                pub player_ui_text_boxes: HashMap<String, Vec<PlayerUiTextBox>>,
                pub player_ui_images: HashMap<String, Vec<PlayerUiImage>>,
                pub player_ui_objects: HashMap<String, Vec<PlayerUiObject>>,
                pub player_ui_life_bars: HashMap<String, Vec<PlayerUiLifeBar>>,
                pub player_ui_text_next_id: u32,
                pub player_ui_active_player_screen_id: Option<String>,
                pub player_ui_menu_screen_names: HashMap<String, String>,
                pub player_ui_menu_screen_scripts: HashMap<String, String>,
                pub player_ui_menu_screen_open_keys: HashMap<String, String>,
            }

            impl State {
                fn player_ui_screen_key(&self) -> Option<String> {
                    None
                }

                fn rebuild_player_ui_overlay(&mut self) {}

                pub fn seed_inventory(&mut self) {
                    self.ensure_default_inventory_menu();
                }

                pub fn seed_hud(&mut self, key: &str) {
                    self.ensure_default_life_bar(key);
                    self.ensure_default_belt(key);
                }
            }

            crate::impl_player_ui_default_hud!(State, 1u32);
        }
    }

    use harness::state::State;

    const KEY: &str = "menu:menu-inventory";

    #[test]
    fn deleted_inventory_elements_are_not_seeded_again() {
        let mut state = State::default();
        state.seed_inventory();
        let seeded = state.player_ui_buttons[KEY].len();
        assert!(seeded > 1);

        // The user removes the panel, a slot and every text, then reopens.
        let buttons = state.player_ui_buttons.get_mut(KEY).unwrap();
        buttons.retain(|button| button.key != "inventory_panel" && button.key != "slot_1");
        state.player_ui_text_boxes.remove(KEY);
        state.seed_inventory();

        assert_eq!(state.player_ui_buttons[KEY].len(), seeded - 2);
        assert!(!state.player_ui_text_boxes.contains_key(KEY));

        // Deleting everything keeps the screen empty.
        state.player_ui_buttons.remove(KEY);
        state.seed_inventory();
        assert!(!state.player_ui_buttons.contains_key(KEY));
    }

    #[test]
    fn an_unregistered_inventory_screen_is_still_seeded() {
        let mut state = State::default();
        state
            .player_ui_menu_screen_names
            .insert("menu".to_string(), "Settings".to_string());
        state.seed_inventory();
        assert!(!state.player_ui_buttons[KEY].is_empty());
        assert!(!state.player_ui_text_boxes[KEY].is_empty());
    }

    #[test]
    fn the_rest_of_the_default_hud_leaves_the_inventory_alone() {
        let mut state = State {
            player_ui_active_player_screen_id: Some("hud".to_string()),
            ..State::default()
        };
        state.seed_hud("player:hud");
        state.set_belt_active(false);
        assert!(!state.player_ui_buttons["player:hud"][0].visible);
        assert!(!state.player_ui_buttons.contains_key(KEY));
    }
}
