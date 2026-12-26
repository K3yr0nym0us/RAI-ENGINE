use super::*;

fn runtime() -> NpcRuntime {
    NpcRuntime {
        home: Vec3::ZERO,
        patrol_axis: Vec3::Z,
        patrol_sign: 1.0,
        last_seen: None,
        fall_speed: 0.0,
        cooldown: 0.0,
        body_type: None,
    }
}

fn config(behavior: NpcBehavior) -> NpcAiConfig {
    NpcAiConfig {
        behavior,
        ..NpcAiConfig::default()
    }
}

#[test]
fn idle_never_walks() {
    let mut runtime = runtime();
    runtime.last_seen = Some(Vec3::X);
    assert_eq!(
        walk_target(&config(NpcBehavior::Idle), &runtime, Vec3::ZERO),
        None
    );
}

#[test]
fn patrol_ignores_the_player_and_chase_follows_them() {
    let mut runtime = runtime();
    runtime.last_seen = Some(Vec3::X * 5.0);
    assert_eq!(
        walk_target(&config(NpcBehavior::Patrol), &runtime, Vec3::ZERO),
        Some(Vec3::Z * 3.0)
    );
    assert_eq!(
        walk_target(&config(NpcBehavior::Chase), &runtime, Vec3::ZERO),
        Some(Vec3::X * 5.0)
    );
}

#[test]
fn guard_without_patrol_returns_home() {
    let guard = NpcAiConfig {
        patrol_radius: 0.0,
        ..config(NpcBehavior::Chase)
    };
    assert_eq!(
        walk_target(&guard, &runtime(), Vec3::X * 4.0),
        Some(Vec3::ZERO)
    );
    assert_eq!(walk_target(&guard, &runtime(), Vec3::ZERO), None);
}

#[test]
fn partial_and_invalid_values_are_sanitized() {
    let parsed: NpcAiConfig = serde_json::from_str(r#"{"behavior":"chase"}"#).unwrap();
    assert_eq!(parsed, config(NpcBehavior::Chase));
    let broken = NpcAiConfig {
        speed: f32::NAN,
        damage: -4.0,
        ..parsed
    }
    .sanitized();
    assert_eq!(broken.speed, NpcAiConfig::default().speed);
    assert_eq!(broken.damage, 0.0);
}
