//! Binding entidad ↔ asset animado y reproducción de clips (GPU skinning).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use glam::{Mat4, Quat, Vec3};

use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT;
use crate::engine3d::config_3d::model_asset::{
    self, AnimChannel, AnimKeyframe, AnimProperty, AnimationClip, GltfFile, HumanoidBone,
    HumanoidMap, MAX_JOINTS, ModelAsset, compute_gltf_joint_worlds, gltf_bind_globals_from_ibm,
};
use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::ModelClipInfoEvent;
use crate::engine3d::ipc::{EngineEvent, send_event};
use crate::engine3d::mesh::{SkinnedMesh, SkinnedVertex, upload_skinned};

#[derive(Clone)]
pub struct ModelAnimationBinding {
    pub asset_path: String,
    /// Índices en `skinned_gpu_meshes` (una entrada por pieza del asset).
    pub part_gpu_indices: Vec<usize>,
    /// Capa de textura por pieza (alineada con `part_gpu_indices` / `asset.parts`).
    pub part_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    pub part_mr_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    pub part_ao_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    pub part_emissive_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    pub part_normal_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    /// Primera pieza; compat con `MeshComponent.tex_idx`.
    pub tex_layer: crate::engine3d::texture::TextureLayer,
    /// Durable retarget source key (`model_id` when the source model is in
    /// the library registry, otherwise its normalized model path), as sent
    /// by the editor (`set_retarget_source`) or restored from the save
    /// manifest. `None` is the exact legacy path. Persisted on the entity
    /// snapshot (`retarget_source_model_id`) so the binding survives a
    /// reload and does not depend on the source *entity* still existing.
    pub source_model_id: Option<String>,
    /// Resolved rig whose clips are retargeted onto this asset's rig
    /// (humanoid retargeting); `None` is the exact legacy path. When set
    /// (and both rigs pass the retarget gate), playback takes the clip with
    /// the same name from this source asset — see `effective_clip` /
    /// `effective_clip_by_name`; this also covers clip names that exist
    /// only in the source asset. Same `Arc<ModelAsset>` handle stored in
    /// `State::model_assets` — cloning it is a refcount bump, no extra
    /// loading. Lazily (re)resolved from `source_model_id` against
    /// `model_assets` (see `resolve_binding_retarget_source`): when the
    /// source entry is reloaded under a new `Arc`, the binding swaps to it
    /// instead of keeping the stale rig, and a source that loads after this
    /// binding (scene order) fills the cache on a later frame. A source
    /// that cannot be resolved at all leaves the exact legacy playback.
    pub source_asset: Option<Arc<ModelAsset>>,
}

/// Asset ya resuelto con las piezas pendientes de subir: permite repartir los
/// buffers skinned entre varios frames sin tocar el binding vivo de la entidad.
pub struct PendingModelAnimationUpload {
    pub asset: Arc<ModelAsset>,
    pub asset_key: String,
    pub clips: Vec<ModelClipInfoEvent>,
    /// Índices en `skinned_gpu_meshes`, una entrada por pieza subida.
    pub part_gpu_indices: Vec<usize>,
    /// Piezas ya subidas a GPU.
    pub uploaded: usize,
}

#[derive(Clone)]
pub struct ActiveModelClip {
    pub clip_name: String,
    pub time_s: f32,
    pub loop_: bool,
    pub playing: bool,
    pub finished: bool,
}

pub struct GpuSkinnedMeshEntry {
    pub mesh: SkinnedMesh,
    /// Palette de matrices de joint (actualizada por `FrameRenderer` desde `FrameInput`).
    /// El respaldo guarda `MAX_JOINTS` entradas (la cola queda identidad),
    /// pero los batches solo suben/muestrean el prefijo usado: ver
    /// [`Self::palette_slice`].
    pub joint_palette: Vec<[[f32; 4]; 4]>,
    /// Entradas iniciales de `joint_palette` que un batch debe subir:
    /// máximo entre el mayor joint referenciado por los vértices de la
    /// pieza (+1) y el `n` que escribe `fill_joint_palette`, capado a
    /// `MAX_JOINTS`. Nunca decrece tras la creación de la entrada.
    pub joint_count: usize,
}

impl GpuSkinnedMeshEntry {
    /// Prefijo de la paleta que leen los shaders skinned
    /// (`palette[joint_base + joint]` con `joint` del atributo de vértice).
    /// Todo joint referenciado por un vértice está por debajo de
    /// `joint_count`, y `fill_joint_palette` no escribe más allá del
    /// prefijo; el resto de la cola es identidad y nadie la muestrea.
    pub fn palette_slice(&self) -> &[[[f32; 4]; 4]] {
        clamp_palette_slice(&self.joint_palette, self.joint_count)
    }
}

fn clamp_palette_slice(palette: &[[[f32; 4]; 4]], joint_count: usize) -> &[[[f32; 4]; 4]] {
    &palette[..joint_count.min(palette.len())]
}

/// Mayor índice de joint referenciado por los vértices, +1 (0 si no hay
/// vértices), capado a `MAX_JOINTS`. Se calcula una sola vez al subir la
/// pieza: es la cota que hace segura la paleta recortada sin depender de
/// cómo cada ruta de importación remapeó los índices.
fn authored_joint_count(vertices: &[SkinnedVertex]) -> usize {
    vertices
        .iter()
        .flat_map(|vertex| vertex.joints)
        .max()
        .map_or(0, |max_joint| (max_joint as usize + 1).min(MAX_JOINTS))
}

/// Writes `norm * global[j] * inverse_bind[j] (* inv_mesh) * inv_norm` into
/// `palette[..n]` as column arrays. Entries past `n` keep their previous
/// value: palettes are created identity-filled and an entry's joint count is
/// fixed by its asset, so the tail stays identity as it did when the palette
/// was rebuilt from a fresh `vec![Mat4::IDENTITY; MAX_JOINTS]` every frame.
fn fill_joint_palette(
    palette: &mut [[[f32; 4]; 4]],
    global: &[Mat4],
    inverse_bind: &[[[f32; 4]; 4]],
    norm: Mat4,
    inv_norm: Mat4,
    inv_mesh: Mat4,
    gltf_skin: bool,
) -> usize {
    let n = global.len().min(inverse_bind.len()).min(palette.len());
    let skip_inv_mesh = gltf_skin && inv_mesh == Mat4::IDENTITY;
    for ji in 0..n {
        let g2b = Mat4::from_cols_array_2d(&inverse_bind[ji]);
        palette[ji] = if skip_inv_mesh {
            (norm * global[ji] * g2b * inv_norm).to_cols_array_2d()
        } else {
            (norm * global[ji] * g2b * inv_mesh * inv_norm).to_cols_array_2d()
        };
    }
    n
}

/// Une los clips propios con los solo-en-origen de la fuente de retarget:
/// conserva cada fila del target (el homónimo reproducirá el clip de la
/// fuente retargeteado) y añade los nombres que solo existen en la fuente,
/// con su duración/fps autorales y el flag de root motion que la entidad
/// destino tenga para ese nombre. Sin fuente resuelta o con el gate de
/// retarget fallido devuelve la lista tal cual (legacy exacto).
fn merge_source_clip_infos(
    target_clips: &[ModelClipInfoEvent],
    source_asset: Option<&ModelAsset>,
    target_asset: &ModelAsset,
    root_motion_of: impl Fn(&str) -> bool,
) -> Vec<ModelClipInfoEvent> {
    let Some(source_asset) = source_asset else {
        return target_clips.to_vec();
    };
    if !can_retarget(source_asset, target_asset) {
        return target_clips.to_vec();
    }
    let mut merged = target_clips.to_vec();
    for clip in &source_asset.clips {
        if merged.iter().any(|own| own.name == clip.name) {
            continue;
        }
        merged.push(ModelClipInfoEvent {
            name: clip.name.clone(),
            duration_s: clip.duration_s,
            fps: clip.fps,
            root_motion: root_motion_of(&clip.name),
        });
    }
    merged
}

impl State {
    /// Camino inmediato: resuelve el asset, sube todas las piezas y cierra el
    /// binding en el mismo frame. El jugador en caliente no usa esto: su swap se
    /// reparte por frame (`config_3d::play_character_swap`) sin bloquear el motor.
    pub fn try_bind_model_animations_with_gltf(
        &mut self,
        id: EntityId,
        path: &str,
        gltf_file: Option<&GltfFile>,
    ) {
        self.reset_model_animation_state(id);
        let Some(mut upload) = self.prepare_model_animation_upload(id, path, gltf_file, true)
        else {
            return;
        };
        self.upload_model_animation_parts(id, &mut upload, usize::MAX);
        self.finish_model_animation_binding(id, path, upload);
    }

    /// Limpia binding y animaciones 2D de la entidad antes de sustituir su mesh.
    pub fn reset_model_animation_state(&mut self, id: EntityId) {
        self.unbind_model_animations(id);
        // Clips embebidos 3D sustituyen animaciones 2D por hoja de sprites en esta entidad.
        self.animations.remove(&id);
        self.active_animations.remove(&id);
        self.default_animation_by_entity.remove(&id);
    }

    /// Resuelve `ModelAsset` y clips **sin tocar la GPU ni el binding vivo**.
    /// Con `allow_source_parse = false` no se lee el archivo fuente: si el asset
    /// no está en memoria se omite el skinning (el swap del jugador no puede
    /// bloquear el hilo del motor con un parseo de disco).
    pub(crate) fn prepare_model_animation_upload(
        &mut self,
        id: EntityId,
        path: &str,
        gltf_file: Option<&GltfFile>,
        allow_source_parse: bool,
    ) -> Option<PendingModelAnimationUpload> {
        let normalize = if self.play_character_entity == Some(id) {
            Some(PLAY_CHARACTER_BODY_HEIGHT)
        } else {
            None
        };

        let cache_key = self.model_cache_key(path);
        let asset_key = crate::engine3d::config_3d::static_model_cache::model_asset_cache_key(
            &cache_key, normalize,
        );

        let cached_asset = self
            .model_assets
            .get(&asset_key)
            .or_else(|| {
                if asset_key != cache_key {
                    self.model_assets.get(&cache_key)
                } else {
                    None
                }
            })
            .map(Arc::clone);
        let asset = if let Some(cached) = cached_asset {
            cached
        } else if !allow_source_parse {
            log::info!(
                "[model_anim] sin ModelAsset en caché para {asset_key}: skinning omitido (swap sin bloquear)"
            );
            return None;
        } else if let Some(file) = gltf_file {
            match model_asset::load_model_asset_from_gltf(file, normalize) {
                Some(loaded) => {
                    self.model_assets
                        .insert(asset_key.clone(), Arc::clone(&loaded));
                    loaded
                }
                None => {
                    let clip_meta: Vec<ModelClipInfoEvent> =
                        model_asset::list_gltf_clip_infos_from_file(file)
                            .into_iter()
                            .map(|c| ModelClipInfoEvent {
                                name: c.name,
                                duration_s: c.duration_s,
                                fps: c.fps,
                                root_motion: false,
                            })
                            .collect();
                    if !clip_meta.is_empty() {
                        send_event(&EngineEvent::ModelClipsReady {
                            id,
                            path: cache_key.clone(),
                            clips: clip_meta,
                        });
                    }
                    log::warn!("[model_anim] glTF sin skinning utilizable: {asset_key}");
                    return None;
                }
            }
        } else {
            let load_path = self.model_library_path_for(path);

            match model_asset::load_model_asset(Path::new(&load_path), normalize) {
                Some(loaded) => {
                    self.model_assets
                        .insert(asset_key.clone(), Arc::clone(&loaded));
                    loaded
                }
                None => {
                    let warm_play = normalize.is_some();
                    self.ensure_model_anim_assets_from_raiasset(&cache_key, warm_play);
                    let resolved = self
                        .model_assets
                        .get(&asset_key)
                        .or_else(|| {
                            if asset_key != cache_key {
                                self.model_assets.get(&cache_key)
                            } else {
                                None
                            }
                        })
                        .map(Arc::clone);
                    match resolved {
                        Some(loaded) => {
                            if !self.model_assets.contains_key(&asset_key) {
                                self.model_assets
                                    .insert(asset_key.clone(), Arc::clone(&loaded));
                            }
                            loaded
                        }
                        None => {
                            log::warn!("[model_anim] sin model_assets para {asset_key}");
                            return None;
                        }
                    }
                }
            }
        };

        if asset.parts.is_empty() {
            // Sin piezas skinned no se crea binding: el render saltaría la malla
            // estática de la entidad y la dejaría invisible.
            log::warn!("[model_anim] asset sin piezas skinned: {asset_key}");
            return None;
        }

        let clips: Vec<ModelClipInfoEvent> = asset
            .clips
            .iter()
            .map(|c| ModelClipInfoEvent {
                name: c.name.clone(),
                duration_s: c.duration_s,
                fps: c.fps,
                root_motion: false,
            })
            .collect();

        let parts_len = asset.parts.len();
        Some(PendingModelAnimationUpload {
            asset,
            asset_key,
            clips,
            part_gpu_indices: Vec::with_capacity(parts_len),
            uploaded: 0,
        })
    }

    /// Sube como mucho `budget` piezas skinned; el llamador decide con
    /// [`crate::engine3d::config_3d::static_model_cache::play_character_skin_complete`].
    pub fn upload_model_animation_parts(
        &mut self,
        id: EntityId,
        upload: &mut PendingModelAnimationUpload,
        budget: usize,
    ) {
        let total = upload.asset.parts.len();
        let end = upload.uploaded.saturating_add(budget).min(total);
        while upload.uploaded < end {
            let pi = upload.uploaded;
            let mesh_label = format!("skinned-{id}-p{pi}");
            let part = &upload.asset.parts[pi];
            let gpu_mesh = upload_skinned(
                &self.vulkan,
                &part.mesh.vertices,
                &part.mesh.indices,
                &mesh_label,
            );
            let gpu_idx = self.skinned_gpu_meshes.len();
            self.skinned_gpu_meshes.push(GpuSkinnedMeshEntry {
                mesh: gpu_mesh,
                joint_palette: vec![Mat4::IDENTITY.to_cols_array_2d(); MAX_JOINTS],
                joint_count: authored_joint_count(&part.mesh.vertices),
            });
            upload.part_gpu_indices.push(gpu_idx);
            upload.uploaded += 1;
        }
    }

