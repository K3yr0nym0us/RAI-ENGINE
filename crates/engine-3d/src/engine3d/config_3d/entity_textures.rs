//! Tier global de texturas: selección de variantes GLB por tope de resolución,
//! LOD por distancia y reparto del tope a todos los arrays de texturas.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::engine3d::config_3d::model_asset::MaterialTextureCpu;
use crate::engine3d::config_3d::texture_graphics::{
    self, DEFAULT_TEXTURE_DETAIL_NEAR_M, TextureGraphicsTier,
};
use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::is_model_3d_asset_path;
use crate::engine3d::ipc::{EngineEvent, send_event};
use crate::engine3d::texture::MaterialTextureKind;

/// Ranura de textura de un material. El cambio de tier re-sube las cinco: un
/// modelo con albedo en 1K y normal map en 4K tiene capas en arrays distintos y
/// cada una se rellena (o reescala) por separado.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum MaterialSlot {
    Base,
    MetallicRoughness,
    Occlusion,
    Emissive,
    Normal,
}

impl MaterialSlot {
    /// Sufijo de la clave de caché (`{model}::mat{N}` + sufijo).
    fn key_suffix(self) -> &'static str {
        match self {
            Self::Base => "",
            Self::MetallicRoughness => "::mr",
            Self::Occlusion => "::ao",
            Self::Emissive => "::emissive",
            Self::Normal => "::normal",
        }
    }

    /// Array de la ranura cuando es hi-res: los normales van a BC5.
    fn kind(self) -> MaterialTextureKind {
        match self {
            Self::Normal => MaterialTextureKind::Normal,
            Self::Base | Self::MetallicRoughness | Self::Occlusion | Self::Emissive => {
                MaterialTextureKind::Color
            }
        }
    }

    fn from_suffix(suffix: &str) -> Option<Self> {
        match suffix {
            "" => Some(Self::Base),
            "mr" => Some(Self::MetallicRoughness),
            "ao" => Some(Self::Occlusion),
            "emissive" => Some(Self::Emissive),
            "normal" => Some(Self::Normal),
            _ => None,
        }
    }
}

/// Modelo pendiente en el job de tier: clave de caché, asset de su tier y las
/// ranuras (material, mapa) que hay que re-subir.
type TextureTierRepackEntry = (String, std::path::PathBuf, Vec<(u32, MaterialSlot)>);

/// Textura de una ranura dentro de la parte cargada del `.raiasset`.
fn material_slot_texture(
    part: &crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart,
    slot: MaterialSlot,
) -> Option<&std::sync::Arc<MaterialTextureCpu>> {
    match slot {
        MaterialSlot::Base => Some(&part.texture),
        MaterialSlot::MetallicRoughness => part.metallic_roughness_texture.as_ref(),
        MaterialSlot::Occlusion => part.occlusion_texture.as_ref(),
        MaterialSlot::Emissive => part.emissive_texture.as_ref(),
        MaterialSlot::Normal => part.normal_texture.as_ref(),
    }
}

/// Descompone una clave de caché `{model}::mat{N}[::ranura]`. `None` si la clave
/// no es de un material de `model`: los mapas (`::mr`, `::ao`, `::emissive`,
/// `::normal`) también cuentan como capas del tier.
fn parse_material_slot_key(key: &str, model: &str) -> Option<(u32, MaterialSlot)> {
    let rest = key.strip_prefix(model)?.strip_prefix("::mat")?;
    let (index, slot) = match rest.split_once("::") {
        Some((index, slot)) => (index, MaterialSlot::from_suffix(slot)?),
        None => (rest, MaterialSlot::Base),
    };
    Some((index.parse().ok()?, slot))
}

/// Un modelo con sus texturas ya leídas en segundo plano, listo para subir al
/// array GPU en el hilo del motor (cadena BC7 codificada o mips RGBA).
pub struct TextureTierRepackModel {
    /// Modelo al que pertenecen las texturas: su última capa cierra el modelo en
    /// el progreso del editor.
    pub model: String,
    pub textures: Vec<(
        String,
        std::sync::Arc<MaterialTextureCpu>,
        MaterialTextureKind,
    )>,
}

/// Job de re-subida de texturas al cambiar de tier. La lectura del `.raiasset`
/// ocurre en un hilo; el motor sube una **textura** por vuelta con presupuesto de
/// 8 ms para no congelar la UI.
pub struct TextureTierRepackJob {
    pub tier: TextureGraphicsTier,
    pub generation: u64,
    /// Modelos incluidos en este job (para no duplicar la re-subida lazy).
    pub models: HashSet<String>,
    pub total_models: usize,
    pub done_models: usize,
    pub rx: std::sync::mpsc::Receiver<TextureTierRepackModel>,
    /// Texturas que quedan del modelo en curso. El presupuesto se comprueba
    /// entre texturas: una cadena 4K puede costar decenas de ms y encadenar las
    /// cinco de un modelo en el mismo frame era un congelón.
    pub pending: VecDeque<(
        String,
        std::sync::Arc<MaterialTextureCpu>,
        MaterialTextureKind,
    )>,
    /// Modelo cuyas texturas están en `pending` (`None` si no hay ninguno).
    pub current_model: Option<String>,
    /// El worker terminó: puede quedar `pending` por subir.
    pub rx_closed: bool,
    /// Alguna textura no quedó en la resolución del tier: se avisa al enlazar y
    /// su capa queda en blanco (no se puede enseñar contenido a medias).
    pub upload_failed: bool,
}

