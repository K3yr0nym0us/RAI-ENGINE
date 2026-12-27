use std::collections::{HashMap, HashSet};

use glam::Vec3;

use crate::engine3d::mesh::Vertex;

use super::constants::{EDGE_LIFT, SOURCE_BLEND, SOURCE_LEVEL};
use super::model::{Cell, cell_bottom};
use super::system::WaterSystem;

impl WaterSystem {
    /// Vértices, índices y AABB de la superficie de agua.
    ///
    /// La malla es un campo de alturas **continuo**: en cada vértice de la
    /// rejilla se promedia el techo de las columnas que lo comparten, así que el
    /// agua se nivela de punta a punta sin escalones entre celdas. El charco se
    /// cierra con una fila extra de celdas secas que bajan en rampa desde la
    /// última altura hasta el suelo, en vez de cortarse en una pared vertical.
    ///
    /// `lod_step` (1, 2 o 4; cualquier otro valor se trata como 1) es el LOD
    /// por distancia: el campo de alturas y la señal radial se construyen en
    /// la rejilla fina igual que siempre y la emisión muestrea bloques de
    /// `lod_step`×`lod_step` celdas cuyas esquinas son vértices de ese mismo
    /// campo, así que paso 1 reproduce la malla sin LOD exactamente y los
    /// pasos mayores solo reducen la densidad de vértices (misma altura en
    /// cada vértice muestreado, sin promediar de más). Como el paso es global
    /// para todo el charco, los bloques comparten aristas enteras y no hay
    /// grietas T-junction. Lo elige `water_lod_step_for_distance` a partir de
    /// la distancia de la cámara; sin histéresis (popping al cruzar umbrales).
    pub fn build_mesh(
        &self,
        floors: &HashMap<(i32, i32), f32>,
        alpha: f32,
        lod_step: i32,
    ) -> (Vec<Vertex>, Vec<u32>, [f32; 3], [f32; 3]) {
        let lod_step = match lod_step {
            2 => 2,
            4 => 4,
            _ => 1,
        };
        let cs = self.cell_size();
        // La malla se reconstruye cada frame durante la animación: reservar de
        // entrada evita varias reasignaciones por frame.
        let cell_hint = self.cells.len().max(self.prev_units.len());
        let mut vertices = Vec::with_capacity(cell_hint * 24);
        // Con paso 1 cada celda se emite subdividida 2×2 (×4 triángulos).
        let index_factor = if lod_step == 1 { 4 } else { 1 };
        let mut indices = Vec::with_capacity(cell_hint * 36 * index_factor);
        let mut weld: HashMap<WeldKey, u32> = HashMap::new();
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];

        // Unidades interpoladas entre el estado anterior y el actual. Una celda
        // nueva nace con 0 unidades y crece hasta la suya en un tick; la que la
        // alimenta baja al mismo tiempo. Así el agua parece salir de la celda
        // anterior en vez de aparecer de la nada.
        let mut animated: HashMap<Cell, f32> = HashMap::new();
        for (&cell, &units) in &self.prev_units {
            animated.insert(cell, units as f32 * (1.0 - alpha));
        }
        for (&cell, &level) in &self.cells {
            let entry = animated.entry(cell).or_insert(0.0);
            *entry += (level as f32 + 1.0) * alpha;
        }
        animated.retain(|_, units| *units > 1.0e-4);

