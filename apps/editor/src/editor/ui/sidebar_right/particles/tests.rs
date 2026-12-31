use super::config::{FieldRange, field_mask, field_ranges, preset_values};
use super::state::EmitterRow;

fn assert_inside(label: &str, value: f32, range: FieldRange) {
    assert!(
        value >= range.min && value <= range.max,
        "{label}: {value} fuera de [{}, {}]",
        range.min,
        range.max
    );
}

#[test]
fn ghost_position_overwrites_the_position_fields() {
    let values = preset_values("smoke");
    let mut row = EmitterRow::from_values(&values);
    row.material = "smoke";
    row.set_position([3.0, 0.5, -2.0]);
    assert_eq!(row.position[0].parsed(), Some(3.0));
    assert_eq!(row.position[1].parsed(), Some(0.5));
    assert_eq!(row.position[2].parsed(), Some(-2.0));
    // El resto de par�metros no se toca.
    assert_eq!(row.material, "smoke");
}

#[test]
fn fire_locks_ground_flags_and_cohesion() {
    let mask = field_mask("fire");
    assert!(mask.gravity && mask.drag && mask.turbulence && mask.wind);
    assert!(mask.fire_light && !mask.light);
    assert!(!mask.cohesion && !mask.ground_y && !mask.ground_collision);
    assert!(!mask.accumulate && !mask.splash);
}

#[test]
fn fog_locks_ballistics_and_keeps_wind() {
    let mask = field_mask("fog");
    assert!(mask.wind && mask.ground_y);
    assert!(!mask.gravity && !mask.drag && !mask.turbulence && !mask.cohesion);
    assert!(!mask.ground_collision && !mask.splash);
}

#[test]
fn sand_locks_wind_and_splash() {
    let mask = field_mask("sand");
    assert!(mask.gravity && mask.drag && mask.cohesion && mask.ground_collision);
    assert!(!mask.turbulence && !mask.wind && !mask.splash && !mask.accumulate);
}

#[test]
fn water_keeps_splash_and_locks_wind() {
    let mask = field_mask("water");
    assert!(mask.splash && mask.ground_collision && mask.cohesion);
    assert!(!mask.turbulence && !mask.wind && !mask.accumulate);
}

#[test]
fn liquid_cube_replaces_the_water_cube_splasher() {
    let options = super::config::MATERIAL_OPTIONS;
    assert!(options.iter().any(|(wire, es, en)| *wire == "liquid_cube"
        && *es == "Cubo de l�quidos"
        && *en == "Liquid cube"));
    assert!(!options.iter().any(|(wire, _, _)| *wire == "water_cube"));
    let mask = field_mask("liquid_cube");
    assert!(mask.cell_size);
    assert!(!mask.rate && !mask.gravity && !mask.splash && !mask.ground_collision);
    let values = preset_values("liquid_cube");
    assert_eq!(values.cell_size, 0.5);
    assert_eq!(values.rate, 0.0);
    assert_eq!(values.color, [0.22, 0.55, 0.87]);
    assert_eq!(values.viscosity, 0.15);
    // The column model has no viscosity or tension: only volume matters.
    assert!(mask.color && !mask.viscosity && !mask.cohesion);
    assert_eq!(values.amount, 1.0);
}

#[test]
fn liquid_cube_row_sends_the_water_source_command() {
    let state = super::state::ParticlesUiState::default();
    let row = EmitterRow::new_draft("liquid_cube");
    let command = state.emitter_command(&row);
    assert_eq!(command["cmd"], "add_water_source");
    assert_eq!(command["cell_size"], 0.5);
    assert_eq!(command["position"], serde_json::json!([0.0, 0.0, 0.0]));
}

#[test]
fn liquid_cube_command_sends_color_amount_and_fill_level() {
    let state = super::state::ParticlesUiState::default();
    let mut row = EmitterRow::new_draft("liquid_cube");
    row.color = [0.9, 0.2, 0.4];
    row.amount.force(3.0);
    let command = state.emitter_command(&row);
    assert!((command["color"][0].as_f64().unwrap() - 0.9).abs() < 1e-5);
    assert_eq!(command["amount"], 3.0);
    assert!(command["fill_level"].is_null());

    row.depth.force(1.5);
    row.position[1].force(2.0);
    let command = state.emitter_command(&row);
    assert_eq!(command["fill_level"], 3.5);
}

