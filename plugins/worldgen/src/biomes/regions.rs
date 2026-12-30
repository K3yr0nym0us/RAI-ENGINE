//! Regiones del reparto por porcentajes: etiquetas en rejilla sin fragmentos
//! pequeños y pesos difuminados para fundir las fronteras.

use super::Biome;

/// Celdas por eje de la rejilla que cubre el cuadrado del disco.
pub(super) const GRID: usize = 128;
/// Radio (celdas) del difuminado de caja; se aplica [`BLUR_PASSES`] veces.
const BLUR_RADIUS: isize = 2;
const BLUR_PASSES: usize = 2;
/// Un trozo aislado de bioma por debajo de esta fracción del disco se funde
/// con el bioma que lo rodea (salvo que sea la región mayor de su bioma).
const MIN_FRAGMENT: f32 = 0.04;
/// Pasadas de corrección de cuantiles tras fundir fragmentos.
const BALANCE_ITERS: usize = 6;

/// Pesos por bioma (índice canónico) en cada celda de la rejilla.
#[derive(Debug, Clone)]
pub(super) struct RegionGrid {
    weights: Vec<[f32; 4]>,
}

struct Component {
    label: usize,
    cells: Vec<usize>,
}

/// Celdas de la rejilla ordenadas una vez por el campo de regiones, para no
/// repetir filtros y ordenaciones en cada construcción de `RegionGrid`.
pub(super) struct RegionOrder {
    desert: Vec<usize>,
    forest: Vec<usize>,
    inside: Vec<usize>,
}

impl RegionOrder {
    pub(super) fn new(
        values: &[f32],
        inside: &[bool],
        desert_blocked: &[bool],
        forest_blocked: &[bool],
    ) -> Self {
        let sorted = |mask: Option<&[bool]>| {
            let mut cells: Vec<usize> = (0..values.len())
                .filter(|&cell| inside[cell] && mask.is_none_or(|blocked| !blocked[cell]))
                .collect();
            cells.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
            cells
        };
        Self {
            desert: sorted(Some(desert_blocked)),
            forest: sorted(Some(forest_blocked)),
            inside: sorted(None),
        }
    }
}

