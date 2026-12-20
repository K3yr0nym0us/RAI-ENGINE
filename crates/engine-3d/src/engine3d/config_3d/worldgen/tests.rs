//! Conformancia real: carga la DLL construida (`cargo build -p rai-worldgen`)
//! y ejecuta el ciclo completo a través de la frontera FFI. Si la DLL no
//! existe, el test se salta (el CI puede generarla antes si lo desea).
use super::abi::Status;
use super::loader::WorldgenLibrary;
use super::{
    WgBoundsLite, WgConfigLite, WgResolutionLite, clip_chunk_to_world_bounds,
    generator_world_radius,
};
use crate::engine3d::mesh::Vertex;

fn vert(x: f32, z: f32) -> Vertex {
    Vertex {
        position: [x, 0.0, z],
        normal: [0.0, 1.0, 0.0],
        uv: [0.0, 0.0],
        tangent: [1.0, 0.0, 0.0, 1.0],
    }
}

#[test]
fn rect_clip_drops_the_outside_and_keeps_the_interior() {
    let inside = [vert(0.0, 0.0), vert(1.0, 0.0), vert(0.0, 1.0)];
    let (kept, indices) =
        clip_chunk_to_world_bounds(&inside, &[0, 1, 2], glam::Vec3::ZERO, 0.0, 0.0, 10.0, 10.0);
    assert_eq!(kept.len(), 3);
    assert_eq!(indices, vec![0, 1, 2]);

    let outside = [vert(20.0, 20.0), vert(21.0, 20.0), vert(20.0, 21.0)];
    let (cut, cut_idx) =
        clip_chunk_to_world_bounds(&outside, &[0, 1, 2], glam::Vec3::ZERO, 0.0, 0.0, 10.0, 10.0);
    assert!(cut.is_empty());
    assert!(cut_idx.is_empty());

    let straddling = [vert(0.0, 0.0), vert(20.0, 0.0), vert(0.0, 20.0)];
    let (ring, ring_idx) = clip_chunk_to_world_bounds(
        &straddling,
        &[0, 1, 2],
        glam::Vec3::ZERO,
        0.0,
        0.0,
        10.0,
        10.0,
    );
    assert!(ring.len() >= 3);
    assert_eq!(ring_idx.len() % 3, 0);
    for vertex in &ring {
        let x = vertex.position[0];
        let z = vertex.position[2];
        assert!(x.abs() <= 10.0 + 0.05, "{x} fuera del rectángulo");
        assert!(z.abs() <= 10.0 + 0.05, "{z} fuera del rectángulo");
    }
}

fn config(width: f32, length: f32, voxel: f32) -> WgConfigLite {
    WgConfigLite {
        bounds: WgBoundsLite {
            width,
            length,
            height: 128.0,
        },
        resolution: WgResolutionLite {
            voxel_size: voxel,
            lod_enabled: false,
        },
    }
}

#[test]
fn el_radio_es_el_disco_cubierto_por_la_huella() {
    let square = config(512.0, 512.0, 1.0);
    let (extent_x, extent_z) = super::generated_footprint(&square);
    assert!((extent_x - 512.0).abs() < 1.0e-3);
    assert!((generator_world_radius(extent_x, extent_z) - 256.0).abs() < 1.0e-3);

    // 200 m no caben en un número entero de chunks de 32: la huella crece
    // y el disco usa el lado corto para no dejar el mundo vacío.
    let wide = config(200.0, 100.0, 1.0);
    let (wide_x, wide_z) = super::generated_footprint(&wide);
    assert!((wide_x - 224.0).abs() < 1.0e-3);
    assert!((wide_z - 128.0).abs() < 1.0e-3);
    assert!((generator_world_radius(wide_x, wide_z) - 64.0).abs() < 1.0e-3);
}

#[test]
fn el_terreno_se_apoya_en_el_suelo_desde_la_esquina_minima() {
    let offset = super::scene_offset(-112.0, -64.0);
    assert_eq!(offset.x, -112.0);
    assert_eq!(offset.z, -64.0);
    assert!((offset.y + 8.0).abs() < 1.0e-4);
}

fn vertex(position: [f32; 3], uv: [f32; 2]) -> crate::engine3d::mesh::Vertex {
    crate::engine3d::mesh::Vertex {
        position,
        normal: [0.0, 1.0, 0.0],
        uv,
        tangent: [1.0, 0.0, 0.0, 1.0],
    }
}

