use super::*;
use crate::scripting::{
    PlayScriptInput, ProjectileImpact, ScriptCmd, check_script_syntax, pressed_key_name,
};

/// Commands of one `update` of an entity script running `body`.
fn run(profile: ScriptEngineProfile, body: &str) -> Vec<ScriptCmd> {
    let mut engine = ScriptEngine::new(profile).unwrap();
    engine.set_play_script_input(PlayScriptInput {
        pressed_keys: vec![
            pressed_key_name("keyboard_mouse", "E"),
            pressed_key_name("gamepad", "A"),
        ],
        ..Default::default()
    });
    let source = format!("fn update(entity, dt) {{ {body} }}");
    assert_eq!(check_script_syntax(profile, &source, false), None);
    engine.attach_script(1, "test", &source).unwrap();
    engine.tick(0.016, &Default::default(), None)
}

fn run_3d(body: &str) -> Vec<ScriptCmd> {
    run(ScriptEngineProfile::Engine3d, body)
}

fn logs(commands: &[ScriptCmd]) -> usize {
    commands
        .iter()
        .filter(|cmd| matches!(cmd, ScriptCmd::Log { .. }))
        .count()
}

#[test]
fn set_rotation_takes_integers_and_decimals() {
    let commands = run_3d("engine.set_rotation(5, 1, 0.5, 0);");
    assert!(matches!(
        commands[..],
        [ScriptCmd::SetRotation { id: 5, yaw, pitch, roll }]
            if yaw == 1.0 && pitch == 0.5 && roll == 0.0
    ));
}

#[test]
fn attach_detach_and_visibility() {
    let commands =
        run_3d("engine.attach(5, 6, \" hand \"); engine.detach(5); engine.set_visible(5, false);");
    assert!(matches!(
        &commands[..],
        [
            ScriptCmd::Attach { id: 5, parent: 6, socket },
            ScriptCmd::Detach { id: 5 },
            ScriptCmd::SetVisible { id: 5, visible: false },
        ] if socket == "hand"
    ));
}

#[test]
fn set_projectile_clamps_and_keeps_what_is_missing() {
    let commands = run_3d("engine.set_projectile(5, #{ speed: 9000 });");
    assert!(matches!(
        commands[..],
        [ScriptCmd::SetProjectile { id: 5, speed: Some(speed), lifetime_s: None }]
            if speed == 500.0
    ));
    let commands = run_3d("engine.set_projectile(5, #{ lifetime: -1.0, spin: 2 });");
    assert_eq!(logs(&commands), 1);
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        ScriptCmd::SetProjectile { speed: None, lifetime_s: Some(seconds), .. } if *seconds == 0.05
    )));
}

#[test]
fn bad_ids_and_values_are_only_logged() {
    let commands = run_3d(
        "engine.set_rotation(-1, 0, 0, 0); engine.set_rotation(5, 0.0/0.0, 0, 0); \
         engine.attach(-1, 6, \"\"); engine.attach(5, 0, \"\"); engine.detach(\"x\"); \
         engine.set_visible(-1, true); engine.set_projectile(-1, #{ speed: 1 }); \
         engine.set_projectile(5, #{ speed: \"fast\" });",
    );
    assert_eq!(logs(&commands), 8);
    assert_eq!(commands.len(), 8);
}

#[test]
fn key_pressed_reads_the_frame_keys_in_both_engines() {
    for profile in [ScriptEngineProfile::Engine2d, ScriptEngineProfile::Engine3d] {
        let commands = run(
            profile,
            "if engine.key_pressed(\"e\") { engine.log(\"e\"); } \
             if engine.key_pressed(\"GAMEPAD_A\") { engine.log(\"pad\"); } \
             if engine.key_pressed(\"A\") { engine.log(\"keyboard a\"); }",
        );
        assert_eq!(logs(&commands), 2, "{profile:?}");
    }
}

#[test]
fn projectile_hit_reaches_the_target_and_the_template_once() {
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    let source = "fn on_projectile_hit(projectile, target) { \
                  let hit = if target == () { -1 } else { target.id }; \
                  engine.log(projectile.id + \" \" + projectile.template_id + \" \" + hit); }";
    engine.attach_script(2, "template", source).unwrap();
    engine.attach_script(3, "target", source).unwrap();
    let mut impact = ProjectileImpact {
        projectile_id: 9,
        template_id: 2,
        shooter_id: None,
        target_id: Some(3),
        position: [1.0, 2.0, 3.0],
        bounced: false,
    };
    assert_eq!(logs(&engine.run_projectile_hit_hook(&impact, None)), 2);
    impact.target_id = Some(2);
    assert_eq!(logs(&engine.run_projectile_hit_hook(&impact, None)), 1);
    impact.target_id = None;
    let commands = engine.run_projectile_hit_hook(&impact, None);
    assert!(matches!(&commands[..], [ScriptCmd::Log { message }] if message == "9 2 -1"));
}

