use std::collections::{HashMap, HashSet};

use super::constants::{
    CURVATURE_MARGIN, MAX_CELLS, SW_GRAVITY, SW_MAX_SPEED, SW_MIN_PUSH, SW_VELOCITY_SHARE,
};
use super::model::{Cell, is_solid};
use super::system::WaterSystem;

impl WaterSystem {
    /// Un tick del autómata. `floors` son las alturas de terreno por columna.
    ///
    /// El agua se CONSERVA: cada fuente suelta un volumen finito (`SOURCE_VOLUME`)
    /// que se reparte entre las celdas que alcanza. La altura de la fuente baja a
    /// medida que el charco crece y al final todas las celdas quedan en la altura
    /// mínima (1 unidad = 1/8 de celda), en vez de haber una fuente infinita con
    /// un cono alto en el centro.
    pub fn step(&mut self, floors: &HashMap<(i32, i32), f32>) {
        let cs = self.cell_size();
        // La viscosidad del líquido se traduce en amortiguamiento de la
        // inercia: 0.15 (agua) ≈ 0.86, 1.0 (jarabe) ≈ 0.35.
        let damping = 0.95 - 0.6 * self.viscosity;
        // Unidades de agua por celda (1..=8). El nivel guardado es unidades - 1.
        let mut units: HashMap<Cell, u32> = self
            .cells
            .iter()
            .map(|(&cell, &level)| (cell, level as u32 + 1))
            .collect();
        // Water now inside a solid (something was placed or raised into it) goes
        // back to the nearest source, which pours it again: volume is kept.
        let buried: Vec<Cell> = units
            .keys()
            .copied()
            .filter(|&cell| is_solid(cell, cs, floors))
            .collect();
        for cell in buried {
            let nearest = self.sources.iter().min_by_key(|source| {
                let dx = (source.cell.0 - cell.0) as i64;
                let dz = (source.cell.2 - cell.2) as i64;
                (dx * dx + dz * dz, source.id)
            });
            if let Some(source) = nearest
                && let Some(amount) = units.remove(&cell)
            {
                *self.reservoir.entry(source.id).or_insert(0) += amount;
            }
        }

        // Estado de partida para la interpolación. En el PRIMER llenado se
        // iguala al resultado: el cubo inicial aparece entero y son las celdas
        // vecinas las que salen de él en los ticks siguientes.
        let before = units.clone();
        let first_fill = before.is_empty();
        let mut injected: HashSet<Cell> = HashSet::new();

        // Fuentes enterradas: se recolocan hacia arriba. Sus celdas se resuelven
        // antes de mutarlas para no solapar préstamos con la rejilla.
        let targets: Vec<(u64, Cell)> = self
            .sources
            .iter()
            .map(|source| {
                let (ix, mut iy, iz) = source.cell;
                let mut guard = 0;
                while is_solid((ix, iy, iz), cs, floors) && guard < 16 {
                    iy += 1;
                    guard += 1;
                }
                (source.id, (ix, iy, iz))
            })
            .collect();

        // Cada fuente vierte lo que le queda de su cubo, hasta llenar su celda.
        for &(id, target) in &targets {
            let remaining = self.reservoir.get(&id).copied().unwrap_or(0);
            let current = units.get(&target).copied().unwrap_or(0);
            let added = remaining.min(8u32.saturating_sub(current));
            if added > 0 {
                units.insert(target, current + added);
                self.reservoir.insert(id, remaining - added);
                // La celda que acaba de recibir el cubo NO reparte en este tick:
                // primero se ve el cubo, después salen los vecinos de él.
                injected.insert(target);
            }
        }
        for source in &mut self.sources {
            if let Some((_, target)) = targets.iter().find(|(id, _)| *id == source.id) {
                source.cell = *target;
            }
        }

        // Caída: se recogen todas las transferencias desde un snapshot y se
        // aplican al final, para que el resultado no dependa del orden en que
        // el HashMap devuelva las celdas (mismo estado → mismo charco).
        let falling_from = units.clone();
        let mut fall_give: HashMap<Cell, u32> = HashMap::new();
        let mut fall_take: HashMap<Cell, u32> = HashMap::new();
        let mut falling_cells: Vec<Cell> = falling_from.keys().copied().collect();
        falling_cells.sort_unstable();
        for cell in falling_cells {
            let amount = falling_from[&cell];
            let given = fall_give.get(&cell).copied().unwrap_or(0);
            let current = amount.saturating_sub(given);
            if current == 0 {
                continue;
            }
            let (ix, iy, iz) = cell;
            let below = (ix, iy - 1, iz);
            if is_solid(below, cs, floors) {
                continue;
            }
            let occupied = falling_from.get(&below).copied().unwrap_or(0);
            let taken = fall_take.get(&below).copied().unwrap_or(0);
            let space = 8u32.saturating_sub(occupied + taken);
            if space == 0 {
                continue;
            }
            let moved = space.min(current);
            fall_give.insert(cell, given + moved);
            fall_take.insert(below, taken + moved);
        }
        let mut flowed = units;
        apply_transfers(&mut flowed, &fall_give, &fall_take);

        // B2 — velocidad horizontal desde el gradiente de altura con inercia y
        // amortiguamiento. No mueve fracciones de unidad: sesga qué cesiones se
        // permiten y se transporta con el agua cuando una cesión se acepta.
        let mut velocity = HashMap::with_capacity(self.velocity.len());
        let mut vel_cells: Vec<Cell> = flowed.keys().copied().collect();
        vel_cells.sort_unstable();
        for cell in vel_cells {
            let (ix, iy, iz) = cell;
            let h_xp = flowed.get(&(ix + 1, iy, iz)).copied().unwrap_or(0) as f32;
            let h_xm = flowed.get(&(ix - 1, iy, iz)).copied().unwrap_or(0) as f32;
            let h_zp = flowed.get(&(ix, iy, iz + 1)).copied().unwrap_or(0) as f32;
            let h_zm = flowed.get(&(ix, iy, iz - 1)).copied().unwrap_or(0) as f32;
            let v = self.velocity.get(&cell).copied().unwrap_or([0.0; 2]);
            let mut next = [
                (v[0] - SW_GRAVITY * (h_xp - h_xm) * 0.5) * damping,
                (v[1] - SW_GRAVITY * (h_zp - h_zm) * 0.5) * damping,
            ];
            let speed = next[0].hypot(next[1]);
            if speed > SW_MAX_SPEED {
                let scale = SW_MAX_SPEED / speed;
                next[0] *= scale;
                next[1] *= scale;
            }
            velocity.insert(cell, next);
        }

        // Reparto lateral: gravedad (diferencia ≥2 unidades) o inercia (el
        // vector de velocidad empuja hacia el vecino aunque ya esté nivelado).
        let spreading_from = flowed.clone();
        let mut proposals: Vec<(Cell, Cell)> = Vec::new();
        let mut spreading_cells: Vec<Cell> = spreading_from.keys().copied().collect();
        spreading_cells.sort_unstable();
        for cell in spreading_cells {
            if injected.contains(&cell) {
                continue;
            }
            let amount = spreading_from[&cell];
            if amount <= 1 {
                continue;
            }
            let (ix, iy, iz) = cell;
            let v = velocity.get(&cell).copied().unwrap_or([0.0; 2]);
            for (dx, dz, neighbor) in [
                (1i32, 0i32, (ix + 1, iy, iz)),
                (-1, 0, (ix - 1, iy, iz)),
                (0, 1, (ix, iy, iz + 1)),
                (0, -1, (ix, iy, iz - 1)),
            ] {
                if is_solid(neighbor, cs, floors) {
                    continue;
                }
                let neighbor_amount = spreading_from.get(&neighbor).copied().unwrap_or(0);
                if amount <= neighbor_amount {
                    continue;
                }
                let push = v[0] * dx as f32 + v[1] * dz as f32;
                if amount < neighbor_amount + 2 && push <= SW_MIN_PUSH {
                    continue;
                }
                proposals.push((cell, neighbor));
            }
        }
        let mut spread = flowed;
        let accepted = commit_flow(&mut spread, proposals);
        // La velocidad viaja con el agua cedida (snapshot → aplicar junto).
        let mut vel_give: HashMap<Cell, [f32; 2]> = HashMap::new();
        let mut vel_take: HashMap<Cell, [f32; 2]> = HashMap::new();
        for (cell, neighbor) in accepted {
            if let Some(&v) = velocity.get(&cell) {
                let share = [v[0] * SW_VELOCITY_SHARE, v[1] * SW_VELOCITY_SHARE];
                vel_give
                    .entry(cell)
                    .and_modify(|sum| {
                        sum[0] += share[0];
                        sum[1] += share[1];
                    })
                    .or_insert(share);
                vel_take
                    .entry(neighbor)
                    .and_modify(|sum| {
                        sum[0] += share[0];
                        sum[1] += share[1];
                    })
                    .or_insert(share);
            }
        }
        for (cell, delta) in vel_give {
            if let Some(v) = velocity.get_mut(&cell) {
                v[0] -= delta[0];
                v[1] -= delta[1];
            }
        }
        for (cell, delta) in vel_take {
            let entry = velocity.entry(cell).or_insert([0.0; 2]);
            entry[0] += delta[0];
            entry[1] += delta[1];
        }

        // B1 — suavizado por curvatura con estencil de 8 vecinos: una celda muy
        // por encima de la media cede una unidad al vecino más seco. Conserva
        // el volumen y borra bultos residuales sin aplanar el charco nivelado.
        let curvature_from = spread.clone();
        let mut curvature_proposals: Vec<(Cell, Cell)> = Vec::new();
        let mut curvature_cells: Vec<Cell> = curvature_from.keys().copied().collect();
        curvature_cells.sort_unstable();
        for cell in curvature_cells {
            if injected.contains(&cell) {
                continue;
            }
            let amount = curvature_from[&cell];
            if amount <= 2 {
                continue;
            }
            let (ix, iy, iz) = cell;
            let mut sum = 0u32;
            let mut count = 0u32;
            let mut driest: Option<(Cell, u32)> = None;
            for dx in -1..=1 {
                for dz in -1..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let neighbor = (ix + dx, iy, iz + dz);
                    if is_solid(neighbor, cs, floors) {
                        continue;
                    }
                    let other = curvature_from.get(&neighbor).copied().unwrap_or(0);
                    sum += other;
                    count += 1;
                    if driest.is_none_or(|(_, best)| other < best) {
                        driest = Some((neighbor, other));
                    }
                }
            }
            if count == 0 {
                continue;
            }
            let average = sum as f32 / count as f32;
            if amount as f32 >= average + CURVATURE_MARGIN
                && let Some((neighbor, other)) = driest
                && amount > other
            {
                curvature_proposals.push((cell, neighbor));
            }
        }
        commit_flow(&mut spread, curvature_proposals);

