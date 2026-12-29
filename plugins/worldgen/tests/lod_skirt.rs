//! Falda (skirt) de LOD: el chunk grueso debe cerrar el hueco vertical contra
//! el vecino fino en su perímetro XZ, solo cuando `lod > 0`.
//!
//! Grid sintético: superficie inclinada `h(x, z)` muestreada como densidad
//! `h - y` (positivo = sólido bajo la superficie). El mismo grid con `lod = 0`
//! y con `lod > 0` difiere únicamente en la skirt que añade el mesher.

use rai_worldgen::mesher::{DensityGrid, MeshBuffer, mesh_chunk_into};

fn slope_grid(dim: u32, voxel: f32, lod: u32) -> DensityGrid {
    let height = |x: f32, z: f32| 12.0 + 0.25 * x + 0.10 * z;
    let mut data = Vec::with_capacity((dim * dim * dim) as usize);
    for pz in 0..dim {
        for py in 0..dim {
            for px in 0..dim {
                let (x, y, z) = (px as f32 * voxel, py as f32 * voxel, pz as f32 * voxel);
                data.push(height(x, z) - y);
            }
        }
    }
    DensityGrid {
        dim,
        pad: 1,
        data,
        carved: Vec::new(),
        origin: glam::Vec3::ZERO,
        voxel_size: voxel,
        lod,
    }
}

/// Índices de los triángulos de skirt: los tres vértices con normal horizontal
/// de eje (la superficie inclinada tiene la normal dominante en Y).
fn skirt_triangles(mesh: &MeshBuffer) -> Vec<[u32; 3]> {
    let horizontal = |i: u32| {
        let n = mesh.normals[i as usize];
        n[1].abs() < 1.0e-6
            && ((n[0].abs() - 1.0).abs() < 1.0e-6 || (n[2].abs() - 1.0).abs() < 1.0e-6)
    };
    mesh.indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| t.iter().all(|&i| horizontal(i)))
        .map(|t| [t[0], t[1], t[2]])
        .collect()
}

fn geometric_normal(mesh: &MeshBuffer, tri: [u32; 3]) -> [f32; 3] {
    let p = |i: u32| glam::Vec3::from_array(mesh.positions[i as usize]);
    let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
    (b - a).cross(c - a).to_array()
}

#[test]
fn lod_skirt_cierra_el_perimetro_y_lod0_no_lleva_falda() {
    // (dim, voxel del grid grueso, lod): LOD1 = 16 celdas de 2 m, LOD2 = 8 de 4 m.
    for (dim, voxel, lod) in [(19u32, 2.0f32, 1u32), (11, 4.0, 2)] {
        let mut plain = MeshBuffer::default();
        mesh_chunk_into(&slope_grid(dim, voxel, 0), &mut plain);
        let mut skirted = MeshBuffer::default();
        mesh_chunk_into(&slope_grid(dim, voxel, lod), &mut skirted);

        assert!(
            skirt_triangles(&plain).is_empty(),
            "lod 0 no debe llevar skirt (lod={lod})"
        );

        let skirt = skirt_triangles(&skirted);
        assert!(
            !skirt.is_empty(),
            "lod {lod} debe llevar skirt en el perímetro"
        );
        assert_eq!(
            skirt.len() % 2,
            0,
            "la skirt va en quads (2 triángulos por arista de borde)"
        );
        // La superficie es idéntica: solo se añaden los triángulos de skirt.
        assert_eq!(
            skirted.triangle_count(),
            plain.triangle_count() + skirt.len(),
            "lod {lod}: la skirt solo añade geometría, no altera la superficie"
        );

        let (min, max) = (voxel, (dim - 2) as f32 * voxel);
        for tri in &skirt {
            // Winding hacia fuera: la normal geométrica acompaña a la de vértice.
            let gn = geometric_normal(&skirted, *tri);
            for &i in tri {
                let n = skirted.normals[i as usize];
                let dot = gn[0] * n[0] + gn[1] * n[1] + gn[2] * n[2];
                assert!(
                    dot > 0.0,
                    "lod {lod}: winding de skirt hacia dentro (gn={gn:?}, n={n:?})"
                );
                // Cada vértice de skirt está duplicado: existe su par superior
                // en la misma XZ, exactamente un voxel por encima.
                let p = skirted.positions[i as usize];
                let on_perimeter = (p[0] - min).abs() < 1.0e-4
                    || (max - p[0]).abs() < 1.0e-4
                    || (p[2] - min).abs() < 1.0e-4
                    || (max - p[2]).abs() < 1.0e-4;
                assert!(
                    on_perimeter,
                    "lod {lod}: vértice de skirt fuera del perímetro: {p:?}"
                );
            }
        }

        // Profundidad de la skirt: todo vértice inferior cuelga exactamente
        // un voxel (el del LOD) bajo el vértice de superficie de su misma XZ.
        let tops: Vec<[f32; 3]> = plain.positions.clone();
        let bottoms: Vec<[f32; 3]> = skirted
            .positions
            .iter()
            .copied()
            .filter(|p| {
                tops.iter().any(|t| {
                    (t[0] - p[0]).abs() < 1.0e-4
                        && (t[2] - p[2]).abs() < 1.0e-4
                        && (t[1] - p[1] - voxel).abs() < 1.0e-3
                })
            })
            .collect();
        assert!(
            !bottoms.is_empty(),
            "lod {lod}: sin vértices de skirt a un voxel bajo la superficie"
        );
    }
}

