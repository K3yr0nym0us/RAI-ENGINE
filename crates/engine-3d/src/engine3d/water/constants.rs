/// Wire del elemento del sidebar (comparte snapshot con los emisores).
pub const LIQUID_WIRE: &str = "liquid_cube";
/// Default column side (m).
pub const DEFAULT_CELL_SIZE: f32 = 0.5;
pub(super) const MIN_CELL: f32 = 0.25;
pub(super) const MAX_CELL: f32 = 2.0;

/// Volume of one water cube, in cells³ (1.5 m³ with the default cell).
pub const CUBE_CELLS: f32 = 12.0;
/// Reach that each cube adds on open ground, in cells.
pub const REACH_PER_CUBE: f32 = 6.0;
/// Thinnest sheet (m) water spreads into.
pub(super) const FILM: f32 = 0.004;
/// Film of the first pass that only asks whether the water is contained: a
/// thicker one keeps that question cheap on open ground.
pub(super) const CONTAINED_FILM: f32 = 0.02;
/// Smallest depression (m³) that keeps water after spilling over its rim.
pub(super) const MIN_LAKE: f32 = 0.05;

// Limits. All of them are reported to the user when reached.
pub const MAX_SOURCES: usize = 256;
pub const MAX_CUBES_PER_SOURCE: f32 = 64.0;
pub const MAX_TOTAL_CUBES: f32 = 512.0;
/// Columns of one body of water (64×64 m with the default cell).
pub const MAX_BODY_COLUMNS: usize = 16_384;
/// Columns of all bodies together.
pub const MAX_TOTAL_COLUMNS: usize = 32_768;
/// Bodies recomputed in the same tick; the rest wait their turn.
pub const MAX_AWAKE_BODIES: usize = 4;
/// Floor queries per tick: larger floods continue on the following ones.
pub(super) const FLOOR_QUERIES_PER_TICK: usize = 3_000;

/// Camera distance (m) from which the shoreline is drawn coarser.
pub(super) const FAR_DISTANCE: f32 = 128.0;
pub(super) const FAR_MARGIN: f32 = 8.0;

/// Rate of the geometry checks (s).
pub const TICK_INTERVAL: f32 = 0.2;
/// Duration of the transition to a new shape (s) and its mesh rate.
pub(super) const FLOW_SECONDS: f32 = 1.0;
pub(super) const FLOW_MESH_INTERVAL: f32 = 0.05;

/// Propiedades por defecto del líquido común y corriente (agua).
/// Coincide con el `base_color` del preset `water` de la demo de reflejos.
pub const DEFAULT_LIQUID_COLOR: [f32; 3] = [0.08, 0.28, 0.42];
pub const DEFAULT_VISCOSITY: f32 = 0.15;
pub const DEFAULT_COHESION: f32 = 0.35;

/// Albedo of the surface: the tint of the `water` reflection preset
/// (`water_rgba` in `pbr_presets.rs`) applied to the configurable color.
pub(super) fn liquid_surface_rgb(color: [f32; 3]) -> [f32; 3] {
    [
        color[0].clamp(0.0, 1.0),
        (color[1] + 0.02).clamp(0.0, 1.0),
        (color[2] + 0.05).clamp(0.0, 1.0),
    ]
}

/// Rampa vertical (1×64) de tinte por profundidad: la fila 0 es la orilla
/// somera (borde translucido con espuma, clara y translúcida) y la última la zona honda. El vértice lleva la
/// profundidad en `uv.y`.
pub(super) fn liquid_depth_ramp_rgba(color: [f32; 3]) -> Vec<u8> {
    let base = liquid_surface_rgb(color);
    let shallow = [
        (base[0] * 1.30 + 0.09).clamp(0.0, 1.0),
        (base[1] * 1.30 + 0.11).clamp(0.0, 1.0),
        (base[2] * 1.30 + 0.09).clamp(0.0, 1.0),
    ];
    let deep = [base[0] * 0.52, base[1] * 0.52, base[2] * 0.52];
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let mut rgba = Vec::with_capacity(64 * 4);
    for row in 0..64 {
        let t = row as f32 / 63.0;
        let (from, to, k, alpha) = if t < 0.5 {
            let k = smooth(t * 2.0);
            (shallow, base, k, 150.0 + 55.0 * k)
        } else {
            let k = smooth((t - 0.5) * 2.0);
            (base, deep, k, 205.0 + 50.0 * k)
        };
        // First rows: the rim fades in and carries a thin line of foam.
        let foam = (1.0 - (row as f32 - 4.0).abs() / 5.0).max(0.0) * 0.55;
        let alpha = alpha * (0.35 + 0.65 * (row as f32 / 4.0).min(1.0)) + 60.0 * foam;
        for channel in 0..3 {
            let value = from[channel] + (to[channel] - from[channel]) * k;
            let value = value + (0.95 - value) * foam;
            rgba.push((value * 255.0).round().clamp(0.0, 255.0) as u8);
        }
        rgba.push(alpha.round().clamp(0.0, 255.0) as u8);
    }
    rgba
}