#[test]
fn water_gpu_exposes_the_same_liquid_controls() {
    let mask = field_mask("water");
    assert!(mask.color && mask.viscosity && mask.cohesion);
    assert!(!mask.drag, "el arrastre se presenta como viscosidad");
    let values = preset_values("water");
    assert_eq!(values.color, [0.62, 0.82, 1.0]);
    assert!((values.viscosity - 0.18).abs() < 1e-6);
    assert!(super::config::is_liquid_material("water"));
    assert!(super::config::is_liquid_material("liquid_cube"));
    assert!(!super::config::is_liquid_material("fire"));

    let state = super::state::ParticlesUiState::default();
    let mut row = EmitterRow::new_draft("water");
    row.color = [0.1, 0.7, 0.3];
    row.viscosity.force(0.6);
    row.cohesion.force(0.25);
    let command = state.emitter_command(&row);
    assert_eq!(command["cmd"], "add_particle_emitter");
    assert!((command["drag"].as_f64().unwrap() - 0.6).abs() < 1e-5);
    assert!((command["color"][1].as_f64().unwrap() - 0.7).abs() < 1e-5);
    assert!((command["cohesion"].as_f64().unwrap() - 0.25).abs() < 1e-5);
}

#[test]
fn pin_resets_inapplicable_fire_fields_to_preset() {
    let mut row = EmitterRow::from_values(&preset_values("fire"));
    row.material = "fire";
    row.cohesion.force(0.9);
    row.ground_collision = true;
    row.splash = true;
    row.accumulate = true;
    row.pin_inapplicable_fields();
    assert_eq!(row.cohesion.parsed(), Some(0.0));
    assert!(!row.ground_collision);
    assert!(!row.splash);
    assert!(!row.accumulate);
    assert_eq!(row.gravity.parsed(), Some(7.9));
}

#[test]
fn pin_does_not_overwrite_editable_water_fields() {
    let mut row = EmitterRow::from_values(&preset_values("water"));
    row.material = "water";
    row.gravity.force(-4.0);
    row.splash = false;
    row.turbulence.force(9.0);
    row.pin_inapplicable_fields();
    assert_eq!(row.gravity.parsed(), Some(-4.0));
    assert!(!row.splash);
    assert_eq!(row.turbulence.parsed(), Some(0.2));
}

#[test]
fn safe_ranges_contain_every_preset() {
    for (material, _, _) in super::config::MATERIAL_OPTIONS {
        let values = preset_values(material);
        let ranges = field_ranges(material);
        assert_inside(material, values.rate, ranges.rate);
        assert_inside(material, values.size, ranges.size);
        assert_inside(material, values.life, ranges.life);
        assert_inside(material, values.gravity, ranges.gravity);
        assert_inside(material, values.drag, ranges.drag);
        assert_inside(material, values.turbulence, ranges.turbulence);
        assert_inside(material, values.cohesion, ranges.cohesion);
        assert_inside(material, values.ground_y, ranges.ground_y);
        assert_inside(material, values.wind[0], ranges.wind);
        assert_inside(material, values.wind[1], ranges.wind);
        assert_inside(material, values.cell_size, ranges.cell_size);
        assert_inside(material, values.viscosity, ranges.viscosity);
        let mask = field_mask(material);
        if mask.light || mask.fire_light {
            assert_inside(material, values.intensity, ranges.intensity);
            assert_inside(material, values.range, ranges.range);
        }
        if mask.fire_light {
            assert_inside(material, values.flicker, ranges.flicker);
        }
    }
}

#[test]
fn command_clamps_out_of_range_drafts() {
    let state = super::state::ParticlesUiState::default();
    let mut row = EmitterRow::new_draft("smoke");
    row.size.force(50.0);
    row.rate.force(100_000.0);
    row.life.force(1_000.0);
    row.turbulence.force(-5.0);

    let ranges = field_ranges("smoke");
    let command = state.emitter_command(&row);
    assert_eq!(command["size"].as_f64(), Some(ranges.size.max as f64));
    assert_eq!(command["rate"].as_f64(), Some(ranges.rate.max as f64));
    assert_eq!(command["life"].as_f64(), Some(ranges.life.max as f64));
    assert_eq!(
        command["turbulence"].as_f64(),
        Some(ranges.turbulence.min as f64)
    );
}