    /// Cierra el binding con las piezas ya subidas y reparte texturas y pose inicial.
    pub fn finish_model_animation_binding(
        &mut self,
        id: EntityId,
        path: &str,
        upload: PendingModelAnimationUpload,
    ) {
        let PendingModelAnimationUpload {
            asset,
            asset_key,
            clips,
            part_gpu_indices,
            ..
        } = upload;
        let fallback_layer = self.fallback_layer;
        let parts_len = part_gpu_indices.len();

        // Retarget source durable: sobrevive al re-bind (reemplazo de modelo
        // y restore diferido del jugador). Manda el mapa restaurado por el
        // load (`retarget_source_by_entity`); si no hay, se conserva el del
        // binding anterior de esta misma entidad.
        let source_model_id = self
            .retarget_source_by_entity
            .get(&id)
            .cloned()
            .or_else(|| {
                self.model_animation_bindings
                    .get(&id)
                    .and_then(|prev| prev.source_model_id.clone())
            })
            .filter(|key| !key.trim().is_empty());
        let source_asset = source_model_id
            .as_deref()
            .and_then(|key| self.cached_retarget_source_asset(key));

        let binding = ModelAnimationBinding {
            // Clave canónica: es la que usa `model_assets`. Guardar la ruta cruda
            // (con `\` en Windows) hacía que `collect_skinned_trace_targets`
            // descartara la entidad al no encontrarla en el mapa, y con RT activo
            // el modelo skinned desaparecía por completo.
            asset_path: asset_key.clone(),
            part_gpu_indices,
            part_tex_layers: vec![fallback_layer; parts_len],
            part_mr_tex_layers: vec![u32::MAX; parts_len],
            part_ao_tex_layers: vec![u32::MAX; parts_len],
            part_emissive_tex_layers: vec![u32::MAX; parts_len],
            part_normal_tex_layers: vec![u32::MAX; parts_len],
            tex_layer: fallback_layer,
            source_model_id,
            source_asset,
        };
        log::info!(
            "[model_anim] binding de {asset_key}: parts={} clips={}",
            binding.part_gpu_indices.len(),
            clips.len()
        );
        self.model_animation_bindings.insert(id, binding.clone());
        crate::engine3d::config_3d::entity_textures::bootstrap_entity_model_textures(
            self, id, path,
        );

        // La lista emitida incluye los clips solo-en-origen cuando el gate
        // de retarget pasa para el par ya resuelto (unión; el homónimo se
        // queda con la fila del target, que reproducirá retargeteado).
        let clips =
            merge_source_clip_infos(&clips, binding.source_asset.as_deref(), &asset, |name| {
                self.root_motion_by_clip
                    .get(&id)
                    .and_then(|by_name| by_name.get(name))
                    .copied()
                    .unwrap_or(false)
            });
        send_event(&EngineEvent::ModelClipsReady {
            id,
            path: path.to_string(),
            clips,
        });
        self.write_joint_matrices_all_parts(
            id,
            &binding.part_gpu_indices,
            &asset,
            binding.source_asset.as_deref(),
            None,
            0.0,
        );
    }

    /// Re-emite metadatos de clips ya enlazados (p. ej. tras cargar `.save` en el renderer).
    /// Con fuente de retarget resuelta y gate superado, la lista es la unión:
    /// clips del target más los solo-en-origen (el homónimo conserva la fila
    /// del target). Sin fuente o con gate fallido, exacto legacy.
    pub fn resend_model_clips_ready(&self, id: EntityId) {
        let Some(binding) = self.model_animation_bindings.get(&id) else {
            return;
        };
        let path = binding.asset_path.clone();
        let root_motion_of = |name: &str| {
            self.root_motion_by_clip
                .get(&id)
                .and_then(|by_name| by_name.get(name))
                .copied()
                .unwrap_or(false)
        };
        let mut target_asset: Option<Arc<ModelAsset>> = None;
        let clip_meta: Vec<crate::engine3d::ipc::ModelClipInfoEvent> =
            if let Some(asset) = self.model_assets.get(&path) {
                target_asset = Some(Arc::clone(asset));
                asset
                    .clips
                    .iter()
                    .map(|c| crate::engine3d::ipc::ModelClipInfoEvent {
                        name: c.name.clone(),
                        duration_s: c.duration_s,
                        fps: c.fps,
                        root_motion: root_motion_of(&c.name),
                    })
                    .collect()
            } else {
                let path_buf = Path::new(&path);
                let infos = if crate::engine3d::config_3d::is_gltf_model_path(&path) {
                    model_asset::list_gltf_clip_infos(path_buf)
                } else {
                    model_asset::list_model_clip_infos(path_buf)
                };
                infos
                    .into_iter()
                    .map(|c| ModelClipInfoEvent {
                        name: c.name,
                        duration_s: c.duration_s,
                        fps: c.fps,
                        root_motion: false,
                    })
                    .collect()
            };
        let clip_meta = match (target_asset, binding.source_asset.as_deref()) {
            (Some(target), Some(source)) => {
                merge_source_clip_infos(&clip_meta, Some(source), &target, root_motion_of)
            }
            _ => clip_meta,
        };
        if clip_meta.is_empty() {
            return;
        }
        send_event(&EngineEvent::ModelClipsReady {
            id,
            path,
            clips: clip_meta,
        });
    }

    pub fn resend_all_model_clips_ready(&self) {
        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        for id in ids {
            self.resend_model_clips_ready(id);
        }
    }

    /// Asset ya en `model_assets` para una clave de fuente de retarget, sin
    /// tocar disco. Prueba la clave canónica y su variante de jugador
    /// (`::play_character`), que es como quedan registrados los assets
    /// calentados para el personaje jugable.
    pub fn cached_retarget_source_asset(&self, source_key: &str) -> Option<Arc<ModelAsset>> {
        let key = self.model_cache_key(source_key);
        if let Some(asset) = self.model_assets.get(&key) {
            return Some(Arc::clone(asset));
        }
        let play_key =
            crate::engine3d::config_3d::static_model_cache::play_character_cache_key(&key);
        self.model_assets.get(&play_key).map(Arc::clone)
    }

    /// Como [`Self::cached_retarget_source_asset`] pero, si falta y la clave
    /// es un `model_id` del registro, intenta calentar el `ModelAsset`
    /// skinned desde su `.raiasset` importado (misma ruta que usa la carga
    /// de entidades). Es la resolución puntual de comandos/play; el tick no
    /// la usa.
    pub fn resolve_retarget_source_asset(
        &mut self,
        source_key: &str,
        allow_disk: bool,
    ) -> Option<Arc<ModelAsset>> {
        if let Some(asset) = self.cached_retarget_source_asset(source_key) {
            return Some(asset);
        }
        if allow_disk {
            let key = self.model_cache_key(source_key);
            if self.ensure_model_anim_assets_from_raiasset(&key, false)
                && let Some(asset) = self.cached_retarget_source_asset(&key)
            {
                return Some(asset);
            }
        }
        None
    }

    /// Refresca la caché `Arc` del binding desde su `source_model_id` cuando
    /// difiere de la entrada viva de `model_assets` (asset recargado o
    /// cargado después que el binding). Devuelve `true` si cambió la caché.
    /// Sin disco: para el tick.
    pub fn resolve_binding_retarget_source(&mut self, id: EntityId) -> bool {
        let Some(binding) = self.model_animation_bindings.get(&id) else {
            return false;
        };
        let Some(key) = binding.source_model_id.clone() else {
            return false;
        };
        let Some(current) = self.cached_retarget_source_asset(&key) else {
            return false;
        };
        let stale = binding
            .source_asset
            .as_ref()
            .is_none_or(|cached| !Arc::ptr_eq(cached, &current));
        if stale && let Some(binding) = self.model_animation_bindings.get_mut(&id) {
            binding.source_asset = Some(current);
        }
        stale
    }

    /// Fija la fuente de retarget de una entidad (comando del editor y
    /// restore de `.save`). Persiste la clave en el mapa de sesión
    /// (`retarget_source_by_entity`, leído por `finish_model_animation_binding`)
    /// y en el binding vivo si existe. Con `validate = true` exige binding
    /// skinned y gate de retarget (camino del comando); el restore solo
    /// registra la clave y resuelve lo que haya en caché, sin fallar la
    /// carga si la fuente aún no está disponible.
    ///
    /// Errores del camino validado (códigos estables para el editor):
    /// `entity_not_found`, `target_not_skinned`, `source_unavailable`,
    /// `incompatible_rigs`.
    pub fn set_entity_retarget_source(
        &mut self,
        id: EntityId,
        source_key: &str,
        validate: bool,
    ) -> Result<String, String> {
        let key = self.model_cache_key(source_key);
        if validate {
            if self.world.get::<Transform>(id).is_none() {
                return Err("entity_not_found".to_string());
            }
            let Some(binding) = self.model_animation_bindings.get(&id).cloned() else {
                return Err("target_not_skinned".to_string());
            };
            let Some(source_asset) = self.resolve_retarget_source_asset(&key, true) else {
                return Err("source_unavailable".to_string());
            };
            let Some(target_asset) = self.get_model_asset_for_entity(&binding.asset_path, id)
            else {
                return Err("target_not_skinned".to_string());
            };
            if !can_retarget(&source_asset, &target_asset) {
                return Err("incompatible_rigs".to_string());
            }
            self.retarget_source_by_entity.insert(id, key.clone());
            if let Some(binding) = self.model_animation_bindings.get_mut(&id) {
                binding.source_model_id = Some(key.clone());
                binding.source_asset = Some(source_asset);
            }
            return Ok(key);
        }
        self.retarget_source_by_entity.insert(id, key.clone());
        let resolved = self.cached_retarget_source_asset(&key);
        if let Some(binding) = self.model_animation_bindings.get_mut(&id) {
            binding.source_model_id = Some(key.clone());
            if resolved.is_some() {
                binding.source_asset = resolved;
            }
        }
        Ok(key)
    }

    /// Aplica la fuente persistida tras un restore: registra la clave (para
    /// que el binding que se cierre después la recoja) y, si el binding ya
    /// existe y la fuente resolvió en caché, re-emite la lista de clips con
    /// la unión. Nunca falla: sin fuente resoluble la entidad carga legacy.
    pub fn apply_retarget_source_from_restore(&mut self, id: EntityId, source_key: Option<&str>) {
        let Some(source_key) = source_key.filter(|key| !key.trim().is_empty()) else {
            return;
        };
        let _ = self.set_entity_retarget_source(id, source_key, false);
        if self.model_animation_bindings.contains_key(&id)
            && self
                .model_animation_bindings
                .get(&id)
                .and_then(|binding| binding.source_asset.as_ref())
                .is_some()
        {
            self.resend_model_clips_ready(id);
        }
    }

    pub fn unbind_model_animations(&mut self, id: EntityId) {
        self.model_animation_bindings.remove(&id);
        self.active_model_clips.remove(&id);
        self.model_clip_defaults.remove(&id);
        self.root_motion_by_clip.remove(&id);
        self.bind_pose_uploaded.remove(&id);
    }

    pub fn play_model_clip(&mut self, id: EntityId, name: &str, loop_: bool) {
        // La fuente de retarget puede haber cargado después del binding (o
        // haberse recargado): se refresca la caché antes de validar. Si
        // sigue sin resolver y hay clave persistida, un intento con disco
        // calienta el `.raiasset` importado (acción puntual del usuario).
        self.resolve_binding_retarget_source(id);
        let binding = match self.model_animation_bindings.get(&id) {
            Some(b) => b.clone(),
            None => return,
        };
        if binding.source_asset.is_none()
            && let Some(key) = binding.source_model_id.clone()
            && let Some(source) = self.resolve_retarget_source_asset(&key, true)
            && let Some(binding) = self.model_animation_bindings.get_mut(&id)
        {
            binding.source_asset = Some(source);
        }
        let binding = match self.model_animation_bindings.get(&id) {
            Some(b) => b.clone(),
            None => return,
        };
        let asset = match self.get_model_asset_for_entity(&binding.asset_path, id) {
            Some(a) => a,
            None => return,
        };
        // Válido si el clip existe en el target (legacy u homónimo
        // retargeteado) o solo en la fuente con el gate superado
        // (`effective_clip_by_name` devuelve `source: Some` únicamente en
        // ese camino). Sin fuente o con gate fallido y sin clip del
        // target: comportamiento histórico exacto (aviso y no suena).
        let playable = effective_clip_by_name(binding.source_asset.as_deref(), &asset, name)
            .is_some_and(|effective| {
                effective.source.is_some() || asset.clips.iter().any(|c| c.name == name)
            });
        if !playable {
            log::warn!("[model_anim] clip '{name}' no encontrado para entidad {id}");
            return;
        }

        self.active_model_clips.insert(
            id,
            ActiveModelClip {
                clip_name: name.to_string(),
                time_s: 0.0,
                loop_,
                playing: true,
                finished: false,
            },
        );
        self.emit_entity_animation_play_state(id);
    }

    /// Reproduce la siguiente animación del modelo enlazado a una entidad; al
    /// llegar a la última vuelve a la primera. Sirve para cualquier entidad con
    /// malla skinned, no solo para la demo.
    pub fn play_next_model_clip(&mut self, id: EntityId) {
        let binding = match self.model_animation_bindings.get(&id) {
            Some(b) => b.clone(),
            None => return,
        };
        let asset = match self.get_model_asset_for_entity(&binding.asset_path, id) {
            Some(a) => a,
            None => return,
        };
        if asset.clips.is_empty() {
            return;
        }
        let current = self
            .active_model_clips
            .get(&id)
            .map(|a| a.clip_name.as_str());
        let next = current
            .and_then(|name| asset.clips.iter().position(|c| c.name == name))
            .map(|i| (i + 1) % asset.clips.len())
            .unwrap_or(0);
        let name = asset.clips[next].name.clone();
        self.play_model_clip(id, &name, false);
    }

    pub fn stop_model_clip(&mut self, id: EntityId) {
        if let Some(active) = self.active_model_clips.get_mut(&id) {
            active.playing = false;
            active.time_s = 0.0;
            active.finished = true;
        }
        self.emit_entity_animation_play_state(id);
        send_event(&EngineEvent::AnimationFinished { entity_id: id });
    }

    pub fn set_default_model_clip(&mut self, id: EntityId, name: &str) {
        // Sin validación (histórico): el default puede ser un clip
        // solo-en-origen importado por retarget; se acepta por nombre.
        if self.model_animation_bindings.contains_key(&id) {
            self.model_clip_defaults.insert(id, name.to_string());
        }
    }

