//! Hilo de importación: GLB/FBX → bake `.raiasset` → precarga GPU.

use crate::engine3d::config_3d::runtime_lod::prepare_model_lods;
use std::collections::HashSet;
use std::path::PathBuf;

use rai_engine_core::assets::{AssetState, RAI_IMPORTER_VERSION};

use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};
use crate::engine3d::config_3d::static_model_cache::ModelPreloadCpuResult;
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event};

use super::bake::{PreparedBake, bake_to_raiasset, current_importer_version};
use super::registry::{
    ImportedModelEntry, generate_model_id, imported_models_dir, missing_upper_tiers,
    raiasset_path_for_tier, relative_manifest_path_for, source_fingerprint,
};
use super::tier_bake::{TierBakeMsg, TierBakeReport, TierBakeTx};

/// Dedupe of `ModelAssetPreloadStarted` notices.
///
/// Callers poll the preload every frame while a model stays in flight, so
/// without this the same notice was re-sent on each poll. A notice is released
/// when the model leaves `model_preload_inflight` (finished, failed or
/// removed), so a later retry or re-import announces again.
#[derive(Debug, Default)]
pub struct PreloadAnnouncements {
    announced: HashSet<String>,
}

impl PreloadAnnouncements {
    /// Marks `model_id` as announced and returns `true` only the first time.
    pub fn announce(&mut self, model_id: &str) -> bool {
        self.announced.insert(model_id.to_string())
    }

    /// Drops the notice of `model_id`: the next attempt announces again.
    pub fn release(&mut self, model_id: &str) {
        self.announced.remove(model_id);
    }

    /// Forgets every notice (scene reset).
    pub fn clear(&mut self) {
        self.announced.clear();
    }
}

type RaiassetReload = (String, bool, Result<super::load::LoadedRaiassetCpu, String>);

/// Canal de las lecturas de `.raiasset` hechas fuera del hilo del motor.
pub struct RaiassetReloadChannel {
    tx: std::sync::mpsc::Sender<RaiassetReload>,
    rx: std::sync::mpsc::Receiver<RaiassetReload>,
}

impl Default for RaiassetReloadChannel {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self { tx, rx }
    }
}

impl State {
    pub fn start_imported_model_pipeline(
        &mut self,
        source_path: &str,
        name: &str,
        category: Option<&str>,
    ) {
        self.start_imported_model_pipeline_with_groups(source_path, name, category, None);
    }

