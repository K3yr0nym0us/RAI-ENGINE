//! BVH binario en CPU: respaldo por software del trazado de reflejos cuando el
//! adaptador no expone `VK_KHR_ray_tracing_pipeline`, o cuando el switch RT está
//! apagado pero el tier de reflejos sigue activo.
//!
//! Los triángulos llegan ya en espacio mundo y etiquetados con el slot de material
//! (índice en `RtMaterialGpu`). El layout GPU debe coincidir con `shaders/bvh/trace.comp`:
//!
//! ```text
//! BvhNode  = 48 B (bbox_min.xyz + pad, bbox_max.xyz + pad, left/tri_offset, right/tri_count, flags, pad)
//! Tri      = 96 B (v0, v1, v2, uv0, uv1, uv2; v0.w guarda el slot como bits de f32)
//! Material = 48 B (albedo, pbr, probe)
//! ```
//!
//! La construcción usa el crate `bvh` (SAH, partición en paralelo con rayon) y aquí se
//! convierte al layout plano que consume el shader, agrupando hojas hasta el tamaño que pide
//! el tier RT.

use bvh::{
    aabb::{Aabb, Bounded},
    bounding_hierarchy::{BHShape, BoundingHierarchy},
    bvh::{Bvh, BvhNode},
};
use glam::Vec3;
use nalgebra::Point3;

/// Cota de triángulos que se aceptan en el BVH software. Por encima se trunca con un
/// aviso: el fallback es para GPUs sin RT, donde un BVH mayor costaría más que el frame.
pub const MAX_RT_TRIANGLES: usize = 262_144;

/// Triángulos por hoja. Mantiene la pila del shader (`stack[32]`) holgada.
#[allow(dead_code)]
const LEAF_TRIANGLES: usize = 4;

