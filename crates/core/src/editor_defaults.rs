//! Editor defaults owned by the engine (scene names, entity labels, etc.).

/// English prefixes for numbered editor entity names (`Scenario_01`, …).
pub mod entity_label {
    pub const SCENARIO: &str = "Scenario";
    pub const CHARACTER: &str = "Character";
    pub const OBJECT: &str = "Object";
    pub const ENVIRONMENT: &str = "Environment";
    pub const COLLIDER: &str = "Collider";
    pub const EXECUTION_AREA: &str = "ExecutionArea";
    pub const BACKGROUND: &str = "Background";
    pub const SUN: &str = "Sun";
    pub const BOX: &str = "Box";
    pub const GROUND: &str = "Ground";
    pub const PLAYER: &str = "Player";
    pub const BALL: &str = "Ball";
    pub const REFLECTION_PROBE: &str = "RefProbe";
    pub const WEAPON: &str = "Weapon";
    pub const PROJECTILE: &str = "Projectile";
    pub const ANIMAL: &str = "Animal";
    pub const CREATURE: &str = "Creature";
}

/// Player UI por defecto en plantillas 2D y 3D.
pub mod player_ui {
    pub const DEFAULT_2D_PLAYER_UI_SCREEN_ID: &str = "hud-01";
    pub const DEFAULT_2D_PLAYER_UI_SCREEN_NAME: &str = "Player UI 01";
    pub const DEFAULT_3D_PLAYER_UI_SCREEN_ID: &str = "player-hud-01";
    pub const DEFAULT_3D_PLAYER_UI_SCREEN_NAME: &str = "crosshair";
    // The settings menu of both engines (the names predate the 2D one).
    pub const DEFAULT_3D_MENU_SCREEN_ID: &str = "menu-settings";
    pub const DEFAULT_3D_MENU_SCREEN_NAME: &str = "Settings";
    pub const DEFAULT_CROSSHAIR_H_OBJECT_ID: u32 = 1;
    pub const DEFAULT_CROSSHAIR_V_OBJECT_ID: u32 = 2;
    pub const DEFAULT_INVENTORY_MENU_SCREEN_ID: &str = "menu-inventory";
    pub const DEFAULT_INVENTORY_MENU_SCREEN_NAME: &str = "Inventory";
    pub const DEFAULT_INVENTORY_OPEN_KEY: &str = "TAB";

    /// Pantalla de inventario (por defecto o creada desde el acordeón
    /// «Inventory»): nombre `Inventory`/`Inventory 2`/… por prefijo.
    pub fn is_inventory_screen_name(name: &str) -> bool {
        name.trim().to_ascii_lowercase().starts_with(
            DEFAULT_INVENTORY_MENU_SCREEN_NAME
                .to_ascii_lowercase()
                .as_str(),
        )
    }

    /// Excepción TAB: la pantalla de inventario por defecto (id reservado)
    /// o cualquier pantalla `Inventory*` conserva TAB al sincronizar menús;
    /// el resto de pantallas sigue migrando TAB→ESC.
    pub fn is_inventory_menu_screen(screen_id: &str, screen_name: &str) -> bool {
        screen_id == DEFAULT_INVENTORY_MENU_SCREEN_ID || is_inventory_screen_name(screen_name)
    }

    const CROSSHAIR_THICKNESS: f32 = 0.0018;
    const CROSSHAIR_HALF_W: f32 = 0.018;
    const CROSSHAIR_HALF_H: f32 = 0.028;

    /// Barra horizontal del crosshair (rectángulo delgado en NDC).
    pub fn default_crosshair_horizontal_vertices() -> Vec<[f32; 2]> {
        let t = CROSSHAIR_THICKNESS;
        let hw = CROSSHAIR_HALF_W;
        vec![[-hw, -t], [hw, -t], [hw, t], [-hw, t]]
    }

    /// Barra vertical del crosshair (rectángulo delgado en NDC).
    pub fn default_crosshair_vertical_vertices() -> Vec<[f32; 2]> {
        let t = CROSSHAIR_THICKNESS;
        let hh = CROSSHAIR_HALF_H;
        vec![[-t, -hh], [t, -hh], [t, hh], [-t, hh]]
    }

    pub const DEFAULT_CROSSHAIR_FILL: [f32; 4] = [1.0, 1.0, 1.0, 0.92];
}

