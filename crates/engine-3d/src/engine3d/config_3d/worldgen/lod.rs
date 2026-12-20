use glam::Vec3;

use crate::engine3d::config_3d::worldgen::types::PendingChunk;

/// Distancia XZ mínima a la cámara para bajar a LOD 1 (metros). El chunk se
/// genera siempre a LOD 0 dentro de este radio, aunque la celda sea grande.
pub const TERRAIN_LOD1_MIN_DISTANCE_M: f32 = 128.0;
/// Distancia XZ mínima a la cámara para bajar a LOD 2 (metros).
pub const TERRAIN_LOD2_MIN_DISTANCE_M: f32 = 256.0;
/// Celdas de chunk completas alrededor de la cámara antes de bajar a LOD 1:
/// el anillo pegado al foco nunca cambia de nivel entre vecinos inmediatos.
const TERRAIN_LOD1_MIN_CELLS: f32 = 4.0;
/// Ídem para LOD 2.
const TERRAIN_LOD2_MIN_CELLS: f32 = 8.0;

/// Nivel de terreno para una distancia XZ cámara→centro del chunk (m).
///
/// Sin radio de carga radial en este módulo (se genera todo el rectángulo del
/// mundo), el umbral combina metros absolutos con celdas: LOD 1 solo desde
/// `max(128 m, 4 celdas)` y LOD 2 desde `max(256 m, 8 celdas)`. Con el voxel
/// por defecto (1 m, celda de 32 m) eso es 128/256 m; con voxel de 2 m
/// (celda de 64 m), 256/512 m. `lod_enabled = false` o una entrada no finita
/// dan siempre LOD 0 (el comportamiento previo, sin riesgo de huecos).
#[must_use]
pub fn terrain_lod_for_distance(distance_xz_m: f32, cell_m: f32, lod_enabled: bool) -> u32 {
    if !lod_enabled || !distance_xz_m.is_finite() || !cell_m.is_finite() || cell_m <= 0.0 {
        return 0;
    }
    let lod1_min = TERRAIN_LOD1_MIN_DISTANCE_M.max(TERRAIN_LOD1_MIN_CELLS * cell_m);
    let lod2_min = TERRAIN_LOD2_MIN_DISTANCE_M.max(TERRAIN_LOD2_MIN_CELLS * cell_m);
    if distance_xz_m < lod1_min {
        0
    } else if distance_xz_m < lod2_min {
        1
    } else {
        2
    }
}

/// Ordena por capa alta y cercanía, asigna LOD y deja el vector listo para
/// `pop` (el primero a generar queda al final).
///
/// El ancla de distancia es la cámara capturada al planificar la generación
/// (`ScanCursor::camera` en el barrido; la actual en el retrim): es la que ya
/// ordena la cola y no hay cámara viva en el hilo del worker.
pub fn finalize_pending(
    pending: &mut [PendingChunk],
    cell: f32,
    camera: Vec3,
    origin: Vec3,
    lod_enabled: bool,
) {
    pending.sort_by(|a, b| {
        let score = |c: &PendingChunk| -> (i32, f32) {
            let chunk_center = origin
                + Vec3::new(
                    (c.key.0 as f32 + 0.5) * cell,
                    (c.key.1 as f32 + 0.5) * cell,
                    (c.key.2 as f32 + 0.5) * cell,
                );
            (-c.key.1, chunk_center.distance(camera))
        };
        let (layer_a, dist_a) = score(a);
        let (layer_b, dist_b) = score(b);
        layer_a.cmp(&layer_b).then(dist_a.total_cmp(&dist_b))
    });
    // LOD por distancia XZ al ancla: la altura de la capa Y no degrada un
    // chunk bajo la cámara. El mesher del plugin añade la skirt de perímetro
    // en LOD > 0, que cubre el escalón contra el vecino fino cuando el lado
    // grueso queda por encima; con grueso < fino puede quedar una banda
    // residual (medida ≤ 0,11 m en campo real; subpíxel a ≥ 128 m, sin
    // verificación visual en runtime).
    for chunk in pending.iter_mut() {
        let center_xz = (
            origin.x + (chunk.key.0 as f32 + 0.5) * cell,
            origin.z + (chunk.key.2 as f32 + 0.5) * cell,
        );
        let distance_xz = ((center_xz.0 - camera.x) * (center_xz.0 - camera.x)
            + (center_xz.1 - camera.z) * (center_xz.1 - camera.z))
            .sqrt();
        chunk.lod = terrain_lod_for_distance(distance_xz, cell, lod_enabled);
    }
    pending.reverse();
}

/// Caja local de los vértices de un chunk, en el espacio de la DLL.
pub(super) fn chunk_vertex_aabb(vertices: &[crate::engine3d::mesh::Vertex]) -> (Vec3, Vec3) {
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    for vertex in vertices {
        let position = Vec3::from_array(vertex.position);
        min = min.min(position);
        max = max.max(position);
    }
    (min, max)
}