/// Pieza skinned lista para el trazado por hardware: el BLAS se construye desde el buffer de
/// posiciones locales ya poseadas de `State::rt_skinned_vertices`, y la instancia aplica el
/// `transform` de la entidad.
///
/// `material_slot` es el índice en la lista de `RtMaterialGpu` y tiene que coincidir con el orden
/// de `build_skinned_trace`: por eso ambos recorridos usan la lista ordenada de
/// `collect_skinned_trace_targets`, no el orden de iteración de un `HashMap`.
#[derive(Clone, Copy, Debug)]
pub struct SkinnedRtInstance {
    /// Índice en `State::skinned_gpu_meshes` (único por entidad y pieza).
    pub gpu_mesh_idx: usize,
    /// Transform 3x4 fila-major que espera el TLAS.
    pub transform: [f32; 12],
    /// Posiciones locales poseídas de esta pieza (stride 12 B).
    pub vertex_count: u32,
    /// Índice dentro de `State::rt_skinned_materials`.
    pub material_slot: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct RtTriangle {
    pub v0: Vec3,
    pub v1: Vec3,
    pub v2: Vec3,
    pub uv0: [f32; 2],
    pub uv1: [f32; 2],
    pub uv2: [f32; 2],
    /// Índice en `RtMaterialGpu`; el shader lo lee de `v0.w`.
    pub material_slot: u32,
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RtTriangleGpu {
    pub v0: [f32; 4],
    pub v1: [f32; 4],
    pub v2: [f32; 4],
    pub uv0: [f32; 4],
    pub uv1: [f32; 4],
    pub uv2: [f32; 4],
}

impl From<RtTriangle> for RtTriangleGpu {
    fn from(t: RtTriangle) -> Self {
        Self {
            v0: [t.v0.x, t.v0.y, t.v0.z, f32::from_bits(t.material_slot)],
            v1: [t.v1.x, t.v1.y, t.v1.z, 0.0],
            v2: [t.v2.x, t.v2.y, t.v2.z, 0.0],
            uv0: [t.uv0[0], t.uv0[1], 0.0, 0.0],
            uv1: [t.uv1[0], t.uv1[1], 0.0, 0.0],
            uv2: [t.uv2[0], t.uv2[1], 0.0, 0.0],
        }
    }
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BvhNodeGpu {
    pub bbox_min: [f32; 4],
    pub bbox_max: [f32; 4],
    pub left_or_tri_offset: u32,
    pub right_or_tri_count: u32,
    /// 0 = nodo interno, 1 = hoja.
    pub flags: u32,
    pub _pad: u32,
}

/// Material por instancia. Coincide con `struct Material` de `trace.comp` y `primary.rchit`.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RtMaterialGpu {
    /// rgb = albedo; w = bits de flags (bit 0 = dieléctrico).
    pub albedo: [f32; 4],
    /// x = roughness, y = metallic, z = ior, w = tex_idx.
    pub pbr: [f32; 4],
    /// x = probe layer (-1 = automático).
    pub probe: [f32; 4],
}

/// Resultado listo para subir a la GPU.
#[derive(Clone, Debug, Default)]
pub struct RtSceneBlob {
    pub nodes: Vec<u8>,
    pub node_count: u32,
    pub tris: Vec<u8>,
    pub tri_count: u32,
    pub materials: Vec<u8>,
    pub material_count: u32,
}

impl RtSceneBlob {
    pub fn from_parts(
        nodes: &[BvhNodeGpu],
        tris: &[RtTriangleGpu],
        materials: &[RtMaterialGpu],
    ) -> Self {
        Self {
            nodes: bytemuck::cast_slice(nodes).to_vec(),
            node_count: nodes.len() as u32,
            tris: bytemuck::cast_slice(tris).to_vec(),
            tri_count: tris.len() as u32,
            materials: bytemuck::cast_slice(materials).to_vec(),
            material_count: materials.len() as u32,
        }
    }
}

/// Profundidad máxima del BVH software. El shader reserva `stack[32]` y deja de apilar hijos
/// cuando `sp` llega a 30, así que un nodo a profundidad 31 o mayor quedaría inalcanzable.
const MAX_BVH_DEPTH: usize = 31;

/// Forma mínima que necesita el constructor SAH del crate `bvh`: su AABB y el índice de nodo
/// que el constructor escribe (no se usa para el layout final).
#[derive(Clone, Copy)]
struct SahShape {
    aabb: Aabb<f32, 3>,
    node_index: usize,
}

impl Bounded<f32, 3> for SahShape {
    fn aabb(&self) -> Aabb<f32, 3> {
        self.aabb
    }
}

impl BHShape<f32, 3> for SahShape {
    fn set_bh_node_index(&mut self, index: usize) {
        self.node_index = index;
    }

    fn bh_node_index(&self) -> usize {
        self.node_index
    }
}

fn triangle_aabb(triangle: &RtTriangle) -> Aabb<f32, 3> {
    let min = triangle.v0.min(triangle.v1).min(triangle.v2);
    let max = triangle.v0.max(triangle.v1).max(triangle.v2);
    Aabb::with_bounds(
        Point3::new(min.x, min.y, min.z),
        Point3::new(max.x, max.y, max.z),
    )
}

/// Profundidad máxima (en nodos, raíz = 1) del árbol del crate.
fn bvh_depth(nodes: &[BvhNode<f32, 3>]) -> usize {
    let mut max_depth = 0;
    let mut stack = vec![(0usize, 1usize)];
    while let Some((index, depth)) = stack.pop() {
        max_depth = max_depth.max(depth);
        if let BvhNode::Node {
            child_l_index,
            child_r_index,
            ..
        } = nodes[index]
        {
            stack.push((child_l_index, depth + 1));
            stack.push((child_r_index, depth + 1));
        }
    }
    max_depth
}

/// Triángulos bajo cada nodo. Los hijos siempre tienen índice mayor que el padre en el
/// layout del crate, así que un recorrido inverso basta.
fn shape_counts(nodes: &[BvhNode<f32, 3>]) -> Vec<u32> {
    let mut counts = vec![0u32; nodes.len()];
    for (index, node) in nodes.iter().enumerate().rev() {
        counts[index] = match *node {
            BvhNode::Leaf { .. } => 1,
            BvhNode::Node {
                child_l_index,
                child_r_index,
                ..
            } => counts[child_l_index] + counts[child_r_index],
        };
    }
    counts
}

fn push_subtree_triangles(
    source: &[BvhNode<f32, 3>],
    triangles: &[RtTriangle],
    ordered: &mut Vec<RtTriangle>,
    index: usize,
) {
    match source[index] {
        BvhNode::Leaf { shape_index, .. } => ordered.push(triangles[shape_index]),
        BvhNode::Node {
            child_l_index,
            child_r_index,
            ..
        } => {
            push_subtree_triangles(source, triangles, ordered, child_l_index);
            push_subtree_triangles(source, triangles, ordered, child_r_index);
        }
    }
}

fn gpu_node(aabb: Aabb<f32, 3>, first: u32, second: u32, leaf: bool) -> BvhNodeGpu {
    BvhNodeGpu {
        bbox_min: [aabb.min.x, aabb.min.y, aabb.min.z, 0.0],
        bbox_max: [aabb.max.x, aabb.max.y, aabb.max.z, 0.0],
        left_or_tri_offset: first,
        right_or_tri_count: second,
        flags: u32::from(leaf),
        _pad: 0,
    }
}

/// Convierte el árbol del crate al layout plano del shader. Un subárbol con
/// `counts[index] <= leaf_triangles` se emite como una sola hoja con su rango contiguo de
/// triángulos; el resto se emite nodo a nodo.
fn convert_sah_node(
    source: &[BvhNode<f32, 3>],
    counts: &[u32],
    shapes: &[SahShape],
    triangles: &[RtTriangle],
    leaf_triangles: u32,
    nodes: &mut Vec<BvhNodeGpu>,
    ordered: &mut Vec<RtTriangle>,
    index: usize,
) -> u32 {
    let gpu_index = nodes.len() as u32;
    let node = source[index];
    if counts[index] <= leaf_triangles || matches!(node, BvhNode::Leaf { .. }) {
        let start = ordered.len() as u32;
        push_subtree_triangles(source, triangles, ordered, index);
        let count = ordered.len() as u32 - start;
        nodes.push(gpu_node(node.get_node_aabb(shapes), start, count, true));
        return gpu_index;
    }

    let BvhNode::Node {
        child_l_index,
        child_l_aabb,
        child_r_index,
        child_r_aabb,
        ..
    } = node
    else {
        unreachable!("las hojas se resuelven arriba");
    };

    // El padre se reserva antes de los hijos para que sus índices sean siempre mayores.
    nodes.push(BvhNodeGpu::default());
    let left = convert_sah_node(
        source,
        counts,
        shapes,
        triangles,
        leaf_triangles,
        nodes,
        ordered,
        child_l_index,
    );
    let right = convert_sah_node(
        source,
        counts,
        shapes,
        triangles,
        leaf_triangles,
        nodes,
        ordered,
        child_r_index,
    );
    nodes[gpu_index as usize] = gpu_node(child_l_aabb.join(&child_r_aabb), left, right, false);
    gpu_index
}

/// Construye el BVH software con SAH (crate `bvh`) y lo convierte al layout plano del shader.
///
/// Devuelve nodos y triángulos reordenados de forma que cada hoja referencia un rango
/// contiguo `[left_or_tri_offset, left_or_tri_offset + right_or_tri_count)`. Menos triángulos
/// por hoja dan un árbol más profundo y rápido de recorrer (tiers Altos); más, uno más barato
/// de construir.
pub fn build_bvh_with_quality(
    mut triangles: Vec<RtTriangle>,
    leaf_triangles: usize,
) -> (Vec<BvhNodeGpu>, Vec<RtTriangleGpu>) {
    if triangles.is_empty() {
        let node = BvhNodeGpu {
            flags: 1,
            ..BvhNodeGpu::default()
        };
        return (vec![node], Vec::new());
    }
    if triangles.len() > MAX_RT_TRIANGLES {
        log::warn!(
            "[RT] BVH software truncado: {} > {MAX_RT_TRIANGLES} triángulos",
            triangles.len()
        );
        triangles.truncate(MAX_RT_TRIANGLES);
    }

    let leaf_triangles = leaf_triangles.max(1) as u32;
    let mut shapes: Vec<SahShape> = triangles
        .iter()
        .map(|triangle| SahShape {
            aabb: triangle_aabb(triangle),
            node_index: 0,
        })
        .collect();
    let sah: Bvh<f32, 3> = Bvh::build_par(&mut shapes);

    // El shader descarta hijos a profundidad 31: el SAH puede desbalancear escenas con
    // outliers, así que en ese caso se usa el árbol balanceado por mediana.
    let depth = bvh_depth(&sah.nodes);
    if depth >= MAX_BVH_DEPTH {
        log::warn!(
            "[RT] BVH SAH con profundidad {depth} no cabe en la pila del shader; usando el BVH por mediana"
        );
        return build_median_bvh(triangles, leaf_triangles as usize);
    }

    let counts = shape_counts(&sah.nodes);
    let mut nodes = Vec::with_capacity(sah.nodes.len());
    let mut ordered = Vec::with_capacity(triangles.len());
    convert_sah_node(
        &sah.nodes,
        &counts,
        &shapes,
        &triangles,
        leaf_triangles,
        &mut nodes,
        &mut ordered,
        0,
    );

    let gpu_tris: Vec<RtTriangleGpu> = ordered.into_iter().map(RtTriangleGpu::from).collect();
    (nodes, gpu_tris)
}

#[derive(Clone, Copy)]
struct BuildNode {
    bbox_min: Vec3,
    bbox_max: Vec3,
    left: u32,
    right: u32,
    tri_start: u32,
    tri_count: u32,
    leaf: bool,
}

fn bbox_of(triangles: &[RtTriangle], order: &[usize]) -> (Vec3, Vec3) {
    let mut bb_min = Vec3::splat(f32::INFINITY);
    let mut bb_max = Vec3::splat(f32::NEG_INFINITY);
    for &ti in order {
        let t = triangles[ti];
        let mn = t.v0.min(t.v1).min(t.v2);
        let mx = t.v0.max(t.v1).max(t.v2);
        bb_min = bb_min.min(mn);
        bb_max = bb_max.max(mx);
    }
    (bb_min, bb_max)
}

fn longest_axis(min: Vec3, max: Vec3) -> usize {
    let extent = max - min;
    if extent.x >= extent.y && extent.x >= extent.z {
        0
    } else if extent.y >= extent.z {
        1
    } else {
        2
    }
}

/// Constructor de respaldo: BVH binario balanceado por la mediana del centroide.
///
/// Acota la profundidad a `ceil(log2(n))`, así que siempre cabe en la pila del shader. Se usa
/// solo si el árbol SAH del crate `bvh` resulta más profundo de lo que admite `stack[32]`.
/// Espera triángulos ya truncados a `MAX_RT_TRIANGLES` y una lista no vacía.
fn build_median_bvh(
    triangles: Vec<RtTriangle>,
    leaf_triangles: usize,
) -> (Vec<BvhNodeGpu>, Vec<RtTriangleGpu>) {
    let centroids: Vec<Vec3> = triangles
        .iter()
        .map(|t| (t.v0.min(t.v1).min(t.v2) + t.v0.max(t.v1).max(t.v2)) * 0.5)
        .collect();

    let mut nodes: Vec<BuildNode> = Vec::with_capacity(triangles.len().saturating_mul(2));
    let mut ordered: Vec<RtTriangle> = Vec::with_capacity(triangles.len());
    let mut order: Vec<usize> = (0..triangles.len()).collect();

    fn recurse(
        nodes: &mut Vec<BuildNode>,
        ordered: &mut Vec<RtTriangle>,
        triangles: &[RtTriangle],
        centroids: &[Vec3],
        order: &mut [usize],
        leaf_triangles: usize,
    ) -> u32 {
        let node_index = nodes.len() as u32;
        let (bb_min, bb_max) = bbox_of(triangles, order);
        nodes.push(BuildNode {
            bbox_min: bb_min,
            bbox_max: bb_max,
            left: 0,
            right: 0,
            tri_start: 0,
            tri_count: 0,
            leaf: false,
        });

        if order.len() <= leaf_triangles.max(1) {
            let tri_start = ordered.len() as u32;
            for &ti in order.iter() {
                ordered.push(triangles[ti]);
            }
            nodes[node_index as usize] = BuildNode {
                bbox_min: bb_min,
                bbox_max: bb_max,
                left: 0,
                right: 0,
                tri_start,
                tri_count: order.len() as u32,
                leaf: true,
            };
            return node_index;
        }

        let axis = longest_axis(bb_min, bb_max);
        let mid = order.len() / 2;
        order.select_nth_unstable_by(mid, |&a, &b| {
            centroids[a][axis]
                .partial_cmp(&centroids[b][axis])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let (left_order, right_order) = order.split_at_mut(mid);
        let left = recurse(
            nodes,
            ordered,
            triangles,
            centroids,
            left_order,
            leaf_triangles,
        );
        let right = recurse(
            nodes,
            ordered,
            triangles,
            centroids,
            right_order,
            leaf_triangles,
        );

        nodes[node_index as usize].left = left;
        nodes[node_index as usize].right = right;
        node_index
    }

    let _root = recurse(
        &mut nodes,
        &mut ordered,
        &triangles,
        &centroids,
        &mut order,
        leaf_triangles,
    );

    let gpu_nodes: Vec<BvhNodeGpu> = nodes
        .iter()
        .map(|n| BvhNodeGpu {
            bbox_min: [n.bbox_min.x, n.bbox_min.y, n.bbox_min.z, 0.0],
            bbox_max: [n.bbox_max.x, n.bbox_max.y, n.bbox_max.z, 0.0],
            left_or_tri_offset: if n.leaf { n.tri_start } else { n.left },
            right_or_tri_count: if n.leaf { n.tri_count } else { n.right },
            flags: u32::from(n.leaf),
            _pad: 0,
        })
        .collect();

    let gpu_tris: Vec<RtTriangleGpu> = ordered.into_iter().map(RtTriangleGpu::from).collect();
    (gpu_nodes, gpu_tris)
}

/// Calidad de hoja del BVH software derivada del tier RTX: Bajo 8, Medio 4, Alto/Máximo 2.
pub fn bvh_leaf_for_rt_tier(
    tier: crate::engine3d::config_3d::reflection_graphics::ReflectionTier,
) -> usize {
    use crate::engine3d::config_3d::reflection_graphics::ReflectionTier;
    match tier {
        ReflectionTier::Low => 8,
        ReflectionTier::Medium => 4,
        ReflectionTier::High | ReflectionTier::Ultra => 2,
        ReflectionTier::Off => 4,
    }
}

#[allow(dead_code)]
pub fn build_bvh(triangles: Vec<RtTriangle>) -> (Vec<BvhNodeGpu>, Vec<RtTriangleGpu>) {
    build_bvh_with_quality(triangles, LEAF_TRIANGLES)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri(x: f32, slot: u32) -> RtTriangle {
        RtTriangle {
            v0: Vec3::new(x, 0.0, 0.0),
            v1: Vec3::new(x + 1.0, 0.0, 0.0),
            v2: Vec3::new(x, 1.0, 0.0),
            uv0: [0.0, 0.0],
            uv1: [1.0, 0.0],
            uv2: [0.0, 1.0],
            material_slot: slot,
        }
    }

    #[test]
    fn empty_build_has_a_leaf_root() {
        let (nodes, tris) = build_bvh(Vec::new());
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].flags, 1);
        assert!(tris.is_empty());
    }

    #[test]
    fn single_triangle_is_a_leaf() {
        let (nodes, tris) = build_bvh(vec![tri(0.0, 7)]);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].flags, 1);
        assert_eq!(nodes[0].left_or_tri_offset, 0);
        assert_eq!(nodes[0].right_or_tri_count, 1);
        assert_eq!(tris.len(), 1);
        assert_eq!(tris[0].v0[3].to_bits(), 7);
    }