#[test]
fn liquid_cube_command_clamps_cell_size() {
    let state = super::state::ParticlesUiState::default();
    let mut row = EmitterRow::new_draft("liquid_cube");
    row.cell_size.force(999.0);
    let command = state.emitter_command(&row);
    assert_eq!(
        command["cell_size"].as_f64(),
        Some(field_ranges("liquid_cube").cell_size.max as f64)
    );
}

#[test]
fn light_hides_physics_and_keeps_light_controls() {
    let mask = field_mask("light");
    assert!(mask.light && mask.color);
    assert!(!mask.rate && !mask.gravity && !mask.drag && !mask.turbulence);
    assert!(!mask.cohesion && !mask.wind && !mask.ground_collision && !mask.splash);
    let ranges = field_ranges("light");
    let values = preset_values("light");
    assert_inside("size", values.size, ranges.size);
    assert_inside("intensity", values.intensity, ranges.intensity);
    assert_inside("range", values.range, ranges.range);

    let mut row = EmitterRow::new_draft("light");
    row.gravity.force(-9.8);
    row.wind[0].force(9.0);
    row.ground_collision = true;
    row.color = [1.0, 0.4, 0.2];
    row.intensity.force(7.5);
    row.range.force(22.0);
    row.cast_shadows = false;
    row.pin_inapplicable_fields();
    assert_eq!(row.gravity.parsed(), Some(0.0));
    assert_eq!(row.wind[0].parsed(), Some(0.0));
    assert!(!row.ground_collision);
    assert_eq!(row.color, [1.0, 0.4, 0.2]);
    assert_eq!(row.intensity.parsed(), Some(7.5));

    let state = super::state::ParticlesUiState::default();
    let command = state.emitter_command(&row);
    assert_eq!(command["cmd"], "add_particle_emitter");
    assert_eq!(command["material"], "light");
    assert_eq!(command["intensity"], 7.5);
    assert_eq!(command["range"], 22.0);
    assert_eq!(command["cast_shadows"].as_bool(), Some(false));
    assert!(command["color"].is_array());
    assert_eq!(command["gravity"], 0.0);
}

#[test]
fn light_row_round_trips_saved_light_fields() {
    let mut state = super::state::ParticlesUiState::default();
    state.apply_snapshot(&serde_json::json!({ "emitters": [{
        "id": 6917529027641081857u64,
        "material": "light",
        "position": [1.0, 2.0, 3.0],
        "size": 0.75,
        "color": [1.0, 0.5, 0.25],
        "intensity": 6.0,
        "range": 24.0,
        "cast_shadows": false
    }] }));
    assert_eq!(state.emitters.len(), 1);
    let row = &state.emitters[0];
    assert_eq!(row.material, "light");
    assert_eq!(row.size.parsed(), Some(0.75));
    assert_eq!(row.intensity.parsed(), Some(6.0));
    assert_eq!(row.range.parsed(), Some(24.0));
    assert!(!row.cast_shadows);
    let command = state.emitter_command(row);
    assert_eq!(command["intensity"], 6.0);
    assert_eq!(command["cast_shadows"].as_bool(), Some(false));
}

#[test]
fn emitter_enabled_round_trips_and_old_snapshots_default_true() {
    let mut state = super::state::ParticlesUiState::default();
    state.apply_snapshot(&serde_json::json!({ "emitters": [{
        "id": 6917529027641081857u64,
        "material": "light",
        "position": [1.0, 2.0, 3.0]
    }] }));
    assert!(state.emitters[0].enabled);

    let mut row = EmitterRow::new_draft("light");
    row.enabled = false;
    let command = state.emitter_command(&row);
    assert_eq!(command["enabled"].as_bool(), Some(false));

    state.emitters[0].enabled = false;
    let command = state.emitter_command(&state.emitters[0]);
    assert_eq!(command["enabled"].as_bool(), Some(false));
    let saved = serde_json::json!({
        "id": 6917529027641081857u64,
        "material": "light",
        "position": [1.0, 2.0, 3.0],
        "enabled": false
    });
    state.apply_restored(6917529027641081857u64, Some(&saved));
    assert!(!state.emitters[0].enabled);
}