#[test]
fn splat_tile_xy_covers_a_16_by_16_page() {
    assert_eq!(super::splat_tile_xy(0), (0, 0));
    assert_eq!(super::splat_tile_xy(15), (15, 0));
    assert_eq!(super::splat_tile_xy(16), (0, 1));
    assert_eq!(super::splat_tile_xy(255), (15, 15));
}

#[test]
fn splat_tile_side_follows_the_array_and_the_grid_stays_16() {
    use crate::engine3d::config_3d::worldgen::types::{
        SPLAT_ATLAS_TILES, SPLAT_SOURCE_TILE_PX, splat_tile_px,
    };
    // 1024 = lado nativo del plugin (64 px por tile); 512 (tier Low) = 32.
    assert_eq!(SPLAT_ATLAS_TILES, 16);
    assert_eq!(SPLAT_SOURCE_TILE_PX, 64);
    assert_eq!(splat_tile_px(1024), 64);
    assert_eq!(splat_tile_px(512), 32);
    assert_eq!(splat_tile_px(256), 16);
    // La rejilla cubre la capa exacta en cualquier lado potencia de 2.
    for side in [256u32, 512, 1024] {
        assert_eq!(splat_tile_px(side) * SPLAT_ATLAS_TILES, side);
    }
}

/// Mismo cálculo que `forward.frag::terrain_materials`: rectángulo UV del
/// tile `tile` en una capa de lado `array_side` (sin inset de texel).
fn splat_tile_uv_rect(tile: u32, array_side: u32) -> ([f32; 2], [f32; 2]) {
    use crate::engine3d::config_3d::worldgen::types::{SPLAT_ATLAS_TILES, splat_tile_px};
    let tile_px = splat_tile_px(array_side) as f32;
    let side = tile_px * SPLAT_ATLAS_TILES as f32;
    let (tx, tz) = super::splat_tile_xy(tile);
    let (x0, y0) = (tx as f32 * tile_px, tz as f32 * tile_px);
    (
        [x0 / side, y0 / side],
        [(x0 + tile_px) / side, (y0 + tile_px) / side],
    )
}

#[test]
fn splat_atlas_geometry_does_not_change_with_the_array_side() {
    for tile in [0u32, 1, 15, 16, 200, 255] {
        let low = splat_tile_uv_rect(tile, 512);
        let high = splat_tile_uv_rect(tile, 1024);
        assert_eq!(low, high, "tile {tile} cambia de UV con el lado del array");
    }
    // El inset sí depende del lado, pero siempre es medio texel del tile
    // vivo: en píxeles de la capa vale 0.5 tanto a 512 como a 1024.
    for side in [512u32, 1024] {
        use crate::engine3d::config_3d::worldgen::types::splat_tile_px;
        let tile_px = splat_tile_px(side) as f32;
        let inset_px = (0.5 / tile_px) * tile_px;
        assert!((inset_px - 0.5).abs() < 1.0e-6);
    }
}

#[test]
fn clamp_chunk_uvs_keeps_splat_inside_the_layer() {
    let mut vertices = [vertex([0.0, 0.0, 0.0], [-0.2, 1.4])];
    super::clamp_chunk_uvs(&mut vertices);
    assert_eq!(vertices[0].uv, [0.0, 1.0]);
}

#[test]
fn clamp_chunk_uvs_keeps_cave_interior_marker() {
    let mut vertices = [vertex([0.0, 0.0, 0.0], [2.3, 0.4])];
    super::clamp_chunk_uvs(&mut vertices);
    assert!((vertices[0].uv[0] - 2.3).abs() < 1.0e-5);
    assert!((vertices[0].uv[1] - 0.4).abs() < 1.0e-5);
}

#[test]
fn clip_to_disk_keeps_interpolated_uvs_in_range() {
    let vertices = [
        vertex([0.0, 0.0, 0.0], [0.0, 0.0]),
        vertex([40.0, 0.0, 0.0], [1.2, 0.0]),
        vertex([0.0, 0.0, 40.0], [0.0, 1.2]),
    ];
    let (mut clipped, _) = super::clip_chunk_to_world_bounds(
        &vertices,
        &[0, 1, 2],
        glam::Vec3::ZERO,
        0.0,
        0.0,
        16.0,
        16.0,
    );
    super::clamp_chunk_uvs(&mut clipped);
    assert!(!clipped.is_empty());
    for vertex in &clipped {
        assert!((0.0..=1.0).contains(&vertex.uv[0]));
        assert!((0.0..=1.0).contains(&vertex.uv[1]));
    }
}

