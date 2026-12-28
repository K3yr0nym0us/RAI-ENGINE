use std::collections::HashMap;

use super::*;
use crate::scripting::api::{
    ScriptApiContext, ScriptEngineProfile, register_native_api, wrap_user_source,
};
use crate::scripting::script_cmd::ScriptCmd;
use crate::scripting::script_engine::ScriptEngine;
use rhai::Engine;

#[test]
fn default_fp_move_control_compiles() {
    let source =
        "let WALK_SPEED = 4;\nengine.fp_set_walk_speed(WALK_SPEED);\nengine.fp_press_key(\"W\");\n";
    compile_control(ScriptEngineProfile::Engine3d, source).expect("fp move control");
}

#[test]
fn control_bare_body_produces_fp_press_key() {
    let source = "let WALK_SPEED = 4.0;\nengine.fp_set_walk_speed(WALK_SPEED);\nengine.fp_press_key(\"W\");\n";
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let cmds = se
        .run_control_script_while_held(1, "W", "fp_move_forward", source, None)
        .expect("run bare body");
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::PlayControllerPressKey { key } if key == "W")),
        "expected fp_press_key cmd, got {cmds:?}"
    );
}

#[test]
fn control_bare_body_int_walk_speed_produces_fp_press_key() {
    let source =
        "let WALK_SPEED = 4;\nengine.fp_set_walk_speed(WALK_SPEED);\nengine.fp_press_key(\"S\");\n";
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let cmds = se
        .run_control_script_while_held(1, "S", "fp_move_back", source, None)
        .expect("run bare body with int walk speed");
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::PlayControllerSetWalkSpeed(s) if (*s - 4.0).abs() < f32::EPSILON
        )),
        "expected walk speed cmd, got {cmds:?}"
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::PlayControllerPressKey { key } if key == "S")),
        "expected fp_press_key cmd, got {cmds:?}"
    );
}

#[test]
fn entity_on_start_callback_sees_engine() {
    let source = r#"fn on_start(entity) {
    engine.log("started");
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.attach_script(1, "test_entity", source).expect("attach");
    let cmds = se.tick(0.016, &HashMap::new(), None);
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::Log { message } if message == "started")),
        "expected log cmd from on_start, got {cmds:?}"
    );
}

#[test]
fn control_on_keep_callback_produces_fp_press_key() {
    let source = r#"fn on_keep(entity, control_key) {
    engine.fp_press_key("W");
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let cmds = se
        .run_control_script_while_held(1, "W", "fp_move_callback", source, None)
        .expect("run on_keep callback");
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::PlayControllerPressKey { key } if key == "W")),
        "expected fp_press_key cmd, got {cmds:?}"
    );
}

#[test]
fn entity_update_int_move_entity_produces_cmd() {
    let source = r#"fn update(entity, dt) {
    engine.move_entity(entity.id, 4, 1, 0);
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
    se.attach_script(1, "move_right", source).expect("attach");
    let cmds = se.tick(0.016, &HashMap::new(), None);
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::MoveEntity { id: 1, speed, dir_x, dir_y }
                if *speed == 4.0 && *dir_x == 1.0 && *dir_y == 0.0
        )),
        "expected move_entity cmd, got {cmds:?}"
    );
}

#[test]
fn control_move_control_maps_binding_key() {
    let source = r#"fn on_keep(entity, control_key) {
    engine.move_control(entity.id, 7.0);
    engine.play_animation(entity.id, "Run");
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
    let cmds = se
        .run_control_script_while_held(1, "D", "move_right", source, None)
        .expect("run move_control");
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::MoveEntity { id: 1, speed, dir_x, dir_y }
                if (*speed - 7.0).abs() < f32::EPSILON && *dir_x == 1.0 && *dir_y == 0.0
        )),
        "expected move_entity from move_control, got {cmds:?}"
    );
}

#[test]
fn scene_on_scene_start_callback_sees_engine() {
    let source = r#"fn on_scene_start() {
    engine.log("scene ready");
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.load_scene_script(1, source).expect("load scene");
    let cmds = se.on_scene_play_start();
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::Log { message } if message == "scene ready")),
        "expected log cmd from on_scene_start, got {cmds:?}"
    );
}