    /// `groups = Some(..)` importa cada variante como un `.raiasset` propio.
    /// `None` conserva el flujo normal de archivo completo.
    pub fn start_imported_model_pipeline_with_groups(
        &mut self,
        source_path: &str,
        name: &str,
        category: Option<&str>,
        groups: Option<Vec<crate::engine3d::ipc::ModelImportGroup>>,
    ) {
        let key = self.model_path_key(source_path);
        let path_buf = PathBuf::from(&key);
        if !path_buf.is_file() {
            let message = format!("No se encontró el modelo: {source_path}");
            send_event(&EngineEvent::ModelAssetLoadFailed {
                path: key,
                message: message.clone(),
                model_id: None,
            });
            send_event(&EngineEvent::Error { message });
            return;
        }

        let category = crate::engine3d::ipc::normalize_model_library_category(category)
            .or_else(|| self.model_store.get(&key).and_then(|e| e.category.clone()));
        let is_character = category.as_deref() == Some("character");

        let (size, mtime) = source_fingerprint(&path_buf);
        let tier_side = u16::try_from(self.graphics_texture_tier.max_dimension()).unwrap_or(0);
        if let Some(groups) = groups.filter(|groups| !groups.is_empty()) {
            self.start_split_import(&key, name, category.as_deref(), groups, size, mtime);
            return;
        }
        // Copia mejorada de Texture Upscale (`<model_id>.enhanced.glb` en la
        // caché de importados): el nombre ancla el `model_id` original. La
        // huella se lee de la copia (tamaño/mtime cambian en cada Accept), así
        // que el rebake barre los tiers del bake anterior como cualquier
        // fuente cambiada, pero el modelo conserva su identidad.
        let anchored_id = super::registry::model_id_from_enhanced_glb_path(&path_buf);
        let anchored_existing = anchored_id
            .as_deref()
            .and_then(|id| self.imported_model_registry.get(id))
            .cloned();
        let previous_entry = anchored_existing.clone().or_else(|| {
            self.imported_model_registry
                .get_by_source_path(&key)
                .cloned()
        });
        // Fuente cambiada respecto al bake anterior: sus otros tiers quedan
        // obsoletos aunque el archivo exista (el hilo los invalida tras
        // hornear el tiro activo, antes de calcular los superiores).
        let registry_stale = previous_entry.as_ref().is_some_and(|previous| {
            previous.source_size != size
                || previous.source_mtime_secs != mtime
                || previous.importer_version < current_importer_version()
        });
        // Procedencia en disco: el registro en memoria muere con el proceso,
        // pero cada `.raiasset` guarda la huella de la fuente con la que se
        // horneó. Sin esto, una sesión nueva reutiliza tiers de la copia
        // mejorada (Accept sin guardar) solo porque el archivo existe.
        let provenance_id = anchored_id
            .clone()
            .unwrap_or_else(|| generate_model_id(name, &key));
        let tiers_stale = registry_stale
            || super::registry::tier_headers_stale(
                &imported_models_dir(),
                &provenance_id,
                size,
                mtime,
                current_importer_version(),
            );
        let existing_entry = previous_entry.filter(|existing| {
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
            // Una copia anclada sustituye a la clave anterior del mismo
            // `model_id` en la biblioteca (sin filas duplicadas).
            if anchored_id.is_some() {
                let kept_id = existing.model_id.clone();
                self.model_store.retain(|store_key, entry| {
                    store_key == &key || entry.model_id.as_deref() != Some(kept_id.as_str())
                });
            }
            self.model_store.insert(
                key.clone(),
                crate::engine3d::ipc::ModelStoreEntry {
                    name: name.to_string(),
                    category: category.clone(),
                    model_id: Some(existing.model_id.clone()),
                    raiasset_path: Some(raiasset_path.to_string_lossy().into_owned()),
                },
            );
            self.enqueue_gpu_from_raiasset_in_background(
                &existing.model_id,
                &raiasset_path,
                name,
                is_character,
            );
            return;
        }

        let model_id = anchored_id
            .clone()
            .unwrap_or_else(|| generate_model_id(name, &key));
        let raiasset_path = raiasset_path_for_tier(&model_id, u32::from(tier_side));

        // Recursos por escena: un modelo importado en la sesión pertenece a la
        // escena activa (docs/yaml/persistence/Save_Proyect_Model.yaml). Una
        // copia anclada conserva el alcance que ya tenía el modelo.
        if anchored_existing.is_none() {
            self.model_scene_ids
                .insert(model_id.clone(), self.editor_scenes.active_scene_id);
        }

        self.imported_model_registry.insert(ImportedModelEntry {
            model_id: model_id.clone(),
            name: name.to_string(),
            category: category.clone(),
            state: AssetState::Importing,
            raiasset_path: raiasset_path.clone(),
            source_path: key.clone(),
            source_size: size,
            source_mtime_secs: mtime,
            importer_version: 0,
        });

        // La biblioteca lista una sola fila por `model_id`: la copia anclada
        // releva a la clave del modelo original.
        if anchored_id.is_some() {
            let kept_id = model_id.clone();
            self.model_store.retain(|store_key, entry| {
                store_key == &key || entry.model_id.as_deref() != Some(kept_id.as_str())
            });
        }
        self.model_store.insert(
            key.clone(),
            crate::engine3d::ipc::ModelStoreEntry {
                name: name.to_string(),
                category: category.clone(),
                model_id: Some(model_id.clone()),
                raiasset_path: None,
            },
        );

        send_event(&EngineEvent::ModelAssetImporting {
            model_id: model_id.clone(),
            path: key.clone(),
            name: name.to_string(),
            category: category.clone(),
        });

        if self.model_preload_inflight.contains(&model_id) {
            return;
        }
        self.model_preload_inflight.insert(model_id.clone());
        // El bake del tier activo es trabajo de texturas desde ya: el selector
        // no puede cambiar de tier mientras se escribe este `.raiasset`.
        self.begin_texture_work(super::texture_work::WorkKey::active_bake(&model_id));
        // La ruta puede reutilizarse con bytes nuevos (la copia mejorada se
        // sobrescribe en cada Accept): sin esto el parseo cacheado serviría
        // las texturas anteriores y el rebake hornearía lo viejo.
        crate::engine3d::config_3d::model_asset::invalidate_gltf_import_cache(&path_buf);

        // Copia mejorada huérfana: viniendo de la fuente original, sus tiers
        // acaban de invalidarse por procedencia; la copia ya no ancla nada
        // útil. Borrado best-effort (bloqueada en Windows = se salta). Si la
        // fuente actual ES la copia anclada, nunca se toca.
        if tiers_stale && anchored_id.is_none() {
            let orphan = super::registry::enhanced_glb_path_for_id(&model_id);
            let _ = std::fs::remove_file(&orphan);
        }

        let tx = self.model_preload_tx.clone();
        let tier_tx = self.tier_bake_tx.clone();
        let tiers_stale_thread = tiers_stale;
        let model_id_thread = model_id.clone();
        let raiasset_path_thread = raiasset_path.clone();
        let key_thread = key.clone();
        let name_thread = name.to_string();
        let category_label = self.model_store.get(&key).and_then(|e| e.category.clone());

        if let Err(e) = std::thread::Builder::new()
            .name(format!("model-import-{model_id_thread}"))
            .spawn(move || {
                let options = ModelPreloadOptions::library(
                    if category_label.as_deref() == Some("character") {
                        Some("character")
                    } else {
                        None
                    },
                );

                let label = model_id_thread.clone();
                let started = std::time::Instant::now();
                // Un pánico aquí dejaba el modelo `inflight` para siempre y el
                // hilo del motor esperando 120 s su caché GPU. Se captura para
                // publicarlo como fallo de carga con su mensaje.
                let heavy_import = || -> Result<(ModelPreloadCpuResult, PreparedBake), String> {
                    let stage = std::time::Instant::now();
                    let (mut parts, anim_asset, play_parts) =
                        preload_model_cpu_bundle(&path_buf, options)?;
                    log::debug!(
                        "[Import] {label}: malla y texturas en {} ms (partes={} variantes={})",
                        stage.elapsed().as_millis(),
                        parts.len(),
                        play_parts.as_ref().map_or(0, Vec::len)
                    );

                    // Malla, materiales, esqueleto y clips se resuelven una
                    // sola vez: los tiers superiores reutilizan este trabajo
                    // en vez de volver a parsear el modelo.
                    let stage = std::time::Instant::now();
                    let prepared = PreparedBake::new(
                        &path_buf,
                        category_label.as_deref(),
                        &parts,
                        play_parts.as_deref(),
                        anim_asset.as_deref(),
                    );
                    log::debug!(
                        "[Import] {label}: preparación del bake en {} ms (texturas={} materiales={})",
                        stage.elapsed().as_millis(),
                        prepared.texture_count(),
                        prepared.material_count()
                    );

                    let stage = std::time::Instant::now();
                    bake_to_raiasset(&raiasset_path_thread, &prepared.input_for_tier(tier_side))?;
                    super::registry::track_session_artifact(&raiasset_path_thread);
                    let _ = super::registry::mirror_source_file(&path_buf);
                    log::info!(
                        "[Import] {label}: .raiasset escrito en {} ms (total {} ms)",
                        stage.elapsed().as_millis(),
                        started.elapsed().as_millis()
                    );

                    prepare_model_lods(&mut parts);
                    Ok((
                        ModelPreloadCpuResult {
                            path: model_id_thread.clone(),
                            parts,
                            anim_asset,
                            warm_play_character: options.warm_play_character,
                            play_character_parts: play_parts,
                            play_only: false,
                        },
                        prepared,
                    ))
                };
                let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // Todo el trabajo pesado (parseo, preparación y compresión)
                    // corre en el pool acotado: el global ocuparía todos los
                    // núcleos y el hilo de la UI competiría con el horneado.
                    super::bake::install_bake_pool(heavy_import)
                }));

                let (result, prepared) = match loaded {
                    Ok(Ok((result, prepared))) => (Ok(result), Some(prepared)),
                    Ok(Err(message)) => (Err(message), None),
                    Err(payload) => {
                        let message = panic_payload_message(payload.as_ref());
                        log::error!("[Import] {label}: pánico en la importación: {message}");
                        (Err(format!("pánico en la importación: {message}")), None)
                    }
                };

                // Fuente cambiada: fuera los tiers del bake anterior (salvo el
                // activo recién horneado) para que el cálculo siguiente no los
                // dé por buenos solo porque el archivo existe.
                if tiers_stale_thread && prepared.is_some() {
                    let removed = super::registry::remove_tier_assets_except(
                        &imported_models_dir(),
                        &model_id_thread,
                        u32::from(tier_side),
                    );
                    if removed > 0 {
                        log::debug!(
                            "[bake] {model_id_thread}: {removed} tiers obsoletos retirados (fuente cambiada)"
                        );
                    }
                }
                // `Started` se envía antes de publicar el tier activo: el motor
                // recoge los lotes antes de las precargas, así el modelo no
                // puede quedar `ready` mientras el horneado sigue en marcha.
                let upper_tiers = prepared
                    .as_ref()
                    .map(|_| upper_tiers_to_bake(&model_id_thread, u32::from(tier_side)))
                    .unwrap_or_default();
                if !upper_tiers.is_empty() {
                    let _ = tier_tx.send(TierBakeMsg::Started {
                        model_id: model_id_thread.clone(),
                        tiers: upper_tiers.clone(),
                    });
                }
                // El tier activo se publica ya: la UI puede usar el modelo. Los
                // tiers superiores se hornean después, en este mismo hilo.
                let _ = tx.send(result.map_err(|msg| (model_id_thread.clone(), msg)));
                if let Some(prepared) = prepared {
                    bake_missing_upper_tiers(&prepared, &model_id_thread, &upper_tiers, &tier_tx);
                }
                let _ = (key_thread, name_thread);
            })
        {
            self.release_model_preload_inflight(&model_id);
            self.imported_model_registry
                .set_state(&model_id, AssetState::Failed);
            self.model_store.remove(&key);
            self.drain_texture_work_for_model(&model_id);
            let message = format!("No se pudo importar {name}: {e}");
            send_event(&EngineEvent::ModelAssetLoadFailed {
                path: key,
                message,
                model_id: Some(model_id),
            });
        }
    }

    /// Emits `ModelAssetPreloadStarted` once per model and preload attempt.
    fn announce_model_preload(&mut self, model_id: &str, name: &str, category: Option<String>) {
        if !self.model_preload_announced.announce(model_id) {
            return;
        }
        send_event(&EngineEvent::ModelAssetPreloadStarted {
            path: model_id.to_string(),
            name: name.to_string(),
            model_id: Some(model_id.to_string()),
            category,
        });
    }

    /// Drops an in-flight preload marker together with its announcement.
    pub(crate) fn release_model_preload_inflight(&mut self, path: &str) {
        self.model_preload_inflight.remove(path);
        self.model_preload_announced.release(path);
    }

    pub fn enqueue_gpu_from_raiasset(
        &mut self,
        model_id: &str,
        raiasset_path: &std::path::Path,
        name: &str,
        is_character: bool,
    ) {
        // Un asset por tier: se sirve el del tier activo (o el mejor disponible)
        // aunque el llamador traiga la ruta de otro tier o la del manifiesto.
        let raiasset_path = self
            .imported_model_registry
            .get(model_id)
            .map(|entry| entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension()))
            .unwrap_or_else(|| raiasset_path.to_path_buf());
        let raiasset_path = raiasset_path.as_path();
        // El renderer necesita la categoría también mientras el modelo sigue
        // cargando, para listarlo en los selectores filtrados.
        let category = self
            .imported_model_registry
            .get(model_id)
            .and_then(|entry| entry.category.clone());
        if self.static_model_cache.contains_key(model_id) {
            if is_character {
                let _ = self.ensure_play_character_model_cached(model_id);
                self.ensure_play_character_model_assets_cached(model_id);
            }
            send_event(&EngineEvent::ModelAssetLoaded {
                path: model_id.to_string(),
                name: name.to_string(),
                model_id: Some(model_id.to_string()),
                category,
            });
            return;
        }
        if self.model_preload_inflight.contains(model_id) {
            self.announce_model_preload(model_id, name, category.clone());
            return;
        }

        let loaded = match load_with_lods(raiasset_path) {
            Ok(cpu) => cpu,
            Err(e) => {
                self.fail_raiasset_load(model_id, e);
                return;
            }
        };

        self.model_preload_inflight.insert(model_id.to_string());
        self.announce_model_preload(model_id, name, category);
        self.enqueue_loaded_raiasset(model_id, loaded, is_character);
    }

    /// Igual que [`Self::enqueue_gpu_from_raiasset`], pero lee y descomprime el
    /// asset en un hilo: el modelo queda `inflight` hasta que
    /// [`Self::poll_raiasset_reloads`] lo encola para GPU.
    pub fn enqueue_gpu_from_raiasset_in_background(
        &mut self,
        model_id: &str,
        raiasset_path: &std::path::Path,
        name: &str,
        is_character: bool,
    ) {
        if self.static_model_cache.contains_key(model_id)
            || self.model_preload_inflight.contains(model_id)
        {
            // Sin lectura de disco: el camino directo solo avisa.
            self.enqueue_gpu_from_raiasset(model_id, raiasset_path, name, is_character);
            return;
        }
        let entry = self.imported_model_registry.get(model_id);
        let category = entry.and_then(|entry| entry.category.clone());
        let path = entry
            .map(|entry| entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension()))
            .unwrap_or_else(|| raiasset_path.to_path_buf());
        let tx = self.raiasset_reload.tx.clone();
        let id = model_id.to_string();
        let spawned = std::thread::Builder::new()
            .name("raiasset-load".to_string())
            .spawn(move || {
                let loaded = std::panic::catch_unwind(|| load_with_lods(&path))
                    .unwrap_or_else(|payload| Err(panic_payload_message(payload.as_ref())));
                let _ = tx.send((id, is_character, loaded));
            });
        if spawned.is_err() {
            self.enqueue_gpu_from_raiasset(model_id, raiasset_path, name, is_character);
            return;
        }
        self.model_preload_inflight.insert(model_id.to_string());
        self.announce_model_preload(model_id, name, category);
    }

    /// Recoge las lecturas de `.raiasset` en segundo plano ya terminadas.
    pub(crate) fn poll_raiasset_reloads(&mut self) {
        while let Ok((model_id, is_character, loaded)) = self.raiasset_reload.rx.try_recv() {
            // Modelo quitado o escena reiniciada mientras se leía, o ya
            // atendido por otra vía: el resultado sobra.
            if !self.model_preload_inflight.contains(&model_id)
                || self.static_model_cache.contains_key(&model_id)
                || self
                    .model_preload_gpu_queue
                    .iter()
                    .any(|pending| pending.path == model_id)
            {
                continue;
            }
            match loaded {
                Ok(loaded) => self.enqueue_loaded_raiasset(&model_id, loaded, is_character),
                Err(message) => {
                    self.drop_pending_load_models_for_path(&model_id);
                    self.drop_pending_entity_model_replaces_for_path(&model_id);
                    self.fail_raiasset_load(&model_id, message);
                }
            }
        }
    }

    fn enqueue_loaded_raiasset(
        &mut self,
        model_id: &str,
        loaded: super::load::LoadedRaiassetCpu,
        is_character: bool,
    ) {
        self.raiasset_material_tex
            .insert(model_id.to_string(), loaded.material_tex_chunks);
        self.enqueue_model_preload_for_gpu(ModelPreloadCpuResult {
            path: model_id.to_string(),
            parts: loaded.editor_parts,
            anim_asset: loaded.anim_asset,
            warm_play_character: is_character,
            play_character_parts: loaded.play_parts,
            play_only: false,
        });
    }

    fn fail_raiasset_load(&mut self, model_id: &str, message: String) {
        self.drain_texture_work_for_model(model_id);
        self.release_model_preload_inflight(model_id);
        send_event(&EngineEvent::ModelAssetLoadFailed {
            path: model_id.to_string(),
            message,
            model_id: Some(model_id.to_string()),
        });
    }

    /// Hornea cada grupo de variantes como modelo independiente reutilizando
    /// una sola lectura del archivo fuente.
    fn start_split_import(
        &mut self,
        source_key: &str,
        base_name: &str,
        default_category: Option<&str>,
        groups: Vec<crate::engine3d::ipc::ModelImportGroup>,
        size: u64,
        mtime: u64,
    ) {
        struct SplitJob {
            model_id: String,
            category: Option<String>,
            parts: Vec<u32>,
            raiasset_path: PathBuf,
            // Misma invalidación de tiers obsoletos que la importación normal.
            invalidate_tiers: bool,
        }

        let mut jobs: Vec<SplitJob> = Vec::new();
        let tier_side = u16::try_from(self.graphics_texture_tier.max_dimension()).unwrap_or(0);
        for (index, group) in groups.into_iter().enumerate() {
            let parts = group.parts;
            if parts.is_empty() {
                continue;
            }
            let variant_key =
                crate::engine3d::assets::registry::variant_source_key(source_key, &parts);
            let requested_name = group.name.trim();
            let name = if requested_name.is_empty() {
                format!("{base_name} {}", index + 1)
            } else {
                requested_name.to_string()
            };
            // Las variantes no llevan pose jugador (`play_parts`): no se permite
            // registrarlas como `character`.
            let category =
                crate::engine3d::ipc::normalize_model_library_category(group.category.as_deref())
                    .or_else(|| default_category.map(str::to_string))
                    .filter(|category| category != "character");

            // Procedencia en disco (igual que la importación normal): sin
            // entrada en el registro, los tiers de otra sesión solo se dan
            // por buenos si su cabecera trae la huella de esta fuente.
            let variant_model_id = generate_model_id(&name, &variant_key);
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
                    },
                );
                self.enqueue_gpu_from_raiasset(
                    &existing.model_id,
                    &raiasset_path,
                    &existing.name,
                    false,
                );
                continue;
            }

            let model_id = variant_model_id;
            let raiasset_path = raiasset_path_for_tier(&model_id, u32::from(tier_side));
            self.model_scene_ids
                .insert(model_id.clone(), self.editor_scenes.active_scene_id);
            self.imported_model_registry.insert(ImportedModelEntry {
                model_id: model_id.clone(),
                name: name.clone(),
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
                    name: name.clone(),
                    category: category.clone(),
                    model_id: Some(model_id.clone()),
                    raiasset_path: None,
                },
            );
            send_event(&EngineEvent::ModelAssetImporting {
                model_id: model_id.clone(),
                path: variant_key,
                name: name.clone(),
                category: category.clone(),
            });
            jobs.push(SplitJob {
                model_id,
                category,
                parts,
                raiasset_path,
                invalidate_tiers,
            });
        }
        if jobs.is_empty() {
            return;
        }
        let active_bakes: Vec<super::texture_work::WorkKey> = jobs
            .iter()
            .map(|job| super::texture_work::WorkKey::active_bake(&job.model_id))
            .collect();
        self.begin_texture_work_batch(active_bakes);
        for job in &jobs {
            self.model_preload_inflight.insert(job.model_id.clone());
        }

        let path_buf = PathBuf::from(source_key);
        let tx = self.model_preload_tx.clone();
        let tier_tx = self.tier_bake_tx.clone();
        type ThreadJob = (String, Option<String>, Vec<u32>, PathBuf, bool);
        let thread_jobs: Vec<ThreadJob> = jobs
            .iter()
            .map(|job| {
                (
                    job.model_id.clone(),
                    job.category.clone(),
                    job.parts.clone(),
                    job.raiasset_path.clone(),
                    job.invalidate_tiers,
                )
            })
            .collect();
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
                            for (model_id, _, _, _, _) in &thread_jobs {
                                let _ = tx.send(Err((model_id.clone(), message.clone())));
                            }
                            return;
                        }
                    };
                    if anim_asset.is_some() {
                        for (model_id, _, _, _, _) in &thread_jobs {
                            let _ = tx.send(Err((
                                model_id.clone(),
                                "El modelo está animado; no se puede dividir en variantes"
                                    .to_string(),
                            )));
                        }
                        return;
                    }
                    // Tiers superiores pendientes: se hornean después de publicar
                    // todas las variantes, reutilizando el bake ya preparado.
                    let mut upper: Vec<(String, PreparedBake, Vec<u16>)> = Vec::new();
                    for (model_id, category, part_indices, raiasset_path, invalidate_tiers) in
                        thread_jobs
                    {
                        let mut parts: Vec<_> = part_indices
                            .iter()
                            .filter_map(|&index| full_parts.get(index as usize).cloned())
                            .collect();
                        if parts.is_empty() {
                            let _ = tx.send(Err((
                                model_id,
                                "La variante detectada no contiene geometría".to_string(),
                            )));
                            continue;
                        }
                        let prepared =
                            PreparedBake::new(&path_buf, category.as_deref(), &parts, None, None);
                        if let Err(error) =
                            bake_to_raiasset(&raiasset_path, &prepared.input_for_tier(tier_side))
                        {
                            let _ = tx.send(Err((model_id, error)));
                            continue;
                        }
                        super::registry::track_session_artifact(&raiasset_path);
                        // Fuente cambiada: fuera los tiers del bake anterior
                        // (salvo el activo recién horneado) antes de calcular.
                        if invalidate_tiers {
                            super::registry::remove_tier_assets_except(
                                &imported_models_dir(),
                                &model_id,
                                u32::from(tier_side),
                            );
                        }
                        // `Started` antes de publicar la variante: el motor no la
                        // marca `ready` mientras sus tiers superiores se hornean.
                        let upper_tiers = upper_tiers_to_bake(&model_id, u32::from(tier_side));
                        if !upper_tiers.is_empty() {
                            let _ = tier_tx.send(TierBakeMsg::Started {
                                model_id: model_id.clone(),
                                tiers: upper_tiers.clone(),
                            });
                        }
                        prepare_model_lods(&mut parts);
                        let _ = tx.send(Ok(ModelPreloadCpuResult {
                            path: model_id.clone(),
                            parts,
                            anim_asset: None,
                            warm_play_character: false,
                            play_character_parts: None,
                            play_only: false,
                        }));
                        upper.push((model_id, prepared, upper_tiers));
                    }
                    let _ = super::registry::mirror_source_file(&path_buf);
                    for (model_id, prepared, tiers) in upper {
                        bake_missing_upper_tiers(&prepared, &model_id, &tiers, &tier_tx);
                    }
                });
            });
        if let Err(error) = spawned {
            let message = format!("No se pudo iniciar la importación de variantes: {error}");
            for job in jobs {
                self.emit_model_asset_load_failed(&job.model_id, message.clone());
            }
        }
    }

    pub fn on_import_bake_finished(&mut self, model_id: &str, source_key: &str, name: &str) {
        // El bake del tier activo ya escribió su `.raiasset`: se cierra su item.
        // Los tiers superiores y la subida a GPU siguen contando por separado.
        self.finish_texture_work(&super::texture_work::WorkKey::active_bake(model_id));
        // El asset del tier activo ya está escrito; los tiers superiores siguen
        // horneándose en segundo plano. El modelo pasa a `baking_tiers` y solo
        // llega a `ready` cuando el último tier está en disco.
        let raiasset_path = self.retarget_model_tier_asset(model_id).unwrap_or_else(|| {
            raiasset_path_for_tier(model_id, self.graphics_texture_tier.max_dimension())
        });
        // `Started` se envía antes de publicar el tier activo y se recoge antes
        // de procesar las precargas: si este lote está en vuelo no puede quedar
        // `ready` aunque el hilo que escribe ya haya dejado los ficheros.
        // `pending_upper_tiers` queda solo como respaldo del primer `mark_baked`.
        let pending = super::tier_bake::pending_upper_tiers_after_publish(
            self.pending_upper_tiers(model_id),
            self.tier_bake_tracker.is_baking(model_id),
        );
        log::debug!(
            "[bake] {model_id}: tier activo publicado (tiers superiores pendientes={pending})"
        );
        self.imported_model_registry.mark_baked(
            model_id,
            raiasset_path.clone(),
            RAI_IMPORTER_VERSION,
            pending,
        );
        let asset_rel = relative_manifest_path_for(&raiasset_path, model_id);
        if let Some(store) = self.model_store.get_mut(source_key) {
            store.raiasset_path = Some(asset_rel.clone());
        }
        send_event(&EngineEvent::ModelAssetImported {
            model_id: model_id.to_string(),
            path: source_key.to_string(),
            name: name.to_string(),
            asset: asset_rel,
            category: self
                .imported_model_registry
                .get(model_id)
                .and_then(|entry| entry.category.clone()),
        });
        // Refresco autoritativo: el editor necesita el `scene_id` del modelo
        // recién importado para ofrecer «Globalizar modelo» sin esperar a otro
        // cambio en la biblioteca.
        self.send_models_list();
    }
}

