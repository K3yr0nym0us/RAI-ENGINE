use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir()
            .join("rai_gltf_import_tests")
            .join(format!("{label}_{}_{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

const GLTF_WITH_TEXTURE_TRANSFORM: &str = r#"{
  "asset": { "version": "2.0" },
  "extensionsUsed": ["KHR_texture_transform"],
  "extensionsRequired": ["KHR_texture_transform"],
  "scene": 0,
  "scenes": [{ "nodes": [0] }],
  "nodes": [{ "mesh": 0 }],
  "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
  "buffers": [{
    "byteLength": 12,
    "uri": "data:application/octet-stream;base64,AAAAAAAAAAAAAAAA"
  }],
  "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 12 }],
  "accessors": [{
    "bufferView": 0,
    "componentType": 5126,
    "count": 1,
    "type": "VEC3",
    "min": [0.0, 0.0, 0.0],
    "max": [0.0, 0.0, 0.0]
  }]
}"#;

const GLB_JSON_WITH_TEXTURE_TRANSFORM: &str = r#"{
  "asset": { "version": "2.0" },
  "extensionsUsed": ["KHR_texture_transform"],
  "extensionsRequired": ["KHR_texture_transform"],
  "scene": 0,
  "scenes": [{ "nodes": [0] }],
  "nodes": [{ "mesh": 0 }],
  "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
  "buffers": [{ "byteLength": 12 }],
  "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 12 }],
  "accessors": [{
    "bufferView": 0,
    "componentType": 5126,
    "count": 1,
    "type": "VEC3",
    "min": [0.0, 0.0, 0.0],
    "max": [0.0, 0.0, 0.0]
  }]
}"#;

fn build_glb(json: &str, bin: Option<&[u8]>) -> Vec<u8> {
    let mut json_bytes = json.as_bytes().to_vec();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let mut chunks = Vec::new();
    chunks.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    chunks.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    chunks.extend_from_slice(&json_bytes);
    if let Some(bin) = bin {
        let mut bin_bytes = bin.to_vec();
        while !bin_bytes.len().is_multiple_of(4) {
            bin_bytes.push(0);
        }
        chunks.extend_from_slice(&(bin_bytes.len() as u32).to_le_bytes());
        chunks.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        chunks.extend_from_slice(&bin_bytes);
    }
    let total = (12 + chunks.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&chunks);
    out
}

#[test]
fn gltf_with_required_texture_transform_imports() {
    let dir = TempDir::new("gltf_transform");
    let path = dir.path.join("model.gltf");
    std::fs::write(&path, GLTF_WITH_TEXTURE_TRANSFORM).expect("write gltf");

    let file = import_gltf_uncached(&path).expect("import gltf");
    assert_eq!(file.doc.meshes().count(), 1);
    assert_eq!(file.buffers.len(), 1);
    assert_eq!(file.buffers[0].0.len(), 12);
}

#[test]
fn glb_with_required_texture_transform_imports() {
    let dir = TempDir::new("glb_transform");
    let path = dir.path.join("model.glb");
    let bin = [0u8; 12];
    let glb = build_glb(GLB_JSON_WITH_TEXTURE_TRANSFORM, Some(&bin));
    std::fs::write(&path, glb).expect("write glb");

    let file = import_gltf_uncached(&path).expect("import glb");
    assert_eq!(file.doc.meshes().count(), 1);
    assert_eq!(file.buffers.len(), 1);
    assert_eq!(file.buffers[0].0.len(), 12);
}

#[test]
fn non_ignorable_required_extension_is_still_rejected() {
    let dir = TempDir::new("gltf_rejected");
    let path = dir.path.join("model.gltf");
    let json = r#"{
      "asset": { "version": "2.0" },
      "extensionsRequired": ["KHR_texture_transform", "KHR_draco_mesh_compression"]
    }"#;
    std::fs::write(&path, json).expect("write gltf");

    let err = match import_gltf_uncached(&path) {
        Ok(_) => panic!("unsupported extension must be rejected"),
        Err(err) => err,
    };
    assert!(err.contains("KHR_draco_mesh_compression"), "{err}");
}