    pub fn update_skinned_animations(&mut self) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/skinned_animations");
        let dt = self.delta_time;
        let mut finished_ids: Vec<EntityId> = Vec::new();

        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        for id in ids {
            // Fuente de retarget cargada/recargada tras el binding: refresco
            // barato (solo `model_assets`, sin disco) y, si la caché cambió,
            // la lista de clips se re-emite con la unión ya disponible.
            if self.resolve_binding_retarget_source(id) {
                self.resend_model_clips_ready(id);
            }
            let (asset_path, part_gpu_indices, source_asset) =
                match self.model_animation_bindings.get(&id) {
                    Some(binding) => (
                        binding.asset_path.clone(),
                        binding.part_gpu_indices.clone(),
                        binding.source_asset.clone(),
                    ),
                    None => continue,
                };
            let asset = match self.get_model_asset_for_entity(&asset_path, id) {
                Some(a) => a,
                None => continue,
            };

            let (active_clip_name, time_s, loop_) = {
                let active = match self.active_model_clips.get(&id) {
                    Some(a) if a.playing && !a.finished => a,
                    _ => {
                        // Pose bind estática: basta con subirla una vez por enlace. Recalcular
                        // toda la paleta de joints cada frame (MAX_JOINTS por pieza) duplicaba
                        // el frame time del editor aunque no hubiera animación en curso.
                        let bone_physics = self
                            .entity_bone_physics
                            .get(&id)
                            .is_some_and(|entries| !entries.is_empty());
                        if bone_physics || !self.bind_pose_uploaded.contains(&id) {
                            self.write_joint_matrices_all_parts(
                                id,
                                &part_gpu_indices,
                                &asset,
                                source_asset.as_deref(),
                                None,
                                0.0,
                            );
                            if !bone_physics {
                                self.bind_pose_uploaded.insert(id);
                            }
                        }
                        continue;
                    }
                };
                (active.clip_name.clone(), active.time_s, active.loop_)
            };
            // Con un clip activo la pose cambia cada frame; al volver a bind hay que reescribirla.
            self.bind_pose_uploaded.remove(&id);
            // Phase 3b clip selection by name: under an active retarget
            // (source present + retargetable maps + no IBM on either rig)
            // the clip that plays is the source clip of the same name —
            // homonymous or source-only — and its duration governs time
            // advancement/loop/finish below. In every other case
            // `effective_clip_by_name` returns the target clip with
            // `source: None` — the exact pre-3b selection, untouched, and
            // `None` when neither asset holds the name under a passing
            // path (bind pose rewrite, as before).
            let Some(effective) =
                effective_clip_by_name(source_asset.as_deref(), &asset, &active_clip_name)
            else {
                continue;
            };
            let clip = effective.clip;
            let duration_s = clip.duration_s;
            let clip_name = active_clip_name;
            let prev_time = time_s;

            let mut new_time = time_s + dt;
            if new_time >= duration_s {
                if loop_ {
                    new_time %= duration_s.max(1e-6);
                } else {
                    new_time = duration_s;
                    finished_ids.push(id);
                }
            }

            if let Some(active) = self.active_model_clips.get_mut(&id) {
                active.time_s = new_time;
            }

            let root_motion = self
                .root_motion_by_clip
                .get(&id)
                .and_then(|by_name| by_name.get(&clip_name))
                .copied()
                .unwrap_or(false);
            let player_driven =
                self.is_play_controller_active() && self.play_character_entity == Some(id);
            if root_motion && !player_driven {
                // Root motion resolves inside: source-space root joint
                // mapped onto the target rig when retargeting, exact
                // legacy target root motion otherwise.
                apply_clip_root_motion_to_entity(
                    self,
                    id,
                    &asset,
                    source_asset.as_deref(),
                    &clip_name,
                    prev_time,
                    dt,
                    loop_,
                );
            }

            // Pass the clip *name* (target-side selection), never the
            // already-effective pair: `write_..._by_name` re-resolves
            // through `effective_clip_by_name` internally, and feeding it
            // the source clip would overwrite `EffectiveClip::target_clip`
            // with a source-space clip, decoupling the unmapped-root lock
            // fallback from the legacy target delta (which is computed
            // from the real target clip inside the root-motion helpers).
            self.write_joint_matrices_all_parts_by_name(
                id,
                &part_gpu_indices,
                &asset,
                source_asset.as_deref(),
                Some(&clip_name),
                new_time,
            );
        }

        for id in finished_ids {
            if let Some(active) = self.active_model_clips.get_mut(&id) {
                active.playing = false;
                active.finished = true;
            }
            self.emit_entity_animation_play_state(id);
            send_event(&EngineEvent::AnimationFinished { entity_id: id });
        }
    }

    fn write_joint_matrices_all_parts(
        &mut self,
        entity_id: EntityId,
        part_gpu_indices: &[usize],
        asset: &ModelAsset,
        source_asset: Option<&ModelAsset>,
        clip: Option<&AnimationClip>,
        time_s: f32,
    ) {
        self.write_joint_matrices_all_parts_by_name(
            entity_id,
            part_gpu_indices,
            asset,
            source_asset,
            clip.map(|clip| clip.name.as_str()),
            time_s,
        );
    }

    fn write_joint_matrices_all_parts_by_name(
        &mut self,
        entity_id: EntityId,
        part_gpu_indices: &[usize],
        asset: &ModelAsset,
        source_asset: Option<&ModelAsset>,
        clip_name: Option<&str>,
        time_s: f32,
    ) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/write_joint_matrices");
        let joint_count = asset.joint_parents.len().min(MAX_JOINTS);
        let mut local_transforms = asset.bind_local[..joint_count].to_vec();

        if let Some(clip_name) = clip_name {
            // `clip_name` is the target-side selection (or `None` for bind
            // pose): callers must not pass an already-effective source
            // clip. Resolve it here by name: retargeted from the source
            // under the gate (homonymous or source-only), exact legacy
            // otherwise, bind pose when neither asset holds the name. The
            // root lock then pins the source-space root joint mapped onto
            // this rig, falling back to the legacy target root — computed
            // from the real target clip — when the source root has no
            // mapped counterpart (see `lock_root_planar_translation_selected`).
            if let Some(effective) = effective_clip_by_name(source_asset, asset, clip_name) {
                apply_clip_to_locals_selected(
                    effective.source,
                    effective.clip,
                    asset,
                    time_s,
                    &mut local_transforms,
                );
                lock_root_planar_translation_selected(&mut local_transforms, asset, &effective);
            }
        }

        self.apply_bone_physics_to_locals(entity_id, asset, self.delta_time, &mut local_transforms);

        let use_per_part_ibm = asset.bind_pose_from_ibm && !asset.joint_gltf_nodes.is_empty();
        let shared_global = if use_per_part_ibm {
            None
        } else {
            Some(asset_joint_globals_with_locals(asset, &local_transforms))
        };

        let norm = asset.mesh_normalize;
        let inv_norm = norm.inverse();

        for (pi, &gpu_idx) in part_gpu_indices.iter().enumerate() {
            let Some(part) = asset.parts.get(pi) else {
                continue;
            };
            let per_part_global = if use_per_part_ibm {
                Some(gltf_bind_globals_from_ibm(
                    &part.inverse_bind,
                    &asset.bind_local[..joint_count],
                    &local_transforms,
                ))
            } else {
                None
            };
            let global: &[Mat4] = if let Some(ref globals) = per_part_global {
                globals
            } else {
                shared_global.as_ref().expect("shared_global")
            };
            let inv_mesh = part.mesh_bind_world.inverse();
            let gltf_skin = !asset.joint_gltf_nodes.is_empty();
            if let Some(entry) = self.skinned_gpu_meshes.get_mut(gpu_idx) {
                // Reuse the entry's palette allocation (created identity-filled
                // with MAX_JOINTS entries; its joint count is fixed by the
                // asset) instead of two fresh 512-matrix allocations per part.
                if entry.joint_palette.len() != MAX_JOINTS {
                    entry
                        .joint_palette
                        .resize(MAX_JOINTS, Mat4::IDENTITY.to_cols_array_2d());
                }
                let filled = fill_joint_palette(
                    &mut entry.joint_palette,
                    global,
                    &part.inverse_bind,
                    norm,
                    inv_norm,
                    inv_mesh,
                    gltf_skin,
                );
                // El prefijo subido nunca decrece: cubre el joint autoral
                // mayor y todo lo que el fill escribió esta vez.
                entry.joint_count = entry.joint_count.max(filled);
            }
        }
    }

    /// Joint globals for `entity_id` playing `clip` on `asset` (target rig),
    /// retargeted from the binding's source asset when one is set, exact
    /// legacy otherwise. Sockets (`entity_sockets::bone_world_transform`)
    /// and bone picking (`socket_bone_pick::entity_skeleton_globals`, which
    /// also backs bone-physics picking) call this variant instead of the
    /// free [`asset_joint_globals_with_clip`], so they share the rendered
    /// pose's retarget *selection*. Callers pass the clip selected on the
    /// target rig; under an active retarget the homonymous source clip is
    /// resolved here ([`effective_clip`]) so sockets/picking follow the
    /// same source clip as the GPU path, and without one (or without a
    /// homonym) the exact legacy pose is returned. Note this matches the
    /// selection only, not the final GPU pose bit-for-bit:
    /// `write_joint_matrices_all_parts` additionally applies the root
    /// planar lock and bone physics after selecting locals.
    pub fn asset_joint_globals_with_clip_for_entity(
        &self,
        entity_id: EntityId,
        asset: &ModelAsset,
        clip: Option<&AnimationClip>,
        time_s: f32,
    ) -> Vec<Mat4> {
        let source_asset = self
            .model_animation_bindings
            .get(&entity_id)
            .and_then(|binding| binding.source_asset.as_deref());
        match clip {
            Some(target_clip) => {
                let effective = effective_clip(source_asset, asset, target_clip);
                asset_joint_globals_with_clip_selected(
                    effective.source,
                    Some(effective.clip),
                    time_s,
                    asset,
                )
            }
            None => {
                // `None` llega cuando el llamador no encontró el clip activo
                // en el target: puede ser un nombre solo-en-origen en
                // reproducción. Se resuelve por nombre desde el estado
                // activo y, solo si el gate lo retargetea, se sigue la pose
                // del GPU; en cualquier otro caso, bind pose como hasta ahora.
                let active_source_only = self
                    .active_model_clips
                    .get(&entity_id)
                    .filter(|active| active.playing && !active.finished)
                    .and_then(|active| {
                        effective_clip_by_name(source_asset, asset, &active.clip_name)
                            .filter(|effective| effective.source.is_some())
                            .map(|effective| (effective.clip, active.time_s))
                    });
                match active_source_only {
                    Some((clip, active_time)) => asset_joint_globals_with_clip_selected(
                        source_asset,
                        Some(clip),
                        active_time,
                        asset,
                    ),
                    None => {
                        asset_joint_globals_with_clip_selected(source_asset, None, time_s, asset)
                    }
                }
            }
        }
    }

    /// Delta del hueso raíz del clip activo del jugador, ya en espacio de mundo.
    ///
    /// Se calcula entre `time_s` (instante renderizado el frame anterior) y
    /// `time_s + dt` (instante que renderizará este frame), así que el render y
    /// el controlador consumen exactamente el mismo tramo de la animación.
    pub fn root_motion_delta_for_player(&self, dt: f32) -> Option<(Vec3, Quat)> {
        if dt <= 0.0 {
            return None;
        }
        let id = self.play_character_entity?;
        let active = self.active_model_clips.get(&id)?;
        if !active.playing || active.finished {
            return None;
        }
        if !self
            .root_motion_by_clip
            .get(&id)
            .and_then(|by_name| by_name.get(&active.clip_name))
            .copied()
            .unwrap_or(false)
        {
            return None;
        }
        let binding = self.model_animation_bindings.get(&id)?;
        let asset = self.get_model_asset_for_entity(&binding.asset_path, id)?;
        let source_asset = binding.source_asset.clone();

        // Phase 3b: under an active retarget the source clip (by name,
        // homonymous or source-only) governs the duration and the root
        // delta is measured on the retargeted target pose at the mapped
        // root joint; otherwise this is the exact legacy target-clip
        // delta. Entity scale/rotation are applied below exactly as before.
        let effective = effective_clip_by_name(source_asset.as_deref(), &asset, &active.clip_name)?;
        let clip_duration_s = effective.clip.duration_s;

        let from = active.time_s.min(clip_duration_s);
        let mut to = from + dt;
        if to > clip_duration_s {
            if active.loop_ {
                // El último keyframe vuelve al primero: no hay salto real. Evitar
                // un delta negativo enorme en el frame de costura del bucle.
                return None;
            }
            to = clip_duration_s;
        }
        let (local_delta, local_rot) = root_motion_delta_selected_by_name(
            source_asset.as_deref(),
            &asset,
            &active.clip_name,
            from,
            to,
        )?;

        let t = self.world.get::<Transform>(id)?;
        let scaled = Vec3::new(
            local_delta.x * t.scale.x,
            local_delta.y * t.scale.y,
            local_delta.z * t.scale.z,
        );
        Some((t.rotation * scaled, (t.rotation * local_rot).normalize()))
    }
}

pub fn asset_joint_globals_with_clip(
    asset: &ModelAsset,
    clip: Option<&AnimationClip>,
    time_s: f32,
) -> Vec<Mat4> {
    let joint_count = asset.joint_parents.len().min(MAX_JOINTS);
    let mut locals = asset.bind_local[..joint_count].to_vec();
    if let Some(clip) = clip {
        apply_clip_to_locals(clip, time_s, &mut locals);
    }
    asset_joint_globals_with_locals(asset, &locals)
}

/// Y of the `Head` joint in bind pose, in the asset's (pre-normalize) model
/// space. Used only as a height ratio between two rigs, so the absolute
/// space cancels out as long as both assets share the loader convention.
fn humanoid_bind_height_y(asset: &ModelAsset, map: &HumanoidMap) -> Option<f32> {
    let head = map.get(HumanoidBone::Head)?;
    let joint_count = asset.joint_parents.len().min(MAX_JOINTS);
    let globals = asset_joint_globals_with_locals(asset, &asset.bind_local[..joint_count]);
    let (_, _, translation) = globals.get(head)?.to_scale_rotation_translation();
    translation.y.is_finite().then_some(translation.y)
}

/// Shared retarget gate: both maps must resolve every required bone,
/// neither rig may be `bind_pose_from_ibm`, the source bind array must cover
/// every source joint, and every resolved bone must fall inside its rig's
/// local arrays (`target_locals_len` on the target side). Extracted from
/// [`apply_clip_to_locals_retargeted`] so clip selection
/// ([`effective_clip`]) runs under exactly the same validity conditions as
/// the retarget application itself — a clip is only ever taken from the
/// source when the retargeted application would actually run.
fn retarget_gate(
    source_map: &HumanoidMap,
    target_map: &HumanoidMap,
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
    target_locals_len: usize,
) -> bool {
    let source_count = source_asset.joint_parents.len().min(MAX_JOINTS);
    source_map.is_retargetable()
        && target_map.is_retargetable()
        && !source_asset.bind_pose_from_ibm
        && !target_asset.bind_pose_from_ibm
        && source_asset.bind_local.len() >= source_count
        && HumanoidBone::ALL.iter().all(|bone| {
            match (source_map.get(*bone), target_map.get(*bone)) {
                (Some(source_joint), Some(target_joint)) => {
                    source_joint < source_count
                        && source_joint < source_asset.bind_local.len()
                        && target_joint < target_locals_len
                        && target_joint < target_asset.bind_local.len()
                }
                _ => true,
            }
        })
}

/// Veredicto puro del gate de retarget para un par de rigs: `true` cuando
/// ambos mapas humanoides son retargeteables, ninguno es
/// `bind_pose_from_ibm` y los joints resueltos caen dentro de los arrays del
/// target (misma condición que [`retarget_gate`] con el largo local real del
/// target). Lo reutilizan el comando de envío del editor, el merge de clips
/// y la validación de reproducción; no resuelve claves ni toca `State`.
pub fn can_retarget(source_asset: &ModelAsset, target_asset: &ModelAsset) -> bool {
    let source_map = HumanoidMap::resolve_asset(source_asset);
    let target_map = HumanoidMap::resolve_asset(target_asset);
    let target_locals_len = target_asset.joint_parents.len().min(MAX_JOINTS);
    retarget_gate(
        &source_map,
        &target_map,
        source_asset,
        target_asset,
        target_locals_len,
    )
}