        // Techo y suelo de cada columna XZ: el agua se apila en Y.
        let mut column_top: HashMap<(i32, i32), f32> = HashMap::new();
        let mut column_bottom: HashMap<(i32, i32), f32> = HashMap::new();
        for (&cell, &units) in &animated {
            let bottom = cell_bottom(cell, cs);
            let top = bottom + units / 8.0 * cs;
            let col = (cell.0, cell.2);
            column_top
                .entry(col)
                .and_modify(|v| *v = v.max(top))
                .or_insert(top);
            column_bottom
                .entry(col)
                .and_modify(|v| *v = v.min(bottom))
                .or_insert(bottom);
            let x0 = cell.0 as f32 * cs;
            let z0 = cell.2 as f32 * cs;
            min = [min[0].min(x0), min[1].min(bottom), min[2].min(z0)];
            max = [max[0].max(x0 + cs), max[1].max(top), max[2].max(z0 + cs)];
        }
        if column_top.is_empty() {
            return (
                vec![Vertex {
                    position: [0.0; 3],
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.5, 0.002],
                    tangent: [1.0, 0.0, 0.0, 1.0],
                }],
                vec![0, 0, 0],
                [0.0; 3],
                [0.0; 3],
            );
        }

        // Suelo real (raycast) en cada vértice: el MÁXIMO de las columnas que lo
        // tocan, para que agua y fila final queden por encima del terreno y no
        // se superpongan con él.
        // Techo máximo en el entorno de cada columna, calculado de una pasada
        // (reescanear la rejilla por celda del anillo era O(n²)).
        let mut nearby_top: HashMap<(i32, i32), f32> = HashMap::new();
        for (&(ix, iz), &top) in &column_top {
            for dx in -2..=2 {
                for dz in -2..=2 {
                    nearby_top
                        .entry((ix + dx, iz + dz))
                        .and_modify(|value| *value = (*value).max(top))
                        .or_insert(top);
                }
            }
        }
        // A dry column reaching the water level around it is a wall: it holds
        // the water instead of lifting its surface or receiving the last row.
        let is_wall = |column: (i32, i32)| {
            !column_top.contains_key(&column)
                && floors.get(&column).is_some_and(|&floor| {
                    nearby_top
                        .get(&column)
                        .is_some_and(|&top| floor > top - 1.0e-3)
                })
        };

        let mut floor_at_vertex: HashMap<(i32, i32), f32> = HashMap::new();
        for (&(cx, cz), &floor) in floors {
            if is_wall((cx, cz)) {
                continue;
            }
            for gx in cx..=cx + 1 {
                for gz in cz..=cz + 1 {
                    floor_at_vertex
                        .entry((gx, gz))
                        .and_modify(|v| *v = v.max(floor))
                        .or_insert(floor);
                }
            }
        }

        // Altura en cada VÉRTICE mojado: media de los techos de las columnas que
        // lo comparten. El suelo máximo de esas columnas es el límite inferior
        // para que la rampa no se hunda bajo un desnivel; el suelo del raycast
        // con margen evita que el agua muy fina se corte contra el terreno.
        let mut accum: HashMap<(i32, i32), (f32, u32, f32)> = HashMap::new();
        for (&(ix, iz), &top) in &column_top {
            let bottom = column_bottom[&(ix, iz)];
            for corner in [(ix, iz), (ix + 1, iz), (ix, iz + 1), (ix + 1, iz + 1)] {
                let entry = accum.entry(corner).or_insert((0.0, 0, f32::MIN));
                entry.0 += top;
                entry.1 += 1;
                entry.2 = entry.2.max(bottom);
            }
        }
        let surface: HashMap<(i32, i32), f32> = accum
            .into_iter()
            .map(|(corner, (sum, count, bottom))| {
                let floor = floor_at_vertex.get(&corner).copied().unwrap_or(f32::MIN);
                (
                    corner,
                    (sum / count as f32).max(bottom).max(floor + EDGE_LIFT),
                )
            })
            .collect();

        // Extiende el campo dos celdas hacia afuera (paso 1). Donde no hay agua, la altura
        // es el suelo local de las columnas mojadas cercanas, levantado un margen
        // sobre el terreno: la superficie baja en rampa desde el borde del charco
        // hasta apoyarse justo por encima del suelo. Dos filas dan sitio a las
        // celdas intermedias que redondean el rombo en las diagonales. Con
        // LOD (paso > 1) la extensión es `paso + 1`: una esquina lejana de un
        // bloque grueso que contiene una celda de la fila final (a lo sumo 2
        // celdas del agua) puede caer hasta `paso + 2` vértices más allá del
        // borde mojado y necesita altura/radial reales, no el respaldo 0.
        let ground_extent = (lod_step + 1).max(2);
        let mut ground: HashMap<(i32, i32), f32> = HashMap::new();
        for (&(ix, iz), &bottom) in &column_bottom {
            for gx in (ix - ground_extent)..=(ix + ground_extent + 1) {
                for gz in (iz - ground_extent)..=(iz + ground_extent + 1) {
                    let floor = floor_at_vertex.get(&(gx, gz)).copied().unwrap_or(f32::MIN);
                    // `min_bottom` evita rampas hacia el suelo lejano cuando el
                    // agua cae en el aire; `floor + EDGE_LIFT` evita el parpadeo.
                    let edge = bottom.max(floor + EDGE_LIFT);
                    ground
                        .entry((gx, gz))
                        .and_modify(|v| *v = (*v).min(edge))
                        .or_insert(edge);
                }
            }
        }
        let heightmap: HashMap<(i32, i32), f32> = ground
            .iter()
            .map(|(&corner, &floor)| (corner, surface.get(&corner).copied().unwrap_or(floor)))
            .collect();

        // El autómata reparte por distancia MANHATTAN (4 vecinos), lo que dibuja
        // un rombo. Para la malla usamos una distancia EUCLIDEA a las fuentes:
        // el radio sale del nivel más bajo alcanzado (7 - level pasos). El corte
        // de esta señal por cero da un contorno circular, no un rombo.
        // Se restan DOS celdas al alcance: el agua sigue propagándose igual,
        // pero el círculo dibujado crece una celda menos que antes (mismo
        // comportamiento, menos distancia máxima por cubo).
        let steps = self
            .cells
            .values()
            .fold(0u8, |max, &level| {
                max.max(SOURCE_LEVEL.saturating_sub(level))
            })
            .max(1);
        let radius = steps.saturating_sub(2).max(1) as f32;
        let sources_xy: Vec<(f32, f32)> = self
            .sources
            .iter()
            .map(|source| {
                (
                    (source.cell.0 as f32 + 0.5) * cs,
                    (source.cell.2 as f32 + 0.5) * cs,
                )
            })
            .collect();
        let mut radial: HashMap<(i32, i32), f32> = heightmap
            .keys()
            .map(|&(gx, gz)| {
                let x = gx as f32 * cs;
                let z = gz as f32 * cs;
                let distance = sources_xy
                    .iter()
                    .map(|&(sx, sz)| ((x - sx) * (x - sx) + (z - sz) * (z - sz)).sqrt() / cs)
                    .fold(f32::MAX, |nearest, d| smooth_min(nearest, d, SOURCE_BLEND));
                ((gx, gz), radius - distance)
            })
            .collect();
        // Water held on every side fills its basin: no round cut-out.
        for (ix, iz) in contained_columns(&column_top, floors) {
            for corner in [(ix, iz), (ix + 1, iz), (ix, iz + 1), (ix + 1, iz + 1)] {
                if let Some(value) = radial.get_mut(&corner) {
                    *value = value.max(1.0);
                }
            }
        }

        let height = |gx: i32, gz: i32| -> f32 { heightmap.get(&(gx, gz)).copied().unwrap_or(0.0) };
        // Normal suave a partir del gradiente del campo de alturas, compartida
        // por la tapa y la fila final para que no haya costura de iluminación.
        let normal_at = |gx: i32, gz: i32| -> [f32; 3] {
            let here = height(gx, gz);
            let left = heightmap.get(&(gx - 1, gz)).copied().unwrap_or(here);
            let right = heightmap.get(&(gx + 1, gz)).copied().unwrap_or(here);
            let back = heightmap.get(&(gx, gz - 1)).copied().unwrap_or(here);
            let front = heightmap.get(&(gx, gz + 1)).copied().unwrap_or(here);
            let span_x =
                if heightmap.contains_key(&(gx - 1, gz)) && heightmap.contains_key(&(gx + 1, gz)) {
                    2.0 * cs
                } else {
                    cs
                };
            let span_z =
                if heightmap.contains_key(&(gx, gz - 1)) && heightmap.contains_key(&(gx, gz + 1)) {
                    2.0 * cs
                } else {
                    cs
                };
            let n = Vec3::new(-(right - left) / span_x, 1.0, -(front - back) / span_z).normalize();
            [n.x, n.y, n.z]
        };

        // Esquinas de una celda (o de un bloque LOD, si `lod_step` > 1) en orden
        // 0,1,2,3 alrededor del cuadrado. `radial` es la señal del contorno
        // circular: positiva dentro del círculo, negativa fuera. El recorte
        // interpola dónde cruza cero en cada arista.
        let cell_corners = |ix: i32, iz: i32| -> [SurfaceCorner; 4] {
            let offsets = [(0, 0), (0, lod_step), (lod_step, lod_step), (lod_step, 0)];
            std::array::from_fn(|i| {
                let gx = ix + offsets[i].0;
                let gz = iz + offsets[i].1;
                let field = radial.get(&(gx, gz)).copied().unwrap_or(-1.0);
                SurfaceCorner {
                    x: gx as f32 * cs,
                    z: gz as f32 * cs,
                    height: height(gx, gz),
                    ground: ground.get(&(gx, gz)).copied().unwrap_or(0.0),
                    normal: normal_at(gx, gz),
                    radial: field,
                    inside: field > 0.0,
                    depth_t: surface_depth_t(
                        height(gx, gz),
                        ground.get(&(gx, gz)).copied().unwrap_or(0.0),
                        cs,
                    ),
                }
            })
        };

        // Muestreo continuo a media celda para el paso 1: altura, suelo y
        // radial bilineales sobre los campos enteros ya construidos, y normal
        // por diferencias finitas del campo bilineal (± media celda). Las
        // esquinas de la rejilla fina se cachean: cada punto lo comparten
        // hasta 4 subceldas. El solver no se entera: solo cambia cómo se
        // dibuja el mismo campo de alturas (sin diagonales de quad ni
        // terrazas entre niveles).
        let mut half_corner_cache: HashMap<(i32, i32), SurfaceCorner> = HashMap::new();
        let mut corner_half = |hx: i32, hz: i32| -> SurfaceCorner {
            if let Some(cached) = half_corner_cache.get(&(hx, hz)) {
                return *cached;
            }
            let fx = hx as f32 * 0.5;
            let fz = hz as f32 * 0.5;
            let corner_height = bilinear_sample(&heightmap, fx, fz);
            let corner_ground = bilinear_sample(&ground, fx, fz);
            let field = bilinear_sample(&radial, fx, fz);
            let right = bilinear_sample(&heightmap, fx + 0.5, fz);
            let left = bilinear_sample(&heightmap, fx - 0.5, fz);
            let front = bilinear_sample(&heightmap, fx, fz + 0.5);
            let back = bilinear_sample(&heightmap, fx, fz - 0.5);
            let n = Vec3::new(-(right - left) / cs, 1.0, -(front - back) / cs).normalize();
            let corner = SurfaceCorner {
                x: fx * cs,
                z: fz * cs,
                height: corner_height,
                ground: corner_ground,
                normal: n.to_array(),
                radial: field,
                inside: field > 0.0,
                depth_t: surface_depth_t(corner_height, corner_ground, cs),
            };
            half_corner_cache.insert((hx, hz), corner);
            corner
        };

        // Tapa del charco: una sola por columna (la de arriba), con la altura
        // interpolada del tick. Con LOD se agrupa por bloque grueso (origen
        // alineado al múltiplo del paso): un bloque con cualquier celda de
        // tapa se emite una sola vez, con las esquinas del campo muestreado.
        let mut top_blocks: HashSet<(i32, i32)> = HashSet::new();
        for (&cell, &units) in &animated {
            let (ix, _, iz) = cell;
            let bottom = cell_bottom(cell, cs);
            let top = bottom + units / 8.0 * cs;
            if (top - column_top[&(ix, iz)]).abs() <= 1.0e-4 {
                top_blocks.insert((
                    ix.div_euclid(lod_step) * lod_step,
                    iz.div_euclid(lod_step) * lod_step,
                ));
            }
        }
        for &(ix, iz) in &top_blocks {
            if lod_step == 1 {
                // Paso 1 a media celda: 2×2 subceldas con el campo muestreado
                // continuo y esquinas compartidas (cache + soldadura).
                for sz in 0..2 {
                    for sx in 0..2 {
                        let corners = [
                            corner_half(2 * ix + sx, 2 * iz + sz),
                            corner_half(2 * ix + sx, 2 * iz + sz + 1),
                            corner_half(2 * ix + sx + 1, 2 * iz + sz + 1),
                            corner_half(2 * ix + sx + 1, 2 * iz + sz),
                        ];
                        emit_surface_cell(&mut vertices, &mut indices, &mut weld, corners);
                    }
                }
                continue;
            }
            let mut corners = cell_corners(ix, iz);
            if lod_step > 1 {
                // Un bloque grueso puede quedar con las cuatro esquinas fuera
                // del círculo aunque contenga celdas mojadas (charco pequeño
                // visto de lejos): sin esto, la superficie desaparecería al
                // cruzar el umbral de paso. Se emite el bloque entero. En
                // paso 1 no aplica: allí el recorte fino ya recorta los
                // extremos del rombo Manhattan fuera del círculo.
                if corners.iter().all(|corner| !corner.inside) {
                    for corner in &mut corners {
                        corner.inside = true;
                    }
                }
                for corner in &corners {
                    grow_bounds(&mut min, &mut max, [corner.x, corner.height, corner.z]);
                }
            }
            emit_surface_cell(&mut vertices, &mut indices, &mut weld, corners);
        }

        // Filas finales: celdas secas hasta dos celdas del agua. Se recortan con
        // marching squares contra el círculo: las aristas se cortan donde la
        // señal radial cruza cero, dando una orilla redonda en vez de un rombo.
        let mut skirt: HashSet<(i32, i32)> = HashSet::new();
        for &(ix, iz) in column_top.keys() {
            for dx in -2..=2 {
                for dz in -2..=2 {
                    let col = (ix + dx, iz + dz);
                    if !column_top.contains_key(&col) {
                        skirt.insert(col);
                    }
                }
            }
        }
        // La fila final se agrupa por bloque LOD igual que la tapa: un bloque
        // se emite si alguna de sus celdas secas supera el filtro del pilar.
        let mut skirt_blocks: HashSet<(i32, i32)> = HashSet::new();
        for (ix, iz) in skirt {
            // Solo se omiten las paredes: compararlo con el fondo dejaba huecos
            // en el anillo exterior por pequeñas variaciones del raycast.
            if is_wall((ix, iz)) {
                continue;
            }
            skirt_blocks.insert((
                ix.div_euclid(lod_step) * lod_step,
                iz.div_euclid(lod_step) * lod_step,
            ));
        }
        // Un bloque grueso con celdas mojadas ya se emitió como tapa; emitirlo
        // otra vez como fila final duplicaría la geometría en el mismo sitio.
        skirt_blocks.retain(|block| !top_blocks.contains(block));
        for (ix, iz) in skirt_blocks {
            if lod_step == 1 {
                for sz in 0..2 {
                    for sx in 0..2 {
                        let corners = [
                            corner_half(2 * ix + sx, 2 * iz + sz),
                            corner_half(2 * ix + sx, 2 * iz + sz + 1),
                            corner_half(2 * ix + sx + 1, 2 * iz + sz + 1),
                            corner_half(2 * ix + sx + 1, 2 * iz + sz),
                        ];
                        for corner in &corners {
                            grow_bounds(&mut min, &mut max, [corner.x, corner.height, corner.z]);
                        }
                        emit_surface_cell(&mut vertices, &mut indices, &mut weld, corners);
                    }
                }
                continue;
            }
            let corners = cell_corners(ix, iz);
            for corner in &corners {
                grow_bounds(&mut min, &mut max, [corner.x, corner.height, corner.z]);
            }
            emit_surface_cell(&mut vertices, &mut indices, &mut weld, corners);
        }
        (vertices, indices, min, max)
    }
}

