use super::super::{
    SCRIPT_MAX_ARRAY_LEN, SCRIPT_MAX_CALL_LEVELS, SCRIPT_MAX_MAP_ENTRIES, SCRIPT_MAX_OPERATIONS,
    SCRIPT_MAX_STRING_BYTES,
};
use crate::scripting::api::ScriptEngineProfile;
use crate::scripting::script_cmd::ScriptCmd;
use crate::scripting::script_engine::ScriptEngine;

#[test]
fn console_snippet_drains_damage_and_returns_life_value() {
    for profile in [ScriptEngineProfile::Engine3d, ScriptEngineProfile::Engine2d] {
        let mut se = ScriptEngine::new(profile).unwrap();
        se.sync_life_readback(&std::collections::HashMap::from([(
            crate::player_ui::config::LIFE_BAR_ACTIVE_READBACK_KEY.to_string(),
            100.0,
        )]));
        let (value, cmds) = se
            .eval_console_snippet("engine.damage_life(25.0)")
            .expect("damage snippet");
        assert_eq!(value, None, "damage_life no retorna valor");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 25.0)),
            "expected DamageLife drained, got {cmds:?}"
        );
        // El host aplica el daño y re-sincroniza el readback (centinela de
        // la activa): la consola devuelve el valor ya aplicado.
        se.sync_life_readback(&std::collections::HashMap::from([(
            crate::player_ui::config::LIFE_BAR_ACTIVE_READBACK_KEY.to_string(),
            75.0,
        )]));
        let (value, cmds) = se
            .eval_console_snippet("engine.life()")
            .expect("life snippet");
        assert_eq!(value.as_deref(), Some("75"));
        assert!(cmds.is_empty(), "life no encola comandos, got {cmds:?}");
        // Shim: la forma vieja con clave sigue leyendo la activa.
        let (value, _cmds) = se
            .eval_console_snippet("engine.life(\"life\")")
            .expect("life(key) shim snippet");
        assert_eq!(value.as_deref(), Some("75"));
        assert!(cmds.is_empty(), "life no encola comandos, got {cmds:?}");
    }
}

#[test]
fn console_snippet_life_accepts_integer_literals() {
    // Rhai despacha los literales enteros como i64 y no los convierte a
    // f64 al llamar natives: `50` debe valer igual que `50.0`.
    for profile in [ScriptEngineProfile::Engine3d, ScriptEngineProfile::Engine2d] {
        let mut se = ScriptEngine::new(profile).unwrap();
        let (_, cmds) = se
            .eval_console_snippet("engine.damage_life(50)")
            .expect("damage_life with i64 literal");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 50.0)),
            "expected DamageLife 50.0 from integer, got {cmds:?}"
        );
        let (_, cmds) = se
            .eval_console_snippet("engine.heal_life(10)")
            .expect("heal_life with i64 literal");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::HealLife { amount } if *amount == 10.0)),
            "expected HealLife 10.0 from integer, got {cmds:?}"
        );
        let (_, cmds) = se
            .eval_console_snippet("engine.set_life(75)")
            .expect("set_life with i64 literal");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::SetLife { value } if *value == 75.0)),
            "expected SetLife 75.0 from integer, got {cmds:?}"
        );
        // El float sigue yendo a su registro, sin ambigüedad.
        let (_, cmds) = se
            .eval_console_snippet("engine.damage_life(25.0)")
            .expect("damage_life with f64 literal");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 25.0)),
            "expected DamageLife 25.0 from float, got {cmds:?}"
        );
        // Shim de compatibilidad: la forma vieja (clave, monto) sigue
        // drenando el mismo comando, ignorando la clave.
        let (_, cmds) = se
            .eval_console_snippet("engine.damage_life(\"life\", 50)")
            .expect("damage_life shim (clave, i64)");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 50.0)),
            "expected shim DamageLife 50.0, got {cmds:?}"
        );
        let (_, cmds) = se
            .eval_console_snippet("engine.heal_life(\"cualquier\", 10.0)")
            .expect("heal_life shim (clave, f64)");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::HealLife { amount } if *amount == 10.0)),
            "expected shim HealLife 10.0, got {cmds:?}"
        );
        let (_, cmds) = se
            .eval_console_snippet("engine.set_life(\"life\", 75.0)")
            .expect("set_life shim (clave, f64)");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::SetLife { value } if *value == 75.0)),
            "expected shim SetLife 75.0, got {cmds:?}"
        );
        // No hay natives i32/u32 en la API: los ids son i64 (INT de Rhai) y
        // el literal entero les llega tal cual, sin sobrecarga.
        let (_, cmds) = se
            .eval_console_snippet("engine.stop_animation(3)")
            .expect("stop_animation with i64 literal");
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCmd::StopAnimation { id } if *id == 3)),
            "expected StopAnimation id 3, got {cmds:?}"
        );
    }
}