/// Tiers superiores que faltan hornear para un modelo recién importado.
fn upper_tiers_to_bake(model_id: &str, active_tier: u32) -> Vec<u16> {
    missing_upper_tiers(&imported_models_dir(), model_id, active_tier)
        .into_iter()
        .filter_map(|side| u16::try_from(side).ok())
        .collect()
}

/// Hornea los tiers superiores que falten para un modelo recién importado.
///
/// Corre en el hilo de importación y **después** de publicar el tier activo: la UI
/// ya puede usar el modelo mientras esto trabaja. Todos los tiers se hornean en un
/// único recorrido paralelo sobre `(tier, textura)` —nada de un `rayon` por tier,
/// que sobre-suscribiría la máquina— y sin volver a parsear el modelo. El
/// `Started` lo envía el llamador antes de publicar el tier activo.
fn bake_missing_upper_tiers(
    prepared: &PreparedBake,
    model_id: &str,
    tiers: &[u16],
    tx: &TierBakeTx,
) {
    if tiers.is_empty() {
        return;
    }
    let outputs: Vec<(u16, PathBuf)> = tiers
        .iter()
        .map(|&tier| (tier, raiasset_path_for_tier(model_id, u32::from(tier))))
        .collect();
    log::info!(
        "[bake] {model_id}: {} tiers superiores en un solo recorrido ({tiers:?})",
        outputs.len()
    );
    let started = std::time::Instant::now();
    let results = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::bake::install_bake_pool(|| prepared.bake_tiers_to_disk(&outputs))
    }))
    .unwrap_or_else(|_| {
        outputs
            .iter()
            .map(|(tier, _)| {
                (
                    *tier,
                    Err("pánico durante el horneado del tier".to_string()),
                )
            })
            .collect()
    });
    for ((_, path), (_, outcome)) in outputs.iter().zip(&results) {
        if outcome.is_ok() {
            super::registry::track_session_artifact(path);
        }
    }
    let failures: Vec<(u16, String)> = results
        .into_iter()
        .filter_map(|(tier, outcome)| outcome.err().map(|error| (tier, error)))
        .collect();
    let _ = tx.send(TierBakeMsg::Finished(TierBakeReport {
        model_id: model_id.to_string(),
        tiers: tiers.to_vec(),
        failures,
        elapsed_ms: started.elapsed().as_millis(),
    }));
}

