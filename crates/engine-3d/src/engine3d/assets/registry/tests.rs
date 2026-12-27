pub(super) use super::*;
pub(super) use rai_engine_core::assets::AssetState;
pub(super) use std::path::{Path, PathBuf};

#[cfg(test)]
mod variant_key_tests {
    use super::*;

    #[test]
    fn variant_keys_are_stable_across_part_order() {
        let a = variant_source_key("C:/models/pack.glb", &[3, 1, 2]);
        let b = variant_source_key("C:/models/pack.glb", &[1, 2, 3]);
        assert_eq!(a, b);
        assert!(is_model_variant_key(&a));
    }

    #[test]
    fn different_groups_get_different_keys() {
        let a = variant_source_key("C:/models/pack.glb", &[0, 1]);
        let b = variant_source_key("C:/models/pack.glb", &[2, 3]);
        assert_ne!(a, b);
    }

    #[test]
    fn plain_model_paths_are_not_variants() {
        assert!(!is_model_variant_key("C:/models/pack.glb"));
        assert!(!is_model_variant_key("model_pack_123"));
    }

    #[test]
    fn enhanced_glb_names_round_trip_the_model_id() {
        let model_id = "model_player_demo_0abc12";
        assert_eq!(
            enhanced_glb_file_name(model_id),
            "model_player_demo_0abc12.enhanced.glb"
        );
        let copy = Path::new("imported/models").join(enhanced_glb_file_name(model_id));
        assert_eq!(
            model_id_from_enhanced_glb_path(&copy).as_deref(),
            Some(model_id),
            "la copia mejorada debe anclar al mismo model_id"
        );
        // Una reimportación desde la copia reutiliza el id aunque el registro
        // nazca vacío: el ancla viaja en el nombre, no en la sesión.
        let fresh = ImportedModelRegistry::default();
        assert!(fresh.get(model_id).is_none());
        assert_eq!(
            model_id_from_enhanced_glb_path(&copy).as_deref(),
            Some(model_id)
        );
    }

    #[test]
    fn plain_glb_names_do_not_anchor_a_model_id() {
        assert_eq!(
            model_id_from_enhanced_glb_path(Path::new("C:/models/player_demo_model.glb")),
            None
        );
        assert_eq!(
            model_id_from_enhanced_glb_path(Path::new("imported/models/model_x_1.glb")),
            None
        );
        assert_eq!(
            model_id_from_enhanced_glb_path(Path::new("imported/models/otro.enhanced.glb")),
            None
        );
    }
}