/// Columns of the water bodies whose every dry neighbor is a wall or ground
/// at least as high as the water.
fn contained_columns(
    column_top: &HashMap<(i32, i32), f32>,
    floors: &HashMap<(i32, i32), f32>,
) -> Vec<(i32, i32)> {
    let mut seen: HashSet<(i32, i32)> = HashSet::new();
    let mut contained = Vec::new();
    for &start in column_top.keys() {
        if !seen.insert(start) {
            continue;
        }
        let mut body = vec![start];
        let mut closed = true;
        let mut next = 0;
        while let Some(&(ix, iz)) = body.get(next) {
            next += 1;
            let top = column_top[&(ix, iz)];
            for column in [(ix + 1, iz), (ix - 1, iz), (ix, iz + 1), (ix, iz - 1)] {
                if column_top.contains_key(&column) {
                    if seen.insert(column) {
                        body.push(column);
                    }
                } else if floors
                    .get(&column)
                    .is_none_or(|&floor| floor < top - 1.0e-3)
                {
                    closed = false;
                }
            }
        }
        if closed {
            contained.append(&mut body);
        }
    }
    contained
}

fn grow_bounds(min: &mut [f32; 3], max: &mut [f32; 3], point: [f32; 3]) {
    for axis in 0..3 {
        min[axis] = min[axis].min(point[axis]);
        max[axis] = max[axis].max(point[axis]);
    }
}