#[test]
fn la_caja_del_chunk_cubre_sus_vertices() {
    let vertices = [
        crate::engine3d::mesh::Vertex {
            position: [0.0, 10.0, 4.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
        },
        crate::engine3d::mesh::Vertex {
            position: [32.0, 40.0, 32.0],
            normal: [0.0, 1.0, 0.0],
            uv: [1.0, 1.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
        },
    ];
    let (min, max) = super::chunk_vertex_aabb(&vertices);
    assert_eq!(min, glam::Vec3::new(0.0, 10.0, 4.0));
    assert_eq!(max, glam::Vec3::new(32.0, 40.0, 32.0));
}

#[test]
fn el_area_de_generacion_cubre_el_mundo_con_margen() {
    let bounds =
        crate::engine3d::config_3d::WorldBounds3D::with_faces(80.0, 40.0, 60.0, 20.0, 100.0);
    let area = super::generation_area(&bounds);
    assert!(area.contains(&bounds));
    assert!(area.width > bounds.width());
    assert!(area.depth > bounds.depth());
    let center = bounds.center();
    assert!((area.min_x - (center.x - area.width * 0.5)).abs() < 1.0e-3);
    assert!((area.min_z - (center.z - area.depth * 0.5)).abs() < 1.0e-3);
}

#[test]
fn el_area_respeta_los_limites_del_generador() {
    let tiny = crate::engine3d::config_3d::WorldBounds3D::with_faces(5.0, 5.0, 5.0, 5.0, 48.0);
    let area = super::generation_area(&tiny);
    assert!(area.width >= 30.0 && area.depth >= 30.0);
    assert!(area.contains(&tiny));

    let huge = crate::engine3d::config_3d::WorldBounds3D::with_faces(
        1000.0, 1000.0, 1000.0, 1000.0, 200.0,
    );
    let area = super::generation_area(&huge);
    assert!(area.width <= 2000.0 && area.depth <= 2000.0);
    assert!(area.contains(&huge));
}

#[test]
fn las_columnas_del_mundo_se_alinean_con_el_area() {
    let area = super::GenerationArea {
        min_x: -100.0,
        min_z: -100.0,
        width: 300.0,
        depth: 300.0,
    };
    let bounds =
        crate::engine3d::config_3d::WorldBounds3D::with_faces(100.0, 100.0, 100.0, 100.0, 100.0);
    let columns = super::chunk_columns_for_bounds(&bounds, &area, 32.0, 10, 10).unwrap();
    // [-100, 100] sobre un área que empieza en -100: 200 m / 32 → 7 chunks.
    assert_eq!(columns.cx_min, 0);
    assert_eq!(columns.cx_max, 6);
    assert_eq!(columns.cz_min, 0);
    assert_eq!(columns.cz_max, 6);
    assert!(columns.contains(0, 0));
    assert!(!columns.contains(7, 0));
}

#[test]
fn un_chunk_cortado_por_el_borde_se_reconoce() {
    let area = super::GenerationArea {
        min_x: 0.0,
        min_z: -100.0,
        width: 640.0,
        depth: 640.0,
    };
    // Cara este de 40 → 80: el borde pasa por los chunks 1 y 2.
    let old =
        crate::engine3d::config_3d::WorldBounds3D::with_faces(100.0, 100.0, 40.0, 100.0, 100.0);
    let new =
        crate::engine3d::config_3d::WorldBounds3D::with_faces(100.0, 100.0, 80.0, 100.0, 100.0);
    assert!(super::chunk_touches_changed_bounds(
        (1, 0, 1),
        &old,
        &new,
        &area,
        32.0
    ));
    assert!(super::chunk_touches_changed_bounds(
        (2, 0, 1),
        &old,
        &new,
        &area,
        32.0
    ));
    assert!(!super::chunk_touches_changed_bounds(
        (5, 0, 1),
        &old,
        &new,
        &area,
        32.0
    ));
}

#[test]
fn la_config_del_area_conserva_el_resto_del_json() {
    let config = r#"{"seed":7,"bounds":{"width":100.0,"length":80.0,"height":96.0},"resolution":{"voxelSize":2.0}}"#;
    let area = super::GenerationArea {
        min_x: -75.0,
        min_z: -60.0,
        width: 150.0,
        depth: 120.0,
    };
    let world = crate::engine3d::config_3d::WorldBounds3D::with_faces(40.0, 40.0, 50.0, 50.0, 96.0);
    let updated = super::config_with_bounds(config, &area, &world);
    let value: serde_json::Value = serde_json::from_str(&updated).unwrap();
    assert_eq!(value["bounds"]["width"], 150.0);
    assert_eq!(value["bounds"]["length"], 120.0);
    assert_eq!(value["bounds"]["visibleWidth"], 100.0);
    assert_eq!(value["bounds"]["visibleLength"], 80.0);
    assert_eq!(value["bounds"]["visibleOffsetX"], 25.0);
    assert_eq!(value["bounds"]["visibleOffsetZ"], 20.0);
    assert_eq!(value["bounds"]["height"], 96.0);
    assert_eq!(value["seed"], 7);
    assert_eq!(value["resolution"]["voxelSize"], 2.0);
}

#[test]
fn el_area_con_margen_encaja_con_la_dll() {
    // El engine entrega a la DLL un área algo mayor que el mundo visible y
    // luego pide solo las columnas que lo solapan. Si el DLL recorta o
    // fuerza el área a otro tamaño, `wg_chunk_status`/`wg_mesh_chunk`
    // devuelven fuera de rango: este test detecta esa desincronización.
    let Some(path) = dll_path() else {
        eprintln!("DLL de rai-worldgen no encontrada: test omitido");
        return;
    };
    let library = WorldgenLibrary::load(&path).expect("la DLL debe cargar");
    let config = r#"{
        "seed": 11,
        "bounds": {
            "width": 384.0,
            "length": 288.0,
            "height": 96.0,
            "visibleWidth": 128.0,
            "visibleLength": 96.0,
            "visibleOffsetX": 128.0,
            "visibleOffsetZ": 96.0
        },
        "resolution": { "voxelSize": 1.0, "lodEnabled": false }
    }"#;
    let world = crate::engine3d::config_3d::WorldBounds3D::with_faces(48.0, 48.0, 64.0, 64.0, 96.0);
    let area = super::GenerationArea {
        min_x: -192.0,
        min_z: -144.0,
        width: 384.0,
        depth: 288.0,
    };
    let (chunks_x, chunks_z, max_y) = super::chunk_grid_size(384.0, 288.0, 96.0, 1.0);
    let columns = super::chunk_columns_for_bounds(&world, &area, 32.0, chunks_x, chunks_z).unwrap();

    // # Seguridad: contrato ABI; el handle se libera al final.
    unsafe {
        let handle = (library.world_create)(config.as_ptr(), config.len());
        assert!(
            !handle.is_null(),
            "wg_world_create falló: {}",
            library.last_error_text(std::ptr::null())
        );
        let mut meshed = 0;
        'columns: for cz in columns.cz_min..=columns.cz_max {
            for cx in columns.cx_min..=columns.cx_max {
                for cy in 0..=max_y {
                    let status = (library.chunk_status)(handle, cx, cy, cz);
                    assert_ne!(
                        status, -1,
                        "columna ({cx},{cy},{cz}) fuera del área de la DLL"
                    );
                    if status != 1 {
                        continue;
                    }
                    let mut out = super::abi::WgMeshBuffers::empty();
                    let code = (library.mesh_chunk)(handle, cx, cy, cz, 0, &mut out);
                    assert_eq!(
                        code,
                        Status::Ok as i32,
                        "wg_mesh_chunk({cx},{cy},{cz}) falló: {}",
                        library.last_error_text(handle)
                    );
                    (library.free_mesh_buffers)(&mut out);
                    meshed += 1;
                    if meshed >= 4 {
                        break 'columns;
                    }
                }
            }
        }
        assert!(meshed > 0, "el área de prueba no produjo geometría");
        (library.world_free)(handle);
    }
}

