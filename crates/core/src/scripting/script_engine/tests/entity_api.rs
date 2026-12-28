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