#[test]
fn scene_on_footstep_receives_event_and_plays_footstep() {
    let source = r#"fn on_footstep(event) {
    if event.material == "mud" {
        engine.play_footstep(event.material, "footstep_mud_1", event.x, event.y, event.z, event.intensity);
        engine.set_footstep_setting("volume.mud", 0.5);
        engine.set_footstep_entity(event.entity, true, 0.8);
    }
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.load_scene_script(1, source).expect("load scene");
    let event = crate::footsteps::FootstepEvent {
        entity: 5,
        foot: crate::footsteps::FootstepFoot::Right,
        position: [1.5, 0.0, -2.0],
        material: crate::footsteps::FootstepMaterial::Mud,
        speed: 4.0,
        intensity: 1.2,
    };
    let cmds = se.run_scene_footstep_event(&event);
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::PlayFootstep { material, sound, position, volume }
            if material == "mud"
                && sound == "footstep_mud_1"
                && *position == [1.5, 0.0, -2.0]
                && (*volume - 1.2).abs() < 1e-5
        )),
        "expected footstep cmd, got {cmds:?}"
    );
    assert!(cmds.iter().any(|c| matches!(
        c,
        ScriptCmd::SetFootstepSetting { key, value }
        if key == "volume.mud" && (*value - 0.5).abs() < 1e-5
    )));
    assert!(cmds.iter().any(|c| matches!(
        c,
        ScriptCmd::SetFootstepEntity { id: 5, enabled: true, intensity }
        if (*intensity - 0.8).abs() < 1e-5
    )));
}

#[test]
fn scene_footstep_script_chooses_a_variation_by_material_and_foot() {
    let source = r#"fn on_footstep(event) {
    let sounds = #{ "grass": ["footstep_grass_1", "footstep_grass_2"], "water": ["footstep_water_1"] };
    let list = sounds[event.material];
    let side = if event.foot == "right" { 1 } else { 0 };
    let index = (event.entity + side) % list.len();
    engine.play_footstep(event.material, list[index], event.x, event.y, event.z, event.intensity);
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.load_scene_script(1, source).expect("load scene");
    let event = crate::footsteps::FootstepEvent {
        entity: 1,
        foot: crate::footsteps::FootstepFoot::Left,
        position: [0.0, 0.0, 0.0],
        material: crate::footsteps::FootstepMaterial::Grass,
        speed: 4.0,
        intensity: 1.0,
    };
    let cmds = se.run_scene_footstep_event(&event);
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::PlayFootstep { sound, .. } if sound == "footstep_grass_2"
        )),
        "got {cmds:?}"
    );
}

#[test]
fn scene_footstep_settings_are_readable_from_rhai() {
    let source = r#"fn on_scene_start() {
    let cfg = engine.footstep_settings();
    if cfg.stride == 0.5 && cfg.volumes.mud == 1.0 {
        engine.log("ok");
    }
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let settings = crate::footsteps::FootstepSettings {
        stride: 0.5,
        ..crate::footsteps::FootstepSettings::default()
    };
    se.set_footstep_settings(settings);
    se.load_scene_script(1, source).expect("load scene");
    let cmds = se.on_scene_play_start();
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::Log { message } if message == "ok")),
        "expected stride readback, got {cmds:?}"
    );
}

#[test]
fn scene_settings_calls_emit_graphics_commands() {
    let source = r#"fn on_scene_start() {
    engine.set_vsync(true);
    engine.set_shadow_tier("high");
    engine.set_reflection_mode("ssr");
    engine.set_reflection_tier("high");
    engine.set_graphics_texture_tier("high");
    engine.set_taa(true);
    engine.set_camera_filter("blur", true);
    engine.set_camera_filter_param("pixel_scale", 6.0);
    engine.set_camera_border_color(1.0, 0.0, 0.0, 1.0);
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.load_scene_script(1, source).expect("load scene");
    let cmds = se.on_scene_play_start();
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::SetShadowTier { tier } if tier == "high")),
        "expected shadow tier cmd, got {cmds:?}"
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::SetReflectionMode { mode } if mode == "ssr")),
        "expected reflection mode cmd, got {cmds:?}"
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::SetVsync { enabled: true })),
        "expected vsync cmd, got {cmds:?}"
    );
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::SetCameraFilter { name, enabled: true } if name == "blur"
        )),
        "expected camera filter cmd, got {cmds:?}"
    );
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::SetCameraFilterParam { name, value } if name == "pixel_scale" && *value == 6.0
        )),
        "expected camera filter param cmd, got {cmds:?}"
    );
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::SetCameraBorderColor { color } if *color == [1.0, 0.0, 0.0, 1.0]
        )),
        "expected camera border color cmd, got {cmds:?}"
    );
}