fn dll_path() -> Option<std::path::PathBuf> {
    if let Ok(path) = std::env::var("RAI_WORLDGEN_DLL") {
        let path = std::path::PathBuf::from(path);
        return path.exists().then_some(path);
    }
    let workspace = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library = if cfg!(windows) {
        "rai_worldgen.dll"
    } else {
        "librai_worldgen.so"
    };
    let candidates = [
        workspace.join("target-ci/debug").join(library),
        workspace.join("target-debug/debug").join(library),
        workspace.join("target-release/release").join(library),
        workspace.join("target/debug").join(library),
        workspace.join("target/release").join(library),
    ];
    candidates.into_iter().find(|path| path.exists())
}

const CONFIG: &str = r#"{
    "seed": 7,
    "bounds": { "width": 256.0, "length": 256.0, "height": 96.0 },
    "resolution": { "voxelSize": 2.0, "lodEnabled": false }
}"#;

#[test]
fn dll_conformance_full_cycle() {
    let Some(path) = dll_path() else {
        eprintln!(
            "DLL de rai-worldgen no encontrada: test omitido (genera con `cargo build -p rai-worldgen`)"
        );
        return;
    };
    let library = WorldgenLibrary::load(&path).expect("la DLL debe cargar y cumplir la ABI");

    // # Seguridad: punteros del contrato ABI, ciclo completo con liberación.
    unsafe {
        let handle = (library.world_create)(CONFIG.as_ptr(), CONFIG.len());
        assert!(
            !handle.is_null(),
            "wg_world_create falló: {}",
            library.last_error_text(std::ptr::null())
        );

        // Chunk (0,0,0) debe contener terreno (bounds.height 96, base ~33.6).
        assert_eq!((library.chunk_status)(handle, 0, 0, 0), 1);

        let mut buffers = super::abi::WgMeshBuffers::empty();
        let status = (library.mesh_chunk)(handle, 0, 0, 0, 0, &mut buffers);
        assert_eq!(
            status,
            Status::Ok as i32,
            "wg_mesh_chunk falló: {}",
            library.last_error_text(handle)
        );
        assert!(buffers.vertex_count > 0);
        assert_eq!(buffers.index_count % 3, 0);

        // LOD 2 por la misma frontera FFI: la skirt del perímetro deja
        // pares de vértices con la misma XZ separados un voxel LOD (8 m
        // con voxelSize 2.0), el inferior colgando bajo la superficie.
        let mut buffers_lod2 = super::abi::WgMeshBuffers::empty();
        let status = (library.mesh_chunk)(handle, 0, 0, 0, 2, &mut buffers_lod2);
        assert_eq!(
            status,
            Status::Ok as i32,
            "wg_mesh_chunk lod=2 falló: {}",
            library.last_error_text(handle)
        );
        assert!(buffers_lod2.vertex_count > 0);
        assert_eq!(buffers_lod2.index_count % 3, 0);
        let pos2 =
            std::slice::from_raw_parts(buffers_lod2.positions, buffers_lod2.vertex_count * 3);
        let drops = (0..buffers_lod2.vertex_count).any(|i| {
            let (x, y, z) = (pos2[i * 3], pos2[i * 3 + 1], pos2[i * 3 + 2]);
            (0..buffers_lod2.vertex_count).any(|j| {
                pos2[j * 3] == x
                    && pos2[j * 3 + 2] == z
                    && (pos2[j * 3 + 1] - y - 8.0).abs() < 1.0e-3
            })
        });
        assert!(drops, "lod=2 sin skirt de perímetro en el buffer FFI");
        (library.free_mesh_buffers)(&buffers_lod2);

        // La posición del primer vértice debe estar dentro de los límites.
        // El apoyo en el suelo (y = 0) lo aplica el engine al colocar el chunk.
        let x = *buffers.positions;
        let y = *buffers.positions.add(1);
        assert!((-1.0..=257.0).contains(&x), "x={x} fuera de los límites");
        assert!((-1.0..=97.0).contains(&y), "y={y} fuera de los límites");

        (library.free_mesh_buffers)(&buffers);
        (library.world_free)(handle);
    }
}

