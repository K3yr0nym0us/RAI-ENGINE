use super::assets::{
    asset_prefix, is_model_source, is_path_candidate, pack_into_staging, unique_name,
    walk_manifest_strings, walk_strings,
};
use super::catalogs::{copy_catalogs, safe_catalog_name};
use super::missing_required_texture_tiers_for_model;
use super::models::{
    copy_raiasset_models, copy_raiasset_models_with_bundled_dir, is_model_raiasset,
    model_raiasset_files, model_raiasset_files_with_bundled_dir,
};
use super::{PackReport, validate_pack_manifest};

use rai_engine_3d::assets::bundled::is_bundled_demo_model_id;
use rai_engine_core::bundled_models::{
    DEFAULT_PLAY_CHARACTER_MODEL_ID, DEFAULT_PLAY_CHARACTER_RAIASSET,
};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn detects_model_sources() {
    assert!(is_model_source("C:/models/hero.glb"));
    assert!(is_model_source("hero.GLTF"));
    assert!(is_model_source("C:/models/pack.glb#v12ab34"));
    assert!(!is_model_source("C:/models/hero.raiasset"));
}

#[test]
fn classifies_assets_by_extension() {
    assert_eq!(asset_prefix(Path::new("a.wav")), "sounds");
    assert_eq!(asset_prefix(Path::new("a.TTF")), "fonts");
    assert_eq!(asset_prefix(Path::new("a.png")), "hud-images");
    assert_eq!(asset_prefix(Path::new("a.bin")), "assets");
}

#[test]
fn renames_duplicate_basenames() {
    assert_eq!(unique_name("hero.png", 1), "hero_1.png");
    assert_eq!(unique_name("hero", 2), "hero_2");
}

