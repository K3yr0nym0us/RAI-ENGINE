//! Límites del mundo circular: radio, cupos de features y biomas.
//!
//! El terreno se recorta a un disco. Las cuotas por defecto (15 montañas de
//! 180 m, 4 biomas a partes iguales) no caben en un radio pequeño y dejan el
//! mapa como un desierto con nieve suelta. Aquí se escala todo al radio real.
//!
//! El modelo de biomas usa temperatura, humedad y lapse rate, con salts por
//! dominio y una cuadrícula de chunks por capas Y. Créditos y referencias de
//! diseño en `THIRD_PARTY_NOTICES.md` en la raíz del repositorio.

use rai_plugin_api::worldgen_limits::{
    WorldFeature, desert_share_cap, feature_cap, lake_depth_cap,
};

use crate::config::{
    BiomeShares, BiomesConfig, FeatureConfig, RiversConfig, WorldBounds, WorldGenConfig,
    plains_height,
};

/// Radio mínimo del disco generado (metros). Coincide con un mundo jugable.
///
/// Espejo de `MIN_WORLD_FACE_3D` / `MIN_WORLD_RADIUS_3D` del motor
/// (`engine/src/engine3d/config_3d/world_bounds.rs`). El motor no depende de
/// este crate (el plugin puede no estar instalado), así que ambos lugares
/// mantienen el valor duplicado a propósito con esta referencia cruzada.
pub const MIN_WORLDGEN_RADIUS: f32 = 15.0;
/// Radio máximo del disco (diámetro 2000 m). Espejo de `MAX_WORLD_FACE_3D`.
pub const MAX_WORLDGEN_RADIUS: f32 = 1000.0;
/// Radio por defecto: isla compacta para iterar.
pub const DEFAULT_WORLDGEN_RADIUS: f32 = 128.0;
/// Altura mínima del volumen (cuevas + relieve). Espejo de `MIN_WORLD_HEIGHT_3D`.
pub const MIN_WORLDGEN_HEIGHT: f32 = 48.0;
/// Altura máxima del volumen. Espejo de `MAX_WORLD_HEIGHT_3D`.
/// Cabe una montaña de ~0,20 del lado máximo (2000 m → 405 m de pico); el
/// volumen que pide el ajuste (~535 m a 2000 m) queda por debajo de este tope.
pub const MAX_WORLDGEN_HEIGHT: f32 = 640.0;
/// Margen al borde del disco para no plantar sitios en el recorte.
pub const SITE_EDGE_MARGIN: f32 = 24.0;

/// Radio del **mundo visible**. Si el área generada es mayor, el grade y los
/// rasgos se escalan a este radio.
#[inline]
#[must_use]
pub fn world_radius(bounds: &WorldBounds) -> f32 {
    let width = if bounds.visible_width > 0.0 {
        bounds.visible_width
    } else {
        bounds.width
    };
    let length = if bounds.visible_length > 0.0 {
        bounds.visible_length
    } else {
        bounds.length
    };
    width.min(length) * 0.5
}

/// Radio del área generada (puede incluir margen de crecimiento).
#[inline]
#[must_use]
pub fn generation_radius(bounds: &WorldBounds) -> f32 {
    bounds.width.min(bounds.length) * 0.5
}

/// Factor de densidad de sitios: el plan cubre el área generada (que puede ser
/// mayor que el mundo visible) y necesita más sitios para conservar la misma
/// densidad dentro del mundo jugable.
#[inline]
#[must_use]
pub fn generation_density(bounds: &WorldBounds) -> f32 {
    let visible = world_radius(bounds).max(1.0);
    let area = generation_radius(bounds).max(visible);
    (area / visible).powi(2).max(1.0)
}

/// Altura del volumen a partir del radio (el usuario solo elige el radio).
#[must_use]
pub fn height_for_radius(radius: f32) -> f32 {
    (radius * 0.55).clamp(MIN_WORLDGEN_HEIGHT, MAX_WORLDGEN_HEIGHT)
}

/// Cuántos círculos de `spacing` caben en el disco (empaquetado ~45 %).
#[must_use]
pub fn max_sites_in_disk(radius: f32, spacing: f32) -> u32 {
    let spacing = spacing.max(8.0);
    let usable = (radius - SITE_EDGE_MARGIN).max(0.0);
    if usable < spacing * 0.35 {
        return u32::from(usable > 8.0);
    }
    let area = std::f32::consts::PI * usable * usable;
    let cell = std::f32::consts::PI * (spacing * 0.5) * (spacing * 0.5);
    ((area / cell) * 0.45).floor().max(0.0) as u32
}