/// Apply `clip` (authored on `source_asset`) onto the target rig's locals
/// with bind-pose compensation, and report whether the retarget ran.
///
/// Space justification: a joint local here is the parent-space matrix
/// (`global = parent_global * local`, see `compute_joint_globals`), and
/// `apply_clip_to_locals` replaces its TRS with the clip's absolute TRS.
/// Copying that TRS verbatim breaks whenever the two rigs bind a bone with
/// different rotations, so rotations transfer relative to bind instead:
///
/// `target_rot = bind_target_rot * bind_source_rot^-1 * anim_source_rot`
///
/// i.e. the full-matrix delta `Bt * Bs^-1 * As` restricted to rotation.
/// Note this delta is **per bone in local (parent) space**: `Bt`/`Bs` are
/// the `bind_local` rotations, not world bind matrices, so this is not the
/// world-space delta `Bt_w * Bs_w^-1 * As_w`. It is exact at the root and
/// for identical rigs; in children whose parents' bind rotations differ
/// between rigs, the parent bind mismatch is not compensated in the child
/// world orientation and the offset accumulates down the chain (pinned by
/// the hierarchy retarget test).
///
/// Decomposing keeps the target's bind translation (bone length/offset)
/// and bind scale for every bone except `Hips`, whose animated translation
/// is re-based on the target bind and scaled by the bind-height ratio
/// (`target_height_y / source_height_y`, head joint) so stride/bob match
/// the target's proportions. That ratio is measured on globals (the full
/// scene chain via `asset_joint_globals_with_locals`) and then applied to
/// a **local** `Hips` translation delta, and it is taken from the Y axis
/// only: it assumes both rigs share the same scene convention and scale
/// (Y-up); on a Z-up rig the head Y is not a height, the guarded ratio
/// falls back to 1.0. When animation equals source bind, the result is
/// exactly the target bind pose; when source and target are the same rig,
/// the result is exactly the original animation.
///
/// Fallback: if either rig lacks a required humanoid bone
/// (`HumanoidBone::REQUIRED_FOR_RETARGET`), a resolved joint falls outside
/// the local arrays, or either rig is `bind_pose_from_ibm` (there
/// `bind_local` nodes have TRS ≈ identity and the true bind globals come
/// from the inverse bind matrices, so `bind_local` is not the bind pose
/// and a local delta would be meaningless), this behaves exactly like the
/// legacy path (`apply_clip_to_locals` on the target locals) and returns
/// `false`.
///
/// Wiring note: the live GPU path (`write_joint_matrices_all_parts`) and
/// [`asset_joint_globals_with_clip_selected`] route through
/// `apply_clip_to_locals_selected`, which calls this function only when
/// `ModelAnimationBinding::source_asset` is `Some`. It is `None` at every
/// construction site today (a future editor/IPC phase populates it), so
/// live playback remains the exact legacy behavior until then. Sockets and
/// bone picking go through
/// [`State::asset_joint_globals_with_clip_for_entity`]
/// (`entity_sockets::bone_world_transform`,
/// `socket_bone_pick::entity_skeleton_globals`) and inherit this selection
/// when a source is populated.
///
/// Root motion (phase 3b): when a retarget is active the clip is taken
/// from the *source* asset by name ([`effective_clip`], used by
/// `update_skinned_animations`, `write_joint_matrices_all_parts` and
/// [`State::asset_joint_globals_with_clip_for_entity`]) and the
/// locomotion root is resolved in source space
/// (`root_joint_index(source, source_clip)`), then mapped onto the target
/// rig through `HumanoidMap` (source `Hips` -> target `Hips` by
/// construction): the planar lock pins that target joint in the target
/// locals and the root delta is measured on the retargeted target pose at
/// that joint. Without a homonymous source clip, without a retargetable
/// map pair, or on either IBM rig, selection falls back to the exact
/// legacy path (target clip, `source = None`, no mixing). If the source
/// root joint has no canonical-bone counterpart on the target (e.g. a
/// non-humanoid armature/root joint, which `HumanoidMap` cannot map),
/// the root lock/delta fall back to the pre-3b target behaviour as a
/// pair: lock and delta both use `root_joint_index(target, target_clip)`
/// and the target clip, while the pose itself stays retargeted.
pub fn apply_clip_to_locals_retargeted(
    source_asset: &ModelAsset,
    clip: &AnimationClip,
    target_asset: &ModelAsset,
    time_s: f32,
    target_locals: &mut [Mat4],
) -> bool {
    let source_map = HumanoidMap::resolve_asset(source_asset);
    let target_map = HumanoidMap::resolve_asset(target_asset);
    let source_count = source_asset.joint_parents.len().min(MAX_JOINTS);
    let valid = retarget_gate(
        &source_map,
        &target_map,
        source_asset,
        target_asset,
        target_locals.len(),
    );
    if !valid {
        apply_clip_to_locals(clip, time_s, target_locals);
        return false;
    }

    let mut source_locals = source_asset.bind_local[..source_count].to_vec();
    apply_clip_to_locals(clip, time_s, &mut source_locals);

    let height_ratio = match (
        humanoid_bind_height_y(source_asset, &source_map),
        humanoid_bind_height_y(target_asset, &target_map),
    ) {
        (Some(source_y), Some(target_y))
            if source_y > 1e-6
                && target_y > 1e-6
                && source_y.is_finite()
                && target_y.is_finite() =>
        {
            target_y / source_y
        }
        _ => 1.0,
    };

    for bone in HumanoidBone::ALL {
        let (Some(source_joint), Some(target_joint)) = (source_map.get(bone), target_map.get(bone))
        else {
            continue;
        };
        let (source_scale, source_rot, source_translation) =
            source_locals[source_joint].to_scale_rotation_translation();
        let (bind_source_scale, bind_source_rot, bind_source_translation) =
            source_asset.bind_local[source_joint].to_scale_rotation_translation();
        let (bind_target_scale, bind_target_rot, bind_target_translation) =
            target_asset.bind_local[target_joint].to_scale_rotation_translation();

        let rotation = (bind_target_rot * bind_source_rot.inverse() * source_rot).normalize();
        let scale_component = |anim: f32, bind_source: f32, bind_target: f32| {
            if bind_source.abs() > 1e-6 {
                bind_target * anim / bind_source
            } else {
                bind_target
            }
        };
        let scale = Vec3::new(
            scale_component(source_scale.x, bind_source_scale.x, bind_target_scale.x),
            scale_component(source_scale.y, bind_source_scale.y, bind_target_scale.y),
            scale_component(source_scale.z, bind_source_scale.z, bind_target_scale.z),
        );
        let translation = if bone == HumanoidBone::Hips {
            bind_target_translation + (source_translation - bind_source_translation) * height_ratio
        } else {
            bind_target_translation
        };
        target_locals[target_joint] =
            Mat4::from_scale_rotation_translation(scale, rotation, translation);
    }
    true
}

/// Joint globals of `target_asset` playing `clip` authored on
/// `source_asset`, with bind compensation (see
/// [`apply_clip_to_locals_retargeted`]). Falls back to the exact legacy
/// behavior of [`asset_joint_globals_with_clip`] when the humanoid map is
/// incomplete on either side.
pub fn asset_joint_globals_with_clip_retargeted(
    source_asset: &ModelAsset,
    clip: Option<&AnimationClip>,
    time_s: f32,
    target_asset: &ModelAsset,
) -> Vec<Mat4> {
    let joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
    let mut locals = target_asset.bind_local[..joint_count].to_vec();
    if let Some(clip) = clip {
        apply_clip_to_locals_retargeted(source_asset, clip, target_asset, time_s, &mut locals);
    }
    asset_joint_globals_with_locals(target_asset, &locals)
}

/// Clip chosen for one playback of a binding: the effective clip to apply
/// plus the source rig to retarget it from (`Some` only on the retargeted
/// path). `target_clip` is the target asset's own clip for the selected
/// name (by `ActiveModelClip::clip_name`; see the normalization in
/// [`effective_clip`]) when the target has one; it is kept for the
/// unmapped-root legacy fallback and because on the legacy path it *is*
/// `clip`. `None` only on the source-only path: the name exists solely in
/// the source asset and passed the retarget gate, so there is no target
/// clip to fall back to (lock/delta degrade to no root motion instead of
/// legacy-applying source-space indices on the target rig).
struct EffectiveClip<'a> {
    clip: &'a AnimationClip,
    target_clip: Option<&'a AnimationClip>,
    source: Option<&'a ModelAsset>,
}

/// Resolve which clip actually plays for a binding whose target-side
/// selection is `target_clip`.
///
/// Precondition (debug-only, see the `debug_assert!` below): a clip with
/// `target_clip`'s name exists in `target_asset.clips`. Membership is
/// checked by name, not pointer identity — zero cost in release, and the
/// homonym lookup is what the unmapped-root fallback actually needs.
///
/// The returned `target_clip` is always the target asset's own clip for
/// that name: if the caller hands in the homonymous *source* clip by
/// mistake, it is normalized back to the target reference here, so the
/// legacy lock fallback can never read source-space channel indices
/// against target joints. Callers that start from the target selection
/// (every production path) pass that very reference, so normalization is
/// the identity there.
///
/// Retargeted path — only when *every* condition holds: a source asset is
/// present, [`retarget_gate`] passes for the pair (both maps retargetable,
/// neither rig `bind_pose_from_ibm`, resolved joints in bounds), and the
/// source asset holds a clip with the *same name* as `target_clip`. Then
/// `clip` is that source clip and `source` is `Some(source_asset)`.
///
/// Every other case — no source, gate failure, or no homonymous source
/// clip — is the exact legacy selection: `clip == target_clip` and
/// `source == None`, even when the binding carries a source asset, so
/// downstream application never mixes a source clip with a legacy pose
/// (or vice versa). With no source at all this returns the identical
/// references the pre-3b code used, preserving its behaviour bit-for-bit.
///
/// Phase 3c notes: this rebuilds two `HumanoidMap::resolve_asset` per
/// call and is invoked several times per entity/frame (`update_skinned_animations`,
/// `write_joint_matrices_all_parts`, `_for_entity` for sockets/picking,
/// root motion) — acceptable today, same order as the phase‑1 resolution
/// each retarget already paid; cache the maps on `ModelAsset` if
/// populating `source_asset` generalizes. Playback selection still
/// validates against the *target* asset's clips (`play_model_clip` and
/// the first lookup in `update_skinned_animations`), so a clip existing
/// only in the source is not eligible yet: the UI must list source
/// clips (or the name intersection) and that validation must accept
/// source homonyms.
fn effective_clip<'a>(
    source_asset: Option<&'a ModelAsset>,
    target_asset: &'a ModelAsset,
    target_clip: &'a AnimationClip,
) -> EffectiveClip<'a> {
    if let Some(effective) = effective_clip_by_name(source_asset, target_asset, &target_clip.name) {
        return effective;
    }
    // Sin clip con ese nombre ni en el target ni (bajo gate) en la fuente:
    // el llamador entregó la selección del target fuera del asset (los
    // tests de retarget lo hacen con rigs sintéticos). Se conserva el
    // fallback histórico: ese mismo clip como legado exacto.
    EffectiveClip {
        clip: target_clip,
        target_clip: Some(target_clip),
        source: None,
    }
}

/// Resolve the effective clip for a playback selected *by name*
///
/// Retargeted path — only when every condition holds: a source asset is
/// present, [`retarget_gate`] passes for the pair, and the source asset
/// holds a clip with that name. Then `clip` is that source clip and
/// `source` is `Some(source_asset)`; `target_clip` is the target's own
/// clip of the same name when it exists (`None` for source-only names).
///
/// Legacy path: no source, gate failure, or no source clip with that name
/// — but the target does hold one, so `clip == target_clip` (the target
/// reference) and `source == None`, the exact pre-existing selection.
///
/// `None` overall when neither asset holds the name under a passing path:
/// callers treat that as "not playable" (bind pose / no root motion), never
/// as a license to legacy-apply a source-space clip on the target rig.
fn effective_clip_by_name<'a>(
    source_asset: Option<&'a ModelAsset>,
    target_asset: &'a ModelAsset,
    clip_name: &str,
) -> Option<EffectiveClip<'a>> {
    let target_clip = target_asset.clips.iter().find(|c| c.name == clip_name);
    if let Some(source) = source_asset {
        let source_map = HumanoidMap::resolve_asset(source);
        let target_map = HumanoidMap::resolve_asset(target_asset);
        let target_joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
        if retarget_gate(
            &source_map,
            &target_map,
            source,
            target_asset,
            target_joint_count,
        ) && let Some(source_clip) = source.clips.iter().find(|c| c.name == clip_name)
        {
            return Some(EffectiveClip {
                clip: source_clip,
                target_clip,
                source: Some(source),
            });
        }
    }
    target_clip.map(|clip| EffectiveClip {
        clip,
        target_clip: Some(clip),
        source: None,
    })
}

/// Apply `clip` to `target_locals`: retargeted from `source_asset` when one
/// is present, exact legacy ([`apply_clip_to_locals`]) when it is `None`.
///
/// Returns whether the retarget actually ran. This is a direct primitive:
/// when `source_asset` is `Some`, `clip` is assumed authored on that source
/// rig. Callers that start from a target-side selection
/// (`update_skinned_animations`, `write_joint_matrices_all_parts`,
/// [`State::asset_joint_globals_with_clip_for_entity`]) first resolve it
/// through [`effective_clip`], which takes the homonymous source clip (or
/// downgrades the binding source to `None` for an exact legacy playback,
/// so no source clip is ever legacy-applied onto target locals). When a
/// source is present but either rig is not retargetable or is
/// `bind_pose_from_ibm`, [`apply_clip_to_locals_retargeted`] itself falls
/// back to the exact legacy application and returns `false`, so every
/// non-retarget case is bit-identical to the legacy path by construction.
/// Partial maps are intentional:
/// `HumanoidMap::is_retargetable` (`model_asset/humanoid.rs`,
/// `REQUIRED_FOR_RETARGET`) only requires the core bones — optional ones
/// (`Chest`/`Neck`/`Shoulder*`/`Hand*`/`Toes*`) absent on either side simply
/// stay in the target bind pose.
fn apply_clip_to_locals_selected(
    source_asset: Option<&ModelAsset>,
    clip: &AnimationClip,
    target_asset: &ModelAsset,
    time_s: f32,
    target_locals: &mut [Mat4],
) -> bool {
    match source_asset {
        Some(source) => {
            apply_clip_to_locals_retargeted(source, clip, target_asset, time_s, target_locals)
        }
        None => {
            apply_clip_to_locals(clip, time_s, target_locals);
            false
        }
    }
}

/// Joint globals of `target_asset` playing `clip`, selecting the retargeted
/// path when `source_asset` is `Some` and the exact legacy
/// [`asset_joint_globals_with_clip`] when it is `None`. With `clip == None`
/// both paths degenerate to the target bind pose. Direct contract: when
/// `source_asset` is `Some`, `clip` is assumed authored on the source rig.
/// Sockets/bone picking enter through
/// [`State::asset_joint_globals_with_clip_for_entity`], which first
/// resolves the target-selected clip through [`effective_clip`] (homonymous
/// source clip under the retarget gate, exact legacy otherwise) and only
/// then delegates here. Either way this reproduces the retarget selection
/// of the GPU path, not its final pose bit-for-bit, since
/// `write_joint_matrices_all_parts` also applies the root planar lock and
/// bone physics after selecting locals.
pub fn asset_joint_globals_with_clip_selected(
    source_asset: Option<&ModelAsset>,
    clip: Option<&AnimationClip>,
    time_s: f32,
    target_asset: &ModelAsset,
) -> Vec<Mat4> {
    match source_asset {
        Some(source) => {
            asset_joint_globals_with_clip_retargeted(source, clip, time_s, target_asset)
        }
        None => asset_joint_globals_with_clip(target_asset, clip, time_s),
    }
}