/// El job solo puede cerrarse cuando el worker terminó y no queda ninguna
/// textura pendiente del modelo en curso. Si se cierra antes, un cambio de tier
/// a mitad quedaría aplicado a medias.
fn repack_job_completed(rx_closed: bool, pending: usize, has_current_model: bool) -> bool {
    rx_closed && pending == 0 && !has_current_model
}

#[derive(Debug, Clone)]
pub struct MaterialTexturesCatalog {
    pub material_index: u32,
    #[allow(dead_code)]
    pub material_name: String,
    pub default_image_index: Option<u32>,
    pub variants: Vec<(u32, u32, u32)>,
}

fn build_material_variants(
    indices: &HashSet<u32>,
    all_variants: &[(u32, u32, u32)],
) -> Vec<(u32, u32, u32)> {
    let mut by_size: HashMap<(u32, u32), (u32, u32, u32)> = HashMap::new();
    for &(idx, w, h) in all_variants {
        if indices.contains(&idx) {
            by_size.entry((w, h)).or_insert((idx, w, h));
        }
    }
    let mut out: Vec<_> = by_size.into_values().collect();
    out.sort_by_key(|(_, w, h)| w * h);
    out
}

pub fn catalog_gltf_embedded_textures(path: &Path) -> Result<Vec<MaterialTexturesCatalog>, String> {
    if !crate::engine3d::config_3d::is_gltf_model_path(path.to_string_lossy().as_ref()) {
        return Err("Solo modelos GLB/GLTF".to_string());
    }
    let gltf = gltf::Gltf::open(path).map_err(|e| format!("gltf error: {e}"))?;
    let doc = gltf.document;
    let buffers = gltf::import_buffers(&doc, path.parent(), gltf.blob)
        .map_err(|e| format!("buffers: {e}"))?;

    let mut all_variants: Vec<(u32, u32, u32)> = Vec::new();
    for image in doc.images() {
        let idx = image.index() as u32;
        if let Some((w, h)) =
            crate::engine3d::config_3d::gltf_texture_load::peek_gltf_image_dimensions(
                image,
                &buffers,
                path.parent(),
            )
        {
            all_variants.push((idx, w, h));
        }
    }
    all_variants.sort_by_key(|(_, w, h)| w * h);
    let mut all_by_image_index = all_variants.clone();
    all_by_image_index.sort_by_key(|(idx, _, _)| *idx);

    let mut image_labels: HashMap<u32, String> = HashMap::new();
    for image in doc.images() {
        image_labels.insert(
            image.index() as u32,
            crate::engine3d::config_3d::gltf_texture_load::gltf_image_search_label(image),
        );
    }

    let mut materials = Vec::new();
    for (mat_idx, mat) in doc.materials().enumerate() {
        let default_image_index = mat
            .pbr_metallic_roughness()
            .base_color_texture()
            .map(|info| info.texture().source().index() as u32);
        let name = mat
            .name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Material {}", mat_idx));
        let indices =
            crate::engine3d::config_3d::gltf_texture_load::discover_material_image_indices(
                &doc,
                mat_idx,
                &name,
                &image_labels,
                &all_variants,
                &all_by_image_index,
            );
        let variants = build_material_variants(&indices, &all_variants);
        materials.push(MaterialTexturesCatalog {
            material_index: mat_idx as u32,
            material_name: name,
            default_image_index,
            variants,
        });
    }

    if materials.is_empty() && !all_variants.is_empty() {
        materials.push(MaterialTexturesCatalog {
            material_index: 0,
            material_name: "Default".to_string(),
            default_image_index: all_variants.first().map(|(i, _, _)| *i),
            variants: all_variants,
        });
    }

    Ok(materials)
}

pub fn bootstrap_entity_model_textures(state: &mut State, entity_id: EntityId, _model_path: &str) {
    state.refresh_entity_textures_with_distance(entity_id);
}

impl State {
    pub fn entity_model_path_for_textures(&self, id: EntityId) -> Option<String> {
        let visual = self.entity_asset_path_for_bounds(id)?;
        if is_model_3d_asset_path(&visual) {
            Some(visual)
        } else {
            None
        }
    }

    fn catalog_for_path(&mut self, path: &str) -> Result<Vec<MaterialTexturesCatalog>, String> {
        if let Some(cached) = self.glb_texture_catalog_cache.get(path) {
            return Ok(cached.clone());
        }
        let catalog = catalog_gltf_embedded_textures(Path::new(path))?;
        self.glb_texture_catalog_cache
            .insert(path.to_string(), catalog.clone());
        Ok(catalog)
    }

    fn effective_texture_cap_for_entity(&self, entity_id: EntityId) -> u32 {
        let camera = self.camera_world_position();
        let distance = self
            .world
            .get::<Transform>(entity_id)
            .map(|t| (t.position - camera).length())
            .unwrap_or(0.0);
        let base = self.graphics_texture_tier.max_dimension();
        texture_graphics::distance_adjusted_cap(base, distance, self.texture_detail_near_m)
    }

