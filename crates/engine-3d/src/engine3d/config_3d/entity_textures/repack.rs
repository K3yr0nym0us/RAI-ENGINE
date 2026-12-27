use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use crate::engine3d::assets::texture_work::{WorkKey, WorkKind};
use crate::engine3d::config_3d::static_model_cache::{
    play_character_base_key, play_character_cache_key,
};
use crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier;
use crate::engine3d::ecs::EntityId;
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event};

use super::job::{
    DeferredEntityRefresh, DeferredRelink, RelinkStep, TerrainTierQueue, TextureTierRepackJob,
    TextureTierRepackModel, TierApplyTiming, repack_job_completed, tier_job_can_finish,
};
use super::slots::{
    MATERIAL_SLOT_ORDER, MaterialSlot, cached_part_slot_indices, material_slot_texture,
    parse_material_slot_key, play_character_model_ids, relinked_cached_part_layers,
    set_cached_part_slot_index, set_static_part_slot_index,
};

/// Modelo pendiente en el job de tier: clave de caché, asset de su tier y las
/// ranuras (material, mapa) que hay que re-subir.
type TextureTierRepackEntry = (String, std::path::PathBuf, Vec<(u32, MaterialSlot)>);

impl State {
    pub fn set_graphics_texture_tier(&mut self, tier: TextureGraphicsTier) {
        if self.graphics_texture_tier == tier {
            // El último pedido es el que ya está aplicado: se cancela el que
            // estuviera encolado.
            self.tier_bake_tracker.cancel_pending_tier();
            self.sync_texture_work_flag();
            return;
        }
        let busy = self.texture_work_busy();
        if let Some(tier) = self.tier_bake_tracker.request_tier(tier, busy) {
            self.apply_graphics_texture_tier(tier, true);
        }
        // Si no se aplicó: nunca se toca el tope de texturas ni se lanza el
        // repack mientras haya trabajo de texturas en vuelo; se aplica al
        // terminar el último.
        self.sync_texture_work_flag();
    }

    /// Aplica el tier de verdad: tope, re-apuntado de assets, readback del
    /// script y repack. `announce` emite `GraphicsTextureTierChanged`, que solo
    /// corresponde a los cambios que llegan por comando (no al restore del mundo).
    ///
    /// El refresh por distancia y el terreno **no** se ejecutan aquí: solo se
    /// programan y los aplica el job cuando el repack cierra. Así el frame del
    /// cambio solo paga el reescalado de los arrays y el lanzamiento del repack.
    pub(super) fn apply_graphics_texture_tier(
        &mut self,
        tier: TextureGraphicsTier,
        announce: bool,
    ) {
        self.graphics_texture_tier = tier;

        self.apply_texture_source_cap();
        self.reload_figure_textures();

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
        // Las entidades quedan programadas (tope ya calculado) para que el job
        // las aplique al cerrar el repack, nunca en este frame.
        let refresh_pending = self.defer_entity_texture_refresh();
        self.start_texture_tier_repack(refresh_pending);
    }

    /// Calcula el tope por distancia de cada entidad con binding y lo deja en la
    /// cola del refresh diferido. No aplica ninguna textura: solo mapa y queue,
    /// igual que hacía `refresh_all_entity_textures` antes de recorrer bindings.
    fn defer_entity_texture_refresh(&mut self) -> VecDeque<(EntityId, u32)> {
        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        self.entity_texture_effective_cap.clear();
        let mut entries = VecDeque::with_capacity(ids.len());
        for id in ids {
            let cap = self.effective_texture_cap_for_entity(id);
            // Se fija ya el tope para que el LOD por distancia no aplique la
            // textura por su cuenta en un frame intermedio (sería el trabajo
            // síncrono que se acaba de diferir).
            self.entity_texture_effective_cap.insert(id, cap);
            entries.push_back((id, cap));
        }
        entries
    }

