use super::config::DEMO_LOW_SPAWN_FACTOR;
use super::system::{MAX_DT, WEATHER_ID};
use super::*;
use crate::engine3d::ipc::ParticlesCommand;

#[test]
fn add_returns_unique_ids() {
    let mut system = ParticleSystem::new();
    let first = system.add(EmitterConfig::fire_demo());
    let second = system.add(EmitterConfig::fire_demo());
    assert_ne!(first, second);
    assert_eq!(system.len(), 2);
}

#[test]
fn default_showcase_row_is_centered_and_fog_is_apart() {
    let slots = particle_demo_slots();
    let kinds = [
        MaterialKind::Fire,
        MaterialKind::Smoke,
        MaterialKind::Sand,
        MaterialKind::Water,
        MaterialKind::Fog,
    ];
    for (index, (slot, kind)) in slots.iter().zip(kinds).enumerate() {
        assert_eq!(slot.config.material, kind);
        if index == 4 {
            assert_eq!(slot.config.origin, FOG_DEMO_POSITION);
        } else {
            assert_eq!(slot.config.origin[0], 13.8);
            assert_eq!(
                slot.config.origin[2],
                PARTICLE_DEMO_Z0 + index as f32 * PARTICLE_DEMO_Z_STEP
            );
        }
    }
    assert_eq!(slots[0].label, "FIRE");
    assert_eq!(slots[4].label, "FOG");
    // Arena/agua de la fila demo: spawn al 20% del alto del preset;
    // fuego/humo conservan el Y de su preset.
    assert!(
        (slots[2].config.origin[1] - EmitterConfig::sand().origin[1] * DEMO_LOW_SPAWN_FACTOR).abs()
            < 1e-4
    );
    assert!(
        (slots[3].config.origin[1] - EmitterConfig::water().origin[1] * DEMO_LOW_SPAWN_FACTOR)
            .abs()
            < 1e-4
    );
    assert_eq!(
        slots[0].config.origin[1],
        EmitterConfig::fire_demo().origin[1]
    );
    assert_eq!(slots[1].config.origin[1], EmitterConfig::smoke().origin[1]);
}

#[test]
fn new_system_starts_empty_until_the_no_save_demo_seeds_it() {
    let system = ParticleSystem::new();
    assert!(system.is_empty());
    assert_eq!(system.demo_showcase_count(), 0);
}

#[test]
fn seed_default_showcase_adds_five_emitters() {
    let mut system = ParticleSystem::new();
    system.seed_default_showcase();
    assert_eq!(system.len(), 5);
    assert_eq!(system.emitters[0].config.origin, [13.8, 0.35, -7.6]);
    assert!((system.emitters[1].config.origin[2] + 5.2).abs() < 1e-4);
    assert_eq!(system.emitters[4].config.origin, FOG_DEMO_POSITION);
    assert_eq!(system.emitters[0].id, DEMO_EMITTER_ID_BASE);
    assert_eq!(system.demo_showcase_count(), 5);
}

#[test]
fn sun_emitter_follows_the_icon_and_stays_reserved() {
    let mut system = ParticleSystem::new();
    system.sync_sun_emitter([1.0, 2.0, 3.0], 0.5, [1.0, 0.95, 0.72, 1.0]);
    system.sync_sun_emitter([9.0, 8.0, 7.0], 1.25, [1.0, 0.95, 0.72, 1.0]);

    assert_eq!(system.len(), 1);
    let emitter = &system.emitters[0];
    assert_eq!(emitter.id, SUN_EMITTER_ID);
    assert_eq!(emitter.config.origin, [9.0, 8.0, 7.0]);
    assert_eq!(emitter.config.radius, 1.25);
    assert_eq!(emitter.config.material.as_u32(), 8);
    assert_eq!(emitter.config.material.alpha_blend(), 0);
    assert!(!emitter.config.material.uses_wboit());
}

#[test]
fn sun_emitter_is_not_saved_or_pickable() {
    let mut system = ParticleSystem::new();
    system.sync_sun_emitter([3.0, 4.0, 5.0], 0.75, [1.0, 0.95, 0.72, 1.0]);

    assert!(system.contains(SUN_EMITTER_ID));
    assert_eq!(system.pickable().count(), 0);
    let saved = system.export();
    assert!(saved.emitters.is_empty());
    assert!(saved.weather.is_none());
}

#[test]
fn sun_emitter_spawns_one_particle_that_never_expires() {
    let mut system = ParticleSystem::new();
    system.sync_sun_emitter([1.0, 2.0, 3.0], 0.5, [1.0, 0.95, 0.72, 1.0]);

    let first = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(first.spawn, 1);
    assert!(first.params.size_life[2] > 1.0e6);

    let later = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(later.spawn, 0);
    assert_eq!(later.reset, 0);
}

