use super::codec::write_material_chunk;
use super::types::{CHUNK_ENTRY_SIZE, MAX_DECOMPRESSED_CHUNK_BYTES};
use super::*;
use crate::assets::mesh::StaticMeshVertex;
use crate::assets::rtex::RtexData;
use crate::assets::{CompressionType, TextureFormat};

#[test]
fn raiasset_compresses_and_restores_chunks() {
    // 256 vértices idénticos: LZ4 lo reduce mucho, y el lector debe devolver
    // exactamente lo mismo por `chunk_data`.
    let vertex = StaticMeshVertex {
        position: [0.5, 1.0, -2.0],
        normal: [0.0, 1.0, 0.0],
        uv: [0.25, 0.75],
        tangent: [1.0, 0.0, 0.0, 1.0],
    };
    let count = 256usize;
    let input = BakeInput {
        category: 2,
        source_ext: SourceExt::Glb,
        source_size: 1,
        source_mtime_secs: 1,
        source_sha256: None,
        bake_tier: 0,
        textures: Vec::new(),
        materials: Vec::new(),
        editor_parts: vec![BakeMeshPart {
            part_index: 0,
            material_index: 0,
            forward_xz: [0.0, 1.0],
            local_bounds: ([0.0; 3], [1.0; 3]),
            vertices: vec![vertex; count],
            indices: vec![0; count],
            lods: [None, None],
        }],
        play_parts: None,
        skinned_parts: None,
        skeleton: None,
        clips: vec![],
    };

    let mut buf = Vec::new();
    write_raiasset(&mut buf, &input).unwrap();
    let raw_len = (count * std::mem::size_of::<StaticMeshVertex>()) as u64;

    let file = read_raiasset(buf).unwrap();
    let entry = file.chunks_of_type(ChunkType::MeshEditorVert)[0];
    assert!(entry.compressed, "el chunk de vértices debería comprimirse");
    assert!(
        entry.size < raw_len,
        "no se redujo: {} vs {raw_len}",
        entry.size
    );

    let verts = file.read_editor_vertices(entry).unwrap();
    assert_eq!(verts.len(), count);
    assert_eq!(verts[0].position, vertex.position);
    assert_eq!(verts[count - 1].uv, vertex.uv);
}