    #[test]
    fn leaves_cover_every_triangle_exactly_once() {
        let triangles: Vec<RtTriangle> = (0..100).map(|i| tri(i as f32, i)).collect();
        let (nodes, tris) = build_bvh(triangles);
        assert_eq!(tris.len(), 100);

        let mut covered = vec![0u32; tris.len()];
        for node in nodes.iter().filter(|n| n.flags == 1) {
            let start = node.left_or_tri_offset as usize;
            let count = node.right_or_tri_count as usize;
            assert!(
                start + count <= tris.len(),
                "rango de hoja fuera de límites"
            );
            for slot in &mut covered[start..start + count] {
                *slot += 1;
            }
        }
        assert!(
            covered.iter().all(|&n| n == 1),
            "cada triángulo debe aparecer exactamente en una hoja"
        );
    }

    #[test]
    fn internal_nodes_point_to_children_and_bounds_contain_geometry() {
        let triangles: Vec<RtTriangle> = (0..64).map(|i| tri(i as f32 * 0.1, 0)).collect();
        let (nodes, _) = build_bvh(triangles);
        for (index, node) in nodes.iter().enumerate() {
            if node.flags == 1 {
                continue;
            }
            let left = node.left_or_tri_offset as usize;
            let right = node.right_or_tri_count as usize;
            assert!(left != index && right != index);
            assert!(left < nodes.len() && right < nodes.len());
            let child_left = &nodes[left];
            let child_right = &nodes[right];
            for child in [child_left, child_right] {
                for axis in 0..3 {
                    assert!(node.bbox_min[axis] <= child.bbox_min[axis]);
                    assert!(node.bbox_max[axis] >= child.bbox_max[axis]);
                }
            }
        }
    }