#[test]
fn remove_demo_showcase_keeps_user_emitters_and_weather() {
    let mut system = ParticleSystem::new();
    system.seed_default_showcase();
    system.set_weather(Some(MaterialKind::Rain), 1.0, 1.0, 0.0);
    let mut user = EmitterConfig::fire_demo();
    user.origin = [2.0, 0.35, 4.0];
    let user_id = system.add_or_with_id(Some(0x6000_0000_0000_0001), user);
    assert_eq!(system.remove_demo_showcase(), 5);
    assert_eq!(system.len(), 2);
    assert!(system.contains(user_id));
    assert_eq!(system.weather_active(), Some(MaterialKind::Rain));
    assert_eq!(system.demo_showcase_count(), 0);
}

#[test]
fn remove_demo_showcase_matches_legacy_sequential_ids() {
    let mut system = ParticleSystem::new();
    for slot in particle_demo_slots() {
        system.add(slot.config);
    }
    assert_eq!(system.emitters[0].id, 0);
    assert_eq!(system.remove_demo_showcase(), 5);
    assert!(system.is_empty());
}

#[test]
fn add_or_with_id_replaces_existing_instead_of_duplicating() {
    let mut system = ParticleSystem::new();
    let mut first = EmitterConfig::fire_demo();
    first.rate = 40.0;
    let id = system.add_or_with_id(Some(0x6000_0000_0000_0001), first);
    let mut edited = EmitterConfig::fire_demo();
    edited.rate = 220.0;
    let same = system.add_or_with_id(Some(id), edited);
    assert_eq!(same, id);
    assert_eq!(system.len(), 1);
    assert_eq!(system.emitters[0].config.rate, 220.0);
    assert!(system.emitters[0].reset);
}

#[test]
fn add_or_with_id_does_not_reuse_weather_id() {
    let mut system = ParticleSystem::new();
    system.set_weather(Some(MaterialKind::Rain), 1.0, 1.0, 0.0);
    let assigned = system.add_or_with_id(Some(WEATHER_ID), EmitterConfig::fire_demo());
    assert_ne!(assigned, WEATHER_ID);
    assert_eq!(system.len(), 2);
    assert_eq!(system.weather_active(), Some(MaterialKind::Rain));
}

#[test]
fn remove_and_clear_drop_emitters() {
    let mut system = ParticleSystem::new();
    let id = system.add(EmitterConfig::fire_demo());
    assert!(system.remove(id));
    assert!(!system.remove(id));
    assert!(system.is_empty());
    system.add(EmitterConfig::fire_demo());
    system.clear();
    assert!(system.is_empty());
}

#[test]
fn batches_advance_sim_step_only_when_emitting() {
    let mut system = ParticleSystem::new();
    let id = system.add(EmitterConfig::fire_demo());

    let first = system.batches(0.016, [0.0; 3]).remove(0);
    let second = system.batches(0.016, [0.0; 3]).remove(0);
    // El contador de ping-pong alternó: el segundo frame lee el buffer opuesto.
    assert_ne!(first.read_is_a, second.read_is_a);

    system.remove(id);
    assert!(system.batches(0.016, [0.0; 3]).is_empty());
}

#[test]
fn carry_accumulates_fractional_spawn() {
    let mut system = ParticleSystem::new();
    let mut config = EmitterConfig::fire_demo();
    config.rate = 30.0; // 30/s a 60 fps = 0.5 por frame
    let id = system.add(config);

    let first = system.batches(1.0 / 60.0, [0.0; 3]).remove(0);
    assert_eq!(first.spawn, 0); // 0.5 → acarreo
    let second = system.batches(1.0 / 60.0, [0.0; 3]).remove(0);
    assert_eq!(second.spawn, 1); // 0.5 + 0.5 → 1
    let _ = id;
}

#[test]
fn dt_is_clamped_for_kernel_safety() {
    let mut system = ParticleSystem::new();
    system.add(EmitterConfig::fire_demo());
    let batch = system.batches(2.0, [0.0; 3]).remove(0);
    assert_eq!(batch.dt, MAX_DT);
    assert_eq!(batch.dt, 0.05);
}

#[test]
fn fire_params_carry_flammability_upward() {
    let mut system = ParticleSystem::new();
    system.add(EmitterConfig::fire_demo());
    let batch = system.batches(0.016, [0.0; 3]).remove(0);
    assert!(batch.params.phys[0] > 0.0); // flotabilidad +Y
    assert!(batch.params.phys[2] > 0.0); // turbulencia
    assert!(batch.params.env[1] > 0.0); // spin
    assert!(batch.params.collide[2] < 1.0); // encoge al morir
    assert_eq!(batch.params.misc[0], MaterialKind::Fire.as_u32());
    assert_eq!(batch.params.misc[2], BILLBOARD_CAMERA);
    assert_eq!(batch.blend_alpha, 0); // aditivo
    assert_eq!(batch.wboit, 0); // pase directo
    assert_eq!(batch.soft, 1); // soft particles activos
}