        velocity.retain(|cell, _| spread.contains_key(cell));
        self.velocity = velocity;

        let next: HashMap<Cell, u8> = spread
            .into_iter()
            .filter(|(_, amount)| *amount > 0)
            .map(|(cell, amount)| (cell, (amount - 1) as u8))
            .collect();
        self.prev_units = if first_fill {
            // El cubo inicial se muestra entero desde el primer frame; la
            // animación empieza en el tick siguiente, cuando sale hacia afuera.
            next.iter()
                .map(|(&cell, &level)| (cell, level as u32 + 1))
                .collect()
        } else {
            before
        };
        self.stats.steps += 1;
        self.stats.cells = next.len();
        if next != self.cells {
            self.cells = next;
            self.refresh_query_cache();
            self.dirty = true;
        }
    }
}

/// Aplica de una vez las unidades cedidas y recibidas calculadas desde un
/// snapshot. Resta primero y suma después: una celda puede dar y recibir en el
/// mismo tick (columnas que caen sobre agua existente).
fn apply_transfers(
    units: &mut HashMap<Cell, u32>,
    give: &HashMap<Cell, u32>,
    take: &HashMap<Cell, u32>,
) {
    for (&cell, &amount) in give {
        let current = units.get(&cell).copied().unwrap_or(0);
        if amount >= current {
            units.remove(&cell);
        } else {
            units.insert(cell, current - amount);
        }
    }
    for (&cell, &amount) in take {
        let current = units.get(&cell).copied().unwrap_or(0);
        units.insert(cell, (current + amount).min(8));
    }
}

