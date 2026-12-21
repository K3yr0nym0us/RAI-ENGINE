use super::*;
use serde_json::json;

#[test]
fn reads_world_from_3d_snapshot() {
    let mut world = WorldSettings::default();
    world.apply_snapshot(&json!({
        "world": {
            "world_width": 100.0, "world_height": 100.0, "world_depth": 100.0,
            "world_radius": 50.0, "grid_visible": false, "grid_cell_size": 2.5,
            "gravity": 9.81, "target_fps": 144,
            "light_ambient": 0.1, "light_intensity": 1.4, "shadow_darkness": 0.3,
            "graphics_texture_tier": "high", "texture_detail_distance_m": 42.0,
            "reflection_tier": "medium", "reflection_raytracing": true,
            "reflection_probes": true, "shadow_tier": "ultra", "msaa_tier": "high",
            "ssaa_tier": "medium"
        }
    }));
    assert!(!world.grid_visible);
    assert_eq!(world.grid_cell_size, 2.5);
    assert_eq!(world.target_fps, 144);
    assert_eq!(world.graphics_texture_tier, TextureTier::High);
    assert_eq!(world.reflection_tier, ReflectionTier::Medium);
    assert!(world.reflection_raytracing);
    assert_eq!(world.shadow_tier, ShadowTier::Ultra);
    assert_eq!(world.msaa_tier, MsaaTier::High);
    assert_eq!(world.ssaa_tier, SsaaTier::Medium);
    assert_eq!(world.texture_detail_distance, 42.0);
}

#[test]
fn unlimited_target_fps_is_zero() {
    let mut world = WorldSettings::default();
    world.apply_snapshot(&json!({
        "world": { "target_fps": 0 }
    }));
    assert_eq!(world.target_fps, 0);
}

#[test]
fn restores_sun_cycle_from_project_and_snapshot() {
    let mut world = WorldSettings::default();
    world.apply_loaded_world(&json!({
        "worldWidth": 100.0,
        "worldHeight": 100.0,
        "worldDepth": 100.0,
        "sunCycleEnabled": false,
        "sunRiseCardinal": "south",
        "sunCycleDay": 1500.0,
        "sunCycleNight": 500.0,
        "sunCyclePhase": 0.33
    }));
    assert!(!world.sun_cycle_enabled);
    assert_eq!(world.sun_rise_cardinal, "south");
    assert_eq!(world.sun_cycle_day, 1500.0);
    assert_eq!(world.sun_cycle_night, 500.0);
    assert_eq!(world.sun_cycle_phase, 0.33);

    world.apply_snapshot(&json!({
        "world": {
            "world_width": 100.0,
            "world_height": 100.0,
            "world_depth": 100.0,
            "sun_cycle_enabled": true,
            "sun_rise_cardinal": "west",
            "sun_cycle_day": 1000.0,
            "sun_cycle_night": 1000.0,
            "sun_cycle_phase": 0.25
        }
    }));
    assert!(world.sun_cycle_enabled);
    assert_eq!(world.sun_rise_cardinal, "west");
    assert_eq!(world.sun_cycle_phase, 0.25);
}

#[test]
fn applies_react_commands() {
    let mut world = WorldSettings::default();
    world.apply_command(&json!({ "cmd": "set_world_radius", "radius": 10.0 }));
    assert_eq!(world.world_radius, rai_engine_3d::MIN_WORLD_RADIUS_3D);
    assert_eq!(world.world_width, rai_engine_3d::MIN_WORLD_RADIUS_3D * 2.0);

    world.apply_command(&json!({ "cmd": "set_world_radius", "radius": 5000.0 }));
    assert_eq!(world.world_radius, rai_engine_3d::MAX_WORLD_RADIUS_3D);
    assert_eq!(world.world_width, rai_engine_3d::MAX_WORLD_RADIUS_3D * 2.0);

    world.apply_command(&json!({ "cmd": "set_directional_light", "ambient": 0.2 }));
    assert_eq!(world.light_ambient, 0.2);
    assert_eq!(world.light_intensity, 1.0);

    world.apply_command(&json!({ "cmd": "set_taa", "enabled": false, "blend": 0.4 }));
    assert!(!world.taa_enabled);
    assert_eq!(world.taa_blend, 0.4);
}

#[test]
fn msaa_tiers_request_expected_sample_counts() {
    assert_eq!(MsaaTier::Low.desired_sample_count(), 1);
    assert_eq!(MsaaTier::Medium.desired_sample_count(), 2);
    assert_eq!(MsaaTier::High.desired_sample_count(), 4);
    assert_eq!(MsaaTier::Ultra.desired_sample_count(), 8);
}

#[test]
fn ssaa_tiers_request_expected_scales() {
    assert_eq!(SsaaTier::Low.desired_samples(), 1);
    assert_eq!(SsaaTier::Medium.desired_samples(), 2);
    assert_eq!(SsaaTier::High.desired_samples(), 4);
    assert_eq!(SsaaTier::Ultra.desired_samples(), 8);
    assert_eq!(SsaaTier::Low.desired_scale(), 1.0);
    assert!((SsaaTier::High.desired_scale() - 2.0).abs() < 1e-4);
}

