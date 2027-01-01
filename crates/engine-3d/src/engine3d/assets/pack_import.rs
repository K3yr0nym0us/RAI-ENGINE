//! Importación de packs de modelos: modelo completo + variantes por grupo.

use std::path::{Path, PathBuf};

use rai_engine_core::assets::AssetState;

use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};
use crate::engine3d::config_3d::runtime_lod::prepare_model_lods;
use crate::engine3d::config_3d::static_model_cache::ModelPreloadCpuResult;
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event};

use super::bake::{PreparedBake, bake_to_raiasset, current_importer_version};
use super::import::{bake_missing_upper_tiers, upper_tiers_to_bake};
use super::registry::{
    ImportedModelEntry, ModelPackRecord, detect_model_pack, generate_model_id, imported_models_dir,
    load_pack_record, pack_part_asset_name, pack_part_infos, raiasset_path_for_tier,
    source_fingerprint,
};
use super::tier_bake::TierBakeMsg;

#[derive(Clone)]
enum SplitJobParts {
    /// Todas las piezas del archivo (modelo completo / pack padre).
    Full,
    /// Subconjunto de índices de pieza (`editor_parts`).
    Subset(Vec<u32>),
}

struct SplitJobSpec {
    model_id: String,
    category: Option<String>,
    parts: SplitJobParts,
    raiasset_path: PathBuf,
    invalidate_tiers: bool,
    bake_tiers: bool,
    track_artifact: bool,
}

struct PackPersistenceSpec {
    record: ModelPackRecord,
    parent_model_id: String,
    parent_raiasset: PathBuf,
    variant_assets: Vec<(String, PathBuf)>,
}

impl State {
    /// Hornea cada grupo de variantes como modelo independiente reutilizando
    /// una sola lectura del archivo fuente.
    pub(super) fn start_split_import(
        &mut self,
        source_key: &str,
        base_name: &str,
        default_category: Option<&str>,
        groups: Vec<crate::engine3d::ipc::ModelImportGroup>,
        size: u64,
        mtime: u64,
    ) {
        let mut jobs: Vec<SplitJobSpec> = Vec::new();
        let tier_side = u16::try_from(self.graphics_texture_tier.max_dimension()).unwrap_or(0);
        for (index, group) in groups.into_iter().enumerate() {
            if group.parts.is_empty() {
                continue;
            }
            let requested_name = group.name.trim();
            let name = if requested_name.is_empty() {
                format!("{base_name} {}", index + 1)
            } else {
                requested_name.to_string()
            };
            if let Some(job) = self.prepare_split_variant_job(
                source_key,
                &name,
                group.category.as_deref(),
                default_category,
                group.parts,
                None,
                size,
                mtime,
                tier_side,
                true,
            ) {
                jobs.push(job);
            }
        }
        self.spawn_split_jobs(source_key, jobs, None);
    }

