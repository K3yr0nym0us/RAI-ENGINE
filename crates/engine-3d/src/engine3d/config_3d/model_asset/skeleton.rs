//! Esqueleto unificado, huesos, IBM, pose de bind y piezas rígidas/skinned.

mod graph;
mod ibm;
mod pose;
mod primitives;
mod rigid;
mod unified;

pub use self::graph::*;
pub use self::ibm::*;
pub use self::pose::*;
pub use self::primitives::*;
pub use self::rigid::*;
pub use self::unified::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use glam::{Mat4, Vec3};

    /// Ruta dentro del repo (los GLB viven fuera del crate).
    fn repo_path(relative: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(relative)
    }

    /// Documento + buffers sin texturas: el orden de huesos no depende de las
    /// imágenes y el import completo es caro.
    fn load_doc_and_buffers(
        path: &std::path::Path,
    ) -> Option<(gltf::Document, Vec<gltf::buffer::Data>)> {
        let gltf = gltf::Gltf::open(path).ok()?;
        let buffers = gltf::import_buffers(&gltf.document, path.parent(), gltf.blob).ok()?;
        Some((gltf.document, buffers))
    }

    /// Un parseo completo del archivo → orden de huesos del esqueleto unificado.
    fn unified_joint_order(path: &std::path::Path) -> Option<Vec<usize>> {
        let (doc, buffers) = load_doc_and_buffers(path)?;
        let scene = doc.default_scene().or_else(|| doc.scenes().next())?;
        let mut skinned_nodes = Vec::new();
        for root in scene.nodes() {
            collect_gltf_skinned_mesh_nodes(root, None, &mut skinned_nodes);
        }
        build_gltf_unified_skeleton(&doc, &buffers, &skinned_nodes)
            .map(|skeleton| skeleton.joint_gltf_nodes)
    }

    /// Repeticiones por archivo: el empate se rompía de forma pseudoaleatoria, así
    /// que un solo par de parseos puede coincidir por casualidad; con N aflora
    /// casi seguro sobre el código no determinista.
    const PARSE_ROUNDS: usize = 16;

    fn assert_stable_across_parses(relative: &str) {
        let path = repo_path(relative);
        assert!(path.is_file(), "falta {}", path.display());

        let expected = unified_joint_order(&path).expect("primer parseo: sin esqueleto");
        assert!(
            !expected.is_empty(),
            "esqueleto vacío en {}",
            path.display()
        );
        for round in 1..PARSE_ROUNDS {
            let order = unified_joint_order(&path).expect("parseo: sin esqueleto");
            assert_eq!(
                expected,
                order,
                "el parseo {round} ordena los huesos distinto ({})",
                path.display()
            );
        }
    }

    /// Un GLB del repo, sin empate de conteos: siempre debe salir igual.
    #[test]
    fn unified_skeleton_joint_order_is_stable_across_parses() {
        assert_stable_across_parses("assets/Models/pbr_velociraptor_animated.glb");
    }

    /// El caso que fallaba: varios skins empatados en vértices y huesos.
    #[test]
    #[ignore = "usa dev/3D Models/GLB/Characters/fsb_operator.glb, que no está en todos los entornos"]
    fn unified_skeleton_joint_order_is_stable_across_parses_fsb_operator() {
        assert_stable_across_parses("dev/3D Models/GLB/Characters/fsb_operator.glb");
    }

    #[test]
    fn compute_gltf_joint_worlds_matches_per_joint_walk() {
        // Non-joint intermediate node (10) between joints, plus a separate
        // chain, exercising memoization across siblings.
        let joints = vec![0usize, 1, 2, 4];
        let locals = vec![
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            Mat4::from_rotation_y(0.3),
            Mat4::from_translation(Vec3::new(0.1, -0.2, 0.3)),
            Mat4::from_rotation_x(-0.2),
        ];
        let parents: HashMap<usize, usize> = [(0, 10), (1, 0), (2, 1), (4, 3), (3, 2)]
            .into_iter()
            .collect();
        let bind_locals: HashMap<usize, Mat4> = [
            (10, Mat4::from_scale(Vec3::new(0.5, 0.5, 0.5))),
            (3, Mat4::from_rotation_z(0.4)),
        ]
        .into_iter()
        .collect();
        let indexed = compute_gltf_joint_worlds(&joints, &locals, &parents, &bind_locals);
        let walked: Vec<Mat4> = joints
            .iter()
            .map(|&node| {
                gltf_scene_global_for_joint(node, &locals, &joints, &parents, &bind_locals)
            })
            .collect();
        assert_eq!(indexed.len(), walked.len());
        for (i, (a, b)) in indexed.iter().zip(walked.iter()).enumerate() {
            let (ac, bc) = (a.to_cols_array(), b.to_cols_array());
            for k in 0..16 {
                assert!((ac[k] - bc[k]).abs() < 1e-6, "joint {i} elem {k}");
            }
        }
    }
}