#[test]
fn smoke_goes_through_wboit() {
    let mut system = ParticleSystem::new();
    system.add(EmitterConfig::smoke());
    let batch = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(batch.wboit, 1);
    assert_eq!(batch.soft, 1);
    // El humo conserva la banda genérica: solo la niebla la ensancha.
    assert!((batch.softness - DEFAULT_SOFTNESS_M).abs() < 1e-6);
    assert!((batch.params.phys[0] - 1.4).abs() < 0.01); // flotabilidad
    assert!((batch.params.phys[1] - 0.55).abs() < 0.01); // drag
    assert!((batch.params.velocity_spread[1] - 1.15).abs() < 0.01);
    assert!((batch.params.size_life[2] - 2.7).abs() < 0.01); // columna más alta
    // El humo crece con la edad: el shader lo decide, la CPU solo trae la base.
    assert!(batch.params.size_life[0] > 0.5);
}

#[test]
fn fog_recycles_around_the_camera_without_ground_death() {
    let mut system = ParticleSystem::new();
    system.set_weather(Some(MaterialKind::Fog), 1.0, 1.0, 0.0);
    let batch = system.batches(0.016, [4.0, 2.0, 8.0]).remove(0);
    assert_eq!(batch.wboit, 1);
    assert_eq!(batch.params.origin_radius[0], 4.0);
    // Niebla rasante (F6): el kernel la apoya en el plano (0), no flota a -1000.
    assert_eq!(batch.params.env[0], 0.0);
    assert!(batch.params.volume[0] > 0.0);
    // Nubes enormes sin forma (F6): el usuario pidió nubes, no circulitos.
    assert!(batch.params.size_life[0] >= 8.0);
}

#[test]
fn scene_fog_stays_on_the_emitter_not_the_camera() {
    let mut system = ParticleSystem::new();
    let mut config = EmitterConfig::scene_fog();
    config.origin = [3.0, 1.2, -2.0];
    system.add(config);
    let batch = system.batches(0.016, [40.0, 8.0, -12.0]).remove(0);
    assert_eq!(batch.wboit, 1);
    assert_eq!(batch.params.origin_radius[0], 3.0);
    assert_eq!(batch.params.origin_radius[2], -2.0);
    assert!(batch.params.volume[0] < 0.5);
    assert!(batch.params.origin_radius[3] > 1.0);
    assert!(batch.params.size_life[0] < 7.0);
    assert!(batch.params.size_life[2] <= 10.0);
}

#[test]
fn fog_preset_is_soft_alpha_blended_and_see_through() {
    // Base del preset (clima y escena): alfa 0.02 — el 40 % del 0.05
    // anterior, que con el solape de decenas de billboards saturaba a
    // blanco opaco en el centro del emisor.
    let weather = EmitterConfig::fog(1.0);
    assert_eq!(weather.material, MaterialKind::Fog);
    assert!((weather.color_start[3] - 0.02).abs() < 1e-6);
    assert!((weather.color_end[3] - 0.02).abs() < 1e-6);
    assert_eq!(weather.material.alpha_blend(), 1); // alpha estándar, nunca aditivo
    assert!(weather.material.uses_wboit());
    assert!(weather.soft);
    // Banda soft ancha (2,0 m): los sprites de niebla miden 10–20 m y la
    // banda genérica de 0,4 m cortaba contra los muros en seco.
    assert!((weather.softness - FOG_SOFTNESS_M).abs() < 1e-6);

    // Emisor de escena (demo, herramienta de creación e IPC sin overrides):
    // misma base suave y tasa reducida (8/s × 10 s ≈ 80 vivas, no ~160).
    let scene = EmitterConfig::scene_fog();
    assert!((scene.color_start[3] - 0.02).abs() < 1e-6);
    assert!((scene.rate - 8.0).abs() < 1e-6);
    assert!((scene.softness - FOG_SOFTNESS_M).abs() < 1e-6);
    let mut system = ParticleSystem::new();
    system.add(scene);
    let batch = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(batch.params.misc[0], MaterialKind::Fog.as_u32());
    assert_eq!(batch.blend_alpha, 1);
    assert_eq!(batch.wboit, 1);
    assert_eq!(batch.soft, 1);
    // La banda llega al lote (push `depth_params.z` en ambos pases).
    assert!((batch.softness - FOG_SOFTNESS_M).abs() < 1e-6);
    assert!((batch.params.color_start[3] - 0.02).abs() < 1e-6);

    // La intensidad sigue siendo espesor: escala el alfa desde la base.
    let mut dense = ParticleSystem::new();
    dense.add(EmitterConfig::fog(5.0));
    let dense_batch = dense.batches(0.016, [0.0; 3]).remove(0);
    assert!((dense_batch.params.color_start[3] - 0.10).abs() < 1e-6);
}