impl RegionGrid {
    /// `inside`: celda de suelo útil (disco visible sin montañas ni agua);
    /// `bands`: biomas de suelo con su porcentaje; `desert_blocked`: celdas
    /// donde el desierto está prohibido (fuera de la zona baja, agua, pozas y
    /// márgenes). El desierto que no quepa en las libres se encoge y los demás
    /// biomas se reparten el resto en su proporción.
    pub(super) fn build(
        inside: &[bool],
        bands: &[(Biome, f32)],
        desert_blocked: &[bool],
        forest_blocked: &[bool],
        order: &RegionOrder,
    ) -> Option<Self> {
        if bands.is_empty() {
            return None;
        }
        let inside_count = order.inside.len();
        if inside_count == 0 {
            return None;
        }
        let total: f32 = bands.iter().map(|(_, share)| share).sum();
        if total <= 0.0 {
            return None;
        }
        let desert = Biome::Desert.index();
        let forest = Biome::Forest.index();
        let fallback = Biome::Grassland.index();
        let blocked = |mask: &[bool], cell: usize| mask.get(cell).copied().unwrap_or(true);
        let band_at = |biome: Biome| bands.iter().position(|(b, _)| *b == biome);
        let desert_band = band_at(Biome::Desert);
        let forest_band = band_at(Biome::Forest);
        let cap_desert = if desert_band.is_some() {
            order.desert.len() as f32
        } else {
            0.0
        };
        let cap_forest = if forest_band.is_some() {
            order.forest.len() as f32
        } else {
            0.0
        };
        let mut desired: Vec<f32> = bands
            .iter()
            .map(|(_, share)| *share / total * inside_count as f32)
            .collect();
        // Lo que no cabe en la zona de un bioma restringido (desierto o
        // bosque) pasa a los demás biomas de suelo en su proporción.
        for _ in 0..4 {
            let mut excess = 0.0;
            if let Some(index) = desert_band
                && desired[index] > cap_desert
            {
                excess += desired[index] - cap_desert;
                desired[index] = cap_desert;
            }
            if let Some(index) = forest_band
                && desired[index] > cap_forest
            {
                excess += desired[index] - cap_forest;
                desired[index] = cap_forest;
            }
            if excess <= 0.001 {
                break;
            }
            let receivers: Vec<usize> = bands
                .iter()
                .enumerate()
                .filter_map(|(index, (biome, _))| {
                    let room = match *biome {
                        Biome::Desert => cap_desert - desired[index],
                        Biome::Forest => cap_forest - desired[index],
                        _ => f32::INFINITY,
                    };
                    (room > 0.01).then_some(index)
                })
                .collect();
            if receivers.is_empty() {
                break;
            }
            let weight: f32 = receivers.iter().map(|&index| bands[index].1).sum();
            for &index in &receivers {
                desired[index] += if weight > 0.0 {
                    excess * bands[index].1 / weight
                } else {
                    excess / receivers.len() as f32
                };
            }
        }
        let min_cells = (MIN_FRAGMENT * inside_count as f32) as usize;
        let mut quota = desired.clone();
        let mut labels = vec![fallback; inside.len()];
        for _ in 0..BALANCE_ITERS {
            labels.fill(fallback);
            let mut taken = vec![false; inside.len()];
            for (biome, cells) in [
                (Biome::Desert, &order.desert),
                (Biome::Forest, &order.forest),
            ] {
                let Some(index) = band_at(biome) else {
                    continue;
                };
                let take = quota[index].round().max(0.0) as usize;
                if take == 0 {
                    continue;
                }
                let mut left = take;
                for &cell in cells {
                    if left == 0 {
                        break;
                    }
                    if taken[cell] {
                        continue;
                    }
                    labels[cell] = biome.index();
                    taken[cell] = true;
                    left -= 1;
                }
            }
            let rest_bands: Vec<(Biome, f32)> = bands
                .iter()
                .copied()
                .filter(|(biome, _)| !matches!(biome, Biome::Desert | Biome::Forest))
                .collect();
            let mut rest_cells = order.inside.iter().copied().filter(|&cell| !taken[cell]);
            if rest_bands.is_empty() {
                for cell in rest_cells {
                    labels[cell] = fallback;
                }
            } else {
                let sum: f32 = rest_bands.iter().map(|(_, share)| *share).sum();
                let count = order.inside.iter().filter(|&&cell| !taken[cell]).count();
                let mut start = 0usize;
                for (k, (biome, share)) in rest_bands.iter().enumerate() {
                    let end = if k + 1 == rest_bands.len() || sum <= 0.0 {
                        count
                    } else {
                        (start + ((*share / sum * count as f32).round() as usize)).min(count)
                    };
                    for _ in start..end {
                        if let Some(cell) = rest_cells.next() {
                            labels[cell] = biome.index();
                        }
                    }
                    start = end;
                }
                for cell in rest_cells {
                    if let Some((biome, _)) = rest_bands.last() {
                        labels[cell] = biome.index();
                    }
                }
            }
            merge_fragments(&mut labels, inside, min_cells);
            forbid_blocked(&mut labels, desert_blocked, desert, fallback);
            forbid_blocked(&mut labels, forest_blocked, forest, fallback);
            let got = |biome: Biome| {
                labels
                    .iter()
                    .enumerate()
                    .filter(|(cell, label)| inside[*cell] && **label == biome.index())
                    .count() as f32
            };
            let mut changed = false;
            for (biome, cap) in [(Biome::Desert, cap_desert), (Biome::Forest, cap_forest)] {
                if let Some(index) = band_at(biome) {
                    let goal = desired[index].min(cap);
                    let error = goal - got(biome);
                    if error.abs() > 0.5 {
                        changed = true;
                    }
                    quota[index] = (quota[index] + error).clamp(0.0, cap);
                }
            }
            if !changed {
                break;
            }
        }
        fill_outside(&mut labels, inside);
        let mut weights = blurred(&labels);

        // El difuminado puede estrangular cuellos estrechos y dejar trozos
        // sueltos: se reetiqueta por máximo, se limpia otra vez y se difumina.
        for (label, weight) in labels.iter_mut().zip(&weights) {
            *label = argmax(weight);
        }
        forbid_blocked(&mut labels, desert_blocked, desert, fallback);
        forbid_blocked(&mut labels, forest_blocked, forest, fallback);
        merge_fragments(&mut labels, inside, min_cells);
        forbid_blocked(&mut labels, desert_blocked, desert, fallback);
        forbid_blocked(&mut labels, forest_blocked, forest, fallback);
        fill_outside(&mut labels, inside);
        weights = blurred(&labels);
        for (cell, weight) in weights.iter_mut().enumerate() {
            if blocked(desert_blocked, cell) && weight[desert] > 0.0 {
                let other_ok = !blocked(forest_blocked, cell);
                release(weight, desert, forest, other_ok, fallback);
            }
            if blocked(forest_blocked, cell) && weight[forest] > 0.0 {
                let other_ok = !blocked(desert_blocked, cell);
                release(weight, forest, desert, other_ok, fallback);
            }
        }
        Some(Self { weights })
    }