    #[test]
    fn gpu_layout_matches_shader_strides() {
        assert_eq!(std::mem::size_of::<BvhNodeGpu>(), 48);
        assert_eq!(std::mem::size_of::<RtTriangleGpu>(), 96);
        assert_eq!(std::mem::size_of::<RtMaterialGpu>(), 48);
        assert_eq!(std::mem::align_of::<BvhNodeGpu>(), 16);
        assert_eq!(std::mem::align_of::<RtTriangleGpu>(), 16);
        assert_eq!(std::mem::align_of::<RtMaterialGpu>(), 16);
    }

    #[test]
    fn tree_depth_fits_shader_stack() {
        // El shader reserva stack[32]; con SAH la profundidad depende de la geometría.
        let triangles: Vec<RtTriangle> = (0..65_536).map(|i| tri(i as f32, 0)).collect();
        let (nodes, _) = build_bvh(triangles);
        let mut depth = vec![0u32; nodes.len()];
        depth[0] = 1;
        let mut max_depth = 1;
        for (index, node) in nodes.iter().enumerate() {
            if node.flags == 1 {
                continue;
            }
            let d = depth[index] + 1;
            max_depth = max_depth.max(d);
            depth[node.left_or_tri_offset as usize] = d;
            depth[node.right_or_tri_count as usize] = d;
        }
        assert!(
            max_depth < 31,
            "profundidad {max_depth} no cabe en stack[32]"
        );
    }

