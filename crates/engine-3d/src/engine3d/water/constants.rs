/// Wire del elemento del sidebar (comparte snapshot con los emisores).
pub const LIQUID_WIRE: &str = "liquid_cube";
/// Tamaño de celda por defecto (m).
pub const DEFAULT_CELL_SIZE: f32 = 0.5;
/// Convierte un color RGB lineal del líquido a bytes para la textura; `boost`
/// aclara los canales (lo usa la prueba de saturación).
pub(super) fn liquid_rgba(color: [f32; 3], boost: u8) -> [u8; 4] {
    let channel = |value: f32| (value * 255.0 + boost as f32).round().clamp(0.0, 255.0) as u8;
    [channel(color[0]), channel(color[1]), channel(color[2]), 255]
}

/// Albedo de la superficie: mismo tinte que el preset `water` de la demo de
/// reflejos (`water_rgba` en `pbr_presets.rs`), aplicado al color configurable.
pub(super) fn liquid_surface_rgba(color: [f32; 3]) -> [u8; 4] {
    liquid_rgba([color[0], color[1] + 0.02, color[2] + 0.05], 0)
}

/// Rampa vertical (1×64) de tinte por profundidad para la superficie: la fila
/// 0 (v≈0) es la orilla somera (clara y translúcida) y la última la zona honda
/// (satelizada y opaca); el centro conserva el tinte plano de siempre. El
/// vértice lleva la profundidad en `uv.y`, así que el agua se tiñe sin tocar
/// el shader ni crear otra textura por frame.
pub(super) fn liquid_depth_ramp_rgba(color: [f32; 3]) -> Vec<u8> {
    let surface = liquid_surface_rgba(color);
    let base = [
        surface[0] as f32 / 255.0,
        surface[1] as f32 / 255.0,
        surface[2] as f32 / 255.0,
    ];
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
        let (rgb, alpha) = if t < 0.5 {
            let k = smooth(t * 2.0);
            (
                [
                    shallow[0] + (base[0] - shallow[0]) * k,
                    shallow[1] + (base[1] - shallow[1]) * k,
                    shallow[2] + (base[2] - shallow[2]) * k,
                ],
                150.0 + (205.0 - 150.0) * k,
            )
        } else {
            let k = smooth((t - 0.5) * 2.0);
            (
                [
                    base[0] + (deep[0] - base[0]) * k,
                    base[1] + (deep[1] - base[1]) * k,
                    base[2] + (deep[2] - base[2]) * k,
                ],
                205.0 + (255.0 - 205.0) * k,
            )
        };
        for channel in rgb {
            rgba.push((channel * 255.0).round().clamp(0.0, 255.0) as u8);
        }
        rgba.push(alpha.round().clamp(0.0, 255.0) as u8);
    }
    rgba
}

/// Propiedades por defecto del líquido común y corriente (agua).
/// Coincide con el `base_color` del preset `water` de la demo de reflejos.
pub const DEFAULT_LIQUID_COLOR: [f32; 3] = [0.08, 0.28, 0.42];
pub const DEFAULT_VISCOSITY: f32 = 0.15;
pub const DEFAULT_COHESION: f32 = 0.35;
/// Nivel máximo de una celda: 7 = altura `cs` (un cubo lleno). El agua se mide
/// en unidades de 1/8 de celda, así que una celda llena tiene 8 unidades.
pub(super) const SOURCE_LEVEL: u8 = 7;
/// Volumen total que suelta una fuente, en unidades de 1/8 de celda (8 = un
/// cubo). Se reparte entre las celdas que alcanza: la altura inicial baja a
/// medida que crece el charco, hasta quedar en la mínima (1 unidad) en todas.
/// Ajusta este valor para charcos más grandes o más pequeños.
pub(super) const SOURCE_VOLUME: u32 = 96;
/// Tick del autómata (5 Hz).
pub const TICK_INTERVAL: f32 = 0.2;
pub(super) const MIN_CELL: f32 = 0.1;
pub(super) const MAX_CELL: f32 = 4.0;
/// Tope de seguridad: un charco en una llanura infinita no puede crecer sin fin.
pub(super) const MAX_CELLS: usize = 24_000;
/// Origen del raycast que busca el suelo de cada columna.
pub(super) const RAY_TOP: f32 = 1000.0;
pub(super) const RAY_MAX: f32 = 2000.0;
/// Margen con el que la fila final se apoya sobre el terreno. Si coincide con
/// la altura del suelo, la malla y el terreno hacen z-fighting y parpadean al
/// mover la cámara.
pub(super) const EDGE_LIFT: f32 = 0.02;
/// Radio (en celdas) del redondeo de la unión entre fuentes cercanas. Con una
/// unión dura los dos círculos se cortan en un pico cóncavo; `smooth_min` lo
/// rellena hacia afuera, como si la atracción superficial fusionara los charcos.
pub(super) const SOURCE_BLEND: f32 = 2.5;
/// B1 — margen sobre la media de los 8 vecinos para aplicar suavizado de
/// curvatura. Solo corrige bultos reales; no aplana un charco ya nivelado.
pub(super) const CURVATURE_MARGIN: f32 = 1.5;
/// B2 — parámetros del flujo con inercia (shallow-water simplificado). La
/// velocidad no mueve fracciones de unidad (eso rompería la conservación
/// entera): sesga qué cesiones se permiten y se transporta con el agua.
pub(super) const SW_GRAVITY: f32 = 0.16;
pub(super) const SW_MAX_SPEED: f32 = 1.4;
pub(super) const SW_MIN_PUSH: f32 = 0.12;
pub(super) const SW_VELOCITY_SHARE: f32 = 0.35;

/// Distancia (m, cámara→centro del agua) desde la que la superficie se
/// muestrea con paso 2. Alineada con el LOD 1 del terreno del worldgen
/// (`terrain_lod_for_distance`: 128 m con voxel de 1 m).
pub const WATER_LOD_STEP2_MIN_DISTANCE_M: f32 = 128.0;
/// Distancia (m) desde la que la superficie se muestrea con paso 4. Alineada
/// con el LOD 2 del terreno (256 m con voxel de 1 m).
pub const WATER_LOD_STEP4_MIN_DISTANCE_M: f32 = 256.0;

/// Paso de muestreo global de la superficie según la distancia a la cámara:
/// 1 por debajo de 128 m, 2 por debajo de 256 m y 4 en el resto. Con el
/// tamaño de celda por defecto (`DEFAULT_CELL_SIZE` = 0,5 m) el espaciado
/// entre vértices pasa de 0,5 m a 1 m y a 2 m, como el voxel 1 m → 2 m → 4 m
/// del terreno. El paso es global para todo el charco (una sola rejilla
/// gruesa regular), así que no aparecen grietas T-junction entre zonas. Sin
/// histéresis en esta versión: al cruzar un umbral la malla cambia de golpe
/// (popping visible en la orilla). Una distancia no finita degenerada (NaN)
/// se trata como cerca (paso 1), que es el muestreo exacto sin LOD.
pub fn water_lod_step_for_distance(distance_m: f32) -> i32 {
    if distance_m.is_nan() || distance_m < WATER_LOD_STEP2_MIN_DISTANCE_M {
        1
    } else if distance_m < WATER_LOD_STEP4_MIN_DISTANCE_M {
        2
    } else {
        4
    }
}