#[test]
fn ui_script_callbacks_emit_ui_and_graphics_commands() {
    let source = r#"fn on_ui_start() {
    engine.ui_set_text(42, "Vsync: On");
}

fn on_ui_click(id) {
    if id == 42 {
        engine.set_vsync(false);
        engine.ui_set_text(42, "Vsync: Off");
    }
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.load_ui_script("menu-settings", source)
        .expect("ui script");
    let start = se.run_ui_start();
    assert!(
        start.iter().any(|c| matches!(
            c,
            ScriptCmd::UiSetText { id, text } if *id == 42 && text == "Vsync: On"
        )),
        "expected ui_set_text from on_ui_start, got {start:?}"
    );
    let click = se.run_ui_click(42);
    assert!(
        click
            .iter()
            .any(|c| matches!(c, ScriptCmd::SetVsync { enabled: false })),
        "expected vsync cmd from on_ui_click, got {click:?}"
    );
    assert!(
        click.iter().any(|c| matches!(
            c,
            ScriptCmd::UiSetText { id, text } if *id == 42 && text == "Vsync: Off"
        )),
        "expected ui_set_text from on_ui_click, got {click:?}"
    );
}

#[test]
fn ui_script_menu_commands_emit_expected_variants() {
    let source = r#"fn on_ui_click(id) {
    if id == 10 { engine.ui_show_menu("menu-settings"); }
    if id == 20 { engine.ui_hide_menu(); }
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.load_ui_script("menu-settings", source)
        .expect("ui script");
    assert!(se.run_ui_click(10).iter().any(|c| matches!(
        c,
        ScriptCmd::UiShowMenu { screen_id } if screen_id == "menu-settings"
    )));
    assert!(
        se.run_ui_click(20)
            .iter()
            .any(|c| matches!(c, ScriptCmd::UiHideMenu))
    );
}

#[test]
fn ui_element_script_on_click_emits_commands() {
    let source = r#"fn on_click() {
    engine.set_vsync(false);
    engine.ui_set_text(42, "Vsync: Off");
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let cmds = se.run_ui_element_script("element#7", source);
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::SetVsync { enabled: false })),
        "expected vsync cmd from element script, got {cmds:?}"
    );
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::UiSetText { id, text } if *id == 42 && text == "Vsync: Off"
        )),
        "expected ui_set_text from element script, got {cmds:?}"
    );
}

#[test]
fn ui_script_can_build_layout_from_rhai() {
    let source = r#"fn on_ui_start() {
    engine.ui_add_button(15, "Open", 0.0, 0.2, 0.5, 0.12);
    engine.ui_remove_element(30);
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.load_ui_script("menu-settings", source)
        .expect("ui script");
    let cmds = se.run_ui_start();
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::UiAddButton { id, text, .. } if *id == 15 && text == "Open"
        )),
        "expected ui_add_button, got {cmds:?}"
    );
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            ScriptCmd::UiRemoveElement { id } if *id == 30
        )),
        "expected ui_remove_element, got {cmds:?}"
    );
}

#[test]
fn life_script_commands_emit_expected_variants() {
    let source = r#"fn on_ui_start() {
    engine.damage_life(25.0);
    engine.heal_life(10.0);
    engine.set_life(50.0);
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.load_ui_script("hud-main", source).expect("ui script");
    let cmds = se.run_ui_start();
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::DamageLife { amount } if *amount == 25.0)),
        "expected damage_life, got {cmds:?}"
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::HealLife { amount } if *amount == 10.0)),
        "expected heal_life, got {cmds:?}"
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::SetLife { value } if *value == 50.0)),
        "expected set_life, got {cmds:?}"
    );
}

