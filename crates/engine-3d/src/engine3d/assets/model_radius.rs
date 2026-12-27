//! Cheap model size probe: reads only the `.raiasset` chunk table and the
//! `MeshPartMeta` chunks, never textures or meshes.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use rai_engine_core::assets::{ASSET_HEADER_SIZE, RAIA_MAGIC};

const CHUNK_ENTRY_BYTES: usize = 32;
const MESH_PART_META_TYPE: u32 = 3;
/// A part meta is 40 bytes; anything far larger is not one.
const MAX_META_BYTES: u64 = 4096;

/// Distance from the model origin to the farthest corner of its part bounds.
/// `None` when the file cannot say, so callers must treat the model as huge.
pub fn read_raiasset_radius(path: &Path) -> Option<f32> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; ASSET_HEADER_SIZE];
    file.read_exact(&mut header).ok()?;
    if &header[0..4] != RAIA_MAGIC {
        return None;
    }
    let chunk_count = u16::from_le_bytes([header[16], header[17]]) as usize;
    let mut table = vec![0u8; chunk_count * CHUNK_ENTRY_BYTES];
    file.read_exact(&mut table).ok()?;

    let mut radius = 0.0f32;
    for entry in table.as_chunks::<CHUNK_ENTRY_BYTES>().0 {
        if u32::from_le_bytes(entry[0..4].try_into().ok()?) != MESH_PART_META_TYPE {
            continue;
        }
        let compressed = entry[8] != 0;
        let offset = u64::from_le_bytes(entry[16..24].try_into().ok()?);
        let size = u64::from_le_bytes(entry[24..32].try_into().ok()?);
        if size > MAX_META_BYTES {
            return None;
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut data = vec![0u8; size as usize];
        file.read_exact(&mut data).ok()?;
        if compressed {
            let expected = u32::from_le_bytes(data.get(..4)?.try_into().ok()?);
            if u64::from(expected) > MAX_META_BYTES {
                return None;
            }
            let mut raw = vec![0u8; expected as usize];
            let written = lz4_flex::decompress_into(&data[4..], &mut raw).ok()?;
            raw.truncate(written);
            data = raw;
        }
        radius = radius.max(meta_radius(&data)?);
    }
    (radius > 0.0 && radius.is_finite()).then_some(radius)
}

fn meta_radius(data: &[u8]) -> Option<f32> {
    let float = |at: usize| -> Option<f32> {
        Some(f32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
    };
    let mut squared = 0.0f32;
    for axis in 0..3 {
        let far = float(16 + axis * 4)?.abs().max(float(28 + axis * 4)?.abs());
        squared += far * far;
    }
    Some(squared.sqrt())
}

#[cfg(test)]
mod tests {
    use rai_engine_core::assets::{BakeInput, BakeMeshPart, SourceExt, write_raiasset};

    use super::read_raiasset_radius;

    #[test]
    fn radius_reaches_the_farthest_bounds_corner() {
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Glb,
            source_size: 0,
            source_mtime_secs: 0,
            source_sha256: None,
            bake_tier: 0,
            textures: Vec::new(),
            materials: Vec::new(),
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 0,
                forward_xz: [0.0, 1.0],
                local_bounds: ([-3.0, 0.0, 0.0], [1.0, 4.0, 0.0]),
                vertices: Vec::new(),
                indices: Vec::new(),
                lods: [None, None],
            }],
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: Vec::new(),
        };
        let mut bytes = Vec::new();
        write_raiasset(&mut bytes, &input).expect("write");
        let path = std::env::temp_dir().join(format!("rai_radius_{}.raiasset", std::process::id()));
        std::fs::write(&path, bytes).expect("disk");
        let radius = read_raiasset_radius(&path);
        let _ = std::fs::remove_file(&path);
        assert!((radius.expect("radius") - 5.0).abs() < 1e-4);
    }
}