fn asset_joint_globals_with_locals(asset: &ModelAsset, locals: &[Mat4]) -> Vec<Mat4> {
    if asset.bind_pose_from_ibm && !asset.joint_gltf_nodes.is_empty() {
        return gltf_bind_globals_from_ibm(&asset.inverse_bind, &asset.bind_local, locals);
    }
    if !asset.joint_gltf_nodes.is_empty() {
        compute_gltf_joint_worlds(
            &asset.joint_gltf_nodes[..locals.len()],
            locals,
            &asset.gltf_scene_parents,
            &asset.gltf_bind_node_local,
        )
    } else {
        compute_joint_globals(
            &asset.joint_parents[..locals.len()],
            locals,
            &asset.joint_prefix_world[..locals.len()],
        )
    }
}

/// Resuelve globals aunque los padres estén después en el array (ancestros añadidos al final).
fn compute_joint_globals(
    joint_parents: &[Option<usize>],
    locals: &[Mat4],
    prefix_world: &[Mat4],
) -> Vec<Mat4> {
    let n = locals
        .len()
        .min(joint_parents.len())
        .min(prefix_world.len());
    let mut global = vec![Mat4::IDENTITY; n];
    let mut done = vec![false; n];
    let mut remaining = n;
    while remaining > 0 {
        let mut progressed = false;
        for ji in 0..n {
            if done[ji] {
                continue;
            }
            match joint_parents[ji] {
                None => {
                    global[ji] = prefix_world[ji] * locals[ji];
                    done[ji] = true;
                    progressed = true;
                    remaining -= 1;
                }
                Some(p) if p < n && done[p] => {
                    global[ji] = global[p] * locals[ji];
                    done[ji] = true;
                    progressed = true;
                    remaining -= 1;
                }
                _ => {}
            }
        }
        if !progressed {
            for ji in 0..n {
                if !done[ji] {
                    global[ji] = prefix_world[ji] * locals[ji];
                    done[ji] = true;
                }
            }
            break;
        }
    }
    global
}

fn apply_clip_to_locals(clip: &AnimationClip, time_s: f32, locals: &mut [Mat4]) {
    let channels_by_joint: HashMap<usize, Vec<&AnimChannel>> =
        clip.channels.iter().fold(HashMap::new(), |mut m, ch| {
            m.entry(ch.joint_index).or_default().push(ch);
            m
        });

    for (ji, channels) in channels_by_joint {
        if ji >= locals.len() {
            continue;
        }
        let mut translation = Vec3::ZERO;
        let mut rotation = Quat::IDENTITY;
        let mut scale = Vec3::ONE;
        let mut has_t = false;
        let mut has_r = false;
        let mut has_s = false;

        for ch in channels {
            match ch.property {
                AnimProperty::Translation => {
                    if let Some(v) = sample_translation(&ch.keyframes, time_s) {
                        translation = v;
                        has_t = true;
                    }
                }
                AnimProperty::Rotation => {
                    if let Some(q) = sample_rotation(&ch.keyframes, time_s) {
                        rotation = q;
                        has_r = true;
                    }
                }
                AnimProperty::Scale => {
                    if let Some(v) = sample_scale(&ch.keyframes, time_s) {
                        scale = v;
                        has_s = true;
                    }
                }
            }
        }

        let (base_s, base_r, base_t) = locals[ji].to_scale_rotation_translation();
        let t = if has_t { translation } else { base_t };
        let r = if has_r { rotation } else { base_r };
        let s = if has_s { scale } else { base_s };
        locals[ji] = Mat4::from_scale_rotation_translation(s, r, t);
    }
}

fn sample_translation(keys: &[AnimKeyframe], t: f32) -> Option<Vec3> {
    let (a, b, alpha) = find_keyframe_pair(keys, t)?;
    let va = Vec3::from(a.translation?);
    let vb = Vec3::from(b.translation?);
    Some(va.lerp(vb, alpha))
}

fn sample_scale(keys: &[AnimKeyframe], t: f32) -> Option<Vec3> {
    let (a, b, alpha) = find_keyframe_pair(keys, t)?;
    let va = Vec3::from(a.scale?);
    let vb = Vec3::from(b.scale?);
    Some(va.lerp(vb, alpha))
}

fn sample_rotation(keys: &[AnimKeyframe], t: f32) -> Option<Quat> {
    let (a, b, alpha) = find_keyframe_pair(keys, t)?;
    let qa = Quat::from_array(a.rotation?);
    let qb = Quat::from_array(b.rotation?);
    Some(qa.slerp(qb, alpha))
}

fn find_keyframe_pair(
    keys: &[AnimKeyframe],
    t: f32,
) -> Option<(&AnimKeyframe, &AnimKeyframe, f32)> {
    if keys.is_empty() {
        return None;
    }
    if keys.len() == 1 {
        return Some((&keys[0], &keys[0], 0.0));
    }
    if t <= keys[0].time {
        return Some((&keys[0], &keys[0], 0.0));
    }
    for w in keys.windows(2) {
        if t >= w[0].time && t <= w[1].time {
            let span = (w[1].time - w[0].time).max(1e-6);
            let alpha = (t - w[0].time) / span;
            return Some((&w[0], &w[1], alpha));
        }
    }
    let last = keys.len() - 1;
    Some((&keys[last], &keys[last], 0.0))
}

fn clip_has_translation(clip: &AnimationClip, joint: usize) -> bool {
    clip.channels
        .iter()
        .any(|ch| ch.joint_index == joint && matches!(ch.property, AnimProperty::Translation))
}

fn clip_has_tr(clip: &AnimationClip, joint: usize) -> bool {
    clip.channels.iter().any(|ch| {
        ch.joint_index == joint
            && matches!(
                ch.property,
                AnimProperty::Translation | AnimProperty::Rotation
            )
    })
}

fn joint_locomotion_kind(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower.contains("hips") || lower.contains("pelvis") {
        0
    } else if lower.contains("root") {
        1
    } else {
        2
    }
}

/// Joint que gobierna el desplazamiento del clip.
///
/// Prioridad: Hips/Pelvis con traslación (aunque sea hijo de Armature), luego
/// `root`, luego el más alto con canal de traslación. El Armature de rigs de
/// terceros suele ser más superficial y no debe ganar a Hips.
fn root_joint_index(asset: &ModelAsset, clip: &AnimationClip) -> Option<usize> {
    let depth = |mut ji: usize| -> usize {
        let mut d = 0;
        while let Some(parent) = asset.joint_parents.get(ji).copied().flatten() {
            if parent == ji {
                break;
            }
            ji = parent;
            d += 1;
        }
        d
    };

    let mut best: Option<(u8, u8, usize, usize)> = None;
    for ji in 0..asset.joint_parents.len().min(MAX_JOINTS) {
        let has_t = clip_has_translation(clip, ji);
        if !has_t && !clip_has_tr(clip, ji) {
            continue;
        }
        let name = asset.joint_names.get(ji).map(String::as_str).unwrap_or("");
        let kind = joint_locomotion_kind(name);
        // Sin traslación no puede mover al personaje: va después de cualquier T.
        let translation_rank = if has_t { 0 } else { 1 };
        let score = (translation_rank, kind, depth(ji), ji);
        if best.is_none_or(|b| score < b) {
            best = Some(score);
        }
    }
    best.map(|(_, _, _, ji)| ji)
}

/// Deja el XZ del hueso de locomoción en la pose bind: el clip no arrastra
/// la malla. El check de root motion aplica ese XZ al transform de la entidad.
fn lock_root_planar_translation(locals: &mut [Mat4], asset: &ModelAsset, joint: usize) {
    let Some(local) = locals.get_mut(joint) else {
        return;
    };
    let Some(bind) = asset.bind_local.get(joint) else {
        return;
    };
    let (scale, rotation, translation) = local.to_scale_rotation_translation();
    let bind_t = bind.to_scale_rotation_translation().2;
    *local = Mat4::from_scale_rotation_translation(
        scale,
        rotation,
        Vec3::new(bind_t.x, translation.y, bind_t.z),
    );
}

/// Target-rig index of the locomotion root of `source_clip`, resolved in
/// source space (`root_joint_index(source, source_clip)`) and mapped onto
/// the target rig through `HumanoidMap`: the canonical bone that owns the
/// source root joint selects the target joint (source `Hips` -> target
/// `Hips` by construction of the map, whatever index each rig gives it).
///
/// Returns `None` — no *retargeted* root motion — when the source root
/// joint is not the resolved joint of any canonical bone (e.g. a
/// non-humanoid armature/`root` joint above `Hips`, which the map cannot
/// name), or when the target rig has no joint for that bone (only
/// possible for optional bones: the retarget gate already requires every
/// required bone on both rigs), or when the mapped index falls outside
/// the target locals. Callers pair that `None` with the legacy target
/// root lock/delta (see [`lock_root_planar_translation_selected`] and
/// [`root_motion_delta_selected`]).
fn mapped_target_root_joint(
    source_asset: &ModelAsset,
    source_clip: &AnimationClip,
    target_asset: &ModelAsset,
) -> Option<usize> {
    let source_root = root_joint_index(source_asset, source_clip)?;
    let source_map = HumanoidMap::resolve_asset(source_asset);
    let target_map = HumanoidMap::resolve_asset(target_asset);
    let bone = HumanoidBone::ALL
        .iter()
        .find(|bone| source_map.get(**bone) == Some(source_root))?;
    let target_joint = target_map.get(*bone)?;
    let target_joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
    (target_joint < target_joint_count && target_joint < target_asset.bind_local.len())
        .then_some(target_joint)
}

/// Planar root lock for the effective clip: on the retargeted path it pins
/// the target joint mapped from the source-space root (see
/// [`mapped_target_root_joint`]); when there is no retarget — or the
/// source root does not map — it is the exact pre-3b lock
/// (`root_joint_index(target, target_clip)` on the target locals).
/// Lock and delta share this fallback decision so they always act on the
/// same joint/clip pair.
fn lock_root_planar_translation_selected(
    locals: &mut [Mat4],
    target_asset: &ModelAsset,
    effective: &EffectiveClip,
) {
    if let Some(source) = effective.source
        && let Some(mapped) = mapped_target_root_joint(source, effective.clip, target_asset)
    {
        lock_root_planar_translation(locals, target_asset, mapped);
        return;
    }
    if let Some(target_clip) = effective.target_clip
        && let Some(root) = root_joint_index(target_asset, target_clip)
    {
        lock_root_planar_translation(locals, target_asset, root);
    }
}

fn apply_clip_root_motion_to_entity(
    state: &mut State,
    id: EntityId,
    asset: &ModelAsset,
    source_asset: Option<&ModelAsset>,
    clip_name: &str,
    from_t: f32,
    dt: f32,
    loop_: bool,
) {
    if dt <= 0.0 {
        return;
    }
    // Effective duration: the source clip's under an active retarget, the
    // target clip's otherwise (exact legacy clamp). A name held by neither
    // asset (or only by a source whose gate fails) has no root motion.
    let Some(effective) = effective_clip_by_name(source_asset, asset, clip_name) else {
        return;
    };
    let duration_s = effective.clip.duration_s;
    let from = from_t.min(duration_s);
    let mut to = from + dt;
    if to > duration_s {
        if loop_ {
            return;
        }
        to = duration_s;
    }
    let Some((delta, _)) =
        root_motion_delta_selected_by_name(source_asset, asset, clip_name, from, to)
    else {
        return;
    };
    let planar = Vec3::new(delta.x, 0.0, delta.z);
    if planar.length_squared() <= 1e-10 {
        return;
    }
    let Some(transform) = state.world.get_mut::<Transform>(id) else {
        return;
    };
    let scaled = Vec3::new(
        planar.x * transform.scale.x,
        0.0,
        planar.z * transform.scale.z,
    );
    transform.position += transform.rotation * scaled;
}

/// Matriz del joint raíz en el espacio normalizado del modelo (mismo `norm`
/// que usa el skinning), para que el delta sea comparable con el render.
fn root_joint_matrix(
    asset: &ModelAsset,
    clip: &AnimationClip,
    ji: usize,
    time_s: f32,
) -> Option<Mat4> {
    let joint_count = asset.joint_parents.len().min(MAX_JOINTS);
    let mut locals = asset.bind_local[..joint_count].to_vec();
    apply_clip_to_locals(clip, time_s, &mut locals);
    let globals = asset_joint_globals_with_locals(asset, &locals);
    let global = *globals.get(ji)?;
    let norm = asset.mesh_normalize;
    Some(norm * global * norm.inverse())
}

/// Delta de posición y rotación del hueso raíz entre dos instantes del clip.
pub fn root_motion_delta(
    asset: &ModelAsset,
    clip: &AnimationClip,
    from_t: f32,
    to_t: f32,
) -> Option<(Vec3, Quat)> {
    let ji = root_joint_index(asset, clip)?;
    let before = root_joint_matrix(asset, clip, ji, from_t)?;
    let after = root_joint_matrix(asset, clip, ji, to_t)?;
    let delta = after * before.inverse();
    let (_, rotation, translation) = delta.to_scale_rotation_translation();
    Some((translation, rotation))
}

/// Retargeted counterpart of [`root_joint_matrix`] on the target rig:
/// locals built by retargeting `source_clip` from `source_asset` onto
/// `target_asset`, global of the (already mapped) `target_joint`, in the
/// target's normalized space — the same space the skinning render uses,
/// so the delta stays comparable with the render exactly as the legacy
/// [`root_joint_matrix`] guarantees for a single rig.
fn root_joint_matrix_retargeted(
    source_asset: &ModelAsset,
    source_clip: &AnimationClip,
    target_asset: &ModelAsset,
    target_joint: usize,
    time_s: f32,
) -> Option<Mat4> {
    let joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
    let mut locals = target_asset.bind_local[..joint_count].to_vec();
    if !apply_clip_to_locals_retargeted(
        source_asset,
        source_clip,
        target_asset,
        time_s,
        &mut locals,
    ) {
        return None;
    }
    let globals = asset_joint_globals_with_locals(target_asset, &locals);
    let global = *globals.get(target_joint)?;
    let norm = target_asset.mesh_normalize;
    Some(norm * global * norm.inverse())
}