    /// Importa un pack detectado (modelo estático con varios grupos): hornea el
    /// modelo completo (fila del pack) y cada grupo como variante `.raiasset`
    /// independiente en una sola lectura del archivo fuente.
    pub(super) fn start_pack_import(
        &mut self,
        key: &str,
        name: &str,
        category: Option<&str>,
        bundled_env: Option<super::bundled_environment_models::BundledEnvModel>,
        record: ModelPackRecord,
        size: u64,
        mtime: u64,
        tier_side: u16,
    ) {
        let path_buf = PathBuf::from(key);
        let anchored_id = super::registry::model_id_from_enhanced_glb_path(&path_buf);
        let parent_model_id = anchored_id
            .clone()
            .unwrap_or_else(|| generate_model_id(key));
        let mut record = record;
        record.model_id = parent_model_id.clone();
        record.source_path = key.to_string();
        record.name = name.to_string();
        if let Some(normalized) = crate::engine3d::ipc::normalize_model_library_category(category) {
            record.category = Some(normalized);
        }
        let category_string = record.category.clone();

        let previous_entry = anchored_id
            .as_deref()
            .and_then(|id| self.imported_model_registry.get(id))
            .cloned()
            .or_else(|| {
                self.imported_model_registry
                    .get_by_source_path(key)
                    .cloned()
            });
        let registry_stale = previous_entry.as_ref().is_some_and(|previous| {
            previous.source_size != size
                || previous.source_mtime_secs != mtime
                || previous.importer_version < current_importer_version()
        });
        let provenance_id = anchored_id
            .clone()
            .unwrap_or_else(|| generate_model_id(key));
        let tiers_stale = registry_stale
            || super::registry::tier_headers_stale(
                &imported_models_dir(),
                &provenance_id,
                size,
                mtime,
                current_importer_version(),
            );
        let pack_parts = pack_part_infos(&record);
        let existing_entry = previous_entry.clone().filter(|existing| {
            existing.state.is_usable()
                && existing.source_size == size
                && existing.source_mtime_secs == mtime
                && existing.importer_version >= current_importer_version()
        });
        if let Some(existing) = existing_entry
            && let Some(raiasset_path) = self
                .retarget_model_tier_asset(&existing.model_id)
                .filter(|path| path.is_file())
        {
            self.model_store.insert(
                key.to_string(),
                crate::engine3d::ipc::ModelStoreEntry {
                    name: name.to_string(),
                    category: category_string.clone(),
                    model_id: Some(existing.model_id.clone()),
                    raiasset_path: Some(raiasset_path.to_string_lossy().into_owned()),
                    is_pack: true,
                    pack_parts: pack_parts.clone(),
                    ..Default::default()
                },
            );
            self.enqueue_gpu_from_raiasset_in_background(
                &existing.model_id,
                &raiasset_path,
                name,
                category_string.as_deref() == Some("character"),
            );
            self.ensure_model_pack(
                key,
                &existing.model_id,
                name,
                category_string.as_deref(),
                Some(&raiasset_path),
                Some(record),
            );
            return;
        }

        let raiasset_path = match bundled_env {
            Some(model) => imported_models_dir().join(model.raiasset),
            None => raiasset_path_for_tier(&parent_model_id, u32::from(tier_side)),
        };
        if anchored_id.is_none() && bundled_env.is_none() {
            self.model_scene_ids
                .insert(parent_model_id.clone(), self.editor_scenes.active_scene_id);
        }
        self.imported_model_registry.insert(ImportedModelEntry {
            model_id: parent_model_id.clone(),
            name: name.to_string(),
            category: category_string.clone(),
            state: AssetState::Importing,
            raiasset_path: raiasset_path.clone(),
            source_path: key.to_string(),
            source_size: size,
            source_mtime_secs: mtime,
            importer_version: 0,
        });
        if anchored_id.is_some() {
            let kept_id = parent_model_id.clone();
            self.model_store.retain(|store_key, entry| {
                store_key == key || entry.model_id.as_deref() != Some(kept_id.as_str())
            });
        }
        self.model_store.insert(
            key.to_string(),
            crate::engine3d::ipc::ModelStoreEntry {
                name: name.to_string(),
                category: category_string.clone(),
                model_id: Some(parent_model_id.clone()),
                raiasset_path: None,
                is_pack: true,
                pack_parts: pack_parts.clone(),
                ..Default::default()
            },
        );
        send_event(&EngineEvent::ModelAssetImporting {
            model_id: parent_model_id.clone(),
            path: key.to_string(),
            name: name.to_string(),
            category: category_string.clone(),
        });
        if self.model_preload_inflight.contains(&parent_model_id) {
            return;
        }
        self.model_preload_inflight.insert(parent_model_id.clone());
        self.begin_texture_work(super::texture_work::WorkKey::active_bake(&parent_model_id));
        crate::engine3d::config_3d::model_asset::invalidate_gltf_import_cache(&path_buf);
        if tiers_stale && anchored_id.is_none() {
            let orphan = super::registry::enhanced_glb_path_for_id(&parent_model_id);
            let _ = std::fs::remove_file(&orphan);
        }

        let mut variant_jobs = Vec::new();
        let mut variant_assets: Vec<(String, PathBuf)> = Vec::new();
        for part in &record.parts {
            if let Some(job) = self.prepare_split_variant_job(
                key,
                &part.name,
                part.category.as_deref().or(category_string.as_deref()),
                category_string.as_deref(),
                part.parts.clone(),
                Some(&parent_model_id),
                size,
                mtime,
                tier_side,
                false,
            ) {
                variant_assets.push((part.model_id.clone(), job.raiasset_path.clone()));
                variant_jobs.push(job);
            } else if let Some(entry) = self
                .imported_model_registry
                .get_by_source_path(&part.variant_key)
                .or_else(|| self.imported_model_registry.get(&part.model_id))
            {
                variant_assets.push((
                    part.model_id.clone(),
                    entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension()),
                ));
            }
        }