/// Esquina de una celda del campo de alturas. `radial` es la señal euclídea del
/// contorno (positiva dentro del círculo); `inside` es su signo. `ground` es la
/// altura de suelo con margen, usada para apoyar el borde de la rampa.
#[derive(Clone, Copy)]
struct SurfaceCorner {
    x: f32,
    z: f32,
    height: f32,
    ground: f32,
    normal: [f32; 3],
    radial: f32,
    inside: bool,
    /// Profundidad normalizada (0 en la orilla, 1 en zona honda); viaja en
    /// `uv.y` hacia la rampa de tinte. Se acota a [0.002, 0.998] para que el
    /// muestreo nunca cruce el borde de la textura (v=1 envolvería a v=0 si
    /// el sampler repite).
    depth_t: f32,
}

/// Profundidad de la lámina en un punto: altura sobre el suelo local,
/// normalizada con un `smoothstep` que satura a 0.35 celdas (2.8 unidades).
fn surface_depth_t(height: f32, ground: f32, cs: f32) -> f32 {
    let t = ((height - ground).max(0.0) / (0.35 * cs)).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)).clamp(0.002, 0.998)
}

/// Muestreo bilineal de un campo de rejilla en coordenadas de celda (enteras
/// en los nodos). Las esquinas ausentes se ignoran y el resto se renormaliza:
/// cerca del borde del campo extendido el valor degrada a la muestra válida
/// más cercana en vez de inventar un 0.
fn bilinear_sample(map: &HashMap<(i32, i32), f32>, fx: f32, fz: f32) -> f32 {
    let x0 = fx.floor() as i32;
    let z0 = fz.floor() as i32;
    let tx = fx - x0 as f32;
    let tz = fz - z0 as f32;
    let mut sum = 0.0f32;
    let mut weight_sum = 0.0f32;
    for (gx, gz, weight) in [
        (x0, z0, (1.0 - tx) * (1.0 - tz)),
        (x0 + 1, z0, tx * (1.0 - tz)),
        (x0, z0 + 1, (1.0 - tx) * tz),
        (x0 + 1, z0 + 1, tx * tz),
    ] {
        if let Some(&value) = map.get(&(gx, gz)) {
            sum += value * weight;
            weight_sum += weight;
        }
    }
    if weight_sum < 1.0e-6 {
        map.get(&(fx.round() as i32, fz.round() as i32))
            .copied()
            .unwrap_or(0.0)
    } else {
        sum / weight_sum
    }
}

