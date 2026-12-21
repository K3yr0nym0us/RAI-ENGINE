use super::*;
use rai_engine_core::assets::{StaticMeshVertex, TextureFormat};
use std::path::Path;
use std::sync::Arc;

use crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart;
use crate::engine3d::config_3d::model_asset::MaterialTextureCpu;

fn vertex(position: [f32; 3], uv: [f32; 2]) -> StaticMeshVertex {
    StaticMeshVertex {
        position,
        normal: [0.0, 1.0, 0.0],
        uv,
        tangent: [1.0, 0.0, 0.0, 1.0],
    }
}

/// Clave de posición con tolerancia, para comparar triángulos sin orden.
fn key(position: [f32; 3]) -> [i64; 3] {
    [0, 1, 2].map(|i| (position[i] as f64 * 1e6).round() as i64)
}

fn triangle_set(vertices: &[StaticMeshVertex], indices: &[u32]) -> Vec<[[i64; 3]; 3]> {
    let mut tris: Vec<[[i64; 3]; 3]> = indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| {
            let mut corners = [
                key(vertices[tri[0] as usize].position),
                key(vertices[tri[1] as usize].position),
                key(vertices[tri[2] as usize].position),
            ];
            corners.sort();
            corners
        })
        .collect();
    tris.sort();
    tris
}

fn grid_mesh() -> (Vec<StaticMeshVertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    for z in 0..3 {
        for x in 0..3 {
            vertices.push(vertex(
                [x as f32, 0.0, z as f32],
                [x as f32 * 0.5, z as f32 * 0.5],
            ));
        }
    }
    // 8 quads en orden disperso para que el optimizador tenga algo que reordenar.
    let quads = [(3, 4, 0, 1), (6, 7, 3, 4), (1, 2, 4, 5), (4, 5, 7, 8)];
    let mut indices = Vec::new();
    for (a, b, c, d) in quads {
        indices.extend_from_slice(&[a, b, c, c, b, d]);
    }
    (vertices, indices)
}

#[test]
fn meshopt_reorder_preserves_triangles() {
    let (mut vertices, mut indices) = grid_mesh();
    let before = triangle_set(&vertices, &indices);

    optimize_part_gpu_order(&mut vertices, &mut indices);

    assert_eq!(indices.len(), before.len() * 3);
    assert_eq!(triangle_set(&vertices, &indices), before);
    assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
}

#[test]
fn meshopt_drops_unused_vertices() {
    let (mut vertices, mut indices) = grid_mesh();
    let used = triangle_set(&vertices, &indices)
        .iter()
        .flatten()
        .collect::<std::collections::HashSet<_>>()
        .len();
    for extra in 0..4 {
        vertices.push(vertex([9.0 + extra as f32, 0.0, 9.0], [0.0, 0.0]));
    }

    optimize_part_gpu_order(&mut vertices, &mut indices);

    assert_eq!(vertices.len(), used);
}

#[test]
fn meshopt_merges_duplicate_vertices() {
    // Quad sin indexar: 6 esquinas con solo 4 posiciones distintas.
    let mut vertices = vec![
        vertex([0.0, 0.0, 0.0], [0.0, 0.0]),
        vertex([1.0, 0.0, 0.0], [1.0, 0.0]),
        vertex([1.0, 1.0, 0.0], [1.0, 1.0]),
        vertex([0.0, 0.0, 0.0], [0.0, 0.0]),
        vertex([1.0, 1.0, 0.0], [1.0, 1.0]),
        vertex([0.0, 1.0, 0.0], [0.0, 1.0]),
    ];
    let mut indices = vec![0, 1, 2, 3, 4, 5];

    optimize_part_gpu_order(&mut vertices, &mut indices);

    assert_eq!(
        vertices.len(),
        4,
        "las esquinas compartidas deben fusionarse"
    );
    assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
}