/// Default name for a project scene (`Scene-01`, `Scene-02`, …).
pub fn default_scene_name(scene_id: u32) -> String {
    format!("Scene-{scene_id:02}")
}

/// Next numbered entity label: `{base}_01`, `{base}_02`, …
pub fn next_numbered_entity_label(
    base: &str,
    existing_names: impl IntoIterator<Item = impl AsRef<str>>,
) -> String {
    let clean_base = base.trim();
    let prefix = format!("{clean_base}_");
    let mut max_suffix: u32 = 0;

    for name in existing_names {
        let current = name.as_ref().trim();
        if let Some(rest) = current.strip_prefix(&prefix)
            && let Ok(n) = rest.parse::<u32>()
        {
            max_suffix = max_suffix.max(n);
        }
    }

    format!("{clean_base}_{:02}", max_suffix.saturating_add(1))
}

/// Infiere categoría manifest desde etiqueta numerada (`Environment_04` → `environment`).
pub fn infer_entity_category_from_numbered_name(name: &str) -> Option<&'static str> {
    let base = name.split('_').next()?.trim();
    match base {
        "Environment" | "Scenario" => Some("environment"),
        "Object" => Some("object"),
        "Character" => Some("character"),
        "Weapon" => Some("weapon"),
        "Projectile" => Some("projectile"),
        "Animal" => Some("animal"),
        "Creature" => Some("creature"),
        "Player" => Some("player"),
        "Sun" => Some("sun"),
        "Ground" => Some("ground"),
        "Ball" => Some("object"),
        _ => None,
    }
}

/// Prefijo de nombre numerado según categoría de entidad del editor.
pub fn entity_label_for_category(entity_category: Option<&str>) -> &'static str {
    match entity_category {
        Some("environment") => entity_label::ENVIRONMENT,
        Some("character") | Some("player") => entity_label::CHARACTER,
        Some("object") => entity_label::OBJECT,
        Some("weapon") => entity_label::WEAPON,
        Some("projectile") => entity_label::PROJECTILE,
        Some("animal") => entity_label::ANIMAL,
        Some("creature") => entity_label::CREATURE,
        Some("sun") => entity_label::SUN,
        Some("ground") => entity_label::GROUND,
        _ => entity_label::OBJECT,
    }
}

/// Prefijo de nombre al instanciar: `entity_category` manda; si falta, usa `kind` IPC (`character` → Character_*).
pub fn entity_label_for_spawn(kind: &str, entity_category: Option<&str>) -> &'static str {
    if entity_category.is_some() {
        return entity_label_for_category(entity_category);
    }
    match kind {
        "character" => entity_label::CHARACTER,
        "scenario" => entity_label::SCENARIO,
        _ => entity_label::OBJECT,
    }
}

/// Default control bindings of the 3D play character (`[Player]`).
///
/// With no scripted bindings saved, the 3D play controller applies raw
/// hardware input for exactly these keys (movement W/S/A/D, sprint SHIFT,
/// jump SPACE) with the engine constants below (speed 4, sprint x3, jump 6).
/// The editor listings reflect these effective defaults in that case; any
/// saved binding with a script source takes over wholesale. 2D has no
/// engine defaults: its player only moves through saved bindings.
pub mod controls {
    use std::collections::HashMap;

    use crate::ipc::types::{ControlBindingsData, ControlScriptData};

    /// Keyboard keys applied by default for the 3D play character, in
    /// display order.
    pub const DEFAULT_PLAY_CHARACTER_KEYBOARD_KEYS: [&str; 6] =
        ["W", "S", "A", "D", "SHIFT", "SPACE"];

    fn fp_move() -> String {
        "let WALK_SPEED = 4;\nengine.fp_set_walk_speed(WALK_SPEED);\n".to_string()
    }

    fn fp_sprint() -> String {
        "let SPRINT_MULTIPLIER = 3;\nengine.fp_set_sprint_multiplier(SPRINT_MULTIPLIER);\n"
            .to_string()
    }

    fn fp_jump() -> String {
        "let JUMP_SPEED = 6;\nengine.fp_set_jump_speed(JUMP_SPEED);\nengine.fp_jump();\n"
            .to_string()
    }