#[test]
fn console_snippet_float_natives_accept_integers_3d() {
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let (_, cmds) = se
        .eval_console_snippet("engine.set_camera_filter_param(\"vignette\", 2)")
        .expect("camera filter param with i64 literal");
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::SetCameraFilterParam { name, value } if name == "vignette" && *value == 2.0
        )),
        "expected SetCameraFilterParam 2.0, got {cmds:?}"
    );
    let (_, cmds) = se
        .eval_console_snippet("engine.fp_set_walk_speed(3)")
        .expect("fp_set_walk_speed with i64 literal");
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::PlayControllerSetWalkSpeed(speed) if *speed == 3.0)),
        "expected walk speed 3.0, got {cmds:?}"
    );
    // Mixto int/float en un nativo de 4 floats (color RGBA).
    let (_, cmds) = se
        .eval_console_snippet("engine.set_camera_border_color(1, 0.0, 0, 1.0)")
        .expect("border color mixed int/float");
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::SetCameraBorderColor { color } if *color == [1.0, 0.0, 0.0, 1.0]
        )),
        "expected border color [1,0,0,1], got {cmds:?}"
    );
    let (_, cmds) = se
        .eval_console_snippet("engine.ui_set_color(\"title\", 1, 0, 0, 1)")
        .expect("ui_set_color with i64 literals");
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::UiSetColor { key, r, g, b, a }
                if key == "title" && *r == 1.0 && *g == 0.0 && *b == 0.0 && *a == 1.0
        )),
        "expected UiSetColor 1,0,0,1, got {cmds:?}"
    );
    let (_, cmds) = se
        .eval_console_snippet("engine.ui_add_button(\"ok\", \"OK\", 1, 2, 3, 4)")
        .expect("ui_add_button with i64 literals");
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::UiAddButton { key, text, center_x, center_y, width, height }
                if key == "ok" && text == "OK" && *center_x == 1.0 && *center_y == 2.0
                    && *width == 3.0 && *height == 4.0
        )),
        "expected UiAddButton 1,2,3,4, got {cmds:?}"
    );
    let (_, cmds) = se
        .eval_console_snippet("engine.fire_projectile(1, 2, 1, 0.0, 0)")
        .expect("fire_projectile mixed int/float");
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::FireProjectile { template_id, from_id, dir_x, dir_y, dir_z }
                if *template_id == 1 && *from_id == 2 && *dir_x == 1.0 && *dir_y == 0.0 && *dir_z == 0.0
        )),
        "expected FireProjectile 1,2,1,0,0, got {cmds:?}"
    );
}

#[test]
fn console_snippet_float_natives_accept_integers_2d() {
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
    let (_, cmds) = se
        .eval_console_snippet("engine.apply_kinematic_gravity(5, 1, 2.0, 3)")
        .expect("apply_kinematic_gravity mixed int/float");
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::ApplyKinematicGravity { id, speed_x, jump_speed_y, gravity }
                if *id == 5 && *speed_x == 1.0 && *jump_speed_y == 2.0 && *gravity == 3.0
        )),
        "expected ApplyKinematicGravity 5,1,2,3, got {cmds:?}"
    );
    let (_, cmds) = se
        .eval_console_snippet("engine.fire_projectile(1, 2, 1, 0.0, 0)")
        .expect("fire_projectile mixed int/float 2d");
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::FireProjectile { template_id, from_id, dir_x, dir_y, dir_z }
                if *template_id == 1 && *from_id == 2 && *dir_x == 1.0 && *dir_y == 0.0 && *dir_z == 0.0
        )),
        "expected FireProjectile 2d 1,2,1,0,0, got {cmds:?}"
    );
}

#[test]
fn console_snippet_errors_do_not_panic_or_leak_commands() {
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let syntax = se.eval_console_snippet("engine.damage_life(\"life\", )");
    assert!(syntax.is_err(), "syntax error must return Err");
    // Error de runtime tras encolar: lo parcial se descarta.
    let runtime = se.eval_console_snippet("engine.damage_life(\"life\", 5.0); nope()");
    assert!(runtime.is_err(), "runtime error must return Err");
    let (value, cmds) = se.eval_console_snippet("1 + 2").expect("clean snippet");
    assert_eq!(value.as_deref(), Some("3"));
    assert!(cmds.is_empty(), "no commands may leak between snippets");
    assert!(se.eval_console_snippet("  ").is_err());
}

#[test]
fn script_limits_terminate_infinite_loop_and_unbounded_allocation() {
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    assert_eq!(engine.engine.max_operations(), SCRIPT_MAX_OPERATIONS);
    assert_eq!(engine.engine.max_string_size(), SCRIPT_MAX_STRING_BYTES);
    assert_eq!(engine.engine.max_array_size(), SCRIPT_MAX_ARRAY_LEN);
    assert_eq!(engine.engine.max_map_size(), SCRIPT_MAX_MAP_ENTRIES);
    assert_eq!(engine.engine.max_call_levels(), SCRIPT_MAX_CALL_LEVELS);

    let loop_error = engine
        .eval_console_snippet("while true {}")
        .expect_err("infinite loop must be terminated");
    assert!(loop_error.contains("Too many operations"), "{loop_error}");

    let string_error = engine
        .eval_console_snippet(r#"let s = "x"; while true { s = s + s; }"#)
        .expect_err("unbounded string growth must be rejected");
    assert!(
        string_error.contains("too large") || string_error.contains("Too many operations"),
        "{string_error}"
    );

    let array_error = engine
        .eval_console_snippet("let a = []; while true { a.push(a.len()); }")
        .expect_err("unbounded array growth must be rejected");
    assert!(
        array_error.contains("too large") || array_error.contains("Too many operations"),
        "{array_error}"
    );
}