/// Texto del `payload` de un pánico para poder publicarlo como fallo de carga.
fn panic_payload_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "motivo desconocido".to_string()
    }
}

/// Loading thread read of a `.raiasset`, with its LODs completed.
fn load_with_lods(path: &std::path::Path) -> Result<super::load::LoadedRaiassetCpu, String> {
    let mut loaded = super::load::load_raiasset_cpu(path)?;
    prepare_model_lods(&mut loaded.editor_parts);
    Ok(loaded)
}

#[cfg(test)]
mod preload_announcement_tests {
    use super::*;

    #[test]
    fn preload_notice_is_sent_once_while_the_model_is_in_flight() {
        let mut announced = PreloadAnnouncements::default();
        assert!(announced.announce("model_a"));
        // Per-frame polls while the preload stays in flight: no repeat.
        assert!(!announced.announce("model_a"));
        assert!(!announced.announce("model_a"));
    }

    #[test]
    fn releasing_the_inflight_entry_allows_a_new_notice() {
        let mut announced = PreloadAnnouncements::default();
        assert!(announced.announce("model_a"));
        // Finished, failed or removed: the next attempt announces again.
        announced.release("model_a");
        assert!(announced.announce("model_a"));
        assert!(!announced.announce("model_a"));
    }

    #[test]
    fn models_are_tracked_independently() {
        let mut announced = PreloadAnnouncements::default();
        assert!(announced.announce("model_a"));
        assert!(announced.announce("model_b"));
        assert!(!announced.announce("model_a"));
        announced.release("model_a");
        assert!(!announced.announce("model_b"));
        assert!(announced.announce("model_a"));
    }

    #[test]
    fn clear_resets_every_notice() {
        let mut announced = PreloadAnnouncements::default();
        assert!(announced.announce("model_a"));
        assert!(announced.announce("model_b"));
        announced.clear();
        assert!(announced.announce("model_a"));
        assert!(announced.announce("model_b"));
    }
}
