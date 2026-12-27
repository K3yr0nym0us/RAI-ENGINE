use glam::Vec3;

use crate::engine3d::MAX_WORLD_HEIGHT_3D;
use crate::engine3d::config_3d::WorldBounds3D;
use crate::engine3d::config_3d::worldgen::abi::CHUNK_SIZE;
use crate::engine3d::config_3d::worldgen::types::{
    ChunkColumns, ChunkKey, GenerationArea, PendingChunk, ScanCursor, WorldgenStatus,
};
use crate::engine3d::ipc::{EngineEvent, send_event};

use super::commands::WgConfigLite;
use super::lod::finalize_pending;
use super::splat::mix_terrain_u;

impl crate::engine3d::engine::State {
    /// Reacciona a un cambio de las caras del mundo cuando el plugin ya generó
    /// terreno: crece solo el área nueva (dentro del margen generado) o recorta
    /// la zona que quedó fuera. Sin DLL/mundo generado no hace nada: el motor
    /// normal nunca usa esta ruta.
    pub fn worldgen_world_bounds_changed(&mut self, old: WorldBounds3D) {
        if !self.worldgen.generated
            || self.worldgen.library.is_none()
            || self.worldgen.world.is_none()
        {
            return;
        }
        let new = self.world_bounds_3d;
        if same_world_xz(&old, &new) {
            return;
        }
        let Some(area) = self.worldgen.generation else {
            return;
        };
        // Una generación interrumpida (o parada a medias) no tiene garantías de
        // cubrir el mundo: se reconstruye entera. Mientras genera, también se
        // reinicia para no dejar huecos interiores en la cola cancelada.
        if self.worldgen.status != WorldgenStatus::Complete {
            let replace_ground = self.worldgen.replace_ground;
            self.worldgen_start(replace_ground, false);
            return;
        }
        if !area.contains(&new) {
            log::info!(
                "[worldgen] el mundo creció fuera del área generada ({:.0}×{:.0} m): regenerando",
                area.width,
                area.depth
            );
            self.worldgen_start(false, false);
            return;
        }
        self.worldgen_retrim(old);
    }