#[test]
fn queue_pop_yields_highest_nearest_chunk_first() {
    let mut pending = vec![
        super::PendingChunk {
            key: (0, 0, 0),
            lod: 0,
        },
        super::PendingChunk {
            key: (4, 1, 0),
            lod: 0,
        },
        super::PendingChunk {
            key: (0, 3, 0),
            lod: 0,
        },
    ];
    super::finalize_pending(
        &mut pending,
        32.0,
        glam::Vec3::ZERO,
        glam::Vec3::ZERO,
        false,
    );
    let first = pending.pop().expect("la cola no está vacía");
    assert_eq!(first.key.1, 3, "la capa más alta sale primero");
    assert_eq!(first.lod, 0);
}

#[test]
fn terrain_lod_por_distancia_xz_con_boundaries_por_celda() {
    // Celda de 32 m (voxel de 1 m): mandan los mínimos en metros.
    assert_eq!(super::terrain_lod_for_distance(0.0, 32.0, true), 0);
    assert_eq!(super::terrain_lod_for_distance(127.9, 32.0, true), 0);
    assert_eq!(super::terrain_lod_for_distance(128.0, 32.0, true), 1);
    assert_eq!(super::terrain_lod_for_distance(255.9, 32.0, true), 1);
    assert_eq!(super::terrain_lod_for_distance(256.0, 32.0, true), 2);
    assert_eq!(super::terrain_lod_for_distance(10_000.0, 32.0, true), 2);

    // Celda de 64 m (voxel de 2 m): mandan las celdas (4 y 8).
    assert_eq!(super::terrain_lod_for_distance(200.0, 64.0, true), 0);
    assert_eq!(super::terrain_lod_for_distance(255.9, 64.0, true), 0);
    assert_eq!(super::terrain_lod_for_distance(256.0, 64.0, true), 1);
    assert_eq!(super::terrain_lod_for_distance(511.9, 64.0, true), 1);
    assert_eq!(super::terrain_lod_for_distance(512.0, 64.0, true), 2);

    // Sin flag, todo LOD 0 (comportamiento previo).
    assert_eq!(super::terrain_lod_for_distance(10_000.0, 32.0, false), 0);
    // Entradas degeneradas: resolución completa, nunca grueso a ciegas.
    assert_eq!(super::terrain_lod_for_distance(f32::NAN, 32.0, true), 0);
    assert_eq!(super::terrain_lod_for_distance(10_000.0, 0.0, true), 0);
}