#[test]
fn manifest_paths_cannot_leave_the_staging_folder() {
    let root = std::env::temp_dir().join(format!("rai-pack-escape-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let session = root.join("session");
    let staging = root.join("out").join("staging");
    fs::create_dir_all(session.join("textures").join("user")).unwrap();
    fs::create_dir_all(&staging).unwrap();
    fs::write(session.join("outside.png"), b"PNG").unwrap();
    fs::write(root.join("secret.txt"), b"x").unwrap();
    let owned = format!("{}/textures/user/../../outside.png", session.display());
    let mut manifest = json!({ "owned": owned, "relative": "../secret.txt" });

    pack_into_staging(&mut manifest, Some(&session), &staging).unwrap();

    assert_eq!(manifest["owned"], "hud-images/outside.png");
    assert_eq!(manifest["relative"], "../secret.txt");
    assert!(!root.join("out").join("outside.png").exists());
    assert!(!root.join("out").join("secret.txt").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn script_and_multiline_strings_are_not_paths() {
    assert!(!is_path_candidate("// comentario"));
    assert!(!is_path_candidate("// comentario\nlet x = 1;"));
    assert!(!is_path_candidate("let x = 1;\nlet y = 2;"));
    assert!(!is_path_candidate("/* bloque */"));
    assert!(is_path_candidate(r"C:\textures\user\prueba\a.png"));
    assert!(is_path_candidate("/textures/user/prueba/a.png"));

    let tmp = pack_temp_dir("script_not_path");
    let staging = tmp.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let script = "// comentario inicial\nlet x = 1;";
    let mut manifest = json!({
        "scenes": [{
            "id": 1,
            "name": "Nivel",
            "sceneScriptRhai": script,
            "visualScriptRhai": "// generado\nfn tick() {}",
            "entities": [{
                "id": 7,
                "scripts": [{ "id": "scr_1", "name": "move.rhai", "source": script }],
                "controls": {
                    "keyboard_mouse": {
                        "W": { "name": "walk", "source": "// comentario\nlet x = 1;" }
                    }
                },
                "path": "textures/shapes/box.raiasset"
            }],
            "visualGraph": { "nodes": [{ "id": "n1", "data": { "text": "// no es ruta" } }] }
        }],
        "note": "// comentario suelto",
        "multiline": "C:\\carpeta\\no_existe.png\notra linea"
    });

    let report = pack_into_staging(&mut manifest, None, &staging).unwrap();
    assert_eq!(report.packed_assets, 0);
    assert_eq!(manifest["scenes"][0]["sceneScriptRhai"], json!(script));
    assert_eq!(
        manifest["scenes"][0]["entities"][0]["scripts"][0]["source"],
        json!(script)
    );
    assert_eq!(manifest["note"], json!("// comentario suelto"));
    assert_eq!(
        manifest["multiline"],
        json!("C:\\carpeta\\no_existe.png\notra linea")
    );

    let mut seen = Vec::new();
    walk_manifest_strings(&mut manifest, &mut |text| seen.push(text.clone()));
    assert!(seen.contains(&"textures/shapes/box.raiasset".to_string()));
    assert!(
        !seen
            .iter()
            .any(|text| text.contains("let ") || text == "no es ruta")
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn real_absolute_asset_paths_still_pack() {
    let tmp = pack_temp_dir("real_abs");
    let wav = tmp.join("hit.wav");
    fs::write(&wav, b"RIFF").unwrap();
    let staging = tmp.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let mut manifest = json!({
        "sounds": [{ "name": "hit", "path": wav.to_string_lossy() }]
    });

    pack_into_staging(&mut manifest, None, &staging).unwrap();

    let rel = manifest["sounds"][0]["path"].as_str().unwrap();
    assert!(rel.starts_with("sounds/"), "{rel}");
    assert!(
        staging
            .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR))
            .is_file()
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn walks_every_string() {
    let mut value = json!({ "a": ["x", { "b": "y" }], "c": 1 });
    let mut seen = Vec::new();
    walk_strings(&mut value, &mut |text| seen.push(text.clone()));
    seen.sort();
    assert_eq!(seen, vec!["x", "y"]);
}

#[test]
fn validate_pack_manifest_returns_i18n_config() {
    let config = validate_pack_manifest(&json!({
        "type": "2D",
        "i18n": {
            "defaultLanguage": "es",
            "fallbackLanguage": "en",
            "catalogPaths": ["i18n/ui.json"]
        }
    }))
    .unwrap();
    assert_eq!(config.default_language.to_string(), "es");
    assert_eq!(config.fallback_language.to_string(), "en");
    assert_eq!(config.catalog_paths, vec![PathBuf::from("i18n/ui.json")]);
}

#[test]
fn validate_pack_manifest_rejects_missing_or_invalid_i18n() {
    for (manifest, expected) in [
        (json!({ "type": "2D" }), "i18n"),
        (
            json!({
                "type": "2D",
                "i18n": {
                    "defaultLanguage": "en",
                    "fallbackLanguage": "en",
                    "fallbackLangauge": "en"
                }
            }),
            "i18n inválida",
        ),
    ] {
        let error = validate_pack_manifest(&manifest).expect_err("manifiesto incompatible");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn manifest_asset_walk_skips_i18n_subtree() {
    let absolute = "C:/catalogs/ui.json";
    let mut value = json!({
        "sounds": [{ "path": absolute }],
        "i18n": { "catalogPaths": [absolute] }
    });
    let mut seen = Vec::new();
    walk_manifest_strings(&mut value, &mut |text| seen.push(text.clone()));
    assert_eq!(seen, vec![absolute]);
}

#[test]
fn catalogs_use_safe_unique_names() {
    assert_eq!(
        safe_catalog_name(Path::new("../../ui.json")).unwrap(),
        "ui.json"
    );
    assert_eq!(
        safe_catalog_name(Path::new("CON.json")).unwrap(),
        "_CON.json"
    );
    assert!(safe_catalog_name(Path::new("..")).is_err());

    let dir = std::env::temp_dir().join(format!(
        "rai-pack-i18n-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let first = dir.join("first");
    let second = dir.join("second");
    fs::create_dir_all(first.join("nested")).unwrap();
    fs::create_dir_all(&second).unwrap();
    fs::write(first.join("ui.json"), b"first").unwrap();
    fs::write(second.join("ui.json"), b"second").unwrap();
    let staging = dir.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let mut report = PackReport::default();

    let paths = copy_catalogs(
        &[
            first.join("nested").join("..").join("ui.json"),
            second.join("ui.json"),
        ],
        None,
        &staging,
        &mut report,
    )
    .unwrap();

    assert_eq!(paths, vec!["i18n/ui.json", "i18n/ui_1.json"]);
    assert_eq!(fs::read(staging.join("i18n/ui.json")).unwrap(), b"first");
    assert_eq!(fs::read(staging.join("i18n/ui_1.json")).unwrap(), b"second");
    assert_eq!(report.packed_assets, 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copies_every_baked_tier_and_the_legacy_asset() {
    let dir = pack_temp_dir("tiers");
    let extract = dir.join("extract");
    let models = extract.join("imported").join("models");
    fs::create_dir_all(&models).unwrap();
    let id = unique_model_id("multi");
    let names = [
        format!("{id}_t512.raiasset"),
        format!("{id}_t1024.raiasset"),
        format!("{id}_t2048.raiasset"),
        format!("{id}.raiasset"),
    ];
    for name in &names {
        fs::write(models.join(name), name.as_bytes()).unwrap();
    }
    let staging = dir.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let mut manifest = json!({
        "resources": { "models": [{
            "id": id,
            "asset": format!("imported/models/{id}_t1024.raiasset"),
        }]}
    });

    copy_raiasset_models(&mut manifest, Some(&extract), &staging).unwrap();

    let packed = staging.join("imported").join("models");
    for name in &names {
        assert_eq!(
            fs::read(packed.join(name)).unwrap(),
            name.as_bytes(),
            "falta {name}"
        );
    }
    // La ruta del motor (`_t1024`) se respeta: es un archivo real del proyecto.
    assert_eq!(
        manifest["resources"]["models"][0]["asset"],
        json!(format!("imported/models/{id}_t1024.raiasset"))
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn routes_manifest_to_a_real_tier_when_asset_is_missing() {
    let dir = pack_temp_dir("routed");
    let extract = dir.join("extract");
    let models = extract.join("imported").join("models");
    fs::create_dir_all(&models).unwrap();
    let id = unique_model_id("routed");
    for size in [512, 2048] {
        fs::write(
            models.join(format!("{id}_t{size}.raiasset")),
            size.to_string().as_bytes(),
        )
        .unwrap();
    }
    let staging = dir.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let mut manifest = json!({ "resources": { "models": [{ "id": id }] } });

    copy_raiasset_models(&mut manifest, Some(&extract), &staging).unwrap();

    let asset = manifest["resources"]["models"][0]["asset"]
        .as_str()
        .expect("el manifiesto debe enrutar a un tier real")
        .to_string();
    assert_eq!(asset, format!("imported/models/{id}_t512.raiasset"));
    assert!(
        staging
            .join(asset.replace('/', std::path::MAIN_SEPARATOR_STR))
            .is_file()
    );
    assert!(
        staging
            .join("imported")
            .join("models")
            .join(format!("{id}_t2048.raiasset"))
            .is_file()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn finds_tiers_of_a_session_without_save() {
    // Sin proyecto guardado los imports nuevos viven en la carpeta temporal del motor.
    let temp_models = std::env::temp_dir()
        .join("rai-engine-imported")
        .join("models");
    fs::create_dir_all(&temp_models).unwrap();
    let id = unique_model_id("session");
    let tier = temp_models.join(format!("{id}_t1024.raiasset"));
    fs::write(&tier, b"tier").unwrap();
    let dir = pack_temp_dir("session");
    let staging = dir.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let mut manifest = json!({
        "resources": { "models": [{
            "id": id,
            "asset": format!("imported/models/{id}_t1024.raiasset"),
        }]}
    });

    copy_raiasset_models(&mut manifest, None, &staging).unwrap();

    assert_eq!(
        fs::read(
            staging
                .join("imported")
                .join("models")
                .join(format!("{id}_t1024.raiasset"))
        )
        .unwrap(),
        b"tier"
    );

    let _ = fs::remove_file(&tier);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn model_raiasset_files_finds_globalized_model_in_scene_dir() {
    // Modelo globalizado: el `.raiasset` vive en `scene-2/assets/` y el
    // manifiesto ya lo referencia en `imported/models/`.
    let dir = pack_temp_dir("globalize");
    let scene_dir = dir.join("scene-2").join("assets");
    fs::create_dir_all(&scene_dir).unwrap();
    let id = unique_model_id("tree");
    let scene_asset = scene_dir.join(format!("{id}.raiasset"));
    fs::write(&scene_asset, b"raiasset").unwrap();

    let files = model_raiasset_files(
        Some(&dir),
        &id,
        Some(&format!("imported/models/{id}.raiasset")),
    );
    assert_eq!(files, vec![scene_asset]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn model_raiasset_files_falls_back_to_global_library() {
    let dir = pack_temp_dir("global");
    let extract = dir.join("extract");
    let models = extract.join("imported").join("models");
    fs::create_dir_all(&models).unwrap();
    let id = unique_model_id("old");
    let tiers = [
        models.join(format!("{id}_t512.raiasset")),
        models.join(format!("{id}_t4096.raiasset")),
    ];
    for path in &tiers {
        fs::write(path, b"raiasset").unwrap();
    }

    // El manifiesto enruta por escena, pero el proyecto solo tiene la
    // biblioteca global: se encuentran todos sus tiers.
    let mut found = model_raiasset_files(
        Some(&extract),
        &id,
        Some(&format!("scene-2/assets/{id}.raiasset")),
    );
    found.sort();
    let mut expected = tiers.to_vec();
    expected.sort();
    assert_eq!(found, expected);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn model_raiasset_files_finds_bundled_default_player_in_engine_dir() {
    // Proyecto nuevo: no hay copia local y el `.raiasset` bundled vive
    // solo en el directorio `Models` del motor, con un nombre de archivo
    // distinto del `model_id`.
    let dir = pack_temp_dir("bundled");
    let extract = dir.join("extract");
    fs::create_dir_all(&extract).unwrap();
    let engine_dir = dir.join("engine-models");
    fs::create_dir_all(&engine_dir).unwrap();
    let bundled = engine_dir.join(DEFAULT_PLAY_CHARACTER_RAIASSET);
    fs::write(&bundled, b"bundled").unwrap();
    let rel = format!("imported/models/{DEFAULT_PLAY_CHARACTER_RAIASSET}");

    let files = model_raiasset_files_with_bundled_dir(
        Some(&extract),
        DEFAULT_PLAY_CHARACTER_MODEL_ID,
        Some(&rel),
        Some(&engine_dir),
    );
    assert_eq!(files, vec![bundled]);

    // El nombre bundled solo casa con el modelo por defecto del jugador.
    assert!(is_model_raiasset(
        DEFAULT_PLAY_CHARACTER_MODEL_ID,
        DEFAULT_PLAY_CHARACTER_RAIASSET
    ));
    assert!(!is_model_raiasset(
        "model_other",
        DEFAULT_PLAY_CHARACTER_RAIASSET
    ));

    // Precedencia: una copia local con el mismo nombre gana a la del motor.
    let local_dir = extract.join("imported").join("models");
    fs::create_dir_all(&local_dir).unwrap();
    let local = local_dir.join(DEFAULT_PLAY_CHARACTER_RAIASSET);
    fs::write(&local, b"local").unwrap();
    let files = model_raiasset_files_with_bundled_dir(
        Some(&extract),
        DEFAULT_PLAY_CHARACTER_MODEL_ID,
        Some(&rel),
        Some(&engine_dir),
    );
    assert_eq!(files, vec![local]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_raiasset_models_skips_bundled_demo_models() {
    // El raptor demo y el jugador por defecto son contenido bundled del
    // motor: no son assets del proyecto, no se empaquetan aunque el
    // precocido del jugador exista en la carpeta del motor, y su
    // ausencia en disco no aborta el guardado.
    let dir = pack_temp_dir("bundled-skip");
    let engine_dir = dir.join("engine-models");
    fs::create_dir_all(&engine_dir).unwrap();
    fs::write(
        engine_dir.join(DEFAULT_PLAY_CHARACTER_RAIASSET),
        b"bundled-player",
    )
    .unwrap();
    let staging = dir.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let raptor_id = rai_engine_3d::assets::raptor_bake::DEMO_RAPTOR_MODEL_ID;
    let mut manifest = json!({
        "resources": { "models": [
            {
                "id": raptor_id,
                "asset": "imported/models/pbr_velociraptor_animated.raiasset",
            },
            {
                "id": DEFAULT_PLAY_CHARACTER_MODEL_ID,
                "asset": format!("imported/models/{DEFAULT_PLAY_CHARACTER_RAIASSET}"),
            },
        ]}
    });

    copy_raiasset_models_with_bundled_dir(&mut manifest, None, &staging, Some(&engine_dir))
        .unwrap();

    let packed = staging.join("imported").join("models");
    assert!(
        !packed.join(DEFAULT_PLAY_CHARACTER_RAIASSET).exists(),
        "el jugador bundled no debe empaquetarse"
    );
    assert!(
        !packed.join("pbr_velociraptor_animated.raiasset").exists(),
        "el raptor demo no debe empaquetarse"
    );
    // Sin entrada en el manifiesto: al reabrir no queda referencia
    // colgante y el motor los resuelve desde su carpeta `Models`.
    assert_eq!(manifest["resources"]["models"], json!([]));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_raiasset_models_still_errors_on_missing_user_model() {
    // La tolerancia es solo para demos bundled: un modelo del usuario
    // ausente en disco sigue abortando el guardado.
    assert!(is_bundled_demo_model_id(DEFAULT_PLAY_CHARACTER_MODEL_ID));
    assert!(is_bundled_demo_model_id(
        rai_engine_3d::assets::raptor_bake::DEMO_RAPTOR_MODEL_ID
    ));

    let dir = pack_temp_dir("user-missing");
    let engine_dir = dir.join("engine-models");
    fs::create_dir_all(&engine_dir).unwrap();
    let staging = dir.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let id = unique_model_id("missing");
    assert!(!is_bundled_demo_model_id(&id));
    let mut manifest = json!({
        "resources": { "models": [{
            "id": id,
            "asset": format!("imported/models/{id}.raiasset"),
        }]}
    });
    let error =
        copy_raiasset_models_with_bundled_dir(&mut manifest, None, &staging, Some(&engine_dir))
            .unwrap_err();
    assert!(error.contains("asset no encontrado en disco"), "{error}");
    assert!(error.contains(&id), "{error}");

    let _ = fs::remove_dir_all(&dir);
}

fn pack_temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rai-pack-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn unique_model_id(tag: &str) -> String {
    format!(
        "model_pack_{tag}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

#[test]
fn build_requires_all_texture_tiers_for_per_tier_models() {
    let root = std::env::temp_dir().join(format!(
        "rai-build-tiers-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let models = root.join("imported").join("models");
    fs::create_dir_all(&models).unwrap();
    let id = "model_demo_abcd12";
    // Only two tiers present.
    fs::write(models.join(format!("{id}_t512.raiasset")), b"x").unwrap();
    fs::write(models.join(format!("{id}_t1024.raiasset")), b"x").unwrap();

    let missing = missing_required_texture_tiers_for_model(Some(&root), id, None);
    assert_eq!(missing, vec![2048, 4096]);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn build_accepts_legacy_full_chain_model_without_tiers() {
    let root = std::env::temp_dir().join(format!(
        "rai-build-tiers-legacy-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let models = root.join("imported").join("models");
    fs::create_dir_all(&models).unwrap();
    let id = "model_demo_legacy";
    fs::write(models.join(format!("{id}.raiasset")), b"x").unwrap();

    let missing = missing_required_texture_tiers_for_model(Some(&root), id, None);
    assert!(
        missing.is_empty(),
        "legacy full-chain should be accepted: {missing:?}"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn build_accepts_complete_per_tier_model() {
    let root = std::env::temp_dir().join(format!(
        "rai-build-tiers-ok-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let models = root.join("imported").join("models");
    fs::create_dir_all(&models).unwrap();
    let id = "model_demo_full";
    for side in [512u32, 1024, 2048, 4096] {
        fs::write(models.join(format!("{id}_t{side}.raiasset")), b"x").unwrap();
    }
    let missing = missing_required_texture_tiers_for_model(Some(&root), id, None);
    assert!(missing.is_empty(), "all tiers present: {missing:?}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn packs_relative_shape_texture_from_extract_dir() {
    let tmp = std::env::temp_dir().join(format!("rai_shape_pack_{}", std::process::id()));
    let extract = tmp.join("extract");
    let staging = tmp.join("staging");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(extract.join("textures").join("shapes")).unwrap();
    fs::create_dir_all(&staging).unwrap();
    let rel = "textures/shapes/skin.raiasset";
    fs::write(extract.join("textures/shapes/skin.raiasset"), b"dummy").unwrap();

    let mut manifest = json!({
        "entities": [
            { "name": "Box", "box_shape": { "texture_path": rel } }
        ]
    });

    let report = super::assets::pack_into_staging(&mut manifest, Some(&extract), &staging).unwrap();
    assert!(staging.join("textures/shapes/skin.raiasset").is_file());
    assert_eq!(
        manifest["entities"][0]["box_shape"]["texture_path"].as_str(),
        Some(rel)
    );
    assert!(report.packed_assets >= 1);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn library_texture_of_a_new_project_is_packed_by_every_save() {
    let tmp = tempfile_dir("library_pack");
    let session = tmp.join("session");
    let shapes = session.join("textures").join("shapes");
    fs::create_dir_all(&shapes).unwrap();
    let files = [
        "lib_brick_pbr.raiasset",
        "lib_brick_pbr_t512.raiasset",
        "lib_brick_pbr_t1024.raiasset",
    ];
    for name in files {
        fs::write(shapes.join(name), b"cooked").unwrap();
    }
    let rel = "textures/shapes/lib_brick_pbr.raiasset";

    // Save and save-as both start from the session directory.
    for save in ["first", "save_as"] {
        let staging = tmp.join(save);
        fs::create_dir_all(&staging).unwrap();
        let mut manifest = json!({
            "entities": [{ "name": "Box", "box_shape": { "texture_path": rel } }]
        });

        pack_into_staging(&mut manifest, Some(&session), &staging).unwrap();

        for name in files {
            assert!(
                staging.join("textures/shapes").join(name).is_file(),
                "{save}: {name}"
            );
        }
        assert_eq!(
            manifest["entities"][0]["box_shape"]["texture_path"].as_str(),
            Some(rel)
        );
    }
    let _ = fs::remove_dir_all(&tmp);
}

fn write_test_png(path: &Path) {
    write_solid_png(path, 4);
}

fn write_solid_png(path: &Path, side: u32) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    image::RgbaImage::from_pixel(side, side, image::Rgba([200, 100, 50, 255]))
        .save(path)
        .unwrap();
}

fn write_shape_asset(path: &Path, side: u32, bake_tier: u16, marker: u64) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let input = rai_engine_core::assets::BakeInput {
        category: 0,
        source_ext: rai_engine_core::assets::SourceExt::Unknown,
        source_size: marker,
        source_mtime_secs: 7,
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
    fs::write(path, bytes).unwrap();
}

#[test]
fn packs_the_textures_of_a_merged_mesh() {
    let tmp = tempfile_dir("merged_pack");
    let staging = tmp.join("staging");
    fs::create_dir_all(&staging).unwrap();
    let png = tmp.join("skin.png");
    write_test_png(&png);
    let mut manifest = json!({
        "entities": [{
            "name": "Merged",
            "merged_mesh": { "submeshes": [{ "texture_path": png.to_string_lossy() }] }
        }]
    });

    pack_into_staging(&mut manifest, None, &staging).unwrap();

    let path = manifest["entities"][0]["merged_mesh"]["submeshes"][0]["texture_path"]
        .as_str()
        .unwrap();
    assert!(path.starts_with("textures/shapes/") && path.ends_with(".raiasset"));
    let _ = fs::remove_dir_all(&tmp);
}

fn tempfile_dir(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "rai_{tag}_{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

#[test]
fn old_project_redundant_tiers_are_not_packed_and_are_removed() {
    let tmp = tempfile_dir("old_redundant");
    let extract = tmp.join("extract");
    let staging = tmp.join("staging");
    let shapes = extract.join("textures").join("shapes");
    let rel = "textures/shapes/shape.raiasset";
    write_shape_asset(&shapes.join("shape.raiasset"), 2048, 4096, 1);
    write_shape_asset(&shapes.join("shape_t2048.raiasset"), 2048, 2048, 1);
    write_shape_asset(&shapes.join("shape_t4096.raiasset"), 2048, 4096, 1);
    write_shape_asset(&shapes.join("shape_t1024.raiasset"), 1024, 1024, 1);
    write_shape_asset(&shapes.join("shape_t512.raiasset"), 512, 512, 1);
    // Same resolution as the base but different content: not redundant.
    write_shape_asset(&shapes.join("shape_t3000.raiasset"), 2048, 3000, 2);
    fs::create_dir_all(&staging).unwrap();

    let mut manifest = json!({
        "entities": [
            { "name": "Box", "box_shape": { "texture_path": rel } }
        ]
    });
    pack_into_staging(&mut manifest, Some(&extract), &staging).unwrap();

    for name in [
        "shape.raiasset",
        "shape_t1024.raiasset",
        "shape_t512.raiasset",
        "shape_t3000.raiasset",
    ] {
        assert!(
            staging.join("textures/shapes").join(name).is_file(),
            "missing {name}"
        );
        assert!(shapes.join(name).is_file(), "project lost {name}");
    }
    for name in ["shape_t2048.raiasset", "shape_t4096.raiasset"] {
        assert!(
            !staging.join("textures/shapes").join(name).exists(),
            "copied {name}"
        );
        assert!(!shapes.join(name).exists(), "project kept redundant {name}");
    }
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn old_project_4k_redundant_t4096_is_removed_but_2k_tier_is_kept() {
    let tmp = tempfile_dir("old_redundant_4k");
    let extract = tmp.join("extract");
    let staging = tmp.join("staging");
    let shapes = extract.join("textures").join("shapes");
    let rel = "textures/shapes/big.raiasset";
    write_shape_asset(&shapes.join("big.raiasset"), 4096, 4096, 1);
    write_shape_asset(&shapes.join("big_t4096.raiasset"), 4096, 4096, 1);
    write_shape_asset(&shapes.join("big_t2048.raiasset"), 2048, 2048, 1);
    write_shape_asset(&shapes.join("big_t1024.raiasset"), 1024, 1024, 1);
    write_shape_asset(&shapes.join("big_t512.raiasset"), 512, 512, 1);
    fs::create_dir_all(&staging).unwrap();

    let mut manifest = json!({
        "entities": [
            { "name": "Box", "box_shape": { "texture_path": rel } }
        ]
    });
    pack_into_staging(&mut manifest, Some(&extract), &staging).unwrap();

    assert!(staging.join("textures/shapes/big.raiasset").is_file());
    for name in [
        "big_t2048.raiasset",
        "big_t1024.raiasset",
        "big_t512.raiasset",
    ] {
        assert!(
            staging.join("textures/shapes").join(name).is_file(),
            "missing {name}"
        );
    }
    assert!(!staging.join("textures/shapes/big_t4096.raiasset").exists());
    assert!(!shapes.join("big_t4096.raiasset").exists());
    assert!(shapes.join("big.raiasset").is_file());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn missing_base_never_deletes_tiers_and_still_packs_them() {
    let tmp = tempfile_dir("missing_base_pack");
    let extract = tmp.join("extract");
    let staging = tmp.join("staging");
    let shapes = extract.join("textures").join("shapes");
    write_shape_asset(&shapes.join("gone_t1024.raiasset"), 1024, 1024, 1);
    write_shape_asset(&shapes.join("gone_t512.raiasset"), 512, 512, 1);
    fs::create_dir_all(&staging).unwrap();

    let mut manifest = json!({
        "entities": [
            { "name": "Box", "box_shape": { "texture_path": "textures/shapes/gone_t1024.raiasset" } }
        ]
    });
    pack_into_staging(&mut manifest, Some(&extract), &staging).unwrap();

    for name in ["gone_t1024.raiasset", "gone_t512.raiasset"] {
        assert!(
            staging.join("textures/shapes").join(name).is_file(),
            "missing {name}"
        );
        assert!(
            shapes.join(name).is_file(),
            "deleted without a base: {name}"
        );
    }
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn redundant_tier_outside_project_textures_is_never_deleted() {
    let tmp = tempfile_dir("outside_cleanup");
    let extract = tmp.join("extract");
    let staging = tmp.join("staging");
    fs::create_dir_all(extract.join("textures")).unwrap();
    fs::create_dir_all(&staging).unwrap();
    let external = tmp.join("external");
    write_shape_asset(&external.join("tex.raiasset"), 2048, 4096, 1);
    write_shape_asset(&external.join("tex_t4096.raiasset"), 2048, 4096, 1);
    let mut manifest = json!({
        "entities": [
            { "name": "Box", "box_shape": { "texture_path": external.join("tex.raiasset").to_string_lossy() } }
        ]
    });
    pack_into_staging(&mut manifest, Some(&extract), &staging).unwrap();
    assert!(!staging.join("textures/shapes/tex_t4096.raiasset").exists());
    assert!(external.join("tex_t4096.raiasset").is_file());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn packs_absolute_box_shape_png_without_extract_dir() {
    let tmp = std::env::temp_dir().join(format!(
        "rai_shape_pack_abs_{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let staging = tmp.join("staging");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&staging).unwrap();
    let png = tmp.join("skin.png");
    write_test_png(&png);
    assert!(png.is_file());

    let mut manifest = json!({
        "entities": [
            { "name": "Box", "box_shape": { "texture_path": png.to_string_lossy() } }
        ]
    });

    let report = pack_into_staging(&mut manifest, None, &staging).unwrap();
    assert!(report.packed_assets >= 1);

    let new_path = manifest["entities"][0]["box_shape"]["texture_path"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        new_path.starts_with("textures/shapes/"),
        "expected relative textures/shapes path, got: {new_path}"
    );
    assert!(
        new_path.ends_with(".raiasset"),
        "expected .raiasset: {new_path}"
    );
    assert!(
        !new_path.contains(':') && !new_path.starts_with('/'),
        "must be relative: {new_path}"
    );

    let base = staging.join(new_path.replace('/', std::path::MAIN_SEPARATOR_STR));
    assert!(base.is_file(), "base raiasset missing: {}", base.display());
    // A 4x4 source is not upscaled: there are no smaller standard tiers.
    for tier in [512u32, 1024, 2048, 4096] {
        let tier_path = base.parent().unwrap().join(format!(
            "{}_t{tier}.raiasset",
            base.file_stem().unwrap().to_str().unwrap()
        ));
        assert!(
            !tier_path.exists(),
            "unexpected tier {tier}: {}",
            tier_path.display()
        );
    }

    // No raw png packed anywhere.
    let mut pngs = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("png"))
                    .unwrap_or(false)
                {
                    out.push(p);
                }
            }
        }
    }
    walk(&staging, &mut pngs);
    assert!(pngs.is_empty(), "raw pngs found in staging: {pngs:?}");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn resave_box_shape_from_extract_dir_keeps_base_and_strictly_smaller_tiers() {
    let tmp = std::env::temp_dir().join(format!(
        "rai_shape_pack_resave_{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let staging1 = tmp.join("staging1");
    let extract = tmp.join("extract");
    let staging2 = tmp.join("staging2");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&staging1).unwrap();
    fs::create_dir_all(&staging2).unwrap();
    let png = tmp.join("skin.png");
    write_solid_png(&png, 520);

    let mut manifest = json!({
        "entities": [
            { "name": "Box", "box_shape": { "texture_path": png.to_string_lossy() } }
        ]
    });

    pack_into_staging(&mut manifest, None, &staging1).unwrap();
    let rel = manifest["entities"][0]["box_shape"]["texture_path"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(rel.ends_with(".raiasset"));
    let base1 = staging1.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    let stem1 = base1.file_stem().unwrap().to_str().unwrap();
    assert!(base1.is_file());
    assert!(
        base1
            .parent()
            .unwrap()
            .join(format!("{stem1}_t512.raiasset"))
            .is_file()
    );
    for side in [1024u32, 2048, 4096] {
        assert!(
            !base1
                .parent()
                .unwrap()
                .join(format!("{stem1}_t{side}.raiasset"))
                .exists()
        );
    }

    // Simulate extracted save: copy staging1 as extract dir.
    fn copy_dir(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).unwrap();
        for e in fs::read_dir(src).unwrap().flatten() {
            let p = e.path();
            let d = dst.join(e.file_name());
            if p.is_dir() {
                copy_dir(&p, &d);
            } else {
                fs::copy(&p, &d).unwrap();
            }
        }
    }
    copy_dir(&staging1, &extract);

    // Resave from extract dir with relative path.
    let mut manifest2 = json!({
        "entities": [
            { "name": "Box", "box_shape": { "texture_path": rel.clone() } }
        ]
    });
    pack_into_staging(&mut manifest2, Some(&extract), &staging2).unwrap();

    let rel2 = manifest2["entities"][0]["box_shape"]["texture_path"]
        .as_str()
        .unwrap();
    assert_eq!(rel2, rel);

    let base = staging2.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    assert!(base.is_file(), "base missing after resave");
    let stem = base.file_stem().unwrap().to_str().unwrap();
    assert!(
        base.parent()
            .unwrap()
            .join(format!("{stem}_t512.raiasset"))
            .is_file()
    );
    for side in [1024u32, 2048, 4096] {
        assert!(
            !base
                .parent()
                .unwrap()
                .join(format!("{stem}_t{side}.raiasset"))
                .exists()
        );
    }

    let _ = fs::remove_dir_all(&tmp);
}