    /// Pesos interpolados en coordenadas de celda continuas (centro de la
    /// celda `i` en `i`).
    pub(super) fn sample(&self, gx: f32, gz: f32) -> [f32; 4] {
        let max = (GRID - 1) as f32;
        let (gx, gz) = (gx.clamp(0.0, max), gz.clamp(0.0, max));
        let (x0, z0) = (gx.floor() as usize, gz.floor() as usize);
        let (x1, z1) = ((x0 + 1).min(GRID - 1), (z0 + 1).min(GRID - 1));
        let (fx, fz) = (gx - x0 as f32, gz - z0 as f32);
        let at = |x: usize, z: usize| self.weights[z * GRID + x];
        let (a, b, c, d) = (at(x0, z0), at(x1, z0), at(x0, z1), at(x1, z1));
        let mut out = [0.0f32; 4];
        for (i, slot) in out.iter_mut().enumerate() {
            let top = a[i] + (b[i] - a[i]) * fx;
            let bottom = c[i] + (d[i] - c[i]) * fx;
            *slot = top + (bottom - top) * fz;
        }
        out
    }
}

/// Mantiene un bioma restringido fuera de las celdas bloqueadas tras fundir
/// fragmentos.
fn forbid_blocked(labels: &mut [usize], blocked: &[bool], biome: usize, fallback: usize) {
    for (label, blocked) in labels.iter_mut().zip(blocked) {
        if *blocked && *label == biome {
            *label = fallback;
        }
    }
}

/// Pasa el peso de un bioma a los otros de suelo (o a la pradera si no hay).
fn release(weights: &mut [f32; 4], from: usize, other: usize, other_ok: bool, fallback: usize) {
    let moved = weights[from];
    if moved <= 0.0 {
        return;
    }
    weights[from] = 0.0;
    let grass = Biome::Grassland.index();
    let other_weight = if other_ok { weights[other] } else { 0.0 };
    let grass_weight = weights[grass];
    let total = other_weight + grass_weight;
    if total > 0.0 {
        weights[grass] += moved * grass_weight / total;
        if other_ok {
            weights[other] += moved * other_weight / total;
        }
    } else {
        weights[fallback] += moved;
    }
}

fn neighbours(i: usize) -> impl Iterator<Item = usize> {
    let (x, z) = (i % GRID, i / GRID);
    [
        (x > 0).then(|| i - 1),
        (x + 1 < GRID).then(|| i + 1),
        (z > 0).then(|| i - GRID),
        (z + 1 < GRID).then(|| i + GRID),
    ]
    .into_iter()
    .flatten()
}