    /// Ajusta el terreno ya generado a los límites nuevos sin reconstruirlo:
    /// conserva los chunks interiores, re-meshea los que tocan un borde y
    /// elimina los que quedaron fuera.
    fn worldgen_retrim(&mut self, old: WorldBounds3D) {
        let Some(config) = self
            .worldgen
            .config_json
            .as_deref()
            .and_then(|json| serde_json::from_str::<WgConfigLite>(json).ok())
        else {
            return;
        };
        let Some(area) = self.worldgen.generation else {
            return;
        };

        let voxel = config.resolution.voxel_size.max(0.001);
        let cell = CHUNK_SIZE as f32 * voxel;
        let (chunks_x, chunks_z, _) =
            chunk_grid_size(area.width, area.depth, config.bounds.height, voxel);
        let (min_y, max_y) = scan_y_span(cell);
        let new = self.world_bounds_3d;
        let old_columns = chunk_columns_for_bounds(&old, &area, cell, chunks_x, chunks_z);
        let Some(new_columns) = chunk_columns_for_bounds(&new, &area, cell, chunks_x, chunks_z)
        else {
            for key in self.worldgen.spawned.keys().copied().collect::<Vec<_>>() {
                self.worldgen_remove_spawned_chunk(key);
            }
            self.worldgen.pending.clear();
            self.worldgen.scan = None;
            self.worldgen.total_chunks = 0;
            self.worldgen.completed_chunks = 0;
            self.worldgen.replace_ground = false;
            self.worldgen_set_status(WorldgenStatus::Complete);
            send_event(&EngineEvent::WorldGenStatus {
                state: self.worldgen.status.as_str().to_string(),
            });
            send_event(&EngineEvent::WorldGenCompleted { chunks: 0 });
            return;
        };

        // 1) Chunks fuera del nuevo rectángulo: se borran con su collider y malla.
        let outside: Vec<ChunkKey> = self
            .worldgen
            .spawned
            .keys()
            .filter(|(cx, _, cz)| !new_columns.contains(*cx, *cz))
            .copied()
            .collect();
        for key in outside {
            self.worldgen_remove_spawned_chunk(key);
        }

        // 2) Chunks cortados por un borde que se movió: hay que re-meshearlos
        //    para que el recorte coincida con el rectángulo actual.
        let mut remesh = std::collections::HashSet::new();
        for key in self.worldgen.spawned.keys().copied() {
            if chunk_touches_changed_bounds(key, &old, &new, &area, cell) {
                remesh.insert(key);
            }
        }

        // 3) Columnas nuevas (zona añadida) y columnas del borde movido, donde
        //    un chunk pudo quedar vacío al recortarse y ahora vuelve a ser
        //    visible (o al revés).
        let mut columns = std::collections::HashSet::new();
        for cz in new_columns.cz_min..=new_columns.cz_max {
            for cx in new_columns.cx_min..=new_columns.cx_max {
                let newly_exposed = old_columns.is_none_or(|old| !old.contains(cx, cz));
                let boundary = column_touches_changed_bounds(cx, cz, &old, &new, &area, cell);
                if newly_exposed || boundary {
                    columns.insert((cx, cz));
                }
            }
        }

        // 4) Scatter: las instancias que quedaron fuera del mundo desaparecen.
        self.worldgen_drop_placements_outside(&new);

        let cell_camera = self.camera_world_position();
        let mut collected: Vec<PendingChunk> = remesh
            .into_iter()
            .map(|key| PendingChunk { key, lod: 0 })
            .collect();
        let mut columns: Vec<(i32, i32)> = columns.into_iter().collect();
        columns.sort_unstable();

        self.worldgen.pending.clear();
        self.worldgen.replace_ground = false;
        self.worldgen.total_chunks = 0;
        self.worldgen.completed_chunks = 0;

        if columns.is_empty() {
            if collected.is_empty() {
                self.worldgen_set_status(WorldgenStatus::Complete);
                send_event(&EngineEvent::WorldGenStatus {
                    state: self.worldgen.status.as_str().to_string(),
                });
                send_event(&EngineEvent::WorldGenCompleted { chunks: 0 });
                return;
            }
            dedupe_pending(&mut collected);
            let origin = self.worldgen.scene_offset;
            finalize_pending(
                &mut collected,
                cell,
                cell_camera,
                origin,
                config.resolution.lod_enabled && self.model_lod_enabled,
            );
            self.worldgen.total_chunks = collected.len() as u32;
            self.worldgen.pending = collected;
            self.worldgen.scan = None;
            self.worldgen_set_status(WorldgenStatus::Generating);
            send_event(&EngineEvent::WorldGenStatus {
                state: self.worldgen.status.as_str().to_string(),
            });
            send_event(&EngineEvent::WorldGenProgress {
                completed: 0,
                total: self.worldgen.total_chunks,
                phase: Some("mesh".into()),
            });
            return;
        }

        let total_columns = columns.len() as u32;
        self.worldgen.scan = Some(ScanCursor {
            cx: 0,
            cz: 0,
            cx_min: 0,
            cx_max: 0,
            cz_min: 0,
            cz_max: 0,
            min_y,
            max_y,
            cell,
            camera: cell_camera.to_array(),
            lod_enabled: config.resolution.lod_enabled && self.model_lod_enabled,
            collected,
            columns: Some(columns),
            column_index: 0,
        });
        self.worldgen_set_status(WorldgenStatus::Generating);
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
        send_event(&EngineEvent::WorldGenProgress {
            completed: 0,
            total: total_columns,
            phase: Some("scan".into()),
        });
    }
}

/// Suelo más bajo del terreno, en metros. Debe coincidir con
/// `rai_worldgen::config::TERRAIN_FLOOR`.
const TERRAIN_FLOOR: f32 = 2.0;
/// Hueco bajo las llanuras. Debe coincidir con
/// `rai_worldgen::config::TERRAIN_PLAINS_CLEARANCE`.
const TERRAIN_PLAINS_CLEARANCE: f32 = 6.0;

/// Ancho y largo reales de la rejilla. `chunk_grid` redondea hacia arriba, así
/// que la huella puede pasar del ancho nominal; el centrado usa esta medida.
#[cfg(test)]
pub(super) fn generated_footprint(config: &WgConfigLite) -> (f32, f32) {
    let (chunks_x, chunks_z, _) = chunk_grid(config);
    let cell = crate::engine3d::config_3d::worldgen::abi::CHUNK_SIZE as f32
        * config.resolution.voxel_size.max(0.001);
    (chunks_x as f32 * cell, chunks_z as f32 * cell)
}

/// Esquina mínima del mundo (XZ) y apoyo del terreno en y = 0.
pub(super) fn scene_offset(min_x: f32, min_z: f32) -> Vec3 {
    Vec3::new(min_x, -(TERRAIN_FLOOR + TERRAIN_PLAINS_CLEARANCE), min_z)
}