#[test]
fn applies_engine_confirmations() {
    let mut world = WorldSettings::default();
    world.apply_event(&json!({ "event": "reflection_tier_effective", "effective": "medium" }));
    assert_eq!(
        world.reflection_tier_effective,
        Some(ReflectionTier::Medium)
    );
    world.apply_event(&json!({ "event": "msaa_tier_changed", "tier": "ultra", "sample_count": 8 }));
    assert_eq!(world.msaa_tier, MsaaTier::Ultra);
    assert_eq!(world.msaa_sample_count, 8);
    world.apply_event(&json!({ "event": "ssaa_tier_changed", "tier": "high", "scale": 1.75 }));
    assert_eq!(world.ssaa_tier, SsaaTier::High);
    assert_eq!(world.ssaa_scale, 1.75);
    world.apply_event(&json!({ "event": "taa_changed", "enabled": false, "jitter_scale": 0.5 }));
    assert!(!world.taa_enabled);
    assert_eq!(world.taa_jitter_scale, 0.5);
}

#[test]
fn applies_model_lod_settings() {
    let mut world = WorldSettings::default();

    world.apply_command(&json!({
        "cmd": "set_model_lod",
        "enabled": false,
        "lod1_distance_m": 30.0,
        "lod2_distance_m": 80.0,
    }));
    assert!(!world.model_lod_enabled);
    assert_eq!(world.model_lod1_distance, 30.0);
    assert_eq!(world.model_lod2_distance, 80.0);

    world.apply_event(&json!({
        "event": "model_lod_changed",
        "enabled": true,
        "lod1_distance_m": 45.0,
        "lod2_distance_m": 120.0,
    }));
    assert!(world.model_lod_enabled);
    assert_eq!(world.model_lod1_distance, 45.0);
    assert_eq!(world.model_lod2_distance, 120.0);

    world.apply_snapshot(&json!({
        "world": {
            "model_lod_enabled": false,
            "model_lod1_distance_m": 25.0,
            "model_lod2_distance_m": 70.0,
        }
    }));
    assert!(!world.model_lod_enabled);
    assert_eq!(world.model_lod1_distance, 25.0);
    assert_eq!(world.model_lod2_distance, 70.0);
}

#[test]
fn directional_light_only_includes_given_fields() {
    let command = WorldSettings::directional_light_command(
        Some(0.1),
        None,
        Some(0.4),
        None,
        None,
        None,
        None,
        None,
    );
    assert_eq!(command["cmd"], json!("set_directional_light"));
    assert!((command["ambient"].as_f64().unwrap() - 0.1).abs() < 1e-6);
    assert!(command.get("intensity").is_none());
    assert!((command["shadow_darkness"].as_f64().unwrap() - 0.4).abs() < 1e-6);
}

#[test]
fn sun_cycle_settings_defaults_and_command() {
    let world = WorldSettings::default();
    assert!(world.sun_cycle_enabled);
    assert_eq!(world.sun_cycle_day, 1000.0);
    assert_eq!(world.sun_cycle_night, 1000.0);

    let command = WorldSettings::directional_light_command(
        None,
        None,
        None,
        Some(true),
        Some("north"),
        Some(1000.0),
        Some(500.0),
        Some(0.25),
    );
    assert_eq!(command["sun_cycle_enabled"], json!(true));
    assert_eq!(command["sun_rise_cardinal"], json!("north"));
    assert_eq!(command["sun_cycle_day"], json!(1000.0));
    assert_eq!(command["sun_cycle_night"], json!(500.0));
    assert_eq!(command["sun_cycle_phase"], json!(0.25));

    let mut synced = WorldSettings::default();
    synced.apply_command(&command);
    assert!(synced.sun_cycle_enabled);
    assert_eq!(synced.sun_cycle_day, 1000.0);
    assert_eq!(synced.sun_cycle_night, 500.0);
    assert_eq!(synced.sun_cycle_phase, 0.25);
    synced.apply_event(&json!({ "event": "debug_metrics", "sun_cycle_phase": 0.5 }));
    assert_eq!(synced.sun_cycle_phase, 0.5);
}

#[test]
fn tier_pill_keeps_the_confirmed_tier_until_the_engine_confirms() {
    let mut world = WorldSettings::default();
    assert_eq!(world.graphics_texture_tier, TextureTier::Low);

    // Pedido encolado: la pastilla no se mueve, solo se marca el pendiente.
    world.request_texture_tier(TextureTier::High);
    assert_eq!(world.graphics_texture_tier, TextureTier::Low);
    assert_eq!(world.texture_tier_pending, Some(TextureTier::High));

    // El motor confirma: la pastilla se actualiza y el pendiente se limpia.
    world.apply_event(&json!({ "event": "graphics_texture_tier_changed", "tier": "high" }));
    assert_eq!(world.graphics_texture_tier, TextureTier::High);
    assert_eq!(world.texture_tier_pending, None);

    // Pedir el tier ya confirmado cancela el pendiente (el motor descarta
    // el cambio encolado con el mismo criterio).
    world.request_texture_tier(TextureTier::Ultra);
    assert_eq!(world.texture_tier_pending, Some(TextureTier::Ultra));
    world.request_texture_tier(TextureTier::High);
    assert_eq!(world.texture_tier_pending, None);
    assert_eq!(world.graphics_texture_tier, TextureTier::High);

    // Una confirmación de otro tier no borra un pedido aún encolado.
    world.request_texture_tier(TextureTier::Ultra);
    world.apply_event(&json!({ "event": "graphics_texture_tier_changed", "tier": "medium" }));
    assert_eq!(world.graphics_texture_tier, TextureTier::Medium);
    assert_eq!(world.texture_tier_pending, Some(TextureTier::Ultra));
}