#[test]
fn sand_carries_granular_flags() {
    let mut system = ParticleSystem::new();
    system.add(EmitterConfig::sand());
    let batch = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(batch.params.misc[0], MaterialKind::Sand.as_u32());
    // bit0 colisión con suelo + bit2 salpicadura; sin acumulación.
    assert_eq!(batch.params.misc[3], 0b001); // suelo, sin splash elástico
    assert!(batch.params.phys[0] < -9.0); // gravedad real
    assert_eq!(batch.params.collide[0], 0.0); // sin rebote
    assert!(batch.params.collide[1] > 0.8); // fricción alta
    assert_eq!(batch.params.misc[2], BILLBOARD_CAMERA);
    assert_eq!(batch.wboit, 0); // pase directo con alpha
    assert!(batch.params.size_life[0] <= 0.01); // granos finos, no discos
    assert!(batch.params.collide[2] < 0.1); // encogen al morir
}

#[test]
fn sand_dust_layer_is_softer_than_grains() {
    let grains = EmitterConfig::sand();
    let dust = EmitterConfig::sand_dust();
    assert!(dust.size > grains.size);
    assert!(dust.color_start[3] <= 0.06);
    assert!(dust.color_start[3] < grains.color_start[3]);
    assert!(!dust.ground_collision);
    assert!(dust.size_end > 1.0);
    assert!(grains.size <= 0.01);
}

#[test]
fn water_splashes_through_wboit() {
    let mut system = ParticleSystem::new();
    system.add(EmitterConfig::water());
    let batch = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(batch.wboit, 1);
    assert_eq!(batch.params.misc[3], 0b101); // suelo + splat
    assert_eq!(batch.params.misc[2], BILLBOARD_STRETCHED);
    assert!(batch.params.collide[0] < 0.1); // casi sin rebote
    assert!(batch.params.collide[3] > 0.2); // stretch por velocidad
    assert!(batch.params.size_life[0] <= 0.012);
    assert!(batch.params.collide[2] <= 0.02); // no crecen al morir
    assert!(batch.params.color_start[3] <= 0.25);
}

#[test]
fn snow_accumulates_on_the_ground() {
    let mut system = ParticleSystem::new();
    system.set_weather(Some(MaterialKind::Snow), 1.0, 1.0, 0.0);
    let batch = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(batch.params.misc[3], 0b011); // suelo + acumulación, sin salpicadura
    assert_eq!(batch.wboit, 0); // nieve sigue por alpha directo
}

#[test]
fn weather_follows_the_camera() {
    let mut system = ParticleSystem::new();
    system.set_weather(Some(MaterialKind::Rain), 5.0, 2.0, -4.0);
    let batch = system.batches(0.016, [12.0, 5.0, -3.0]).remove(0);
    // El origen del emisor de clima se re-centra en la cámara cada frame.
    assert_eq!(batch.params.origin_radius[0], 12.0);
    assert_eq!(batch.params.origin_radius[1], 5.0);
    assert_eq!(batch.params.origin_radius[2], -3.0);
    assert_eq!(batch.params.misc[0], MaterialKind::Rain.as_u32());
    assert_eq!(batch.params.misc[2], 1); // billboard orientado a velocidad
    assert_eq!(batch.blend_alpha, 1); // alpha estándar
    assert!(batch.params.volume[0] > 0.0);
    // Viento a la izquierda (select del editor) y caída acelerada ×2.
    assert_eq!(batch.params.env[2], -4.0);
    assert_eq!(batch.params.velocity_spread[1], -36.0);
    // La densidad escala con la intensidad (capacidad, no solo tasa).
    assert_eq!(batch.max_particles, 2560);
}

#[test]
fn weather_switch_replaces_the_single_emitter() {
    let mut system = ParticleSystem::new();
    system.set_weather(Some(MaterialKind::Rain), 1.0, 1.0, 0.0);
    system.add(EmitterConfig::fire_demo());
    assert_eq!(system.len(), 2);

    system.set_weather(Some(MaterialKind::Snow), 0.5, 1.0, 0.0);
    // El clima anterior desapareció, el fuego sobrevive, la nieve está activa.
    assert_eq!(system.len(), 2);
    assert_eq!(system.weather_active(), Some(MaterialKind::Snow));

    system.set_weather(None, 1.0, 1.0, 0.0);
    assert_eq!(system.weather_active(), None);
    assert_eq!(system.len(), 1); // solo el fuego
}