fn blend_normals(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    Vec3::lerp(Vec3::from(a), Vec3::from(b), t)
        .normalize()
        .to_array()
}

/// Mínimo suave (unión redondeada) con radio `k`, en unidades de celda. Donde
/// dos campos de distancia se parecen, devuelve un valor menor que el mínimo,
/// lo que empuja el contorno hacia afuera y funde los charcos sin el pico
/// cóncavo que deja `min`.
fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b * (1.0 - h) + a * h - k * h * (1.0 - h)
}

/// Clave de soldadura de vértices: posición (y `uv.y` de profundidad)
/// cuantizadas a 1/1024. Dos celdas que comparten esquina o arista calculan
/// el mismo punto, así que la malla no duplica vértices por celda; la primera
/// emisión gana y las demás reutilizan su índice.
type WeldKey = (i64, i64, i64, i64);

fn weld_key(position: [f32; 3], uv: [f32; 2]) -> WeldKey {
    (
        (position[0] * 1024.0).round() as i64,
        (position[1] * 1024.0).round() as i64,
        (position[2] * 1024.0).round() as i64,
        (uv[1] * 1024.0).round() as i64,
    )
}

/// Emite un polígono (posición + normal + uv por vértice) como abanico de
/// triángulos, soldando cada vértice contra los ya emitidos.
fn emit_poly(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    weld: &mut HashMap<WeldKey, u32>,
    poly: &[([f32; 3], [f32; 3], [f32; 2])],
) {
    if poly.len() < 3 {
        return;
    }
    let mut ids: Vec<u32> = Vec::with_capacity(poly.len());
    for (position, normal, uv) in poly {
        let key = weld_key(*position, *uv);
        let id = *weld.entry(key).or_insert_with(|| {
            let id = vertices.len() as u32;
            vertices.push(Vertex {
                position: *position,
                normal: *normal,
                uv: *uv,
                tangent: [1.0, 0.0, 0.0, 1.0],
            });
            id
        });
        ids.push(id);
    }
    for i in 1..ids.len() - 1 {
        indices.extend_from_slice(&[ids[0], ids[i], ids[i + 1]]);
    }
}