    pub fn refresh_entity_textures_with_distance(&mut self, entity_id: EntityId) {
        let cap = self.effective_texture_cap_for_entity(entity_id);
        self.entity_texture_effective_cap.insert(entity_id, cap);
        self.apply_entity_textures_at_cap(entity_id, cap);
    }

    pub fn refresh_all_entity_textures(&mut self) {
        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        self.entity_texture_effective_cap.clear();
        for id in ids {
            self.refresh_entity_textures_with_distance(id);
        }
    }

    pub fn set_graphics_texture_tier(&mut self, tier: TextureGraphicsTier) {
        if self.graphics_texture_tier == tier {
            // El último pedido es el que ya está aplicado: se cancela el que
            // estuviera encolado.
            self.tier_bake_tracker.cancel_pending_tier();
            return;
        }
        if let Some(tier) = self.tier_bake_tracker.request_tier(tier) {
            self.apply_graphics_texture_tier(tier, true);
        } else {
            // Nunca se toca el tope de texturas ni se lanza el repack mientras
            // el pool comprime tiers: se aplica al terminar el último lote.
            log::info!("[texturas] cambio a {tier:?} encolado: hay tiers horneándose");
        }
    }

    /// Aplica el tier de verdad: tope, re-apuntado de assets, readback del
    /// script y repack. `announce` emite `GraphicsTextureTierChanged`, que solo
    /// corresponde a los cambios que llegan por comando (no al restore del mundo).
    fn apply_graphics_texture_tier(&mut self, tier: TextureGraphicsTier, announce: bool) {
        self.graphics_texture_tier = tier;
        self.apply_texture_source_cap();
        // Un asset por tier: se re-apunta cada modelo al archivo del tier nuevo
        // (o al más cercano) antes de re-subir texturas.
        self.retarget_imported_models_for_tier();
        self.script_engine
            .sync_graphics_texture_tier_readback(tier.wire());
        if announce {
            send_event(&EngineEvent::GraphicsTextureTierChanged {
                tier: tier.wire().to_string(),
            });
        }
        // Re-sube las texturas ya cargadas (modelos importados incluidos) antes
        // de recalcular los topes por distancia.
        self.start_texture_tier_repack();
        self.refresh_all_entity_textures();
        // El terreno del worldgen vive en capas fijas: se re-sube en el acto.
        self.repack_terrain_materials();
    }

    /// Lanza en segundo plano la re-subida de texturas de los modelos en uso.
    /// La lectura del `.raiasset` va a un hilo y el motor sube un modelo por
    /// frame; mientras tanto el editor bloquea el selector con un loader.
    pub fn start_texture_tier_repack(&mut self) {
        let tier = self.graphics_texture_tier;
        let used_models = self.used_model_ids();
        let generation = self
            .texture_tier_generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .wrapping_add(1);
        // El job anterior queda obsoleto y su worker se detiene solo.
        self.texture_tier_job = None;

        let mut models: Vec<TextureTierRepackEntry> = Vec::new();
        for model in used_models {
            // Todas las capas del modelo (albedo y mapas): una textura sin mips
            // o un mapa que se quedó en el lado del tier anterior también cuenta.
            let keys = self.cached_material_slot_keys(&model);
            if !keys
                .iter()
                .any(|(key, _, _)| self.key_needs_tier_repack(key))
            {
                continue;
            }
            let Some(entry) = self.imported_model_registry.get(&model) else {
                continue;
            };
            if !entry.state.is_usable() {
                continue;
            }
            let mut slots: Vec<(u32, MaterialSlot)> = Vec::new();
            for (_, material, slot) in &keys {
                let slot = (*material, *slot);
                if !slots.contains(&slot) {
                    slots.push(slot);
                }
            }
            models.push((model, entry.raiasset_path.clone(), slots));
        }

        let total_models = models.len();
        let job_models: HashSet<String> =
            models.iter().map(|(model, _, _)| model.clone()).collect();
        send_event(&EngineEvent::TextureTierApplyStarted {
            tier: tier.wire().to_string(),
            models: total_models as u32,
        });
        if models.is_empty() {
            // Nada que re-subir: si había una imagen nueva esperando (cambio de
            // lado de un array de bloques), ya se puede enlazar.
            self.activate_staged_block_arrays();
            send_event(&EngineEvent::TextureTierApplyFinished {
                tier: tier.wire().to_string(),
            });
            return;
        }

        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let generation_shared = std::sync::Arc::clone(&self.texture_tier_generation);
        let spawned = std::thread::Builder::new()
            .name("texture-tier-repack".to_string())
            .spawn(move || {
                for (model, raiasset_path, slots) in models {
                    if generation_shared.load(std::sync::atomic::Ordering::Relaxed) != generation {
                        break;
                    }
                    let Ok(loaded) =
                        crate::engine3d::assets::load::load_raiasset_cpu(&raiasset_path)
                    else {
                        continue;
                    };
                    let mut textures = Vec::new();
                    let mut seen: HashSet<(u32, MaterialSlot)> = HashSet::new();
                    for part in &loaded.editor_parts {
                        for (material, slot) in &slots {
                            if part.material_index != *material || !seen.insert((*material, *slot))
                            {
                                continue;
                            }
                            let Some(tex) = material_slot_texture(part, *slot) else {
                                continue;
                            };
                            if tex.chain_source().is_none() {
                                continue;
                            }
                            textures.push((
                                format!("{model}::mat{}{}", part.material_index, slot.key_suffix()),
                                std::sync::Arc::clone(tex),
                                slot.kind(),
                            ));
                        }
                    }
                    if tx.send(TextureTierRepackModel { model, textures }).is_err() {
                        break;
                    }
                }
            });
        if let Err(error) = spawned {
            log::error!("[texturas] no se pudo lanzar el job de tier: {error}");
            send_event(&EngineEvent::TextureTierApplyFinished {
                tier: tier.wire().to_string(),
            });
            return;
        }
        log::info!(
            "[texturas] aplicando tier {:?} a {total_models} modelos en segundo plano",
            tier
        );
        self.texture_tier_job = Some(TextureTierRepackJob {
            tier,
            generation,
            models: job_models,
            total_models,
            done_models: 0,
            rx,
            pending: VecDeque::new(),
            current_model: None,
            rx_closed: false,
            upload_failed: false,
        });
    }