/// Root-motion delta for a target-side clip selection, applying phase 3b
/// clip/root resolution: under an active retarget (see [`effective_clip`])
/// the locomotion root is resolved on the *source* asset/clip, mapped onto
/// the target rig via [`mapped_target_root_joint`], and the delta is
/// measured between the retargeted target poses at that joint. In every
/// other case — no source, gate failure (non-retargetable map or either
/// rig `bind_pose_from_ibm`), no homonymous source clip, or a source root
/// with no mapped target counterpart — this is exactly the legacy
/// [`root_motion_delta`] on the target asset/clip, paired with the legacy
/// lock in [`lock_root_planar_translation_selected`].
///
/// Height scaling: when the mapped root is `Hips` (the locomotion root
/// `root_joint_index` prefers), its retargeted local translation already
/// carries the bind-height ratio (`target_height_y / source_height_y`)
/// exactly once, inside [`apply_clip_to_locals_retargeted`]; the delta
/// between two retargeted frames therefore inherits that scaled stride
/// (`(anim_to - anim_from) * ratio` in local space) and is measured in the
/// target's normalized space. No second ratio is applied here — doing so
/// would double-scale and would mix the source rig's normalized space
/// into a delta that must stay comparable with the target render.
#[cfg(test)]
fn root_motion_delta_selected(
    source_asset: Option<&ModelAsset>,
    target_asset: &ModelAsset,
    target_clip: &AnimationClip,
    from_t: f32,
    to_t: f32,
) -> Option<(Vec3, Quat)> {
    if let Some(delta) = root_motion_delta_selected_by_name(
        source_asset,
        target_asset,
        &target_clip.name,
        from_t,
        to_t,
    ) {
        return Some(delta);
    }
    // Sin clip del target con ese nombre no hay legado que aplicar: el
    // nombre solo-en-origen sin raíz mapeable ya devolvió `None` arriba.
    let has_target_clip = target_asset
        .clips
        .iter()
        .any(|c| c.name == target_clip.name);
    if has_target_clip {
        root_motion_delta(target_asset, target_clip, from_t, to_t)
    } else {
        None
    }
}

/// Como [`root_motion_delta_selected`] pero seleccionando por nombre: cubre
/// clips que solo existen en la fuente de retarget (sin clip del target no
/// hay fallback legacy posible; si la raíz de la fuente no mapea, `None`).
fn root_motion_delta_selected_by_name(
    source_asset: Option<&ModelAsset>,
    target_asset: &ModelAsset,
    clip_name: &str,
    from_t: f32,
    to_t: f32,
) -> Option<(Vec3, Quat)> {
    let effective = effective_clip_by_name(source_asset, target_asset, clip_name)?;
    if let Some(source) = effective.source
        && let Some(mapped) = mapped_target_root_joint(source, effective.clip, target_asset)
    {
        let before =
            root_joint_matrix_retargeted(source, effective.clip, target_asset, mapped, from_t)?;
        let after =
            root_joint_matrix_retargeted(source, effective.clip, target_asset, mapped, to_t)?;
        let delta = after * before.inverse();
        let (_, rotation, translation) = delta.to_scale_rotation_translation();
        return Some((translation, rotation));
    }
    let target_clip = effective.target_clip?;
    root_motion_delta(target_asset, target_clip, from_t, to_t)
}

#[cfg(test)]
pub mod root_motion_tests {
    use super::*;
    use std::collections::HashMap;

    fn test_asset() -> ModelAsset {
        ModelAsset {
            path: String::new(),
            joint_parents: vec![None],
            inverse_bind: vec![Mat4::IDENTITY.to_cols_array_2d()],
            bind_local: vec![Mat4::IDENTITY],
            joint_prefix_world: vec![Mat4::IDENTITY],
            joint_names: vec!["root".to_string()],
            parts: Vec::new(),
            clips: Vec::new(),
            mesh_normalize: Mat4::IDENTITY,
            facing_forward_xz: glam::Vec2::X,
            joint_gltf_nodes: Vec::new(),
            gltf_scene_parents: HashMap::new(),
            gltf_bind_node_local: HashMap::new(),
            bind_pose_from_ibm: false,
        }
    }

    fn translation_clip() -> AnimationClip {
        AnimationClip {
            name: "walk".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![AnimChannel {
                joint_index: 0,
                property: AnimProperty::Translation,
                keyframes: vec![
                    AnimKeyframe {
                        time: 0.0,
                        translation: Some([0.0, 0.0, 0.0]),
                        rotation: None,
                        scale: None,
                    },
                    AnimKeyframe {
                        time: 1.0,
                        translation: Some([2.0, 0.0, 0.0]),
                        rotation: None,
                        scale: None,
                    },
                ],
            }],
        }
    }

    #[test]
    fn root_motion_devuelve_desplazamiento_interpolado() {
        let asset = test_asset();
        let clip = translation_clip();
        let (delta, rotation) = root_motion_delta(&asset, &clip, 0.0, 0.5).unwrap();
        assert!((delta.x - 1.0).abs() < 1e-5, "delta = {delta:?}");
        assert!(delta.y.abs() < 1e-5 && delta.z.abs() < 1e-5);
        assert!((rotation.w - 1.0).abs() < 1e-5);
    }

    #[test]
    fn root_motion_sin_canal_de_traslacion_es_neutro() {
        let asset = test_asset();
        let clip = AnimationClip {
            channels: Vec::new(),
            ..translation_clip()
        };
        assert!(root_motion_delta(&asset, &clip, 0.0, 0.5).is_none());
    }

    #[test]
    fn root_joint_ignora_joints_sin_canales_y_prefiere_root_en_empate() {
        let mut asset = test_asset();
        asset.joint_parents = vec![None, None, None];
        asset.inverse_bind = vec![Mat4::IDENTITY.to_cols_array_2d(); 3];
        asset.bind_local = vec![Mat4::IDENTITY; 3];
        asset.joint_prefix_world = vec![Mat4::IDENTITY; 3];
        asset.joint_names = vec!["Hips".into(), "root".into(), "otro".into()];
        let mut clip = translation_clip();
        clip.channels[0].joint_index = 1;
        assert_eq!(root_joint_index(&asset, &clip), Some(1));

        clip.channels.push(AnimChannel {
            joint_index: 0,
            property: AnimProperty::Rotation,
            keyframes: vec![AnimKeyframe {
                time: 0.0,
                translation: None,
                rotation: Some([0.0, 0.0, 0.0, 1.0]),
                scale: None,
            }],
        });
        assert_eq!(root_joint_index(&asset, &clip), Some(1));
    }

    #[test]
    fn root_joint_prefiere_hips_aunque_armature_sea_mas_alto() {
        let mut asset = test_asset();
        asset.joint_parents = vec![None, Some(0)];
        asset.inverse_bind = vec![Mat4::IDENTITY.to_cols_array_2d(); 2];
        asset.bind_local = vec![Mat4::IDENTITY; 2];
        asset.joint_prefix_world = vec![Mat4::IDENTITY; 2];
        asset.joint_names = vec!["RaptorArmature".into(), "Hips".into()];
        let mut clip = translation_clip();
        clip.channels[0].joint_index = 1;
        clip.channels.push(AnimChannel {
            joint_index: 0,
            property: AnimProperty::Translation,
            keyframes: clip.channels[0].keyframes.clone(),
        });
        assert_eq!(root_joint_index(&asset, &clip), Some(1));
    }
}

#[cfg(test)]
mod humanoid_retarget_tests {
    use super::*;
    use std::collections::HashMap;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    // Joint positions shared by the source/target test rigs below:
    // 0 Hips, 1 Spine, 2 Chest, 3 Head, 4/5 UpperArm L/R,
    // 6/7 LowerArm L/R, 8/9 UpperLeg L/R, 10/11 LowerLeg L/R, 12/13 Foot L/R.
    const JOINTS: usize = 14;
    const HIPS: usize = 0;
    const SPINE: usize = 1;
    const HEAD: usize = 3;
    const UPPER_ARM_L: usize = 4;
    const LOWER_ARM_L: usize = 6;
    const LOWER_LEG_L: usize = 10;

    fn source_names() -> [&'static str; JOINTS] {
        [
            "mixamorig:Hips",
            "mixamorig:Spine",
            "mixamorig:Spine2",
            "mixamorig:Head",
            "mixamorig:LeftArm",
            "mixamorig:RightArm",
            "mixamorig:LeftForeArm",
            "mixamorig:RightForeArm",
            "mixamorig:LeftUpLeg",
            "mixamorig:RightUpLeg",
            "mixamorig:LeftLeg",
            "mixamorig:RightLeg",
            "mixamorig:LeftFoot",
            "mixamorig:RightFoot",
        ]
    }

    fn target_names() -> [&'static str; JOINTS] {
        [
            "Hips",
            "Spine",
            "Chest",
            "Head",
            "LeftUpperArm",
            "RightUpperArm",
            "LeftLowerArm",
            "RightLowerArm",
            "LeftUpperLeg",
            "RightUpperLeg",
            "LeftLowerLeg",
            "RightLowerLeg",
            "LeftFoot",
            "RightFoot",
        ]
    }

    fn test_asset(names: &[&str], bind_local: Vec<Mat4>) -> ModelAsset {
        ModelAsset {
            path: String::new(),
            joint_parents: vec![None; names.len()],
            inverse_bind: vec![Mat4::IDENTITY.to_cols_array_2d(); names.len()],
            bind_local,
            joint_prefix_world: vec![Mat4::IDENTITY; names.len()],
            joint_names: names.iter().map(|n| n.to_string()).collect(),
            parts: Vec::new(),
            clips: Vec::new(),
            mesh_normalize: Mat4::IDENTITY,
            facing_forward_xz: glam::Vec2::X,
            joint_gltf_nodes: Vec::new(),
            gltf_scene_parents: HashMap::new(),
            gltf_bind_node_local: HashMap::new(),
            bind_pose_from_ibm: false,
        }
    }

    fn rotation_channel(joint_index: usize, rotation: Quat) -> AnimChannel {
        let key = |time: f32| AnimKeyframe {
            time,
            translation: None,
            rotation: Some([rotation.x, rotation.y, rotation.z, rotation.w]),
            scale: None,
        };
        AnimChannel {
            joint_index,
            property: AnimProperty::Rotation,
            keyframes: vec![key(0.0), key(1.0)],
        }
    }

    fn translation_channel(joint_index: usize, translation: [f32; 3]) -> AnimChannel {
        let key = |time: f32| AnimKeyframe {
            time,
            translation: Some(translation),
            rotation: None,
            scale: None,
        };
        AnimChannel {
            joint_index,
            property: AnimProperty::Translation,
            keyframes: vec![key(0.0), key(1.0)],
        }
    }

    fn moving_translation_channel(joint_index: usize, from: [f32; 3], to: [f32; 3]) -> AnimChannel {
        let key = |time: f32, translation: [f32; 3]| AnimKeyframe {
            time,
            translation: Some(translation),
            rotation: None,
            scale: None,
        };
        AnimChannel {
            joint_index,
            property: AnimProperty::Translation,
            keyframes: vec![key(0.0, from), key(1.0, to)],
        }
    }

    fn assert_matrices_close(actual: &[Mat4], expected: &[Mat4]) {
        assert_eq!(actual.len(), expected.len());
        for (index, (a, b)) in actual.iter().zip(expected.iter()).enumerate() {
            let (ac, bc) = (a.to_cols_array_2d(), b.to_cols_array_2d());
            for col in 0..4 {
                for row in 0..4 {
                    assert!(
                        (ac[col][row] - bc[col][row]).abs() < 1e-5,
                        "joint {index} entry [{col}][{row}]: {} vs {}",
                        ac[col][row],
                        bc[col][row]
                    );
                }
            }
        }
    }

    fn assert_vec_close(actual: Vec3, expected: Vec3) {
        assert!(
            (actual - expected).length() < 1e-5,
            "{actual:?} vs {expected:?}"
        );
    }