#[test]
fn weather_intensity_scales_density() {
    let mut system = ParticleSystem::new();
    system.set_weather(Some(MaterialKind::Rain), 10.0, 1.0, 0.0);
    let full = system.batches(1.0, [0.0; 3]).remove(0);
    system.set_weather(Some(MaterialKind::Rain), 1.0, 1.0, 0.0);
    let light = system.batches(1.0, [0.0; 3]).remove(0);
    // La intensidad escala densidad: capacidad Y tasa (lluvia a 10 = supernavalga).
    assert!(full.max_particles > light.max_particles * 5);
    assert!(full.spawn > light.spawn * 5);
}

#[test]
fn global_budget_trims_later_emitters_past_the_cap() {
    let mut system = ParticleSystem::new();
    system.set_max_particles_global(1_000);
    for _ in 0..2 {
        let mut config = EmitterConfig::fire_demo();
        // Each emitter fits the global cap on its own; together they exceed it.
        config.max_particles = 800;
        config.rate = 60_000.0;
        system.add(config);
    }

    let batches = system.batches(0.016, [0.0; 3]);
    assert_eq!(batches[0].max_particles, 800);
    assert_eq!(batches[1].max_particles, 200);
    assert_eq!(batches[0].params.misc[1], 800);
    assert_eq!(batches[1].params.misc[1], 200);
    assert_eq!(
        batches.iter().map(|batch| batch.max_particles).sum::<u32>(),
        1_000
    );
    // The trimmed capacity also bounds this frame's spawn.
    assert!(batches[1].spawn <= 199);
}

#[test]
fn global_budget_leaves_both_emitters_untouched_under_the_cap() {
    let mut system = ParticleSystem::new();
    system.set_max_particles_global(1_000);
    for _ in 0..2 {
        let mut config = EmitterConfig::fire_demo();
        config.max_particles = 400;
        system.add(config);
    }

    let batches = system.batches(0.016, [0.0; 3]);
    assert_eq!(batches[0].max_particles, 400);
    assert_eq!(batches[1].max_particles, 400);
    assert_eq!(
        batches.iter().map(|batch| batch.max_particles).sum::<u32>(),
        800
    );
}

#[test]
fn sun_halo_waits_for_budget_instead_of_losing_its_single_spawn() {
    let mut system = ParticleSystem::new();
    system.set_max_particles_global(1_000);
    for max_particles in [800, 200] {
        let mut config = EmitterConfig::fire_demo();
        config.max_particles = max_particles;
        system.add(config);
    }
    system.sync_sun_emitter([1.0, 2.0, 3.0], 0.5, [1.0, 0.95, 0.72, 1.0]);

    // The two emitters exhaust the budget: the sun batch gets capacity 0 and
    // must not spawn — nor latch its one-shot halo.
    let starved = system.batches(0.016, [0.0; 3]);
    let sun = starved
        .iter()
        .find(|batch| batch.id == SUN_EMITTER_ID)
        .expect("batch del sol");
    assert_eq!(sun.max_particles, 0);
    assert_eq!(sun.spawn, 0);

    // Freeing one emitter leaves room: the halo spawns on the next frame.
    let freed_id = starved[1].id;
    assert!(system.remove(freed_id));
    let fed = system.batches(0.016, [0.0; 3]);
    let sun = fed
        .iter()
        .find(|batch| batch.id == SUN_EMITTER_ID)
        .expect("batch del sol");
    assert_eq!(sun.spawn, 1);
}

#[test]
fn exhausted_global_budget_zeroes_later_capacities_without_panicking() {
    let mut system = ParticleSystem::new();
    system.set_max_particles_global(64);
    for _ in 0..3 {
        let mut config = EmitterConfig::fire_demo();
        config.max_particles = 64;
        system.add(config);
    }

    let batches = system.batches(0.016, [0.0; 3]);
    assert_eq!(batches[0].max_particles, 64);
    assert_eq!(batches[1].max_particles, 0);
    assert_eq!(batches[2].max_particles, 0);
    assert_eq!(batches[1].spawn, 0);
    assert_eq!(batches[1].next_spawn, 0);
    assert_eq!(batches[2].spawn, 0);
    assert_eq!(batches[2].next_spawn, 0);
    assert_eq!(
        batches.iter().map(|batch| batch.max_particles).sum::<u32>(),
        64
    );
}

#[test]
fn export_keeps_the_original_max_particles_after_a_trimmed_batch() {
    let mut system = ParticleSystem::new();
    system.set_max_particles_global(1_000);
    for _ in 0..2 {
        let mut config = EmitterConfig::fire_demo();
        config.max_particles = 800;
        system.add(config);
    }

    // The second emitter is trimmed to 200 for the frame...
    let batches = system.batches(0.016, [0.0; 3]);
    assert_eq!(batches[1].max_particles, 200);

    // ...but the stored config (and therefore the save) is never mutated.
    let saved = system.export();
    assert_eq!(saved.emitters.len(), 2);
    assert_eq!(saved.emitters[0].max_particles, 800);
    assert_eq!(saved.emitters[1].max_particles, 800);
}