#[test]
fn life_change_script_runs_with_key_value_max_and_readback() {
    // El readback alimenta `engine.life(key)` dentro del callback.
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
    se.sync_life_readback(&std::collections::HashMap::from([(
        crate::player_ui::config::PLAYER_LIFE_READBACK_KEY.to_string(),
        75.0,
    )]));
    let source = r#"fn on_life_change(id, value, max) {
    if engine.life() == value && value < max {
        engine.set_life(value);
    }
}"#;
    let cmds = se.run_ui_life_change_script("life#1", source, 7, 75.0, 100.0);
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::SetLife { value } if *value == 75.0)),
        "expected set_life echo with readback, got {cmds:?}"
    );
}

#[test]
fn trigger_on_trigger_enter_callback_sees_engine() {
    let source = r#"fn on_trigger_enter(trigger, actor) {
    engine.log("triggered");
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine2d).unwrap();
    se.attach_script(10, "trigger_script", source)
        .expect("attach");
    let cmds = se
        .run_trigger_enter_hook(10, 20, None, None)
        .expect("trigger hook");
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::Log { message } if message == "triggered")),
        "expected log cmd from on_trigger_enter, got {cmds:?}"
    );
}

#[test]
fn control_on_press_callback_produces_cmd() {
    let source = r#"fn on_press(entity, control_key) {
    engine.fp_press_key("SPACE");
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let cmds = se
        .run_control_script_just_pressed(1, "SPACE", "fp_jump_press", source, None)
        .expect("run on_press callback");
    assert!(
        cmds.iter()
            .any(|c| matches!(c, ScriptCmd::PlayControllerPressKey { key } if key == "SPACE")),
        "expected fp_press_key cmd, got {cmds:?}"
    );
}

#[test]
fn mouse_left_projectile_2d_control_compiles() {
    let source = r#"if engine.is_play_mode() {
    let template_id = 1;
    let mx = engine.mouse_world_x();
    let my = engine.mouse_world_y();
    let dx = mx - entity.x;
    let dy = my - entity.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq > 0.000001 {
        let len = len_sq.sqrt();
        engine.fire_projectile(template_id, entity.id, dx / len, dy / len, 0.0);
    }
}"#;
    compile_control(ScriptEngineProfile::Engine2d, source)
        .expect("mouse left 2d projectile control");
}

#[test]
fn mouse_left_projectile_3d_control_compiles() {
    let source = r#"if engine.is_play_mode() {
    let template_id = 1;
    engine.fire_projectile(template_id, entity.id, engine.play_aim_dir_x(), engine.play_aim_dir_y(), engine.play_aim_dir_z());
}"#;
    compile_control(ScriptEngineProfile::Engine3d, source)
        .expect("mouse left 3d projectile control");
}

#[test]
fn interact_script_toggles_particle_emitter_through_rhai_api() {
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let source = r#"const FIRE_EMITTER_ID = 58828270132527105; // 0x00D1_0000_0000_0001

fn on_interact(target, actor) {
    // Todo el control vive aquí: si el emisor existe se apaga y, si no, se
    // crea sobre el cubo con el preset de fuego del motor.
    if engine.has_particle_emitter(FIRE_EMITTER_ID) {
        engine.remove_particle_emitter(FIRE_EMITTER_ID);
        engine.log("Demo · fuego apagado");
    } else {
        engine.add_particle_emitter(
            FIRE_EMITTER_ID,
            "fire",
            target.x,
            target.y + 0.85,
            target.z,
        );
        engine.log("Demo · fuego encendido");
    }
}"#;
    let snapshot = crate::scripting::entity_snapshot::EntitySnapshot {
        id: 7,
        x: -14.5,
        y: 0.6,
        z: 2.4,
        scale_x: 1.0,
        scale_y: 1.0,
        facing_right: true,
        facing_sign: 1.0,
        animations: std::sync::Arc::from([]),
    };

    let created = engine.run_interact_source("test", source, 7, 0, Some(&snapshot), None);
    let Some(ScriptCmd::AddParticleEmitter {
        id,
        material,
        position,
    }) = created.first()
    else {
        panic!("expected AddParticleEmitter, got {created:?}");
    };
    assert_eq!(*id, 58828270132527105);
    assert_eq!(material, "fire");
    assert!((position[0] - -14.5).abs() < 1.0e-5);
    assert!((position[1] - 1.45).abs() < 1.0e-5);
    assert!((position[2] - 2.4).abs() < 1.0e-5);

    engine.set_particle_emitter_ids(vec![58828270132527105]);
    let removed = engine.run_interact_source("test", source, 7, 0, Some(&snapshot), None);
    assert!(matches!(
        removed.first(),
        Some(ScriptCmd::RemoveParticleEmitter {
            id: 58828270132527105
        })
    ));
}

