use super::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rai-config-base-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_shape_asset(path: &Path, side: u32, bake_tier: u16) {
    let input = rai_engine_core::assets::BakeInput {
        category: 0,
        source_ext: rai_engine_core::assets::SourceExt::Unknown,
        source_size: 1,
        source_mtime_secs: 0,
        source_sha256: None,
        bake_tier,
        textures: vec![rai_engine_core::assets::RtexData {
            width: side,
            height: side,
            texture_format: rai_engine_core::assets::TextureFormat::Bc7Unorm,
            compression_type: rai_engine_core::assets::CompressionType::None,
            mips: Vec::new(),
        }],
        materials: Vec::new(),
        editor_parts: Vec::new(),
        play_parts: None,
        skinned_parts: None,
        skeleton: None,
        clips: Vec::new(),
    };
    let mut bytes = Vec::new();
    rai_engine_core::assets::write_raiasset(&mut bytes, &input).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn shape_side(path: &Path) -> Option<u32> {
    rai_engine_core::assets::read_raiasset_texture_side(path)
}

#[test]
fn shape_texture_tier_selection_uses_real_sides_never_downgrades() {
    let dir = TempDir::new("select");
    let base = dir.0.join("shape.raiasset");
    write_shape_asset(&base, 2048, 4096);
    write_shape_asset(&dir.0.join("shape_t2048.raiasset"), 2048, 2048);
    write_shape_asset(&dir.0.join("shape_t4096.raiasset"), 2048, 4096);
    write_shape_asset(&dir.0.join("shape_t1024.raiasset"), 1024, 1024);
    write_shape_asset(&dir.0.join("shape_t512.raiasset"), 512, 512);

    let resolve = |desired: u32| State::resolve_shape_texture_tier_path(&base, desired);
    assert_eq!(resolve(4096), base);
    assert_eq!(resolve(2048), base);
    assert_eq!(shape_side(&resolve(1500)), Some(2048));
    assert_eq!(resolve(1500), base);
    assert_eq!(shape_side(&resolve(1024)), Some(1024));
    assert_eq!(shape_side(&resolve(800)), Some(1024));
    assert_eq!(shape_side(&resolve(512)), Some(512));
    assert_eq!(shape_side(&resolve(256)), Some(512));
}

#[test]
fn shape_texture_missing_base_keeps_best_available_tier() {
    let dir = TempDir::new("missing");
    let base = dir.0.join("gone.raiasset");
    write_shape_asset(&dir.0.join("gone_t512.raiasset"), 512, 512);
    write_shape_asset(&dir.0.join("gone_t1024.raiasset"), 1024, 1024);
    write_shape_asset(&dir.0.join("gone_t2048.raiasset"), 2048, 2048);

    let resolve = |desired: u32| State::resolve_shape_texture_tier_path(&base, desired);
    assert_eq!(shape_side(&resolve(4096)), Some(2048));
    assert_eq!(shape_side(&resolve(1500)), Some(2048));
    assert_eq!(shape_side(&resolve(1024)), Some(1024));
    assert_eq!(shape_side(&resolve(600)), Some(1024));
    assert_eq!(shape_side(&resolve(256)), Some(512));
}

#[test]
fn shape_texture_3000_side_selects_exact_tiers_and_base_above_base() {
    let dir = TempDir::new("3000");
    let base = dir.0.join("odd.raiasset");
    write_shape_asset(&base, 3000, 4096);
    for side in [2048u32, 1024, 512] {
        write_shape_asset(
            &dir.0.join(format!("odd_t{side}.raiasset")),
            side,
            side as u16,
        );
    }
    let resolve = |desired: u32| State::resolve_shape_texture_tier_path(&base, desired);
    assert_eq!(resolve(4096), base);
    assert_eq!(resolve(3000), base);
    assert_eq!(shape_side(&resolve(2048)), Some(2048));
    assert_eq!(shape_side(&resolve(2000)), Some(2048));
    assert_eq!(shape_side(&resolve(1024)), Some(1024));
    assert_eq!(shape_side(&resolve(512)), Some(512));
}

#[test]
fn demo_textures_are_available_and_decodable() {
    let dir = State::resolve_engine_assets_dir()
        .unwrap_or_else(|| panic!("no se encontró la carpeta assets del motor"));
    for rel in [
        "texture-library/masonry/Brick Wall-2.jpg",
        "texture-library/organic/Football-1.jpg",
    ] {
        let path = dir.join(rel);
        let img = image::open(&path)
            .unwrap_or_else(|error| panic!("textura ilegible {}: {error}", path.display()))
            .to_rgba8();
        let (w, h) = img.dimensions();
        assert!(w > 0 && h > 0, "{rel} vacía");
        assert_eq!(img.as_raw().len(), (w * h * 4) as usize, "{rel} RGBA");
    }
}