    #[test]
    fn blob_serializes_expected_sizes() {
        let (nodes, tris) = build_bvh(vec![tri(0.0, 2), tri(4.0, 3)]);
        let materials = [RtMaterialGpu::default(); 2];
        let blob = RtSceneBlob::from_parts(&nodes, &tris, &materials);
        assert_eq!(blob.node_count as usize, nodes.len());
        assert_eq!(blob.nodes.len(), nodes.len() * 48);
        assert_eq!(blob.tri_count as usize, tris.len());
        assert_eq!(blob.tris.len(), tris.len() * 96);
        assert_eq!(blob.materials.len(), 2 * 48);
    }

    /// LCG determinista para escenas reproducibles.
    struct Lcg(u32);

    impl Lcg {
        fn unit(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) as f32 / 16_777_216.0
        }
    }

    fn tri_from_aabb(min: Vec3, max: Vec3, slot: u32) -> RtTriangle {
        RtTriangle {
            v0: min,
            v1: Vec3::new(max.x, min.y, min.z),
            v2: Vec3::new(min.x, max.y, max.z),
            uv0: [0.0, 0.0],
            uv1: [0.0, 0.0],
            uv2: [0.0, 0.0],
            material_slot: slot,
        }
    }

    fn ray_aabb_hit(
        origin: Vec3,
        inv_dir: Vec3,
        min: &[f32; 4],
        max: &[f32; 4],
        t_max: f32,
    ) -> bool {
        let mut t_min = 0.0f32;
        let mut t_max = t_max;
        for (origin, inv, lo, hi) in [
            (origin.x, inv_dir.x, min[0], max[0]),
            (origin.y, inv_dir.y, min[1], max[1]),
            (origin.z, inv_dir.z, min[2], max[2]),
        ] {
            let mut t0 = (lo - origin) * inv;
            let mut t1 = (hi - origin) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            t_min = t_min.max(t0);
            t_max = t_max.min(t1);
            if t_max < t_min {
                return false;
            }
        }
        true
    }

    fn ray_triangle(origin: Vec3, direction: Vec3, triangle: &RtTriangleGpu) -> Option<f32> {
        let v0 = Vec3::from_slice(&triangle.v0[..3]);
        let v1 = Vec3::from_slice(&triangle.v1[..3]);
        let v2 = Vec3::from_slice(&triangle.v2[..3]);
        let edge1 = v1 - v0;
        let edge2 = v2 - v0;
        let pvec = direction.cross(edge2);
        let det = edge1.dot(pvec);
        if det.abs() < 1e-8 {
            return None;
        }
        let inv_det = 1.0 / det;
        let tvec = origin - v0;
        let u = tvec.dot(pvec) * inv_det;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let qvec = tvec.cross(edge1);
        let v = direction.dot(qvec) * inv_det;
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let t = edge2.dot(qvec) * inv_det;
        (t > 0.0).then_some(t)
    }

    /// Nodos que probaría el shader: cada nodo sacado de la pila cuenta como visitado y los
    /// impactos de triángulo recortan `best_t` igual que en `trace.comp`.
    fn visited_nodes(
        nodes: &[BvhNodeGpu],
        triangles: &[RtTriangleGpu],
        origin: Vec3,
        direction: Vec3,
    ) -> usize {
        let inv_dir = Vec3::new(1.0 / direction.x, 1.0 / direction.y, 1.0 / direction.z);
        let mut stack = vec![0u32];
        let mut visited = 0;
        let mut best_t = f32::INFINITY;
        while let Some(index) = stack.pop() {
            let node = &nodes[index as usize];
            visited += 1;
            if !ray_aabb_hit(origin, inv_dir, &node.bbox_min, &node.bbox_max, best_t) {
                continue;
            }
            if node.flags == 0 {
                stack.push(node.left_or_tri_offset);
                stack.push(node.right_or_tri_count);
            } else {
                for i in 0..node.right_or_tri_count {
                    let triangle = &triangles[(node.left_or_tri_offset + i) as usize];
                    if let Some(t) = ray_triangle(origin, direction, triangle) {
                        best_t = best_t.min(t);
                    }
                }
            }
        }
        visited
    }

    #[test]
    fn sah_visits_no_more_nodes_than_median_split() {
        let mut rng = Lcg(0x5eed_1234);
        // Ocho mallas/instancias agrupadas: el caso real de una escena RT, no ruido uniforme.
        let clusters: Vec<Vec3> = (0..8)
            .map(|_| Vec3::new(rng.unit(), rng.unit(), rng.unit()))
            .collect();
        let triangles: Vec<RtTriangle> = (0..512)
            .map(|slot| {
                let center = clusters[slot % clusters.len()] + Vec3::splat(rng.unit() * 0.1 - 0.05);
                let half = Vec3::splat(0.005 + 0.01 * rng.unit());
                tri_from_aabb(center - half, center + half, slot as u32)
            })
            .collect();

        let mut rng = Lcg(0xc0ff_ee01);
        let rays: Vec<(Vec3, Vec3)> = (0..64)
            .map(|_| {
                let origin = Vec3::new(
                    rng.unit() * 6.0 - 3.0,
                    rng.unit() * 6.0 - 3.0,
                    rng.unit() * 6.0 - 3.0,
                );
                let target = Vec3::new(rng.unit(), rng.unit(), rng.unit());
                (origin, (target - origin).normalize())
            })
            .collect();

        // Los tres valores que devuelve `bvh_leaf_for_rt_tier`.
        for leaf_triangles in [2, 4, 8] {
            let (sah_nodes, sah_triangles) =
                build_bvh_with_quality(triangles.clone(), leaf_triangles);
            let (median_nodes, median_triangles) =
                build_median_bvh(triangles.clone(), leaf_triangles);

            let sah_visited: usize = rays
                .iter()
                .map(|&(origin, direction)| {
                    visited_nodes(&sah_nodes, &sah_triangles, origin, direction)
                })
                .sum();
            let median_visited: usize = rays
                .iter()
                .map(|&(origin, direction)| {
                    visited_nodes(&median_nodes, &median_triangles, origin, direction)
                })
                .sum();

            assert!(
                sah_visited <= median_visited,
                "con {leaf_triangles} triángulos por hoja el SAH visitó {sah_visited} nodos y la mediana {median_visited}"
            );
        }
    }
}