#[test]
fn fire_exposes_its_light_controls_and_round_trips_them() {
    let mask = field_mask("fire");
    assert!(mask.fire_light && mask.rate && !mask.light);
    let ranges = field_ranges("fire");
    let values = preset_values("fire");
    assert!(values.light_enabled);
    assert!(values.cast_shadows);
    assert_inside("intensity", values.intensity, ranges.intensity);
    assert_inside("range", values.range, ranges.range);
    assert_inside("flicker", values.flicker, ranges.flicker);

    let mut state = super::state::ParticlesUiState::default();
    let mut row = EmitterRow::new_draft("fire");
    row.light_enabled = false;
    row.intensity.force(6.0);
    row.range.force(12.0);
    row.flicker.force(0.7);
    row.cast_shadows = false;
    let command = state.emitter_command(&row);
    assert_eq!(command["cmd"], "add_particle_emitter");
    assert_eq!(command["material"], "fire");
    assert_eq!(command["light_enabled"].as_bool(), Some(false));
    assert_eq!(command["intensity"], 6.0);
    assert_eq!(command["range"], 12.0);
    assert!((command["flicker"].as_f64().unwrap() - 0.7).abs() < 1e-5);
    assert_eq!(command["cast_shadows"].as_bool(), Some(false));

    let saved = serde_json::json!({
        "id": 6917529027641081857u64,
        "material": "fire",
        "position": [1.0, 2.0, 3.0],
        "light_enabled": false,
        "flicker": 0.4,
        "intensity": 5.0,
        "range": 10.0,
        "cast_shadows": false
    });
    state.apply_snapshot(&serde_json::json!({ "emitters": [saved] }));
    let row = &state.emitters[0];
    assert!(!row.light_enabled);
    assert!((row.flicker.parsed().unwrap() - 0.4).abs() < 1e-5);
    assert_eq!(row.intensity.parsed(), Some(5.0));
    assert_eq!(row.range.parsed(), Some(10.0));
    assert!(!row.cast_shadows);
}

#[test]
fn legacy_fire_snapshot_shows_the_default_light_on() {
    let mut state = super::state::ParticlesUiState::default();
    state.apply_snapshot(&serde_json::json!({ "emitters": [{
        "id": 6917529027641081857u64,
        "material": "fire",
        "position": [1.0, 0.35, 2.0],
        "size": 0.35,
        "intensity": 1.0,
        "range": 0.0,
        "cast_shadows": false
    }] }));
    let row = &state.emitters[0];
    assert!(row.light_enabled);
    assert!(row.cast_shadows);
    assert_eq!(row.range.parsed(), Some(8.0));
    assert_eq!(row.intensity.parsed(), Some(4.0));
    assert!((row.flicker.parsed().unwrap() - 0.35).abs() < 1e-5);
}

#[test]
fn new_ids_stay_above_the_loaded_emitters_and_water() {
    const BASE: u64 = 0x6000_0000_0000_0000;
    let saved = |id: u64, material: &str| serde_json::json!({ "id": id, "material": material });
    let mut state = super::state::ParticlesUiState::default();
    state.apply_snapshot(&serde_json::json!({ "emitters": [
        saved(BASE, "fire"),
        saved(BASE + 3, "liquid_cube"),
        // Default water and automatic ids are outside the UI range.
        saved(0x7000_0000_0000_0009, "liquid_cube"),
        saved(12, "smoke"),
    ] }));
    let loaded: Vec<u64> = state.emitters.iter().map(|row| row.id).collect();
    assert_eq!(super::next_ui_id(&mut state), BASE + 4);
    assert_eq!(super::next_ui_id(&mut state), BASE + 5);
    assert_eq!(
        state.emitters.iter().map(|row| row.id).collect::<Vec<_>>(),
        loaded
    );

    // Switching to a scene with lower ids never goes back.
    state.apply_snapshot(&serde_json::json!({ "emitters": [saved(BASE, "fire")] }));
    assert_eq!(super::next_ui_id(&mut state), BASE + 6);
}