/// Grid de (side+1)² vértices con 2 triángulos por celda.
fn grid(side: usize) -> (Vec<StaticMeshVertex>, Vec<u32>) {
    let mut vertices = Vec::with_capacity((side + 1) * (side + 1));
    for z in 0..=side {
        for x in 0..=side {
            vertices.push(vertex(
                [x as f32, 0.0, z as f32],
                [x as f32 / side as f32, z as f32 / side as f32],
            ));
        }
    }
    let at = |x: usize, z: usize| (z * (side + 1) + x) as u32;
    let mut indices = Vec::with_capacity(side * side * 6);
    for z in 0..side {
        for x in 0..side {
            indices.extend_from_slice(&[
                at(x, z),
                at(x, z + 1),
                at(x + 1, z + 1),
                at(x, z),
                at(x + 1, z + 1),
                at(x + 1, z),
            ]);
        }
    }
    (vertices, indices)
}

#[test]
fn baked_lods_shrink_and_stay_valid() {
    let (vertices, indices) = grid(48); // 2401 vértices, 4608 triángulos
    assert!(vertices.len() > LOD_MIN_VERTICES);

    let lods = bake_static_lods(&vertices, &indices);

    let lod1 = lods[0].as_ref().expect("LOD1 horneado");
    let lod2 = lods[1].as_ref().expect("LOD2 horneado");
    assert!(lod1.indices.len() < indices.len(), "LOD1 no redujo");
    assert!(
        lod2.indices.len() <= lod1.indices.len(),
        "LOD2 debe ser igual o más agresivo que LOD1"
    );
    // La compactación deja solo los vértices que la variante usa.
    for lod in [lod1, lod2] {
        assert!(lod.vertices.len() <= vertices.len());
        assert!(
            lod.indices
                .iter()
                .all(|&i| (i as usize) < lod.vertices.len())
        );
        assert!(lod.indices.len().is_multiple_of(3));
    }
}

#[test]
fn small_parts_get_no_lods() {
    let (vertices, indices) = grid(8); // 81 vértices: por debajo del umbral
    assert!(
        bake_static_lods(&vertices, &indices)
            .iter()
            .all(Option::is_none)
    );
}

#[test]
fn meshopt_skips_invalid_input() {
    let (mut vertices, mut indices) = grid_mesh();
    indices[0] = vertices.len() as u32 + 10;
    let before = indices.clone();

    optimize_part_gpu_order(&mut vertices, &mut indices);

    assert_eq!(indices, before, "los índices inválidos no deben tocarse");
}

fn material_texture(width: u32, height: u32, rgba: &[u8]) -> MaterialTextureCpu {
    MaterialTextureCpu {
        rgba: std::sync::Arc::from(rgba),
        width,
        height,
        layer_mips: None,
        encoded_chain: None,
    }
}

/// Imagen con variación espacial para que BC7 no comprima todo a un color.
fn pattern_rgba(seed: u32, side: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            rgba.extend_from_slice(&[
                ((x * 7 + seed * 13) % 256) as u8,
                ((y * 11 + seed * 5) % 256) as u8,
                ((x * y + seed * 3) % 256) as u8,
                255,
            ]);
        }
    }
    rgba
}

fn textured_part(material_index: u32) -> CpuModelMeshPart {
    CpuModelMeshPart {
        vertices: Vec::new(),
        indices: Vec::new(),
        lods: [None, None],
        material_index,
        texture: Arc::new(material_texture(64, 64, &pattern_rgba(material_index, 64))),
        metallic_roughness_texture: Some(Arc::new(material_texture(
            64,
            64,
            &pattern_rgba(material_index + 20, 64),
        ))),
        occlusion_texture: None,
        emissive_texture: Some(Arc::new(material_texture(
            64,
            64,
            &pattern_rgba(material_index + 40, 64),
        ))),
        normal_texture: Some(Arc::new(material_texture(64, 64, &flat_normal_rgba(64)))),
        forward_xz: glam::Vec2::new(0.0, 1.0),
        local_bounds: ([0.0; 3], [1.0; 3]),
        roughness: 0.5,
        metallic: 0.0,
        ior: 1.5,
        base_color_factor: [1.0; 4],
        emissive_factor: [0.0; 3],
        normal_scale: 1.0,
        alpha_mode: 0,
        alpha_cutoff: 0.5,
    }
}

