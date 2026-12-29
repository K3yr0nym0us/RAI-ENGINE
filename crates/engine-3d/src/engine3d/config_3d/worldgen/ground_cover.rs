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

use super::ground_cover_branches::{self, BRANCH_MODEL, BRANCH_SHAPES};
use super::ground_cover_lod::{BRANCH_FAR, CellLod, LOD_MESHES, cell_distance};
use super::ground_cover_meshes::{TONES, TUFT_TEXTURE_SIDE, cover_meshes, tuft_texture};
use super::ground_cover_textures::{DETAIL_SIDE, STONE_MEAN, blade_normals, stone_textures};

/// Lado de una celda (metros).
pub(super) const CELL_M: f32 = 8.0;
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
/// Rama seca (modelo del plugin); las demás formas van al final.
pub(super) const ROOT: usize = 3;
/// Formas de piedrecita. La primera usa el hueco `PEBBLE`; las demás van tras
/// los tipos, una malla instanciada por forma.
pub(super) const PEBBLE_SHAPES: usize = 8;
/// Las primeras formas son cantos desgastados; el resto, fragmentos angulosos.
pub(super) const ROUNDED_SHAPES: usize = 4;
/// Parte de su probabilidad que conservan las piedrecitas (un 15 % menos).
const PEBBLE_KEEP: f32 = 0.85;
/// Lado de la rejilla de grupos de piedras (m) y parte de casillas con grupo.
const STONE_GRID_M: f32 = 3.5;
const STONE_GROUP_SHARE: f32 = 0.3;
const STONE_MAX_CHANCE: f32 = 0.6;
/// Formas de mata. La primera usa el hueco `TUFT`; las demás van al final.
pub(super) const TUFT_SHAPES: usize = 5;
/// Primer hueco de las formas de mata añadidas.
pub(super) const TUFT_EXTRA: usize = KINDS + PEBBLE_SHAPES - 1;
/// Primer hueco de las formas de rama seca añadidas.
pub(super) const BRANCH_EXTRA: usize = TUFT_EXTRA + TUFT_SHAPES - 1;
pub(super) const MESHES: usize = BRANCH_EXTRA + BRANCH_SHAPES - 1;
/// Reparto acumulado de las formas de mata: común, tupida, corta, alta y seca.
const TUFT_SHARES: [f32; TUFT_SHAPES] = [0.35, 0.47, 0.70, 0.85, 1.0];
/// Peso del bioma desierto desde el que no hay matas ni piedrecitas.
const DESERT_BARE_WEIGHT: f32 = 0.25;

/// Pesos de material de un punto: pradera, roca, arena, nieve y bosque.
type Weights = [u8; 5];

/// Trozo de malla de terreno sobre el que colocar.
pub(super) struct SurfacePatch<'a> {
    pub positions: &'a [[f32; 3]],
    pub uvs: &'a [[f32; 2]],
    pub indices: &'a [u32],
    pub offset: Vec3,
    pub weights: Option<&'a [Weights]>,
    /// El bioma dominante de la columna es el desierto.
    pub desert_column: bool,
}

#[derive(Default)]
struct Cell {
    instances: [Vec<InstanceData>; MESHES],
    height: f32,
    lod: CellLod,
    /// La malla cambió: se sigue dibujando hasta rehacerla.
    stale: bool,
}