#[test]
fn light_emitter_saves_and_restores_its_light_fields() {
    let mut system = ParticleSystem::new();
    let mut config = EmitterConfig::light([1.5, 2.5, -3.5]);
    config.color_start = [1.0, 0.5, 0.25, 1.0];
    config.color_end = config.color_start;
    config.intensity = 6.0;
    config.light_range = 24.0;
    config.cast_shadows = false;
    let id = system.add_or_with_id(Some(0x6000_0000_0000_0001), config);
    assert_eq!(id, 0x6000_0000_0000_0001);

    let saved = system.export();
    assert_eq!(saved.emitters.len(), 1);
    let snapshot = &saved.emitters[0];
    assert_eq!(snapshot.material, "light");
    assert_eq!(snapshot.position, [1.5, 2.5, -3.5]);
    assert_eq!(snapshot.color, Some([1.0, 0.5, 0.25]));
    assert_eq!(snapshot.intensity, 6.0);
    assert_eq!(snapshot.range, 24.0);
    assert!(!snapshot.cast_shadows);

    let mut restored = ParticleSystem::new();
    restored.restore(&saved);
    let light = &restored.emitters[0].config;
    assert_eq!(light.material, MaterialKind::Light);
    assert_eq!(light.origin, [1.5, 2.5, -3.5]);
    assert_eq!(light.size, 0.5);
    assert_eq!(&light.color_start[..3], &[1.0, 0.5, 0.25]);
    assert_eq!(light.intensity, 6.0);
    assert_eq!(light.light_range, 24.0);
    assert!(!light.cast_shadows);
}

#[test]
fn old_particle_snapshots_default_the_new_light_fields() {
    let old = serde_json::json!({
        "id": 7,
        "material": "fire",
        "position": [1.0, 2.0, 3.0],
        "size": 0.4
    });
    let snapshot: crate::engine3d::ipc::SaveParticleEmitterSnapshot =
        serde_json::from_value(old).expect("old snapshot");
    assert_eq!(snapshot.intensity, 1.0);
    assert_eq!(snapshot.range, 0.0);
    assert!(snapshot.cast_shadows);

    let light_without_new_fields = serde_json::json!({
        "id": 8,
        "material": "light",
        "position": [4.0, 5.0, 6.0],
        "size": 0.75
    });
    let snapshot: crate::engine3d::ipc::SaveParticleEmitterSnapshot =
        serde_json::from_value(light_without_new_fields).expect("light snapshot");
    let mut system = ParticleSystem::new();
    system.restore(&crate::engine3d::ipc::SaveParticlesSnapshot {
        weather: None,
        emitters: vec![snapshot],
    });
    let light = &system.emitters[0].config;
    assert_eq!(
        light.light_range,
        EmitterConfig::light([0.0; 3]).light_range
    );
    assert_eq!(light.intensity, 1.0);
    assert!(light.cast_shadows);
}

#[test]
fn add_particle_emitter_command_parses_light_fields() {
    use crate::engine3d::ipc::EngineCommand3dOnly;
    let value = serde_json::json!({
        "cmd": "add_particle_emitter",
        "id": 123u64,
        "material": "light",
        "position": [1.0, 2.0, 3.0],
        "color": [1.0, 0.5, 0.25],
        "size": 0.7,
        "intensity": 6.0,
        "range": 24.0,
        "cast_shadows": false
    });
    let command: EngineCommand3dOnly = serde_json::from_value(value).expect("light command");
    match command {
        EngineCommand3dOnly::Particles(ParticlesCommand::AddParticleEmitter {
            material,
            position,
            size,
            color,
            intensity,
            range,
            cast_shadows,
            id,
            ..
        }) => {
            assert_eq!(material, "light");
            assert_eq!(position, [1.0, 2.0, 3.0]);
            assert_eq!(size, Some(0.7));
            assert_eq!(color, Some([1.0, 0.5, 0.25]));
            assert_eq!(intensity, Some(6.0));
            assert_eq!(range, Some(24.0));
            assert_eq!(cast_shadows, Some(false));
            assert_eq!(id, Some(123));
        }
        other => panic!("unexpected command: {other:?}"),
    }
}