    /// Sube por frame las texturas que el worker ya leyó del `.raiasset`.
    /// El presupuesto de 8 ms se comprueba **entre texturas**: una cadena 4K
    /// puede costar decenas de milisegundos y encadenar las cinco de un modelo en
    /// el mismo frame era el congelón que se notaba al cambiar de tier.
    pub fn poll_texture_tier_job(&mut self) {
        // Las imágenes sustituidas se liberan unos frames después de enlazar la
        // nueva: alguna cola en vuelo puede seguir leyéndolas.
        self.tick_texture_array_retirement();
        let Some(mut job) = self.texture_tier_job.take() else {
            return;
        };
        if job.generation
            != self
                .texture_tier_generation
                .load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let started = Instant::now();
        loop {
            if job.pending.is_empty() {
                match job.rx.try_recv() {
                    Ok(model) => {
                        job.current_model = Some(model.model);
                        job.pending.extend(model.textures);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        job.rx_closed = true;
                        break;
                    }
                }
                // Un modelo sin texturas no debe dejar el contador colgado.
                if job.pending.is_empty() {
                    Self::close_repacked_model(&mut job);
                    continue;
                }
            }
            let Some((key, tex, kind)) = job.pending.pop_front() else {
                break;
            };
            let texture_started = Instant::now();
            let before = self.texture_path_layers.get(&key).copied();
            let after = self.pack_cached_texture_chain_kind(&key, &tex, kind);
            let effective = self
                .texture_cache_effective_side
                .get(&key)
                .copied()
                .unwrap_or(0);
            let desired = tex
                .chain_source()
                .and_then(|source| source.side())
                .unwrap_or(crate::engine3d::texture::TextureArray::TEXTURE_SIZE)
                .min(self.texture_source_cap());
            if effective != desired {
                job.upload_failed = true;
            }
            log::debug!(
                "[texturas] {key}: capa {} -> {after} ({effective}px, objetivo {desired}px) en {:.1} ms",
                before.map_or_else(|| "nueva".to_string(), |layer| layer.to_string()),
                texture_started.elapsed().as_secs_f64() * 1000.0
            );
            if job.pending.is_empty() {
                Self::close_repacked_model(&mut job);
            }
            if started.elapsed() >= Duration::from_millis(8) {
                break;
            }
        }
        if repack_job_completed(
            job.rx_closed,
            job.pending.len(),
            job.current_model.is_some(),
        ) {
            if job.done_models < job.total_models || job.upload_failed {
                log::warn!(
                    "[texturas] tier {:?} incompleto ({} de {} modelos{}): las capas que no se \
                     re-subieron quedan en blanco al enlazar",
                    job.tier,
                    job.done_models,
                    job.total_models,
                    if job.upload_failed {
                        ", alguna capa no quedó en su resolución"
                    } else {
                        ""
                    }
                );
            }
            // El repack ya subió las capas del tier: se enlaza la imagen nueva.
            // Las que el job no cubre (texturas embebidas) se dejan en blanco.
            self.activate_staged_block_arrays();
            // Tras subir las capas, se re-apuntan las piezas skinned desde el caché.
            // No hace I/O: solo lee `texture_path_layers` ya actualizado por el job.
            self.relink_model_binding_texture_layers();
            send_event(&EngineEvent::TextureTierApplyFinished {
                tier: job.tier.wire().to_string(),
            });
            log::info!(
                "[texturas] tier {:?} aplicado ({} modelos)",
                job.tier,
                job.done_models
            );
            return;
        }
        self.texture_tier_job = Some(job);
    }