#[derive(Default)]
pub struct GroundCover {
    /// `0` = desactivada; `1` = normal.
    density: f32,
    meshes: Option<[Mesh; LOD_MESHES]>,
    /// Capa blanca del array: el color lo pone cada instancia.
    layer: Option<u32>,
    /// Capas de detalle: color y normales de las briznas y de la piedra.
    detail: Option<[u32; 4]>,
    /// Capas de color y normales de las ramas secas; None sin su modelo.
    branches: Option<[u32; 2]>,
    weights: HashMap<(i32, i32), Box<[Weights]>>,
    cells: HashMap<(i32, i32), Cell>,
    /// Celdas dibujadas y las instancias ya juntas por tipo.
    shown: Vec<(i32, i32)>,
    visible: [Vec<InstanceData>; LOD_MESHES],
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
        // Al volver a pantalla cada celda toma su nivel, sin fundido.
        self.cells
            .values_mut()
            .for_each(|cell| cell.lod = CellLod::default());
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
pub(super) fn hash01(cell: (i32, i32), point: usize, salt: u32) -> f32 {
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

/// Si el punto es del bioma desierto. La arena solo sale de ese bioma, y roca y
/// lodo la tapan igual que a pradera y bosque: su parte entre los tres es el
/// peso del bioma. Donde no queda ninguno decide el bioma de la columna.
fn is_desert(weights: Weights, desert_column: bool) -> bool {
    let [grass, _, sand, _, forest] = weights.map(f32::from);
    let flat = grass + sand + forest;
    if flat <= 0.0 {
        desert_column
    } else {
        sand > flat * DESERT_BARE_WEIGHT
    }
}

/// Multiplica la probabilidad de piedrecita: alta dentro de los grupos (uno
/// por cada pocas casillas, de tamaño variable) y casi nula fuera.
fn stone_factor(point: Vec2) -> f32 {
    let home = (point / STONE_GRID_M).floor().as_ivec2();
    let inside = (-1..=1).any(|dx| {
        (-1..=1).any(|dz| {
            let key = (home.x + dx, home.y + dz);
            if hash01(key, 0, 40) >= STONE_GROUP_SHARE {
                return false;
            }
            let jitter = Vec2::new(hash01(key, 0, 41), hash01(key, 0, 42));
            let center = (Vec2::new(key.0 as f32, key.1 as f32) + jitter) * STONE_GRID_M;
            point.distance(center) < 0.45 + 0.7 * hash01(key, 0, 43)
        })
    });
    if inside { 6.0 } else { 0.25 }
}

/// Qué crece en un punto, según su material. `roll` en `[0, 1)`.
fn pick_kind(
    weights: Weights,
    desert_column: bool,
    density: f32,
    clump: f32,
    stones: f32,
    roll: f32,
) -> Option<usize> {
    let [grass, rock, sand, snow, forest] = weights.map(|w| f32::from(w) / 255.0);
    let soil = (1.0 - grass - rock - sand - snow - forest).max(0.0);
    // El desierto no tiene matas de hierba ni piedrecitas.
    let desert = is_desert(weights, desert_column);
    let tuft = if desert {
        0.0
    } else {
        (grass * 0.75 + forest * 0.3) * clump
    };
    let pebble = if desert {
        0.0
    } else {
        let ground = grass * 0.015 + rock * 0.14 + soil * 0.09 + forest * 0.02;
        (ground * stones).min(STONE_MAX_CHANCE)
    };
    let chances = [
        (TUFT, tuft),
        (PEBBLE, pebble),
        (TWIG, forest * 0.08 + grass * 0.005),
        (ROOT, forest * 0.03),
    ];
    let mut reached = 0.0;
    for (kind, chance) in chances {
        let start = reached;
        reached += chance * density;
        if roll < reached {
            // Se recorta dentro del tramo para no desplazar ramas.
            let thinned = kind == PEBBLE && roll >= start + (reached - start) * PEBBLE_KEEP;
            return (!thinned).then_some(kind);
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
        TUFT => {
            let width = 0.12 + 0.16 * size + 0.04 * forest;
            let height = width * (0.85 + 0.3 * hash01(cell, point, 7));
            let tilt = Quat::from_rotation_x((hash01(cell, point, 10) - 0.5) * 0.3)
                * Quat::from_rotation_z((hash01(cell, point, 11) - 0.5) * 0.3);
            (tilt * yaw, Vec3::new(width, height, width), -0.02)
        }
        PEBBLE => {
            let radius = 0.015 + 0.105 * size * size;
            let stretch = Vec3::new(
                0.75 + 0.5 * hash01(cell, point, 6),
                0.7 + 0.5 * hash01(cell, point, 7),
                0.75 + 0.5 * hash01(cell, point, 8),
            );
            let tilt = Quat::from_rotation_x((hash01(cell, point, 10) - 0.5) * 0.3)
                * Quat::from_rotation_z((hash01(cell, point, 11) - 0.5) * 0.3);
            (lean * tilt * yaw, stretch * radius, -radius * 0.25)
        }
        TWIG => (lean * yaw, Vec3::splat(0.2 + 0.3 * size), 0.012),
        // Largo en metros de la rama seca.
        _ => (lean * yaw, Vec3::splat(0.45 + 0.5 * size), -0.01),
    };
    Mat4::from_scale_rotation_translation(scale, rotation, at + Vec3::Y * lift)
}

fn tint(kind: usize, forest: f32, shade: f32, hue: f32) -> [f32; 4] {
    // Gris, pizarra, pardo, ocre y claro.
    const STONES: [Vec3; 5] = [
        Vec3::new(0.34, 0.33, 0.31),
        Vec3::new(0.23, 0.23, 0.25),
        Vec3::new(0.29, 0.21, 0.14),
        Vec3::new(0.42, 0.31, 0.16),
        Vec3::new(0.46, 0.43, 0.37),
    ];
    let color = match kind {
        // El color lo pone la textura; aquí solo varía cada mata.
        TUFT => {
            let shaded = Vec3::ONE.lerp(Vec3::new(0.6, 0.68, 0.8), forest.min(1.0));
            let dried = Vec3::ONE.lerp(Vec3::new(1.4, 1.1, 0.7), (hue - 0.7).max(0.0) * 3.0);
            shaded * dried * (0.8 + 0.4 * shade)
        }
        PEBBLE => {
            STONES[(hue * STONES.len() as f32) as usize % STONES.len()] * (0.75 + 0.5 * shade)
        }
        TWIG => Vec3::new(0.2, 0.13, 0.07) * (0.7 + 0.6 * shade),
        // El color lo pone la textura del modelo.
        _ => Vec3::splat(0.75 + 0.35 * shade),
    };
    [color.x, color.y, color.z, 1.0]
}

/// Rellena una celda. Devuelve las instancias por tipo y la altura media.
fn build_cell(
    cell: (i32, i32),
    patches: &[SurfacePatch<'_>],
    density: f32,
    layer: u32,
) -> ([Vec<InstanceData>; MESHES], f32) {
    let step = CELL_M / POINTS_PER_SIDE as f32;
    let points: Vec<Vec2> = (0..POINTS_PER_SIDE * POINTS_PER_SIDE)
        .map(|i| {
            let grid = Vec2::new((i % POINTS_PER_SIDE) as f32, (i / POINTS_PER_SIDE) as f32);
            let jitter = Vec2::new(hash01(cell, i, 0), hash01(cell, i, 1)) * 0.9 + 0.05;
            Vec2::new(cell.0 as f32, cell.1 as f32) * CELL_M + (grid + jitter) * step
        })
        .collect();
    let mut instances: [Vec<InstanceData>; MESHES] = Default::default();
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
        let desert_column = patches[hit.patch].desert_column;
        let roll = hash01(cell, i, 2);
        let stones = stone_factor(points[i]);
        let Some(kind) = pick_kind(weights, desert_column, density, clump, stones, roll) else {
            continue;
        };
        let forest = f32::from(weights[4]) / 255.0;
        let at = Vec3::new(points[i].x, hit.height, points[i].y);
        let mut instance = InstanceData::new(place(cell, i, kind, at, hit, forest), 0.0, layer);
        let shape = ((hash01(cell, i, 12) * PEBBLE_SHAPES as f32) as usize).min(PEBBLE_SHAPES - 1);
        // Los cantos desgastados brillan algo más que los fragmentos.
        instance.flag_pad[3] = match kind {
            PEBBLE if shape < ROUNDED_SHAPES => 0.82 + 0.1 * hash01(cell, i, 15),
            PEBBLE => 0.9 + 0.08 * hash01(cell, i, 15),
            _ => 0.95,
        };
        instance.base_color_factor = tint(kind, forest, hash01(cell, i, 5), hash01(cell, i, 14));
        let pick = hash01(cell, i, 16);
        let tuft = TUFT_SHARES.iter().position(|&share| pick < share);
        let branch = (hash01(cell, i, 17) * BRANCH_SHAPES as f32) as usize % BRANCH_SHAPES;
        let mesh = match (kind, tuft) {
            (ROOT, _) if branch > 0 => BRANCH_EXTRA + branch - 1,
            (PEBBLE, _) if shape > 0 => KINDS + shape - 1,
            (TUFT, Some(tuft)) if tuft > 0 => TUFT_EXTRA + tuft - 1,
            _ => kind,
        };
        instances[mesh].push(instance);
    }
    (instances, total / count.max(1) as f32)
}

/// Textura y normales de matas, piedrecitas y ramas secas; las ramitas quedan
/// lisas. Sin el modelo, las ramas secas no se dibujan.
fn apply_detail(
    instances: &mut [Vec<InstanceData>; MESHES],
    detail: [u32; 4],
    branches: Option<[u32; 2]>,
) {
    let [blade, blade_normal, stone, stone_normal] = detail;
    for (slot, list) in instances.iter_mut().enumerate() {
        let (albedo, normal, gain) = if slot == ROOT || slot >= BRANCH_EXTRA {
            let Some([albedo, normal]) = branches else {
                list.clear();
                continue;
            };
            (albedo, normal, 1.0)
        } else if slot == TUFT || slot >= TUFT_EXTRA {
            (blade, blade_normal, 1.0)
        } else if slot == PEBBLE || slot >= KINDS {
            (stone, stone_normal, 1.0 / STONE_MEAN)
        } else {
            continue;
        };
        for instance in list {
            instance.tex_layer_pad[0] = albedo as f32;
            instance.material_maps[3] = normal as f32;
            // Sin tangentes en las mallas: el marco sale de las derivadas.
            instance.alpha_params[2] = 1.0;
            for channel in &mut instance.base_color_factor[..3] {
                *channel *= gain;
            }
        }
    }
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
            let (mut instances, height) = build_cell(key, &patches, cover.density, layer);
            if let Some(detail) = cover.detail {
                apply_detail(&mut instances, detail, cover.branches);
            }
            let previous = self.worldgen.ground_cover.cells.get(&key);
            let cell = Cell {
                lod: previous.map(|cell| cell.lod).unwrap_or_default(),
                instances,
                height,
                stale: false,
            };
            drop(patches);
            self.worldgen.ground_cover.cells.insert(key, cell);
            built += 1;
        }

        let (thresholds, levels) = self.lod_thresholds();
        let thresholds = &thresholds[..levels.min(2)];
        let now = std::time::Instant::now();
        let cover = &mut self.worldgen.ground_cover;
        // Las que salen del alcance siguen hasta terminar su fundido.
        cover
            .cells
            .retain(|key, cell| wanted.contains(key) || !cell.lod.gone(now));
        let ground = wanted
            .iter()
            .find_map(|key| cover.cells.get(key))
            .map(|cell| cell.height);
        if ground.is_some_and(|ground| eye.y - ground > MAX_EYE_HEIGHT_M) {
            cover.hide();
            return;
        }
        let mut leaving: Vec<(i32, i32)> = cover
            .cells
            .keys()
            .filter(|key| !wanted.contains(key))
            .copied()
            .collect();
        leaving.sort_unstable();
        let mut shown: Vec<(i32, i32)> = wanted
            .into_iter()
            .filter(|key| cover.cells.contains_key(key))
            .collect();
        let staying = shown.len();
        // Al final: son las primeras en caer si no caben.
        shown.extend(leaving);
        let mut changed = built > 0 || shown != cover.shown;
        for (index, key) in shown.iter().enumerate() {
            if let Some(cell) = cover.cells.get_mut(key) {
                let distance = cell_distance(*key, cell.height, eye);
                changed |= cell.lod.update(distance, thresholds, now, index < staying);
            }
        }
        if !changed {
            return;
        }
        cover.visible.iter_mut().for_each(Vec::clear);
        let mut left = MAX_INSTANCES;
        for key in &shown {
            let Some(cell) = cover.cells.get(key) else {
                continue;
            };
            cell.lod
                .append(&cell.instances, &mut cover.visible, &mut left);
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
        if self.worldgen.ground_cover.detail.is_none() {
            let [stone, stone_normal] = stone_textures();
            let textures = [
                (TUFT_TEXTURE_SIDE, tuft_texture()),
                (DETAIL_SIDE, blade_normals(TONES)),
                (DETAIL_SIDE, stone),
                (DETAIL_SIDE, stone_normal),
            ];
            let mut layers = [0; 4];
            for (slot, (side, rgba)) in layers.iter_mut().zip(textures) {
                match self.texture_array.pack(&self.vulkan, &rgba, side, side) {
                    Ok(layer) if layer != TextureArray::fallback_layer() => *slot = layer,
                    _ => {
                        log::warn!("[worldgen] sin capas de textura para la cobertura del suelo");
                        self.worldgen.ground_cover.density = 0.0;
                        return false;
                    }
                }
            }
            self.worldgen.ground_cover.detail = Some(layers);
        }
        if self.worldgen.ground_cover.meshes.is_none() {
            let mut geometry = cover_meshes();
            self.load_cover_branches(&mut geometry);
            let gpu = &self.vulkan;
            let meshes = geometry.map(|(vertices, indices): (Vec<Vertex>, Vec<u32>)| {
                crate::engine3d::mesh::upload(gpu, &vertices, &indices, "ground-cover", None)
            });
            self.worldgen.ground_cover.meshes = Some(meshes);
        }
        true
    }

    /// Pone las mallas y capas de las ramas secas, si el plugin trae el modelo.
    fn load_cover_branches(&mut self, geometry: &mut [(Vec<Vertex>, Vec<u32>); LOD_MESHES]) {
        let loaded = self
            .worldgen
            .library_path
            .as_deref()
            .and_then(|path| std::path::Path::new(path).parent())
            .ok_or_else(|| "sin carpeta del plugin".to_string())
            .and_then(|dir| ground_cover_branches::load(&dir.join(BRANCH_MODEL)))
            .and_then(|branches| {
                let mut layers = [0; 2];
                for (layer, texture) in layers.iter_mut().zip([&branches.albedo, &branches.normal])
                {
                    *layer = self
                        .texture_array
                        .pack(
                            &self.vulkan,
                            texture.effective_rgba(),
                            texture.width,
                            texture.height,
                        )
                        .ok()
                        .filter(|&layer| layer != TextureArray::fallback_layer())
                        .ok_or("sin capas de textura")?;
                }
                Ok((branches.shapes, layers))
            });
        self.worldgen.ground_cover.branches = match loaded {
            Ok((shapes, layers)) => {
                for (shape, [near, far]) in shapes.into_iter().enumerate() {
                    let slot = if shape == 0 {
                        ROOT
                    } else {
                        BRANCH_EXTRA + shape - 1
                    };
                    geometry[slot] = near;
                    geometry[BRANCH_FAR + shape] = far;
                }
                Some(layers)
            }
            Err(error) => {
                log::warn!("[worldgen] sin ramas secas en la cobertura: {error}");
                None
            }
        };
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
                let biome = self.worldgen.biome_columns.get(&(key.0, key.2));
                let desert_column = biome.is_some_and(|&biome| {
                    rai_plugin_api::worldgen::BIOME_NAMES.get(usize::from(biome)) == Some(&"desert")
                });
                Some(SurfacePatch {
                    desert_column,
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
