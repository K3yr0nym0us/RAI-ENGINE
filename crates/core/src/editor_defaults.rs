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
    /// Script of the inventory menu of a new project.
    pub const DEFAULT_INVENTORY_MENU_SCRIPT: &str = r#"// INVENTORY
// Slot numbers are shared: belt_3 and slot_3 are the same place.

// A slot dragged onto another one with the mouse: move it there (when both
// are taken they swap). An empty slot or anything else does nothing.
fn on_ui_drop(from_id, to_id) {
    engine.move_item(engine.ui_slot(from_id), engine.ui_slot(to_id));
}

// With the pointer over a slot, 1 to 9 send its item to that belt slot.
fn on_ui_key(key, hovered_id) {
    engine.move_item(engine.ui_slot(hovered_id), parse_int(key));
}"#;

    /// Ids of menu screens created from the Inventory accordion.
    pub const INVENTORY_SCREEN_ID_PREFIX: &str = "inv_";

    /// Whether a menu screen is an inventory: by its stable id, never by its
    /// display name, so renaming or repeating a name changes nothing.
    pub fn is_inventory_menu_screen(screen_id: &str) -> bool {
        screen_id == DEFAULT_INVENTORY_MENU_SCREEN_ID
            || screen_id.starts_with(INVENTORY_SCREEN_ID_PREFIX)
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
/// Items the 3D weapon demo registers and scripts refer to by id.
pub mod items {
    pub const DEMO_PISTOL_ID: &str = "itm_demo_pistol";
    pub const DEMO_RIFLE_ID: &str = "itm_demo_rifle";
    pub const DEMO_SNIPER_ID: &str = "itm_demo_sniper";
    pub const DEMO_BULLETS_ID: &str = "itm_demo_bullets";

    /// Demo item ids with their display names.
    pub const DEMO_ITEMS: [(&str, &str); 4] = [
        (DEMO_PISTOL_ID, "Pistol"),
        (DEMO_RIFLE_ID, "Rifle"),
        (DEMO_SNIPER_ID, "Sniper"),
        (DEMO_BULLETS_ID, "Bullets"),
    ];
}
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
/// The default scripts name each action (`engine.fp_move` and friends), so
/// they keep working on any key.
/// The editor listings reflect these effective defaults in that case; any
/// saved binding with a script source takes over wholesale. 2D has no
/// engine defaults: its player only moves through saved bindings.
pub mod controls {
    use std::collections::HashMap;

    use crate::ipc::types::{ControlBindingsData, ControlScriptData};

    /// Keys bound on a new 3D play character, in display order.
    pub const DEFAULT_PLAY_CHARACTER_KEYBOARD_KEYS: [&str; 9] = [
        "W",
        "S",
        "A",
        "D",
        "SHIFT",
        "SPACE",
        "CTRL",
        "E",
        "MOUSE_RIGHT",
    ];

    /// Name of the entity script that animates idle, jumps and falls.
    pub const DEFAULT_PLAY_CHARACTER_SCRIPT: &str = "player_base_animation";

    /// Replaces the bundled player's clip source names with their stable animation ids.
    fn with_animation_ids(source: &str) -> String {
        const CLIPS: [&str; 9] = [
            "Idle_Loop",
            "Walk_Loop",
            "Sprint_Loop",
            "Crouch_Idle_Loop",
            "Crouch_Fwd_Loop",
            "Jump_Start",
            "Jump_Loop",
            "Jump_Land",
            "PickUp_Table",
        ];
        let mut out = source.to_string();
        for name in CLIPS {
            out = out.replace(
                &format!("\"{name}\""),
                &format!("\"{}\"", crate::resource_id::stable_animation_id(name)),
            );
        }
        for name in ["Pistol_Aim_Up", "Pistol_Aim_Down", "Pistol_Aim_Neutral"] {
            out = out.replace(
                &format!("\"{name}\""),
                &format!("\"{}\"", crate::resource_id::stable_animation_id(name)),
            );
        }
        out
    }

    // The scripts below are what a new project shows in the Controls panel.
    // Their comments are the user's guide: the key or button only decides
    // WHEN a script runs; the calls inside decide WHAT the player does.

    /// Walking script: `forward` and `right` are the direction, `priority`
    /// and `speed` tell the animations of the four directions apart.
    fn fp_walk(forward: i8, right: i8, priority: u32, speed: &str) -> String {
        with_animation_ids(&format!(
            r#"// Runs every frame while the key or button is held.
// You can bind this script to any key: the direction is written here.

// fp_move(forward, right): each value goes from -1 to 1.
//   forward:  1 = ahead, -1 = back
//   right:    1 = right, -1 = left
engine.fp_move({forward}, {right});

// Walking speed, in metres per second.
let WALK_SPEED = 4;
engine.fp_set_walk_speed(WALK_SPEED);

// Animation: request_animation_ex(who, clip, priority, speed, loop).
// The highest priority wins; a negative speed plays the clip backwards.
let clip = if engine.fp_is_crouching() {{ "Crouch_Fwd_Loop" }} else {{ "Walk_Loop" }};
engine.request_animation_ex(entity.id, clip, {priority}, {speed}, true);
"#
        ))
    }

    const FP_SPRINT: &str = r#"// Runs every frame while the key or button is held.
// fp_sprint() makes this frame a run: walk speed x the multiplier.
engine.fp_sprint();

let SPRINT_MULTIPLIER = 3;
engine.fp_set_sprint_multiplier(SPRINT_MULTIPLIER);

// The running animation only when moving forward and standing.
if engine.fp_is_moving() && !engine.fp_is_moving_back() && !engine.fp_is_crouching() {
    engine.request_animation(entity.id, "Sprint_Loop", 40);
}
"#;

    const FP_JUMP: &str = r#"// Runs every frame while the key or button is held.
// How fast the jump starts upwards.
let JUMP_SPEED = 6;
engine.fp_set_jump_speed(JUMP_SPEED);

// Jumps once per press, only from the floor. In deep water it swims up.
engine.fp_jump();

if engine.fp_is_on_floor() && !engine.fp_is_crouching() {
    engine.request_animation_ex(entity.id, "Jump_Start", 60, 1.0, false);
}
"#;

    const FP_CROUCH: &str = r#"// Runs every frame while the key or button is held.
// Crouches. In deep water it dives.
engine.fp_crouch();

// Speed while crouched.
let CROUCH_SPEED = 2;
engine.fp_set_crouch_speed(CROUCH_SPEED);

// Low priority: walking crouched replaces this still pose.
engine.request_animation(entity.id, "Crouch_Idle_Loop", 5);
"#;

    const FP_PICKUP: &str = r#"// on_press runs once each time the key or button goes down.
fn on_press(entity, control_key) {
    // This control never walks, whatever key you put it on.
    engine.fp_move(0, 0);

    if !engine.fp_is_crouching() {
        engine.play_animation_once(entity.id, "PickUp_Table", 36);
    }
}
"#;

    const FP_AIM: &str = r#"// Runs every frame while the key or button is held.
// This control never walks, whatever key you put it on.
engine.fp_move(0, 0);

if !engine.fp_is_crouching() {
    // Where the player looks, in radians: up is positive.
    let pitch = engine.fp_look_pitch();
    let clip = if pitch > 0.35 {
        "Pistol_Aim_Up"
    } else if pitch < -0.35 {
        "Pistol_Aim_Down"
    } else {
        "Pistol_Aim_Neutral"
    };
    engine.request_animation(entity.id, clip, 35);
}
"#;

    const FP_BASE_ANIMATION: &str = r#"// Script of the player itself: update runs every frame.
// It asks for the animations that no key asks for.
// Priorities: idle 0, crouch 5, strafe 10, back 20, walk 30, aim 35,
// pick up 36, sprint 40, land 45, jump 60, air 61.
fn update(entity, dt) {
    // In the air (the short wait ignores steps and small bumps).
    if !engine.fp_is_on_floor() && (engine.fp_is_rising() || engine.fp_air_time() > 0.15) {
        if engine.fp_is_rising() && engine.fp_air_time() < 0.2 {
            engine.request_animation_ex(entity.id, "Jump_Start", 60, 1.0, false);
        } else {
            engine.request_animation(entity.id, "Jump_Loop", 61);
        }
    } else if engine.fp_is_crouching() {
        engine.request_animation(entity.id, "Crouch_Idle_Loop", 5);
    } else if !engine.fp_is_moving() && engine.fp_last_air_time() > 0.25 && engine.fp_ground_time() < 0.25 {
        // Just landed after a long enough fall.
        engine.request_animation_ex(entity.id, "Jump_Land", 45, 1.0, false);
    } else {
        engine.request_animation(entity.id, "Idle_Loop", 0);
    }
}
"#;

    /// Entity script of a new 3D play character: `(name, source)`.
    #[must_use]
    pub fn default_play_character_script() -> (&'static str, String) {
        (
            DEFAULT_PLAY_CHARACTER_SCRIPT,
            with_animation_ids(FP_BASE_ANIMATION),
        )
    }

    /// Controls of a new 3D play character, on keyboard and mouse only.
    /// They are ordinary project content from then on.
    #[must_use]
    pub fn default_play_character_control_bindings() -> ControlBindingsData {
        let keyboard_mouse = [
            ("W", "fp_walk_forward", fp_walk(1, 0, 30, "1.0")),
            ("S", "fp_walk_back", fp_walk(-1, 0, 20, "-1.0")),
            ("A", "fp_strafe_left", fp_walk(0, -1, 10, "1.0")),
            ("D", "fp_strafe_right", fp_walk(0, 1, 10, "1.0")),
            ("SHIFT", "fp_sprint", with_animation_ids(FP_SPRINT)),
            ("SPACE", "fp_jump", with_animation_ids(FP_JUMP)),
            ("CTRL", "fp_crouch", with_animation_ids(FP_CROUCH)),
            ("E", "fp_pickup", with_animation_ids(FP_PICKUP)),
            ("MOUSE_RIGHT", "fp_aim", with_animation_ids(FP_AIM)),
        ]
        .into_iter()
        .map(|(key, name, source)| {
            let script = ControlScriptData {
                name: name.to_string(),
                source,
            };
            (key.to_string(), script)
        })
        .collect::<HashMap<_, _>>();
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
    fn default_play_character_scripts_ask_for_their_clips() {
        use crate::scripting::api::ScriptEngineProfile;
        use crate::scripting::script_cmd::ScriptCmd;
        use crate::scripting::script_engine::ScriptEngine;
        use crate::scripting::{PlayCharacterMotion, PlayScriptInput};

        use crate::editor_defaults::controls::default_play_character_script;

        fn clips(commands: Vec<ScriptCmd>) -> Vec<(String, f32, bool)> {
            commands
                .into_iter()
                .filter_map(|cmd| match cmd {
                    ScriptCmd::RequestAnimation {
                        animation_id,
                        speed,
                        once,
                        ..
                    } => Some((animation_id, speed, once)),
                    _ => None,
                })
                .collect()
        }
        let id = crate::resource_id::stable_animation_id;
        let ask = |name: &str| vec![(id(name), 1.0, false)];

        let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
        let grounded = PlayCharacterMotion {
            on_floor: true,
            moving: true,
            ground_time: 1.0,
            ..Default::default()
        };
        let set = |engine: &ScriptEngine, character| {
            engine.set_play_script_input(PlayScriptInput {
                character,
                ..Default::default()
            });
        };
        set(&engine, grounded);

        let bindings = default_play_character_control_bindings();
        let held = |engine: &mut ScriptEngine, key: &str| {
            let script = &bindings.keyboard_mouse[key];
            clips(
                engine
                    .run_control_script_while_held(1, key, &script.name, &script.source, None)
                    .unwrap(),
            )
        };
        assert_eq!(held(&mut engine, "W"), ask("Walk_Loop"));
        assert_eq!(held(&mut engine, "S"), [(id("Walk_Loop"), -1.0, false)]);
        assert_eq!(held(&mut engine, "SHIFT"), ask("Sprint_Loop"));
        assert_eq!(held(&mut engine, "CTRL"), ask("Crouch_Idle_Loop"));
        assert_eq!(held(&mut engine, "MOUSE_RIGHT"), ask("Pistol_Aim_Neutral"));
        assert!(held(&mut engine, "E").is_empty());
        assert_eq!(held(&mut engine, "SPACE").len(), 1);

        let pickup = &bindings.keyboard_mouse["E"];
        let pressed = engine
            .run_control_script_just_pressed(1, "E", &pickup.name, &pickup.source, None)
            .unwrap();
        assert_eq!(clips(pressed), [(id("PickUp_Table"), 1.0, true)]);

        set(
            &engine,
            PlayCharacterMotion {
                crouching: true,
                ..grounded
            },
        );
        assert_eq!(held(&mut engine, "A"), ask("Crouch_Fwd_Loop"));
        assert!(held(&mut engine, "SHIFT").is_empty());

        let (name, source) = default_play_character_script();
        engine.attach_script(1, name, &source).unwrap();
        for (character, clip) in [
            (grounded, "Idle_Loop"),
            (
                PlayCharacterMotion {
                    rising: true,
                    air_time: 0.1,
                    ..Default::default()
                },
                "Jump_Start",
            ),
            (
                PlayCharacterMotion {
                    air_time: 0.4,
                    ..Default::default()
                },
                "Jump_Loop",
            ),
            (
                PlayCharacterMotion {
                    moving: false,
                    ground_time: 0.1,
                    last_air_time: 0.6,
                    ..grounded
                },
                "Jump_Land",
            ),
        ] {
            set(&engine, character);
            let asked = clips(engine.tick(0.016, &Default::default(), None));
            assert_eq!(asked, ask(clip));
        }
    }

    #[test]
    fn default_play_character_bindings_cover_every_control() {
        let bindings = default_play_character_control_bindings();
        let mut keys: Vec<&str> = bindings.keyboard_mouse.keys().map(String::as_str).collect();
        keys.sort_unstable();
        let mut listed = DEFAULT_PLAY_CHARACTER_KEYBOARD_KEYS.to_vec();
        listed.sort_unstable();
        assert_eq!(listed, keys);
        assert!(bindings.gamepad.is_empty());
        assert!(bindings.has_scripted_bindings());
        assert_eq!(bindings.keyboard_mouse["CTRL"].name, "fp_crouch");
        assert_eq!(bindings.keyboard_mouse["MOUSE_RIGHT"].name, "fp_aim");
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