    /// Cierra el modelo en curso y emite el progreso que pinta el loader del
    /// editor. Un modelo solo se da por terminado cuando su última textura subió.
    fn close_repacked_model(job: &mut TextureTierRepackJob) {
        if job.current_model.take().is_none() {
            return;
        }
        job.done_models += 1;
        send_event(&EngineEvent::TextureTierApplyProgress {
            tier: job.tier.wire().to_string(),
            done: job.done_models as u32,
            total: job.total_models as u32,
        });
    }

    /// Re-apunta `part_tex_layers` de cada binding a la capa cacheada de su modelo.
    /// Es la red de seguridad del cambio de tier: aunque el recambio por valor de
    /// `swap_texture_layer` no encuentre la capa vieja, las piezas quedan con la nueva.
    pub fn relink_model_binding_texture_layers(&mut self) {
        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        for id in ids {
            let Some((asset_path, parts_len)) = self
                .model_animation_bindings
                .get(&id)
                .map(|b| (b.asset_path.clone(), b.part_gpu_indices.len()))
            else {
                continue;
            };
            let cache_key = self.model_cache_key(&asset_path);
            let Some(asset) = self.get_model_asset(&asset_path) else {
                continue;
            };
            if asset.parts.len() != parts_len {
                continue;
            }
            #[allow(clippy::type_complexity)]
            let mut updates: Vec<(
                usize,
                crate::engine3d::texture::TextureLayer,
                Option<crate::engine3d::texture::TextureLayer>,
                Option<crate::engine3d::texture::TextureLayer>,
                Option<crate::engine3d::texture::TextureLayer>,
                Option<crate::engine3d::texture::TextureLayer>,
            )> = Vec::new();
            for (pi, part) in asset.parts.iter().enumerate() {
                let key = format!("{cache_key}::mat{}", part.material_index);
                if let Some(&layer) = self.texture_path_layers.get(&key) {
                    updates.push((
                        pi,
                        layer,
                        self.texture_path_layers.get(&format!("{key}::mr")).copied(),
                        self.texture_path_layers.get(&format!("{key}::ao")).copied(),
                        self.texture_path_layers
                            .get(&format!("{key}::emissive"))
                            .copied(),
                        self.texture_path_layers
                            .get(&format!("{key}::normal"))
                            .copied(),
                    ));
                }
            }
            if updates.is_empty() {
                continue;
            }
            let fallback = self.fallback_layer;
            if let Some(binding) = self.model_animation_bindings.get_mut(&id) {
                if binding.part_mr_tex_layers.len() != binding.part_tex_layers.len() {
                    binding.part_mr_tex_layers = vec![u32::MAX; binding.part_tex_layers.len()];
                    binding.part_ao_tex_layers = vec![u32::MAX; binding.part_tex_layers.len()];
                    binding.part_emissive_tex_layers =
                        vec![u32::MAX; binding.part_tex_layers.len()];
                }
                let before = binding.part_tex_layers.clone();
                for (pi, layer, mr, ao, em, normal) in updates {
                    if let Some(slot) = binding.part_tex_layers.get_mut(pi) {
                        *slot = layer;
                    }
                    if let Some(v) = mr
                        && let Some(slot) = binding.part_mr_tex_layers.get_mut(pi)
                    {
                        *slot = v;
                    }
                    if let Some(v) = ao
                        && let Some(slot) = binding.part_ao_tex_layers.get_mut(pi)
                    {
                        *slot = v;
                    }
                    if let Some(v) = em
                        && let Some(slot) = binding.part_emissive_tex_layers.get_mut(pi)
                    {
                        *slot = v;
                    }
                    if let Some(v) = normal
                        && let Some(slot) = binding.part_normal_tex_layers.get_mut(pi)
                    {
                        *slot = v;
                    }
                }
                binding.tex_layer = binding.part_tex_layers.first().copied().unwrap_or(fallback);
                if binding.part_tex_layers != before {
                    log::debug!(
                        "[texturas] binding {id}: capas {before:?} -> {:?}",
                        binding.part_tex_layers
                    );
                }
            }
        }
    }

    /// Modelos con alguna capa de material en uso (albedo o mapas).
    fn used_model_ids(&self) -> HashSet<String> {
        let mut used_layers: HashSet<u32> = HashSet::new();
        for (_, mesh) in self.world.query::<crate::engine3d::ecs::MeshComponent>() {
            if let Some(&layer) = self.tex_layers.get(mesh.tex_idx) {
                used_layers.insert(layer);
            }
        }
        for (_, parts) in self.world.query::<crate::engine3d::ecs::StaticModelParts>() {
            for part in &parts.parts {
                if let Some(&layer) = self.tex_layers.get(part.tex_idx) {
                    used_layers.insert(layer);
                }
            }
        }
        for binding in self.model_animation_bindings.values() {
            used_layers.extend(binding.part_tex_layers.iter().copied());
            for layers in [
                &binding.part_mr_tex_layers,
                &binding.part_ao_tex_layers,
                &binding.part_emissive_tex_layers,
                &binding.part_normal_tex_layers,
            ] {
                used_layers.extend(layers.iter().copied().filter(|&layer| layer != u32::MAX));
            }
        }

        let layer_to_key: HashMap<u32, String> = self
            .texture_path_layers
            .iter()
            .filter(|(key, _)| key.contains("::mat"))
            .map(|(key, &layer)| (layer, key.clone()))
            .collect();
        let mut models: HashSet<String> = HashSet::new();
        for layer in used_layers {
            let Some(key) = layer_to_key.get(&layer) else {
                continue;
            };
            // `{modelo}::mat{N}` o `{modelo}::mat{N}::mr`: el modelo es lo que
            // queda a la izquierda del primer `::mat`.
            if let Some((model, _)) = key.rsplit_once("::mat") {
                models.insert(model.to_string());
            }
        }
        models
    }