#[test]
fn raiasset_minimal_roundtrip() {
    let tex = RtexData {
        width: 2,
        height: 2,
        texture_format: TextureFormat::Rgba8UnormSrgb,
        compression_type: CompressionType::None,
        mips: vec![vec![255u8; 16]],
    };
    let input = BakeInput {
        category: 2,
        source_ext: SourceExt::Glb,
        source_size: 1024,
        source_mtime_secs: 1_700_000_000,
        source_sha256: None,
        bake_tier: 1024,
        textures: vec![tex],
        materials: vec![MaterialDesc {
            material_index: 0,
            texture_chunk_index: 0,
            metallic_roughness_texture_chunk_index: 2,
            occlusion_texture_chunk_index: 3,
            emissive_texture_chunk_index: 4,
            normal_texture_chunk_index: 5,
            name: "mat0".into(),
            base_color_factor: [1.0, 0.8, 0.6, 1.0],
            emissive_factor: [0.1, 0.2, 0.3],
            normal_scale: 2.5,
            alpha_mode: 1,
            alpha_cutoff: 0.25,
        }],
        editor_parts: vec![BakeMeshPart {
            part_index: 0,
            material_index: 0,
            forward_xz: [0.0, 1.0],
            local_bounds: ([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]),
            vertices: vec![StaticMeshVertex {
                position: [0.0, 0.0, 0.0],
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 0.0],
                tangent: [1.0, 0.0, 0.0, 1.0],
            }],
            indices: vec![0],
            lods: [None, None],
        }],
        play_parts: None,
        skinned_parts: None,
        skeleton: None,
        clips: vec![],
    };
    let mut buf = Vec::new();
    write_raiasset(&mut buf, &input).unwrap();
    let file = read_raiasset(buf).unwrap();
    assert_eq!(file.header.importer_version, RAI_IMPORTER_VERSION);
    // Los bytes 14..16 de la cabecera declaran el tier.
    assert_eq!(file.header.bake_tier, 1024);
    // Los chunks van alineados a 8 B: es lo que permite castear bloques Pod
    // sin copiar en el siguiente paso del contenedor.
    for entry in &file.chunks {
        assert_eq!(entry.offset % 8, 0, "chunk desalineado: {entry:?}");
        assert!(entry.offset + entry.size <= file.raw_bytes.len() as u64);
    }
    assert!(!file.chunks_of_type(ChunkType::MeshEditorVert).is_empty());
    let mats = file.chunks_of_type(ChunkType::Material);
    assert_eq!(mats.len(), 1);
    let m = crate::assets::read_material_chunk(file.chunk_data(mats[0]).unwrap()).unwrap();
    assert_eq!(m.normal_texture_chunk_index, 5);
    assert_eq!(
        m.normal_scale, 2.5,
        "glTF normalTexture.scale persiste en el chunk"
    );
    assert_eq!(m.alpha_mode, 1, "glTF alphaMode persiste en el chunk");
    assert_eq!(
        m.alpha_cutoff, 0.25,
        "glTF alphaCutoff persiste en el chunk"
    );
    assert_eq!(m.metallic_roughness_texture_chunk_index, 2);
    assert_eq!(m.occlusion_texture_chunk_index, 3);
    assert_eq!(m.emissive_texture_chunk_index, 4);
    let verts = file
        .read_editor_vertices(file.chunks_of_type(ChunkType::MeshEditorVert)[0])
        .unwrap();
    assert_eq!(verts[0].tangent, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn truncated_material_chunk_is_rejected() {
    let desc = MaterialDesc {
        material_index: 7,
        texture_chunk_index: 0,
        metallic_roughness_texture_chunk_index: u32::MAX,
        occlusion_texture_chunk_index: u32::MAX,
        emissive_texture_chunk_index: u32::MAX,
        normal_texture_chunk_index: u32::MAX,
        name: "mat".into(),
        base_color_factor: [1.0; 4],
        emissive_factor: [0.0; 3],
        normal_scale: 1.75,
        alpha_mode: 2,
        alpha_cutoff: 0.1,
    };
    let mut buf = Vec::new();
    write_material_chunk(&mut buf, &desc).unwrap();
    assert!(read_material_chunk(&buf).is_ok());
    for cut in [1, 5, 9] {
        assert!(read_material_chunk(&buf[..buf.len() - cut]).is_err());
    }
}

fn compressed_vertex_input(count: usize) -> BakeInput {
    let vertex = StaticMeshVertex {
        position: [0.5, 1.0, -2.0],
        normal: [0.0, 1.0, 0.0],
        uv: [0.25, 0.75],
        tangent: [1.0, 0.0, 0.0, 1.0],
    };
    BakeInput {
        category: 2,
        source_ext: SourceExt::Glb,
        source_size: 1,
        source_mtime_secs: 1,
        source_sha256: None,
        bake_tier: 0,
        textures: Vec::new(),
        materials: Vec::new(),
        editor_parts: vec![BakeMeshPart {
            part_index: 0,
            material_index: 0,
            forward_xz: [0.0, 1.0],
            local_bounds: ([0.0; 3], [1.0; 3]),
            vertices: vec![vertex; count],
            indices: vec![0; count],
            lods: [None, None],
        }],
        play_parts: None,
        skinned_parts: None,
        skeleton: None,
        clips: vec![],
    }
}

#[test]
fn legacy_fbx_source_ext_is_rejected_with_clear_message() {
    let mut buf = Vec::new();
    write_raiasset(&mut buf, &compressed_vertex_input(1)).unwrap();
    buf[13] = 2;
    let error = read_raiasset(buf).expect_err("legacy FBX source_ext must be rejected");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
    assert!(error.to_string().contains("FBX"), "{error}");
}

#[test]
fn malicious_lz4_prepended_size_is_rejected_without_allocating() {
    let mut buf = Vec::new();
    write_raiasset(&mut buf, &compressed_vertex_input(256)).unwrap();
    let file = read_raiasset(buf.clone()).unwrap();
    let entry = file.chunks_of_type(ChunkType::MeshEditorVert)[0];
    assert!(entry.compressed, "el chunk de vértices debería comprimirse");
    let offset = usize::try_from(entry.offset).unwrap();

    let oversized = u32::try_from(MAX_DECOMPRESSED_CHUNK_BYTES + 1).unwrap();
    let under_cap_but_impossible = u32::try_from(MAX_DECOMPRESSED_CHUNK_BYTES - 1).unwrap();
    for malicious in [0u32, u32::MAX, oversized, under_cap_but_impossible] {
        let mut corrupted = buf.clone();
        corrupted[offset..offset + 4].copy_from_slice(&malicious.to_le_bytes());
        let error =
            read_raiasset(corrupted).expect_err("malicious prepended size must be rejected");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
        assert!(error.to_string().contains("LZ4"), "{error}");
    }
}

#[test]
fn malformed_chunk_bounds_are_rejected_as_invalid_data() {
    let mut buf = Vec::new();
    write_raiasset(&mut buf, &compressed_vertex_input(256)).unwrap();
    let file = read_raiasset(buf.clone()).unwrap();
    let index = file
        .chunks
        .iter()
        .position(|chunk| chunk.chunk_type == ChunkType::MeshEditorVert)
        .expect("vertex chunk present");
    let dir_entry = ASSET_HEADER_SIZE + index * CHUNK_ENTRY_SIZE;

    for (offset, size) in [(u64::MAX, 8u64), (16, u64::MAX), (buf.len() as u64 - 2, 8)] {
        let mut corrupted = buf.clone();
        corrupted[dir_entry + 16..dir_entry + 24].copy_from_slice(&offset.to_le_bytes());
        corrupted[dir_entry + 24..dir_entry + 32].copy_from_slice(&size.to_le_bytes());
        let error =
            read_raiasset(corrupted).expect_err("overflowing chunk bounds must be rejected");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
    }

    for (offset, size) in [(u64::MAX, 8u64), (16, u64::MAX), (buf.len() as u64 + 1, 1)] {
        let entry = ChunkEntry {
            chunk_type: ChunkType::MeshEditorVert,
            chunk_index: 0,
            compressed: false,
            offset,
            size,
        };
        let error = file
            .chunk_data(&entry)
            .expect_err("out-of-range chunk_data must be rejected");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
    }
}

#[test]
fn decompressed_total_budget_is_checked_without_allocating() {
    use super::read::checked_decompressed_total;
    use super::types::MAX_DECOMPRESSED_TOTAL_BYTES;

    let budget = MAX_DECOMPRESSED_TOTAL_BYTES;
    assert_eq!(budget, 2 * 1024 * 1024 * 1024);
    assert_eq!(checked_decompressed_total(0, 1024, budget), Some(1024));
    assert_eq!(
        checked_decompressed_total(budget - 10, 10, budget),
        Some(budget)
    );
    assert_eq!(checked_decompressed_total(budget - 10, 11, budget), None);
    assert_eq!(checked_decompressed_total(u64::MAX - 1, 4, budget), None);
}