#[test]
fn bake_threads_always_leave_cores_for_the_ui() {
    // Casos del brief: nunca menos de 1 y siempre dos núcleos libres (uno
    // cuando la máquina no tiene más).
    assert_eq!(super::bake_threads(1), 1);
    assert_eq!(super::bake_threads(2), 1);
    assert_eq!(super::bake_threads(4), 2);
    assert_eq!(super::bake_threads(8), 6);
    assert_eq!(super::bake_threads(32), 30);
}

#[test]
fn bake_is_byte_deterministic_with_parallel_texture_encoding() {
    let parts: Vec<CpuModelMeshPart> = (0..5u32).map(textured_part).collect();
    let source = Path::new("modelo_determinista.glb");
    let first = build_bake_input(source, None, &parts, None, None);
    // Otra pasada: la compresión BC7/BC5 corre en paralelo; el orden de los
    // chunks debe depender del orden de aparición, no del fin de cada hilo.
    let second = build_bake_input(source, None, &parts, None, None);
    assert_eq!(first.textures.len(), second.textures.len());

    let mut a = Vec::new();
    rai_engine_core::assets::write_raiasset(&mut a, &first).expect("write a");
    let mut b = Vec::new();
    rai_engine_core::assets::write_raiasset(&mut b, &second).expect("write b");
    assert_eq!(a, b, "dos bakes del mismo modelo difieren");
}

/// Cadena cuadrada descendente (side → 1) con variación espacial por nivel.
fn chained_texture(side: u32, seed: u32) -> MaterialTextureCpu {
    let mut mips = Vec::new();
    let mut current = side;
    loop {
        mips.push(pattern_rgba(seed + current, current));
        if current == 1 {
            break;
        }
        current = (current / 2).max(1);
    }
    MaterialTextureCpu {
        rgba: std::sync::Arc::from(pattern_rgba(seed, side)),
        width: side,
        height: side,
        layer_mips: Some(Arc::new(mips)),
        encoded_chain: None,
    }
}

fn tier_test_parts() -> Vec<CpuModelMeshPart> {
    let mut part = textured_part(0);
    part.texture = Arc::new(chained_texture(256, 7));
    vec![part]
}

#[test]
fn tier_bake_drops_every_mip_above_the_tier_side() {
    let parts = tier_test_parts();
    let input = build_bake_input_for_tier(
        Path::new("modelo_por_tier.glb"),
        None,
        &parts,
        None,
        None,
        64,
    );
    // El asset declara el tier y ninguna textura guarda mips por encima.
    assert_eq!(input.bake_tier, 64);
    assert_eq!(
        input.textures[0].width, 64,
        "el mip 0 pasa a ser el del tier"
    );
    assert_eq!(input.textures[0].mips.len(), 7, "64, 32, 16, 8, 4, 2 y 1");
    for tex in &input.textures {
        assert!(
            tex.width.max(tex.height) <= 64,
            "textura por encima del tier: {}x{}",
            tex.width,
            tex.height
        );
        assert_eq!(
            tex.mips[0].len(),
            tex.texture_format.mip_len(tex.width, tex.height)
        );
    }

    // Tras el contenedor: la cabecera conserva el tier y los .rtex tampoco
    // traen niveles superiores.
    let mut buf = Vec::new();
    rai_engine_core::assets::write_raiasset(&mut buf, &input).expect("write");
    let file = rai_engine_core::assets::read_raiasset(buf).expect("read");
    assert_eq!(file.header.bake_tier, 64);
    for entry in file.chunks_of_type(rai_engine_core::assets::ChunkType::Texture) {
        let tex = file.read_texture(entry).expect("texture");
        assert!(tex.width.max(tex.height) <= 64);
        assert_eq!(
            tex.mips[0].len(),
            tex.texture_format.mip_len(tex.width, tex.height)
        );
    }
}

