use super::*;

#[test]
fn vram_budget_cap_is_floor_80_percent_of_total() {
    assert_eq!(vram_budget_cap_mb(8192), 6553);
    assert_eq!(vram_budget_cap_mb(0), 0);
    // 8192 detected: the largest step under the cap is 6144.
    assert_eq!(
        vram_budget_options_mb(8192),
        vec![0, 512, 1024, 2048, 3072, 4096, 6144]
    );
}

#[test]
fn vram_budget_options_unknown_or_tiny_total_is_auto_only() {
    assert_eq!(vram_budget_options_mb(0), vec![0]);
    // floor(512 * 0.8) = 409 < 512, so even the smallest step is out.
    assert_eq!(vram_budget_options_mb(512), vec![0]);
    // Boundary: floor(640 * 0.8) = 512 admits the smallest step.
    assert_eq!(vram_budget_options_mb(640), vec![0, 512]);
}

#[test]
fn vram_budget_labels_use_gb_only_for_whole_gib() {
    assert_eq!(vram_budget_label(512), "512 MB");
    assert_eq!(vram_budget_label(1024), "1 GB");
    assert_eq!(vram_budget_label(3072), "3 GB");
    assert_eq!(vram_budget_label(10240), "10 GB");
    assert_eq!(vram_budget_label(1536), "1536 MB");
}

#[test]
fn auto_budget_preserves_detected_tile_bands() {
    let tile_for = |vram_mb: u64| {
        TextureUpscaleState {
            vram_mb,
            ..Default::default()
        }
        .tile_side()
    };
    assert_eq!(tile_for(4096), 256);
    assert_eq!(tile_for(8192), 512);
    assert_eq!(tile_for(16384), 1024);
    assert_eq!(tile_for(0), 256); // unknown VRAM: conservative tiles
}

#[test]
fn explicit_budget_caps_the_tile_side() {
    let state = TextureUpscaleState {
        vram_mb: 24576,
        vram_budget_mb: 1024,
        ..Default::default()
    };
    assert_eq!(state.tile_side(), 256);
}

#[test]
fn stale_budget_above_the_cap_is_clamped_in_the_tile_calc() {
    // 16384 budget on an 8192 total clamps to floor(80%) = 6553 MiB,
    // which lands in the 512 band (Auto on 8192 also gives 512).
    let state = TextureUpscaleState {
        vram_mb: 8192,
        vram_budget_mb: 16384,
        ..Default::default()
    };
    assert_eq!(state.tile_side(), 512);
    // Any explicit budget on an unknown total clamps to 0 (Auto tiles).
    let unknown = TextureUpscaleState {
        vram_mb: 0,
        vram_budget_mb: 32768,
        ..Default::default()
    };
    assert_eq!(unknown.tile_side(), 256);
}

#[test]
fn preview_never_exceeds_the_side_cap() {
    let big = vec![7u8; (2048 * 1024 * 4) as usize];
    let preview = make_preview(&big, 2048, 1024);
    assert_eq!((preview.width, preview.height), (1024, 512));
    let small = vec![7u8; (10 * 10 * 4) as usize];
    let preview = make_preview(&small, 10, 10);
    assert_eq!((preview.width, preview.height), (10, 10));
}

#[test]
fn preview_downscale_preserves_detail_difference() {
    // Before/after pair differing ONLY in 1px detail (the "after" adds
    // +80 on odd columns). A 2048 -> 1024 nearest-neighbour preview
    // samples only even columns, so both previews would be identical
    // and the review divider would show no difference. The Triangle
    // filter averages each pair, so the detail survives as a mean
    // shift; assert the buffers differ and the after preview is
    // brighter on average.
    let (w, h) = (2048u32, 64u32);
    let mut before = Vec::with_capacity((w * h * 4) as usize);
    let mut after = Vec::with_capacity((w * h * 4) as usize);
    for _y in 0..h {
        for x in 0..w {
            let base = if (x / 128).is_multiple_of(2) {
                100u8
            } else {
                160u8
            };
            before.extend_from_slice(&[base, base, base, 255]);
            let detail = base + u8::from(!x.is_multiple_of(2)) * 80;
            after.extend_from_slice(&[detail, detail, detail, 255]);
        }
    }
    let before_preview = make_preview(&before, w, h);
    let after_preview = make_preview(&after, w, h);
    assert_eq!(
        (before_preview.width, before_preview.height),
        (1024, 32),
        "downscale dimensions must stay capped as before"
    );
    assert_eq!((after_preview.width, after_preview.height), (1024, 32));
    assert_ne!(
        before_preview.rgba, after_preview.rgba,
        "detail present only in the after source must survive the preview downscale"
    );
    let mean_offset = |rgba: &[u8]| -> f64 {
        // Mean of the red channel over all preview pixels.
        rgba.iter().step_by(4).map(|&v| f64::from(v)).sum::<f64>() / (rgba.len() / 4) as f64
    };
    let gain = mean_offset(&after_preview.rgba) - mean_offset(&before_preview.rgba);
    assert!(
        gain > 10.0,
        "after preview should keep a visible share of the +80 detail (gain {gain})"
    );
}

#[test]
fn crop_rects_centered_square_and_scaled() {
    // 2048x1024 -> 4096x2048: 512 square centered in the source,
    // doubled rect centered in the destination.
    let (src, dst) = crop_rects(2048, 1024, 4096, 2048);
    assert_eq!(src, (768, 256, 512, 512));
    assert_eq!(dst, (1536, 512, 1024, 1024));
}