#[cfg(test)]
mod tier_asset_tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

    fn temp_dir() -> PathBuf {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rai_tier_assets_{}_{id}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn touch(dir: &Path, model_id: &str, side: u32) -> PathBuf {
        let path = dir.join(tier_raiasset_file_name(model_id, side));
        std::fs::write(&path, b"x").expect("write asset");
        path
    }

    #[test]
    fn tier_of_tier_file_name_is_parsed_without_reading_the_file() {
        assert_eq!(
            tier_side_from_file_name(
                "model_player_demo_0abc12",
                "model_player_demo_0abc12_t1024.raiasset"
            ),
            Some(1024)
        );
        assert_eq!(
            tier_side_from_file_name(
                "model_player_demo_0abc12",
                "model_player_demo_0abc12.raiasset"
            ),
            None
        );
        assert_eq!(
            tier_side_from_file_name("model_player_demo_0abc12", "otro_modelo_t1024.raiasset"),
            None
        );
    }

    #[test]
    fn tier_resolution_prefers_exact_then_lower_asset() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        let t512 = touch(&dir, model, 512);
        let t1024 = touch(&dir, model, 1024);

        assert_eq!(
            pick_tier_asset(&dir, model, 1024),
            Some((1024, t1024.clone()))
        );
        // Falta 2048: se sirve el inferior más cercano (la cadena ya trae esos
        // niveles). No se hornea ni se encola nada al cambiar de tier.
        assert_eq!(pick_tier_asset(&dir, model, 2048), Some((1024, t1024)));
        assert_eq!(pick_tier_asset(&dir, model, 512), Some((512, t512)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tier_resolution_uses_a_bigger_asset_before_upscaling() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        touch(&dir, model, 2048);
        // Con un asset mayor disponible, bajar de tier no reescala: sus mips ya sirven.
        assert_eq!(
            pick_tier_asset(&dir, model, 1024).map(|(side, _)| side),
            Some(2048)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_tiers_skip_what_a_bigger_bake_already_covers() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        touch(&dir, model, 1024);
        assert_eq!(missing_upper_tiers(&dir, model, 1024), vec![2048, 4096]);
        touch(&dir, model, 4096);
        assert!(missing_upper_tiers(&dir, model, 1024).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_stale_tiers_keeps_only_the_fresh_side() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        touch(&dir, model, 512);
        let fresh = touch(&dir, model, 1024);
        touch(&dir, model, 2048);
        touch(&dir, model, 4096);

        assert_eq!(remove_tier_assets_except(&dir, model, 1024), 3);
        assert!(fresh.is_file());
        assert_eq!(
            available_tier_assets(&dir, model),
            vec![(1024, fresh.clone())]
        );
        // Y el cálculo de tiers faltantes ya no salta los obsoletos quitados.
        assert_eq!(missing_upper_tiers(&dir, model, 1024), vec![2048, 4096]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_chain_asset_is_the_last_resort() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        let full_chain = dir.join(format!("{model}.raiasset"));
        std::fs::write(&full_chain, b"x").expect("write full_chain");
        assert_eq!(pick_tier_asset(&dir, model, 1024), Some((0, full_chain)));
        // Al aparecer un asset por tier, la cadena completa deja de usarse.
        touch(&dir, model, 512);
        assert_eq!(
            pick_tier_asset(&dir, model, 1024).map(|(side, _)| side),
            Some(512)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn entry_with_path(model_id: &str, path: &str) -> ImportedModelEntry {
        ImportedModelEntry {
            model_id: model_id.to_string(),
            name: "modelo".to_string(),
            category: None,
            state: AssetState::Ready,
            raiasset_path: PathBuf::from(path),
            source_path: "modelo.glb".to_string(),
            source_size: 0,
            source_mtime_secs: 0,
            importer_version: 1,
        }
    }

    #[test]
    fn a_higher_tier_asset_serves_a_lower_tier_without_touching_disk() {
        // La carpeta no existe: si tocara el disco, esta resolución fallaría.
        let entry = entry_with_path(
            "model_tier_abcdef",
            "no/existe/model_tier_abcdef_t2048.raiasset",
        );
        assert_eq!(
            entry.raiasset_for_tier(1024).file_name().unwrap(),
            "model_tier_abcdef_t2048.raiasset"
        );
        // Cadena completa (empaquetado): sirve a cualquier tier.
        let full_chain =
            entry_with_path("model_tier_abcdef", "no/existe/model_tier_abcdef.raiasset");
        assert_eq!(
            full_chain.raiasset_for_tier(4096).file_name().unwrap(),
            "model_tier_abcdef.raiasset"
        );
    }

    #[test]
    fn manifest_path_points_at_the_tier_file_that_exists_on_disk() {
        assert_eq!(
            relative_manifest_path_for(
                Path::new("C:/tmp/imported/models/model_tier_abcdef_t1024.raiasset"),
                "model_tier_abcdef"
            ),
            "imported/models/model_tier_abcdef_t1024.raiasset"
        );
        // Sin sufijo de tier (empaquetado) conserva el nombre real del archivo.
        assert_eq!(
            relative_manifest_path_for(Path::new("C:/tmp/models/player.raiasset"), "model_player"),
            "imported/models/player.raiasset"
        );
    }
}

#[cfg(test)]
mod provenance_and_tracking_tests {
    use super::*;
    use rai_engine_core::assets::{
        BakeInput, BakeMeshPart, CompressionType, MaterialDesc, RAI_IMPORTER_VERSION, RtexData,
        SourceExt, StaticMeshVertex, TextureFormat, write_raiasset,
    };
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

    fn temp_dir() -> PathBuf {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("rai_provenance_assets_{}_{id}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// Escribe un `.raiasset` mínimo con la huella indicada; la versión del
    /// importador se parchea en la cabecera cuando difiere de la actual
    /// (mismo recurso que los tests de `load.rs`).
    fn write_baked(
        dir: &Path,
        file_name: &str,
        source_size: u64,
        source_mtime_secs: u64,
        importer_version: u16,
    ) -> PathBuf {
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Glb,
            source_size,
            source_mtime_secs,
            source_sha256: None,
            bake_tier: 1024,
            textures: vec![RtexData {
                width: 1,
                height: 1,
                texture_format: TextureFormat::Rgba8UnormSrgb,
                compression_type: CompressionType::None,
                mips: vec![vec![255u8; 4]],
            }],
            materials: vec![MaterialDesc {
                material_index: 0,
                texture_chunk_index: 0,
                metallic_roughness_texture_chunk_index: u32::MAX,
                occlusion_texture_chunk_index: u32::MAX,
                emissive_texture_chunk_index: u32::MAX,
                normal_texture_chunk_index: u32::MAX,
                name: "mat".to_string(),
                base_color_factor: [1.0; 4],
                emissive_factor: [0.0; 3],
                normal_scale: 1.0,
                alpha_mode: 0,
                alpha_cutoff: 0.5,
            }],
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 0,
                forward_xz: [0.0, 1.0],
                local_bounds: ([0.0; 3], [1.0; 3]),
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
        let mut bytes = Vec::new();
        write_raiasset(&mut bytes, &input).expect("bake fixture");
        if importer_version != RAI_IMPORTER_VERSION {
            bytes[6..8].copy_from_slice(&importer_version.to_le_bytes());
        }
        let path = dir.join(file_name);
        std::fs::write(&path, &bytes).expect("write baked fixture");
        path
    }

    const SIZE: u64 = 100;
    const MTIME: u64 = 2_000;

    #[test]
    fn matching_header_fingerprints_are_not_stale() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        write_baked(
            &dir,
            &tier_raiasset_file_name(model, 512),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION,
        );
        write_baked(
            &dir,
            &tier_raiasset_file_name(model, 1024),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION,
        );
        assert!(!tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        // Sin archivos no hay nada que invalidar.
        assert!(!tier_headers_stale(
            &dir,
            "model_inexistente",
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_source_fingerprint_mismatch_makes_tiers_stale() {
        // F1 horneado, F2 cargado: los tiers muestran la huella de F1.
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        write_baked(
            &dir,
            &tier_raiasset_file_name(model, 1024),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION,
        );
        assert!(tier_headers_stale(
            &dir,
            model,
            999,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        assert!(tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME + 1,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_header_is_stale() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        std::fs::write(dir.join(tier_raiasset_file_name(model, 1024)), b"x").expect("write junk");
        assert!(tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_importer_version_is_stale_even_with_a_matching_fingerprint() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        write_baked(
            &dir,
            &tier_raiasset_file_name(model, 1024),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION - 1,
        );
        assert!(tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_full_chain_file_follows_the_same_provenance_rules() {
        let dir = temp_dir();
        let model = "model_tier_abcdef";
        write_baked(
            &dir,
            &format!("{model}.raiasset"),
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION,
        );
        assert!(!tier_headers_stale(
            &dir,
            model,
            SIZE,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        assert!(tier_headers_stale(
            &dir,
            model,
            SIZE + 1,
            MTIME,
            RAI_IMPORTER_VERSION
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_tracking_adds_drains_and_cleans_only_tracked_files() {
        let dir = temp_dir();
        let first = dir.join("primero.raiaset");
        let second = dir.join("segundo.raiaset");
        let untracked = dir.join("no_registrado.raiaset");
        for path in [&first, &second, &untracked] {
            std::fs::write(path, b"x").expect("write tracked fixture");
        }

        track_session_artifact(&first);
        track_session_artifact(&second);
        let drained = drain_session_artifacts();
        assert!(
            drained.contains(&first),
            "drain devuelve lo registrado: {drained:?}"
        );
        assert!(
            drained.contains(&second),
            "drain devuelve lo registrado: {drained:?}"
        );
        assert!(!drained.contains(&untracked));
        assert!(first.is_file(), "drain no borra, solo vacía el registro");

        track_session_artifact(&first);
        // Una ruta ya ausente no rompe la limpieza (best-effort).
        track_session_artifact(&dir.join("ausente.raiaset"));
        cleanup_session_artifacts();
        assert!(
            !first.exists(),
            "la limpieza borra lo registrado en la sesión"
        );
        assert!(second.is_file(), "lo drenado antes ya no es de la sesión");
        assert!(untracked.is_file(), "lo no registrado nunca se toca");
        assert!(drain_session_artifacts().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod import_progress_tests {
    use super::*;

    fn entry(model_id: &str, state: AssetState) -> ImportedModelEntry {
        ImportedModelEntry {
            model_id: model_id.to_string(),
            name: "modelo".to_string(),
            category: None,
            state,
            raiasset_path: PathBuf::from(format!("{model_id}.raiasset")),
            source_path: format!("{model_id}.glb"),
            source_size: 0,
            source_mtime_secs: 0,
            importer_version: 1,
        }
    }

    #[test]
    fn progress_notice_is_sent_once_per_import_attempt() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        // Sondeos posteriores mientras la importación sigue: sin repetir aviso.
        assert!(!registry.mark_import_progress_notified("model_a"));
        assert!(!registry.mark_import_progress_notified("model_a"));
    }

    #[test]
    fn a_reimport_of_the_same_model_notifies_again() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        assert!(!registry.mark_import_progress_notified("model_a"));
        // Reimportación: entrada nueva para el mismo id.
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        assert!(!registry.mark_import_progress_notified("model_a"));
    }

    #[test]
    fn a_failed_import_notifies_again_on_the_next_attempt() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        registry.set_state("model_a", AssetState::Failed);
        // Reintento que reutiliza la entrada sin insertar una nueva.
        registry.set_state("model_a", AssetState::Importing);
        assert!(registry.mark_import_progress_notified("model_a"));
    }

    #[test]
    fn a_finished_import_notifies_again() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        registry.mark_baked("model_a", PathBuf::from("a.raiasset"), 1, 0);
        // `mark_baked` cierra el intento: sin reinsertar, el aviso vuelve a salir.
        assert!(registry.import_progress_notified.is_empty());
        assert!(registry.mark_import_progress_notified("model_a"));
    }

    #[test]
    fn removed_models_do_not_keep_stale_notifications() {
        let mut registry = ImportedModelRegistry::default();
        registry.insert(entry("model_a", AssetState::Importing));
        assert!(registry.mark_import_progress_notified("model_a"));
        registry.remove("model_a");
        // `remove` debe limpiar el aviso; el fallback de id desconocido lo ocultaría.
        assert!(registry.import_progress_notified.is_empty());
    }

    #[test]
    fn unknown_models_keep_the_previous_notice_behavior() {
        // Sin entrada no hay intento de importación que deduplicar: se avisa.
        let mut registry = ImportedModelRegistry::default();
        assert!(registry.mark_import_progress_notified("ruta/sin/registro.glb"));
        assert!(registry.mark_import_progress_notified("ruta/sin/registro.glb"));
    }
}