/// Aplica una lista de cesiones de una unidad con los límites de capacidad y
/// `MAX_CELLS`. Devuelve las cesiones aceptadas (B2 las usa para transportar
/// velocidad). Todo se decide desde el estado de entrada y se aplica junto.
fn commit_flow(units: &mut HashMap<Cell, u32>, proposals: Vec<(Cell, Cell)>) -> Vec<(Cell, Cell)> {
    let mut give: HashMap<Cell, u32> = HashMap::new();
    let mut take: HashMap<Cell, u32> = HashMap::new();
    let mut accepted = Vec::new();
    let mut new_cells = 0usize;
    let base_len = units.len();
    for (cell, neighbor) in proposals {
        let amount = units.get(&cell).copied().unwrap_or(0);
        let given = give.get(&cell).copied().unwrap_or(0);
        if given >= amount.saturating_sub(1) {
            continue;
        }
        let other = units.get(&neighbor).copied().unwrap_or(0);
        let taken = take.get(&neighbor).copied().unwrap_or(0);
        if other + taken >= 8 {
            continue;
        }
        if other == 0 && !take.contains_key(&neighbor) {
            if base_len + new_cells >= MAX_CELLS {
                continue;
            }
            new_cells += 1;
        }
        give.insert(cell, given + 1);
        take.insert(neighbor, taken + 1);
        accepted.push((cell, neighbor));
    }
    apply_transfers(units, &give, &take);
    accepted
}
