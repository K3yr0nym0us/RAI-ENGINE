use super::*;

#[test]
fn glb_fixture_lists_and_extracts_its_texture() {
    let dir = std::env::temp_dir().join(format!("rai_tu_list_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("model.glb");
    std::fs::write(&path, fixture_glb(&png_of(2, 2, [255, 0, 0, 255]))).expect("write");

    let infos = list_model_textures(&path).expect("list");
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].label, "albedo");
    assert_eq!((infos[0].width, infos[0].height), (2, 2));
    assert!(infos[0].embedded);

    let (rgba, w, h) = extract_rgba(&path, 0).expect("extract");
    assert_eq!((w, h), (2, 2));
    assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn replacing_the_embedded_image_changes_the_listed_texture() {
    let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
    let replaced =
        replace_glb_embedded_image(&original, 0, &png_of(4, 4, [0, 0, 255, 255])).expect("replace");

    let dir = std::env::temp_dir().join(format!("rai_tu_replace_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("model.glb");
    std::fs::write(&path, &replaced).expect("write");
    let infos = list_model_textures(&path).expect("list");
    assert_eq!((infos[0].width, infos[0].height), (4, 4));
    let (rgba, _, _) = extract_rgba(&path, 0).expect("extract");
    assert_eq!(&rgba[0..4], &[0, 0, 255, 255]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn apply_writes_enhanced_copy_and_leaves_source_pristine() {
    let dir = std::env::temp_dir().join(format!("rai_tu_apply_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("model.glb");
    let copy = dir.join("model_hero_abc123.enhanced.glb");
    let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
    std::fs::write(&path, &original).expect("write");
    let source_mtime = std::fs::metadata(&path)
        .expect("metadata")
        .modified()
        .expect("mtime");

    let green8 = png_of(8, 8, [0, 255, 0, 255]);
    apply_pack_to_glb(&path, &copy, &[(0, &green8)]).expect("apply");
    // Source bytes and mtime untouched; no backup next to the source.
    assert_eq!(std::fs::read(&path).expect("source"), original);
    assert_eq!(
        std::fs::metadata(&path)
            .expect("metadata")
            .modified()
            .expect("mtime"),
        source_mtime,
        "source mtime must not change on Accept"
    );
    assert!(!dir.join("model.glb.pre-texture-upscale.bak").exists());
    assert_no_pack_artifacts(&dir);

    let infos = list_model_textures(&copy).expect("list copy");
    assert_eq!((infos[0].width, infos[0].height), (8, 8));

    // A second enhance run compounds on the COPY (source arg = copy,
    // dest = same copy): the original stays pristine throughout.
    let green16 = png_of(16, 16, [0, 255, 0, 255]);
    apply_pack_to_glb(&copy, &copy, &[(0, &green16)]).expect("apply 2");
    assert_no_pack_artifacts(&dir);
    assert_eq!(std::fs::read(&path).expect("source"), original);
    let infos = list_model_textures(&copy).expect("list copy 2");
    assert_eq!((infos[0].width, infos[0].height), (16, 16));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn all_transparent_black_guard_detects_only_zero_images() {
    assert!(pixels_are_all_transparent_black(&vec![0u8; 256]));
    assert!(pixels_are_all_transparent_black(&[]));
    let mut alpha_only = vec![0u8; 16];
    alpha_only[3] = 255;
    assert!(!pixels_are_all_transparent_black(&alpha_only));
    let mut rgb_only = vec![0u8; 16];
    rgb_only[1] = 7;
    assert!(!pixels_are_all_transparent_black(&rgb_only));
    let _ = png_of(2, 2, [0, 0, 0, 0]); // zero fixture encodes fine
}

#[test]
fn apply_rejects_zero_png_and_multi_buffer_glb_without_writing() {
    let dir = std::env::temp_dir().join(format!("rai_tu_guard_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("model.glb");
    let copy = dir.join("out.enhanced.glb");
    let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
    std::fs::write(&path, &original).expect("write");

    // Zero-content enhanced PNG: nothing written anywhere.
    let zero = png_of(4, 4, [0, 0, 0, 0]);
    let error = apply_pack_to_glb(&path, &copy, &[(0, &zero)]).expect_err("zero must fail");
    assert!(error.contains("transparente negra"), "{error}");
    assert!(!copy.exists(), "no copy may be written for a zero pack");
    assert_eq!(std::fs::read(&path).expect("source"), original);
    assert_no_pack_artifacts(&dir);

    // A pre-existing copy also survives a zero attempt untouched.
    let good = png_of(4, 4, [0, 0, 255, 255]);
    apply_pack_to_glb(&path, &copy, &[(0, &good)]).expect("good apply");
    let good_copy = std::fs::read(&copy).expect("copy");
    let _ = apply_pack_to_glb(&path, &copy, &[(0, &zero)]).expect_err("zero must fail");
    assert_eq!(std::fs::read(&copy).expect("copy"), good_copy);

    // Multi-buffer GLB: rejected before writing.
    let png = png_of(2, 2, [9, 9, 9, 255]);
    let multi = build_glb(
        &json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": png.len()}, {"byteLength": png.len()}],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": png.len()}],
            "images": [{"mimeType": "image/png", "bufferView": 0}],
            "materials": [{"name": "Hero", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
            "textures": [{"source": 0}],
        }),
        &png,
    );
    let multi_path = dir.join("multi.glb");
    std::fs::write(&multi_path, &multi).expect("write multi");
    let multi_copy = dir.join("multi.enhanced.glb");
    let error = apply_pack_to_glb(&multi_path, &multi_copy, &[(0, &good)])
        .expect_err("multi-buffer must fail");
    assert!(error.contains("buffers"), "{error}");
    assert!(!multi_copy.exists());
    assert_eq!(std::fs::read(&multi_path).expect("multi"), multi);
    assert_no_pack_artifacts(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}