/// Recorte `marching squares` de una celda contra el contorno circular.
///
/// Cada arista se corta donde la señal radial cruza cero (interpolando entre
/// sus dos extremos), no a mitad de celda: el contorno sigue una circunferencia
/// en vez del rombo que produce la propagación Manhattan del autómata. Los
/// vértices compartidos cortan igual en ambas celdas, así que no hay huecos.
/// La altura del punto de corte es la del SUELO, para que la orilla apoye en el
/// terreno y no flote a media altura de la rampa.
fn emit_surface_cell(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    weld: &mut HashMap<WeldKey, u32>,
    corners: [SurfaceCorner; 4],
) {
    let mask = corners
        .iter()
        .enumerate()
        .fold(0u8, |acc, (i, c)| acc | ((c.inside as u8) << i));
    if mask == 0 {
        return;
    }

    // `uv.x` fijo en el centro de la rampa; `uv.y` lleva la profundidad. El
    // punto de corte apoya en el suelo, así que su profundidad es la mínima:
    // la orilla sale translúcida y se funde con el terreno.
    let corner_point = |i: usize| -> ([f32; 3], [f32; 3], [f32; 2]) {
        let c = corners[i];
        ([c.x, c.height, c.z], c.normal, [0.5, c.depth_t])
    };
    let edge_point = |i: usize| -> ([f32; 3], [f32; 3], [f32; 2]) {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        let denominator = a.radial - b.radial;
        let t = if denominator.abs() < 1.0e-6 {
            0.5
        } else {
            (a.radial / denominator).clamp(0.0, 1.0)
        };
        (
            [
                a.x + (b.x - a.x) * t,
                a.ground + (b.ground - a.ground) * t,
                a.z + (b.z - a.z) * t,
            ],
            blend_normals(a.normal, b.normal, t),
            [0.5, 0.002],
        )
    };

    // Casos silla (dos esquinas diagonales mojadas): dos triángulos separados
    // en vez de un hexágono que se cortaría a sí mismo.
    if mask == 0b0101 {
        emit_poly(
            vertices,
            indices,
            weld,
            &[corner_point(0), edge_point(0), edge_point(3)],
        );
        emit_poly(
            vertices,
            indices,
            weld,
            &[edge_point(1), corner_point(2), edge_point(2)],
        );
        return;
    }
    if mask == 0b1010 {
        emit_poly(
            vertices,
            indices,
            weld,
            &[edge_point(0), corner_point(1), edge_point(1)],
        );
        emit_poly(
            vertices,
            indices,
            weld,
            &[edge_point(2), corner_point(3), edge_point(3)],
        );
        return;
    }

    // Recorrido 0→1→2→3: añade cada esquina dentro del círculo y el punto de
    // cruce por cero de las aristas que cambian de estado. Mantiene el devanado.
    let mut poly = Vec::with_capacity(6);
    for i in 0..4 {
        let j = (i + 1) % 4;
        if corners[i].inside {
            poly.push(corner_point(i));
        }
        if corners[i].inside != corners[j].inside {
            poly.push(edge_point(i));
        }
    }
    emit_poly(vertices, indices, weld, &poly);
}