    /// `true` si la capa cacheada bajo `key` hay que re-subirla para el tier vivo.
    fn key_needs_tier_repack(&self, key: &str) -> bool {
        crate::engine3d::texture::needs_tier_repack(
            self.texture_cache_source_side.get(key).copied(),
            self.texture_cache_effective_side.get(key).copied(),
            self.texture_source_cap(),
        )
    }

    /// Claves de caché ya subidas de todas las ranuras de material de `model`:
    /// albedo y mapas (`::mr`, `::ao`, `::emissive`, `::normal`).
    fn cached_material_slot_keys(&self, model: &str) -> Vec<(String, u32, MaterialSlot)> {
        self.texture_path_layers
            .keys()
            .filter_map(|key| {
                let (material, slot) = parse_material_slot_key(key, model)?;
                Some((key.clone(), material, slot))
            })
            .collect()
    }

    /// Re-sube las texturas de un modelo cacheado si el tier actual pide otra
    /// resolución (al cambiar de escena o reutilizar cachés de otro nivel). Incluye
    /// los mapas: una capa de array de bloques reescalada se queda en blanco.
    pub fn refresh_cached_model_textures(&mut self, model_id: &str) {
        let entries = self.cached_material_slot_keys(model_id);
        self.repack_model_textures_if_stale(model_id, &entries);
    }

    fn repack_model_textures_if_stale(
        &mut self,
        model: &str,
        entries: &[(String, u32, MaterialSlot)],
    ) {
        // Si el job asíncrono ya incluye el modelo, no duplicar la carga.
        if entries.is_empty()
            || self
                .texture_tier_job
                .as_ref()
                .is_some_and(|job| job.models.contains(model))
        {
            return;
        }
        if !entries
            .iter()
            .any(|(key, _, _)| self.key_needs_tier_repack(key))
        {
            return;
        }
        log::debug!(
            "[texturas] re-aplicando tier {:?} a {model} ({} capas)",
            self.graphics_texture_tier,
            entries.len()
        );
        let Some(entry) = self.imported_model_registry.get(model).cloned() else {
            return;
        };
        if !entry.state.is_usable() {
            return;
        }
        let Ok(loaded) = crate::engine3d::assets::load::load_raiasset_cpu(&entry.raiasset_path)
        else {
            log::warn!("[textura] no se pudo recargar {model} para el cambio de tier");
            return;
        };
        for (key, material_index, slot) in entries {
            let Some(part) = loaded
                .editor_parts
                .iter()
                .find(|part| part.material_index == *material_index)
            else {
                continue;
            };
            let Some(tex) = material_slot_texture(part, *slot) else {
                continue;
            };
            if tex.chain_source().is_none() {
                continue;
            }
            self.pack_cached_texture_chain_kind(key, tex, slot.kind());
        }
    }

    pub fn set_texture_detail_near_m(&mut self, distance_m: f32) {
        let clamped = distance_m.clamp(1.0, 500.0);
        if (self.texture_detail_near_m - clamped).abs() < f32::EPSILON {
            return;
        }
        self.texture_detail_near_m = clamped;
        send_event(&EngineEvent::TextureDetailDistanceChanged {
            distance_m: clamped,
        });
        self.refresh_all_entity_textures();
    }

    pub fn update_texture_distance_lod(&mut self) {
        const MIN_INTERVAL: Duration = Duration::from_millis(250);
        if self.texture_lod_last_update.elapsed() < MIN_INTERVAL {
            return;
        }
        self.texture_lod_last_update = Instant::now();

        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        for id in ids {
            if self.entity_model_path_for_textures(id).is_none() {
                continue;
            }
            let cap = self.effective_texture_cap_for_entity(id);
            if self.entity_texture_effective_cap.get(&id) == Some(&cap) {
                continue;
            }
            self.entity_texture_effective_cap.insert(id, cap);
            self.apply_entity_textures_at_cap(id, cap);
        }
    }

