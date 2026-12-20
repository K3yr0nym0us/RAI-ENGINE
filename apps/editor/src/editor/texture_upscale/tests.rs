use super::{
    FinishedPart, JobState, ModelTextureInfo, PackRecord, PackReview, PackReviewItem, PackState,
    TextureUpscaleState, apply_pack_to_glb, available_model_categories, ensure_selection_in_filter,
    extract_rgba, filtered_model_entries, list_model_textures, next_tier_for, pack_button_enabled,
    pack_part_caption, pack_summary, pixels_are_all_transparent_black, replace_glb_embedded_image,
    target_dimensions, tier_label, vram_budget_cap_mb, vram_budget_label, vram_budget_options_mb,
};

pub(super) use super::glb::{build_glb, encode_png_rgba};
pub(super) use super::preview::{PreviewData, crop_rects, make_crop_pair, make_preview};
pub(super) use super::worker::TempFileGuard;

pub(super) use serde_json::json;
pub(super) use std::path::{Path, PathBuf};

pub(super) fn tex(index: usize, width: u32, height: u32, embedded: bool) -> ModelTextureInfo {
    ModelTextureInfo {
        index,
        label: format!("t{index}"),
        width,
        height,
        tier_side: rai_plugin_api::texture_upscale::tier_covering(width.max(height)),
        embedded,
    }
}

/// Serializes tests that override the process-wide startup extract dir.
static STARTUP_CONFIG_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_startup_config_test() -> std::sync::MutexGuard<'static, ()> {
    STARTUP_CONFIG_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn png_of(width: u32, height: u32, px: [u8; 4]) -> Vec<u8> {
    let mut rgba = Vec::new();
    for _ in 0..width * height {
        rgba.extend_from_slice(&px);
    }
    encode_png_rgba(&rgba, width, height).expect("png")
}

fn fixture_glb(png: &[u8]) -> Vec<u8> {
    let json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": png.len()}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": png.len()}],
        "images": [{"mimeType": "image/png", "name": "albedo", "bufferView": 0}],
        "materials": [{
            "name": "Hero",
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}},
        }],
        "textures": [{"source": 0}],
    });
    build_glb(&json, png)
}

fn fixture_glb_two(first: &[u8], second: &[u8]) -> Vec<u8> {
    let mut bin = first.to_vec();
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let second_offset = bin.len();
    bin.extend_from_slice(second);
    let json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": bin.len()}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": first.len()},
            {"buffer": 0, "byteOffset": second_offset, "byteLength": second.len()},
        ],
        "images": [
            {"mimeType": "image/png", "name": "albedo", "bufferView": 0},
            {"mimeType": "image/png", "name": "normal", "bufferView": 1},
        ],
        "materials": [{
            "name": "Hero",
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}},
            "normalTexture": {"index": 1},
        }],
        "textures": [{"source": 0}, {"source": 1}],
    });
    build_glb(&json, &bin)
}

fn review_item(image_index: usize, temp_png: PathBuf) -> PackReviewItem {
    PackReviewItem {
        label: format!("t{image_index}"),
        image_index,
        src_width: 2,
        src_height: 2,
        dst_width: 4,
        dst_height: 4,
        temp_png,
        before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
        after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
        crop_before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
        crop_after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
    }
}

/// No pack artifact may ever remain in `dir`: no `.bak` beside the
/// source GLB and no `.tmp-upscale` sibling beside the enhanced copy
/// (a missing dir trivially has none).
fn assert_no_pack_artifacts(dir: &Path) {
    if !dir.exists() {
        return;
    }
    for entry in std::fs::read_dir(dir).expect("read dir") {
        let name = entry
            .expect("dir entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        assert!(
            !name.ends_with(".pre-texture-upscale.bak") && !name.contains(".tmp-upscale"),
            "pack artifact left behind in {dir:?}: {name}"
        );
    }
}

/// Drives a background accept to completion the way the editor
/// frame loop does: poll until the worker outcome lands and
/// clears `accepting_pack`.
fn wait_for_accept(state: &mut TextureUpscaleState, pack_id: u64) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while state.accepting_pack == Some(pack_id) && std::time::Instant::now() < deadline {
        state.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    state.poll();
    assert_eq!(
        state.accepting_pack, None,
        "accept must finish before the deadline"
    );
}

mod glb;
mod preview;
mod pure;
mod state_flow;