/// Regiones conexas (vecindad 4) de celdas dentro del disco: dos trozos que
/// solo se tocan por fuera del mundo son regiones distintas.
fn components(labels: &[usize], inside: &[bool]) -> Vec<Component> {
    let mut seen: Vec<bool> = inside.iter().map(|inside| !inside).collect();
    let mut stack = Vec::new();
    let mut out = Vec::new();
    for start in 0..labels.len() {
        if seen[start] {
            continue;
        }
        let label = labels[start];
        seen[start] = true;
        stack.push(start);
        let mut cells = Vec::new();
        while let Some(i) = stack.pop() {
            cells.push(i);
            for j in neighbours(i) {
                if !seen[j] && labels[j] == label {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        out.push(Component { label, cells });
    }
    out
}

/// Funde cada trozo menor que `min_cells` con el bioma vecino más frecuente;
/// la región mayor de cada bioma se conserva para que ninguno desaparezca.
fn merge_fragments(labels: &mut [usize], inside: &[bool], min_cells: usize) {
    let all = components(labels, inside);
    let mut largest = [0usize; 4];
    for component in &all {
        largest[component.label] = largest[component.label].max(component.cells.len());
    }
    let mut small: Vec<&Component> = all
        .iter()
        .filter(|c| c.cells.len() < min_cells && c.cells.len() < largest[c.label])
        .collect();
    small.sort_by_key(|c| c.cells.len());
    for component in small {
        let mut counts = [0usize; 4];
        for &i in &component.cells {
            for j in neighbours(i) {
                if inside[j] && labels[j] != component.label {
                    counts[labels[j]] += 1;
                }
            }
        }
        let target = counts
            .iter()
            .enumerate()
            .filter(|(_, count)| **count > 0)
            .max_by_key(|(_, count)| **count)
            .map(|(label, _)| label);
        if let Some(target) = target {
            for &i in &component.cells {
                labels[i] = target;
            }
        }
    }
}

/// Las celdas fuera del disco toman la etiqueta interior más cercana (BFS),
/// para que el difuminado no meta biomas ajenos en el borde del mundo.
fn fill_outside(labels: &mut [usize], inside: &[bool]) {
    let mut done = inside.to_vec();
    let mut queue: std::collections::VecDeque<usize> =
        (0..labels.len()).filter(|i| inside[*i]).collect();
    while let Some(i) = queue.pop_front() {
        for j in neighbours(i) {
            if !done[j] {
                done[j] = true;
                labels[j] = labels[i];
                queue.push_back(j);
            }
        }
    }
}

fn argmax(weights: &[f32; 4]) -> usize {
    weights
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map_or(0, |(i, _)| i)
}

/// Pesos one-hot de `labels` difuminados [`BLUR_PASSES`] veces.
fn blurred(labels: &[usize]) -> Vec<[f32; 4]> {
    let mut weights: Vec<[f32; 4]> = labels
        .iter()
        .map(|label| {
            let mut one_hot = [0.0; 4];
            one_hot[*label] = 1.0;
            one_hot
        })
        .collect();
    for _ in 0..BLUR_PASSES {
        blur(&mut weights);
    }
    weights
}

/// Difuminado de caja separable con bordes replicados.
fn blur(weights: &mut [[f32; 4]]) {
    let norm = 1.0 / (2 * BLUR_RADIUS + 1) as f32;
    let max = GRID as isize - 1;
    for horizontal in [true, false] {
        let source = weights.to_vec();
        for z in 0..GRID {
            for x in 0..GRID {
                let mut acc = [0.0f32; 4];
                for k in -BLUR_RADIUS..=BLUR_RADIUS {
                    let (sx, sz) = if horizontal {
                        ((x as isize + k).clamp(0, max) as usize, z)
                    } else {
                        (x, (z as isize + k).clamp(0, max) as usize)
                    };
                    for (slot, value) in acc.iter_mut().zip(source[sz * GRID + sx]) {
                        *slot += value;
                    }
                }
                weights[z * GRID + x] = acc.map(|value| value * norm);
            }
        }
    }
}