#[test]
fn finalize_pending_asigna_lod_por_distancia_xz_a_la_camara() {
    // Cámara en el centro del chunk (0, ·, 0); celda de 32 m.
    let camera = glam::Vec3::new(16.0, 0.0, 16.0);
    let key = |c: &Vec<super::PendingChunk>, k: (i32, i32, i32)| {
        c.iter().find(|p| p.key == k).expect("chunk presente").lod
    };
    let mut pending = vec![
        super::PendingChunk {
            key: (0, 0, 0),
            lod: 0,
        },
        // Misma XZ que el de la cámara pero 9 capas arriba: la distancia
        // XZ es 0 y el LOD debe ser 0 aunque la 3D supere el umbral.
        super::PendingChunk {
            key: (0, 9, 0),
            lod: 0,
        },
        // Centro a 128 m en XZ (4 celdas): primer anillo LOD 1.
        super::PendingChunk {
            key: (4, 0, 0),
            lod: 0,
        },
        // Centro a 256 m en XZ (8 celdas): LOD 2.
        super::PendingChunk {
            key: (8, 0, 0),
            lod: 0,
        },
        super::PendingChunk {
            key: (0, 0, 8),
            lod: 0,
        },
    ];
    super::finalize_pending(&mut pending, 32.0, camera, glam::Vec3::ZERO, true);
    assert_eq!(key(&pending, (0, 0, 0)), 0);
    assert_eq!(key(&pending, (0, 9, 0)), 0, "la política es XZ, no 3D");
    assert_eq!(key(&pending, (4, 0, 0)), 1);
    assert_eq!(key(&pending, (8, 0, 0)), 2);
    assert_eq!(key(&pending, (0, 0, 8)), 2);

    // Con el flag apagado, la asignación vuelve al 0 fijo anterior.
    for chunk in &mut pending {
        chunk.lod = 9;
    }
    super::finalize_pending(&mut pending, 32.0, camera, glam::Vec3::ZERO, false);
    assert!(pending.iter().all(|c| c.lod == 0));
}

#[test]
fn la_config_sin_lod_enabled_parsea_como_apagado() {
    let sin_flag: super::WgConfigLite = serde_json::from_str(
        r#"{"bounds":{"width":100.0,"length":80.0,"height":96.0},"resolution":{"voxelSize":2.0}}"#,
    )
    .expect("config sin lodEnabled debe parsear");
    assert!(!sin_flag.resolution.lod_enabled);
    let con_flag: super::WgConfigLite = serde_json::from_str(
        r#"{"bounds":{"width":100.0,"length":80.0,"height":96.0},"resolution":{"voxelSize":2.0,"lodEnabled":true}}"#,
    )
    .expect("config con lodEnabled debe parsear");
    assert!(con_flag.resolution.lod_enabled);
}

#[test]
fn dll_rejects_invalid_config() {
    let Some(path) = dll_path() else {
        return;
    };
    let library = WorldgenLibrary::load(&path).expect("la DLL debe cargar");
    let bad = "{ no es json }";
    // # Seguridad: buffer de solo lectura de `bad.len()` bytes.
    let handle = unsafe { (library.world_create)(bad.as_ptr(), bad.len()) };
    assert!(handle.is_null(), "config inválida debe rechazarse");
}