/// Biomas de suelo (pradera, bosque, desierto) que un radio puede hospedar
/// sin fragmentar el clima. La nieve y el lodo no son huecos.
#[must_use]
pub fn max_biome_slots(radius: f32) -> u32 {
    if radius < 80.0 { 2 } else { 3 }
}

/// Amplitud de la rampa actual (mínimo). Es la que deja los mundos pequeños
/// suaves, sin una ladera base exagerada.
#[must_use]
fn current_grade_amplitude(radius: f32) -> f32 {
    (radius * 0.12).clamp(4.0, 56.0)
}

/// Amplitud máxima, con mucha altura base; se reserva para los
/// mundos grandes, donde el desnivel absoluto debe notarse más.
#[must_use]
fn previous_grade_amplitude(radius: f32) -> f32 {
    (radius * 0.16).clamp(28.0, 64.0)
}

/// Desnivel de la rampa cardinal (metros de lado a lado), calculado por tamaño:
/// los mundos pequeños se acercan al mínimo actual y los grandes al máximo
/// anterior. Así el desnivel crece con el mundo en vez de ser fijo.
#[must_use]
pub fn land_grade_amplitude(radius: f32) -> f32 {
    // Referencia de la curva: se mantiene en 32 m aunque el mínimo de validación
    // baje a 20 m, para no cambiar el terreno generado (tests golden).
    const GRADE_CURVE_MIN_RADIUS: f32 = 32.0;
    let radius = radius.max(GRADE_CURVE_MIN_RADIUS);
    let t = ((radius - GRADE_CURVE_MIN_RADIUS) / (MAX_WORLDGEN_RADIUS - GRADE_CURVE_MIN_RADIUS))
        .clamp(0.0, 1.0);
    let low = current_grade_amplitude(radius);
    let high = previous_grade_amplitude(radius);
    low + (high - low) * t
}

/// Ancho máximo de la base de una montaña respecto al lado visible.
pub const MOUNTAIN_BASE_SHARE: f32 = 0.60;
/// Altura de una montaña respecto al ancho de su base: más serían agujas.
pub const MOUNTAIN_HEIGHT_PER_BASE: f32 = 0.3375;

/// Altura que pide el tamaño del mundo. No depende de `maxHeight`: con la base
/// fijada por el lado, un tope menor las dejaría en lomas (también en proyectos
/// guardados con los valores antiguos).
fn mountain_height(config: &WorldGenConfig) -> f32 {
    let side = world_radius(&config.bounds) * 2.0;
    side * MOUNTAIN_BASE_SHARE * MOUNTAIN_HEIGHT_PER_BASE
}
/// Altura de montaña **sobre el terreno local** (la rampa ya ocupó `grade` metros).
#[must_use]
pub fn mountain_relief(config: &WorldGenConfig) -> f32 {
    let grade = land_grade_amplitude(world_radius(&config.bounds));
    let cap = (config.bounds.height - plains_height() - grade - 12.0).max(3.0);
    mountain_height(config).min(cap)
}

/// Ríos y lagos pedidos, que limitan el desierto.
fn water_sources(config: &WorldGenConfig) -> (u32, u32) {
    let rivers = if config.rivers.enabled {
        config.rivers.max_count
    } else {
        0
    };
    let lakes = if config.lakes.base.enabled {
        config.lakes.base.max_count
    } else {
        0
    };
    (rivers, lakes)
}

/// Biomas con el desierto recortado al tope que deja el agua pedida. Lo que
/// sobra pasa a los demás en su proporción; si el desierto era el único, la
/// pradera se activa con el resto.
#[must_use]
pub fn desert_limited(config: &WorldGenConfig) -> BiomesConfig {
    limit_desert(
        config.biomes,
        world_radius(&config.bounds) * 2.0,
        water_sources(config),
    )
}

