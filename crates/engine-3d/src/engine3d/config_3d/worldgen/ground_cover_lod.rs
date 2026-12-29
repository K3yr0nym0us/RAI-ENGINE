//! LOD por distancia de la cobertura del suelo: los ajustes, la histéresis y el
//! fundido de los modelos. El nivel se decide por celda; las formas se juntan en
//! pocas mallas al alejarse.

use std::time::Instant;

use glam::Vec3;

use crate::engine3d::config_3d::lod_transition::{
    LodChoice, fade_in_code, fade_out_code, fresh_level, step_level,
};
use crate::engine3d::config_3d::model_lod::lod_distance;
use crate::engine3d::mesh::InstanceData;

use super::ground_cover::{CELL_M, KINDS, MESHES, PEBBLE, ROUNDED_SHAPES, TUFT, TUFT_EXTRA};

/// Mallas de lejos, tras las de cerca: cantos, fragmentos, matas bajas y altas
/// de LOD 1 y la única mata de LOD 2.
pub(super) const PEBBLE_FAR_ROUND: usize = MESHES;
pub(super) const PEBBLE_FAR_SHARP: usize = MESHES + 1;
pub(super) const TUFT_MID_SHORT: usize = MESHES + 2;
pub(super) const TUFT_MID_TALL: usize = MESHES + 3;
pub(super) const TUFT_FAR: usize = MESHES + 4;
pub(super) const LOD_MESHES: usize = MESHES + 5;
/// Primera forma de mata alta.
const TALL_TUFTS: usize = 3;
/// Tamaño mínimo de una piedrecita en cada nivel (m).
const PEBBLE_MIN_SIZE: [f32; 3] = [0.0, 0.035, 0.065];

/// Malla con la que se dibuja en `level` lo guardado en `slot`; `None` si a esa
/// distancia no se dibuja.
fn lod_slot(slot: usize, level: usize) -> Option<usize> {
    if level == 0 {
        return Some(slot);
    }
    if let Some(shape) = pebble_shape(slot) {
        let sharp = level == 1 && shape >= ROUNDED_SHAPES;
        return Some(if sharp {
            PEBBLE_FAR_SHARP
        } else {
            PEBBLE_FAR_ROUND
        });
    }
    let tuft = match slot {
        TUFT => Some(0),
        _ if slot >= TUFT_EXTRA => Some(slot - TUFT_EXTRA + 1),
        _ => None,
    };
    match tuft {
        Some(_) if level >= 2 => Some(TUFT_FAR),
        Some(shape) if shape >= TALL_TUFTS => Some(TUFT_MID_TALL),
        Some(_) => Some(TUFT_MID_SHORT),
        // Ramas y raíces.
        None => (level == 1).then_some(slot),
    }
}

fn pebble_shape(slot: usize) -> Option<usize> {
    match slot {
        PEBBLE => Some(0),
        _ if (KINDS..TUFT_EXTRA).contains(&slot) => Some(slot - KINDS + 1),
        _ => None,
    }
}

/// Distancia de la cámara a una celda, como la de los modelos.
pub(super) fn cell_distance(cell: (i32, i32), height: f32, eye: Vec3) -> f32 {
    let center = Vec3::new(
        (cell.0 as f32 + 0.5) * CELL_M,
        height,
        (cell.1 as f32 + 0.5) * CELL_M,
    );
    lod_distance(center, Vec3::new(CELL_M * 0.5, 0.0, CELL_M * 0.5), eye)
}

/// Nivel de una celda.
#[derive(Clone, Copy, Default)]
pub(super) struct CellLod {
    level: u8,
    fade: Option<(u8, Instant)>,
    /// Estaba en pantalla: sus cambios se funden.
    shown: bool,
    fading: Option<(usize, f32)>,
}

impl CellLod {
    /// Avanza el nivel; `true` si cambia lo que hay que dibujar. `thresholds`
    /// vacío (LOD apagado) deja el detalle completo.
    pub(super) fn update(&mut self, distance: f32, thresholds: &[f32], now: Instant) -> bool {
        if !self.shown {
            self.shown = true;
            self.level = fresh_level(distance, thresholds) as u8;
            return true;
        }
        let before = (self.level, self.fading.is_some());
        let LodChoice { fading, .. } =
            step_level(&mut self.level, &mut self.fade, distance, thresholds, now);
        self.fading = fading;
        fading.is_some() || before != (self.level, false)
    }

