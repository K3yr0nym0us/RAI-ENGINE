use super::*;

#[test]
fn group_by_key_groups_in_first_appearance_order() {
    // Dos personajes con la misma pieza (misma clave) comparten grupo;
    // una clave distinta (otra pieza o geometría) abre grupo nuevo. El
    // orden de entrada se conserva dentro de cada grupo.
    let keys = [
        ("hero", 0u32),
        ("hero", 1),
        ("hero", 0),
        ("villain", 0),
        ("hero", 0),
    ];
    assert_eq!(group_by_key(&keys), vec![vec![0, 2, 4], vec![1], vec![3]]);
}

#[test]
fn tlas_transform_is_row_major_3x4() {
    let matrix = Mat4::from_translation(GlamVec3::new(1.0, 2.0, 3.0));
    assert_eq!(
        mat4_to_tlas_transform(matrix),
        [
            1.0, 0.0, 0.0, 1.0, //
            0.0, 1.0, 0.0, 2.0, //
            0.0, 0.0, 1.0, 3.0,
        ]
    );
}

/// El BLAS del RT y el pipeline de raster comparten el VBO estático: el paso
/// que recibe el BLAS tiene que ser el tamaño de `GpuVertex` y el `stride` del
/// binding 0 (24 B, literal en `pipelines::static_vertex()`, que a su vez tiene
/// su propio test contra `size_of::<GpuVertex>()`). Si alguien cambia el layout
/// y solo actualiza uno de los dos, el trazado lee posiciones desfasadas sin
/// fallar la compilación.
#[test]
fn rt_blas_vertex_stride_matches_the_gpu_layout() {
    use crate::engine3d::mesh::GpuVertex;
    use std::mem::{offset_of, size_of};

    assert_eq!(
        rt_blas_vertex_stride(),
        size_of::<GpuVertex>() as u64,
        "el paso del BLAS debe ser el tamaño del vértice que sube a la GPU"
    );
    assert_eq!(
        rt_blas_vertex_stride(),
        24,
        "el paso del BLAS debe seguir al binding estático de `pipelines::static_vertex()`"
    );
    // El BLAS lee el vértice desde el inicio del struct: la posición va primero.
    assert_eq!(offset_of!(GpuVertex, position), 0);
}

fn test_view_proj() -> Mat4 {
    let proj = Mat4::perspective_rh(60f32.to_radians(), 1.0, 0.1, 100.0);
    let view = Mat4::look_at_rh(GlamVec3::ZERO, GlamVec3::NEG_Z, GlamVec3::Y);
    proj * view
}

#[test]
fn frustum_keeps_aabb_in_front() {
    let vp = test_view_proj();
    assert!(is_aabb_visible_3d(
        &vp,
        GlamVec3::new(0.0, 0.0, -5.0),
        GlamVec3::splat(0.5)
    ));
    assert!(is_aabb_visible_3d(
        &vp,
        GlamVec3::new(0.0, 0.0, -80.0),
        GlamVec3::splat(0.5)
    ));
}

#[test]
fn frustum_culls_aabb_behind_camera() {
    let vp = test_view_proj();
    assert!(!is_aabb_visible_3d(
        &vp,
        GlamVec3::new(0.0, 0.0, 5.0),
        GlamVec3::splat(0.5)
    ));
}

#[test]
fn frustum_culls_aabb_before_near_plane() {
    let vp = test_view_proj();
    assert!(!is_aabb_visible_3d(
        &vp,
        GlamVec3::new(0.0, 0.0, -0.01),
        GlamVec3::splat(0.001)
    ));
}