fn limit_desert(mut biomes: BiomesConfig, side: f32, (rivers, lakes): (u32, u32)) -> BiomesConfig {
    let Some(shares) = biomes.shares else {
        return biomes;
    };
    if !biomes.desert || shares.desert == 0 {
        return biomes;
    }
    let cap = desert_share_cap(side, rivers, lakes);
    let on = |enabled: bool, share: u8| if enabled { u32::from(share) } else { 0 };
    let mut others = [
        on(biomes.grassland, shares.grassland),
        on(biomes.forest, shares.forest),
    ];
    let rest: u32 = others.iter().sum();
    let desert = u32::from(shares.desert);
    if desert * 100 <= cap * (desert + rest) {
        return biomes;
    }
    let free = 100 - cap;
    if rest == 0 {
        biomes.grassland = true;
        others = [free, 0];
    } else {
        others = others.map(|share| share * free / rest);
        // El redondeo va al mayor para que sigan sumando 100.
        let left = free - others.iter().sum::<u32>();
        let mut largest = 0;
        for (i, share) in others.iter().enumerate() {
            if *share > others[largest] {
                largest = i;
            }
        }
        others[largest] += left;
    }
    biomes.shares = Some(BiomeShares {
        grassland: others[0] as u8,
        forest: others[1] as u8,
        snow: 0,
        desert: cap as u8,
    });
    biomes
}

/// Radio visible al que la profundidad pedida se aplica tal cual (mundo de 256 m).
const REFERENCE_RADIUS: f32 = 128.0;
/// Ancho del agua que se ve en un río respecto al lado del mundo (20 m a 500 m).
const RIVER_VISIBLE_SHARE: f32 = 0.04;
/// Media anchura mojada por cada metro de semiancho del cauce
/// (`water::RIVER_BAND` y el cajón de `field::valley`).
const WET_PER_HALF_WIDTH: f32 = 1.04;
/// Semiancho mínimo en mundos diminutos (m).
const MIN_RIVER_HALF_WIDTH: f32 = 1.5;
/// Radios de lago, en anchos visibles de río: el agua mide más de cuatro.
const LAKE_RADIUS_IN_RIVERS: (f32, f32) = (2.75, 3.25);

/// Semiancho y profundidad de los ríos. El ancho sale del tamaño del mundo;
/// el pedido, respecto al de serie, solo lo ajusta.
#[must_use]
pub fn river_size(config: &WorldGenConfig) -> (f32, f32) {
    let radius = world_radius(&config.bounds);
    let asked = (config.rivers.width / RiversConfig::default().width).clamp(0.5, 1.5);
    let half =
        (radius * RIVER_VISIBLE_SHARE / WET_PER_HALF_WIDTH * asked).max(MIN_RIVER_HALF_WIDTH);
    // Con menos de 1,6 m el agua no llega a las paredes del cauce.
    let depth = config.rivers.depth * (radius / REFERENCE_RADIUS).sqrt();
    (half, depth.clamp(1.6, 4.5))
}

/// Ancho del agua que se ve en un río del mundo (m).
#[must_use]
pub fn river_visible_width(config: &WorldGenConfig) -> f32 {
    river_size(config).0 * 2.0 * WET_PER_HALF_WIDTH
}

/// Radio de un lago: proporcional al ancho de los ríos del mundo, tenga o no
/// uno que lo alimente. El sorteado con la configuración solo decide su
/// posición entre el menor y el mayor.
#[must_use]
pub fn lake_radius(config: &WorldGenConfig, drawn: f32) -> f32 {
    let (low, high) = (config.lakes.base.min_size, config.lakes.base.max_size);
    let t = if high > low {
        ((drawn - low) / (high - low)).clamp(0.0, 1.0)
    } else {
        0.5
    };
    let (small, large) = LAKE_RADIUS_IN_RIVERS;
    river_visible_width(config) * (small + (large - small) * t)
}