    pub fn apply_entity_textures_at_cap(&mut self, entity_id: EntityId, cap_px: u32) {
        let (asset_path, parts_len) = match self.model_animation_bindings.get(&entity_id) {
            Some(b) => (b.asset_path.clone(), b.part_gpu_indices.len()),
            None => return,
        };
        let cache_key_base = self.model_cache_key(&asset_path);
        let imported_ready = self
            .imported_model_registry
            .get(&cache_key_base)
            .is_some_and(|e| e.state.is_usable());
        let library_path = self.model_library_path_for(&asset_path);
        let catalog_path = self.model_path_key(&library_path);
        let is_gltf_source = crate::engine3d::config_3d::is_gltf_model_path(&catalog_path)
            && Path::new(&library_path).is_file();

        let asset = match self.get_model_asset(&asset_path) {
            Some(a) => a,
            None => return,
        };
        if asset.parts.len() != parts_len {
            return;
        }

        let catalog = if is_gltf_source && !imported_ready {
            self.catalog_for_path(&catalog_path).ok()
        } else {
            None
        };

        // Un solo `load_raiasset_cpu` para todos los materiales del modelo.
        let imported_layers = if imported_ready {
            let indices: Vec<u32> = asset.parts.iter().map(|p| p.material_index).collect();
            self.ensure_imported_material_texture_layers(&cache_key_base, &indices)
        } else {
            None
        };

        let mut layer_updates: Vec<(
            usize,
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
        )> = Vec::with_capacity(asset.parts.len());
        for (pi, part) in asset.parts.iter().enumerate() {
            let layer = if imported_ready {
                imported_layers
                    .as_ref()
                    .and_then(|layers| layers.get(&part.material_index).copied())
            } else if is_gltf_source {
                catalog
                    .as_ref()
                    .and_then(|catalog| {
                        self.resolve_gltf_material_texture_layer_for_cap(
                            &catalog_path,
                            part.material_index,
                            catalog,
                            cap_px,
                        )
                    })
                    .or_else(|| pack_skinned_part_embedded_texture(self, &catalog_path, pi, part))
            } else {
                pack_skinned_part_embedded_texture(self, &catalog_path, pi, part)
            };
            if let Some(layer) = layer {
                let (mr, ao, em, normal) = if imported_ready {
                    let base = format!("{cache_key_base}::mat{}", part.material_index);
                    (
                        self.texture_path_layers
                            .get(&format!("{base}::mr"))
                            .copied()
                            .unwrap_or(u32::MAX),
                        self.texture_path_layers
                            .get(&format!("{base}::ao"))
                            .copied()
                            .unwrap_or(u32::MAX),
                        self.texture_path_layers
                            .get(&format!("{base}::emissive"))
                            .copied()
                            .unwrap_or(u32::MAX),
                        self.texture_path_layers
                            .get(&format!("{base}::normal"))
                            .copied()
                            .unwrap_or(u32::MAX),
                    )
                } else {
                    (u32::MAX, u32::MAX, u32::MAX, u32::MAX)
                };
                layer_updates.push((pi, layer, mr, ao, em, normal));
            }
        }

        if let Some(binding) = self.model_animation_bindings.get_mut(&entity_id) {
            if binding.part_tex_layers.len() < asset.parts.len() {
                binding
                    .part_tex_layers
                    .resize(asset.parts.len(), self.fallback_layer);
                binding
                    .part_mr_tex_layers
                    .resize(asset.parts.len(), u32::MAX);
                binding
                    .part_ao_tex_layers
                    .resize(asset.parts.len(), u32::MAX);
                binding
                    .part_emissive_tex_layers
                    .resize(asset.parts.len(), u32::MAX);
                binding
                    .part_normal_tex_layers
                    .resize(asset.parts.len(), u32::MAX);
            }
            for (pi, layer, mr, ao, em, normal) in layer_updates {
                binding.part_tex_layers[pi] = layer;
                if let Some(s) = binding.part_mr_tex_layers.get_mut(pi) {
                    *s = mr;
                }
                if let Some(s) = binding.part_ao_tex_layers.get_mut(pi) {
                    *s = ao;
                }
                if let Some(s) = binding.part_emissive_tex_layers.get_mut(pi) {
                    *s = em;
                }
                if let Some(s) = binding.part_normal_tex_layers.get_mut(pi) {
                    *s = normal;
                }
            }
            binding.tex_layer = binding
                .part_tex_layers
                .first()
                .copied()
                .unwrap_or(self.fallback_layer);
        }
        if let Some(layer) = self
            .model_animation_bindings
            .get(&entity_id)
            .and_then(|b| b.part_tex_layers.first())
            .copied()
        {
            let tex_idx = self.ensure_tex_idx_for_layer(layer);
            if let Some(mc) = self
                .world
                .get_mut::<crate::engine3d::ecs::MeshComponent>(entity_id)
            {
                mc.tex_idx = tex_idx;
            }
        }
    }

    fn ensure_tex_idx_for_layer(&mut self, layer: crate::engine3d::texture::TextureLayer) -> usize {
        if let Some(idx) = self.tex_layers.iter().position(|&l| l == layer) {
            return idx;
        }
        let idx = self.tex_layers.len();
        self.tex_layers.push(layer);
        if layer & crate::engine3d::texture::HI_RES_LAYER_TAG != 0 {
            self.hi_res_tex_indices.insert(idx);
        }
        idx
    }