// ---------------------------------------------------------------------------
// Costura entre chunks vecinos a distinto LOD (pares 1/0 y 2/1).
//
// Campo sintético: `h(x, z)` senoidal con curvatura en Z a lo largo de la
// costura `x = 32`. La interpolación lineal del lado grueso se desvía de la
// curva fina en ambos signos: donde grueso ≥ fino el escalón positivo debe
// caber en el drop de la skirt (1 voxel LOD) y la falda inferior debe quedar
// por debajo de la superficie fina; donde grueso < fino queda una banda
// residual (la skirt solo baja) que se aserta acotada a ≤ 0,25 voxel LOD.
// ---------------------------------------------------------------------------

/// Extensión de un chunk del test (m): 32 celdas LOD0 de 1 m.
const SEAM_CHUNK_EXTENT_M: f32 = 32.0;

fn seam_chunk_grid(chunk_x: i32, dim: u32, voxel: f32, lod: u32) -> DensityGrid {
    let height = |x: f32, z: f32| {
        18.0 + 2.5 * (0.15 * x + 0.22 * z).sin() + 1.5 * (0.38 * z - 0.08 * x).sin()
    };
    let origin = glam::Vec3::new(chunk_x as f32 * SEAM_CHUNK_EXTENT_M - voxel, -voxel, -voxel);
    let mut data = Vec::with_capacity((dim * dim * dim) as usize);
    for pz in 0..dim {
        for py in 0..dim {
            for px in 0..dim {
                let (x, y, z) = (
                    origin.x + px as f32 * voxel,
                    origin.y + py as f32 * voxel,
                    origin.z + pz as f32 * voxel,
                );
                data.push(height(x, z) - y);
            }
        }
    }
    DensityGrid {
        dim,
        pad: 1,
        data,
        carved: Vec::new(),
        origin,
        voxel_size: voxel,
        lod,
    }
}

fn is_skirt_normal(n: [f32; 3]) -> bool {
    n[1].abs() < 1.0e-6 && ((n[0].abs() - 1.0).abs() < 1.0e-6 || (n[2].abs() - 1.0).abs() < 1.0e-6)
}

/// Ordena por Z y fusiona puntos con la misma Z (media de Y).
fn seam_polyline(points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let mut sorted = points;
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (z, y) in sorted {
        if let Some(last) = out.last_mut()
            && (z - last.0).abs() < 1.0e-4
        {
            last.1 = (last.1 + y) * 0.5;
            continue;
        }
        out.push((z, y));
    }
    out
}

/// Superficie (sin skirt) sobre el plano `x = seam_x`: polilínea `(z, y)`.
fn surface_seam_points(mesh: &MeshBuffer, seam_x: f32) -> Vec<(f32, f32)> {
    seam_polyline(
        mesh.positions
            .iter()
            .zip(&mesh.normals)
            .filter(|(p, n)| (p[0] - seam_x).abs() < 1.0e-3 && !is_skirt_normal(**n))
            .map(|(p, _)| (p[2], p[1]))
            .collect(),
    )
}

/// Vértices inferiores de la skirt sobre el plano `x = seam_x`: un vértice de
/// skirt es inferior si su par superior (misma XZ, `drop` por encima) existe.
fn skirt_bottom_seam_points(mesh: &MeshBuffer, seam_x: f32, drop: f32) -> Vec<(f32, f32)> {
    let skirt: Vec<[f32; 3]> = mesh
        .positions
        .iter()
        .zip(&mesh.normals)
        .filter(|(p, n)| (p[0] - seam_x).abs() < 1.0e-3 && is_skirt_normal(**n))
        .map(|(p, _)| *p)
        .collect();
    seam_polyline(
        skirt
            .iter()
            .filter(|p| {
                skirt.iter().any(|q| {
                    (q[0] - p[0]).abs() < 1.0e-4
                        && (q[2] - p[2]).abs() < 1.0e-4
                        && ((q[1] - p[1]) - drop).abs() < 1.0e-3
                })
            })
            .map(|p| (p[2], p[1]))
            .collect(),
    )
}