#[test]
fn tier_bake_is_byte_deterministic_for_the_same_model_and_tier() {
    let parts = tier_test_parts();
    let source = Path::new("modelo_por_tier.glb");
    let first = build_bake_input_for_tier(source, None, &parts, None, None, 128);
    let second = build_bake_input_for_tier(source, None, &parts, None, None, 128);
    let mut a = Vec::new();
    rai_engine_core::assets::write_raiasset(&mut a, &first).expect("write a");
    let mut b = Vec::new();
    rai_engine_core::assets::write_raiasset(&mut b, &second).expect("write b");
    assert_eq!(a, b, "dos bakes del mismo tier difieren");
    assert_eq!(first.bake_tier, 128);
}

/// Normal map plano lineal (128,128,255) tal cual lo deja el import de
/// glTF/FBX (ya sin reescritura sRGB de los datos).
fn flat_normal_rgba(side: u32) -> Vec<u8> {
    [128u8, 128, 255, 255].repeat((side * side) as usize)
}

/// Medición manual del bake por tier con el modelo real del repo.
///
/// ```text
/// cargo test -p rai-engine-3d measure_fsb_operator_tiers -- --ignored --nocapture
/// ```
#[test]
#[ignore = "medición manual del bake por tier (dev/3D Models/GLB/Characters/fsb_operator.glb)"]
fn measure_fsb_operator_tiers() {
    use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

    let glb = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../dev/3D Models/GLB/Characters/fsb_operator.glb");
    if !glb.is_file() {
        eprintln!("[medición] falta {}", glb.display());
        return;
    }

    let started = std::time::Instant::now();
    let (parts, anim_asset, play_parts) =
        preload_model_cpu_bundle(&glb, ModelPreloadOptions::library(None)).expect("precarga");
    println!(
        "[medición] malla y texturas: {} ms (partes={})",
        started.elapsed().as_millis(),
        parts.len()
    );

    let started = std::time::Instant::now();
    let prepared = PreparedBake::new(
        &glb,
        None,
        &parts,
        play_parts.as_deref(),
        anim_asset.as_deref(),
    );
    println!(
        "[medición] preparación del bake: {} ms (texturas={} materiales={})",
        started.elapsed().as_millis(),
        prepared.texture_count(),
        prepared.material_count()
    );

    let dir = std::env::temp_dir().join(format!("rai_medicion_tiers_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    // `0` es el bake de cadena completa que hacía el import antes del cambio.
    for tier in [0u16, 512, 1024, 2048, 4096] {
        let started = std::time::Instant::now();
        // Mismo pool acotado que el import real.
        let input = super::install_bake_pool(|| prepared.input_for_tier(tier));
        let encode_ms = started.elapsed().as_millis();
        let path = dir.join(format!("fsb_operator_t{tier}.raiasset"));
        let started = std::time::Instant::now();
        bake_to_raiasset(&path, &input).expect("bake del tier");
        let write_ms = started.elapsed().as_millis();
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        println!(
            "[medición] tier {tier:>4}: texturas {encode_ms:>6} ms, escritura {write_ms:>5} ms, {bytes} B"
        );
    }

    // Lo que hace el import: el tier activo primero y los superiores después,
    // todos en un solo recorrido paralelo.
    let outputs: Vec<(u16, std::path::PathBuf)> = [2048u16, 4096]
        .into_iter()
        .map(|tier| (tier, dir.join(format!("lote_fsb_t{tier}.raiasset"))))
        .collect();
    let started = std::time::Instant::now();
    let results = super::install_bake_pool(|| prepared.bake_tiers_to_disk(&outputs));
    println!(
        "[medición] lote 2048+4096 en un recorrido: {} ms (fallos={})",
        started.elapsed().as_millis(),
        results
            .iter()
            .filter(|(_, outcome)| outcome.is_err())
            .count()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn normal_maps_bake_to_bc5_and_the_rest_to_bc7() {
    let normal = material_texture(64, 64, &flat_normal_rgba(64));

    let rtex = texture_to_rtex(&normal, TextureSemantic::Normal, 4096);
    assert_eq!(rtex.texture_format, TextureFormat::Bc5Unorm);
    assert_eq!(rtex.mips[0].len(), TextureFormat::Bc5Unorm.mip_len(64, 64));
    // Ida y vuelta: el plano debe sobrevivir con el azul reconstruido.
    let decoded = super::super::bcn::decode_rtex_mips(&rtex);
    assert_eq!(decoded[0].len(), 64 * 64 * 4);
    for (channel, expected) in [128i32, 128, 255, 255].into_iter().enumerate() {
        let value = decoded[0][channel] as i32;
        assert!(
            (value - expected).abs() <= 4,
            "canal {channel}: {value} vs {expected}"
        );
    }

    // La misma imagen en el canal de albedo sigue en BC7.
    let rtex = texture_to_rtex(&normal, TextureSemantic::Albedo, 4096);
    assert_eq!(rtex.texture_format, TextureFormat::Bc7Unorm);

    // Y como no lleva normal map, el canal de normales tampoco va a BC5.
    let albedo = material_texture(64, 64, &[200u8, 40, 40, 255].repeat(64 * 64));
    let rtex = texture_to_rtex(&albedo, TextureSemantic::Normal, 4096);
    assert_eq!(rtex.texture_format, TextureFormat::Bc7Unorm);
}

/// Textura con cadena de mips completa de `side` (como las del importador GLB).
fn chain_texture(side: u32) -> MaterialTextureCpu {
    let chain =
        crate::engine3d::texture::build_layer_mip_chain_timed(pattern_rgba(3, side), side, side);
    MaterialTextureCpu {
        rgba: std::sync::Arc::from(chain.mips[0].as_slice()),
        width: side,
        height: side,
        layer_mips: Some(std::sync::Arc::new(chain.mips)),
        encoded_chain: None,
    }
}

#[test]
fn a_2k_source_is_never_upscaled_to_the_4k_tier() {
    let tex = chain_texture(2048);
    // Tier Ultra: la cadena se guarda 2K tal cual, no se estira a 4K.
    let rtex = texture_to_rtex(&tex, TextureSemantic::Albedo, 4096);
    assert_eq!((rtex.width, rtex.height), (2048, 2048));
    assert_eq!(
        rtex.mips[0].len(),
        TextureFormat::Bc7Unorm.mip_len(2048, 2048)
    );
    // Y en un tier mayor que la fuente imaginaria tampoco cambiaría.
    assert_eq!(rtex.width, 2048);
}

#[test]
fn lower_tiers_are_still_baked_from_a_larger_source() {
    let tex = chain_texture(2048);
    // Tier 1024: se recorta la misma cadena al mip 1024 y se comprime.
    let rtex = texture_to_rtex(&tex, TextureSemantic::Albedo, 1024);
    assert_eq!((rtex.width, rtex.height), (1024, 1024));
    assert_eq!(
        rtex.mips[0].len(),
        TextureFormat::Bc7Unorm.mip_len(1024, 1024)
    );
    // Tier 2K: la fuente entera.
    let rtex = texture_to_rtex(&tex, TextureSemantic::Albedo, 2048);
    assert_eq!((rtex.width, rtex.height), (2048, 2048));
    // Tier 512: el más bajo sigue disponible.
    let rtex = texture_to_rtex(&tex, TextureSemantic::Albedo, 512);
    assert_eq!((rtex.width, rtex.height), (512, 512));
}
