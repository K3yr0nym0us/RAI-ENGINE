//! Distance LOD settings (`set_model_lod`) and the level every renderable
//! element uses: 0 full mesh, 1-2 simplified (see `mesh_lod`), 3 billboard
//! (vegetation models only, see `mesh_impostor`).

use crate::engine3d::config_3d::lod_policy;
use crate::engine3d::ecs::{EntityId, StaticModelParts};

/// LOD enabled by default.
pub const DEFAULT_MODEL_LOD_ENABLED: bool = true;

/// Distancia (m) desde la que se usa LOD1 por defecto.
pub const DEFAULT_MODEL_LOD1_DISTANCE_M: f32 = 40.0;

/// Distancia (m) desde la que se usa LOD2 por defecto.
pub const DEFAULT_MODEL_LOD2_DISTANCE_M: f32 = 100.0;

/// Límites de las distancias configurables.
pub const MODEL_LOD_DISTANCE_MIN_M: f32 = 5.0;
pub const MODEL_LOD_DISTANCE_MAX_M: f32 = 1000.0;

/// Nivel de LOD (0 = malla original, 1..=2 = variantes simplificadas) para una
/// distancia a la cámara. `lod1_m <= lod2_m` (el setter lo garantiza).
pub fn select_lod_level(distance_m: f32, lod1_m: f32, lod2_m: f32) -> usize {
    if distance_m < lod1_m {
        0
    } else if distance_m < lod2_m {
        1
    } else {
        2
    }
}

/// Distance from the camera to the surface of the bounds.
pub fn lod_distance(center: glam::Vec3, half: glam::Vec3, eye: glam::Vec3) -> f32 {
    (center.distance(eye) - half.abs().max_element()).max(0.0)
}

/// Level of the billboard.
pub const BILLBOARD_LEVEL: usize = 3;

/// Vegetation turns into a billboard at 1.5 times the LOD 2 distance.
pub fn billboard_distance(lod2_m: f32) -> f32 {
    lod2_m * 1.5
}

impl super::super::engine::State {
    /// Registers the simplified meshes (and billboard) of a LOD0 model mesh.
    pub fn register_mesh_lod_variants(&mut self, mesh_idx: usize, variants: [Option<usize>; 3]) {
        if variants.iter().all(Option::is_none) {
            return;
        }
        self.mesh_lod_variants.insert(mesh_idx, variants);
    }

    /// `mesh_idx` of a level (1..=3), or of the nearest finer one it has.
    pub fn lod_mesh_idx_for(&self, mesh_idx: usize, level: usize) -> Option<usize> {
        lod_policy::variant_for(self.mesh_lod_variants.get(&mesh_idx)?, level)
    }

    /// Start distances of the large models in this viewport; `lod_policy`
    /// shortens them per model.
    pub(crate) fn model_lod_thresholds(&self) -> ([f32; 3], usize) {
        let (thresholds, levels) = self.lod_thresholds();
        let view = lod_policy::view_scale(self.size.height, self.camera.fov_y);
        (thresholds.map(|distance| distance * view), levels)
    }

    /// `lod_policy` bucket of a static entity of world half extents `half`.
    pub(crate) fn model_lod_bucket(&self, id: EntityId, mesh_idx: usize, half: glam::Vec3) -> i8 {
        let triangles = |idx: usize| {
            self.meshes
                .get(idx)
                .map_or(0, |mesh| mesh.index_count as usize / 3)
        };
        let triangles = match self.world.get::<StaticModelParts>(id) {
            Some(model) if model.parts.len() > 1 => model
                .parts
                .iter()
                .map(|part| triangles(part.mesh_idx))
                .sum(),
            _ => triangles(mesh_idx),
        };
        let radius = half.abs().max_element();
        lod_policy::bucket(radius, triangles, lod_policy::STATIC_MIN_SCALE)
    }

    /// Start distances of levels 1, 2 and billboard; empty with the LOD off.
    pub fn lod_thresholds(&self) -> ([f32; 3], usize) {
        let lod2 = self.model_lod2_distance_m;
        let thresholds = [self.model_lod1_distance_m, lod2, billboard_distance(lod2)];
        (thresholds, if self.model_lod_enabled { 3 } else { 0 })
    }

    /// Level of an element whose world bounds are `center`/`half`, measured
    /// from the camera to its surface so large objects do not degrade early.
    pub fn lod_level_for(&self, center: glam::Vec3, half: glam::Vec3, eye: glam::Vec3) -> usize {
        if !self.model_lod_enabled {
            return 0;
        }
        let distance = lod_distance(center, half, eye);
        if distance >= billboard_distance(self.model_lod2_distance_m) {
            return BILLBOARD_LEVEL;
        }
        select_lod_level(
            distance,
            self.model_lod1_distance_m,
            self.model_lod2_distance_m,
        )
    }

    /// Configuración LOD de modelos (`set_model_lod`); emite el evento el
    /// llamador (mismo contrato que `set_taa`).
    pub fn set_model_lod(&mut self, enabled: bool, lod1: Option<f32>, lod2: Option<f32>) {
        let lod1 = lod1
            .unwrap_or(self.model_lod1_distance_m)
            .clamp(MODEL_LOD_DISTANCE_MIN_M, MODEL_LOD_DISTANCE_MAX_M);
        let lod2 = lod2
            .unwrap_or(self.model_lod2_distance_m)
            .clamp(lod1, MODEL_LOD_DISTANCE_MAX_M);
        if self.model_lod_enabled == enabled
            && (self.model_lod1_distance_m - lod1).abs() < f32::EPSILON
            && (self.model_lod2_distance_m - lod2).abs() < f32::EPSILON
        {
            return;
        }
        self.model_lod_enabled = enabled;
        self.model_lod1_distance_m = lod1;
        self.model_lod2_distance_m = lod2;
        log::info!(
            "[lod] modelos: {} (LOD1 < {} m, LOD2 < {} m)",
            if enabled { "on" } else { "off" },
            lod1,
            lod2
        );
    }
}

/// Aplica la configuración del manifiesto (`lodEnabled`/`lod1Distance`/`lod2Distance`).
pub fn apply_model_lod_from_world_wire(
    state: &mut super::super::engine::State,
    enabled: Option<bool>,
    lod1: Option<f32>,
    lod2: Option<f32>,
) {
    state.set_model_lod(enabled.unwrap_or(DEFAULT_MODEL_LOD_ENABLED), lod1, lod2);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lod_levels_follow_distance_thresholds() {
        assert_eq!(select_lod_level(0.0, 40.0, 100.0), 0);
        assert_eq!(select_lod_level(39.9, 40.0, 100.0), 0);
        assert_eq!(select_lod_level(40.0, 40.0, 100.0), 1);
        assert_eq!(select_lod_level(99.9, 40.0, 100.0), 1);
        assert_eq!(select_lod_level(100.0, 40.0, 100.0), 2);
        assert_eq!(select_lod_level(9999.0, 40.0, 100.0), 2);
        assert_eq!(billboard_distance(100.0), 150.0);
    }
}