/// Compiles Rhai control scripts from the embedded 2D demo (and optional 3D DEMO save).
#[test]
fn demo_save_rhai_sources_compile() {
    use std::io::Read;
    use std::path::{Path, PathBuf};

    fn collect_rhai_dir(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rhai_dir(&path, out);
            } else if path.extension().is_some_and(|e| e == "rhai")
                && let Ok(source) = std::fs::read_to_string(&path)
            {
                out.push((path, source));
            }
        }
    }

    fn collect_rhai_zip(save: &Path, out: &mut Vec<(PathBuf, String)>) {
        let Ok(file) = std::fs::File::open(save) else {
            return;
        };
        let Ok(mut archive) = zip::read::ZipArchive::new(file) else {
            return;
        };
        for i in 0..archive.len() {
            let Ok(mut entry) = archive.by_index(i) else {
                continue;
            };
            let Ok(name) = entry.name() else {
                continue;
            };
            let name = name.into_owned();
            if !name.ends_with(".rhai") {
                continue;
            }
            let mut source = String::new();
            if entry.read_to_string(&mut source).is_ok() {
                out.push((PathBuf::from(name), source));
            }
        }
    }

    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut sources: Vec<(ScriptEngineProfile, PathBuf, String)> = Vec::new();

    let save_2d = workspace_root.join("crates/engine-2d/src/engine2d/assets/DEMO_2d.zip");
    let tmp_2d = workspace_root.join(".tmp_demo2d");

    let mut from_2d = Vec::new();
    if tmp_2d.is_dir() {
        collect_rhai_dir(&tmp_2d, &mut from_2d);
    } else if save_2d.is_file() {
        collect_rhai_zip(&save_2d, &mut from_2d);
    }
    let from_2d_count = from_2d.len();
    for (path, source) in from_2d {
        sources.push((ScriptEngineProfile::Engine2d, path, source));
    }

    assert!(
        from_2d_count >= 5,
        "expected at least 5 .rhai sources from embedded DEMO_2d.zip, got {from_2d_count}"
    );

    for (profile, path, source) in sources {
        let mut engine = Engine::new();
        register_native_api(&mut engine, &ScriptApiContext::new(profile));
        let wrapped = wrap_user_source(profile, &source);
        engine
            .compile(&wrapped)
            .unwrap_or_else(|e| panic!("compile {}: {e}", path.display()));
    }
}

#[test]
fn play_animation_options_expose_loop_restart_and_blend() {
    let source = r#"fn update(entity, dt) {
    engine.play_animation(entity.id, "Run");
    engine.play_animation_loop(entity.id, "Idle", false);
    engine.play_animation_ex(entity.id, "Jump", false, true);
    engine.play_animation_blend(entity.id, "Walk", true, true, 0.2);
}"#;
    let mut se = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    se.attach_script(1, "test_entity", source).expect("attach");
    let cmds = se.tick(0.016, &HashMap::new(), None);
    assert!(cmds.iter().any(|c| matches!(
        c,
        ScriptCmd::PlayAnimation { id: 1, animation_id } if animation_id == "Run"
    )));
    assert!(cmds.iter().any(|c| matches!(
        c,
        ScriptCmd::PlayAnimationWithOptions {
            id: 1,
            animation_id,
            loop_: false,
            restart: false,
            blend_s,
        } if animation_id == "Idle" && *blend_s == 0.0
    )));
    assert!(cmds.iter().any(|c| matches!(
        c,
        ScriptCmd::PlayAnimationWithOptions {
            id: 1,
            animation_id,
            loop_: false,
            restart: true,
            ..
        } if animation_id == "Jump"
    )));
    assert!(cmds.iter().any(|c| matches!(
        c,
        ScriptCmd::PlayAnimationWithOptions {
            id: 1,
            animation_id,
            loop_: true,
            restart: true,
            blend_s,
        } if animation_id == "Walk" && (*blend_s - 0.2).abs() < 1e-5
    )));
}