#[test]
fn light_particle_emitter_collects_as_point_light() {
    let mut system = ParticleSystem::new();
    let mut config = EmitterConfig::light([2.0, 3.0, 4.0]);
    config.intensity = 3.5;
    config.light_range = 18.0;
    config.cast_shadows = true;
    system.add_or_with_id(Some(0x6000_0000_0000_0009), config);
    let fire_id = system.add(EmitterConfig::fire_demo());
    let sources = system.point_light_sources(0.0);
    assert_eq!(sources.len(), 2);
    assert_eq!(sources[0].id, 0x6000_0000_0000_0009);
    assert_eq!(sources[0].position, [2.0, 3.0, 4.0]);
    assert_eq!(sources[0].shadow_position, [2.0, 3.0, 4.0]);
    assert_eq!(sources[0].intensity, 3.5);
    assert_eq!(sources[0].range, 18.0);
    assert!(sources[0].cast_shadows);
    assert_eq!(sources[1].id, fire_id);
    assert!(sources[1].cast_shadows);
    assert!(sources[1].occluder_radius > 0.0);
}

#[test]
fn point_light_ubo_marks_unshadowed_lights_with_a_negative_slot() {
    use crate::engine3d::vulkan::PointLightsUniform;
    let mut unshadowed = EmitterConfig::light([1.0, 2.0, 3.0]);
    unshadowed.cast_shadows = false;
    let mut shadowed = EmitterConfig::light([4.0, 5.0, 6.0]);
    shadowed.cast_shadows = true;
    let mut system = ParticleSystem::new();
    system.add(unshadowed);
    system.add(shadowed);
    let selected = select_point_lights(&system.point_light_sources(0.0), [0.0; 3]);
    let uniform = PointLightsUniform::from_selected(&selected);
    assert_eq!(uniform.header[0], 2.0);
    let mut slots = [
        uniform.lights[0].shadow_info[0],
        uniform.lights[1].shadow_info[0],
    ];
    slots.sort_by(f32::total_cmp);
    assert_eq!(slots, [-1.0, 0.0]);
}

#[test]
fn script_presets_include_the_light_defaults() {
    let presets = ParticleSystem::script_presets();
    let light = presets
        .iter()
        .find(|(material, _)| material.as_str() == "light")
        .map(|(_, value)| value)
        .expect("light preset");
    assert_eq!(light["material"], "light");
    assert_eq!(light["intensity"], 4.0);
    assert_eq!(light["range"], 15.0);
    assert_eq!(light["cast_shadows"], true);
    assert_eq!(light["enabled"], true);
}

#[test]
fn list_particle_emitters_command_parses() {
    use crate::engine3d::ipc::EngineCommand3dOnly;
    let command: EngineCommand3dOnly =
        serde_json::from_value(serde_json::json!({"cmd": "list_particle_emitters"}))
            .expect("list command");
    assert!(matches!(
        command,
        EngineCommand3dOnly::Particles(ParticlesCommand::ListParticleEmitters)
    ));
}

#[test]
fn light_orb_spawns_once_like_the_sun() {
    let mut system = ParticleSystem::new();
    system.add(EmitterConfig::light([1.0, 2.0, 3.0]));
    let first = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(first.spawn, 1);
    assert_eq!(first.blend_alpha, 0);
    assert_eq!(first.wboit, 0);
    assert_eq!(first.params.misc[0], MaterialKind::Light.as_u32());
    let later = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(later.spawn, 0);
}

#[test]
fn disabled_emitter_hides_orb_light_and_particles_until_reenabled() {
    use rai_engine_core::scripting::ParticleEmitterPatch;
    let mut system = ParticleSystem::new();
    let mut config = EmitterConfig::light([2.0, 3.0, 4.0]);
    config.enabled = false;
    config.intensity = 7.0;
    config.light_range = 22.0;
    config.cast_shadows = true;
    let id = system.add_or_with_id(Some(0x6000_0000_0000_0010), config);

    assert!(system.batches(0.016, [0.0; 3]).is_empty());
    assert!(system.point_light_sources(0.0).is_empty());
    assert_eq!(system.pickable().count(), 0);

    assert!(system.patch_emitter(
        id,
        &ParticleEmitterPatch {
            enabled: Some(true),
            ..Default::default()
        }
    ));
    let source = &system.emitters[0].config;
    assert_eq!(source.origin, [2.0, 3.0, 4.0]);
    assert_eq!(source.intensity, 7.0);
    assert_eq!(source.light_range, 22.0);
    assert!(source.cast_shadows);

    let batch = system.batches(0.016, [0.0; 3]).remove(0);
    assert_eq!(batch.spawn, 1);
    let lights = system.point_light_sources(0.0);
    assert_eq!(lights.len(), 1);
    assert_eq!(lights[0].intensity, 7.0);
    assert_eq!(lights[0].range, 22.0);

    assert!(system.patch_emitter(
        id,
        &ParticleEmitterPatch {
            enabled: Some(false),
            ..Default::default()
        }
    ));
    assert!(system.batches(0.016, [0.0; 3]).is_empty());
    assert!(system.point_light_sources(0.0).is_empty());
}