/// Ajusta cotas, tamaños y biomas al rectángulo de generación. Idempotente.
pub fn fit_config_to_world(config: &mut WorldGenConfig) {
    // Rectángulo explícito: no se fuerza cuadrado (caras N/S/E/O independientes).
    config.bounds.width = config.bounds.width.clamp(30.0, 2000.0);
    config.bounds.length = config.bounds.length.clamp(30.0, 2000.0);
    let radius = world_radius(&config.bounds).clamp(MIN_WORLDGEN_RADIUS, MAX_WORLDGEN_RADIUS);
    let area_radius =
        generation_radius(&config.bounds).clamp(MIN_WORLDGEN_RADIUS, MAX_WORLDGEN_RADIUS);
    config.bounds.height = config
        .bounds
        .height
        .clamp(MIN_WORLDGEN_HEIGHT, MAX_WORLDGEN_HEIGHT);

    // El tope del desierto sale del agua pedida, antes de recortarla.
    let water = water_sources(config);

    fit_feature(
        &mut config.hills.base,
        radius,
        area_radius,
        0.04,
        0.09,
        0.24,
    );
    config.hills.max_height = config
        .hills
        .max_height
        .clamp(4.0, (radius * 0.028).clamp(5.0, 12.0));
    // Ladera suave (~25°): la rampa ocupa ~0.6 del radio, así que radio ≥ 3.3 × altura.
    let climb_radius = (config.hills.max_height * 3.3).max(14.0).min(radius * 0.14);
    config.hills.base.max_size = config.hills.base.max_size.max(climb_radius);
    config.hills.base.min_size = config
        .hills
        .base
        .min_size
        .max(climb_radius * 0.65)
        .min(config.hills.base.max_size * 0.85);

    let grade = land_grade_amplitude(radius);
    let mountain_want = mountain_height(config);
    // Dos faldas sumadas pueden pasar algo de la cima más alta.
    let need = plains_height() + grade + mountain_want * 1.1 + 18.0;
    config.bounds.height = config
        .bounds
        .height
        .max(need)
        .clamp(MIN_WORLDGEN_HEIGHT, MAX_WORLDGEN_HEIGHT);

    // Las montañas pedidas se plantan todas (se estrechan si hace falta): su
    // único tope es el que enseña el editor (`limit_to_size`).
    let peaks = config.mountains.base.max_count;
    fit_feature(
        &mut config.mountains.base,
        radius,
        area_radius,
        0.50,
        0.60,
        0.58,
    );
    config.mountains.base.max_count = peaks;
    let hill_span = config.hills.base.max_size.max(1.0);
    let want_span = (hill_span * 3.0).min(radius * 0.45);
    config.mountains.base.max_size = config.mountains.base.max_size.max(want_span);
    config.mountains.base.min_size = (config.hills.base.min_size * 3.0)
        .min(config.mountains.base.max_size * 0.75)
        .max(10.0);
    config.mountains.max_height = mountain_relief(config);
    let mountain_foot = (config.mountains.max_height * 1.25).min(radius * MOUNTAIN_BASE_SHARE);
    config.mountains.base.max_size = config.mountains.base.max_size.max(mountain_foot);
    config.mountains.base.min_size = config
        .mountains
        .base
        .min_size
        .min(config.mountains.base.max_size * 0.75)
        .max(10.0);
    fit_feature(
        &mut config.plains.base,
        radius,
        area_radius,
        0.16,
        0.40,
        0.32,
    );
    // sep > 2*max_frac: si no, dos lagos grandes se tocan o se solapan.
    fit_feature(
        &mut config.lakes.base,
        radius,
        area_radius,
        0.07,
        0.18,
        0.58,
    );

    let river_span = (radius * 1.5).max(40.0);
    config.rivers.length_max = config.rivers.length_max.min(river_span).max(40.0);
    config.rivers.length_min = config
        .rivers
        .length_min
        .min(config.rivers.length_max * 0.45)
        .max(20.0);
    let cave_cap = ((area_radius / 22.0).floor() as u32).clamp(1, 16);
    config.caves.max_count = config.caves.max_count.min(cave_cap);

    config.biomes = limit_desert(clamp_biomes(config.biomes, radius), radius * 2.0, water);
    limit_to_size(config, radius * 2.0);
}

/// Cupos y alturas por tamaño de mapa, los mismos que enseña el
/// editor: un script no puede pasarlos.
fn limit_to_size(config: &mut WorldGenConfig, side: f32) {
    let cap = |feature| feature_cap(feature, side);
    for (base, feature) in [
        (&mut config.mountains.base, WorldFeature::Mountains),
        (&mut config.hills.base, WorldFeature::Hills),
        (&mut config.plains.base, WorldFeature::Plains),
        (&mut config.lakes.base, WorldFeature::Lakes),
    ] {
        base.max_count = base.max_count.min(cap(feature));
    }
    config.rivers.max_count = config.rivers.max_count.min(cap(WorldFeature::Rivers));
    config.caves.max_count = config.caves.max_count.min(cap(WorldFeature::Caves));
    config.lakes.max_depth = config.lakes.max_depth.min(lake_depth_cap(side));
}

fn fit_feature(
    feature: &mut FeatureConfig,
    radius: f32,
    area_radius: f32,
    min_frac: f32,
    max_frac: f32,
    sep_frac: f32,
) {
    let max_size = (radius * max_frac).max(10.0);
    let min_size = (radius * min_frac).min(max_size);
    feature.max_size = feature.max_size.min(max_size).max(min_size);
    feature.min_size = feature.min_size.clamp(min_size * 0.6, feature.max_size);
    let spacing = (radius * sep_frac).max(feature.min_size);
    feature.min_separation = spacing.min(radius.max(1.0));
    let cap = max_sites_in_disk(area_radius, feature.min_separation).max(1);
    if feature.enabled {
        feature.max_count = feature.max_count.min(cap);
    }
}

