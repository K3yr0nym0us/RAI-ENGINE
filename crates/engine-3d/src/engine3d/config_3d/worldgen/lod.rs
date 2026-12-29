use glam::Vec3;

use crate::engine3d::config_3d::worldgen::types::PendingChunk;

/// Ordena por capa alta y cercanía y deja el vector listo para `pop` (el
/// primero a generar queda al final).
///
/// El ancla de distancia es la cámara capturada al planificar la generación
/// (`ScanCursor::camera` en el barrido; la actual en el retrim).
///
/// Los chunks se generan siempre a resolución completa: la calidad por
/// distancia la pone el LOD de índices del dibujado (`runtime_lod`), que sigue
/// los ajustes en vivo, fija los bordes y no toca la colisión.
pub fn finalize_pending(pending: &mut [PendingChunk], cell: f32, camera: Vec3, origin: Vec3) {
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