#[test]
fn emitter_patch_changes_only_given_keys_and_clamps_values() {
    use rai_engine_core::scripting::ParticleEmitterPatch;
    let mut system = ParticleSystem::new();
    let id = system.add_or_with_id(Some(7), EmitterConfig::light([1.0, 2.0, 3.0]));
    assert!(system.patch_emitter(
        id,
        &ParticleEmitterPatch {
            intensity: Some(99.0),
            range: Some(0.01),
            color: Some([2.0, -1.0, 0.5]),
            cast_shadows: Some(false),
            ..Default::default()
        }
    ));
    let config = &system.emitters[0].config;
    assert_eq!(config.origin, [1.0, 2.0, 3.0]);
    assert_eq!(config.size, EmitterConfig::light([0.0; 3]).size);
    assert_eq!(config.intensity, 20.0);
    assert_eq!(config.light_range, 0.5);
    assert_eq!(config.color_start[0], 1.0);
    assert_eq!(config.color_start[1], 0.0);
    assert_eq!(config.color_start[2], 0.5);
    assert!(!config.cast_shadows);
    assert!(!system.patch_emitter(999, &ParticleEmitterPatch::default()));
}

#[test]
fn emitter_enabled_persists_and_old_snapshots_default_true() {
    let mut system = ParticleSystem::new();
    let mut config = EmitterConfig::light([1.0, 2.0, 3.0]);
    config.enabled = false;
    system.add_or_with_id(Some(5), config);
    let saved = system.export();
    assert!(!saved.emitters[0].enabled);
    let mut restored = ParticleSystem::new();
    restored.restore(&saved);
    assert!(!restored.emitters[0].config.enabled);

    let old = serde_json::json!({
        "id": 9,
        "material": "light",
        "position": [1.0, 2.0, 3.0],
        "size": 0.5
    });
    let snapshot: crate::engine3d::ipc::SaveParticleEmitterSnapshot =
        serde_json::from_value(old).expect("old snapshot");
    assert!(snapshot.enabled);
}

#[test]
fn set_particle_emitter_command_parses_partial_fields() {
    use crate::engine3d::ipc::EngineCommand3dOnly;
    let value = serde_json::json!({
        "cmd": "set_particle_emitter",
        "id": 123u64,
        "enabled": false,
        "intensity": 6.0,
        "color": [1.0, 0.5, 0.25]
    });
    let command: EngineCommand3dOnly = serde_json::from_value(value).expect("set command");
    match command {
        EngineCommand3dOnly::Particles(ParticlesCommand::SetParticleEmitter {
            id,
            enabled,
            intensity,
            color,
            position,
            ..
        }) => {
            assert_eq!(id, 123);
            assert_eq!(enabled, Some(false));
            assert_eq!(intensity, Some(6.0));
            assert_eq!(color, Some([1.0, 0.5, 0.25]));
            assert_eq!(position, None);
        }
        other => panic!("unexpected command: {other:?}"),
    }
}

#[test]
fn play_baseline_restores_enabled_and_patched_settings() {
    use rai_engine_core::scripting::ParticleEmitterPatch;
    let mut system = ParticleSystem::new();
    let id = system.add_or_with_id(Some(5), EmitterConfig::light([1.0, 2.0, 3.0]));
    let baseline = system.emitter_configs();
    assert!(system.patch_emitter(
        id,
        &ParticleEmitterPatch {
            enabled: Some(false),
            intensity: Some(9.0),
            ..Default::default()
        }
    ));
    assert!(!system.emitters[0].config.enabled);
    assert_eq!(system.emitters[0].config.intensity, 9.0);
    system.restore_emitter_configs(&baseline);
    assert!(system.emitters[0].config.enabled);
    assert_eq!(system.emitters[0].config.intensity, 4.0);
}

#[test]
fn automatic_ids_never_replace_or_shadow_saved_emitters() {
    let saved = |id| crate::engine3d::ipc::SaveParticleEmitterSnapshot {
        id,
        material: "fire".to_string(),
        ..Default::default()
    };
    let mut system = ParticleSystem::new();
    system.restore(&crate::engine3d::ipc::SaveParticlesSnapshot {
        weather: None,
        emitters: vec![saved(0), saved(0x6000_0000_0000_0001)],
    });
    let auto = system.add(EmitterConfig::fire_demo());
    assert_eq!(auto, 1, "stays below the range the UI hands out");
    system.add_or_with_id(Some(0x6000_0000_0000_0002), EmitterConfig::fire_demo());
    assert_eq!(system.add(EmitterConfig::fire_demo()), 2);
    assert_eq!(system.len(), 5);
}