/// Recorta los biomas de suelo a los huecos del radio; sin ninguno queda la
/// pradera. La nieve siempre corona las montañas.
fn clamp_biomes(requested: BiomesConfig, radius: f32) -> BiomesConfig {
    let slots = max_biome_slots(radius) as usize;
    let mut kept = 0usize;
    let mut flags = [requested.grassland, requested.forest, requested.desert];
    for flag in &mut flags {
        if *flag && kept < slots {
            kept += 1;
        } else {
            *flag = false;
        }
    }
    BiomesConfig {
        grassland: flags[0] || kept == 0,
        forest: flags[1],
        desert: flags[2],
        snow: true,
        shares: requested.shares,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WorldGenConfig;

    #[test]
    fn small_world_cannot_host_fifty_mountains() {
        let mut config = WorldGenConfig::default();
        config.bounds.width = 64.0;
        config.bounds.length = 64.0;
        config.mountains.base.max_count = 50;
        config.mountains.base.max_size = 180.0;
        fit_config_to_world(&mut config);
        assert!(config.mountains.base.max_count <= 3);
        assert!(config.mountains.base.max_size < 64.0);
        assert!(world_radius(&config.bounds) <= MAX_WORLDGEN_RADIUS);
    }

    #[test]
    fn default_radius_keeps_a_handful_of_peaks() {
        let mut config = WorldGenConfig::default();
        fit_config_to_world(&mut config);
        let radius = world_radius(&config.bounds);
        assert!((radius - DEFAULT_WORLDGEN_RADIUS).abs() < 0.5);
        assert!(config.mountains.base.max_count <= 8);
        assert!(config.lakes.base.max_count <= 6);
        assert!(config.biomes.grassland);
        assert!(config.biomes.forest);
        assert!(config.biomes.snow);
    }

    #[test]
    fn biome_slots_grow_with_radius() {
        assert_eq!(max_biome_slots(50.0), 2);
        assert_eq!(max_biome_slots(128.0), 3);
        assert_eq!(max_biome_slots(400.0), 3);
    }

    #[test]
    fn kilometre_world_keeps_all_biome_slots() {
        let mut config = WorldGenConfig::default();
        config.bounds.width = 1000.0;
        config.bounds.length = 1000.0;
        fit_config_to_world(&mut config);
        assert!((world_radius(&config.bounds) - 500.0).abs() < 0.5);
        assert_eq!(max_biome_slots(500.0), 3);
        assert!(config.biomes.grassland);
        assert!(config.biomes.forest);
        assert!(config.biomes.snow);
        assert!(config.biomes.desert);
    }

    #[test]
    fn mountains_follow_the_rule_two_proportions() {
        for side in [64.0, 256.0, 500.0, 1000.0, 2000.0] {
            let mut config = WorldGenConfig::default();
            config.bounds.width = side;
            config.bounds.length = side;
            config.bounds.height = 128.0;
            fit_config_to_world(&mut config);
            // Rule 2: height is about 0.34 x the maximum base width
            // (0.60 x the world side); this is about 0.20 x the side.
            let want = side * MOUNTAIN_BASE_SHARE * MOUNTAIN_HEIGHT_PER_BASE;
            assert!(
                (config.mountains.max_height - want).abs() < 0.5,
                "montaña {} m, objetivo {want} m (lado {side})",
                config.mountains.max_height
            );
        }
    }

    #[test]
    fn the_height_ceiling_does_not_clamp_the_mountain() {
        let side = 2000.0;
        let mut config = WorldGenConfig::default();
        config.bounds.width = side;
        config.bounds.length = side;
        config.bounds.height = 128.0;
        fit_config_to_world(&mut config);
        let want = side * MOUNTAIN_BASE_SHARE * MOUNTAIN_HEIGHT_PER_BASE;
        // Same volume formula as `fit_config_to_world`: it raises the volume
        // enough for two mountain skirts and still fits under the hard ceiling.
        let need =
            crate::config::plains_height() + land_grade_amplitude(side * 0.5) + want * 1.1 + 18.0;
        let expected = need.clamp(MIN_WORLDGEN_HEIGHT, MAX_WORLDGEN_HEIGHT);
        assert!(
            (config.bounds.height - expected).abs() < 0.1,
            "volumen {} m, esperado {expected} m",
            config.bounds.height
        );
        assert!(
            config.bounds.height < MAX_WORLDGEN_HEIGHT,
            "el volumen de 2000 m debe caber bajo el tope"
        );
        assert!(
            (config.mountains.max_height - want).abs() < 0.5,
            "la montaña {} m no debe quedar recortada por el tope (objetivo {want} m)",
            config.mountains.max_height
        );
    }

    #[test]
    fn mountains_are_at_least_three_times_the_hills() {
        for side in [256.0, 512.0, 1000.0] {
            let mut config = WorldGenConfig::default();
            config.bounds.width = side;
            config.bounds.length = side;
            config.bounds.height = 128.0;
            fit_config_to_world(&mut config);
            assert!(
                config.mountains.base.max_size + 0.5 >= config.hills.base.max_size * 3.0,
                "radio montaña {} vs colina {} (lado {side})",
                config.mountains.base.max_size,
                config.hills.base.max_size
            );
            assert!(
                config.mountains.max_height + 0.5 >= config.hills.max_height * 3.0,
                "altura montaña {} vs colina {} (lado {side})",
                config.mountains.max_height,
                config.hills.max_height
            );
        }
    }

    #[test]
    fn rivers_and_lakes_follow_the_map_side() {
        for (side, river) in [
            (256.0, 10.24),
            (500.0, 20.0),
            (1000.0, 40.0),
            (2000.0, 80.0),
        ] {
            let mut config = WorldGenConfig::default();
            config.bounds.width = side;
            config.bounds.length = side;
            let width = river_visible_width(&config);
            assert!((width - river).abs() < 0.5, "río {width} m (lado {side})");
            let small = lake_radius(&config, config.lakes.base.min_size);
            assert!(small * 2.0 >= width * 4.0, "lago {small} m (lado {side})");
        }
    }

    #[test]
    fn fit_is_idempotent() {
        let mut config = WorldGenConfig::default();
        fit_config_to_world(&mut config);
        let first = config.clone();
        fit_config_to_world(&mut config);
        assert_eq!(config, first);
    }

    #[test]
    fn el_margen_escala_los_rasgos_al_mundo_visible() {
        let mut config = WorldGenConfig::default();
        config.bounds.width = 512.0;
        config.bounds.length = 512.0;
        config.bounds.visible_width = 256.0;
        config.bounds.visible_length = 256.0;
        fit_config_to_world(&mut config);
        // Radio visible 128: el radio máximo de base es el 60 % del lado
        // visible (76,8 m), aunque el área generada tenga radio 256.
        assert!((config.mountains.base.max_size - 76.8).abs() < 0.1);
        assert!((world_radius(&config.bounds) - 128.0).abs() < 0.5);
        assert!((generation_radius(&config.bounds) - 256.0).abs() < 0.5);
    }

    #[test]
    fn la_densidad_compensa_el_area_de_crecimiento() {
        let bounds = crate::config::WorldBounds {
            width: 512.0,
            length: 512.0,
            visible_width: 256.0,
            visible_length: 256.0,
            ..crate::config::WorldBounds::default()
        };
        let density = generation_density(&bounds);
        assert!((density - 4.0).abs() < 0.01, "densidad {density}");
    }

    #[test]
    fn la_rampa_cardinal_es_suave_en_cualquier_tamano() {
        for radius in [32.0, 64.0, 128.0, 256.0, 500.0] {
            let side = radius * 2.0;
            let slope = land_grade_amplitude(radius) / side;
            assert!(
                slope <= 0.07,
                "rampa {:.1} m en {:.1} m (radio {radius})",
                land_grade_amplitude(radius),
                side
            );
        }
    }

    #[test]
    fn el_desnivel_crece_con_el_tamano_del_mundo() {
        let small = land_grade_amplitude(MIN_WORLDGEN_RADIUS);
        let medium = land_grade_amplitude(128.0);
        let big = land_grade_amplitude(MAX_WORLDGEN_RADIUS);
        assert!((small - 4.0).abs() < 0.1, "mínimo {small}");
        assert!(medium > small, "medio {medium} debe superar {small}");
        assert!((big - 64.0).abs() < 0.1, "máximo {big}");

        let mut previous = 0.0;
        for radius in [32.0, 64.0, 128.0, 256.0, 400.0, 500.0, 800.0, 1000.0] {
            let current = land_grade_amplitude(radius);
            assert!(
                current >= previous - 1.0e-3,
                "el desnivel bajó de {previous} a {current} en radio {radius}"
            );
            previous = current;
        }
    }
}