/// Radio equivalente del generador (solo para escalas de features/tests).
#[cfg(test)]
pub(super) fn generator_world_radius(extent_x: f32, extent_z: f32) -> f32 {
    extent_x.min(extent_z) * 0.5
}

/// Rejilla de chunks que cubren los límites del mundo.
#[cfg(test)]
pub(super) fn chunk_grid(config: &WgConfigLite) -> (i32, i32, i32) {
    chunk_grid_size(
        config.bounds.width,
        config.bounds.length,
        config.bounds.height,
        config.resolution.voxel_size,
    )
}

/// Capas Y a barrer: cubre montañas altas y cuevas bajo el piso actual.
pub(super) fn scan_y_span(cell: f32) -> (i32, i32) {
    let cell = cell.max(0.001);
    let layers = (MAX_WORLD_HEIGHT_3D / cell).ceil().max(1.0) as i32;
    (-layers, layers)
}

/// Rejilla de chunks de un rectángulo de generación (ancho × largo).
pub(super) fn chunk_grid_size(width: f32, length: f32, height: f32, voxel: f32) -> (i32, i32, i32) {
    let cell = CHUNK_SIZE as f32 * voxel.max(0.001);
    let chunks_x = (width / cell).ceil().max(1.0) as i32;
    let chunks_z = (length / cell).ceil().max(1.0) as i32;
    let max_y = (height / cell).ceil() as i32;
    (chunks_x, chunks_z, max_y)
}

/// Margen de crecimiento alrededor del mundo visible, por lado (100 %). El
/// área generada puede triplicar el mundo; el grade, los rasgos y su densidad
/// se escalan al tamaño visible (`visibleWidth/visibleLength`).
const GENERATION_MARGIN_FRACTION: f32 = 1.0;
/// Límites del rectángulo que acepta `WorldGenConfig` (`validate`).
const GENERATION_MIN_SPAN: f32 = 30.0;
const GENERATION_MAX_SPAN: f32 = 2000.0;

/// Rectángulo que entrega el plugin: el mundo visible más un margen, para que
/// crecer una cara solo genere la franja nueva.
pub(super) fn generation_area(bounds: &WorldBounds3D) -> GenerationArea {
    let width = (bounds.width() * (1.0 + GENERATION_MARGIN_FRACTION * 2.0))
        .clamp(GENERATION_MIN_SPAN, GENERATION_MAX_SPAN);
    let depth = (bounds.depth() * (1.0 + GENERATION_MARGIN_FRACTION * 2.0))
        .clamp(GENERATION_MIN_SPAN, GENERATION_MAX_SPAN);
    let center = bounds.center();
    GenerationArea {
        min_x: center.x - width * 0.5,
        min_z: center.z - depth * 0.5,
        width,
        depth,
    }
}

/// Copia el JSON de config fijando el área generada y el rectángulo visible
/// (grade/rasgos) dentro de esa área.
pub(super) fn config_with_bounds(
    config_json: &str,
    area: &GenerationArea,
    world: &WorldBounds3D,
) -> String {
    let mut value: serde_json::Value =
        serde_json::from_str(config_json).unwrap_or(serde_json::Value::Null);
    if let Some(bounds) = value.get_mut("bounds") {
        bounds["width"] = serde_json::json!(area.width);
        bounds["length"] = serde_json::json!(area.depth);
        bounds["visibleWidth"] = serde_json::json!(world.width());
        bounds["visibleLength"] = serde_json::json!(world.depth());
        bounds["visibleOffsetX"] = serde_json::json!(world.min_x() - area.min_x);
        bounds["visibleOffsetZ"] = serde_json::json!(world.min_z() - area.min_z);
    }
    if value.is_object() {
        value.to_string()
    } else {
        config_json.to_string()
    }
}

pub(super) fn same_world_xz(a: &WorldBounds3D, b: &WorldBounds3D) -> bool {
    const EPS: f32 = 1.0e-3;
    (a.min_x() - b.min_x()).abs() < EPS
        && (a.max_x() - b.max_x()).abs() < EPS
        && (a.min_z() - b.min_z()).abs() < EPS
        && (a.max_z() - b.max_z()).abs() < EPS
}

