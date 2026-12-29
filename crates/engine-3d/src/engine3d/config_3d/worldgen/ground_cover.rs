//! Cobertura cercana de los mundos generados: matas de hierba, piedrecitas,
//! ramas y raíces que descansan sobre la malla del terreno.
//!
//! Solo existe alrededor de la cámara: el mundo se divide en celdas de
//! [`CELL_M`] metros que se rellenan (con presupuesto por frame) al entrar en
//! el radio y se sueltan al salir. La colocación sale de un hash de la posición,
//! así que volver a una zona la deja igual. No se guarda ni proyecta sombra.

use std::collections::HashMap;

use glam::{Mat4, Quat, Vec2, Vec3};

use crate::engine3d::mesh::{InstanceData, Mesh, Vertex};
use crate::engine3d::texture::{AlbedoArray, TextureArray};
use crate::engine3d::vulkan::MeshBatch;

use super::ground_cover_meshes::cover_meshes;

/// Lado de una celda (metros).
const CELL_M: f32 = 8.0;
/// Radio con cobertura alrededor del punto observado.
const RADIUS_M: f32 = 28.0;
/// Cuánto se adelanta ese punto respecto a la cámara.
const LOOK_AHEAD_M: f32 = 14.0;
/// Desde más alto que esto, piezas de pocos centímetros no se distinguen.
const MAX_EYE_HEIGHT_M: f32 = 40.0;
/// Puntos candidatos por lado de celda (uno cada ~0,53 m).
const POINTS_PER_SIDE: usize = 15;
/// Celdas rellenadas como máximo en un frame.
const CELLS_PER_FRAME: usize = 3;
/// Tope de instancias dibujadas.
const MAX_INSTANCES: usize = 9_000;
/// Lado de la rejilla de pesos de material guardada por columna.
const WEIGHT_SIDE: usize = 16;

pub(super) const KINDS: usize = 4;
pub(super) const TUFT: usize = 0;
pub(super) const PEBBLE: usize = 1;
pub(super) const TWIG: usize = 2;
pub(super) const ROOT: usize = 3;

/// Pesos de material de un punto: pradera, roca, arena, nieve y bosque.
type Weights = [u8; 5];

/// Trozo de malla de terreno sobre el que colocar.
pub(super) struct SurfacePatch<'a> {
    pub positions: &'a [[f32; 3]],
    pub uvs: &'a [[f32; 2]],
    pub indices: &'a [u32],
    pub offset: Vec3,
    pub weights: Option<&'a [Weights]>,
}

#[derive(Default)]
struct Cell {
    instances: [Vec<InstanceData>; KINDS],
    height: f32,
    /// La malla cambió: se sigue dibujando hasta rehacerla.
    stale: bool,
}

#[derive(Default)]
pub struct GroundCover {
    /// `0` = desactivada; `1` = normal.
    density: f32,
    meshes: Option<[Mesh; KINDS]>,
    /// Capa blanca del array: el color lo pone cada instancia.
    layer: Option<u32>,
    weights: HashMap<(i32, i32), Box<[Weights]>>,
    cells: HashMap<(i32, i32), Cell>,
    /// Celdas dibujadas y las instancias ya juntas por tipo.
    shown: Vec<(i32, i32)>,
    visible: [Vec<InstanceData>; KINDS],
}

/// `terrain.cover` de la configuración.
pub(super) fn cover_density(config_json: &str) -> f32 {
    let Ok(config) = serde_json::from_str::<serde_json::Value>(config_json) else {
        return 0.0;
    };
    let Some(terrain) = config.get("terrain") else {
        return 0.0;
    };
    let cover = terrain.get("cover").and_then(|v| v.as_f64()).unwrap_or(0.0);
    (cover as f32).clamp(0.0, 2.0)
}

impl GroundCover {
    pub(super) fn set_density(&mut self, density: f32) {
        self.density = density;
        self.clear();
    }

    /// Suelta celdas y pesos (el terreno desaparece).
    pub(super) fn clear(&mut self) {
        self.cells.clear();
        self.weights.clear();
        self.hide();
    }

    fn hide(&mut self) {
        self.shown.clear();
        self.visible.iter_mut().for_each(Vec::clear);
    }