#[test]
fn crop_rects_clamps_odd_sizes() {
    let ((sx, sy, sw, sh), (dx, dy, dw, dh)) = crop_rects(1025, 513, 2049, 1026);
    assert_eq!((sw, sh), (512, 512), "side must cap at 512");
    assert!(sx + sw <= 1025 && sy + sh <= 513, "src rect in bounds");
    assert!(dw >= 1 && dh >= 1, "dst rect must be non-empty");
    assert!(dx + dw <= 2049 && dy + dh <= 1026, "dst rect in bounds");

    // Smaller than the cap: the side is the smaller source dimension.
    let ((sx, sy, sw, sh), (dx, dy, dw, dh)) = crop_rects(256, 200, 512, 400);
    assert_eq!((sw, sh), (200, 200), "side must be min(src_w, src_h)");
    assert_eq!((sx, sy), (28, 0), "square centered in the source");
    assert!(sx + sw <= 256 && sy + sh <= 200, "src rect in bounds");
    assert!(dw >= 1 && dh >= 1, "dst rect must be non-empty");
    assert!(dx + dw <= 512 && dy + dh <= 400, "dst rect in bounds");
}

#[test]
fn make_crop_pair_dims_equal_and_before_is_native() {
    let (src_w, src_h) = (2048u32, 2048u32);
    let (dst_w, dst_h) = (4096u32, 4096u32);
    let mut src = Vec::with_capacity((src_w * src_h * 4) as usize);
    for y in 0..src_h {
        for x in 0..src_w {
            src.extend_from_slice(&[
                u8::try_from(x % 256).expect("byte"),
                u8::try_from(y % 256).expect("byte"),
                u8::try_from((x + y) % 256).expect("byte"),
                255,
            ]);
        }
    }
    let dst = vec![128u8; (dst_w * dst_h * 4) as usize];

    let (before, after) = make_crop_pair(&src, src_w, src_h, &dst, dst_w, dst_h);
    assert_eq!((before.width, before.height), (512, 512));
    assert_eq!((after.width, after.height), (512, 512), "dims must match");

    // The before crop is the native source center square, byte for byte.
    let mut expected = Vec::with_capacity(512 * 512 * 4);
    for y in 768..768 + 512 {
        for x in 768..768 + 512 {
            let offset = ((y * src_w + x) * 4) as usize;
            expected.extend_from_slice(&src[offset..offset + 4]);
        }
    }
    assert_eq!(before.rgba, expected, "before crop must be native pixels");
}

/// Mean absolute per-channel difference (RGB only) between two previews
/// of equal size.
fn mean_abs_diff(a: &PreviewData, b: &PreviewData) -> f64 {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let mut total = 0u64;
    for (pa, pb) in a
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.rgba.as_chunks::<4>().0.iter())
    {
        for channel in 0..3 {
            total += u64::from(pa[channel].abs_diff(pb[channel]));
        }
    }
    let pixels = (a.width * a.height) as f64;
    total as f64 / (pixels * 3.0)
}

#[test]
fn crop_pair_preserves_dst_detail_better_than_full_preview() {
    // Root-cause regression for "the split shows almost no difference":
    // the full-image previews downscale 2048->1024 (before) and
    // 4096->1024 (after), so dst-only fine detail is averaged away,
    // while the 100% crop pair keeps the before native and only halves
    // the after crop. Synthetic pair: dst = Triangle x2 upscale of a
    // smooth src + zero-mean +-40 detail (alternating every 2 dst px)
    // inside the center crop region only.
    let (src_w, src_h) = (2048u32, 512u32);
    let (dst_w, dst_h) = (4096u32, 1024u32);
    let base = |x: u32, y: u32| -> u8 { 90 + (((x / 32) + (y / 32)) % 50) as u8 };
    let mut src = Vec::with_capacity((src_w * src_h * 4) as usize);
    for y in 0..src_h {
        for x in 0..src_w {
            let v = base(x, y);
            src.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let src_buffer = image::ImageBuffer::from_raw(src_w, src_h, src.clone()).expect("src buffer");
    let dst_buffer = image::DynamicImage::ImageRgba8(src_buffer)
        .resize_exact(dst_w, dst_h, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut dst = dst_buffer.into_raw();
    let (_, (dx, dy, dw, dh)) = crop_rects(src_w, src_h, dst_w, dst_h);
    for y in dy..dy + dh {
        for x in dx..dx + dw {
            let delta: i32 = if ((x - dx) / 2).is_multiple_of(2) {
                40
            } else {
                -40
            };
            let offset = ((y * dst_w + x) * 4) as usize;
            for channel in 0..3 {
                let value = i32::from(dst[offset + channel]) + delta;
                dst[offset + channel] = value.clamp(0, 255) as u8;
            }
        }
    }

    let (crop_before, crop_after) = make_crop_pair(&src, src_w, src_h, &dst, dst_w, dst_h);
    let full_before = make_preview(&src, src_w, src_h);
    let full_after = make_preview(&dst, dst_w, dst_h);
    let crop_mad = mean_abs_diff(&crop_before, &crop_after);
    let full_mad = mean_abs_diff(&full_before, &full_after);
    println!("crop MAD {crop_mad:.3} vs full-preview MAD {full_mad:.3}");
    assert!(
        crop_mad > 10.0,
        "crop pair must keep the dst detail visible (MAD {crop_mad})"
    );
    assert!(
        crop_mad > full_mad,
        "crop MAD {crop_mad} must beat full-preview MAD {full_mad}"
    );
    assert!(
        full_mad < crop_mad * 0.5,
        "full previews should mostly average the detail away \
         (full {full_mad} vs crop {crop_mad})"
    );
    // Root cause in numbers: the +-40 dst detail averages to almost
    // exactly zero in the full-image previews (measured ~0.02).
    assert!(
        full_mad < 1.0,
        "full-preview MAD should be near zero (got {full_mad})"
    );
}