/// Columnas de chunk (inclusivas) que se solapan con `bounds` dentro del área
/// generada. `None` si no hay solape.
pub(super) fn chunk_columns_for_bounds(
    bounds: &WorldBounds3D,
    area: &GenerationArea,
    cell: f32,
    chunks_x: i32,
    chunks_z: i32,
) -> Option<ChunkColumns> {
    if cell <= 0.0 || chunks_x <= 0 || chunks_z <= 0 {
        return None;
    }
    let cx_min = ((bounds.min_x() - area.min_x) / cell).floor() as i32;
    let cx_max = (((bounds.max_x() - area.min_x) / cell).ceil() as i32) - 1;
    let cz_min = ((bounds.min_z() - area.min_z) / cell).floor() as i32;
    let cz_max = (((bounds.max_z() - area.min_z) / cell).ceil() as i32) - 1;
    if cx_max < 0 || cx_min >= chunks_x || cz_max < 0 || cz_min >= chunks_z {
        return None;
    }
    Some(ChunkColumns {
        cx_min: cx_min.clamp(0, chunks_x - 1),
        cx_max: cx_max.clamp(0, chunks_x - 1),
        cz_min: cz_min.clamp(0, chunks_z - 1),
        cz_max: cz_max.clamp(0, chunks_z - 1),
    })
}

/// `true` si un borde que cambió entre `old` y `new` (solo caras movidas)
/// corta la celda del chunk. Evita re-meshear los tres lados que no se tocaron.
pub(super) fn chunk_touches_changed_bounds(
    key: ChunkKey,
    old: &WorldBounds3D,
    new: &WorldBounds3D,
    area: &GenerationArea,
    cell: f32,
) -> bool {
    let (min_x, max_x, min_z, max_z) = chunk_world_rect(key.0, key.2, area, cell);
    const EPS: f32 = 1.0e-3;
    let cuts = |value: f32| value >= min_x && value <= max_x;
    let cuts_z = |value: f32| value >= min_z && value <= max_z;
    let mut changed = false;
    if (old.min_x() - new.min_x()).abs() > EPS {
        changed |= cuts(old.min_x()) || cuts(new.min_x());
    }
    if (old.max_x() - new.max_x()).abs() > EPS {
        changed |= cuts(old.max_x()) || cuts(new.max_x());
    }
    if (old.min_z() - new.min_z()).abs() > EPS {
        changed |= cuts_z(old.min_z()) || cuts_z(new.min_z());
    }
    if (old.max_z() - new.max_z()).abs() > EPS {
        changed |= cuts_z(old.max_z()) || cuts_z(new.max_z());
    }
    changed
}

/// `true` si un borde movido corta la columna XZ del chunk.
pub(super) fn column_touches_changed_bounds(
    cx: i32,
    cz: i32,
    old: &WorldBounds3D,
    new: &WorldBounds3D,
    area: &GenerationArea,
    cell: f32,
) -> bool {
    chunk_touches_changed_bounds((cx, 0, cz), old, new, area, cell)
}

pub(super) fn chunk_world_rect(
    cx: i32,
    cz: i32,
    area: &GenerationArea,
    cell: f32,
) -> (f32, f32, f32, f32) {
    (
        area.min_x + cx as f32 * cell,
        area.min_x + (cx + 1) as f32 * cell,
        area.min_z + cz as f32 * cell,
        area.min_z + (cz + 1) as f32 * cell,
    )
}

pub fn dedupe_pending(pending: &mut Vec<PendingChunk>) {
    let mut seen = std::collections::HashSet::with_capacity(pending.len());
    pending.retain(|chunk| seen.insert(chunk.key));
}