    /// Guarda una rejilla reducida del splat de una columna (`splat` y
    /// `forest` son RGBA8 de `dim × dim`).
    pub(super) fn store_column(
        &mut self,
        column: (i32, i32),
        splat: &[u8],
        forest: Option<&[u8]>,
        dim: u32,
    ) {
        let dim = dim as usize;
        if self.density <= 0.0 || dim == 0 || splat.len() < dim * dim * 4 {
            return;
        }
        let weights = (0..WEIGHT_SIDE * WEIGHT_SIDE)
            .map(|i| {
                let x = (i % WEIGHT_SIDE) * dim / WEIGHT_SIDE;
                let z = (i / WEIGHT_SIDE) * dim / WEIGHT_SIDE;
                let at = (z * dim + x) * 4;
                let trees = forest.and_then(|f| f.get(at)).copied().unwrap_or(0);
                [
                    splat[at],
                    splat[at + 1],
                    splat[at + 2],
                    splat[at + 3],
                    trees,
                ]
            })
            .collect();
        self.weights.insert(column, weights);
    }

    /// Marca para rehacer las celdas que pisan ese rectángulo del mundo.
    pub(crate) fn invalidate(&mut self, min: Vec3, max: Vec3) {
        for (&(x, z), cell) in &mut self.cells {
            let low = Vec2::new(x as f32, z as f32) * CELL_M;
            if low.x <= max.x
                && low.x + CELL_M >= min.x
                && low.y <= max.z
                && low.y + CELL_M >= min.z
            {
                cell.stale = true;
            }
        }
    }

    /// Añade los lotes de la cobertura visible.
    pub(crate) fn push_batches<'a>(&'a self, batches: &mut Vec<MeshBatch<'a>>) {
        let (Some(meshes), Some(layer)) = (&self.meshes, self.layer) else {
            return;
        };
        for (mesh, instances) in meshes.iter().zip(&self.visible) {
            if instances.is_empty() {
                continue;
            }
            batches.push(MeshBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: bytemuck::cast_slice(instances),
                instance_count: instances.len() as u32,
                albedo: AlbedoArray::from_layer(layer),
            });
        }
    }
}

/// Celdas dentro del radio, de la más cercana a la más lejana.
fn wanted_cells(center: Vec2) -> Vec<(i32, i32)> {
    let low = ((center - Vec2::splat(RADIUS_M)) / CELL_M).floor();
    let high = ((center + Vec2::splat(RADIUS_M)) / CELL_M).floor();
    let mut cells: Vec<(f32, (i32, i32))> = Vec::new();
    for z in low.y as i32..=high.y as i32 {
        for x in low.x as i32..=high.x as i32 {
            let middle = (Vec2::new(x as f32, z as f32) + 0.5) * CELL_M;
            let distance = middle.distance(center);
            if distance <= RADIUS_M {
                cells.push((distance, (x, z)));
            }
        }
    }
    cells.sort_by(|a, b| a.0.total_cmp(&b.0));
    cells.into_iter().map(|(_, cell)| cell).collect()
}

/// Número en `[0, 1)` propio de un punto de una celda.
fn hash01(cell: (i32, i32), point: usize, salt: u32) -> f32 {
    let mut n = (cell.0 as u32).wrapping_mul(0x8da6_b343)
        ^ (cell.1 as u32).wrapping_mul(0xd816_3841)
        ^ (point as u32).wrapping_mul(0xcb1a_b31f)
        ^ salt.wrapping_mul(0x1656_67b1);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846c_a68b);
    ((n ^ (n >> 16)) >> 8) as f32 / 16_777_216.0
}

#[derive(Clone, Copy)]
struct Hit {
    height: f32,
    normal: Vec3,
    uv: Vec2,
    patch: usize,
}