        let parent_job = SplitJobSpec {
            model_id: parent_model_id.clone(),
            category: category_string.clone(),
            parts: SplitJobParts::Full,
            raiasset_path: raiasset_path.clone(),
            invalidate_tiers: tiers_stale,
            bake_tiers: bundled_env.is_none(),
            track_artifact: bundled_env.is_none(),
        };
        let mut jobs = vec![parent_job];
        jobs.extend(variant_jobs);
        let persistence = Some(PackPersistenceSpec {
            record,
            parent_model_id,
            parent_raiasset: raiasset_path,
            variant_assets,
        });
        self.spawn_split_jobs(key, jobs, persistence);
    }

    /// Garantiza que un modelo con varios grupos tenga registrados su pack y
    /// sus variantes (reutilizando `.raiasset` en disco cuando existan). Se usa
    /// al descubrir/hornear modelos bundled, demo y auto-descubiertos.
    pub(crate) fn ensure_model_pack(
        &mut self,
        source_key: &str,
        parent_model_id: &str,
        name: &str,
        category: Option<&str>,
        parent_raiasset: Option<&Path>,
        record_override: Option<ModelPackRecord>,
    ) -> bool {
        let source_path = PathBuf::from(source_key);
        let source_exists = source_path.is_file();
        let mut record = if source_exists {
            detect_model_pack(&source_path, source_key, parent_model_id, name, category)
        } else {
            record_override
                .or_else(|| load_pack_record(&super::registry::pack_sidecar_path(&source_path)))
        }
        .map(|record| {
            let mut record = record;
            record.model_id = parent_model_id.to_string();
            record.source_path = super::registry::normalize_source_key(source_key);
            record.name = name.to_string();
            if let Some(normalized) =
                crate::engine3d::ipc::normalize_model_library_category(category)
            {
                record.category = Some(normalized);
            }
            record
        });
        let Some(record) = record.take() else {
            return false;
        };

        let pack_parts = pack_part_infos(&record);
        let normalized_category = crate::engine3d::ipc::normalize_model_library_category(category)
            .or_else(|| record.category.clone());
        let mut updated_parent = false;
        for (key, entry) in self.model_store.iter_mut() {
            if key == source_key
                || key == &record.source_path
                || entry.model_id.as_deref() == Some(parent_model_id)
            {
                entry.model_id = Some(parent_model_id.to_string());
                entry.is_pack = true;
                entry.pack_parts = pack_parts.clone();
                updated_parent = true;
            }
        }
        if !updated_parent {
            self.model_store.insert(
                source_key.to_string(),
                crate::engine3d::ipc::ModelStoreEntry {
                    name: name.to_string(),
                    category: normalized_category.clone(),
                    model_id: Some(parent_model_id.to_string()),
                    raiasset_path: parent_raiasset.map(|path| path.to_string_lossy().into_owned()),
                    is_pack: true,
                    pack_parts: pack_parts.clone(),
                    ..Default::default()
                },
            );
        }

        let (size, mtime) = if source_exists {
            source_fingerprint(&source_path)
        } else {
            (0, 0)
        };
        let tier_side = u16::try_from(self.graphics_texture_tier.max_dimension()).unwrap_or(0);
        let mut jobs = Vec::new();
        let mut variant_assets: Vec<(String, PathBuf)> = Vec::new();
        for part in &record.parts {
            if let Some(job) = self.prepare_split_variant_job(
                source_key,
                &part.name,
                part.category.as_deref().or(normalized_category.as_deref()),
                normalized_category.as_deref(),
                part.parts.clone(),
                Some(parent_model_id),
                size,
                mtime,
                tier_side,
                false,
            ) {
                variant_assets.push((part.model_id.clone(), job.raiasset_path.clone()));
                jobs.push(job);
            } else if let Some(entry) = self
                .imported_model_registry
                .get_by_source_path(&part.variant_key)
                .or_else(|| self.imported_model_registry.get(&part.model_id))
            {
                variant_assets.push((
                    part.model_id.clone(),
                    entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension()),
                ));
            }
        }

        let parent_asset = parent_raiasset
            .filter(|path| path.is_file())
            .map(Path::to_path_buf)
            .or_else(|| {
                self.imported_model_registry
                    .get(parent_model_id)
                    .map(|entry| {
                        entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension())
                    })
                    .filter(|path| path.is_file())
            });
        if jobs.is_empty() {
            if let Some(parent_asset) = parent_asset
                && variant_assets.len() == record.parts.len()
            {
                super::registry::persist_pack_installed_assets(
                    &source_path,
                    parent_model_id,
                    &parent_asset,
                    &variant_assets,
                    &record,
                );
            }
            return true;
        }
        let persistence = parent_asset.map(|parent_asset| PackPersistenceSpec {
            record,
            parent_model_id: parent_model_id.to_string(),
            parent_raiasset: parent_asset,
            variant_assets,
        });
        self.spawn_split_jobs(source_key, jobs, persistence);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_split_variant_job(
        &mut self,
        source_key: &str,
        name: &str,
        group_category: Option<&str>,
        default_category: Option<&str>,
        parts: Vec<u32>,
        pack_model_id: Option<&str>,
        size: u64,
        mtime: u64,
        tier_side: u16,
        enqueue_ready: bool,
    ) -> Option<SplitJobSpec> {
        if parts.is_empty() {
            return None;
        }
        let variant_key = crate::engine3d::assets::registry::variant_source_key(source_key, &parts);
        // Las variantes no llevan pose jugador (`play_parts`): no se permite
        // registrarlas como `character`.
        let category = crate::engine3d::ipc::normalize_model_library_category(group_category)
            .or_else(|| default_category.map(str::to_string))
            .filter(|category| category != "character");
        let variant_model_id = generate_model_id(&variant_key);
        let invalidate_tiers = self
            .imported_model_registry
            .get_by_source_path(&variant_key)
            .is_some_and(|previous| {
                previous.source_size != size
                    || previous.source_mtime_secs != mtime
                    || previous.importer_version < current_importer_version()
            })
            || super::registry::tier_headers_stale(
                &imported_models_dir(),
                &variant_model_id,
                size,
                mtime,
                current_importer_version(),
            );
        let existing_entry = self
            .imported_model_registry
            .get_by_source_path(&variant_key)
            .cloned()
            .filter(|existing| {
                existing.state.is_usable()
                    && existing.source_size == size
                    && existing.source_mtime_secs == mtime
                    && existing.importer_version >= current_importer_version()
            });
        if let Some(existing) = existing_entry
            && let Some(raiasset_path) = self
                .retarget_model_tier_asset(&existing.model_id)
                .filter(|path| path.is_file())
        {
            self.model_store.insert(
                variant_key.clone(),
                crate::engine3d::ipc::ModelStoreEntry {
                    name: existing.name.clone(),
                    category: existing.category.clone(),
                    model_id: Some(existing.model_id.clone()),
                    raiasset_path: Some(raiasset_path.to_string_lossy().into_owned()),
                    pack_model_id: pack_model_id.map(str::to_string),
                    ..Default::default()
                },
            );
            if enqueue_ready {
                self.enqueue_gpu_from_raiasset(
                    &existing.model_id,
                    &raiasset_path,
                    &existing.name,
                    false,
                );
            }
            return None;
        }
        if let Some(raiasset_path) =
            find_reusable_variant_raiasset(Path::new(source_key), &variant_model_id, tier_side)
        {
            let importer_version = super::bundled::bundled_bake_importer_version(&raiasset_path);
            self.imported_model_registry.insert(ImportedModelEntry {
                model_id: variant_model_id.clone(),
                name: name.to_string(),
                category: category.clone(),
                state: AssetState::Ready,
                raiasset_path: raiasset_path.clone(),
                source_path: variant_key.clone(),
                source_size: size,
                source_mtime_secs: mtime,
                importer_version,
            });
            self.model_store.insert(
                variant_key.clone(),
                crate::engine3d::ipc::ModelStoreEntry {
                    name: name.to_string(),
                    category: category.clone(),
                    model_id: Some(variant_model_id.clone()),
                    raiasset_path: Some(raiasset_path.to_string_lossy().into_owned()),
                    pack_model_id: pack_model_id.map(str::to_string),
                    ..Default::default()
                },
            );
            if enqueue_ready {
                self.enqueue_gpu_from_raiasset(&variant_model_id, &raiasset_path, name, false);
            }
            return None;
        }

        let model_id = variant_model_id;
        let raiasset_path = raiasset_path_for_tier(&model_id, u32::from(tier_side));
        self.model_scene_ids
            .insert(model_id.clone(), self.editor_scenes.active_scene_id);
        self.imported_model_registry.insert(ImportedModelEntry {
            model_id: model_id.clone(),
            name: name.to_string(),
            category: category.clone(),
            state: AssetState::Importing,
            raiasset_path: raiasset_path.clone(),
            source_path: variant_key.clone(),
            source_size: size,
            source_mtime_secs: mtime,
            importer_version: 0,
        });
        self.model_store.insert(
            variant_key.clone(),
            crate::engine3d::ipc::ModelStoreEntry {
                name: name.to_string(),
                category: category.clone(),
                model_id: Some(model_id.clone()),
                raiasset_path: None,
                pack_model_id: pack_model_id.map(str::to_string),
                ..Default::default()
            },
        );
        send_event(&EngineEvent::ModelAssetImporting {
            model_id: model_id.clone(),
            path: variant_key,
            name: name.to_string(),
            category: category.clone(),
        });
        Some(SplitJobSpec {
            model_id,
            category,
            parts: SplitJobParts::Subset(parts),
            raiasset_path,
            invalidate_tiers,
            bake_tiers: true,
            track_artifact: true,
        })
    }

    fn spawn_split_jobs(
        &mut self,
        source_key: &str,
        jobs: Vec<SplitJobSpec>,
        persistence: Option<PackPersistenceSpec>,
    ) {
        if jobs.is_empty() {
            return;
        }
        let job_ids: Vec<String> = jobs.iter().map(|job| job.model_id.clone()).collect();
        let active_bakes: Vec<super::texture_work::WorkKey> = jobs
            .iter()
            .map(|job| super::texture_work::WorkKey::active_bake(&job.model_id))
            .collect();
        self.begin_texture_work_batch(active_bakes);
        for job in &jobs {
            self.model_preload_inflight.insert(job.model_id.clone());
        }

        let path_buf = PathBuf::from(source_key);
        let tier_side = u16::try_from(self.graphics_texture_tier.max_dimension()).unwrap_or(0);
        let tx = self.model_preload_tx.clone();
        let tier_tx = self.tier_bake_tx.clone();
        let spawned = std::thread::Builder::new()
            .name("model-split-import".to_string())
            .spawn(move || {
                // Mismo pool acotado que el import normal: las variantes no
                // pueden ocupar todos los núcleos mientras la UI pinta.
                super::bake::install_bake_pool(move || {
                    let bundle =
                        preload_model_cpu_bundle(&path_buf, ModelPreloadOptions::library(None));
                    let (full_parts, anim_asset, _play_parts) = match bundle {
                        Ok(bundle) => bundle,
                        Err(message) => {
                            for job in &jobs {
                                let _ = tx.send(Err((job.model_id.clone(), message.clone())));
                            }
                            return;
                        }
                    };
                    if anim_asset.is_some() {
                        for job in &jobs {
                            let _ = tx.send(Err((
                                job.model_id.clone(),
                                "El modelo está animado; no se puede dividir en variantes"
                                    .to_string(),
                            )));
                        }
                        return;
                    }
                    // Tiers superiores pendientes: se hornean después de publicar
                    // todas las variantes, reutilizando el bake ya preparado.
                    let mut upper: Vec<(String, PreparedBake, Vec<u16>)> = Vec::new();
                    let mut baked_assets: Vec<(String, PathBuf)> = Vec::new();
                    let mut all_ok = true;
                    for job in jobs {
                        let selected: Vec<_> = match &job.parts {
                            SplitJobParts::Full => full_parts.clone(),
                            SplitJobParts::Subset(indices) => indices
                                .iter()
                                .filter_map(|&index| full_parts.get(index as usize).cloned())
                                .collect(),
                        };
                        let mut parts = selected;
                        if parts.is_empty() {
                            all_ok = false;
                            let _ = tx.send(Err((
                                job.model_id,
                                "La variante detectada no contiene geometría".to_string(),
                            )));
                            continue;
                        }
                        let prepared = PreparedBake::new(
                            &path_buf,
                            job.category.as_deref(),
                            &parts,
                            None,
                            None,
                        );
                        if let Err(error) = bake_to_raiasset(
                            &job.raiasset_path,
                            &prepared.input_for_tier(tier_side),
                        ) {
                            all_ok = false;
                            let _ = tx.send(Err((job.model_id, error)));
                            continue;
                        }
                        if job.track_artifact {
                            super::registry::track_session_artifact(&job.raiasset_path);
                        }
                        // Fuente cambiada: fuera los tiers del bake anterior
                        // (salvo el activo recién horneado) antes de calcular.
                        if job.invalidate_tiers {
                            super::registry::remove_tier_assets_except(
                                &imported_models_dir(),
                                &job.model_id,
                                u32::from(tier_side),
                            );
                        }
                        // `Started` antes de publicar la variante: el motor no la
                        // marca `ready` mientras sus tiers superiores se hornean.
                        let upper_tiers = if job.bake_tiers {
                            upper_tiers_to_bake(&job.model_id, u32::from(tier_side))
                        } else {
                            Vec::new()
                        };
                        if !upper_tiers.is_empty() {
                            let _ = tier_tx.send(TierBakeMsg::Started {
                                model_id: job.model_id.clone(),
                                tiers: upper_tiers.clone(),
                            });
                        }
                        prepare_model_lods(&mut parts);
                        let _ = tx.send(Ok(ModelPreloadCpuResult {
                            path: job.model_id.clone(),
                            parts,
                            anim_asset: None,
                            warm_play_character: false,
                            play_character_parts: None,
                            play_only: false,
                        }));
                        baked_assets.push((job.model_id.clone(), job.raiasset_path.clone()));
                        upper.push((job.model_id, prepared, upper_tiers));
                    }
                    let _ = super::registry::mirror_source_file(&path_buf);
                    if let Some(persistence) = persistence
                        && all_ok
                    {
                        let mut assets: Vec<(String, PathBuf)> = Vec::new();
                        for part in &persistence.record.parts {
                            let path = baked_assets
                                .iter()
                                .find(|(id, _)| id == &part.model_id)
                                .map(|(_, path)| path.clone())
                                .or_else(|| {
                                    persistence
                                        .variant_assets
                                        .iter()
                                        .find(|(id, _)| id == &part.model_id)
                                        .map(|(_, path)| path.clone())
                                });
                            match path {
                                Some(path) => assets.push((part.model_id.clone(), path)),
                                None => {
                                    all_ok = false;
                                    break;
                                }
                            }
                        }
                        if all_ok {
                            super::registry::persist_pack_installed_assets(
                                &path_buf,
                                &persistence.parent_model_id,
                                &persistence.parent_raiasset,
                                &assets,
                                &persistence.record,
                            );
                        }
                    }
                    for (model_id, prepared, tiers) in upper {
                        bake_missing_upper_tiers(&prepared, &model_id, &tiers, &tier_tx);
                    }
                });
            });
        if let Err(error) = spawned {
            let message = format!("No se pudo iniciar la importación de variantes: {error}");
            for model_id in job_ids {
                self.emit_model_asset_load_failed(&model_id, message.clone());
            }
        }
    }
}

/// `.raiasset` reutilizable de una variante: en la caché por tiers o persistido
/// junto a la fuente (app instalada tras borrar el `.glb`/`.gltf`).
fn find_reusable_variant_raiasset(
    source_path: &Path,
    variant_model_id: &str,
    tier_side: u16,
) -> Option<PathBuf> {
    let check_source = if source_path.is_file() {
        source_path
    } else {
        Path::new("")
    };
    let mut candidates = Vec::new();
    if let Some(parent) = source_path.parent() {
        candidates.push(parent.join(pack_part_asset_name(variant_model_id)));
    }
    if let Some((_, path)) = super::registry::pick_tier_asset(
        &imported_models_dir(),
        variant_model_id,
        u32::from(tier_side),
    ) {
        candidates.push(path);
    }
    candidates.into_iter().find(|candidate| {
        candidate.is_file()
            && super::bundled::bundled_bake_header_state(candidate, check_source)
                == super::bundled::BundledBakeState::Reuse
    })
}
