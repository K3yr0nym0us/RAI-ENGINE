use super::*;
use rai_engine_core::scripting::ParticleEmitterPatch;

#[test]
fn fire_emitter_lights_up_with_warm_light_at_the_flame_body() {
    let mut system = ParticleSystem::new();
    let config = EmitterConfig::fire_demo();
    let id = system.add_or_with_id(Some(0x6000_0000_0000_0042), config.clone());
    let sources = system.point_light_sources(1.25);
    assert_eq!(sources.len(), 1);
    let light = sources[0];
    assert_eq!(light.id, id);
    assert!(
        light.position[1] > config.origin[1],
        "light sits above the floor"
    );
    assert!(light.color[0] > light.color[1] && light.color[1] > light.color[2]);
    assert!(light.intensity > 2.0 && light.intensity < 8.0);
    assert!((light.range - 8.0).abs() < 0.5);
    assert!(light.cast_shadows);
    assert_eq!(light.shadow_position[0], config.origin[0]);
    assert!(light.shadow_position[1] > config.origin[1]);
    assert!(light.shadow_near >= 0.26);
    assert!(light.occluder_radius >= 0.26);

    // Flicker is deterministic and moves only the visual position/intensity.
    let again = system.point_light_sources(1.25)[0];
    assert_eq!(again, light);
    let later = system.point_light_sources(1.9)[0];
    assert_eq!(later.shadow_position, light.shadow_position);
    assert_ne!(later.intensity.to_bits(), light.intensity.to_bits());
}

#[test]
fn fire_light_can_be_disabled_and_shadows_turned_off() {
    let mut system = ParticleSystem::new();
    let mut disabled = EmitterConfig::fire_demo();
    disabled.light_enabled = false;
    let disabled_id = system.add(disabled);
    assert!(system.point_light_sources(0.0).is_empty());
    assert_eq!(system.pickable().count(), 1);

    let mut no_shadow = EmitterConfig::fire_demo();
    no_shadow.cast_shadows = false;
    let no_shadow_id = system.add(no_shadow);
    let sources = system.point_light_sources(0.0);
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id, no_shadow_id);
    assert!(!sources[0].cast_shadows);
    assert_ne!(disabled_id, no_shadow_id);
}

#[test]
fn legacy_fire_saves_default_the_light_on_and_cast_shadows() {
    let old = serde_json::json!({
        "id": 7,
        "material": "fire",
        "position": [1.0, 0.35, 2.0],
        "size": 0.35,
        "rate": 120.0,
        "intensity": 1.0,
        "range": 0.0,
        "cast_shadows": false
    });
    let snapshot: crate::engine3d::ipc::SaveParticleEmitterSnapshot =
        serde_json::from_value(old).expect("old fire snapshot");
    assert_eq!(snapshot.light_enabled, None);
    assert_eq!(snapshot.flicker, None);
    let mut system = ParticleSystem::new();
    system.restore(&crate::engine3d::ipc::SaveParticlesSnapshot {
        weather: None,
        emitters: vec![snapshot],
    });
    let config = &system.emitters[0].config;
    assert!(config.light_enabled);
    assert_eq!(config.light_range, 8.0);
    assert_eq!(config.intensity, 4.0);
    assert!(config.cast_shadows);
    assert_eq!(config.flicker, 0.35);
    assert_eq!(system.point_light_sources(0.0).len(), 1);
}

#[test]
fn explicit_fire_light_disable_and_fields_persist() {
    let mut system = ParticleSystem::new();
    let mut config = EmitterConfig::fire_demo();
    config.light_enabled = false;
    config.cast_shadows = false;
    config.flicker = 0.6;
    system.add_or_with_id(Some(0x6000_0000_0000_0043), config);
    let saved = system.export();
    let snapshot = &saved.emitters[0];
    assert_eq!(snapshot.light_enabled, Some(false));
    assert_eq!(snapshot.flicker, Some(0.6));
    assert!(!snapshot.cast_shadows);
    let mut restored = ParticleSystem::new();
    restored.restore(&saved);
    let light = &restored.emitters[0].config;
    assert!(!light.light_enabled);
    assert!(!light.cast_shadows);
    assert_eq!(light.flicker, 0.6);
    assert!(restored.point_light_sources(0.0).is_empty());

    // Patching turns it back on and clamps the flicker amount.
    assert!(restored.patch_emitter(
        0x6000_0000_0000_0043,
        &ParticleEmitterPatch {
            light_enabled: Some(true),
            flicker: Some(9.0),
            ..Default::default()
        }
    ));
    let light = &restored.emitters[0].config;
    assert!(light.light_enabled);
    assert_eq!(light.flicker, 1.0);
    assert_eq!(restored.point_light_sources(0.0).len(), 1);
}

#[test]
fn fire_light_intensity_scales_with_flame_size_and_rate() {
    let mut system = ParticleSystem::new();
    let mut small = EmitterConfig::fire_demo();
    small.size = 0.2;
    small.rate = 60.0;
    let small_id = system.add(small);
    let mut big = EmitterConfig::fire_demo();
    big.size = 0.7;
    big.rate = 240.0;
    let big_id = system.add(big);
    let sources = system.point_light_sources(0.0);
    let small_light = sources.iter().find(|light| light.id == small_id).unwrap();
    let big_light = sources.iter().find(|light| light.id == big_id).unwrap();
    assert!(big_light.intensity > small_light.intensity);
    assert!(big_light.range > small_light.range);
}