    /// Lanza en segundo plano la re-subida de texturas de los modelos en uso.
    /// La lectura del `.raiasset` va a un hilo y el motor sube un modelo por
    /// frame; mientras tanto el editor bloquea el selector con un loader.
    pub fn start_texture_tier_repack(&mut self, refresh_pending: VecDeque<(EntityId, u32)>) {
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
        // El job se saca de `self` mientras se procesa: el refresh diferido
        // consulta esta copia para no releer el `.raiasset` en el hilo del motor.
        self.texture_tier_models = job_models.clone();
        // Un item por modelo afectado: el selector sigue bloqueado hasta que el
        // job cierre (o lo sustituya otro cambio de tier, que drena estos).
        let tier_side = u16::try_from(tier.max_dimension()).unwrap_or(0);
        self.texture_work_queue.drain_kind(WorkKind::TierApply);
        self.texture_work_queue.drain_kind(WorkKind::Repack);
        let keys = models
            .iter()
            .map(|(model, _, _)| WorkKey::tier_apply(model, tier_side));
        self.begin_texture_work_batch(keys);
        send_event(&EngineEvent::TextureTierApplyStarted {
            tier: tier.wire().to_string(),
            models: total_models as u32,
        });

        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        if models.is_empty() {
            // Nada que re-subir: el job se crea igual (worker desconectado) para
            // que el refresh diferido y el terreno se apliquen al cerrar. Sin
            // esto un cambio de tier sin repack dejaría las entidades sin tope.
            drop(tx);
        } else {
            let generation_shared = std::sync::Arc::clone(&self.texture_tier_generation);
            let spawned = std::thread::Builder::new()
                .name("texture-tier-repack".to_string())
                .spawn(move || {
                    for (model, raiasset_path, slots) in models {
                        if generation_shared.load(std::sync::atomic::Ordering::Relaxed)
                            != generation
                        {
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
                                if part.material_index != *material
                                    || !seen.insert((*material, *slot))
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
                                    format!(
                                        "{model}::mat{}{}",
                                        part.material_index,
                                        slot.key_suffix()
                                    ),
                                    std::sync::Arc::clone(tex),
                                    slot.kind(),
                                    if *slot == MaterialSlot::Base {
                                        crate::engine3d::texture::MaterialTextureRole::Albedo
                                    } else {
                                        crate::engine3d::texture::MaterialTextureRole::Map
                                    },
                                ));
                            }
                        }
                        if tx.send(TextureTierRepackModel { model, textures }).is_err() {
                            break;
                        }
                    }
                });
            if let Err(error) = spawned {
                // El hilo no llegó a correr: el `Sender` se descarta con el
                // cierre fallido y el job ve la desconexión. El refresh y el
                // terreno se aplican igual en la fase diferida.
                log::error!("[texturas] no se pudo lanzar el job de tier: {error}");
            }
        }
        let mut deferred_refresh = DeferredEntityRefresh::default();
        deferred_refresh.arm(refresh_pending);
        self.texture_tier_job = Some(TextureTierRepackJob {
            tier,
            generation,
            models: job_models,
            total_models,
            done_models: 0,
            rx,
            pending: VecDeque::new(),
            current_model: None,
            layer_remap: HashMap::new(),
            rx_closed: false,
            upload_failed: false,
            repack_done: false,
            deferred_refresh,
            terrain_rx: None,
            terrain_queue: TerrainTierQueue::default(),
            relink_queue: DeferredRelink::default(),
            timing: TierApplyTiming::new(),
        });
        // El job ya está en vuelo: si la cola no tenía items (sin modelos que
        // re-subir) el flag debe reflejarlo igualmente.
        self.sync_texture_work_flag();
    }

    /// Sube por frame las texturas que el worker ya leyó del `.raiasset`.
    /// El presupuesto de 8 ms se comprueba **entre texturas**: una cadena 4K
    /// puede costar decenas de milisegundos y encadenar las cinco de un modelo en
    /// el mismo frame era el congelón que se notaba al cambiar de tier.
    ///
    /// Al cerrar el repack el mismo job enlaza la imagen nueva y aplica, en
    /// orden y con el mismo presupuesto, el refresh por distancia, el terreno
    /// (preparado en un hilo y subido capa a capa) y el re-enlace de bindings
    /// y jugador (uno por paso). El re-enlace va el último, como siempre:
    /// después de que el refresh cubrió lo suyo, para que ninguna pieza quede
    /// apuntando a una capa vieja o en blanco. El frame del cambio de tier no
    /// hace este trabajo.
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
        if !job.repack_done {
            loop {
                if job.pending.is_empty() {
                    match job.rx.try_recv() {
                        Ok(model) => {
                            let tier_side = u16::try_from(job.tier.max_dimension()).unwrap_or(0);
                            self.begin_texture_work(WorkKey::repack(&model.model, tier_side));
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
                        if let Some(model) = Self::close_repacked_model(&mut job) {
                            let tier_side = u16::try_from(job.tier.max_dimension()).unwrap_or(0);
                            self.finish_texture_work(&WorkKey::repack(&model, tier_side));
                        }
                        continue;
                    }
                }
                let Some((key, tex, kind, role)) = job.pending.pop_front() else {
                    break;
                };
                let texture_started = Instant::now();
                let before = self.texture_path_layers.get(&key).copied();
                let after = self.pack_cached_texture_chain_for_tier_switch(&key, &tex, kind, role);
                if let Some(before) = before
                    && before != after
                {
                    // Se guarda para re-apuntar las piezas del jugador al cerrar
                    // el job (sus cinco ranuras, no solo el albedo).
                    job.layer_remap.insert(before, after);
                }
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
                if job.pending.is_empty()
                    && let Some(model) = Self::close_repacked_model(&mut job)
                {
                    let tier_side = u16::try_from(job.tier.max_dimension()).unwrap_or(0);
                    self.finish_texture_work(&WorkKey::repack(&model, tier_side));
                }
                if started.elapsed() >= Duration::from_millis(8) {
                    break;
                }
            }
            if !repack_job_completed(
                job.rx_closed,
                job.pending.len(),
                job.current_model.is_some(),
            ) {
                self.texture_tier_job = Some(job);
                return;
            }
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
            // El repack ya subió las capas del tier: se enlaza la imagen nueva
            // antes del refresh, para que las entidades apunten a capas que ya
            // están en la imagen enlazada. Las que el job no cubre (texturas
            // embebidas) se dejan en blanco.
            self.activate_staged_block_arrays();
            job.repack_done = true;
        }

        // Refresh diferido por distancia: una entidad por paso, con el mismo
        // presupuesto de 8 ms que las texturas del repack.
        while started.elapsed() < Duration::from_millis(8) {
            let Some((id, cap)) = job.deferred_refresh.take() else {
                break;
            };
            let asset_path = self
                .model_animation_bindings
                .get(&id)
                .map(|binding| binding.asset_path.clone());
            let uncovered = asset_path
                .is_some_and(|path| !job.models.contains(&self.texture_model_id_for_asset(&path)));
            let phase = Instant::now();
            self.apply_entity_textures_at_cap(id, cap);
            job.timing.refresh += phase.elapsed();
            job.deferred_refresh.record_applied(uncovered);
        }
        if !job.deferred_refresh.is_done() {
            self.texture_tier_job = Some(job);
            return;
        }
        // Terreno del worldgen: las fotos viven en capas fijas del array
        // estándar (que ya se sustituyó en el acto). Decodificarlas aquí
        // costaba las 7 fotos 4K en un solo frame; ahora un hilo las prepara
        // capa a capa y este bucle sube **una** capa por paso con el mismo
        // presupuesto de 8 ms. Sin base o sin fotos la fase se salta.
        if !job.terrain_queue.is_done() {
            if !job.terrain_queue.is_armed() {
                match self.launch_terrain_tier_prep() {
                    Some(rx) => {
                        job.terrain_rx = Some(rx);
                        job.terrain_queue.arm(
                            crate::engine3d::config_3d::worldgen::TERRAIN_MATERIAL_FILES.len(),
                        );
                    }
                    None => job.terrain_queue.skip(),
                }
            }
            while !job.terrain_queue.is_done() && started.elapsed() < Duration::from_millis(8) {
                let received = match job.terrain_rx.as_ref() {
                    Some(rx) => rx.try_recv(),
                    None => Err(std::sync::mpsc::TryRecvError::Disconnected),
                };
                match received {
                    Ok(prepared) => {
                        self.upload_prepared_terrain_tier_layer(prepared);
                        job.terrain_queue.record_received();
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        log::warn!(
                            "[texturas] el hilo de preparación de terreno terminó sin entregar todas las capas"
                        );
                        job.terrain_queue.finish_disconnected();
                    }
                }
            }
            if !job.terrain_queue.is_done() {
                self.texture_tier_job = Some(job);
                return;
            }
            job.terrain_rx = None;
        }
        // Re-enlace: tras subir las capas se re-apuntan las piezas skinned y
        // las del jugador desde el caché, una por paso con el mismo
        // presupuesto. No hace I/O: solo lee `texture_path_layers` y el
        // recambio de capas que dejó este job. Es el último paso, igual que
        // antes, para que el estado final no cambie con el refresh diferido.
        if !job.relink_queue.is_done() {
            if !job.relink_queue.is_armed() {
                let steps = self.relink_steps();
                job.relink_queue.arm(steps);
            }
            while started.elapsed() < Duration::from_millis(8) {
                let Some(step) = job.relink_queue.take() else {
                    break;
                };
                match step {
                    RelinkStep::Binding(id) => self.relink_one_model_binding(id),
                    RelinkStep::PlayCharacter(model) => {
                        self.relink_play_character_cached_parts(&model, &job.layer_remap)
                    }
                }
            }
            if !job.relink_queue.is_done() {
                self.texture_tier_job = Some(job);
                return;
            }
        }
        if !tier_job_can_finish(
            job.repack_done,
            job.deferred_refresh.is_done(),
            job.terrain_queue.is_done(),
            job.relink_queue.is_done(),
        ) {
            self.texture_tier_job = Some(job);
            return;
        }
        send_event(&EngineEvent::TextureTierApplyFinished {
            tier: job.tier.wire().to_string(),
        });
        // El cambio de tier cierra aquí: no quedan items de aplicación/repack que
        // mantengan bloqueado el selector (si otro cambio lo sustituyó, ya los
        // drenó al arrancar).
        self.texture_work_queue.drain_kind(WorkKind::TierApply);
        self.texture_work_queue.drain_kind(WorkKind::Repack);
        self.texture_tier_models.clear();
        self.sync_texture_work_flag();
        log::debug!(
            "[texturas] refresh diferido: {} entidades ({} sin repack) en {:.0} ms",
            job.deferred_refresh.applied,
            job.deferred_refresh.uncovered,
            job.timing.refresh.as_secs_f64() * 1000.0
        );
    }

    /// Cierra el modelo en curso y emite el progreso que pinta el loader del
    /// editor. Un modelo solo se da por terminado cuando su última textura subió.
    /// Devuelve el modelo cerrado para cerrar su trabajo en la cola global.
    fn close_repacked_model(job: &mut TextureTierRepackJob) -> Option<String> {
        let model = job.current_model.take()?;
        job.done_models += 1;
        send_event(&EngineEvent::TextureTierApplyProgress {
            tier: job.tier.wire().to_string(),
            done: job.done_models as u32,
            total: job.total_models as u32,
        });
        Some(model)
    }

    /// Re-apunta `part_tex_layers` de cada binding (y las piezas del jugador) a
    /// la capa cacheada de su modelo. Es la red de seguridad del cambio de tier:
    /// aunque el recambio por valor de `swap_texture_layer` no encuentre la capa
    /// vieja, las piezas quedan con la nueva. `layer_remap` lleva el recambio
    /// `capa vieja -> capa nueva` del job que acaba de terminar.
    pub fn relink_model_binding_texture_layers(
        &mut self,
        layer_remap: &HashMap<
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
        >,
    ) {
        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        for id in ids {
            self.relink_one_model_binding(id);
        }
        // Piezas del jugador: su malla vive en `static_model_cache[...::play_character]`
        // y guarda `tex_idx` por ranura, así que necesita el recambio explícito.
        let play_models: Vec<String> = self
            .static_model_cache
            .keys()
            .filter_map(|key| play_character_base_key(key).map(str::to_string))
            .collect();
        for model in play_models {
            self.relink_play_character_cached_parts(&model, layer_remap);
        }
    }

    /// Pasos de re-enlace que el job aplica uno a uno con presupuesto: cada
    /// binding skinned y cada modelo del jugador cacheado, en ese orden.
    fn relink_steps(&self) -> Vec<RelinkStep> {
        let mut steps: Vec<RelinkStep> = self
            .model_animation_bindings
            .keys()
            .copied()
            .map(RelinkStep::Binding)
            .collect();
        steps.extend(self.static_model_cache.keys().filter_map(|key| {
            play_character_base_key(key).map(|m| RelinkStep::PlayCharacter(m.to_string()))
        }));
        steps
    }

    /// Re-apunta las `part_tex_layers` de **un** binding a las capas cacheadas
    /// de su modelo. El cuerpo es el de cada vuelta del antiguo bucle
    /// monolítico: el job lo llama un paso por vuelta con presupuesto.
    fn relink_one_model_binding(&mut self, id: EntityId) {
        let Some((asset_path, parts_len)) = self
            .model_animation_bindings
            .get(&id)
            .map(|b| (b.asset_path.clone(), b.part_gpu_indices.len()))
        else {
            return;
        };
        // El jugador enlaza su skinning bajo `...::play_character`, pero sus
        // texturas viven en las claves del modelo real (`{model}::matN`).
        let cache_key = self.texture_model_id_for_asset(&asset_path);
        let Some(asset) = self.get_model_asset(&asset_path) else {
            return;
        };
        if asset.parts.len() != parts_len {
            return;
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
            return;
        }
        let fallback = self.fallback_layer;
        if let Some(binding) = self.model_animation_bindings.get_mut(&id) {
            if binding.part_mr_tex_layers.len() != binding.part_tex_layers.len() {
                binding.part_mr_tex_layers = vec![u32::MAX; binding.part_tex_layers.len()];
                binding.part_ao_tex_layers = vec![u32::MAX; binding.part_tex_layers.len()];
                binding.part_emissive_tex_layers = vec![u32::MAX; binding.part_tex_layers.len()];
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

    /// Clave del modelo real para las texturas (`{model}::matN`): la variante del
    /// jugador (`...::play_character`) solo nombra malla y animación.
    pub(super) fn texture_model_id_for_asset(&self, asset_path: &str) -> String {
        let key = self.model_cache_key(asset_path);
        play_character_base_key(&key).unwrap_or(&key).to_string()
    }

    /// Re-apunta las cinco ranuras (albedo, MR, AO, emisivo y normal) de las
    /// piezas cacheadas del jugador a las capas nuevas del tier.
    pub(super) fn relink_play_character_cached_parts(
        &mut self,
        model: &str,
        layer_remap: &HashMap<
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
        >,
    ) {
        if layer_remap.is_empty() {
            return;
        }
        let play_key = play_character_cache_key(model);
        let Some(mut parts) = self.static_model_cache.remove(&play_key) else {
            return;
        };
        let mut changed = 0usize;
        for part in parts.iter_mut() {
            let layers = relinked_cached_part_layers(
                cached_part_slot_indices(part),
                &self.tex_layers,
                layer_remap,
            );
            for (index, layer) in layers.into_iter().enumerate() {
                if let Some(layer) = layer {
                    let tex_idx = self.ensure_tex_idx_for_layer(layer);
                    set_cached_part_slot_index(part, MATERIAL_SLOT_ORDER[index], tex_idx);
                    changed += 1;
                }
            }
        }
        self.static_model_cache.insert(play_key, parts);
        if changed == 0 {
            return;
        }
        log::debug!(
            "[texturas] jugador {model}: {changed} ranuras re-apuntadas al tier {:?}",
            self.graphics_texture_tier
        );
        self.sync_play_character_entity_tex_indices(model);
    }

    /// Espeja los `tex_idx` del caché del jugador en su entidad (`MeshComponent`
    /// y `StaticModelParts`), que también los guarda por su cuenta.
    fn sync_play_character_entity_tex_indices(&mut self, model: &str) {
        let Some(id) = self.play_character_entity else {
            return;
        };
        let Some(path) = self.entity_asset_path_for_bounds(id) else {
            return;
        };
        if self.model_cache_key(&path) != model {
            return;
        }
        let Some(parts) = self
            .static_model_cache
            .get(&play_character_cache_key(model))
        else {
            return;
        };
        if let Some(part0) = parts.first()
            && let Some(mesh) = self
                .world
                .get_mut::<crate::engine3d::ecs::MeshComponent>(id)
        {
            mesh.tex_idx = part0.tex_idx;
        }
        let indices: Vec<[usize; 5]> = parts.iter().map(cached_part_slot_indices).collect();
        if let Some(model_parts) = self
            .world
            .get_mut::<crate::engine3d::ecs::StaticModelParts>(id)
        {
            for (part, indices) in model_parts.parts.iter_mut().zip(indices) {
                for (index, tex_idx) in indices.into_iter().enumerate() {
                    set_static_part_slot_index(part, MATERIAL_SLOT_ORDER[index], tex_idx);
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
        // El jugador no aparece por el ECS genérico cuando su malla se dibuja
        // desde `static_model_cache[...::play_character]` (o espera en la cola de
        // swap). Sin esto sus cinco capas no se re-suben al cambiar de tier.
        let pending_model = self
            .pending_play_character_swap
            .as_ref()
            .map(|pending| self.model_cache_key(&pending.path));
        models.extend(play_character_model_ids(
            self.play_character_entity.is_some(),
            self.static_model_cache.keys().map(String::as_str),
            pending_model.as_deref(),
        ));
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
        let mut layer_remap: HashMap<
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
        > = HashMap::new();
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
            let before = self.texture_path_layers.get(key).copied();
            let after = self.pack_cached_texture_chain_for_tier_switch(
                key,
                tex,
                slot.kind(),
                if *slot == MaterialSlot::Base {
                    crate::engine3d::texture::MaterialTextureRole::Albedo
                } else {
                    crate::engine3d::texture::MaterialTextureRole::Map
                },
            );
            if let Some(before) = before
                && before != after
            {
                layer_remap.insert(before, after);
            }
        }
        // El repack lazy también puede cambiar capas: las piezas del jugador
        // siguen el mismo recambio que las del job asíncrono.
        self.relink_play_character_cached_parts(model, &layer_remap);
    }
}