/// Recorta al disco del ecuador lo que el cuadrado de chunks deja fuera.
/// Los chunks interiores no se tocan. Solo el anillo paga el corte.
pub(super) fn clip_chunk_to_world_bounds(
    vertices: &[crate::engine3d::mesh::Vertex],
    indices: &[u32],
    offset: Vec3,
    center_x: f32,
    center_z: f32,
    half_x: f32,
    half_z: f32,
) -> (Vec<crate::engine3d::mesh::Vertex>, Vec<u32>) {
    if vertices.is_empty() || indices.len() < 3 || half_x <= 0.0 || half_z <= 0.0 {
        return (vertices.to_vec(), indices.to_vec());
    }
    let world_xz = |position: [f32; 3]| {
        let x = position[0] + offset.x;
        let z = position[2] + offset.z;
        (x, z)
    };
    let inside = |position: [f32; 3]| {
        let (x, z) = world_xz(position);
        (x - center_x).abs() <= half_x && (z - center_z).abs() <= half_z
    };
    let mut any_out = false;
    let mut min_x = f32::MAX;
    let mut max_x = f32::MIN;
    let mut min_z = f32::MAX;
    let mut max_z = f32::MIN;
    for vertex in vertices {
        let (x, z) = world_xz(vertex.position);
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
        if !inside(vertex.position) {
            any_out = true;
        }
    }
    if !any_out {
        return (vertices.to_vec(), indices.to_vec());
    }
    if max_x < center_x - half_x
        || min_x > center_x + half_x
        || max_z < center_z - half_z
        || min_z > center_z + half_z
    {
        return (Vec::new(), Vec::new());
    }

    let mut out_vertices = Vec::new();
    let mut out_indices = Vec::new();
    let mut emit = |vertex: crate::engine3d::mesh::Vertex| -> u32 {
        let index = out_vertices.len() as u32;
        out_vertices.push(vertex);
        index
    };
    for tri in indices.as_chunks::<3>().0 {
        let Some(a) = vertices.get(tri[0] as usize).copied() else {
            continue;
        };
        let Some(b) = vertices.get(tri[1] as usize).copied() else {
            continue;
        };
        let Some(c) = vertices.get(tri[2] as usize).copied() else {
            continue;
        };
        let corners = [a, b, c];
        let mask = [inside(a.position), inside(b.position), inside(c.position)];
        let inside_count = mask.iter().filter(|flag| **flag).count();
        if inside_count == 0 {
            continue;
        }
        if inside_count == 3 {
            out_indices.extend([emit(a), emit(b), emit(c)]);
            continue;
        }
        let mut polygon = Vec::with_capacity(4);
        for index in 0..3 {
            let current = corners[index];
            let next = corners[(index + 1) % 3];
            if mask[index] {
                polygon.push(current);
            }
            if mask[index] != mask[(index + 1) % 3] {
                polygon.push(edge_on_world_bounds(
                    current, next, offset, center_x, center_z, half_x, half_z,
                ));
            }
        }
        if polygon.len() < 3 {
            continue;
        }
        let origin = emit(polygon[0]);
        for index in 1..polygon.len() - 1 {
            out_indices.extend([origin, emit(polygon[index]), emit(polygon[index + 1])]);
        }
    }
    (out_vertices, out_indices)
}

pub(super) fn edge_on_world_bounds(
    a: crate::engine3d::mesh::Vertex,
    b: crate::engine3d::mesh::Vertex,
    offset: Vec3,
    center_x: f32,
    center_z: f32,
    half_x: f32,
    half_z: f32,
) -> crate::engine3d::mesh::Vertex {
    let t = rect_edge_t(
        a.position, b.position, offset, center_x, center_z, half_x, half_z,
    );
    let mix = |from: f32, to: f32| from + (to - from) * t;
    crate::engine3d::mesh::Vertex {
        position: [
            mix(a.position[0], b.position[0]),
            mix(a.position[1], b.position[1]),
            mix(a.position[2], b.position[2]),
        ],
        normal: [
            mix(a.normal[0], b.normal[0]),
            mix(a.normal[1], b.normal[1]),
            mix(a.normal[2], b.normal[2]),
        ],
        uv: [
            mix_terrain_u(a.uv[0], b.uv[0], t),
            mix(a.uv[1], b.uv[1]).clamp(0.0, 1.0),
        ],
        tangent: [1.0, 0.0, 0.0, 1.0],
    }
}

/// `t` de salida del rectángulo centrado en `(center_x, center_z)` (mundo).
pub(super) fn rect_edge_t(
    a: [f32; 3],
    b: [f32; 3],
    offset: Vec3,
    center_x: f32,
    center_z: f32,
    half_x: f32,
    half_z: f32,
) -> f32 {
    let ax = a[0] + offset.x;
    let az = a[2] + offset.z;
    let bx = b[0] + offset.x;
    let bz = b[2] + offset.z;
    let dx = bx - ax;
    let dz = bz - az;
    let mut t = 1.0_f32;
    if dx.abs() > 1e-9 {
        let tx = if dx > 0.0 {
            (center_x + half_x - ax) / dx
        } else {
            (center_x - half_x - ax) / dx
        };
        if tx >= 0.0 && tx < t {
            t = tx;
        }
    }
    if dz.abs() > 1e-9 {
        let tz = if dz > 0.0 {
            (center_z + half_z - az) / dz
        } else {
            (center_z - half_z - az) / dz
        };
        if tz >= 0.0 && tz < t {
            t = tz;
        }
    }
    t.clamp(0.0, 1.0)
}