    fn resolve_gltf_material_texture_layer_for_cap(
        &mut self,
        path: &str,
        material_index: u32,
        catalog: &[MaterialTexturesCatalog],
        cap_px: u32,
    ) -> Option<crate::engine3d::texture::TextureLayer> {
        let mat_catalog = catalog
            .iter()
            .find(|m| m.material_index == material_index)?;
        let image_index = texture_graphics::pick_image_index_for_cap(&mat_catalog.variants, cap_px)
            .or(mat_catalog.default_image_index)?;

        let cache_key = format!("{path}#m{material_index}#img{image_index}");
        if !self.texture_path_layers.contains_key(&cache_key) {
            let path_buf = Path::new(path);
            let gltf = gltf::Gltf::open(path_buf).ok()?;
            let doc = gltf.document;
            let buffers = gltf::import_buffers(&doc, path_buf.parent(), gltf.blob).ok()?;
            let img = crate::engine3d::config_3d::gltf_texture_load::decode_gltf_image_at_index(
                &doc,
                &buffers,
                path_buf.parent(),
                image_index as usize,
            )
            .map_err(|e| {
                send_event(&EngineEvent::Error { message: e });
            })
            .ok()?;
            let (rgba, w, h) =
                crate::engine3d::config_3d::model_asset::gltf_image_data_to_rgba(&img);
            let _ = self.pack_texture_layer(Some(&cache_key), &rgba, w, h);
        }
        self.texture_path_layers.get(&cache_key).copied()
    }
}

fn pack_skinned_part_embedded_texture(
    state: &mut State,
    catalog_path: &str,
    part_index: usize,
    part: &crate::engine3d::config_3d::model_asset::SkinnedMeshPart,
) -> Option<crate::engine3d::texture::TextureLayer> {
    if part.mesh.width <= 1 && part.mesh.height <= 1 {
        return None;
    }
    let cache_key = format!("{catalog_path}#part{part_index}");
    Some(state.pack_texture_layer(
        Some(&cache_key),
        &part.mesh.rgba,
        part.mesh.width,
        part.mesh.height,
    ))
}

pub fn apply_graphics_settings_from_world_wire(
    state: &mut State,
    tier: Option<&str>,
    detail_distance_m: Option<f32>,
) {
    if let Some(t) = tier.and_then(TextureGraphicsTier::from_wire) {
        if state.tier_bake_tracker.is_in_flight() {
            // Restore del mundo con el horneado en marcha: se encola igual que
            // un cambio manual y se aplica cuando el último lote termine.
            state.tier_bake_tracker.request_tier(t);
            log::info!("[texturas] tier {t:?} del mundo encolado: hay tiers horneándose");
        } else {
            state.apply_graphics_texture_tier(t, false);
        }
    }
    if let Some(d) = detail_distance_m {
        state.texture_detail_near_m = d.clamp(1.0, 500.0);
    }
}

pub fn default_texture_detail_near_m() -> f32 {
    DEFAULT_TEXTURE_DETAIL_NEAR_M
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_slot_keys_map_to_their_layer_semantics() {
        let model = "model_demo";
        assert_eq!(
            parse_material_slot_key("model_demo::mat3", model),
            Some((3, MaterialSlot::Base))
        );
        assert_eq!(
            parse_material_slot_key("model_demo::mat0::mr", model),
            Some((0, MaterialSlot::MetallicRoughness))
        );
        assert_eq!(
            parse_material_slot_key("model_demo::mat0::ao", model),
            Some((0, MaterialSlot::Occlusion))
        );
        assert_eq!(
            parse_material_slot_key("model_demo::mat1::emissive", model),
            Some((1, MaterialSlot::Emissive))
        );
        assert_eq!(
            parse_material_slot_key("model_demo::mat1::normal", model),
            Some((1, MaterialSlot::Normal))
        );
        // Una clave del modelo que no es de material (textura embebida del glTF).
        assert_eq!(parse_material_slot_key("model_demo#part2", model), None);
        // Ranura desconocida.
        assert_eq!(
            parse_material_slot_key("model_demo::mat0::desconocida", model),
            None
        );
        // Otro modelo con el mismo prefijo.
        assert_eq!(parse_material_slot_key("model_demo2::mat0", model), None);
    }

    #[test]
    fn only_normal_maps_use_the_bc5_semantics() {
        assert_eq!(MaterialSlot::Normal.kind(), MaterialTextureKind::Normal);
        for slot in [
            MaterialSlot::Base,
            MaterialSlot::MetallicRoughness,
            MaterialSlot::Occlusion,
            MaterialSlot::Emissive,
        ] {
            assert_eq!(slot.kind(), MaterialTextureKind::Color);
        }
        assert_eq!(MaterialSlot::Base.key_suffix(), "");
        assert_eq!(MaterialSlot::MetallicRoughness.key_suffix(), "::mr");
        assert_eq!(MaterialSlot::Occlusion.key_suffix(), "::ao");
        assert_eq!(MaterialSlot::Emissive.key_suffix(), "::emissive");
        assert_eq!(MaterialSlot::Normal.key_suffix(), "::normal");
    }

    #[test]
    fn repack_job_only_closes_when_no_texture_is_pending() {
        // El worker terminó pero queda una textura del modelo en curso: el job
        // sigue vivo (no se queda colgado ni se da por aplicado a medias).
        assert!(!repack_job_completed(true, 2, true));
        assert!(!repack_job_completed(true, 0, true));
        assert!(!repack_job_completed(false, 0, false));
        // Terminado: worker cerrado, sin texturas y sin modelo en curso.
        assert!(repack_job_completed(true, 0, false));
    }
}
