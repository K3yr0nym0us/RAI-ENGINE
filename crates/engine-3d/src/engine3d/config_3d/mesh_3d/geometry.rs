use crate::engine3d::mesh::{Mesh, Vertex, upload};

use super::types::GltfRawPrim;

pub fn vertex_local_bounds(vertices: &[Vertex]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in vertices {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    (min, max)
}

/// Estima hacia dónde "mira" la malla en XZ (tras centrar/normalizar).
pub fn estimate_mesh_forward_xz(vertices: &[Vertex]) -> glam::Vec2 {
    if vertices.is_empty() {
        return glam::Vec2::new(0.0, 1.0);
    }
    let positions: Vec<[f32; 3]> = vertices.iter().map(|v| v.position).collect();
    estimate_forward_xz_from_positions(&positions)
}

/// Estima forward en XZ desde posiciones (compartido con `model_asset` torso).
pub fn estimate_forward_xz_from_positions(positions: &[[f32; 3]]) -> glam::Vec2 {
    if positions.is_empty() {
        return glam::Vec2::new(0.0, 1.0);
    }
    let mut pos_z = 0.0f32;
    let mut neg_z = 0.0f32;
    let mut pos_x = 0.0f32;
    let mut neg_x = 0.0f32;
    for p in positions {
        if p[2] > 0.0 {
            pos_z += p[2];
        } else {
            neg_z += -p[2];
        }
        if p[0] > 0.0 {
            pos_x += p[0];
        } else {
            neg_x += -p[0];
        }
    }
    let mut weights = [pos_z, neg_z, pos_x, neg_x];
    weights.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let primary = weights[0];
    let secondary = weights[1].max(1e-8);
    if primary < secondary * 1.08 {
        return glam::Vec2::new(0.0, 1.0);
    }
    if pos_z.max(neg_z) >= pos_x.max(neg_x) {
        if pos_z >= neg_z {
            glam::Vec2::new(0.0, 1.0)
        } else {
            glam::Vec2::new(0.0, -1.0)
        }
    } else if pos_x >= neg_x {
        glam::Vec2::new(1.0, 0.0)
    } else {
        glam::Vec2::new(-1.0, 0.0)
    }
}

/// Combina forward de metadata del nodo con estimación geométrica (glTF/GLB).
pub fn resolve_mesh_forward_xz(meta: glam::Vec2, geometry_est: glam::Vec2) -> glam::Vec2 {
    let dot = meta.dot(geometry_est);
    if dot < -0.5 {
        return geometry_est;
    }
    if dot < 0.35 {
        return geometry_est;
    }
    meta
}

fn upright_candidates() -> [glam::Quat; 6] {
    use glam::Quat;
    use std::f32::consts::FRAC_PI_2;
    [
        Quat::IDENTITY,
        Quat::from_rotation_x(-FRAC_PI_2),
        Quat::from_rotation_x(FRAC_PI_2),
        Quat::from_rotation_z(-FRAC_PI_2),
        Quat::from_rotation_z(FRAC_PI_2),
        Quat::from_rotation_y(std::f32::consts::PI),
    ]
}

pub fn aabb_y_extent_score(min: [f32; 3], max: [f32; 3]) -> f32 {
    let sy = (max[1] - min[1]).max(1e-8);
    let sx = max[0] - min[0];
    let sz = max[2] - min[2];
    sy / sx.max(sz).max(1e-8)
}

fn upright_candidate_score(
    min: [f32; 3],
    max: [f32; 3],
    sample_points: &[glam::Vec3],
    cand: glam::Quat,
) -> f32 {
    let mat = glam::Mat4::from_quat(cand);
    let (tmin, tmax) = transform_aabb_corners_for_play(min, max, mat);
    let y_score = aabb_y_extent_score(tmin, tmax);
    if sample_points.is_empty() {
        return y_score;
    }
    let mid_y = (tmax[1] + tmin[1]) * 0.5;
    let avg_y = sample_points
        .iter()
        .map(|p| mat.transform_point3(*p).y)
        .sum::<f32>()
        / sample_points.len() as f32;
    let feet_bonus = if avg_y < mid_y { 0.1 } else { 0.0 };
    y_score + feet_bonus
}

/// AABB + centroide bajo (pies abajo) para desempatar �90� en rigs de terceros/GLB.
pub fn upright_quat_from_vertices_bounds(
    min: [f32; 3],
    max: [f32; 3],
    sample_points: &[glam::Vec3],
) -> glam::Quat {
    let mut best = glam::Quat::IDENTITY;
    let mut best_score = upright_candidate_score(min, max, sample_points, best);
    for cand in upright_candidates() {
        let score = upright_candidate_score(min, max, sample_points, cand);
        if score > best_score + 1e-4 {
            best_score = score;
            best = cand;
        }
    }
    best
}

/// Forward en XZ desde el eje -Z del nodo (convención glTF).
pub fn forward_xz_from_node_world(world: glam::Mat4) -> glam::Vec2 {
    use glam::Vec3;
    let dir = world.transform_vector3(-Vec3::Z);
    let xz = glam::Vec2::new(dir.x, dir.z);
    if xz.length_squared() < 1e-8 {
        glam::Vec2::new(0.0, 1.0)
    } else {
        xz.normalize()
    }
}

pub fn transform_aabb_corners_for_play(
    min: [f32; 3],
    max: [f32; 3],
    mat: glam::Mat4,
) -> ([f32; 3], [f32; 3]) {
    use glam::Vec3;
    let corners = [
        Vec3::new(min[0], min[1], min[2]),
        Vec3::new(max[0], min[1], min[2]),
        Vec3::new(min[0], max[1], min[2]),
        Vec3::new(max[0], max[1], min[2]),
        Vec3::new(min[0], min[1], max[2]),
        Vec3::new(max[0], min[1], max[2]),
        Vec3::new(min[0], max[1], max[2]),
        Vec3::new(max[0], max[1], max[2]),
    ];
    let mut out_min = [f32::MAX; 3];
    let mut out_max = [f32::MIN; 3];
    for c in corners {
        let p = mat.transform_point3(c);
        for i in 0..3 {
            out_min[i] = out_min[i].min(p[i]);
            out_max[i] = out_max[i].max(p[i]);
        }
    }
    (out_min, out_max)
}

pub(super) fn vertex_bounds(vertices: &[Vertex]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in vertices {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    (min, max)
}

pub(super) fn apply_quat_to_vertices(vertices: &mut [Vertex], q: glam::Quat) {
    use glam::{Mat3, Vec3};
    let m = Mat3::from_quat(q);
    for v in vertices.iter_mut() {
        let p = Vec3::from_array(v.position);
        let n = Vec3::from_array(v.normal);
        let t = Vec3::from_array([v.tangent[0], v.tangent[1], v.tangent[2]]);
        v.position = (m * p).to_array();
        let nn = (m * n).normalize_or_zero();
        if nn.length_squared() > 1e-8 {
            v.normal = nn.to_array();
        }
        let tn = (m * t).normalize_or_zero();
        if tn.length_squared() > 1e-8 {
            v.tangent = [tn.x, tn.y, tn.z, v.tangent[3]];
        }
    }
}

/// Factor y desplazamiento para normalizar un grupo de mallas por altura Y,
/// con los pies en Y=0 y el centro X/Z en el origen.
pub(in crate::engine3d::config_3d) fn uniform_height_feet_pivot(
    min: [f32; 3],
    max: [f32; 3],
    target_height: f32,
) -> (f32, [f32; 3]) {
    let height = (max[1] - min[1]).max(1e-5);
    let scale = (target_height / height).clamp(0.001, 50.0);
    let offset = [-(min[0] + max[0]) * 0.5, -min[1], -(min[2] + max[2]) * 0.5];
    (scale, offset)
}

/// Factor y desplazamiento centrando los tres ejes (mismo pivot que el cubo placeholder).
pub(in crate::engine3d::config_3d) fn uniform_height_centered(
    min: [f32; 3],
    max: [f32; 3],
    target_height: f32,
) -> (f32, [f32; 3]) {
    let height = (max[1] - min[1]).max(1e-5);
    let scale = (target_height / height).clamp(0.001, 50.0);
    let offset = [
        -(min[0] + max[0]) * 0.5,
        -(min[1] + max[1]) * 0.5,
        -(min[2] + max[2]) * 0.5,
    ];
    (scale, offset)
}

/// Bounds del conjunto de mallas como si fuera un solo modelo.
fn prims_group_bounds(prims: &[GltfRawPrim]) -> Option<([f32; 3], [f32; 3])> {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut any = false;
    for part in prims {
        if part.vertices.is_empty() {
            continue;
        }
        let (part_min, part_max) = vertex_bounds(&part.vertices);
        for i in 0..3 {
            min[i] = min[i].min(part_min[i]);
            max[i] = max[i].max(part_max[i]);
        }
        any = true;
    }
    any.then_some((min, max))
}

fn apply_uniform_transform(vertices: &mut [Vertex], scale: f32, offset: [f32; 3]) {
    let offset = glam::Vec3::from_array(offset);
    for v in vertices.iter_mut() {
        let p = glam::Vec3::from_array(v.position) + offset;
        v.position = (p * scale).to_array();
    }
}

/// Normaliza todas las mallas con el MISMO factor y pivote (altura global, pies
/// en Y=0, centro X/Z global). Necesario para personajes con varias mallas/skins:
/// escalar cada parte a 1.7 m por su cuenta las deja desproporcionadas entre sí.
pub(super) fn normalize_prims_height_feet_pivot(prims: &mut [GltfRawPrim], target_height: f32) {
    let Some((min, max)) = prims_group_bounds(prims) else {
        return;
    };
    let (scale, offset) = uniform_height_feet_pivot(min, max, target_height);
    for part in prims.iter_mut() {
        apply_uniform_transform(&mut part.vertices, scale, offset);
    }
}

/// Igual que [`normalize_prims_height_feet_pivot`] pero centrada en los tres ejes.
pub(super) fn normalize_prims_centered_height(prims: &mut [GltfRawPrim], target_height: f32) {
    let Some((min, max)) = prims_group_bounds(prims) else {
        return;
    };
    let (scale, offset) = uniform_height_centered(min, max, target_height);
    for part in prims.iter_mut() {
        apply_uniform_transform(&mut part.vertices, scale, offset);
    }
}

/// Escala por altura Y y deja los pies en Y=0; centra solo en X/Z (colocación en suelo).
pub fn normalize_vertices_height_feet_pivot(vertices: &mut [Vertex], target_height: f32) {
    if vertices.is_empty() {
        return;
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in vertices.iter() {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    let height = (max[1] - min[1]).max(1e-5);
    let scale = (target_height / height).clamp(0.001, 50.0);
    let cx = (min[0] + max[0]) * 0.5;
    let min_y = min[1];
    let cz = (min[2] + max[2]) * 0.5;
    for v in vertices.iter_mut() {
        v.position[0] = (v.position[0] - cx) * scale;
        v.position[1] = (v.position[1] - min_y) * scale;
        v.position[2] = (v.position[2] - cz) * scale;
    }
}

/// Centra la malla en el origen y escala a `target_height` en Y (mismo pivot que el cubo placeholder).
/// Asegura pies en Y=0 y centro XZ en origen (pivote = `Transform.position`).
pub fn recenter_vertices_to_local_feet(vertices: &mut [Vertex]) {
    if vertices.is_empty() {
        return;
    }
    let (min, max) = vertex_local_bounds(vertices);
    let shift = glam::Vec3::new((min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5);
    if shift.length_squared() < 1e-8 {
        return;
    }
    for v in vertices.iter_mut() {
        let p = glam::Vec3::from_array(v.position) - shift;
        v.position = p.to_array();
    }
}

/// Extensión del plano en X/Z en espacio local (antes de `Transform.scale`).
pub const GROUND_PLANE_MESH_EXTENT: f32 = 40.0;

/// Baldosas de 8px en la textura checker 128�128  16 cuadros por unidad UV.
pub const GROUND_CHECKER_TILES_PER_UV: f32 = 16.0;

/// UV del suelo para que cada baldosín del checker mida `cell_size` metros en mundo
/// (tras `sync_ground_plane_to_world_bounds`: escala = límites / `GROUND_PLANE_MESH_EXTENT`).
pub fn create_ground_plane(
    gpu: &crate::engine3d::vulkan::SharedGpu,
    world_width: f32,
    world_depth: f32,
    cell_size: f32,
) -> Mesh {
    const SEGMENTS: u32 = 20;
    const SIZE: f32 = GROUND_PLANE_MESH_EXTENT;

    let half = SIZE / 2.0;
    let step = SIZE / SEGMENTS as f32;
    let cell = cell_size.max(0.05);
    let tiles = GROUND_CHECKER_TILES_PER_UV;

    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for z in 0..=SEGMENTS {
        for x in 0..=SEGMENTS {
            let px = -half + x as f32 * step;
            let pz = -half + z as f32 * step;
            let u = (px + half) / SIZE * world_width / cell / tiles;
            let v = (pz + half) / SIZE * world_depth / cell / tiles;
            vertices.push(Vertex {
                position: [px, 0.0, pz],
                normal: [0.0, 1.0, 0.0],
                uv: [u, v],
                tangent: [1.0, 0.0, 0.0, 1.0],
            });
        }
    }

    let stride = SEGMENTS + 1;
    let mut rt_indices: Vec<u32> = Vec::new();
    for z in 0..SEGMENTS {
        for x in 0..SEGMENTS {
            let tl = z * stride + x;
            let tr = tl + 1;
            let bl = tl + stride;
            let br = bl + 1;
            indices.extend_from_slice(&[tl, bl, tr, tr, bl, br]);
            // Cara opuesta: visible desde arriba (FPS) y desde abajo sin depender del cull global.
            indices.extend_from_slice(&[tl, tr, bl, tr, br, bl]);
            // RT: solo cara superior (normal +Y) para evitar hits duplicados.
            rt_indices.extend_from_slice(&[tl, bl, tr, tr, bl, br]);
        }
    }

    upload(gpu, &vertices, &indices, "ground-plane", Some(&rt_indices))
}