fn interp_polyline(points: &[(f32, f32)], z: f32) -> f32 {
    assert!(points.len() >= 2, "polilínea de costura degenerada");
    if z <= points[0].0 {
        return points[0].1;
    }
    let last = *points.last().expect("len >= 2");
    if z >= last.0 {
        return last.1;
    }
    let i = points.partition_point(|p| p.0 < z);
    let (z0, y0) = points[i - 1];
    let (z1, y1) = points[i];
    y0 + (y1 - y0) * (z - z0) / (z1 - z0)
}

#[test]
fn costura_lod_grueso_fino_acotada_por_la_skirt() {
    // (lid grueso, lod fino, dim gruesa, voxel grueso, dim fina, voxel fino):
    // par 1/0 = celdas de 2 m contra 1 m; par 2/1 = 4 m contra 2 m.
    for (coarse_lod, fine_lod, coarse_dim, coarse_voxel, fine_dim, fine_voxel) in [
        (1u32, 0u32, 19u32, 2.0f32, 35u32, 1.0f32),
        (2, 1, 11, 4.0, 19, 2.0),
    ] {
        let drop = coarse_voxel;
        let seam_x = SEAM_CHUNK_EXTENT_M;

        let mut coarse = MeshBuffer::default();
        mesh_chunk_into(
            &seam_chunk_grid(0, coarse_dim, coarse_voxel, coarse_lod),
            &mut coarse,
        );
        let mut fine = MeshBuffer::default();
        mesh_chunk_into(
            &seam_chunk_grid(1, fine_dim, fine_voxel, fine_lod),
            &mut fine,
        );

        let coarse_top = surface_seam_points(&coarse, seam_x);
        let fine_top = surface_seam_points(&fine, seam_x);
        let coarse_bottom = skirt_bottom_seam_points(&coarse, seam_x, drop);
        assert!(
            coarse_top.len() >= 2 && fine_top.len() >= 2 && coarse_bottom.len() >= 2,
            "par {coarse_lod}/{fine_lod}: polilíneas de costura incompletas \
             (grueso={}, fino={}, skirt={})",
            coarse_top.len(),
            fine_top.len(),
            coarse_bottom.len()
        );

        let z_lo = coarse_top[0].0.max(fine_top[0].0);
        let z_hi = coarse_top
            .last()
            .expect("len >= 2")
            .0
            .min(fine_top.last().expect("len >= 2").0);
        assert!(
            z_hi - z_lo >= 30.0,
            "par {coarse_lod}/{fine_lod}: solape de costura corto ({z_lo}..{z_hi})"
        );

        let mut max_step = f32::MIN;
        let mut min_step = f32::MAX;
        let mut positive_samples = 0u32;
        let mut samples = 0u32;
        for &(z, fine_h) in &fine_top {
            if z < z_lo || z > z_hi {
                continue;
            }
            samples += 1;
            let coarse_h = interp_polyline(&coarse_top, z);
            let step = coarse_h - fine_h;
            max_step = max_step.max(step);
            min_step = min_step.min(step);
            // (a) El escalón positivo no supera el drop de la skirt, y la
            // banda negativa (grueso < fino) queda acotada a 0,25 voxel LOD.
            assert!(
                step <= drop + 1.0e-3,
                "par {coarse_lod}/{fine_lod}: escalón grueso-fino {step:.4} m \
                 supera el drop {drop} m en z={z:.3}"
            );
            assert!(
                step >= -0.25 * drop - 1.0e-3,
                "par {coarse_lod}/{fine_lod}: banda negativa {step:.4} m \
                 supera 0,25 voxel LOD ({:.3} m) en z={z:.3}",
                0.25 * drop
            );
            if step > 1.0e-3 {
                positive_samples += 1;
                // (b) Donde grueso ≥ fino, el borde inferior de la skirt del
                // chunk grueso queda tapado por la superficie fina.
                let bottom_h = interp_polyline(&coarse_bottom, z);
                assert!(
                    bottom_h <= fine_h + 1.0e-3,
                    "par {coarse_lod}/{fine_lod}: skirt no cubre el escalón \
                     en z={z:.3} (inferior {bottom_h:.4} > fino {fine_h:.4}, \
                     grueso {coarse_h:.4})"
                );
            }
        }

        assert!(
            samples >= (30.0 / fine_voxel) as u32,
            "par {coarse_lod}/{fine_lod}: pocas muestras de costura ({samples})"
        );
        assert!(
            max_step > 0.0 && min_step < 0.0,
            "par {coarse_lod}/{fine_lod}: el campo debe producir escalones de \
             ambos signos (máx {max_step:.4} m, mín {min_step:.4} m)"
        );
        assert!(
            positive_samples > 0,
            "par {coarse_lod}/{fine_lod}: el campo no ejercita el caso \
             grueso ≥ fino (máx {max_step:.4} m); cobertura vacua"
        );
    }
}