    #[test]
    fn retarget_identity_same_rig_matches_original_animation() {
        let mut bind = vec![Mat4::IDENTITY; JOINTS];
        bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
            Vec3::new(0.25, 0.0, 0.0),
        );
        bind[LOWER_LEG_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::X, PI / 6.0),
            Vec3::new(0.0, -0.4, 0.0),
        );
        let asset = test_asset(&source_names(), bind.clone());
        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                translation_channel(HIPS, [0.1, 1.02, 0.05]),
                rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
                rotation_channel(LOWER_LEG_L, Quat::from_axis_angle(Vec3::Y, FRAC_PI_4)),
            ],
        };

        let mut expected = bind.clone();
        apply_clip_to_locals(&clip, 0.0, &mut expected);
        let mut actual = bind;
        assert!(apply_clip_to_locals_retargeted(
            &asset,
            &clip,
            &asset,
            0.0,
            &mut actual
        ));
        assert_matrices_close(&actual, &expected);

        let globals = asset_joint_globals_with_clip(&asset, Some(&clip), 0.0);
        let retargeted = asset_joint_globals_with_clip_retargeted(&asset, Some(&clip), 0.0, &asset);
        assert_matrices_close(&retargeted, &globals);
    }

    #[test]
    fn retarget_compensates_bind_rotation_and_scales_hips_by_height() {
        let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
        source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        source_bind[LOWER_ARM_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Y, FRAC_PI_2),
            Vec3::new(0.3, 0.0, 0.0),
        );
        let source = test_asset(&source_names(), source_bind);

        let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
        target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
        target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0));
        target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
            Vec3::new(0.15, 0.0, 0.0),
        );
        target_bind[LOWER_ARM_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            Vec3::new(0.2, 0.0, 0.0),
        );
        let target = test_asset(&target_names(), target_bind.clone());

        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                translation_channel(HIPS, [0.2, 1.1, -0.4]),
                rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
                // Animation equals the source bind pose for this bone.
                rotation_channel(LOWER_ARM_L, Quat::from_axis_angle(Vec3::Y, FRAC_PI_2)),
            ],
        };

        let mut locals = target_bind;
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut locals
        ));

        // UpperArmL: RotZ90 (target bind) * RotX90 (anim; source bind is
        // identity). A naive copy would keep X->X; compensation gives Y.
        let (_, upper_rot, upper_translation) = locals[UPPER_ARM_L].to_scale_rotation_translation();
        assert_vec_close(upper_rot * Vec3::X, Vec3::Y);
        assert_vec_close(upper_rot * Vec3::Y, Vec3::Z);
        assert_vec_close(upper_rot * Vec3::Z, Vec3::X);
        // Non-Hips bones keep the target bind translation.
        assert_vec_close(upper_translation, Vec3::new(0.15, 0.0, 0.0));

        // LowerArmL animated exactly at source bind -> target bind pose.
        let (_, lower_rot, _) = locals[LOWER_ARM_L].to_scale_rotation_translation();
        assert_vec_close(lower_rot * Vec3::Y, Vec3::Z);
        assert_vec_close(lower_rot * Vec3::Z, -Vec3::Y);

        // Hips: target bind + (anim - source bind) * (0.9 / 1.8).
        let (_, _, hips_translation) = locals[HIPS].to_scale_rotation_translation();
        assert_vec_close(hips_translation, Vec3::new(0.1, 0.55, -0.2));
    }

    #[test]
    fn retarget_without_humanoid_map_falls_back_to_legacy_behavior() {
        let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
        target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
            Vec3::new(0.15, 0.0, 0.0),
        );
        let target = test_asset(&target_names(), target_bind.clone());
        let generic_names: Vec<String> = (0..JOINTS).map(|i| format!("bone{i:02}")).collect();
        let generic_name_refs: Vec<&str> = generic_names.iter().map(String::as_str).collect();
        let source = test_asset(&generic_name_refs, vec![Mat4::IDENTITY; JOINTS]);

        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![rotation_channel(
                UPPER_ARM_L,
                Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            )],
        };

        let mut expected = target_bind.clone();
        apply_clip_to_locals(&clip, 0.0, &mut expected);
        let mut actual = target_bind;
        assert!(!apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut actual
        ));
        assert_matrices_close(&actual, &expected);
    }

    #[test]
    fn retarget_bind_pose_from_ibm_falls_back_to_legacy_behavior() {
        // IBM rigs carry TRS ≈ identity in bind_local; the true bind pose
        // lives in the inverse bind matrices, so the local delta must not
        // run even when both humanoid maps fully resolve.
        let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
        source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        let mut source = test_asset(&source_names(), source_bind);
        source.bind_pose_from_ibm = true;

        let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
        target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
            Vec3::new(0.15, 0.0, 0.0),
        );
        let mut target = test_asset(&target_names(), target_bind.clone());
        target.bind_pose_from_ibm = true;
        assert!(HumanoidMap::resolve_asset(&source).is_retargetable());
        assert!(HumanoidMap::resolve_asset(&target).is_retargetable());

        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![rotation_channel(
                UPPER_ARM_L,
                Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            )],
        };

        let mut expected = target_bind.clone();
        apply_clip_to_locals(&clip, 0.0, &mut expected);
        let mut actual = target_bind;
        assert!(!apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut actual
        ));
        assert_matrices_close(&actual, &expected);
    }

    #[test]
    fn retarget_local_delta_in_hierarchy_differs_from_world_delta() {
        // Chain Hips -> Spine -> UpperArmL (real joint_parents, not flat).
        // Source binds: Spine RotX90, UpperArm identity. Target binds:
        // Spine identity, UpperArm RotZ90. The clip sits at identity on
        // both bones (= not the source bind), so per-bone local retarget
        // gives Spine RotX-90 and UpperArm RotZ90, and the UpperArm world
        // rotation is their local product RotX-90 * RotZ90 (X -> -Z).
        // A world-space delta Bt_w * Bs_w^-1 * As_w would give RotZ90 *
        // RotX-90 instead (X -> Y): the parent bind mismatch is not
        // compensated in the child world orientation, as documented.
        let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
        source_bind[SPINE] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            Vec3::new(0.0, 0.2, 0.0),
        );
        source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        let mut source = test_asset(&source_names(), source_bind);
        source.joint_parents[SPINE] = Some(HIPS);
        source.joint_parents[UPPER_ARM_L] = Some(SPINE);

        let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
        target_bind[SPINE] = Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
        target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
            Vec3::new(0.25, 0.0, 0.0),
        );
        let mut target = test_asset(&target_names(), target_bind.clone());
        target.joint_parents[SPINE] = Some(HIPS);
        target.joint_parents[UPPER_ARM_L] = Some(SPINE);

        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                rotation_channel(SPINE, Quat::IDENTITY),
                rotation_channel(UPPER_ARM_L, Quat::IDENTITY),
            ],
        };

        let mut locals = target_bind;
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut locals
        ));
        let (_, spine_rot, _) = locals[SPINE].to_scale_rotation_translation();
        assert_vec_close(spine_rot * Vec3::Y, -Vec3::Z);
        let (_, upper_rot, _) = locals[UPPER_ARM_L].to_scale_rotation_translation();
        assert_vec_close(upper_rot * Vec3::X, Vec3::Y);

        let globals = asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &target);
        let (_, global_upper_rot, _) = globals[UPPER_ARM_L].to_scale_rotation_translation();
        assert_vec_close(global_upper_rot * Vec3::X, -Vec3::Z);
        assert!(
            (global_upper_rot * Vec3::X - Vec3::Y).length() > 0.5,
            "world-space delta would map X to Y; local delta must differ"
        );
    }

    fn test_binding(source_asset: Option<Arc<ModelAsset>>) -> ModelAnimationBinding {
        ModelAnimationBinding {
            asset_path: String::new(),
            part_gpu_indices: Vec::new(),
            part_tex_layers: Vec::new(),
            part_mr_tex_layers: Vec::new(),
            part_ao_tex_layers: Vec::new(),
            part_emissive_tex_layers: Vec::new(),
            part_normal_tex_layers: Vec::new(),
            tex_layer: u32::MAX,
            source_model_id: None,
            source_asset,
        }
    }

    fn selected_test_rigs() -> (ModelAsset, ModelAsset) {
        let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
        source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        let source = test_asset(&source_names(), source_bind);

        let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
        target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
        target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0));
        target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
            Vec3::new(0.15, 0.0, 0.0),
        );
        let target = test_asset(&target_names(), target_bind);
        (source, target)
    }

    fn selected_test_clip() -> AnimationClip {
        AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                translation_channel(HIPS, [0.2, 1.1, -0.4]),
                rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            ],
        }
    }

    #[test]
    fn retarget_selected_without_source_asset_matches_legacy_exactly() {
        let (_source, target) = selected_test_rigs();
        let clip = selected_test_clip();
        let binding = test_binding(None);

        let mut expected_locals = target.bind_local.clone();
        apply_clip_to_locals(&clip, 0.0, &mut expected_locals);
        let mut selected_locals = target.bind_local.clone();
        assert!(!apply_clip_to_locals_selected(
            binding.source_asset.as_deref(),
            &clip,
            &target,
            0.0,
            &mut selected_locals,
        ));
        assert_eq!(selected_locals, expected_locals);

        assert_eq!(
            asset_joint_globals_with_clip_selected(
                binding.source_asset.as_deref(),
                Some(&clip),
                0.0,
                &target,
            ),
            asset_joint_globals_with_clip(&target, Some(&clip), 0.0)
        );
    }

    #[test]
    fn fill_joint_palette_matches_direct_matrix_math() {
        use glam::Vec3;

        let identity = Mat4::IDENTITY.to_cols_array_2d();
        let mut palette = vec![identity; 4];
        let global = [
            Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)),
            Mat4::from_scale(Vec3::new(2.0, 2.0, 2.0)),
        ];
        let inverse_bind = [
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)).to_cols_array_2d(),
            identity,
        ];
        let norm = Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0));
        let inv_norm = norm.inverse();

        // glTF branch (identity inv_mesh): tail past the joints stays untouched.
        fill_joint_palette(
            &mut palette,
            &global,
            &inverse_bind,
            norm,
            inv_norm,
            Mat4::IDENTITY,
            true,
        );
        for (ji, g) in global.iter().enumerate() {
            let expected = (norm * *g * Mat4::from_cols_array_2d(&inverse_bind[ji]) * inv_norm)
                .to_cols_array_2d();
            assert_eq!(palette[ji], expected);
        }
        assert_eq!(palette[2], identity);
        assert_eq!(palette[3], identity);
        // El retorno es el `n` escrito: cota del prefijo que sube el batch.
        assert_eq!(
            fill_joint_palette(
                &mut palette,
                &global,
                &inverse_bind,
                norm,
                inv_norm,
                Mat4::IDENTITY,
                true,
            ),
            2
        );

        // Non-glTF branch inserts inv_mesh before inv_norm.
        let inv_mesh = Mat4::from_translation(Vec3::new(-1.0, 0.0, 0.0));
        fill_joint_palette(
            &mut palette,
            &global,
            &inverse_bind,
            norm,
            inv_norm,
            inv_mesh,
            false,
        );
        for (ji, g) in global.iter().enumerate() {
            let expected =
                (norm * *g * Mat4::from_cols_array_2d(&inverse_bind[ji]) * inv_mesh * inv_norm)
                    .to_cols_array_2d();
            assert_eq!(palette[ji], expected);
        }
    }

    #[test]
    fn authored_joint_count_covers_every_referenced_joint() {
        let vertex = |joint: u32| SkinnedVertex {
            position: [0.0; 3],
            normal: [0.0; 3],
            uv: [0.0; 2],
            tangent: [0.0; 4],
            joints: [joint, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        };
        assert_eq!(authored_joint_count(&[]), 0);
        assert_eq!(authored_joint_count(&[vertex(0)]), 1);
        assert_eq!(authored_joint_count(&[vertex(3), vertex(41)]), 42);
        assert_eq!(
            authored_joint_count(&[vertex(u32::MAX)]),
            MAX_JOINTS,
            "cap at the palette capacity"
        );
    }

    #[test]
    fn clamp_palette_slice_never_exceeds_the_backing() {
        let palette = [[[0.0f32; 4]; 4]; 4];
        assert_eq!(clamp_palette_slice(&palette, 0).len(), 0);
        assert_eq!(clamp_palette_slice(&palette, 2).len(), 2);
        assert_eq!(clamp_palette_slice(&palette, usize::MAX).len(), 4);
        assert!(std::ptr::eq(
            clamp_palette_slice(&palette, 2).as_ptr(),
            palette.as_ptr()
        ));
    }

    #[test]
    fn retarget_binding_with_source_asset_matches_retargeted_directly() {
        let (source, target) = selected_test_rigs();
        let clip = selected_test_clip();
        let binding = test_binding(Some(Arc::new(source)));
        let source = binding.source_asset.as_deref().expect("source asset");

        let mut expected_locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_retargeted(
            source,
            &clip,
            &target,
            0.0,
            &mut expected_locals,
        ));
        let mut selected_locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_selected(
            binding.source_asset.as_deref(),
            &clip,
            &target,
            0.0,
            &mut selected_locals,
        ));
        assert_matrices_close(&selected_locals, &expected_locals);

        let selected =
            asset_joint_globals_with_clip_selected(Some(source), Some(&clip), 0.0, &target);
        let retargeted =
            asset_joint_globals_with_clip_retargeted(source, Some(&clip), 0.0, &target);
        assert_matrices_close(&selected, &retargeted);

        let legacy = asset_joint_globals_with_clip(&target, Some(&clip), 0.0);
        assert!(
            selected.iter().zip(&legacy).any(|(a, b)| a != b),
            "retargeted pose must differ from the legacy naive copy for these rigs"
        );
    }

    #[test]
    fn retarget_selected_with_incomplete_source_map_falls_back_to_legacy() {
        // Partial maps are intentional per `REQUIRED_FOR_RETARGET` (humanoid.rs):
        // optional bones absent on a side stay in bind pose; here a required bone is missing.
        let (_source, target) = selected_test_rigs();
        let clip = selected_test_clip();
        let generic_names: Vec<String> = (0..JOINTS).map(|i| format!("bone{i:02}")).collect();
        let generic_name_refs: Vec<&str> = generic_names.iter().map(String::as_str).collect();
        let incomplete = test_asset(&generic_name_refs, vec![Mat4::IDENTITY; JOINTS]);
        let binding = test_binding(Some(Arc::new(incomplete)));

        let mut expected_locals = target.bind_local.clone();
        apply_clip_to_locals(&clip, 0.0, &mut expected_locals);
        let mut selected_locals = target.bind_local.clone();
        assert!(!apply_clip_to_locals_selected(
            binding.source_asset.as_deref(),
            &clip,
            &target,
            0.0,
            &mut selected_locals,
        ));
        assert_eq!(selected_locals, expected_locals);
        assert_eq!(
            asset_joint_globals_with_clip_selected(
                binding.source_asset.as_deref(),
                Some(&clip),
                0.0,
                &target,
            ),
            asset_joint_globals_with_clip(&target, Some(&clip), 0.0)
        );

        // An IBM source is gated to the same exact legacy fallback.
        let mut ibm_source = test_asset(&source_names(), vec![Mat4::IDENTITY; JOINTS]);
        ibm_source.bind_pose_from_ibm = true;
        let ibm_binding = test_binding(Some(Arc::new(ibm_source)));
        let mut ibm_locals = target.bind_local.clone();
        assert!(!apply_clip_to_locals_selected(
            ibm_binding.source_asset.as_deref(),
            &clip,
            &target,
            0.0,
            &mut ibm_locals,
        ));
        assert_eq!(ibm_locals, expected_locals);
    }

    #[test]
    fn phase3b_without_source_selection_and_root_match_legacy_exactly() {
        let (_source, mut target) = selected_test_rigs();
        target.clips = vec![selected_test_clip()];
        let target_clip = &target.clips[0];
        let binding = test_binding(None);

        let effective = effective_clip(binding.source_asset.as_deref(), &target, target_clip);
        assert!(effective.source.is_none());
        assert!(std::ptr::eq(effective.clip, target_clip));

        let mut expected_locals = target.bind_local.clone();
        apply_clip_to_locals(target_clip, 0.0, &mut expected_locals);
        let mut selected_locals = target.bind_local.clone();
        assert!(!apply_clip_to_locals_selected(
            effective.source,
            effective.clip,
            &target,
            0.0,
            &mut selected_locals,
        ));
        assert_eq!(selected_locals, expected_locals);
        assert_eq!(
            asset_joint_globals_with_clip_selected(
                effective.source,
                Some(effective.clip),
                0.0,
                &target,
            ),
            asset_joint_globals_with_clip(&target, Some(target_clip), 0.0)
        );

        let mut legacy_locked = expected_locals.clone();
        if let Some(root) = root_joint_index(&target, target_clip) {
            lock_root_planar_translation(&mut legacy_locked, &target, root);
        }
        let mut selected_locked = selected_locals.clone();
        lock_root_planar_translation_selected(&mut selected_locked, &target, &effective);
        assert_eq!(selected_locked, legacy_locked);

        assert_eq!(
            root_motion_delta_selected(None, &target, target_clip, 0.0, 0.5),
            root_motion_delta(&target, target_clip, 0.0, 0.5)
        );
    }

    #[test]
    fn phase3b_with_source_homonym_clip_plays_source_clip_retargeted() {
        let (mut source, mut target) = selected_test_rigs();
        let source_clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                translation_channel(HIPS, [0.4, 1.2, 0.2]),
                rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            ],
        };
        let target_clip_obj = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                translation_channel(HIPS, [0.2, 1.1, -0.4]),
                rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_4)),
            ],
        };
        source.clips = vec![source_clip];
        target.clips = vec![target_clip_obj];
        let binding = test_binding(Some(Arc::new(source)));
        let source_ref = binding.source_asset.as_deref().expect("source asset");
        let target_clip = &target.clips[0];

        let effective = effective_clip(binding.source_asset.as_deref(), &target, target_clip);
        assert!(effective.source.is_some());
        assert!(std::ptr::eq(effective.clip, &source_ref.clips[0]));

        let mut expected_locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_retargeted(
            source_ref,
            &source_ref.clips[0],
            &target,
            0.0,
            &mut expected_locals,
        ));
        let mut actual_locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_selected(
            effective.source,
            effective.clip,
            &target,
            0.0,
            &mut actual_locals,
        ));
        assert_matrices_close(&actual_locals, &expected_locals);

        // Hips from the source clip: target bind + (anim - source bind) * 0.5.
        let (_, _, hips_translation) = actual_locals[HIPS].to_scale_rotation_translation();
        assert_vec_close(hips_translation, Vec3::new(0.2, 0.6, 0.1));

        let mut legacy_locals = target.bind_local.clone();
        apply_clip_to_locals(target_clip, 0.0, &mut legacy_locals);
        assert!(
            actual_locals
                .iter()
                .zip(&legacy_locals)
                .any(|(a, b)| a != b),
            "the source clip must drive the pose, not the target homonym"
        );

        let selected_globals = asset_joint_globals_with_clip_selected(
            effective.source,
            Some(effective.clip),
            0.0,
            &target,
        );
        let retargeted_globals = asset_joint_globals_with_clip_retargeted(
            source_ref,
            Some(&source_ref.clips[0]),
            0.0,
            &target,
        );
        assert_matrices_close(&selected_globals, &retargeted_globals);
        let legacy_globals = asset_joint_globals_with_clip(&target, Some(target_clip), 0.0);
        assert!(
            selected_globals
                .iter()
                .zip(&legacy_globals)
                .any(|(a, b)| a != b)
        );
    }

    #[test]
    fn phase3b_source_without_homonym_clip_falls_back_to_legacy_completely() {
        let (mut source, mut target) = selected_test_rigs();
        let mut other_clip = selected_test_clip();
        other_clip.name = "other".to_string();
        source.clips = vec![other_clip];
        target.clips = vec![selected_test_clip()];
        let binding = test_binding(Some(Arc::new(source)));
        let target_clip = &target.clips[0];

        let effective = effective_clip(binding.source_asset.as_deref(), &target, target_clip);
        assert!(effective.source.is_none());
        assert!(std::ptr::eq(effective.clip, target_clip));

        let mut expected_locals = target.bind_local.clone();
        apply_clip_to_locals(target_clip, 0.0, &mut expected_locals);
        let mut selected_locals = target.bind_local.clone();
        assert!(!apply_clip_to_locals_selected(
            effective.source,
            effective.clip,
            &target,
            0.0,
            &mut selected_locals,
        ));
        assert_eq!(selected_locals, expected_locals);
        assert_eq!(
            asset_joint_globals_with_clip_selected(
                effective.source,
                Some(effective.clip),
                0.0,
                &target,
            ),
            asset_joint_globals_with_clip(&target, Some(target_clip), 0.0)
        );
        assert_eq!(
            root_motion_delta_selected(
                binding.source_asset.as_deref(),
                &target,
                target_clip,
                0.0,
                0.5
            ),
            root_motion_delta(&target, target_clip, 0.0, 0.5)
        );

        // An IBM source is gated out the same way even with a homonym present.
        let (mut ibm_source, _unused) = selected_test_rigs();
        ibm_source.clips = vec![selected_test_clip()];
        ibm_source.bind_pose_from_ibm = true;
        let ibm_binding = test_binding(Some(Arc::new(ibm_source)));
        let ibm_effective =
            effective_clip(ibm_binding.source_asset.as_deref(), &target, target_clip);
        assert!(ibm_effective.source.is_none());
        assert!(std::ptr::eq(ibm_effective.clip, target_clip));
    }

    #[test]
    fn source_only_clip_resolves_retargeted_by_name() {
        let (mut source, mut target) = selected_test_rigs();
        source.clips = vec![selected_test_clip()];
        target.clips = Vec::new();
        let binding = test_binding(Some(Arc::new(source)));
        let source_ref = binding.source_asset.as_deref().expect("source asset");

        assert!(can_retarget(source_ref, &target));
        let effective = effective_clip_by_name(binding.source_asset.as_deref(), &target, "wave")
            .expect("source-only clip resolves under the gate");
        assert!(effective.source.is_some());
        assert!(effective.target_clip.is_none());
        assert!(std::ptr::eq(effective.clip, &source_ref.clips[0]));

        let mut expected_locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_retargeted(
            source_ref,
            &source_ref.clips[0],
            &target,
            0.0,
            &mut expected_locals,
        ));
        let mut actual_locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_selected(
            effective.source,
            effective.clip,
            &target,
            0.0,
            &mut actual_locals,
        ));
        assert_matrices_close(&actual_locals, &expected_locals);
    }

    #[test]
    fn source_only_clip_without_source_or_gate_is_not_playable() {
        let (mut source, mut target) = selected_test_rigs();
        source.clips = vec![selected_test_clip()];
        target.clips = Vec::new();

        // Sin fuente: el nombre no existe en el target y no hay legado.
        assert!(effective_clip_by_name(None, &target, "wave").is_none());

        // Gate fallido (IBM en origen): tampoco resuelve, ni como legado.
        source.bind_pose_from_ibm = true;
        assert!(!can_retarget(&source, &target));
        assert!(effective_clip_by_name(Some(&source), &target, "wave").is_none());
        assert!(
            root_motion_delta_selected_by_name(Some(&source), &target, "wave", 0.0, 0.5).is_none()
        );
    }

    #[test]
    fn merged_clip_infos_include_source_only_clips_with_root_motion() {
        let (mut source, mut target) = selected_test_rigs();
        let mut homonym = selected_test_clip();
        homonym.name = "idle".to_string();
        source.clips = vec![homonym, selected_test_clip()];
        let mut idle = selected_test_clip();
        idle.name = "idle".to_string();
        idle.duration_s = 2.0;
        target.clips = vec![idle];
        let target_infos = vec![ModelClipInfoEvent {
            name: "idle".to_string(),
            duration_s: 2.0,
            fps: 30.0,
            root_motion: false,
        }];

        let merged =
            merge_source_clip_infos(&target_infos, Some(&source), &target, |name| name == "wave");
        let names: Vec<&str> = merged.iter().map(|clip| clip.name.as_str()).collect();
        assert_eq!(names, vec!["idle", "wave"]);
        // El homónimo conserva la fila/tiempo del target.
        assert_eq!(merged[0].duration_s, 2.0);
        assert!(merged[1].root_motion);

        // Sin fuente resoluble, la lista queda intacta (legacy exacto).
        let legacy = merge_source_clip_infos(&target_infos, None, &target, |_| true);
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].name, "idle");
        assert_eq!(legacy[0].duration_s, 2.0);
    }

    #[test]
    fn source_only_root_motion_delta_uses_retargeted_pose_by_name() {
        let (mut source, mut target) = selected_test_rigs();
        source.clips = vec![AnimationClip {
            name: "run".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![moving_translation_channel(
                HIPS,
                [0.0, 1.0, 0.0],
                [2.0, 1.0, 0.0],
            )],
        }];
        target.clips = Vec::new();

        let (delta, _) =
            root_motion_delta_selected_by_name(Some(&source), &target, "run", 0.0, 1.0)
                .expect("source-only root motion resolves retargeted");
        // Stride del origen (2 en X) escalado por el ratio de alturas 0.5.
        assert_vec_close(delta, Vec3::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn phase3b_root_motion_uses_mapped_source_root_not_raw_index() {
        // Source rig with Hips at joint 2 (Chest/Spine first); target rig
        // keeps the usual order with Hips at joint 0.
        let mut permuted_source_names: Vec<&str> =
            vec!["mixamorig:Spine2", "mixamorig:Spine", "mixamorig:Hips"];
        permuted_source_names.extend_from_slice(&source_names()[3..]);
        let source_hips = 2;

        let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
        source_bind[source_hips] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        let mut source = test_asset(&permuted_source_names, source_bind);
        source.clips = vec![AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![moving_translation_channel(
                source_hips,
                [0.0, 1.0, 0.0],
                [2.0, 1.0, 0.0],
            )],
        }];

        let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
        target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
        target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0));
        let mut target = test_asset(&target_names(), target_bind);
        target.clips = vec![AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![moving_translation_channel(
                HIPS,
                [0.0, 0.5, 0.0],
                [10.0, 0.5, 0.0],
            )],
        }];

        let source_clip = &source.clips[0];
        let target_clip = &target.clips[0];
        assert_eq!(
            HumanoidMap::resolve_asset(&source).get(HumanoidBone::Hips),
            Some(2)
        );
        assert_eq!(
            HumanoidMap::resolve_asset(&target).get(HumanoidBone::Hips),
            Some(0)
        );
        assert_eq!(root_joint_index(&source, source_clip), Some(2));
        // The raw source index read in target space is joint 2 (Chest): wrong.
        assert_eq!(root_joint_index(&target, source_clip), Some(2));
        assert_eq!(
            mapped_target_root_joint(&source, source_clip, &target),
            Some(0)
        );

        let effective = effective_clip(Some(&source), &target, target_clip);
        assert!(effective.source.is_some());
        assert!(std::ptr::eq(effective.clip, source_clip));

        // Lock: at t=1 the retargeted target Hips sits at bind +
        // (source anim - source bind) * (0.9 / 1.8) = (1, 0.5, 0); the
        // selected lock pins XZ of the mapped joint 0 back to bind.
        let mut locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_selected(
            effective.source,
            effective.clip,
            &target,
            1.0,
            &mut locals,
        ));
        let (_, _, hips_before_lock) = locals[HIPS].to_scale_rotation_translation();
        assert_vec_close(hips_before_lock, Vec3::new(1.0, 0.5, 0.0));
        lock_root_planar_translation_selected(&mut locals, &target, &effective);
        let (_, _, hips_after_lock) = locals[HIPS].to_scale_rotation_translation();
        assert_vec_close(hips_after_lock, Vec3::new(0.0, 0.5, 0.0));
        assert_matrices_close(&locals[2..3], &target.bind_local[2..3]);

        // Delta 0 -> 1: source stride 2 scaled once by the height ratio
        // 0.5 = 1.0 (not the target clip's legacy 10, not the raw index).
        let (delta, rotation) =
            root_motion_delta_selected(Some(&source), &target, target_clip, 0.0, 1.0).unwrap();
        assert_vec_close(delta, Vec3::new(1.0, 0.0, 0.0));
        assert_vec_close(rotation * Vec3::X, Vec3::X);
        let (legacy_delta, _) = root_motion_delta(&target, target_clip, 0.0, 1.0).unwrap();
        assert_vec_close(legacy_delta, Vec3::new(10.0, 0.0, 0.0));
    }

    /// Rigs for the unmapped-root scenario: the source clip's only channel
    /// sits on Chest (joint 2, optional bone) and the target rig resolves
    /// every required bone but has no Chest, so the source root (Chest)
    /// has no mapped counterpart. The target homonym instead animates
    /// Hips (joint 0) 0 -> 4 on X. Source indices: 2 = Chest; target
    /// indices (13 joints): 0 = Hips, 2 = Head (shifted up).
    fn unmapped_root_test_rigs() -> (ModelAsset, ModelAsset) {
        let (mut source, _unused) = selected_test_rigs();
        source.clips = vec![AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![moving_translation_channel(
                2,
                [0.0, 0.0, 0.0],
                [3.0, 0.0, 0.0],
            )],
        }];

        let target_names_no_chest: Vec<&str> = target_names()
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 2)
            .map(|(_, name)| *name)
            .collect();
        let mut target_bind = vec![Mat4::IDENTITY; target_names_no_chest.len()];
        target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
        target_bind[2] = Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0)); // Head, shifted up
        let mut target = test_asset(&target_names_no_chest, target_bind);
        assert!(HumanoidMap::resolve_asset(&target).is_retargetable());
        target.clips = vec![AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![moving_translation_channel(
                HIPS,
                [0.0, 0.5, 0.0],
                [4.0, 0.5, 0.0],
            )],
        }];
        (source, target)
    }

    #[test]
    fn phase3b_unmapped_source_root_falls_back_to_legacy_lock_and_delta() {
        // Source root is Chest (optional bone); the target rig resolves
        // every required bone but has no Chest, so the source root has no
        // mapped counterpart: lock/delta use the legacy target pair.
        let (source, target) = unmapped_root_test_rigs();

        let source_clip = &source.clips[0];
        let target_clip = &target.clips[0];
        assert_eq!(root_joint_index(&source, source_clip), Some(2)); // Chest in source space
        assert_eq!(
            mapped_target_root_joint(&source, source_clip, &target),
            None
        );

        // The pose clip is still the retargeted source clip...
        let effective = effective_clip(Some(&source), &target, target_clip);
        assert!(effective.source.is_some());
        assert!(std::ptr::eq(effective.clip, source_clip));

        // ...but delta is the exact legacy target delta.
        assert_eq!(
            root_motion_delta_selected(Some(&source), &target, target_clip, 0.0, 1.0),
            root_motion_delta(&target, target_clip, 0.0, 1.0)
        );

        // And the lock falls back to the legacy target root (Hips):
        // XZ pinned to bind, Y preserved.
        let mut locals = target.bind_local.clone();
        locals[HIPS] = Mat4::from_translation(Vec3::new(5.0, 0.7, 5.0));
        lock_root_planar_translation_selected(&mut locals, &target, &effective);
        let (_, _, hips_translation) = locals[HIPS].to_scale_rotation_translation();
        assert_vec_close(hips_translation, Vec3::new(0.0, 0.7, 0.0));
    }

    #[test]
    fn phase3b_reresolving_with_source_clip_input_still_locks_legacy_target_root() {
        // Regression for the write-path composition bug: update used to
        // hand the already-effective (source) clip to
        // `write_joint_matrices_all_parts`, whose re-resolution then
        // stored that source clip as `EffectiveClip::target_clip`. In
        // the unmapped-root scenario the lock fallback read
        // `root_joint_index(target, source_clip)` — a raw source-space
        // index — while the entity delta (computed from the real target
        // clip) used the legacy target root: lock and delta decoupled.
        // This composes exactly that re-resolution input; it is red on
        // the pre-fix code (target_clip stays the source clip, lock
        // pins joint 2) and green after the fix (caller passes the
        // target clip and `effective_clip` normalizes either homonym
        // reference back to the target asset's own clip).
        let (source, target) = unmapped_root_test_rigs();
        let source_clip = &source.clips[0];
        let target_clip = &target.clips[0];
        assert_eq!(
            mapped_target_root_joint(&source, source_clip, &target),
            None
        );
        // Raw source index read in target space vs. the real legacy root.
        assert_eq!(root_joint_index(&target, source_clip), Some(2));
        assert_eq!(root_joint_index(&target, target_clip), Some(HIPS));

        let effective = effective_clip(Some(&source), &target, source_clip);
        assert!(effective.source.is_some());
        assert!(std::ptr::eq(effective.clip, source_clip));
        let effective_target_clip = effective.target_clip.expect("target homonym clip");
        assert!(std::ptr::eq(effective_target_clip, target_clip));
        assert_eq!(root_joint_index(&target, effective_target_clip), Some(HIPS));
        // Same root the delta fallback uses (real target clip path).
        assert_eq!(
            root_joint_index(&target, effective_target_clip),
            root_joint_index(&target, target_clip)
        );
        assert_eq!(
            root_motion_delta_selected(Some(&source), &target, target_clip, 0.0, 1.0),
            root_motion_delta(&target, target_clip, 0.0, 1.0)
        );

        let mut locals = target.bind_local.clone();
        locals[HIPS] = Mat4::from_translation(Vec3::new(5.0, 0.7, 5.0));
        locals[2] = Mat4::from_translation(Vec3::new(5.0, 0.7, 5.0));
        lock_root_planar_translation_selected(&mut locals, &target, &effective);
        let (_, _, hips_translation) = locals[HIPS].to_scale_rotation_translation();
        assert_vec_close(hips_translation, Vec3::new(0.0, 0.7, 0.0));
        // Joint 2 (the raw source index) must remain untouched.
        let (_, _, raw_translation) = locals[2].to_scale_rotation_translation();
        assert_vec_close(raw_translation, Vec3::new(5.0, 0.7, 5.0));
    }
}