    /// Añade las piezas de la celda a las mallas de su nivel.
    pub(super) fn append(
        &self,
        instances: &[Vec<InstanceData>; MESHES],
        visible: &mut [Vec<InstanceData>; LOD_MESHES],
        left: &mut usize,
    ) {
        let level = usize::from(self.level);
        match self.fading {
            Some((from, progress)) => {
                append_level(instances, level, fade_in_code(progress), visible, left);
                let code = fade_out_code(progress, false);
                append_level(instances, from, code, visible, left);
            }
            None => append_level(instances, level, 0.0, visible, left),
        }
    }
}

fn append_level(
    instances: &[Vec<InstanceData>; MESHES],
    level: usize,
    code: f32,
    visible: &mut [Vec<InstanceData>; LOD_MESHES],
    left: &mut usize,
) {
    for (slot, list) in instances.iter().enumerate() {
        let Some(target) = lod_slot(slot, level) else {
            continue;
        };
        let smallest = pebble_shape(slot).map_or(0.0, |_| PEBBLE_MIN_SIZE[level.min(2)]);
        for instance in list {
            if *left == 0 {
                return;
            }
            let [x, y, z, _] = instance.model[0];
            if Vec3::new(x, y, z).length() < smallest {
                continue;
            }
            let mut copy = *instance;
            copy.alpha_params[3] = code;
            visible[target].push(copy);
            *left -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use glam::Mat4;

    use super::super::ground_cover::{ROOT, TWIG};
    use super::super::ground_cover_meshes::cover_meshes;
    use super::*;

    /// Una pieza pequeña y otra grande en cada hueco.
    fn cell() -> [Vec<InstanceData>; MESHES] {
        std::array::from_fn(|_| {
            [0.02, 0.1]
                .map(|size| InstanceData::new(Mat4::from_scale(Vec3::splat(size)), 0.0, 1))
                .to_vec()
        })
    }

    fn drawn(lod: &CellLod) -> [Vec<InstanceData>; LOD_MESHES] {
        let mut visible = Default::default();
        lod.append(&cell(), &mut visible, &mut usize::MAX);
        visible
    }

    #[test]
    fn lod_off_keeps_full_detail() {
        let mut lod = CellLod::default();
        lod.update(500.0, &[], Instant::now());
        let visible = drawn(&lod);
        assert!(visible[..MESHES].iter().all(|list| list.len() == 2));
        assert!(visible[MESHES..].iter().all(Vec::is_empty));
    }

    #[test]
    fn far_cells_merge_meshes_and_drop_small_pebbles() {
        let mut lod = CellLod::default();
        lod.update(500.0, &[40.0, 100.0], Instant::now());
        let visible = drawn(&lod);
        assert!(visible[..MESHES].iter().all(Vec::is_empty));
        assert_eq!(visible[TUFT_FAR].len(), 10);
        assert_eq!(visible[PEBBLE_FAR_ROUND].len(), 8);
        assert!(lod_slot(TWIG, 2).is_none() && lod_slot(ROOT, 2).is_none());
    }

    #[test]
    fn a_level_change_draws_both_levels_until_it_has_faded() {
        let start = Instant::now();
        let mut lod = CellLod::default();
        lod.update(10.0, &[40.0, 100.0], start);
        assert!(!lod.update(10.0, &[40.0, 100.0], start));
        assert!(lod.update(60.0, &[40.0, 100.0], start));
        let visible = drawn(&lod);
        assert!(!visible[TUFT].is_empty() && !visible[TUFT_MID_SHORT].is_empty());
        assert!(lod.update(60.0, &[40.0, 100.0], start + Duration::from_secs(1)));
        assert!(drawn(&lod)[TUFT].is_empty());
    }

    #[test]
    fn far_meshes_are_cheaper() {
        let meshes = cover_meshes();
        let triangles = |slot: usize| meshes[slot].1.len() / 3;
        assert_eq!(triangles(PEBBLE_FAR_ROUND), 20);
        assert_eq!(triangles(PEBBLE_FAR_SHARP), 20);
        assert_eq!(triangles(TUFT_MID_SHORT), 15);
        assert_eq!(triangles(TUFT_MID_TALL), 12);
        assert_eq!(triangles(TUFT_FAR), 4);
    }
}