/// Superficie más alta bajo cada punto candidato de la celda.
fn surface_hits(
    cell: (i32, i32),
    points: &[Vec2],
    patches: &[SurfacePatch<'_>],
) -> Vec<Option<Hit>> {
    let mut hits: Vec<Option<Hit>> = vec![None; points.len()];
    let low = Vec2::new(cell.0 as f32, cell.1 as f32) * CELL_M;
    let step = CELL_M / POINTS_PER_SIDE as f32;
    let last = POINTS_PER_SIDE as f32 - 1.0;
    for (patch_index, patch) in patches.iter().enumerate() {
        for triangle in patch.indices.as_chunks::<3>().0 {
            let ids = triangle.map(|i| i as usize);
            if ids.iter().any(|&i| i >= patch.positions.len()) {
                continue;
            }
            let [a, b, c] = ids.map(|i| Vec3::from_array(patch.positions[i]) + patch.offset);
            let min = Vec2::new(a.x.min(b.x).min(c.x), a.z.min(b.z).min(c.z));
            let max = Vec2::new(a.x.max(b.x).max(c.x), a.z.max(b.z).max(c.z));
            if max.x < low.x || max.y < low.y || min.x > low.x + CELL_M || min.y > low.y + CELL_M {
                continue;
            }
            let area = (b.x - a.x) * (c.z - a.z) - (c.x - a.x) * (b.z - a.z);
            if area.abs() < 1.0e-6 {
                continue;
            }
            let first = ((min - low) / step).floor().max(Vec2::ZERO);
            let end = ((max - low) / step).floor().min(Vec2::splat(last));
            if end.x < 0.0 || end.y < 0.0 {
                continue;
            }
            for row in first.y as usize..=end.y as usize {
                for col in first.x as usize..=end.x as usize {
                    let point = row * POINTS_PER_SIDE + col;
                    let p = points[point];
                    let u = ((p.x - a.x) * (c.z - a.z) - (c.x - a.x) * (p.y - a.z)) / area;
                    let v = ((b.x - a.x) * (p.y - a.z) - (p.x - a.x) * (b.z - a.z)) / area;
                    if u < 0.0 || v < 0.0 || u + v > 1.0 {
                        continue;
                    }
                    let height = a.y + (b.y - a.y) * u + (c.y - a.y) * v;
                    if hits[point].is_some_and(|hit| hit.height >= height) {
                        continue;
                    }
                    let mut normal = (b - a).cross(c - a).normalize_or_zero();
                    if normal.y < 0.0 {
                        normal = -normal;
                    }
                    let uv = |i: usize| {
                        Vec2::from_array(patch.uvs.get(i).copied().unwrap_or([0.0, 0.0]))
                    };
                    hits[point] = Some(Hit {
                        height,
                        normal,
                        uv: uv(ids[0]) * (1.0 - u - v) + uv(ids[1]) * u + uv(ids[2]) * v,
                        patch: patch_index,
                    });
                }
            }
        }
    }
    hits
}

/// Qué crece en un punto, según su material. `roll` en `[0, 1)`.
fn pick_kind(weights: Weights, density: f32, clump: f32, roll: f32) -> Option<usize> {
    let [grass, rock, sand, snow, forest] = weights.map(|w| f32::from(w) / 255.0);
    let soil = (1.0 - grass - rock - sand - snow - forest).max(0.0);
    // El desierto (arena) no tiene matas de hierba ni piedrecitas.
    let green = grass + forest;
    let sandy = sand >= 0.5 || sand > green;
    let tuft = if sandy {
        0.0
    } else {
        (grass * 0.75 + forest * 0.3) * clump
    };
    let pebble = if sandy {
        0.0
    } else {
        grass * 0.02 + rock * 0.14 + soil * 0.1 + forest * 0.03
    };
    let chances = [
        (TUFT, tuft),
        (PEBBLE, pebble),
        (TWIG, forest * 0.08 + grass * 0.005),
        (ROOT, forest * 0.03),
    ];
    let mut reached = 0.0;
    for (kind, chance) in chances {
        reached += chance * density;
        if roll < reached {
            return Some(kind);
        }
    }
    None
}

/// Transformación y color de una pieza.
fn place(cell: (i32, i32), point: usize, kind: usize, at: Vec3, hit: Hit, forest: f32) -> Mat4 {
    let size = hash01(cell, point, 3);
    let yaw = Quat::from_rotation_y(hash01(cell, point, 4) * std::f32::consts::TAU);
    let lean = Quat::from_rotation_arc(Vec3::Y, hit.normal);
    let (rotation, scale, lift) = match kind {
        TUFT => (yaw, 0.12 + 0.16 * size + 0.04 * forest, -0.02),
        PEBBLE => {
            let radius = 0.03 + 0.09 * size * size;
            (lean * yaw, radius, -radius * 0.2)
        }
        TWIG => (lean * yaw, 0.2 + 0.3 * size, 0.012),
        _ => (lean * yaw, 0.45 + 0.5 * size, -0.015),
    };
    Mat4::from_scale_rotation_translation(Vec3::splat(scale), rotation, at + Vec3::Y * lift)
}

fn tint(kind: usize, forest: f32, shade: f32) -> [f32; 4] {
    let color = match kind {
        TUFT => {
            let fresh =
                Vec3::new(0.21, 0.36, 0.09).lerp(Vec3::new(0.12, 0.23, 0.07), forest.min(1.0));
            fresh.lerp(Vec3::new(0.38, 0.34, 0.12), (shade - 0.6).max(0.0) * 1.8)
        }
        PEBBLE => Vec3::new(0.34, 0.32, 0.28) * (0.65 + 0.7 * shade),
        TWIG => Vec3::new(0.2, 0.13, 0.07) * (0.7 + 0.6 * shade),
        _ => Vec3::new(0.17, 0.11, 0.06) * (0.8 + 0.4 * shade),
    };
    [color.x, color.y, color.z, 1.0]
}

/// Rellena una celda. Devuelve las instancias por tipo y la altura media.
fn build_cell(
    cell: (i32, i32),
    patches: &[SurfacePatch<'_>],
    density: f32,
    layer: u32,
) -> ([Vec<InstanceData>; KINDS], f32) {
    let step = CELL_M / POINTS_PER_SIDE as f32;
    let points: Vec<Vec2> = (0..POINTS_PER_SIDE * POINTS_PER_SIDE)
        .map(|i| {
            let grid = Vec2::new((i % POINTS_PER_SIDE) as f32, (i / POINTS_PER_SIDE) as f32);
            let jitter = Vec2::new(hash01(cell, i, 0), hash01(cell, i, 1)) * 0.9 + 0.05;
            Vec2::new(cell.0 as f32, cell.1 as f32) * CELL_M + (grid + jitter) * step
        })
        .collect();
    let mut instances: [Vec<InstanceData>; KINDS] = Default::default();
    let (mut total, mut count) = (0.0, 0u32);
    for (i, hit) in surface_hits(cell, &points, patches).into_iter().enumerate() {
        // Sin paredes ni interior de cueva (`uv.x >= 1.5`).
        let Some(hit) = hit.filter(|hit| hit.normal.y > 0.75 && hit.uv.x < 1.5) else {
            continue;
        };
        let Some(weights) = patches[hit.patch].weights else {
            continue;
        };
        total += hit.height;
        count += 1;
        let texel = |v: f32| (v.clamp(0.0, 0.999) * WEIGHT_SIDE as f32) as usize;
        let Some(&weights) = weights.get(texel(hit.uv.y) * WEIGHT_SIDE + texel(hit.uv.x)) else {
            continue;
        };
        // Grupos de unos metros: la hierba no cubre por igual.
        let clump_key = (
            (points[i].x / 2.5).floor() as i32,
            (points[i].y / 2.5).floor() as i32,
        );
        let clump = 0.15 + 1.3 * hash01(clump_key, 0, 9);
        let Some(kind) = pick_kind(weights, density, clump, hash01(cell, i, 2)) else {
            continue;
        };
        let forest = f32::from(weights[4]) / 255.0;
        let at = Vec3::new(points[i].x, hit.height, points[i].y);
        let mut instance = InstanceData::new(place(cell, i, kind, at, hit, forest), 0.0, layer);
        instance.flag_pad[3] = if kind == PEBBLE { 0.75 } else { 0.95 };
        instance.base_color_factor = tint(kind, forest, hash01(cell, i, 5));
        instances[kind].push(instance);
    }
    (instances, total / count.max(1) as f32)
}

impl crate::engine3d::engine::State {
    /// Mantiene la cobertura alrededor de lo que mira la cámara.
    pub(crate) fn ground_cover_update(&mut self, eye: Vec3, forward: Vec3) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("ground_cover_update");
        if self.worldgen.ground_cover.density <= 0.0 || self.worldgen.spawned.is_empty() {
            self.worldgen.ground_cover.hide();
            return;
        }
        if !self.ensure_ground_cover_assets() {
            return;
        }
        let ahead = Vec2::new(forward.x, forward.z).normalize_or_zero() * LOOK_AHEAD_M;
        let center = Vec2::new(eye.x, eye.z) + ahead;
        let wanted = wanted_cells(center);
        let mut built = 0;
        for &key in &wanted {
            if built == CELLS_PER_FRAME {
                break;
            }
            let cover = &self.worldgen.ground_cover;
            if cover.cells.get(&key).is_some_and(|cell| !cell.stale) {
                continue;
            }
            let Some(layer) = cover.layer else {
                return;
            };
            let patches = self.ground_cover_patches(key);
            let (instances, height) = build_cell(key, &patches, cover.density, layer);
            let cell = Cell {
                instances,
                height,
                stale: false,
            };
            drop(patches);
            self.worldgen.ground_cover.cells.insert(key, cell);
            built += 1;
        }

        let cover = &mut self.worldgen.ground_cover;
        cover.cells.retain(|key, _| wanted.contains(key));
        let ground = wanted
            .iter()
            .find_map(|key| cover.cells.get(key))
            .map(|cell| cell.height);
        if ground.is_some_and(|ground| eye.y - ground > MAX_EYE_HEIGHT_M) {
            cover.hide();
            return;
        }
        let shown: Vec<(i32, i32)> = wanted
            .into_iter()
            .filter(|key| cover.cells.contains_key(key))
            .collect();
        if built == 0 && shown == cover.shown {
            return;
        }
        cover.visible.iter_mut().for_each(Vec::clear);
        let mut left = MAX_INSTANCES;
        for key in &shown {
            let Some(cell) = cover.cells.get(key) else {
                continue;
            };
            for (all, instances) in cover.visible.iter_mut().zip(&cell.instances) {
                let take = instances.len().min(left);
                all.extend_from_slice(&instances[..take]);
                left -= take;
            }
        }
        cover.shown = shown;
    }

    fn ensure_ground_cover_assets(&mut self) -> bool {
        if self.worldgen.ground_cover.layer.is_none() {
            match self
                .texture_array
                .pack(&self.vulkan, &[255, 255, 255, 255], 1, 1)
            {
                Ok(layer) if layer != TextureArray::fallback_layer() => {
                    self.worldgen.ground_cover.layer = Some(layer);
                }
                _ => {
                    log::warn!("[worldgen] sin capa de textura para la cobertura del suelo");
                    self.worldgen.ground_cover.density = 0.0;
                    return false;
                }
            }
        }
        if self.worldgen.ground_cover.meshes.is_none() {
            let gpu = &self.vulkan;
            let meshes = cover_meshes().map(|(vertices, indices): (Vec<Vertex>, Vec<u32>)| {
                crate::engine3d::mesh::upload(gpu, &vertices, &indices, "ground-cover", None)
            });
            self.worldgen.ground_cover.meshes = Some(meshes);
        }
        true
    }

    /// Mallas de terreno que pasan bajo una celda.
    fn ground_cover_patches(&self, cell: (i32, i32)) -> Vec<SurfacePatch<'_>> {
        let low = Vec2::new(cell.0 as f32, cell.1 as f32) * CELL_M;
        let offset = self.worldgen.scene_offset;
        self.worldgen
            .spawned
            .iter()
            .filter_map(|(key, chunk)| {
                let aabb = self
                    .world
                    .get::<crate::engine3d::ecs::MeshLocalAabb>(chunk.entity_id)?;
                let min = aabb.min + offset;
                let max = aabb.max + offset;
                if max.x < low.x
                    || max.z < low.y
                    || min.x > low.x + CELL_M
                    || min.z > low.y + CELL_M
                {
                    return None;
                }
                let mesh = self.meshes.get(chunk.mesh_idx?)?;
                Some(SurfacePatch {
                    positions: &mesh.rt_positions,
                    uvs: &mesh.rt_uvs,
                    indices: &mesh.rt_indices,
                    offset,
                    weights: self
                        .worldgen
                        .ground_cover
                        .weights
                        .get(&(key.0, key.2))
                        .map(|weights| &weights[..]),
                })
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "ground_cover_tests.rs"]
mod tests;