    /// Effective default bindings of the 3D play character: movement,
    /// sprint and jump on keyboard/mouse; no gamepad defaults.
    pub fn default_play_character_control_bindings() -> ControlBindingsData {
        let script = |name: &str, source: String| ControlScriptData {
            name: name.to_string(),
            source,
        };
        let mut keyboard_mouse = HashMap::new();
        for key in ["W", "S", "A", "D"] {
            keyboard_mouse.insert(key.to_string(), script("fp_move", fp_move()));
        }
        keyboard_mouse.insert("SHIFT".to_string(), script("fp_sprint", fp_sprint()));
        keyboard_mouse.insert("SPACE".to_string(), script("fp_jump", fp_jump()));
        ControlBindingsData {
            keyboard_mouse,
            gamepad: HashMap::new(),
        }
    }
}

pub fn resolve_entity_display_name(
    requested: &str,
    default_base: &str,
    existing_names: impl IntoIterator<Item = impl AsRef<str>>,
) -> String {
    if requested.trim().is_empty() {
        next_numbered_entity_label(default_base, existing_names)
    } else {
        requested.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::controls::{
        DEFAULT_PLAY_CHARACTER_KEYBOARD_KEYS, default_play_character_control_bindings,
    };
    use super::{
        default_scene_name, entity_label, infer_entity_category_from_numbered_name,
        next_numbered_entity_label, resolve_entity_display_name,
    };
    use crate::ipc::types::{ControlBindingsData, ControlScriptData};

    #[test]
    fn default_scene_name_zero_padded() {
        assert_eq!(default_scene_name(1), "Scene-01");
        assert_eq!(default_scene_name(12), "Scene-12");
    }

    #[test]
    fn next_numbered_entity_label_increments() {
        let names = ["Scenario_01", "Scenario_03", "Other_01"];
        assert_eq!(
            next_numbered_entity_label(entity_label::SCENARIO, names),
            "Scenario_04"
        );
    }

    #[test]
    fn infer_entity_category_from_numbered_name_prefix() {
        assert_eq!(
            infer_entity_category_from_numbered_name("Environment_04"),
            Some("environment")
        );
        assert_eq!(
            infer_entity_category_from_numbered_name("Object_02"),
            Some("object")
        );
        assert_eq!(
            infer_entity_category_from_numbered_name("Animal_03"),
            Some("animal")
        );
        assert_eq!(
            infer_entity_category_from_numbered_name("Creature_04"),
            Some("creature")
        );
    }

    #[test]
    fn resolve_entity_display_name_uses_default_when_empty() {
        assert_eq!(
            resolve_entity_display_name("", entity_label::SUN, ["Sun_01"]),
            "Sun_02"
        );
        assert_eq!(
            resolve_entity_display_name(
                "Custom Sun",
                entity_label::SUN,
                std::iter::empty::<&str>()
            ),
            "Custom Sun"
        );
    }

    #[test]
    fn default_play_character_bindings_cover_movement_sprint_and_jump() {
        let bindings = default_play_character_control_bindings();
        let mut keys: Vec<&str> = bindings.keyboard_mouse.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["A", "D", "S", "SHIFT", "SPACE", "W"]);
        let mut listed = DEFAULT_PLAY_CHARACTER_KEYBOARD_KEYS.to_vec();
        listed.sort_unstable();
        assert_eq!(listed, keys);
        assert!(bindings.gamepad.is_empty());
        assert!(bindings.has_scripted_bindings());
        assert_eq!(
            bindings.keyboard_mouse["W"].source,
            "let WALK_SPEED = 4;\nengine.fp_set_walk_speed(WALK_SPEED);\n"
        );
        assert_eq!(bindings.keyboard_mouse["SHIFT"].name, "fp_sprint");
        assert_eq!(bindings.keyboard_mouse["SPACE"].name, "fp_jump");
    }

    #[test]
    fn has_scripted_bindings_requires_a_non_empty_source() {
        assert!(!ControlBindingsData::default().has_scripted_bindings());
        let script = |source: &str| ControlScriptData {
            name: "walk".to_string(),
            source: source.to_string(),
        };
        let mut bindings = ControlBindingsData::default();
        bindings.keyboard_mouse.insert("W".to_string(), script(""));
        assert!(!bindings.has_scripted_bindings());
        bindings
            .keyboard_mouse
            .insert("W".to_string(), script("  x  "));
        assert!(bindings.has_scripted_bindings());
        let mut gamepad_only = ControlBindingsData::default();
        gamepad_only
            .gamepad
            .insert("A".to_string(), script("engine.log(1);"));
        assert!(gamepad_only.has_scripted_bindings());
    }
}