#[test]
fn add_particle_emitter_accepts_an_optional_config_map() {
    let commands = run_3d(
        "engine.add_particle_emitter(5, \"light\", 1, 2, 3, #{ \
             enabled: false, color: [1, 0, 0], intensity: 99, range: 0.01, \
             cast_shadows: false, position: [4, 5, 6] });",
    );
    assert_eq!(logs(&commands), 0);
    let [
        ScriptCmd::AddParticleEmitter {
            id,
            material,
            position,
            config,
        },
    ] = &commands[..]
    else {
        panic!("expected AddParticleEmitter, got {commands:?}");
    };
    assert_eq!(*id, 5);
    assert_eq!(material, "light");
    assert_eq!(*position, [4.0, 5.0, 6.0]);
    let patch = config.as_ref().expect("config patch");
    assert_eq!(patch.enabled, Some(false));
    assert_eq!(patch.color, Some([1.0, 0.0, 0.0]));
    assert_eq!(patch.intensity, Some(20.0));
    assert_eq!(patch.range, Some(0.5));
    assert_eq!(patch.cast_shadows, Some(false));
}

#[test]
fn set_particle_emitter_patches_only_given_keys_and_warns_on_bad_ones() {
    let commands = run_3d(
        "engine.set_particle_emitter(7, #{ enabled: true, intensity: 5, range: 99, bogus: 1 });",
    );
    assert_eq!(logs(&commands), 1);
    let Some(ScriptCmd::SetParticleEmitter { id, patch }) = commands
        .iter()
        .find(|cmd| matches!(cmd, ScriptCmd::SetParticleEmitter { .. }))
    else {
        panic!("expected SetParticleEmitter, got {commands:?}");
    };
    assert_eq!(*id, 7);
    assert_eq!(patch.enabled, Some(true));
    assert_eq!(patch.intensity, Some(5.0));
    assert_eq!(patch.range, Some(60.0));
    assert_eq!(patch.size, None);
    assert_eq!(patch.color, None);

    let bad = run_3d("engine.set_particle_emitter(-1, #{ enabled: true });");
    assert_eq!(logs(&bad), 1);
    assert!(
        !bad.iter()
            .any(|cmd| matches!(cmd, ScriptCmd::SetParticleEmitter { .. }))
    );
}

#[test]
fn get_particle_emitter_reads_the_published_parameter_map() {
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    engine.set_particle_emitters(vec![(
        7,
        serde_json::json!({
            "enabled": false,
            "intensity": 3.5,
            "color": [1.0, 0.5, 0.25],
            "cast_shadows": true
        }),
    )]);
    let source = "fn update(entity, dt) { \
        let emitter = engine.get_particle_emitter(7); \
        if emitter.enabled == false && emitter.intensity == 3.5 \
            && emitter.cast_shadows == true { \
            engine.log(\"ok\"); \
        } \
        if engine.get_particle_emitter(99) == () { engine.log(\"missing\"); } \
    }";
    engine.attach_script(1, "test", source).unwrap();
    let commands = engine.tick(0.016, &Default::default(), None);
    assert_eq!(logs(&commands), 2);
}

#[test]
fn get_particle_emitter_sees_an_emitter_added_in_the_same_script() {
    let mut engine = ScriptEngine::new(ScriptEngineProfile::Engine3d).unwrap();
    engine.set_particle_emitter_defaults(vec![(
        "light".to_string(),
        serde_json::json!({
            "enabled": true,
            "material": "light",
            "position": [0.0, 0.0, 0.0],
            "intensity": 4.0,
            "range": 15.0,
            "cast_shadows": true
        }),
    )]);
    let source = r#"fn update(entity, dt) {
        engine.add_particle_emitter(42, "light", 1.0, 2.0, 3.0, #{ intensity: 6.0, cast_shadows: false });
        let light = engine.get_particle_emitter(42);
        if light != () && light.material == "light" && light.position[0] == 1.0 && light.intensity == 6.0 && light.cast_shadows == false && engine.has_particle_emitter(42) {
            engine.log("added");
        }
        engine.set_particle_emitter(42, #{ intensity: 7.0 });
        let patched = engine.get_particle_emitter(42);
        if patched.intensity == 7.0 {
            engine.log("patched");
        }
        engine.remove_particle_emitter(42);
        if engine.get_particle_emitter(42) == () && !engine.has_particle_emitter(42) {
            engine.log("removed");
        }
    }"#;
    engine.attach_script(1, "test", source).unwrap();
    let commands = engine.tick(0.016, &Default::default(), None);
    assert_eq!(logs(&commands), 3);
}
