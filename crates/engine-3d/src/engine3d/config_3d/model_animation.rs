//! Binding entidad ↔ asset animado y reproducción de clips (GPU skinning).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use glam::{Mat4, Quat, Vec3};

use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT;
use crate::engine3d::config_3d::model_asset::{
    self, AnimChannel, AnimKeyframe, AnimProperty, AnimationClip, GltfFile, HumanoidBone,
    HumanoidMap, MAX_JOINTS, ModelAsset, compute_gltf_joint_worlds, gltf_bind_globals_from_ibm,
};
use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::ModelClipInfoEvent;
use crate::engine3d::ipc::{EngineEvent, RetargetClipSource, send_event};
use crate::engine3d::mesh::{SkinnedMesh, SkinnedVertex, upload_skinned};

/// Model-wide legacy retarget binding (old saves / internal callers that
/// send no clip): retargets every clip of `source_model_id`.
#[derive(Clone)]
pub struct RetargetModelWideBinding {
    pub source_model_id: String,
    /// Resolved rig; `None` until `model_assets` has the source asset.
    pub source_asset: Option<Arc<ModelAsset>>,
}

/// One clip retargeted from `source_model_id` onto this entity's rig.
#[derive(Clone)]
pub struct RetargetClipBinding {
    pub clip: String,
    pub source_model_id: String,
    /// Resolved rig; `None` until `model_assets` has the source asset.
    pub source_asset: Option<Arc<ModelAsset>>,
}

/// Session/persisted retarget configuration of an entity: accumulated
/// per-clip transfers plus an optional legacy model-wide source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityRetarget {
    pub model_wide: Option<String>,
    pub clips: Vec<RetargetClipSource>,
}

impl EntityRetarget {
    /// Builds the entity's retarget state from saved fields. The
    /// accumulated list wins when present; otherwise falls back to the
    /// legacy single pair (`retarget_clip = null` = model-wide).
    pub fn from_saved(
        source_key: Option<&str>,
        retarget_clip: Option<&str>,
        retarget_clips: &[RetargetClipSource],
        model_wide_source: Option<&str>,
    ) -> Self {
        let mut state = Self::default();
        for entry in retarget_clips {
            let source = entry.source_model_id.trim();
            let clip = entry.clip.trim();
            if !source.is_empty() && !clip.is_empty() {
                state.upsert_clip(source, clip);
            }
        }
        if let Some(key) = model_wide_source
            .map(str::trim)
            .filter(|key| !key.is_empty())
        {
            state.model_wide = Some(key.to_string());
        }
        if let Some(key) = source_key.map(str::trim).filter(|key| !key.is_empty()) {
            match retarget_clip.map(str::trim).filter(|clip| !clip.is_empty()) {
                Some(clip) => {
                    if state.clips.is_empty() {
                        state.upsert_clip(key, clip);
                    }
                }
                // `retarget_clip = null` is the legacy model-wide source;
                // it composes with an accumulated per-clip list (old
                // model-wide save that later received a clip send).
                None => state.model_wide = Some(key.to_string()),
            }
        }
        state
    }

    /// Adds a clip transfer; sending the same clip name again replaces its
    /// source instead of duplicating it, while preserving all other clips.
    pub fn upsert_clip(&mut self, source_model_id: &str, clip: &str) {
        if let Some(existing) = self.clips.iter_mut().find(|entry| entry.clip == clip) {
            existing.source_model_id = source_model_id.to_string();
        } else {
            self.clips.push(RetargetClipSource {
                clip: clip.to_string(),
                source_model_id: source_model_id.to_string(),
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.model_wide.is_none() && self.clips.is_empty()
    }

    /// Removes one clip transfer (`Some(clip)`) or every transfer (`None`/
    /// empty). Returns the removed source key, if any.
    pub fn remove_transfer(&mut self, clip: Option<&str>) -> Option<String> {
        let clip = clip.map(str::trim).filter(|name| !name.is_empty());
        match clip {
            Some(clip) => {
                let index = self.clips.iter().position(|entry| entry.clip == clip)?;
                Some(self.clips.remove(index).source_model_id)
            }
            None => {
                let source = self
                    .clips
                    .first()
                    .map(|entry| entry.source_model_id.clone())
                    .or_else(|| self.model_wide.clone());
                self.clips.clear();
                self.model_wide = None;
                source
            }
        }
    }
}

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
    /// Durable model-wide retarget source (legacy `retarget_clip = null`):
    /// retargets every clip of that source. `None` is the exact legacy path.
    pub retarget_model_wide: Option<RetargetModelWideBinding>,
    /// Accumulated per-clip retarget transfers (`set_retarget_source`
    /// commands and restored saves). Each entry retargets only its named
    /// clip from its own source; later sends add entries (or replace the
    /// source of the same clip name), preserving previous sends.
    pub retarget_clips: Vec<RetargetClipBinding>,
}

impl ModelAnimationBinding {
    /// Whether any retarget (per-clip or legacy model-wide) is configured.
    pub fn has_retarget(&self) -> bool {
        self.retarget_model_wide.is_some() || !self.retarget_clips.is_empty()
    }

    /// Source selection that applies to `clip_name`: the per-clip entry's
    /// resolved asset with its clip restriction (`Some(clip_name)`), else the
    /// legacy model-wide asset with no restriction, else `(None, None)`.
    pub fn retarget_for_clip<'a>(
        &'a self,
        clip_name: &str,
    ) -> (Option<&'a ModelAsset>, Option<&'a str>) {
        if let Some(entry) = self
            .retarget_clips
            .iter()
            .find(|entry| entry.clip == clip_name)
            && let Some(asset) = entry.source_asset.as_deref()
        {
            return (Some(asset), Some(entry.clip.as_str()));
        }
        // An unresolved per-clip entry (source asset not in memory yet) must
        // not mask a resolved model-wide fallback source.
        if let Some(wide) = &self.retarget_model_wide {
            return (wide.source_asset.as_deref(), None);
        }
        (None, None)
    }

    /// Every resolved `(source asset, clip restriction)` pair for merging
    /// clip lists: model-wide first (unrestricted), then each per-clip entry.
    pub fn retarget_pairs(&self) -> Vec<(&ModelAsset, Option<&str>)> {
        let mut pairs = Vec::new();
        if let Some(wide) = &self.retarget_model_wide
            && let Some(asset) = wide.source_asset.as_deref()
        {
            pairs.push((asset, None));
        }
        for entry in &self.retarget_clips {
            if let Some(asset) = entry.source_asset.as_deref() {
                pairs.push((asset, Some(entry.clip.as_str())));
            }
        }
        pairs
    }

    pub fn retarget_source_model_ids(&self) -> impl Iterator<Item = &str> {
        self.retarget_model_wide
            .iter()
            .map(|wide| wide.source_model_id.as_str())
            .chain(
                self.retarget_clips
                    .iter()
                    .map(|entry| entry.source_model_id.as_str()),
            )
    }

    /// First resolved source rig (model-wide, else first per-clip entry).
    pub fn primary_source_asset(&self) -> Option<&ModelAsset> {
        self.retarget_model_wide
            .as_ref()
            .and_then(|wide| wide.source_asset.as_deref())
            .or_else(|| {
                self.retarget_clips
                    .iter()
                    .find_map(|entry| entry.source_asset.as_deref())
            })
    }

    /// Pure persisted/session view of the binding's retarget configuration.
    pub fn retarget_state(&self) -> EntityRetarget {
        EntityRetarget {
            model_wide: self
                .retarget_model_wide
                .as_ref()
                .map(|wide| wide.source_model_id.clone()),
            clips: self
                .retarget_clips
                .iter()
                .map(|entry| RetargetClipSource {
                    clip: entry.clip.clone(),
                    source_model_id: entry.source_model_id.clone(),
                })
                .collect(),
        }
    }

    /// Whether retargeting may drive a playback of `clip_name`: always for
    /// model-wide bindings, otherwise only for a registered clip name.
    pub fn retarget_applies_to(&self, clip_name: &str) -> bool {
        self.retarget_model_wide.is_some()
            || self
                .retarget_clips
                .iter()
                .any(|entry| entry.clip == clip_name)
    }
}

/// Finished async CPU load of a retarget source asset.
pub struct RetargetSourceLoadResult {
    pub key: String,
    pub asset: Option<Arc<ModelAsset>>,
}

/// Unique non-empty retarget source keys referenced by `state`, in stable
/// order (model-wide first, then per-clip sends).
fn retarget_sources_to_warmup(state: &EntityRetarget) -> Vec<String> {
    let mut keys: Vec<String> = state.model_wide.iter().cloned().collect();
    keys.extend(
        state
            .clips
            .iter()
            .map(|entry| entry.source_model_id.clone()),
    );
    keys.retain(|key| !key.trim().is_empty());
    keys.sort();
    keys.dedup();
    keys
}

/// Spawns the CPU-only worker that loads a retarget source `.raiasset` and
/// reports it through the engine channel (never blocks the engine thread).
fn spawn_retarget_source_load(
    tx: std::sync::mpsc::Sender<RetargetSourceLoadResult>,
    key: String,
    path: std::path::PathBuf,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("retarget-source-load".into())
        .spawn(move || {
            let asset = load_retarget_source_asset(&path);
            let _ = tx.send(RetargetSourceLoadResult { key, asset });
        })
}

/// Loads just the skinned `ModelAsset` from an imported `.raiasset` (CPU
/// only, used by the async retarget-source warm-up worker).
fn load_retarget_source_asset(path: &Path) -> Option<Arc<ModelAsset>> {
    crate::engine3d::assets::load::load_raiasset_cpu(path)
        .ok()
        .and_then(|loaded| loaded.anim_asset)
}

/// Clears retarget configuration from a live binding; returns whether it had
/// any retarget configured (used to decide whether clip metadata changed).
fn reset_binding_retarget(binding: &mut ModelAnimationBinding) -> bool {
    let had = binding.has_retarget();
    binding.retarget_model_wide = None;
    binding.retarget_clips.clear();
    had
}

/// Validates a requested retarget clip name before mutating any entity state:
/// `None`/empty is model-wide; otherwise the clip must exist in the source
/// asset (`clip_not_found` error code).
fn validate_retarget_clip(source_asset: &ModelAsset, clip: Option<&str>) -> Result<(), String> {
    let Some(clip) = clip.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok(());
    };
    if source_asset.clips.iter().any(|c| c.name == clip) {
        Ok(())
    } else {
        Err("clip_not_found".to_string())
    }
}

/// Merged clip name list for cycling: target's own clips in order plus every
/// retarget-allowed source-only clip (homonyms keep their target position).
fn merged_model_clip_names(asset: &ModelAsset, binding: &ModelAnimationBinding) -> Vec<String> {
    let mut names: Vec<String> = asset.clips.iter().map(|c| c.name.clone()).collect();
    for (source_asset, retarget_clip) in binding.retarget_pairs() {
        if !can_retarget(source_asset, asset) {
            continue;
        }
        for clip in &source_asset.clips {
            if let Some(sent) = retarget_clip
                && sent != clip.name
            {
                continue;
            }
            if !names.iter().any(|name| name == &clip.name) {
                names.push(clip.name.clone());
            }
        }
    }
    names
}

/// Lightweight per-tick snapshot of a binding's retarget lookup: avoids
/// cloning the full `ModelAnimationBinding` (texture layer vectors, part
/// indices) every frame while preserving the same precedence.
#[derive(Clone, Default)]
pub(crate) struct PoseRetargetLookup {
    wide: Option<Arc<ModelAsset>>,
    clips: Vec<(String, Option<Arc<ModelAsset>>)>,
}

impl PoseRetargetLookup {
    fn from_binding(binding: &ModelAnimationBinding) -> Self {
        if !binding.has_retarget() {
            return Self::default();
        }
        Self {
            wide: binding
                .retarget_model_wide
                .as_ref()
                .and_then(|wide| wide.source_asset.clone()),
            clips: binding
                .retarget_clips
                .iter()
                .map(|entry| (entry.clip.clone(), entry.source_asset.clone()))
                .collect(),
        }
    }

    fn for_clip<'a>(&'a self, clip_name: &str) -> (Option<&'a ModelAsset>, Option<&'a str>) {
        if let Some((clip, Some(asset))) = self
            .clips
            .iter()
            .find(|(clip, source)| clip == clip_name && source.is_some())
        {
            return (Some(asset.as_ref()), Some(clip.as_str()));
        }
        if let Some(wide) = self.wide.as_deref() {
            return (Some(wide), None);
        }
        (None, None)
    }
}

/// Interpolates two local-matrix poses (per-joint TRS slerp/lerp).
fn blend_local_poses(from: &[Mat4], to: &[Mat4], weight: f32) -> Vec<Mat4> {
    let w = weight.clamp(0.0, 1.0);
    from.iter()
        .zip(to.iter())
        .map(|(a, b)| {
            if w >= 1.0 {
                return *b;
            }
            if w <= 0.0 {
                return *a;
            }
            let (sa, ra, ta) = a.to_scale_rotation_translation();
            let (sb, rb, tb) = b.to_scale_rotation_translation();
            let scale = sa.lerp(sb, w);
            let rotation = ra.slerp(rb, w).normalize();
            let translation = ta.lerp(tb, w);
            if rotation.is_finite() && translation.is_finite() && scale.is_finite() {
                Mat4::from_scale_rotation_translation(scale, rotation, translation)
            } else {
                *b
            }
        })
        .collect()
}

/// Previous-clip pose requested while a crossfade is in progress.
struct BlendPose<'a> {
    clip_name: &'a str,
    time_s: f32,
    weight: f32,
}

/// Asset ya resuelto con las piezas pendientes de subir: permite repartir los
/// buffers skinned entre varios frames sin tocar el binding vivo de la entidad.
pub struct PendingModelAnimationUpload {
    pub asset: Arc<ModelAsset>,
    pub asset_key: String,
    pub clips: Vec<ModelClipInfoEvent>,
    /// GPU meshes uploaded so far, in part order. They live here until the
    /// binding is closed: if the upload is discarded (aborted player swap,
    /// removed entity), dropping the upload releases its GPU buffers instead
    /// of leaving orphan entries in `State::skinned_gpu_meshes`.
    pub uploaded_parts: Vec<UploadedSkinnedPart>,
    /// Piezas ya subidas a GPU.
    pub uploaded: usize,
}

/// Pieza skinned subida y todavía pendiente de entrar en un binding vivo.
pub struct UploadedSkinnedPart {
    pub mesh: SkinnedMesh,
    pub joint_count: usize,
}

/// Previous clip crossfading out while a newly requested clip fades in.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipBlendState {
    pub clip_name: String,
    pub time_s: f32,
    pub loop_: bool,
    pub elapsed_s: f32,
    pub duration_s: f32,
}

#[derive(Clone)]
pub struct ActiveModelClip {
    pub clip_name: String,
    pub time_s: f32,
    pub loop_: bool,
    pub playing: bool,
    pub finished: bool,
    pub blend_from: Option<ClipBlendState>,
}

impl ActiveModelClip {
    /// El clip controla la pose mientras está reproduciéndose y no ha terminado.
    pub fn is_playing(&self) -> bool {
        self.playing && !self.finished
    }

    /// True while a crossfade from the previous clip is in progress.
    pub fn blending(&self) -> bool {
        self.blend_from.is_some()
    }

    /// Blend weight of the incoming clip in `[0, 1]` (1 when not blending).
    pub fn blend_weight(&self) -> f32 {
        match &self.blend_from {
            Some(blend) if blend.duration_s > 1e-6 => {
                (blend.elapsed_s / blend.duration_s).clamp(0.0, 1.0)
            }
            _ => 1.0,
        }
    }
}

/// Un `engine.play_animation(id, name)` por script (p. ej. en `update`/`on_keep`
/// cada frame) no debe reiniciar el clip 3D activo con el mismo nombre: si no,
/// `time_s` vuelve a 0 cada tick y la pose se queda en el primer sample (a
/// menudo la bind/T-pose) sin llegar nunca a terminar.
pub(crate) fn model_clip_play_is_noop(active: Option<&ActiveModelClip>, name: &str) -> bool {
    active.is_some_and(|clip| clip.is_playing() && clip.clip_name == name)
}

/// Avanza el tiempo de un clip activo. Devuelve `(nuevo_tiempo, terminado)`;
/// el bucle reinicia por módulo y un clip no-loop termina al llegar al final.
fn advance_model_clip_time(time_s: f32, dt: f32, duration_s: f32, loop_: bool) -> (f32, bool) {
    let mut new_time = time_s + dt;
    if new_time >= duration_s {
        if loop_ {
            new_time %= duration_s.max(1e-6);
        } else {
            new_time = duration_s;
            return (new_time, true);
        }
    }
    (new_time, false)
}

pub struct GpuSkinnedMeshEntry {
    /// `None` when this stable slot is free (unbound binding, despawned
    /// entity): other live entries keep their indices and the slot is reused.
    pub mesh: Option<SkinnedMesh>,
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
    pub fn is_live(&self) -> bool {
        self.mesh.is_some()
    }

    /// Releases the GPU mesh and its palette allocation while keeping the slot
    /// index stable for reuse.
    pub fn release(&mut self) {
        self.mesh = None;
        self.joint_palette = Vec::new();
        self.joint_count = 0;
    }

    /// Prefijo de la paleta que leen los shaders skinned
    /// (`palette[joint_base + joint]` con `joint` del atributo de vértice).
    /// Todo joint referenciado por un vértice está por debajo de
    /// `joint_count`, y `fill_joint_palette` no escribe más allá del
    /// prefijo; el resto de la cola es identidad y nadie la muestrea.
    pub fn palette_slice(&self) -> &[[[f32; 4]; 4]] {
        clamp_palette_slice(&self.joint_palette, self.joint_count)
    }
}

fn select_skinned_gpu_slot(entries: &[GpuSkinnedMeshEntry]) -> usize {
    entries
        .iter()
        .position(|entry| !entry.is_live())
        .unwrap_or(entries.len())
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

/// Une los clips propios con el/los solo-en-origen de la fuente de retarget:
/// conserva cada fila del target (el homónimo del clip enviado reproducirá
/// el clip de la fuente retargeteado; el resto de homónimos, el propio) y
/// añade los nombres que solo existen en la fuente,
/// con su duración/fps autorales y el flag de root motion que la entidad
/// destino tenga para ese nombre. Con `retarget_clip = Some(nombre)` solo
/// se añade ese nombre si es solo-en-origen (transferencia por clip); con
/// `None` se fusionan todos los de la fuente (compat legacy de saves y
/// llamadas internas sin clip). Sin fuente resuelta o con el gate de
/// retarget fallido devuelve la lista tal cual (legacy exacto).
fn merge_source_clip_infos(
    target_clips: &[ModelClipInfoEvent],
    source_asset: Option<&ModelAsset>,
    target_asset: &ModelAsset,
    retarget_clip: Option<&str>,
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
        if let Some(sent) = retarget_clip
            && sent != clip.name
        {
            continue;
        }
        if let Some(own) = merged.iter_mut().find(|own| own.name == clip.name) {
            // Homonym retargeted from the source: the effective metadata
            // (duration/fps) is the source clip that actually plays.
            own.duration_s = clip.duration_s;
            own.fps = clip.fps;
            own.root_motion = root_motion_of(&clip.name);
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

/// Union of the target's own clip list with every accumulated retarget
/// transfer on `binding`: each per-clip entry contributes only its sent
/// source-only clip name, and a legacy model-wide binding contributes all
/// source-only clips. Target rows are preserved in order; source-only
/// clips are appended once.
fn merge_retarget_clip_infos(
    target_clips: &[ModelClipInfoEvent],
    binding: &ModelAnimationBinding,
    target_asset: &ModelAsset,
    root_motion_of: impl Fn(&str) -> bool,
) -> Vec<ModelClipInfoEvent> {
    let mut merged = target_clips.to_vec();
    for (source_asset, retarget_clip) in binding.retarget_pairs() {
        merged = merge_source_clip_infos(
            &merged,
            Some(source_asset),
            target_asset,
            retarget_clip,
            &root_motion_of,
        );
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
            uploaded_parts: Vec::with_capacity(parts_len),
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
            upload.uploaded_parts.push(UploadedSkinnedPart {
                mesh: gpu_mesh,
                joint_count: authored_joint_count(&part.mesh.vertices),
            });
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
            uploaded_parts,
            ..
        } = upload;
        let fallback_layer = self.fallback_layer;

        // Retarget durable: sobrevive al re-bind (reemplazo de modelo y
        // restore diferido del jugador). Manda el estado de sesión
        // (`retarget_source_by_entity`, que acumula todos los envíos); si no
        // hay entrada de sesión, se conserva el del binding anterior de esta
        // misma entidad (lista + fuente model-wide legacy).
        let session_retarget = self.retarget_source_by_entity.get(&id).cloned();
        let retarget_state = match session_retarget {
            Some(state) => state,
            None => self
                .model_animation_bindings
                .get(&id)
                .map(ModelAnimationBinding::retarget_state)
                .unwrap_or_default(),
        };
        let model_wide_source = retarget_state
            .model_wide
            .clone()
            .filter(|key| !key.trim().is_empty());
        let retarget_model_wide = model_wide_source.map(|key| RetargetModelWideBinding {
            source_asset: self.cached_retarget_source_asset(&key),
            source_model_id: key,
        });
        let retarget_clips: Vec<RetargetClipBinding> = retarget_state
            .clips
            .iter()
            .filter(|entry| {
                !entry.clip.trim().is_empty() && !entry.source_model_id.trim().is_empty()
            })
            .map(|entry| RetargetClipBinding {
                clip: entry.clip.clone(),
                source_model_id: entry.source_model_id.clone(),
                source_asset: self.cached_retarget_source_asset(&entry.source_model_id),
            })
            .collect();

        // Any previous binding for this entity is replaced: free its GPU
        // meshes (stable slots) before storing the newly uploaded parts.
        if let Some(old_binding) = self.model_animation_bindings.remove(&id) {
            self.release_skinned_gpu_indices(&old_binding.part_gpu_indices);
        }
        let mut part_gpu_indices = Vec::with_capacity(uploaded_parts.len());
        for part in uploaded_parts {
            let gpu_idx = select_skinned_gpu_slot(&self.skinned_gpu_meshes);
            let entry = GpuSkinnedMeshEntry {
                mesh: Some(part.mesh),
                joint_palette: vec![Mat4::IDENTITY.to_cols_array_2d(); MAX_JOINTS],
                joint_count: part.joint_count,
            };
            if gpu_idx < self.skinned_gpu_meshes.len() {
                self.skinned_gpu_meshes[gpu_idx] = entry;
            } else {
                self.skinned_gpu_meshes.push(entry);
            }
            part_gpu_indices.push(gpu_idx);
        }
        let parts_len = part_gpu_indices.len();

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
            retarget_model_wide,
            retarget_clips,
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

        // La lista emitida incluye los clips solo-en-origen de todos los
        // envíos acumulados cuando el gate de retarget pasa para cada par
        // (el homónimo se queda con la fila del target, que reproducirá
        // retargeteado solo si está registrado como enviado).
        let clips = merge_retarget_clip_infos(&clips, &binding, &asset, |name| {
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
            &binding,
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
        let clip_meta = match target_asset {
            Some(target) => merge_retarget_clip_infos(&clip_meta, binding, &target, root_motion_of),
            None => clip_meta,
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
    /// tocar disco. Si el modelo es un personaje jugable, la variante
    /// renderizada es `::play_character` (normalizada a ~1.7 m); se prefiere
    /// esa variante para que la fuente del retarget comparta el mismo espacio
    /// normalizado/enderezado que se ve en pantalla, y solo se cae a la clave
    /// base cuando la variante de jugador no está cacheada.
    pub fn cached_retarget_source_asset(&self, source_key: &str) -> Option<Arc<ModelAsset>> {
        use crate::engine3d::config_3d::static_model_cache::{
            play_character_base_key, play_character_cache_key,
        };
        let key = self.model_cache_key(source_key);
        let base = play_character_base_key(&key).unwrap_or(&key);
        let play_key = play_character_cache_key(base);
        if let Some(asset) = self.model_assets.get(&play_key) {
            return Some(Arc::clone(asset));
        }
        self.model_assets.get(&key).map(Arc::clone)
    }

    /// Spawns non-blocking CPU `.raiasset` loads for every retarget source of
    /// `state` that is not yet in `model_assets` (restore path: the source
    /// entity may no longer exist, only its durable model key). Results land
    /// in `model_assets` and `poll_retarget_source_loads` triggers
    /// `model_clips_ready` re-emission.
    fn request_retarget_sources_warmup(&mut self, state: &EntityRetarget) {
        for source_key in retarget_sources_to_warmup(state) {
            if self.cached_retarget_source_asset(&source_key).is_some() {
                continue;
            }
            let key = self.model_cache_key(&source_key);
            if self.retarget_source_loads_inflight.contains(&key) {
                continue;
            }
            let Some(path) = self.retarget_source_raiasset_path(&key) else {
                continue;
            };
            let tx = self.retarget_source_load_tx.clone();
            self.retarget_source_loads_inflight.insert(key.clone());
            if spawn_retarget_source_load(tx, key.clone(), path).is_err() {
                self.retarget_source_loads_inflight.remove(&key);
            }
        }
    }

    /// Drains finished async retarget-source loads (non-blocking), registers
    /// the loaded assets and refreshes bindings/clip lists that reference
    /// them (`model_clips_ready` includes source-only clips again).
    pub fn poll_retarget_source_loads(&mut self) -> bool {
        let mut arrived: Vec<RetargetSourceLoadResult> = Vec::new();
        while let Ok(result) = self.retarget_source_load_rx.try_recv() {
            arrived.push(result);
        }
        if arrived.is_empty() {
            return false;
        }
        let mut changed = false;
        for result in arrived {
            self.retarget_source_loads_inflight.remove(&result.key);
            if let Some(asset) = result.asset {
                self.model_assets.insert(result.key, Arc::clone(&asset));
                changed = true;
            }
        }
        if !changed {
            return false;
        }
        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        let mut any_refreshed = false;
        for id in ids {
            if self
                .model_animation_bindings
                .get(&id)
                .is_some_and(ModelAnimationBinding::has_retarget)
                && self.resolve_binding_retarget_source(id)
            {
                self.resend_model_clips_ready(id);
                any_refreshed = true;
            }
        }
        any_refreshed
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

    /// Refresca la caché `Arc` de cada fuente de retarget del binding desde
    /// su `source_model_id` cuando difiere de la entrada viva de
    /// `model_assets` (asset recargado o cargado después que el binding).
    /// Devuelve `true` si cambió la caché. Sin disco: para el tick.
    pub fn resolve_binding_retarget_source(&mut self, id: EntityId) -> bool {
        let Some(binding) = self.model_animation_bindings.get(&id).cloned() else {
            return false;
        };
        let mut keys: Vec<String> = binding
            .retarget_source_model_ids()
            .map(str::to_string)
            .collect();
        keys.sort();
        keys.dedup();
        let mut updates: Vec<(String, Arc<ModelAsset>)> = Vec::new();
        for key in keys {
            let Some(current) = self.cached_retarget_source_asset(&key) else {
                continue;
            };
            let stale = binding.retarget_model_wide.as_ref().is_some_and(|wide| {
                wide.source_model_id == key
                    && wide
                        .source_asset
                        .as_ref()
                        .is_none_or(|asset| !Arc::ptr_eq(asset, &current))
            }) || binding.retarget_clips.iter().any(|entry| {
                entry.source_model_id == key
                    && entry
                        .source_asset
                        .as_ref()
                        .is_none_or(|asset| !Arc::ptr_eq(asset, &current))
            });
            if stale {
                updates.push((key, current));
            }
        }
        if updates.is_empty() {
            return false;
        }
        if let Some(binding) = self.model_animation_bindings.get_mut(&id) {
            for (key, asset) in updates {
                if let Some(wide) = binding
                    .retarget_model_wide
                    .as_mut()
                    .filter(|wide| wide.source_model_id == key)
                {
                    wide.source_asset = Some(Arc::clone(&asset));
                }
                for entry in binding
                    .retarget_clips
                    .iter_mut()
                    .filter(|entry| entry.source_model_id == key)
                {
                    entry.source_asset = Some(Arc::clone(&asset));
                }
            }
        }
        true
    }

    /// Current retarget configuration of an entity (session map first, then
    /// the live binding as fallback).
    fn current_entity_retarget(&self, id: EntityId) -> EntityRetarget {
        if let Some(state) = self.retarget_source_by_entity.get(&id) {
            return state.clone();
        }
        self.model_animation_bindings
            .get(&id)
            .map(ModelAnimationBinding::retarget_state)
            .unwrap_or_default()
    }

    /// Mirrors `state` into the live binding of `id` (if any), resolving
    /// every source key from `model_assets` plus an optional freshly
    /// resolved `(key, asset)` override from the validated command path.
    fn apply_retarget_state_to_binding(
        &mut self,
        id: EntityId,
        state: &EntityRetarget,
        resolved: Option<(&str, Arc<ModelAsset>)>,
    ) {
        let Some(binding) = self.model_animation_bindings.get(&id).cloned() else {
            return;
        };
        let mut assets: HashMap<String, Arc<ModelAsset>> = HashMap::new();
        if let Some(wide) = &binding.retarget_model_wide
            && let Some(asset) = &wide.source_asset
        {
            assets.insert(wide.source_model_id.clone(), Arc::clone(asset));
        }
        for entry in &binding.retarget_clips {
            if let Some(asset) = &entry.source_asset {
                assets
                    .entry(entry.source_model_id.clone())
                    .or_insert_with(|| Arc::clone(asset));
            }
        }
        if let Some((key, asset)) = resolved {
            assets.insert(key.to_string(), asset);
        }
        let mut keys: Vec<String> = state.model_wide.iter().cloned().collect();
        keys.extend(
            state
                .clips
                .iter()
                .map(|entry| entry.source_model_id.clone()),
        );
        keys.sort();
        keys.dedup();
        for key in keys {
            if !assets.contains_key(&key)
                && let Some(asset) = self.cached_retarget_source_asset(&key)
            {
                assets.insert(key, asset);
            }
        }
        let retarget_model_wide = state
            .model_wide
            .as_ref()
            .map(|key| RetargetModelWideBinding {
                source_model_id: key.clone(),
                source_asset: assets.get(key).cloned(),
            });
        let retarget_clips = state
            .clips
            .iter()
            .map(|entry| RetargetClipBinding {
                clip: entry.clip.clone(),
                source_model_id: entry.source_model_id.clone(),
                source_asset: assets.get(&entry.source_model_id).cloned(),
            })
            .collect();
        if let Some(binding) = self.model_animation_bindings.get_mut(&id) {
            binding.retarget_model_wide = retarget_model_wide;
            binding.retarget_clips = retarget_clips;
        }
    }

    /// Fija/añade una fuente de retarget en una entidad (comando del editor
    /// y restore de `.save`). Cada envío con `retarget_clip = Some(clip)`
    /// añade (o actualiza por nombre) una entrada acumulada, preservando los
    /// envíos anteriores; `None` fija la fuente model-wide legacy. Con
    /// `validate = true` exige binding skinned y gate de retarget (camino
    /// del comando); el restore registra el estado completo sin fallar la
    /// carga si la fuente aún no está disponible.
    ///
    /// Errores del camino validado (códigos estables para el editor):
    /// `entity_not_found`, `target_not_skinned`, `source_unavailable`,
    /// `clip_not_found`, `incompatible_rigs`. No state is modified on error.
    pub fn set_entity_retarget_source(
        &mut self,
        id: EntityId,
        source_key: &str,
        retarget_clip: Option<&str>,
        validate: bool,
    ) -> Result<String, String> {
        let key = self.model_cache_key(source_key);
        // `None` (o vacío) = model-wide, solo compat legacy: el editor
        // siempre envía el nombre del clip confirmado.
        let retarget_clip = retarget_clip
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        let mut resolved_asset: Option<Arc<ModelAsset>> = None;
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
            validate_retarget_clip(&source_asset, retarget_clip.as_deref())?;
            let Some(target_asset) = self.get_model_asset_for_entity(&binding.asset_path, id)
            else {
                return Err("target_not_skinned".to_string());
            };
            if !can_retarget(&source_asset, &target_asset) {
                let diag = retarget_diagnostics(&source_asset, &target_asset);
                log::warn!(
                    "[retarget] rigs incompatibles para entidad {id}: {:?} (fuente {} huesos, target {} huesos, faltan origen {:?}, faltan destino {:?})",
                    diag.rejection_reason,
                    diag.source_missing_required.len(),
                    diag.target_missing_required.len(),
                    diag.source_missing_required,
                    diag.target_missing_required,
                );
                return Err("incompatible_rigs".to_string());
            }
            resolved_asset = Some(source_asset);
        }
        let mut state = self.current_entity_retarget(id);
        match retarget_clip.as_deref() {
            Some(clip) => state.upsert_clip(&key, clip),
            None => state.model_wide = Some(key.clone()),
        }
        self.retarget_source_by_entity.insert(id, state.clone());
        let resolved = resolved_asset.map(|asset| (key.as_str(), asset));
        self.apply_retarget_state_to_binding(id, &state, resolved);
        Ok(key)
    }

    /// Removes one retarget transfer (`clip_name = Some(clip)`) or every
    /// retarget transfer (`None`/empty) from `id`, updates session + live
    /// binding, and returns the removed source key (if any) for the IPC
    /// result. Re-emits `model_clips_ready` without the removed source-only
    /// clips.
    pub fn remove_entity_retarget_source(
        &mut self,
        id: EntityId,
        clip_name: Option<&str>,
    ) -> Result<Option<String>, String> {
        if self.world.get::<Transform>(id).is_none() {
            return Err("entity_not_found".to_string());
        }
        let clip_name = clip_name.map(str::trim).filter(|name| !name.is_empty());
        let mut state = self.entity_retarget_state(id);
        if state.is_empty()
            && !self.retarget_source_by_entity.contains_key(&id)
            && !self.model_animation_bindings.contains_key(&id)
        {
            return Ok(None);
        }
        let removed_source = state.remove_transfer(clip_name);
        if state.is_empty() {
            self.retarget_source_by_entity.remove(&id);
        } else {
            self.retarget_source_by_entity.insert(id, state.clone());
        }
        self.apply_retarget_state_to_binding(id, &state, None);
        let target_asset = self
            .model_animation_bindings
            .get(&id)
            .and_then(|binding| self.get_model_asset_for_entity(&binding.asset_path, id));
        match clip_name {
            Some(clip) => {
                // Drop a stale root-motion flag for the removed source-only clip
                // (target's own clip flags for homonyms are preserved).
                let target_has_clip = target_asset
                    .as_deref()
                    .is_some_and(|asset| asset.clips.iter().any(|c| c.name == clip));
                if !target_has_clip && let Some(by_name) = self.root_motion_by_clip.get_mut(&id) {
                    by_name.remove(clip);
                    if by_name.is_empty() {
                        self.root_motion_by_clip.remove(&id);
                    }
                }
                if !target_has_clip && self.model_clip_defaults.get(&id).is_some_and(|d| d == clip)
                {
                    self.model_clip_defaults.remove(&id);
                }
            }
            None => {
                // Removing every transfer: prune root-motion flags and default
                // clip that only belonged to removed source-only clips.
                if let Some(asset) = target_asset.as_deref() {
                    let target_names: std::collections::HashSet<&str> =
                        asset.clips.iter().map(|c| c.name.as_str()).collect();
                    if let Some(by_name) = self.root_motion_by_clip.get_mut(&id) {
                        by_name.retain(|name, _| target_names.contains(name.as_str()));
                        if by_name.is_empty() {
                            self.root_motion_by_clip.remove(&id);
                        }
                    }
                    if self
                        .model_clip_defaults
                        .get(&id)
                        .is_some_and(|d| !target_names.contains(d.as_str()))
                    {
                        self.model_clip_defaults.remove(&id);
                    }
                }
            }
        }
        self.resend_model_clips_ready(id);
        Ok(removed_source)
    }

    /// Aplica el estado de retarget persistido tras un restore: registra la
    /// lista acumulada (o la pareja legacy de clip único) para que el
    /// binding que se cierre después la recoja y, si el binding ya existe y
    /// alguna fuente resolvió en caché, re-emite la lista de clips con la
    /// unión. Un estado guardado vacío limpia cualquier retarget/estado stale
    /// de la entidad. Las fuentes aún no cargadas se calientan de forma
    /// asíncrona desde disco (sin bloquear el hilo del motor).
    pub fn apply_retarget_source_from_restore(
        &mut self,
        id: EntityId,
        source_key: Option<&str>,
        retarget_clip: Option<&str>,
        retarget_clips: &[RetargetClipSource],
        model_wide_source: Option<&str>,
    ) {
        let state = EntityRetarget::from_saved(
            source_key,
            retarget_clip,
            retarget_clips,
            model_wide_source,
        );
        if state.is_empty() {
            self.retarget_source_by_entity.remove(&id);
            let had_retarget = self
                .model_animation_bindings
                .get_mut(&id)
                .is_some_and(reset_binding_retarget);
            if had_retarget {
                self.resend_model_clips_ready(id);
            }
            return;
        }
        self.retarget_source_by_entity.insert(id, state.clone());
        self.apply_retarget_state_to_binding(id, &state, None);
        if self
            .model_animation_bindings
            .get(&id)
            .is_some_and(|binding| !binding.retarget_pairs().is_empty())
        {
            self.resend_model_clips_ready(id);
        }
        self.request_retarget_sources_warmup(&state);
    }

    /// Effective retarget state for saving: the live binding when it carries
    /// retarget configuration, else the session state (mirrors the old
    /// snapshot fallback for deferred swaps/restores).
    pub fn entity_retarget_state(&self, id: EntityId) -> EntityRetarget {
        match self.model_animation_bindings.get(&id) {
            Some(binding) if binding.has_retarget() => binding.retarget_state(),
            _ => self
                .retarget_source_by_entity
                .get(&id)
                .cloned()
                .unwrap_or_default(),
        }
    }

    pub fn unbind_model_animations(&mut self, id: EntityId) {
        if let Some(binding) = self.model_animation_bindings.remove(&id) {
            self.release_skinned_gpu_indices(&binding.part_gpu_indices);
        }
        self.active_model_clips.remove(&id);
        self.model_clip_defaults.remove(&id);
        self.root_motion_by_clip.remove(&id);
        self.bind_pose_uploaded.remove(&id);
    }

    fn release_skinned_gpu_indices(&mut self, indices: &[usize]) {
        for &gpu_idx in indices {
            if let Some(entry) = self.skinned_gpu_meshes.get_mut(gpu_idx) {
                entry.release();
            }
            self.rt_skinned_vertices.remove(&gpu_idx);
        }
        self.rt_skinned_instances
            .retain(|instance| !indices.contains(&instance.gpu_mesh_idx));
    }

    /// Releases every skinned GPU mesh and RT buffer (full scene reset/load clear).
    pub fn release_all_skinned_gpu_meshes(&mut self) {
        for entry in &mut self.skinned_gpu_meshes {
            entry.release();
        }
        self.skinned_gpu_meshes.clear();
        self.rt_skinned_vertices.clear();
        self.rt_skinned_instances.clear();
        self.rt_skinned_triangles.clear();
        self.rt_skinned_materials.clear();
    }

    /// Releases skinned GPU meshes no live binding owns and prunes stale RT buffers.
    pub fn prune_unreferenced_skinned_gpu_meshes(&mut self) {
        let mut live_slots = std::collections::HashSet::new();
        for binding in self.model_animation_bindings.values() {
            live_slots.extend(binding.part_gpu_indices.iter().copied());
        }
        for (gpu_idx, entry) in self.skinned_gpu_meshes.iter_mut().enumerate() {
            if !live_slots.contains(&gpu_idx) && entry.is_live() {
                entry.release();
            }
        }
        let skinned_gpu_meshes = &self.skinned_gpu_meshes;
        self.rt_skinned_vertices.retain(|gpu_idx, _| {
            skinned_gpu_meshes
                .get(*gpu_idx)
                .is_some_and(GpuSkinnedMeshEntry::is_live)
        });
        self.rt_skinned_instances
            .retain(|instance| live_slots.contains(&instance.gpu_mesh_idx));
    }

    pub fn play_model_clip(&mut self, id: EntityId, name: &str, loop_: bool) {
        self.play_model_clip_with_options(id, name, loop_, true, 0.0);
    }

    /// Plays `name`; with `restart = false` a still-playing clip with that
    /// name is a no-op (idempotent scripted `play_animation`), and with
    /// `blend_s > 0` a crossfade from the previous different clip is started
    /// (slerp rotation + lerp translation/scale; root motion blocked while
    /// blending).
    pub fn play_model_clip_with_options(
        &mut self,
        id: EntityId,
        name: &str,
        loop_: bool,
        restart: bool,
        blend_s: f32,
    ) {
        if !restart && model_clip_play_is_noop(self.active_model_clips.get(&id), name) {
            return;
        }
        // La fuente de retarget puede haber cargado después del binding (o
        // haberse recargado): se refresca la caché antes de validar. Si
        // sigue sin resolver y hay clave persistida, un intento con disco
        // calienta el `.raiasset` importado (acción puntual del usuario).
        if self
            .model_animation_bindings
            .get(&id)
            .is_some_and(ModelAnimationBinding::has_retarget)
        {
            self.resolve_binding_retarget_source(id);
            let mut source_keys: Vec<String> = self
                .model_animation_bindings
                .get(&id)
                .map(|binding| {
                    binding
                        .retarget_source_model_ids()
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            source_keys.sort();
            source_keys.dedup();
            let mut warmed = false;
            for key in source_keys {
                if self.cached_retarget_source_asset(&key).is_none()
                    && self.resolve_retarget_source_asset(&key, true).is_some()
                {
                    warmed = true;
                }
            }
            if warmed {
                self.resolve_binding_retarget_source(id);
            }
        }
        let (asset_path, playable) = {
            let Some(binding) = self.model_animation_bindings.get(&id) else {
                return;
            };
            let Some(asset) = self.get_model_asset_for_entity(&binding.asset_path, id) else {
                return;
            };
            // Válido si el clip existe en el target (legacy u homónimo
            // retargeteado cuando es el enviado) o solo en la fuente con el
            // gate superado y siendo el clip enviado (`effective_clip_by_name`
            // devuelve `source: Some` únicamente en ese camino; con
            // transferencia por clip, un nombre solo-en-origen no enviado no
            // resuelve). Sin fuente o con gate fallido y sin clip del target:
            // comportamiento histórico exacto (aviso y no suena).
            let (source_asset, retarget_clip) = binding.retarget_for_clip(name);
            let playable = effective_clip_by_name(source_asset, retarget_clip, &asset, name)
                .is_some_and(|effective| {
                    effective.source.is_some() || asset.clips.iter().any(|c| c.name == name)
                });
            (binding.asset_path.clone(), playable)
        };
        let _ = asset_path;
        if !playable {
            log::warn!("[model_anim] clip '{name}' no encontrado para entidad {id}");
            return;
        }

        let blend_from = if blend_s > 1e-4 {
            self.active_model_clips
                .get(&id)
                .filter(|active| active.is_playing() && active.clip_name != name)
                .map(|active| ClipBlendState {
                    clip_name: active.clip_name.clone(),
                    time_s: active.time_s,
                    loop_: active.loop_,
                    elapsed_s: 0.0,
                    duration_s: blend_s,
                })
        } else {
            None
        };
        self.active_model_clips.insert(
            id,
            ActiveModelClip {
                clip_name: name.to_string(),
                time_s: 0.0,
                loop_,
                playing: true,
                finished: false,
                blend_from,
            },
        );
        self.emit_entity_animation_play_state(id);
    }

    /// Reproduce la siguiente animación del modelo enlazado a una entidad; al
    /// llegar a la última vuelve a la primera. Recorre la lista fusionada
    /// (clips propios + solo-en-origen de los retargets resueltos). Sirve
    /// para cualquier entidad con malla skinned, no solo para la demo.
    pub fn play_next_model_clip(&mut self, id: EntityId) {
        let Some(binding) = self.model_animation_bindings.get(&id) else {
            return;
        };
        let Some(asset) = self.get_model_asset_for_entity(&binding.asset_path, id) else {
            return;
        };
        let names = merged_model_clip_names(&asset, binding);
        if names.is_empty() {
            return;
        }
        let current = self
            .active_model_clips
            .get(&id)
            .map(|a| a.clip_name.as_str());
        let next = current
            .and_then(|name| names.iter().position(|n| n == name))
            .map(|i| (i + 1) % names.len())
            .unwrap_or(0);
        let name = names[next].clone();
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
        self.poll_retarget_source_loads();
        let dt = self.delta_time;
        let mut finished_ids: Vec<EntityId> = Vec::new();

        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        for id in ids {
            // Despawn paths that clear the ECS directly (e.g. worldgen
            // placements) must not keep a binding or its GPU meshes alive.
            if self.world.get::<Transform>(id).is_none() {
                self.retarget_source_by_entity.remove(&id);
                self.unbind_model_animations(id);
                continue;
            }
            // Fuente de retarget cargada/recargada tras el binding: refresco
            // barato (solo `model_assets`, sin disco) y, si la caché cambió,
            // la lista de clips se re-emite con la unión ya disponible.
            if self
                .model_animation_bindings
                .get(&id)
                .is_some_and(ModelAnimationBinding::has_retarget)
                && self.resolve_binding_retarget_source(id)
            {
                self.resend_model_clips_ready(id);
            }
            let (asset_path, part_gpu_indices, lookup) =
                match self.model_animation_bindings.get(&id) {
                    Some(binding) => (
                        binding.asset_path.clone(),
                        binding.part_gpu_indices.clone(),
                        PoseRetargetLookup::from_binding(binding),
                    ),
                    None => continue,
                };
            let asset = match self.get_model_asset_for_entity(&asset_path, id) {
                Some(a) => a,
                None => continue,
            };

            let active_snapshot = self
                .active_model_clips
                .get(&id)
                .filter(|active| active.is_playing())
                .cloned();
            let Some(active_snapshot) = active_snapshot else {
                // Pose bind estática: basta con subirla una vez por enlace. Recalcular
                // toda la paleta de joints cada frame (MAX_JOINTS por pieza) duplicaba
                // el frame time del editor aunque no hubiera animación en curso.
                let bone_physics = self
                    .entity_bone_physics
                    .get(&id)
                    .is_some_and(|entries| !entries.is_empty());
                if bone_physics || !self.bind_pose_uploaded.contains(&id) {
                    self.write_joint_matrices_pose(
                        id,
                        &part_gpu_indices,
                        &asset,
                        &lookup,
                        None,
                        0.0,
                        false,
                        None,
                    );
                    if !bone_physics {
                        self.bind_pose_uploaded.insert(id);
                    }
                }
                continue;
            };
            // Con un clip activo la pose cambia cada frame; al volver a bind hay que reescribirla.
            self.bind_pose_uploaded.remove(&id);

            let clip_name = active_snapshot.clip_name.clone();
            let time_s = active_snapshot.time_s;
            let loop_ = active_snapshot.loop_;
            let (source_asset, retarget_clip) = lookup.for_clip(&clip_name);
            let Some(effective) =
                effective_clip_by_name(source_asset, retarget_clip, &asset, &clip_name)
            else {
                continue;
            };
            let duration_s = effective.clip.duration_s;
            let prev_time = time_s;
            let (new_time, finished) = advance_model_clip_time(time_s, dt, duration_s, loop_);
            if finished {
                finished_ids.push(id);
            }

            let was_blending = active_snapshot.blend_from.is_some();
            let mut updated_blend = active_snapshot.blend_from.clone();
            let mut blend_render: Option<(String, f32, f32)> = None;
            if let Some(blend) = updated_blend.as_mut() {
                let (prev_source, prev_restriction) = lookup.for_clip(&blend.clip_name);
                let prev_effective =
                    effective_clip_by_name(prev_source, prev_restriction, &asset, &blend.clip_name);
                match prev_effective {
                    Some(prev_effective) => {
                        let (prev_new_time, _) = advance_model_clip_time(
                            blend.time_s,
                            dt,
                            prev_effective.clip.duration_s,
                            blend.loop_,
                        );
                        blend.time_s = prev_new_time;
                        blend.elapsed_s += dt;
                        if blend.elapsed_s >= blend.duration_s {
                            updated_blend = None;
                        } else {
                            blend_render = Some((
                                blend.clip_name.clone(),
                                blend.time_s,
                                (blend.elapsed_s / blend.duration_s).clamp(0.0, 1.0),
                            ));
                        }
                    }
                    None => updated_blend = None,
                }
            }
            if let Some(active) = self.active_model_clips.get_mut(&id) {
                active.time_s = new_time;
                active.blend_from = updated_blend;
            }

            let root_motion = self
                .root_motion_by_clip
                .get(&id)
                .and_then(|by_name| by_name.get(&clip_name))
                .copied()
                .unwrap_or(false);
            // Root motion is blocked while a crossfade is in progress.
            let root_motion_active = root_motion && !was_blending;
            let player_driven =
                self.is_play_controller_active() && self.play_character_entity == Some(id);
            if root_motion_active && !player_driven {
                apply_clip_root_motion_to_entity(
                    self,
                    id,
                    &asset,
                    source_asset,
                    retarget_clip,
                    &clip_name,
                    prev_time,
                    dt,
                    loop_,
                );
            }

            let blend_pose = blend_render.as_ref().map(|(name, time, weight)| BlendPose {
                clip_name: name.as_str(),
                time_s: *time,
                weight: *weight,
            });
            self.write_joint_matrices_pose(
                id,
                &part_gpu_indices,
                &asset,
                &lookup,
                Some(&clip_name),
                new_time,
                root_motion_active,
                blend_pose,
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
        binding: &ModelAnimationBinding,
        clip: Option<&AnimationClip>,
        time_s: f32,
    ) {
        let lookup = PoseRetargetLookup::from_binding(binding);
        self.write_joint_matrices_pose(
            entity_id,
            part_gpu_indices,
            asset,
            &lookup,
            clip.map(|clip| clip.name.as_str()),
            time_s,
            false,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn write_joint_matrices_pose(
        &mut self,
        entity_id: EntityId,
        part_gpu_indices: &[usize],
        asset: &ModelAsset,
        lookup: &PoseRetargetLookup,
        clip_name: Option<&str>,
        time_s: f32,
        strip_root_yaw: bool,
        blend: Option<BlendPose<'_>>,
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
            let (source_asset, retarget_clip) = lookup.for_clip(clip_name);
            if let Some(effective) =
                effective_clip_by_name(source_asset, retarget_clip, asset, clip_name)
            {
                apply_clip_to_locals_selected_with_options(
                    effective.source,
                    effective.clip,
                    asset,
                    time_s,
                    &mut local_transforms,
                    strip_root_yaw,
                );
                // Only root-motion playback pins planar XZ and strips yaw:
                // the entity transform owns displacement/turn. In-place clips
                // keep their Hips sway/bob (no per-frame recentering).
                if strip_root_yaw {
                    lock_root_planar_translation_selected(&mut local_transforms, asset, &effective);
                }
                if let Some(blend) = blend {
                    let (prev_source, prev_restriction) = lookup.for_clip(blend.clip_name);
                    if let Some(prev_effective) = effective_clip_by_name(
                        prev_source,
                        prev_restriction,
                        asset,
                        blend.clip_name,
                    ) {
                        let mut prev_locals = asset.bind_local[..joint_count].to_vec();
                        apply_clip_to_locals_selected_with_options(
                            prev_effective.source,
                            prev_effective.clip,
                            asset,
                            blend.time_s,
                            &mut prev_locals,
                            strip_root_yaw,
                        );
                        if strip_root_yaw {
                            lock_root_planar_translation_selected(
                                &mut prev_locals,
                                asset,
                                &prev_effective,
                            );
                        }
                        local_transforms =
                            blend_local_poses(&prev_locals, &local_transforms, blend.weight);
                    }
                }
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
            if let Some(entry) = self.skinned_gpu_meshes.get_mut(gpu_idx)
                && entry.is_live()
            {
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
        let binding = self.model_animation_bindings.get(&entity_id);
        match clip {
            Some(target_clip) => {
                let (source_asset, retarget_clip) = binding
                    .map(|binding| binding.retarget_for_clip(&target_clip.name))
                    .unwrap_or((None, None));
                let effective = effective_clip(source_asset, retarget_clip, asset, target_clip);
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
                let active = self
                    .active_model_clips
                    .get(&entity_id)
                    .filter(|active| active.playing && !active.finished)
                    .cloned();
                let active_source_only = active.and_then(|active| {
                    let (source_asset, retarget_clip) = binding
                        .map(|binding| binding.retarget_for_clip(&active.clip_name))
                        .unwrap_or((None, None));
                    effective_clip_by_name(source_asset, retarget_clip, asset, &active.clip_name)
                        .filter(|effective| effective.source.is_some())
                        .map(|effective| (effective.source, effective.clip, active.time_s))
                });
                match active_source_only {
                    Some((source_asset, clip, active_time)) => {
                        asset_joint_globals_with_clip_selected(
                            source_asset,
                            Some(clip),
                            active_time,
                            asset,
                        )
                    }
                    None => asset_joint_globals_with_clip_selected(None, None, time_s, asset),
                }
            }
        }
    }

    /// Delta del hueso raíz del clip activo del jugador.
    ///
    /// La traslación se devuelve en espacio de mundo (escalada y rotada por el
    /// transform actual de la entidad); la rotación es el delta local ya
    /// reducido a yaw, para componerlo una sola vez con la rotación actual
    /// (`t.rotation * root_rotation`) sin doble giro. Se calcula entre `time_s`
    /// y `time_s + dt`, sumando a través del wrap de loop.
    pub fn root_motion_delta_for_player(&self, dt: f32) -> Option<(Vec3, Quat)> {
        if dt <= 0.0 {
            return None;
        }
        let id = self.play_character_entity?;
        let active = self.active_model_clips.get(&id)?;
        if !active.playing || active.finished {
            return None;
        }
        if active.blending() {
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
        let (source_asset, retarget_clip) = binding.retarget_for_clip(&active.clip_name);
        let effective =
            effective_clip_by_name(source_asset, retarget_clip, &asset, &active.clip_name)?;
        let clip_duration_s = effective.clip.duration_s;
        let (local_delta, local_rot) = root_motion_delta_over_interval(
            source_asset,
            retarget_clip,
            &asset,
            &active.clip_name,
            active.time_s,
            dt,
            clip_duration_s,
            active.loop_,
        )?;

        let t = self.world.get::<Transform>(id)?;
        let scaled = Vec3::new(
            local_delta.x * t.scale.x,
            local_delta.y * t.scale.y,
            local_delta.z * t.scale.z,
        );
        Some((t.rotation * scaled, extract_yaw_quat(local_rot)))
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

/// Left/right counterpart of a humanoid bone (center bones are unchanged).
fn mirror_humanoid_bone(bone: HumanoidBone) -> HumanoidBone {
    use HumanoidBone::*;
    match bone {
        ShoulderL => ShoulderR,
        ShoulderR => ShoulderL,
        UpperArmL => UpperArmR,
        UpperArmR => UpperArmL,
        LowerArmL => LowerArmR,
        LowerArmR => LowerArmL,
        HandL => HandR,
        HandR => HandL,
        UpperLegL => UpperLegR,
        UpperLegR => UpperLegL,
        LowerLegL => LowerLegR,
        LowerLegR => LowerLegL,
        FootL => FootR,
        FootR => FootL,
        ToesL => ToesR,
        ToesR => ToesL,
        Thumb1L => Thumb1R,
        Thumb2L => Thumb2R,
        Thumb3L => Thumb3R,
        Index1L => Index1R,
        Index2L => Index2R,
        Index3L => Index3R,
        Middle1L => Middle1R,
        Middle2L => Middle2R,
        Middle3L => Middle3R,
        Ring1L => Ring1R,
        Ring2L => Ring2R,
        Ring3L => Ring3R,
        Pinky1L => Pinky1R,
        Pinky2L => Pinky2R,
        Pinky3L => Pinky3R,
        Thumb1R => Thumb1L,
        Thumb2R => Thumb2L,
        Thumb3R => Thumb3L,
        Index1R => Index1L,
        Index2R => Index2L,
        Index3R => Index3L,
        Middle1R => Middle1L,
        Middle2R => Middle2L,
        Middle3R => Middle3L,
        Ring1R => Ring1L,
        Ring2R => Ring2L,
        Ring3R => Ring3L,
        Pinky1R => Pinky1L,
        Pinky2R => Pinky2L,
        Pinky3R => Pinky3L,
        Hips | Spine | Spine1 | Chest | Neck | Head => bone,
    }
}

/// Whether the asset's retarget bind pose comes from its inverse bind
/// matrices (`bind_pose_from_ibm` with a populated unified IBM table) rather
/// than from node-rest hierarchy locals.
fn retarget_uses_ibm_bind(asset: &ModelAsset, joint_count: usize) -> bool {
    asset.bind_pose_from_ibm
        && !asset.inverse_bind.is_empty()
        && asset.inverse_bind.len() >= joint_count
        && (joint_count == 0
            || model_asset::mat4_from_ibm_inverse(&asset.inverse_bind[0]).is_some())
}

/// Canonical bind-pose joint globals for retargeting.
///
/// The pose is evaluated with the *same* formula the renderer uses for
/// animated locals ([`retarget_asset_globals`]) at `locals = bind_local`:
/// - `bind_pose_from_ibm` rigs evaluate `inv(IBM) * local * inv(bind_local)`,
///   so bind globals are `inv(IBM)` (the skin bind pose encoded in the
///   inverse bind matrices).
/// - Every other rig evaluates the scene/glTF hierarchy, so bind globals are
///   the node-rest hierarchy globals (`compute_gltf_joint_worlds` /
///   `compute_joint_globals`).
///
/// Mixing `inv(IBM)` with hierarchy animation globals produces a non-null
/// static delta on every frame (FBX/Sketchfab rigs keep node-rest in a posed
/// stance while their IBM lives in a different mesh/axis frame). Keeping bind
/// and animation in one space makes an animation equal to the rest pose yield
/// an exact identity delta on every mapped bone.
fn retarget_bind_globals(asset: &ModelAsset, joint_count: usize) -> Vec<Mat4> {
    let n = joint_count
        .min(asset.bind_local.len())
        .min(asset.joint_parents.len().min(MAX_JOINTS));
    if retarget_uses_ibm_bind(asset, n) {
        gltf_bind_globals_from_ibm(
            &asset.inverse_bind,
            &asset.bind_local[..n],
            &asset.bind_local[..n],
        )
    } else {
        retarget_asset_globals(asset, &asset.bind_local[..n])
    }
}

/// Animated joint globals in the same space as [`retarget_bind_globals`]:
/// IBM-formula globals for `bind_pose_from_ibm` rigs, scene hierarchy globals
/// otherwise (exactly what `asset_joint_globals_with_locals` feeds the skinning
/// palette).
fn retarget_asset_globals(asset: &ModelAsset, locals: &[Mat4]) -> Vec<Mat4> {
    let n = locals
        .len()
        .min(asset.bind_local.len())
        .min(asset.joint_parents.len().min(MAX_JOINTS));
    if n == 0 {
        return Vec::new();
    }
    if retarget_uses_ibm_bind(asset, n) {
        gltf_bind_globals_from_ibm(&asset.inverse_bind, &asset.bind_local, &locals[..n])
    } else {
        asset_joint_globals_with_locals(asset, &locals[..n])
    }
}

fn bind_global_rotation(global: Mat4) -> Quat {
    let (scale, rotation, _) = global.to_scale_rotation_translation();
    if scale.x.abs() < 1e-7
        || scale.y.abs() < 1e-7
        || scale.z.abs() < 1e-7
        || !rotation.is_finite()
        || rotation.length_squared() < 1e-8
    {
        Quat::IDENTITY
    } else {
        rotation.normalize()
    }
}

fn bind_global_position(global: Mat4) -> Vec3 {
    let p = global.transform_point3(Vec3::ZERO);
    if p.is_finite() { p } else { Vec3::ZERO }
}

/// Bind-pose up axis (Hips -> Head), validated: finite, non-degenerate.
fn bind_up_axis(bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>) -> Option<Vec3> {
    let head = bind_pos(HumanoidBone::Head)?;
    let hips = bind_pos(HumanoidBone::Hips)?;
    let up = head - hips;
    if up.is_finite() && up.length_squared() > 1e-8 {
        Some(up.normalize())
    } else {
        None
    }
}

/// Bind-pose up/forward axes in world space. Forward prefers the toes
/// (`Toes - Foot`), then the asset's XZ facing metadata, then a lateral/up
/// derived direction. The returned frame is orthonormalized; `None` when the
/// skeleton has no usable up or forward axis (then alignment falls back to
/// identity and the height ratio uses +Y).
fn bind_frame_axes(
    asset: &ModelAsset,
    _map: &HumanoidMap,
    bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>,
) -> Option<(Vec3, Vec3)> {
    let up = bind_up_axis(bind_pos)?;

    let mut forward = Vec3::ZERO;
    if let (Some(toes_l), Some(foot_l), Some(toes_r), Some(foot_r)) = (
        bind_pos(HumanoidBone::ToesL),
        bind_pos(HumanoidBone::FootL),
        bind_pos(HumanoidBone::ToesR),
        bind_pos(HumanoidBone::FootR),
    ) {
        forward = (toes_l - foot_l) + (toes_r - foot_r);
    }
    if forward.is_finite() && forward.length_squared() <= 1e-8 {
        let meta = asset.facing_forward_xz;
        if meta.is_finite() && meta.length_squared() > 1e-8 {
            forward = Vec3::new(meta.x, 0.0, meta.y);
        }
    }
    if !forward.is_finite() || forward.length_squared() <= 1e-8 {
        // Derived fallback: lateral (arm or leg span) crossed with up.
        let lateral = match (
            bind_pos(HumanoidBone::UpperArmL),
            bind_pos(HumanoidBone::UpperArmR),
        ) {
            (Some(l), Some(r)) if (l - r).length_squared() > 1e-8 => Some(l - r),
            _ => match (
                bind_pos(HumanoidBone::UpperLegL),
                bind_pos(HumanoidBone::UpperLegR),
            ) {
                (Some(l), Some(r)) if (l - r).length_squared() > 1e-8 => Some(l - r),
                _ => None,
            },
        };
        if let Some(lateral) = lateral {
            forward = lateral.cross(up);
        }
    }
    if !forward.is_finite() {
        return None;
    }
    let forward = forward - up * up.dot(forward);
    if forward.length_squared() <= 1e-8 {
        return None;
    }
    Some((up, forward.normalize()))
}

fn axes_rotation(up: Vec3, forward: Vec3) -> Quat {
    let lateral = up.cross(forward);
    if !lateral.is_finite() || lateral.length_squared() <= 1e-8 {
        return Quat::IDENTITY;
    }
    Quat::from_mat3(&glam::Mat3::from_cols(lateral.normalize(), up, forward)).normalize()
}

/// Direction from the right-side arm/leg toward the left-side one in bind
/// space (the rig's semantic left axis). `None` when neither pair exists.
fn humanoid_lateral_axis(bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>) -> Option<Vec3> {
    let v = match (
        bind_pos(HumanoidBone::UpperArmL),
        bind_pos(HumanoidBone::UpperArmR),
    ) {
        (Some(l), Some(r)) if (l - r).length_squared() > 1e-8 => l - r,
        _ => match (
            bind_pos(HumanoidBone::UpperLegL),
            bind_pos(HumanoidBone::UpperLegR),
        ) {
            (Some(l), Some(r)) if (l - r).length_squared() > 1e-8 => l - r,
            _ => return None,
        },
    };
    v.is_finite().then(|| v.normalize())
}

/// True when the two humanoid bind skeletons are mirrored left↔right
/// (opposite lateral handedness across the same up/forward axes). Some
/// source/target rigs disagree on which X side is "Left" for a +Z-facing
/// character; applying identical world-space limb deltas to a mirrored rest
/// skeleton rotates lateral motion in the wrong direction (arms crossing the
/// body, legs folding inward), so the caller cross-maps L/R bones instead.
fn retarget_skeleton_mirrored(
    source_asset: &ModelAsset,
    source_map: &HumanoidMap,
    source_bind_pos: &impl Fn(HumanoidBone) -> Option<Vec3>,
    target_asset: &ModelAsset,
    target_map: &HumanoidMap,
    target_bind_pos: &impl Fn(HumanoidBone) -> Option<Vec3>,
) -> bool {
    let up = |bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>| -> Option<Vec3> {
        bind_up_axis(bind_pos)
    };
    let forward = |asset: &ModelAsset,
                   map: &HumanoidMap,
                   bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>|
     -> Option<Vec3> {
        let out = bind_frame_axes(asset, map, bind_pos)?;
        Some(out.1)
    };
    let source_pos = |bone: HumanoidBone| source_bind_pos(bone);
    let target_pos = |bone: HumanoidBone| target_bind_pos(bone);
    let (Some(lat_s), Some(up_s), Some(fwd_s)) = (
        humanoid_lateral_axis(&source_pos),
        up(&source_pos),
        forward(source_asset, source_map, &source_pos),
    ) else {
        return false;
    };
    let (Some(lat_t), Some(up_t), Some(fwd_t)) = (
        humanoid_lateral_axis(&target_pos),
        up(&target_pos),
        forward(target_asset, target_map, &target_pos),
    ) else {
        return false;
    };
    let eps = 1e-8;
    let triple_s = up_s.cross(fwd_s).dot(lat_s);
    let triple_t = up_t.cross(fwd_t).dot(lat_t);
    if triple_s.abs() > eps && triple_t.abs() > eps {
        triple_s * triple_t < 0.0
    } else {
        lat_s.dot(lat_t) < 0.0 && up_s.dot(up_t) > 0.0 && fwd_s.dot(fwd_t) > 0.0
    }
}

/// Relative humanoid bind height projected onto the bind `up` axis:
/// `(Head - min(FootL, FootR)) · up` with a Hips fallback when feet are
/// absent. Works for Y-up, Z-up and tilted bind frames; relative to the
/// skeleton itself so displaced model origins cancel out.
fn humanoid_bind_height(up: Vec3, bind_pos: &dyn Fn(HumanoidBone) -> Option<Vec3>) -> Option<f32> {
    if !up.is_finite() || up.length_squared() < 1e-8 {
        return None;
    }
    let up = up.normalize();
    let head = bind_pos(HumanoidBone::Head)?;
    let foot_min = [bind_pos(HumanoidBone::FootL), bind_pos(HumanoidBone::FootR)]
        .into_iter()
        .flatten()
        .map(|p| p.dot(up))
        .fold(f32::INFINITY, f32::min);
    let base = if foot_min.is_finite() {
        foot_min
    } else {
        bind_pos(HumanoidBone::Hips)?.dot(up)
    };
    let height = head.dot(up) - base;
    if height.is_finite() && height.abs() > 1e-4 {
        Some(height.abs())
    } else {
        None
    }
}

/// Shared retarget gate: both maps must resolve every required bone, the
/// source bind array must cover every source joint, and every resolved bone
/// must fall inside its rig's local arrays (`target_locals_len` on the target
/// side). `bind_pose_from_ibm` rigs are supported: their bind pose is read
/// from the inverse bind matrices. Extracted from
/// [`apply_clip_to_locals_retargeted`] so clip selection
/// ([`effective_clip`]) runs under exactly the same validity conditions as
/// the retarget application itself.
fn retarget_gate(
    source_map: &HumanoidMap,
    target_map: &HumanoidMap,
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
    target_locals_len: usize,
) -> bool {
    retarget_gate_reason(
        source_map,
        target_map,
        source_asset,
        target_asset,
        target_locals_len,
    )
    .is_none()
}

/// Returns the stable incompatibility code when the retarget gate fails.
fn retarget_gate_reason(
    source_map: &HumanoidMap,
    target_map: &HumanoidMap,
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
    target_locals_len: usize,
) -> Option<String> {
    if !source_map.is_retargetable() {
        return Some("source_not_retargetable".to_string());
    }
    if !target_map.is_retargetable() {
        return Some("target_not_retargetable".to_string());
    }
    let source_count = source_asset.joint_parents.len().min(MAX_JOINTS);
    if source_asset.bind_local.len() < source_count {
        return Some("source_bind_out_of_bounds".to_string());
    }
    if source_asset.bind_pose_from_ibm
        && !source_asset.inverse_bind.is_empty()
        && source_asset.inverse_bind.len() < source_count
    {
        return Some("source_ibm_out_of_bounds".to_string());
    }
    let target_asset_count = target_asset.joint_parents.len().min(MAX_JOINTS);
    if target_asset.bind_pose_from_ibm
        && !target_asset.inverse_bind.is_empty()
        && target_asset.inverse_bind.len() < target_asset_count
    {
        return Some("target_ibm_out_of_bounds".to_string());
    }
    for bone in HumanoidBone::ALL {
        if let (Some(source_joint), Some(target_joint)) =
            (source_map.get(bone), target_map.get(bone))
        {
            if source_joint >= source_count || source_joint >= source_asset.bind_local.len() {
                return Some("source_joint_out_of_bounds".to_string());
            }
            if target_joint >= target_locals_len || target_joint >= target_asset.bind_local.len() {
                return Some("target_joint_out_of_bounds".to_string());
            }
        }
    }
    None
}

/// Veredicto puro del gate de retarget para un par de rigs: `true` cuando
/// ambos mapas humanoides son retargeteables y los joints resueltos caen
/// dentro de los arrays del target (misma condición que [`retarget_gate`] con
/// el largo local real del target). Lo reutilizan el comando de envío del
/// editor, el merge de clips y la validación de reproducción; no resuelve
/// claves ni toca `State`.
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

/// Diagnostics of a retarget pair (bones resolved/missing, gate verdict and
/// stable rejection reason, IBM bind flags, mirrored L/R mapping, alignment
/// yaw and height ratio). Public for logs and ignored data-driven tests.
#[derive(Clone, Debug, PartialEq)]
pub struct RetargetDiagnostics {
    pub gate_passed: bool,
    pub rejection_reason: Option<String>,
    pub source_resolved: Vec<HumanoidBone>,
    pub source_missing: Vec<HumanoidBone>,
    pub source_missing_required: Vec<HumanoidBone>,
    pub target_resolved: Vec<HumanoidBone>,
    pub target_missing: Vec<HumanoidBone>,
    pub target_missing_required: Vec<HumanoidBone>,
    pub source_bind_pose_from_ibm: bool,
    pub target_bind_pose_from_ibm: bool,
    pub mirrored: bool,
    pub height_ratio: f32,
    pub source_height: f32,
    pub target_height: f32,
    pub alignment: Quat,
    pub mapped_bones: usize,
}

pub fn retarget_diagnostics(
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
) -> RetargetDiagnostics {
    let source_map = HumanoidMap::resolve_asset(source_asset);
    let target_map = HumanoidMap::resolve_asset(target_asset);
    let target_locals_len = target_asset.joint_parents.len().min(MAX_JOINTS);
    let reason = retarget_gate_reason(
        &source_map,
        &target_map,
        source_asset,
        target_asset,
        target_locals_len,
    );
    let plan = build_retarget_plan(
        source_asset,
        target_asset,
        target_locals_len,
        source_map,
        target_map,
        reason.clone(),
    );
    RetargetDiagnostics {
        gate_passed: plan.valid,
        rejection_reason: reason,
        source_resolved: source_map.resolved_bones(),
        source_missing: source_map.missing_bones(),
        source_missing_required: source_map.missing_required(),
        target_resolved: target_map.resolved_bones(),
        target_missing: target_map.missing_bones(),
        target_missing_required: target_map.missing_required(),
        source_bind_pose_from_ibm: source_asset.bind_pose_from_ibm,
        target_bind_pose_from_ibm: target_asset.bind_pose_from_ibm,
        mirrored: plan.mirrored,
        height_ratio: plan.height_ratio,
        source_height: plan.source_height,
        target_height: plan.target_height,
        alignment: plan.alignment,
        mapped_bones: plan.links.len(),
    }
}

struct RetargetBoneLink {
    bone: HumanoidBone,
    source_joint: usize,
    source_bind_rot: Quat,
    target_bind_rot: Quat,
}

/// Non-humanoid target joint (prop/accessory) left out of the humanoid map.
/// `anchor_joint` is its effective socket: the mapped humanoid bone whose
/// retargeted delta drives it. `source_joint` is only a fallback when no
/// target anchor could be resolved.
struct RetargetAccessoryLink {
    target_joint: usize,
    source_joint: Option<usize>,
    anchor_joint: Option<usize>,
}

struct RetargetPlan {
    valid: bool,
    source_count: usize,
    target_count: usize,
    source_ibm: bool,
    target_ibm: bool,
    mirrored: bool,
    alignment: Quat,
    height_ratio: f32,
    source_height: f32,
    target_height: f32,
    /// Source-world lateral axis to reflect the Hips translation across when
    /// the rigs are L/R mirrored (source Left bone sits on the opposite side).
    mirror_lateral_axis: Option<Vec3>,
    links: Vec<RetargetBoneLink>,
    /// Target joint index -> canonical bone (for the target top-down pass).
    target_bone: Vec<Option<HumanoidBone>>,
    /// Target joint index -> index into `links`.
    link_of_target: Vec<Option<usize>>,
    /// Accessory roots (standalone non-humanoid joints) and their attachment.
    accessories: Vec<RetargetAccessoryLink>,
    /// Target joint index -> index into `accessories` when the joint belongs
    /// to an accessory subtree (root itself or its unmapped descendants).
    accessory_of_joint: Vec<Option<usize>>,
    hips_source_joint: Option<usize>,
    hips_target_joint: Option<usize>,
    hips_source_bind_pos: Vec3,
    hips_target_bind_pos: Vec3,
    parents: Vec<Option<usize>>,
    between: Vec<Mat4>,
    prefix: Vec<Mat4>,
    order: Vec<usize>,
    source_bind_globals: Vec<Mat4>,
    target_bind_globals: Vec<Mat4>,
}

impl RetargetPlan {
    fn empty() -> Self {
        Self {
            valid: false,
            source_count: 0,
            target_count: 0,
            source_ibm: false,
            target_ibm: false,
            mirrored: false,
            alignment: Quat::IDENTITY,
            height_ratio: 1.0,
            source_height: 0.0,
            target_height: 0.0,
            mirror_lateral_axis: None,
            links: Vec::new(),
            target_bone: Vec::new(),
            link_of_target: Vec::new(),
            accessories: Vec::new(),
            accessory_of_joint: Vec::new(),
            hips_source_joint: None,
            hips_target_joint: None,
            hips_source_bind_pos: Vec3::ZERO,
            hips_target_bind_pos: Vec3::ZERO,
            parents: Vec::new(),
            between: Vec::new(),
            prefix: Vec::new(),
            order: Vec::new(),
            source_bind_globals: Vec::new(),
            target_bind_globals: Vec::new(),
        }
    }
}

fn build_retarget_plan(
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
    target_locals_len: usize,
    source_map: HumanoidMap,
    target_map: HumanoidMap,
    rejection: Option<String>,
) -> RetargetPlan {
    let mut plan = RetargetPlan::empty();
    let mut source_count = source_asset
        .joint_parents
        .len()
        .min(MAX_JOINTS)
        .min(source_asset.bind_local.len());
    if !source_asset.joint_gltf_nodes.is_empty() {
        source_count = source_count.min(source_asset.joint_gltf_nodes.len());
    }
    let mut target_count = target_asset
        .joint_parents
        .len()
        .min(MAX_JOINTS)
        .min(target_locals_len)
        .min(target_asset.bind_local.len());
    if !target_asset.joint_gltf_nodes.is_empty() {
        target_count = target_count.min(target_asset.joint_gltf_nodes.len());
    }
    plan.source_count = source_count;
    plan.target_count = target_count;
    if rejection.is_some() {
        return plan;
    }
    plan.source_ibm = retarget_uses_ibm_bind(source_asset, source_count);
    plan.target_ibm = retarget_uses_ibm_bind(target_asset, target_count);
    plan.valid = true;
    let (parents, between, prefix, depths) = target_joint_hierarchy(target_asset, target_count);
    let mut order: Vec<usize> = (0..target_count).collect();
    order.sort_by_key(|&ji| depths[ji]);
    plan.parents = parents;
    plan.between = between;
    plan.prefix = prefix;
    plan.order = order;
    plan.target_bone = vec![None; target_count];
    plan.link_of_target = vec![None; target_count];

    let source_bind_globals = retarget_bind_globals(source_asset, source_count);
    let target_bind_globals = retarget_bind_globals(target_asset, target_count);
    plan.source_bind_globals = source_bind_globals.clone();
    plan.target_bind_globals = target_bind_globals.clone();
    let source_pos_for = |bone: HumanoidBone| -> Option<Vec3> {
        let joint = source_map.get(bone)?;
        let global = *source_bind_globals.get(joint)?;
        Some(bind_global_position(global))
    };
    let target_pos_for = |bone: HumanoidBone| -> Option<Vec3> {
        let joint = target_map.get(bone)?;
        let global = *target_bind_globals.get(joint)?;
        Some(bind_global_position(global))
    };
    plan.mirrored = retarget_skeleton_mirrored(
        source_asset,
        &source_map,
        &source_pos_for,
        target_asset,
        &target_map,
        &target_pos_for,
    );
    plan.mirror_lateral_axis = if plan.mirrored {
        humanoid_lateral_axis(&source_pos_for)
    } else {
        None
    };
    let source_axes = bind_frame_axes(source_asset, &source_map, &source_pos_for);
    let target_axes = bind_frame_axes(target_asset, &target_map, &target_pos_for);
    plan.alignment = match (source_axes, target_axes) {
        (Some((up_s, fwd_s)), Some((up_t, fwd_t))) => {
            let q_s = axes_rotation(up_s, fwd_s);
            let q_t = axes_rotation(up_t, fwd_t);
            let aligned = (q_t * q_s.inverse()).normalize();
            if aligned.is_finite() {
                aligned
            } else {
                Quat::IDENTITY
            }
        }
        _ => Quat::IDENTITY,
    };
    let source_up = source_axes
        .map(|(up, _)| up)
        .or_else(|| bind_up_axis(&source_pos_for))
        .unwrap_or(Vec3::Y);
    let target_up = target_axes
        .map(|(up, _)| up)
        .or_else(|| bind_up_axis(&target_pos_for))
        .unwrap_or(Vec3::Y);
    let source_height = humanoid_bind_height(source_up, &source_pos_for);
    let target_height = humanoid_bind_height(target_up, &target_pos_for);
    plan.source_height = source_height.unwrap_or(0.0);
    plan.target_height = target_height.unwrap_or(0.0);
    plan.height_ratio = match (source_height, target_height) {
        (Some(source_h), Some(target_h))
            if source_h > 1e-6
                && target_h > 1e-6
                && source_h.is_finite()
                && target_h.is_finite() =>
        {
            let ratio = target_h / source_h;
            if ratio.is_finite() && ratio > 0.0 {
                if !(0.1..=10.0).contains(&ratio) {
                    log::warn!(
                        "[retarget] ratio de altura extremo {ratio:.4} (origen {source_h:.4}, destino {target_h:.4})"
                    );
                }
                ratio
            } else {
                1.0
            }
        }
        _ => 1.0,
    };

    for bone in HumanoidBone::ALL {
        let source_bone = if plan.mirrored {
            mirror_humanoid_bone(bone)
        } else {
            bone
        };
        let (Some(source_joint), Some(target_joint)) =
            (source_map.get(source_bone), target_map.get(bone))
        else {
            continue;
        };
        if source_joint >= source_count
            || source_joint >= source_bind_globals.len()
            || target_joint >= target_count
            || target_joint >= target_bind_globals.len()
        {
            continue;
        }
        let source_bind_rot = bind_global_rotation(source_bind_globals[source_joint]);
        let target_bind_rot = bind_global_rotation(target_bind_globals[target_joint]);
        let link_index = plan.links.len();
        plan.links.push(RetargetBoneLink {
            bone,
            source_joint,
            source_bind_rot,
            target_bind_rot,
        });
        plan.target_bone[target_joint] = Some(bone);
        plan.link_of_target[target_joint] = Some(link_index);
    }
    let (accessories, accessory_of_joint) =
        build_retarget_accessories(target_asset, source_asset, &plan, &source_map, &depths);
    plan.accessories = accessories;
    plan.accessory_of_joint = accessory_of_joint;
    if let (Some(source_hips), Some(target_hips), Some(src_pos), Some(tgt_pos)) = (
        source_map.get(HumanoidBone::Hips),
        target_map.get(HumanoidBone::Hips),
        source_pos_for(HumanoidBone::Hips),
        target_pos_for(HumanoidBone::Hips),
    ) && target_hips < target_count
        && source_hips < source_count
    {
        plan.hips_source_joint = Some(source_hips);
        plan.hips_target_joint = Some(target_hips);
        plan.hips_source_bind_pos = src_pos;
        plan.hips_target_bind_pos = tgt_pos;
    }
    plan
}

/// Finds the standalone non-humanoid accessory joints of the target rig
/// (props hanging off structural roots, not markers beneath a mapped humanoid
/// bone, not structural ancestors of the skeleton) and builds their
/// attachment links.
///
/// Accessory roots are standalone non-humanoid joints (props hanging off
/// structural roots, not markers beneath a mapped humanoid bone — those
/// already inherit their hierarchy parent/socket — and not structural
/// ancestors of the skeleton). The effective socket of each root is inferred
/// from the target's own clips with robust scoring so dropped/outlier native
/// poses do not break the attachment.
///
/// A target accessory that shares its joint name with an un-mapped source
/// joint keeps a source fallback link, used only when no target anchor exists.
/// When the target has no clip animating the accessory, the anchor falls back
/// to the nearest mapped bone in bind pose.
fn build_retarget_accessories(
    target_asset: &ModelAsset,
    source_asset: &ModelAsset,
    plan: &RetargetPlan,
    source_map: &HumanoidMap,
    depths: &[usize],
) -> (Vec<RetargetAccessoryLink>, Vec<Option<usize>>) {
    let n = plan.target_count;
    if n == 0 {
        return (Vec::new(), Vec::new());
    }
    let mapped: Vec<bool> = (0..n)
        .map(|ji| plan.link_of_target.get(ji).copied().flatten().is_some())
        .collect();

    // Structural ancestors: unmapped joints on the chain above any mapped
    // bone (Armature/scene roots). They keep their bind local like before.
    let mut structural = vec![false; n];
    for ji in 0..n {
        if !mapped[ji] {
            continue;
        }
        let mut cur = ji;
        let mut guard = 0usize;
        while let Some(parent) = plan.parents.get(cur).copied().flatten() {
            guard += 1;
            if guard > n + 1 || parent >= n || parent == cur {
                break;
            }
            if mapped[parent] {
                cur = parent;
                continue;
            }
            if structural[parent] {
                break;
            }
            structural[parent] = true;
            cur = parent;
        }
    }

    // Markers/end bones beneath a mapped humanoid bone: they already follow
    // their animated parent through the hierarchy bind local.
    let mut descendant_of_mapped = vec![false; n];
    for ji in 0..n {
        if mapped[ji] {
            continue;
        }
        let mut cur = ji;
        let mut guard = 0usize;
        while let Some(parent) = plan.parents.get(cur).copied().flatten() {
            guard += 1;
            if guard > n + 1 || parent >= n || parent == cur {
                break;
            }
            if mapped[parent] {
                descendant_of_mapped[ji] = true;
                break;
            }
            cur = parent;
        }
    }

    let mut roots: Vec<usize> = Vec::new();
    for ji in 0..n {
        if mapped[ji] || structural[ji] || descendant_of_mapped[ji] {
            continue;
        }
        let parent_is_structural = match plan.parents.get(ji).copied().flatten() {
            Some(parent) if parent < n && parent != ji => structural[parent],
            _ => true,
        };
        if parent_is_structural {
            roots.push(ji);
        }
    }
    if roots.is_empty() {
        return (Vec::new(), vec![None; n]);
    }

    let mut links: Vec<RetargetAccessoryLink> = Vec::with_capacity(roots.len());
    for root in roots {
        let name = target_asset
            .joint_names
            .get(root)
            .map(String::as_str)
            .unwrap_or("");
        let source_joint =
            find_source_accessory_joint(source_asset, source_map, name, plan.source_count);
        let anchor_joint = choose_accessory_anchor(plan, target_asset, root, depths);
        links.push(RetargetAccessoryLink {
            target_joint: root,
            source_joint,
            anchor_joint,
        });
    }

    let mut accessory_of_joint = vec![None; n];
    for (ai, link) in links.iter().enumerate() {
        let root = link.target_joint;
        for (ji, slot) in accessory_of_joint.iter_mut().enumerate() {
            if slot.is_some() {
                continue;
            }
            let mut cur = ji;
            let mut guard = 0usize;
            loop {
                if cur == root {
                    *slot = Some(ai);
                    break;
                }
                guard += 1;
                if guard > n + 1 {
                    break;
                }
                let Some(parent) = plan.parents.get(cur).copied().flatten() else {
                    break;
                };
                if parent >= n || parent == cur {
                    break;
                }
                cur = parent;
            }
        }
    }
    (links, accessory_of_joint)
}

/// Un-mapped source joint whose name matches an accessory joint on the target.
fn find_source_accessory_joint(
    source_asset: &ModelAsset,
    source_map: &HumanoidMap,
    name: &str,
    source_count: usize,
) -> Option<usize> {
    let wanted = name.trim();
    if wanted.is_empty() {
        return None;
    }
    let limit = source_count
        .min(source_asset.joint_names.len())
        .min(source_asset.bind_local.len());
    for ji in 0..limit {
        if source_map.joints.contains(&Some(ji)) {
            continue;
        }
        let Some(candidate) = source_asset.joint_names.get(ji) else {
            continue;
        };
        if candidate.trim().eq_ignore_ascii_case(wanted) {
            return Some(ji);
        }
    }
    None
}

/// Picks the mapped humanoid bone that rigidly tracks `root` in the target's
/// own clips. Falls back to the nearest mapped bone in bind pose when the
/// target has no clip animating the accessory.
fn choose_accessory_anchor(
    plan: &RetargetPlan,
    target_asset: &ModelAsset,
    root: usize,
    depths: &[usize],
) -> Option<usize> {
    let bind_prop = plan.target_bind_globals.get(root).copied()?;
    let candidates: Vec<usize> = (0..plan.target_count)
        .filter(|&ji| {
            ji < plan.target_bind_globals.len()
                && plan.link_of_target.get(ji).copied().flatten().is_some()
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let target_height = if plan.target_height.is_finite() && plan.target_height > 1e-6 {
        plan.target_height
    } else {
        1.0
    };
    let (bind_prop_scale, bind_prop_rot, bind_prop_pos) = bind_prop.to_scale_rotation_translation();

    // Sample target-own clips that animate the accessory. Near-bind frames carry
    // no attachment evidence and are skipped; native dropped/outlier poses are
    // kept in the sample set and rejected by the robust scoring below.
    let mut samples: Vec<Vec<Mat4>> = Vec::new();
    for clip in target_asset.clips.iter().take(16) {
        if !clip.channels.iter().any(|ch| ch.joint_index == root) {
            continue;
        }
        let duration = clip.duration_s.max(1.0 / 30.0);
        let mut frames: Vec<Vec<Mat4>> = Vec::with_capacity(8);
        for fi in 0..8 {
            let t = duration * fi as f32 / 8.0;
            let globals = asset_joint_globals_with_clip(target_asset, Some(clip), t);
            if globals.len() <= root {
                continue;
            }
            let (anim_scale, anim_rot, anim_pos) = globals[root].to_scale_rotation_translation();
            let moved = (anim_pos - bind_prop_pos).length() > 5e-4 * target_height
                || (anim_rot.is_finite()
                    && bind_prop_rot.is_finite()
                    && anim_rot.length_squared() > 1e-8
                    && bind_prop_rot.length_squared() > 1e-8
                    && anim_rot
                        .normalize()
                        .angle_between(bind_prop_rot.normalize())
                        > 0.05_f32.to_radians())
                || (anim_scale - bind_prop_scale).abs().max_element() > 1e-3;
            if moved {
                frames.push(globals);
            }
        }
        samples.extend(frames);
    }

    if !samples.is_empty() {
        let mut best: Option<(f32, usize, usize, usize)> = None;
        for &ji in &candidates {
            let Some(bind_bone) = plan.target_bind_globals.get(ji).copied() else {
                continue;
            };
            let bind_bone_inv = bind_bone.inverse();
            if !bind_bone_inv.is_finite() {
                continue;
            }
            let mut costs: Vec<f32> = Vec::with_capacity(samples.len());
            let mut valid = true;
            for globals in &samples {
                if ji >= globals.len() || root >= globals.len() {
                    valid = false;
                    break;
                }
                let delta = globals[ji] * bind_bone_inv;
                let predicted = delta * bind_prop;
                let (_, pred_rot, pred_pos) = predicted.to_scale_rotation_translation();
                let (_, act_rot, act_pos) = globals[root].to_scale_rotation_translation();
                if !pred_pos.is_finite() || !act_pos.is_finite() {
                    valid = false;
                    break;
                }
                let pos_err = (pred_pos - act_pos).length() / target_height;
                let rot_err = if pred_rot.is_finite()
                    && act_rot.is_finite()
                    && pred_rot.length_squared() > 1e-8
                    && act_rot.length_squared() > 1e-8
                {
                    pred_rot.normalize().angle_between(act_rot.normalize()) * 0.1
                } else {
                    valid = false;
                    break;
                };
                let cost = pos_err + rot_err;
                if !cost.is_finite() {
                    valid = false;
                    break;
                }
                costs.push(cost);
            }
            if !valid || costs.is_empty() {
                continue;
            }
            costs.sort_by(f32::total_cmp);
            // Lower-quantile + median blend: tolerant to dropped/outlier native
            // frames while still preferring the bone that consistently tracks
            // the accessory across clips.
            let q10 = quantile_cost(&costs, 0.10);
            let q25 = quantile_cost(&costs, 0.25);
            let q50 = quantile_cost(&costs, 0.50);
            let robust_cost = (q10 + q25 + q50) / 3.0;
            let inliers = costs.partition_point(|&cost| cost <= ACCESSORY_ANCHOR_INLIER_COST);
            best = Some(pick_better_robust_anchor(
                best,
                robust_cost,
                inliers,
                ji,
                depths,
            ));
        }
        if let Some((_, _, _, ji)) = best {
            return Some(ji);
        }
    }

    // No target clip evidence: nearest mapped humanoid bone in bind pose.
    let mut best: Option<(f32, usize, usize)> = None;
    for &ji in &candidates {
        let Some(bind_bone) = plan.target_bind_globals.get(ji).copied() else {
            continue;
        };
        let bone_pos = bind_bone.transform_point3(Vec3::ZERO);
        if !bone_pos.is_finite() || !bind_prop_pos.is_finite() {
            continue;
        }
        let dist = (bone_pos - bind_prop_pos).length();
        best = Some(pick_better_anchor(best, dist, ji, depths));
    }
    best.map(|(_, _, ji)| ji)
}

/// Cost of a rigidly attached accessory relative to a candidate anchor bone
/// below which the sample counts as an inlier (normalized position error +
/// 0.1·rotation error in radians).
const ACCESSORY_ANCHOR_INLIER_COST: f32 = 0.015;

fn quantile_cost(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f32 * p).floor() as usize;
    sorted[index.min(sorted.len() - 1)]
}

/// Ranks anchor candidates by robust cost first; near-ties prefer the anchor
/// with more inlier frames, then the shallower bone in the skeleton.
fn pick_better_robust_anchor(
    best: Option<(f32, usize, usize, usize)>,
    cost: f32,
    inliers: usize,
    ji: usize,
    depths: &[usize],
) -> (f32, usize, usize, usize) {
    let depth = depths.get(ji).copied().unwrap_or(0);
    match best {
        None => (cost, inliers, depth, ji),
        Some((best_cost, best_inliers, best_depth, best_ji)) => {
            let better = if (cost - best_cost).abs() > 1e-4 {
                cost < best_cost
            } else if inliers != best_inliers {
                inliers > best_inliers
            } else if depth != best_depth {
                depth < best_depth
            } else {
                ji < best_ji
            };
            if better {
                (cost, inliers, depth, ji)
            } else {
                (best_cost, best_inliers, best_depth, best_ji)
            }
        }
    }
}

fn pick_better_anchor(
    best: Option<(f32, usize, usize)>,
    cost: f32,
    ji: usize,
    depths: &[usize],
) -> (f32, usize, usize) {
    let depth = depths.get(ji).copied().unwrap_or(0);
    match best {
        None => (cost, depth, ji),
        Some((best_cost, best_depth, best_ji)) => {
            if (cost - best_cost).abs() <= 1e-4 {
                if depth < best_depth || (depth == best_depth && ji < best_ji) {
                    (cost.min(best_cost), depth, ji)
                } else {
                    (best_cost, best_depth, best_ji)
                }
            } else if cost < best_cost {
                (cost, depth, ji)
            } else {
                (best_cost, best_depth, best_ji)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RetargetPlanKey {
    source_id: u64,
    target_id: u64,
    target_locals_len: usize,
}

struct RetargetPlanCache {
    entries: HashMap<RetargetPlanKey, Arc<RetargetPlan>>,
    order: std::collections::VecDeque<RetargetPlanKey>,
}

impl RetargetPlanCache {
    const MAX_ENTRIES: usize = 64;

    fn get(&mut self, key: &RetargetPlanKey) -> Option<Arc<RetargetPlan>> {
        self.entries.get(key).cloned()
    }

    fn insert(&mut self, key: RetargetPlanKey, plan: Arc<RetargetPlan>) {
        if !self.entries.contains_key(&key) {
            while self.entries.len() >= Self::MAX_ENTRIES {
                let Some(oldest) = self.order.pop_front() else {
                    break;
                };
                self.entries.remove(&oldest);
            }
            self.order.push_back(key);
        }
        self.entries.insert(key, plan);
    }
}

fn retarget_plan_cache() -> &'static Mutex<RetargetPlanCache> {
    static CACHE: OnceLock<Mutex<RetargetPlanCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(RetargetPlanCache {
            entries: HashMap::new(),
            order: std::collections::VecDeque::new(),
        })
    })
}

fn cached_retarget_plan(
    source_asset: &ModelAsset,
    target_asset: &ModelAsset,
    target_locals_len: usize,
) -> Arc<RetargetPlan> {
    let key = RetargetPlanKey {
        source_id: source_asset.instance_id,
        target_id: target_asset.instance_id,
        target_locals_len,
    };
    if let Ok(mut cache) = retarget_plan_cache().lock()
        && let Some(plan) = cache.get(&key)
    {
        return plan;
    }
    let source_map = HumanoidMap::resolve_asset(source_asset);
    let target_map = HumanoidMap::resolve_asset(target_asset);
    let rejection = retarget_gate_reason(
        &source_map,
        &target_map,
        source_asset,
        target_asset,
        target_locals_len,
    );
    let plan = Arc::new(build_retarget_plan(
        source_asset,
        target_asset,
        target_locals_len,
        source_map,
        target_map,
        rejection,
    ));
    if let Ok(mut cache) = retarget_plan_cache().lock() {
        cache.insert(key, Arc::clone(&plan));
    }
    plan
}

/// Effective parent decomposition of a target rig for world→local
/// conversion: per joint, `(parent_joint, between_bind, prefix_bind,
/// depth)` such that `global(ji) = eff_parent(ji) * local(ji)` with
/// `eff_parent = globals[parent_joint] * between_bind` when a parent joint
/// exists, else `prefix_bind`. On the glTF path (non-empty
/// `joint_gltf_nodes`, where `joint_parents` is all `None`) the parent
/// joint is the nearest joint ancestor in the scene chain and
/// `between_bind`/`prefix_bind` are the products of `gltf_bind_node_local`
/// for the non-joint scene nodes in between — exactly the factors
/// `gltf_scene_global_for_joint` applies around joint locals. On the flat
/// path the parent is `joint_parents[ji]`, `between_bind` is identity and
/// a root's prefix is its `joint_prefix_world` (mirroring
/// `compute_joint_globals`).
fn target_joint_hierarchy(
    asset: &ModelAsset,
    joint_count: usize,
) -> (Vec<Option<usize>>, Vec<Mat4>, Vec<Mat4>, Vec<usize>) {
    let mut parents = vec![None; joint_count];
    let mut between = vec![Mat4::IDENTITY; joint_count];
    let mut prefix = vec![Mat4::IDENTITY; joint_count];
    if !asset.joint_gltf_nodes.is_empty() {
        let node_to_joint: std::collections::HashMap<usize, usize> = asset
            .joint_gltf_nodes
            .iter()
            .enumerate()
            .map(|(ji, &node)| (node, ji))
            .collect();
        for ji in 0..joint_count.min(asset.joint_gltf_nodes.len()) {
            let mut chain: Vec<usize> = Vec::new();
            let mut cur = asset.joint_gltf_nodes[ji];
            let mut parent_joint = None;
            let mut guard = 0usize;
            while let Some(&parent_node) = asset.gltf_scene_parents.get(&cur) {
                guard += 1;
                if guard > 512 {
                    break;
                }
                if let Some(&pj) = node_to_joint.get(&parent_node) {
                    parent_joint = Some(pj);
                    break;
                }
                chain.push(parent_node);
                cur = parent_node;
            }
            // `chain` walks upward; the bind product applies root→down.
            let mut bind_product = Mat4::IDENTITY;
            for &node in chain.iter().rev() {
                bind_product *= asset
                    .gltf_bind_node_local
                    .get(&node)
                    .copied()
                    .unwrap_or(Mat4::IDENTITY);
            }
            parents[ji] = parent_joint;
            if parent_joint.is_some() {
                between[ji] = bind_product;
            } else {
                prefix[ji] = bind_product;
            }
        }
    } else {
        for ji in 0..joint_count {
            let parent = asset
                .joint_parents
                .get(ji)
                .copied()
                .flatten()
                .filter(|&p| p < joint_count && p != ji);
            parents[ji] = parent;
            if parent.is_none() {
                prefix[ji] = asset
                    .joint_prefix_world
                    .get(ji)
                    .copied()
                    .unwrap_or(Mat4::IDENTITY);
            }
        }
    }
    let mut depths = vec![0usize; joint_count];
    for (ji, depth_out) in depths.iter_mut().enumerate() {
        let mut depth = 0usize;
        let mut cur = ji;
        let mut guard = 0usize;
        while let Some(parent) = parents[cur] {
            guard += 1;
            if guard > joint_count + 1 {
                break;
            }
            depth += 1;
            cur = parent;
        }
        *depth_out = depth;
    }
    (parents, between, prefix, depths)
}

/// Desired world matrix of an accessory root. The effective connection to the
/// target skeleton wins: when the accessory has an anchor (hierarchy parent or
/// inferred socket bone) it rigidly follows that anchor's retargeted delta, so
/// a source prop channel that drops the accessory never disconnects it. Only
/// an accessory without any target anchor falls back to transferring the
/// same-named source prop's world delta.
fn accessory_desired_global(
    plan: &RetargetPlan,
    link: &RetargetAccessoryLink,
    target_bind_global: Mat4,
    source_anim_globals: &[Mat4],
    anchor_global: Option<Mat4>,
    yaw_inverse: Quat,
    planar_shift: Vec3,
) -> Option<Mat4> {
    let (bind_scale, bind_rot, bind_pos) = target_bind_global.to_scale_rotation_translation();
    // 1. Effective target socket/anchor: the animation adapts to it.
    if let Some(anchor) = link.anchor_joint
        && let Some(anchor_pose) = anchor_global
        && let Some(anchor_bind) = plan.target_bind_globals.get(anchor).copied()
    {
        let anchor_bind_inv = anchor_bind.inverse();
        if anchor_bind_inv.is_finite() {
            let desired = anchor_pose * anchor_bind_inv * target_bind_global;
            if desired.is_finite() {
                return shifted_accessory_global(desired, planar_shift);
            }
        }
    }
    // 2. Fallback for an accessory with no mapped target anchor: transfer the
    // same-named source prop's world-space delta when it actually moves.
    if let Some(src_joint) = link.source_joint
        && src_joint < source_anim_globals.len()
        && let Some(src_bind) = plan.source_bind_globals.get(src_joint).copied()
    {
        let src_anim = source_anim_globals[src_joint];
        if src_anim.is_finite() && src_bind.is_finite() {
            let (src_bind_scale, src_bind_rot, src_bind_pos) =
                src_bind.to_scale_rotation_translation();
            let (src_anim_scale, src_anim_rot, src_anim_pos) =
                src_anim.to_scale_rotation_translation();
            if src_bind_rot.length_squared() > 1e-8
                && src_anim_rot.length_squared() > 1e-8
                && bind_rot.length_squared() > 1e-8
            {
                let delta_rot = src_anim_rot.normalize() * src_bind_rot.normalize().inverse();
                let delta_unit = delta_rot.normalize();
                let aligned = plan.alignment * delta_rot * plan.alignment.inverse();
                let desired_rot = (yaw_inverse * aligned * bind_rot).normalize();
                let mut delta_pos = src_anim_pos - src_bind_pos;
                if let Some(axis) = plan.mirror_lateral_axis {
                    delta_pos -= axis * (2.0 * delta_pos.dot(axis));
                }
                let desired_pos = bind_pos + plan.alignment * (delta_pos * plan.height_ratio);
                let mut scale = bind_scale;
                for k in 0..3 {
                    let a = src_anim_scale[k];
                    let b = src_bind_scale[k];
                    if a.is_finite() && b.is_finite() && b.abs() > 1e-8 {
                        let v = bind_scale[k] * (a / b);
                        if v.is_finite() && v.abs() > 1e-9 {
                            scale[k] = v;
                        }
                    }
                }
                let target_height = if plan.target_height.is_finite() && plan.target_height > 1e-6 {
                    plan.target_height
                } else {
                    1.0
                };
                let static_delta = delta_pos.length() <= 1e-5 * target_height
                    && delta_unit.w.abs() >= 1.0 - 1e-7
                    && (scale - bind_scale).abs().max_element() <= 1e-5;
                if !static_delta
                    && desired_rot.is_finite()
                    && desired_pos.is_finite()
                    && scale.is_finite()
                {
                    let desired =
                        Mat4::from_scale_rotation_translation(scale, desired_rot, desired_pos);
                    if desired.is_finite()
                        && let Some(shifted) = shifted_accessory_global(desired, planar_shift)
                    {
                        return Some(shifted);
                    }
                }
            }
        }
    }
    None
}

/// Planar XZ displacement of the target Hips in the unlocked retargeted pose;
/// cancelled from accessory desired globals when root motion strips it later.
fn accessory_planar_shift(plan: &RetargetPlan, globals: &[Mat4], strip_root_yaw: bool) -> Vec3 {
    if !strip_root_yaw {
        return Vec3::ZERO;
    }
    let Some(hips) = plan.hips_target_joint else {
        return Vec3::ZERO;
    };
    let Some(global) = globals.get(hips).copied() else {
        return Vec3::ZERO;
    };
    let current = global.to_scale_rotation_translation().2;
    let bind = plan.hips_target_bind_pos;
    if current.is_finite() && bind.is_finite() {
        Vec3::new(current.x - bind.x, 0.0, current.z - bind.z)
    } else {
        Vec3::ZERO
    }
}

/// Cancels the planar root displacement that the root-motion lock removes from
/// the skeleton after retargeting, so anchored accessories stay attached to the
/// in-place body instead of drifting with the raw Hips XZ translation.
fn shifted_accessory_global(desired: Mat4, planar_shift: Vec3) -> Option<Mat4> {
    if planar_shift.length_squared() <= 1e-16 {
        return desired.is_finite().then_some(desired);
    }
    let (scale, rot, pos) = desired.to_scale_rotation_translation();
    let shifted = Mat4::from_scale_rotation_translation(scale, rot, pos - planar_shift);
    shifted.is_finite().then_some(shifted)
}

/// Apply `clip` (authored on `source_asset`) onto the target rig's locals
/// with bind-pose compensation, and report whether the retarget ran.
///
/// Space justification: a joint local here is the parent-space matrix
/// (`global = parent_global * local`, see `compute_joint_globals`), and
/// `apply_clip_to_locals` replaces its TRS with the clip's absolute TRS.
/// Copying that TRS verbatim breaks whenever the two rigs bind a bone with
/// different rotations, so rotations transfer as a **world-space delta**
/// instead: per mapped bone, from the full scene chains
/// ([`asset_joint_globals_with_locals`] on bind and animated locals),
///
/// `delta_rot = anim_source_world_rot * bind_source_world_rot^-1`
/// `aligned_delta = A * delta_rot * A^-1`
/// `target_world_rot = aligned_delta * bind_target_world_rot`
///
/// `A` maps the source bind frame (up/forward axes from the bind skeleton)
/// onto the target bind frame, so a target armature/rig rotated PI or ±90°
/// receives the delta in its own frame. The same `A` rotates the Hips
/// translation delta (and mirrored L/R rigs reflect its lateral component).
/// Bind pose and animated globals are evaluated in the SAME space by
/// [`retarget_asset_globals`]: scene/glTF hierarchy locals for normal rigs
/// (node-rest is the animation reference pose, even when the skin IBM lives
/// in another axis/frame) and the IBM formula for `bind_pose_from_ibm` rigs
/// whose hierarchy is collapsed. The height ratio projects Head/feet onto
/// the bind `up` axis (not fixed world Y). A cached `RetargetPlan` per asset
/// pair holds maps, bind rotations, hierarchy, mirror flag, alignment and
/// relative height ratio.
///
/// Decomposing keeps the target's bind translation/scale (bone length/offset
/// and proportions) for every bone except `Hips`, whose animated translation
/// is re-based on the target bind and scaled by the relative bind-height
/// ratio. `REQUIRED_FOR_RETARGET` only demands core bones: `Spine` (Chest
/// covers torso), `Foot*`, `Spine1`, fingers and other optional bones absent
/// on a side stay in the target bind pose.
///
/// Fallback: if either rig lacks a required humanoid bone, a resolved joint
/// falls outside the local arrays, or the gate rejects the pair, this behaves
/// exactly like the legacy path (`apply_clip_to_locals` on the target locals)
/// and returns `false`.
///
/// Wiring note: the live GPU path (`write_joint_matrices_all_parts`) and
/// [`asset_joint_globals_with_clip_selected`] route through
/// `apply_clip_to_locals_selected`, which calls this function only when
/// the effective selection carries a source asset (the editor's
/// `set_retarget_source` populates the binding, restricted to the sent
/// clip — see `ModelAnimationBinding::retarget_clip`). Sockets and bone
/// picking go through
/// [`State::asset_joint_globals_with_clip_for_entity`]
/// (`entity_sockets::bone_world_transform`,
/// `socket_bone_pick::entity_skeleton_globals`) and inherit this selection
/// when a source is populated. Optional bones the target lacks stay in
/// target bind pose (no fused virtual joints are created).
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
/// that joint. Without a homonymous source clip or without a retargetable
/// map pair, selection falls back to the exact legacy path (target clip,
/// `source = None`, no mixing). If the source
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
    apply_clip_to_locals_retargeted_with_options(
        source_asset,
        clip,
        target_asset,
        time_s,
        target_locals,
        false,
    )
}

/// Retarget with an optional root-yaw strip used by root-motion playback:
/// the yaw of the source locomotion root is removed from the pose so the
/// entity transform carries it instead of rotating the mesh twice.
pub fn apply_clip_to_locals_retargeted_with_options(
    source_asset: &ModelAsset,
    clip: &AnimationClip,
    target_asset: &ModelAsset,
    time_s: f32,
    target_locals: &mut [Mat4],
    strip_root_yaw: bool,
) -> bool {
    let plan = cached_retarget_plan(source_asset, target_asset, target_locals.len());
    if !plan.valid || plan.target_count == 0 {
        apply_clip_to_locals(clip, time_s, target_locals);
        return false;
    }
    let source_count = plan.source_count;
    let target_count = plan.target_count;
    let mut source_locals = source_asset.bind_local[..source_count].to_vec();
    apply_clip_to_locals(clip, time_s, &mut source_locals);
    let source_anim_globals = retarget_asset_globals(source_asset, &source_locals);

    let yaw_inverse = if strip_root_yaw {
        root_yaw_strip(source_asset, clip, &source_anim_globals, &plan)
    } else {
        Quat::IDENTITY
    };

    let mut desired_world: [Option<Quat>; HumanoidBone::COUNT] = [None; HumanoidBone::COUNT];
    for link in &plan.links {
        let (_, source_anim_rot, _) =
            source_anim_globals[link.source_joint].to_scale_rotation_translation();
        if !source_anim_rot.is_finite() || source_anim_rot.length_squared() < 1e-8 {
            continue;
        }
        let source_anim_rot = source_anim_rot.normalize();
        let delta = source_anim_rot * link.source_bind_rot.inverse();
        // Align source bind frame (up/forward) onto the target bind frame:
        // `A * delta * A^-1`, so a target armature/rig rotated PI or ±90°
        // receives the delta in its own frame.
        let aligned = plan.alignment * delta * plan.alignment.inverse();
        let desired = (yaw_inverse * aligned * link.target_bind_rot).normalize();
        if desired.is_finite() {
            desired_world[link.bone.index()] = Some(desired);
        }
    }

    let hips_world_delta = match (plan.hips_source_joint, plan.hips_target_joint) {
        (Some(source_hips), Some(_)) => Some((
            plan.hips_source_bind_pos,
            source_anim_globals[source_hips].transform_point3(Vec3::ZERO),
            plan.hips_target_bind_pos,
        )),
        _ => None,
    };
    let hips_desired_world_pos = |target_bind: Vec3| -> Vec3 {
        match hips_world_delta {
            Some((source_bind, source_anim, _)) => {
                let mut delta = source_anim - source_bind;
                if let Some(axis) = plan.mirror_lateral_axis {
                    // Mirrored L/R rigs need the lateral component reflected
                    // across the sagittal plane; otherwise Hips translation
                    // runs to the wrong side while limb bones are cross-mapped.
                    delta -= axis * (2.0 * delta.dot(axis));
                }
                let desired = target_bind + plan.alignment * (delta * plan.height_ratio);
                if desired.is_finite() {
                    desired
                } else {
                    target_bind
                }
            }
            None => target_bind,
        }
    };

    if plan.target_ibm {
        let mut desired_globals = vec![Mat4::IDENTITY; target_count];
        for &ji in &plan.order {
            if plan.accessory_of_joint.get(ji).copied().flatten().is_some() {
                continue;
            }
            let bind_global = plan
                .target_bind_globals
                .get(ji)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let mapped_bone = plan.link_of_target[ji].map(|li| plan.links[li].bone);
            let parent_motion = plan
                .parents
                .get(ji)
                .copied()
                .flatten()
                .filter(|&parent| parent != ji && parent < desired_globals.len())
                .map(|parent| {
                    let parent_pose = desired_globals[parent];
                    let parent_bind = plan
                        .target_bind_globals
                        .get(parent)
                        .copied()
                        .unwrap_or(Mat4::IDENTITY);
                    parent_pose * parent_bind.inverse()
                });
            let desired_global = if let Some(bone) = mapped_bone {
                let (bind_global_scale, bind_global_rot, bind_global_pos) =
                    bind_global.to_scale_rotation_translation();
                let mut rotation = desired_world[bone.index()].unwrap_or(bind_global_rot);
                if !rotation.is_finite() || rotation.length_squared() < 1e-8 {
                    rotation = bind_global_rot;
                }
                rotation = rotation.normalize();
                let position = if bone == HumanoidBone::Hips {
                    hips_desired_world_pos(bind_global_pos)
                } else if let Some(motion) = parent_motion {
                    let moved = motion.transform_point3(bind_global_pos);
                    if moved.is_finite() {
                        moved
                    } else {
                        bind_global_pos
                    }
                } else {
                    bind_global_pos
                };
                let desired =
                    Mat4::from_scale_rotation_translation(bind_global_scale, rotation, position);
                if desired.is_finite() {
                    desired
                } else {
                    bind_global
                }
            } else if let Some(motion) = parent_motion {
                // Un-mapped descendants inherit the full parent motion
                // (rotation + translation + scale) rigidly on IBM rigs too.
                let desired = motion * bind_global;
                if desired.is_finite() {
                    desired
                } else {
                    bind_global
                }
            } else {
                bind_global
            };
            let local = bind_global.inverse() * desired_global * target_asset.bind_local[ji];
            if local.is_finite() {
                target_locals[ji] = local;
                desired_globals[ji] = desired_global;
            } else {
                desired_globals[ji] = bind_global;
            }
        }
        let planar_shift = accessory_planar_shift(&plan, &desired_globals, strip_root_yaw);
        for &ji in &plan.order {
            let Some(accessory_index) = plan.accessory_of_joint.get(ji).copied().flatten() else {
                continue;
            };
            let link = &plan.accessories[accessory_index];
            let bind_global = plan
                .target_bind_globals
                .get(ji)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let desired_global = if ji == link.target_joint {
                let anchor_global = link
                    .anchor_joint
                    .and_then(|anchor| desired_globals.get(anchor).copied());
                accessory_desired_global(
                    &plan,
                    link,
                    bind_global,
                    &source_anim_globals,
                    anchor_global,
                    yaw_inverse,
                    planar_shift,
                )
            } else {
                plan.parents
                    .get(ji)
                    .copied()
                    .flatten()
                    .filter(|&parent| parent != ji && parent < desired_globals.len())
                    .map(|parent| {
                        let parent_pose = desired_globals[parent];
                        let parent_bind = plan
                            .target_bind_globals
                            .get(parent)
                            .copied()
                            .unwrap_or(Mat4::IDENTITY);
                        let motion = parent_pose * parent_bind.inverse();
                        motion * bind_global
                    })
                    .filter(|desired| desired.is_finite())
            };
            if let Some(desired_global) = desired_global {
                let local = bind_global.inverse() * desired_global * target_asset.bind_local[ji];
                if local.is_finite() {
                    target_locals[ji] = local;
                    desired_globals[ji] = desired_global;
                } else {
                    desired_globals[ji] = bind_global;
                }
            } else {
                desired_globals[ji] = bind_global;
            }
        }
        return true;
    }

    let mut globals = vec![Mat4::IDENTITY; target_count];
    for &ji in &plan.order {
        if plan.accessory_of_joint.get(ji).copied().flatten().is_some() {
            continue;
        }
        let eff_parent = match plan.parents[ji] {
            Some(parent) => globals[parent] * plan.between[ji],
            None => plan.prefix[ji],
        };
        let local = match plan.link_of_target[ji] {
            Some(link_index) => {
                let link = &plan.links[link_index];
                let bone = link.bone;
                let (bind_target_scale, _, bind_target_translation) =
                    target_asset.bind_local[ji].to_scale_rotation_translation();
                // Keep the target's own bind scale and translation for every
                // bone; only Hips carries a retargeted world translation.
                let scale = bind_target_scale;
                let translation = if bone == HumanoidBone::Hips {
                    match hips_world_delta {
                        Some((_, _, target_bind)) => {
                            let desired_world_pos = hips_desired_world_pos(target_bind);
                            let local_pos =
                                eff_parent.inverse().transform_point3(desired_world_pos);
                            if local_pos.is_finite() {
                                local_pos
                            } else {
                                bind_target_translation
                            }
                        }
                        None => bind_target_translation,
                    }
                } else {
                    bind_target_translation
                };
                let (_, parent_rot, _) = eff_parent.to_scale_rotation_translation();
                let parent_rot = if parent_rot.is_finite() && parent_rot.length_squared() > 1e-8 {
                    parent_rot.normalize()
                } else {
                    Quat::IDENTITY
                };
                let rotation = match desired_world[bone.index()] {
                    Some(desired) => {
                        let local_rot = (parent_rot.inverse() * desired).normalize();
                        if local_rot.is_finite() {
                            local_rot
                        } else {
                            target_asset
                                .bind_local
                                .get(ji)
                                .map(|m| m.to_scale_rotation_translation().1)
                                .unwrap_or(Quat::IDENTITY)
                        }
                    }
                    None => target_asset
                        .bind_local
                        .get(ji)
                        .map(|m| m.to_scale_rotation_translation().1)
                        .unwrap_or(Quat::IDENTITY),
                };
                let candidate =
                    Mat4::from_scale_rotation_translation(scale, rotation.normalize(), translation);
                if candidate.is_finite() {
                    candidate
                } else {
                    target_locals[ji]
                }
            }
            None => target_locals[ji],
        };
        target_locals[ji] = local;
        globals[ji] = eff_parent * local;
    }
    let planar_shift = accessory_planar_shift(&plan, &globals, strip_root_yaw);
    for &ji in &plan.order {
        let Some(accessory_index) = plan.accessory_of_joint.get(ji).copied().flatten() else {
            continue;
        };
        let eff_parent = match plan.parents[ji] {
            Some(parent) => globals[parent] * plan.between[ji],
            None => plan.prefix[ji],
        };
        let link = &plan.accessories[accessory_index];
        let local = if ji == link.target_joint {
            let target_bind = plan
                .target_bind_globals
                .get(ji)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let anchor_global = link
                .anchor_joint
                .and_then(|anchor| globals.get(anchor).copied());
            match accessory_desired_global(
                &plan,
                link,
                target_bind,
                &source_anim_globals,
                anchor_global,
                yaw_inverse,
                planar_shift,
            ) {
                Some(desired) => {
                    let candidate = eff_parent.inverse() * desired;
                    if candidate.is_finite() {
                        candidate
                    } else {
                        target_locals[ji]
                    }
                }
                None => target_locals[ji],
            }
        } else {
            target_locals[ji]
        };
        target_locals[ji] = local;
        globals[ji] = eff_parent * local;
    }
    true
}

/// Yaw rotation of the source locomotion root relative to its bind pose,
/// aligned to the target frame. Returns the inverse rotation to strip from
/// every bone of the retargeted pose when root motion owns the turn.
fn root_yaw_strip(
    source_asset: &ModelAsset,
    clip: &AnimationClip,
    source_anim_globals: &[Mat4],
    plan: &RetargetPlan,
) -> Quat {
    let Some(root) = root_joint_index(source_asset, clip) else {
        return Quat::IDENTITY;
    };
    if root >= source_anim_globals.len() || root >= plan.source_bind_globals.len() {
        return Quat::IDENTITY;
    }
    let (_, anim_rot, _) = source_anim_globals[root].to_scale_rotation_translation();
    let (_, bind_rot, _) = plan.source_bind_globals[root].to_scale_rotation_translation();
    if !anim_rot.is_finite()
        || !bind_rot.is_finite()
        || anim_rot.length_squared() < 1e-8
        || bind_rot.length_squared() < 1e-8
    {
        return Quat::IDENTITY;
    }
    let delta = anim_rot.normalize() * bind_rot.normalize().inverse();
    let aligned = plan.alignment * delta * plan.alignment.inverse();
    extract_yaw_quat(aligned).inverse()
}

/// Yaw component of a rotation around world +Y (full 3D rotations applied to
/// the entity are reduced to their upright turning component).
fn extract_yaw_quat(rotation: Quat) -> Quat {
    if !rotation.is_finite() {
        return Quat::IDENTITY;
    }
    let rotation = rotation.normalize();
    let (axis, angle) = rotation.to_axis_angle();
    if axis.y.abs() > 0.999 {
        return Quat::from_rotation_y(if axis.y >= 0.0 { angle } else { -angle });
    }
    let forward = rotation * Vec3::Z;
    if forward.x.abs() < 1e-8 && forward.z.abs() < 1e-8 {
        return Quat::IDENTITY;
    }
    Quat::from_rotation_y(forward.x.atan2(forward.z))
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
/// resolved joints in bounds, IBM binds supported), and the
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
    retarget_clip: Option<&str>,
    target_asset: &'a ModelAsset,
    target_clip: &'a AnimationClip,
) -> EffectiveClip<'a> {
    if let Some(effective) =
        effective_clip_by_name(source_asset, retarget_clip, target_asset, &target_clip.name)
    {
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
/// present, [`retarget_gate`] passes for the pair, the source asset holds
/// a clip with that name, and the per-clip restriction allows it
/// (`retarget_clip` is `None` — model-wide legacy — or equals
/// `clip_name`). Then `clip` is that source clip and `source` is
/// `Some(source_asset)`; `target_clip` is the target's own clip of the
/// same name when it exists (`None` for source-only names).
///
/// Legacy path: no source, gate failure, restriction rejects the name,
/// or no source clip with that name — but the target does hold one, so
/// `clip == target_clip` (the target reference) and `source == None`,
/// the exact pre-existing selection: every non-sent clip plays the
/// target's own animation exactly as if no source were bound.
///
/// `None` overall when neither asset holds the name under a passing path:
/// callers treat that as "not playable" (bind pose / no root motion), never
/// as a license to legacy-apply a source-space clip on the target rig.
fn effective_clip_by_name<'a>(
    source_asset: Option<&'a ModelAsset>,
    retarget_clip: Option<&str>,
    target_asset: &'a ModelAsset,
    clip_name: &str,
) -> Option<EffectiveClip<'a>> {
    let target_clip = target_asset.clips.iter().find(|c| c.name == clip_name);
    let restriction_allows = retarget_clip.is_none_or(|sent| sent == clip_name);
    if restriction_allows && let Some(source) = source_asset {
        let target_joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
        if cached_retarget_plan(source, target_asset, target_joint_count).valid
            && let Some(source_clip) = source.clips.iter().find(|c| c.name == clip_name)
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
/// source is present but either rig is not retargetable,
/// [`apply_clip_to_locals_retargeted`] itself falls back to the exact legacy
/// application and returns `false`, so every non-retarget case is
/// bit-identical to the legacy path by construction.
/// Partial maps are intentional:
/// `HumanoidMap::is_retargetable` (`model_asset/humanoid.rs`,
/// `REQUIRED_FOR_RETARGET`) only requires the core bones — optional ones
/// (`Chest`/`Neck`/`Shoulder*`/`Hand*`/`Toes*`) absent on either side simply
/// stay in the target bind pose.
#[cfg(test)]
fn apply_clip_to_locals_selected(
    source_asset: Option<&ModelAsset>,
    clip: &AnimationClip,
    target_asset: &ModelAsset,
    time_s: f32,
    target_locals: &mut [Mat4],
) -> bool {
    apply_clip_to_locals_selected_with_options(
        source_asset,
        clip,
        target_asset,
        time_s,
        target_locals,
        false,
    )
}

fn apply_clip_to_locals_selected_with_options(
    source_asset: Option<&ModelAsset>,
    clip: &AnimationClip,
    target_asset: &ModelAsset,
    time_s: f32,
    target_locals: &mut [Mat4],
    strip_root_yaw: bool,
) -> bool {
    match source_asset {
        Some(source) => apply_clip_to_locals_retargeted_with_options(
            source,
            clip,
            target_asset,
            time_s,
            target_locals,
            strip_root_yaw,
        ),
        None => {
            apply_clip_to_locals(clip, time_s, target_locals);
            if strip_root_yaw {
                strip_root_yaw_from_locals(target_asset, clip, target_locals);
            }
            false
        }
    }
}

/// Legacy (non-retarget) counterpart of `root_yaw_strip`: removes the yaw of
/// the clip's locomotion root from the target pose in world space, rotating
/// every joint around the root position so the entity transform can own the
/// turn without double rotation.
fn strip_root_yaw_from_locals(asset: &ModelAsset, clip: &AnimationClip, locals: &mut [Mat4]) {
    let joint_count = locals.len().min(asset.joint_parents.len()).min(MAX_JOINTS);
    if joint_count == 0 {
        return;
    }
    let Some(root) = root_joint_index(asset, clip) else {
        return;
    };
    if root >= joint_count {
        return;
    }
    let globals = retarget_asset_globals(asset, &locals[..joint_count]);
    let bind_globals = retarget_bind_globals(asset, joint_count);
    let (Some(anim_global), Some(bind_global)) =
        (globals.get(root).copied(), bind_globals.get(root).copied())
    else {
        return;
    };
    let (_, anim_rot, _) = anim_global.to_scale_rotation_translation();
    let (_, bind_rot, _) = bind_global.to_scale_rotation_translation();
    if !anim_rot.is_finite() || !bind_rot.is_finite() {
        return;
    }
    let yaw = extract_yaw_quat(anim_rot * bind_rot.inverse());
    if yaw.angle_between(Quat::IDENTITY) < 1e-5 {
        return;
    }
    let pivot = anim_global.transform_point3(Vec3::ZERO);
    let pivot_rot = Mat4::from_translation(pivot)
        * Mat4::from_quat(yaw.inverse())
        * Mat4::from_translation(-pivot);
    if retarget_uses_ibm_bind(asset, joint_count) {
        for ji in 0..joint_count.min(globals.len()).min(bind_globals.len()) {
            let desired = pivot_rot * globals[ji];
            let local = bind_globals[ji].inverse() * desired * asset.bind_local[ji];
            if local.is_finite() {
                locals[ji] = local;
            }
        }
        return;
    }
    let (parents, between, prefix, depths) = target_joint_hierarchy(asset, joint_count);
    let mut order: Vec<usize> = (0..joint_count).collect();
    order.sort_by_key(|&ji| depths[ji]);
    let mut new_globals = vec![Mat4::IDENTITY; joint_count];
    for &ji in &order {
        let eff_parent = match parents[ji] {
            Some(parent) => new_globals[parent] * between[ji],
            None => prefix[ji],
        };
        let desired = pivot_rot * globals[ji];
        let local = eff_parent.inverse() * desired;
        if local.is_finite() {
            locals[ji] = local;
            new_globals[ji] = eff_parent * local;
        } else {
            new_globals[ji] = eff_parent * locals[ji];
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
    if keys.len() == 1 || t <= keys[0].time {
        return Some((&keys[0], &keys[0], 0.0));
    }
    let last = keys.len() - 1;
    if t >= keys[last].time {
        return Some((&keys[last], &keys[last], 0.0));
    }
    // Sorted keyframes: binary search for the segment containing `t`.
    let upper = keys.partition_point(|key| key.time <= t);
    let i = upper.saturating_sub(1).min(last);
    if i >= last {
        return Some((&keys[last], &keys[last], 0.0));
    }
    let a = &keys[i];
    let b = &keys[i + 1];
    if t == a.time || b.time <= a.time {
        return Some((a, a, 0.0));
    }
    let span = (b.time - a.time).max(1e-6);
    let alpha = ((t - a.time) / span).clamp(0.0, 1.0);
    Some((a, b, alpha))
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

fn joint_scene_depth(asset: &ModelAsset, ji: usize) -> usize {
    if !asset.joint_gltf_nodes.is_empty() && ji < asset.joint_gltf_nodes.len() {
        let mut cur = asset.joint_gltf_nodes[ji];
        let mut depth = 0usize;
        let mut guard = 0usize;
        while let Some(&parent) = asset.gltf_scene_parents.get(&cur) {
            guard += 1;
            if guard > 512 || parent == cur {
                break;
            }
            cur = parent;
            depth += 1;
        }
        return depth;
    }
    let mut cur = ji;
    let mut depth = 0usize;
    let mut guard = 0usize;
    while let Some(parent) = asset.joint_parents.get(cur).copied().flatten() {
        guard += 1;
        if guard > asset.joint_parents.len().max(1) + 1 || parent == cur {
            break;
        }
        cur = parent;
        depth += 1;
    }
    depth
}

fn is_limb_humanoid_bone(bone: HumanoidBone) -> bool {
    !matches!(
        bone,
        HumanoidBone::Hips
            | HumanoidBone::Spine
            | HumanoidBone::Spine1
            | HumanoidBone::Chest
            | HumanoidBone::Neck
            | HumanoidBone::Head
    )
}

/// Joint que gobierna el desplazamiento del clip.
///
/// Prioridad: Hips/Pelvis con traslación (aunque sea hijo de Armature), luego
/// `root`, luego otro hueso axial / ancestro de Hips. Los huesos de extremidad
/// (brazos, manos, piernas, pies, dedos) y los props/markers no humanoides
/// animados nunca se eligen como raíz aunque todos los nodos del GLB tengan
/// canales TRS. La profundidad usa la cadena real de escena glTF
/// (`gltf_scene_parents`/`joint_gltf_nodes`) cuando `joint_parents` viene vacío.
fn root_joint_index(asset: &ModelAsset, clip: &AnimationClip) -> Option<usize> {
    let map = HumanoidMap::resolve_asset(asset);
    let hips_joint = map.get(HumanoidBone::Hips);
    let has_humanoid_hips = hips_joint.is_some();
    let bone_of = |ji: usize| -> Option<HumanoidBone> {
        HumanoidBone::ALL
            .iter()
            .copied()
            .find(|bone| map.get(*bone) == Some(ji))
    };

    let mut best: Option<(u8, u8, usize, usize)> = None;
    let joint_limit = asset
        .joint_parents
        .len()
        .min(MAX_JOINTS)
        .min(asset.joint_names.len());
    for ji in 0..joint_limit {
        let has_t = clip_has_translation(clip, ji);
        if !has_t && !clip_has_tr(clip, ji) {
            continue;
        }
        let name = asset.joint_names.get(ji).map(String::as_str).unwrap_or("");
        let kind = joint_locomotion_kind(name);
        let bone = bone_of(ji);
        let is_hips = bone == Some(HumanoidBone::Hips);
        let eligible = match bone {
            Some(HumanoidBone::Hips) => true,
            Some(b) if !is_limb_humanoid_bone(b) => true,
            Some(_) => false,
            None => {
                if !has_humanoid_hips {
                    true
                } else {
                    kind <= 1
                        || hips_joint
                            .is_some_and(|hips| hips != ji && is_joint_ancestor(asset, ji, hips))
                }
            }
        };
        if !eligible {
            continue;
        }
        // Sin traslación no puede mover al personaje: va después de cualquier T.
        let translation_rank = if has_t { 0 } else { 1 };
        let kind_rank = if is_hips { 0 } else { kind };
        let score = (
            translation_rank,
            kind_rank,
            joint_scene_depth(asset, ji),
            ji,
        );
        if best.is_none_or(|b| score < b) {
            best = Some(score);
        }
    }
    best.map(|(_, _, _, ji)| ji)
}

/// Target hierarchy globals from the current locals (no IBM shortcut), used
/// by the world-space root lock.
fn target_hierarchy_globals(
    asset: &ModelAsset,
    locals: &[Mat4],
) -> (Vec<Option<usize>>, Vec<Mat4>, Vec<Mat4>, Vec<Mat4>) {
    let joint_count = locals.len().min(asset.joint_parents.len()).min(MAX_JOINTS);
    let (parents, between, prefix, depths) = target_joint_hierarchy(asset, joint_count);
    let mut order: Vec<usize> = (0..joint_count).collect();
    order.sort_by_key(|&ji| depths[ji]);
    let mut globals = vec![Mat4::IDENTITY; joint_count];
    for &ji in &order {
        let eff_parent = match parents[ji] {
            Some(parent) => globals[parent] * between[ji],
            None => prefix[ji],
        };
        globals[ji] = eff_parent * locals[ji];
    }
    (parents, between, prefix, globals)
}

/// Locks the joint's planar (world XZ) translation to its bind world XZ while
/// preserving its world Y (vertical bob/jump). Done in world space through
/// the target parent hierarchy so rigs under a rotated Armature/prefix
/// (e.g. FBX `Su` X-90°) keep vertical motion vertical instead of locking the
/// wrong local axes. The mesh stays in place; root motion applies the XZ
/// displacement to the entity transform.
fn lock_root_planar_translation(locals: &mut [Mat4], asset: &ModelAsset, joint: usize) {
    let joint_count = locals.len().min(asset.joint_parents.len()).min(MAX_JOINTS);
    if joint >= local_count(locals, joint_count) {
        return;
    }
    let Some(bind_local) = asset.bind_local.get(joint).copied() else {
        return;
    };
    let target_count = joint_count.min(asset.bind_local.len());
    if joint >= target_count {
        return;
    }
    if !asset.joint_gltf_nodes.is_empty() && target_count > asset.joint_gltf_nodes.len() {
        return;
    }
    let bind_globals = retarget_bind_globals(asset, target_count);
    let Some(bind_global) = bind_globals.get(joint).copied() else {
        return;
    };
    let bind_world = bind_global_position(bind_global);
    let uses_ibm = retarget_uses_ibm_bind(asset, target_count);
    if uses_ibm {
        let current_globals = retarget_asset_globals(asset, &locals[..target_count]);
        let current_global = current_globals.get(joint).copied().unwrap_or(bind_global);
        let current_world = bind_global_position(current_global);
        let (scale, rotation, _) = current_global.to_scale_rotation_translation();
        let desired_world = Vec3::new(bind_world.x, current_world.y, bind_world.z);
        let desired_global = Mat4::from_scale_rotation_translation(scale, rotation, desired_world);
        let local = bind_global.inverse() * desired_global * bind_local;
        if local.is_finite() {
            locals[joint] = local;
        }
        return;
    }
    let (parents, between, prefix, globals) =
        target_hierarchy_globals(asset, &locals[..target_count]);
    let eff_parent = match parents[joint] {
        Some(parent) => globals[parent] * between[joint],
        None => prefix[joint],
    };
    let current_world = globals[joint].transform_point3(Vec3::ZERO);
    let desired_world = Vec3::new(bind_world.x, current_world.y, bind_world.z);
    let desired_local = eff_parent.inverse().transform_point3(desired_world);
    if !desired_local.is_finite() {
        return;
    }
    let (scale, rotation, _) = locals[joint].to_scale_rotation_translation();
    locals[joint] = Mat4::from_scale_rotation_translation(scale, rotation, desired_local);
}

fn local_count(locals: &[Mat4], joint_count: usize) -> usize {
    locals.len().min(joint_count)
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
fn is_joint_ancestor(asset: &ModelAsset, ancestor: usize, descendant: usize) -> bool {
    if ancestor == descendant {
        return true;
    }
    // Flat `joint_parents` chain.
    let mut cur = descendant;
    let mut guard = 0usize;
    while let Some(parent) = asset.joint_parents.get(cur).copied().flatten() {
        guard += 1;
        if guard > asset.joint_parents.len().max(1) + 1 {
            break;
        }
        if parent == ancestor {
            return true;
        }
        if parent == cur {
            break;
        }
        cur = parent;
    }
    // glTF scene chain through non-joint nodes.
    let (Some(&anc_node), Some(&desc_node)) = (
        asset.joint_gltf_nodes.get(ancestor),
        asset.joint_gltf_nodes.get(descendant),
    ) else {
        return false;
    };
    let mut cur = desc_node;
    let mut guard = 0usize;
    while let Some(&parent) = asset.gltf_scene_parents.get(&cur) {
        guard += 1;
        if guard > 512 {
            break;
        }
        if parent == anc_node {
            return true;
        }
        if parent == cur {
            break;
        }
        cur = parent;
    }
    false
}

fn mapped_target_root_joint(
    source_asset: &ModelAsset,
    source_clip: &AnimationClip,
    target_asset: &ModelAsset,
) -> Option<usize> {
    let source_root = root_joint_index(source_asset, source_clip)?;
    let target_joint_count = target_asset.joint_parents.len().min(MAX_JOINTS);
    let plan = cached_retarget_plan(source_asset, target_asset, target_joint_count);
    if !plan.valid {
        return None;
    }
    // Reuse the retarget plan mapping (handles mirrored L/R and trims
    // non-humanoid props that never own a target slot).
    if let Some(link) = plan
        .links
        .iter()
        .find(|link| link.source_joint == source_root)
    {
        let target_map = HumanoidMap::resolve_asset(target_asset);
        let target_joint = target_map.get(link.bone)?;
        return (target_joint < target_joint_count && target_joint < target_asset.bind_local.len())
            .then_some(target_joint);
    }
    // A non-canonical root/armature joint animated above Hips (e.g. `Root`
    // on FBX rigs) has no canonical counterpart; its motion is carried
    // through the retargeted Hips, so map it to the target Hips: the entity
    // receives the translation and the lock pins Hips instead of losing the
    // root motion entirely.
    let source_map = HumanoidMap::resolve_asset(source_asset);
    if let Some(source_hips) = source_map.get(HumanoidBone::Hips)
        && is_joint_ancestor(source_asset, source_root, source_hips)
    {
        let target_map = HumanoidMap::resolve_asset(target_asset);
        let target_joint = target_map.get(HumanoidBone::Hips)?;
        return (target_joint < target_joint_count && target_joint < target_asset.bind_local.len())
            .then_some(target_joint);
    }
    None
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

/// Composes root deltas (`acc` then `segment`): D_total = D_segment * D_acc.
fn compose_root_delta(acc: Option<(Vec3, Quat)>, segment: (Vec3, Quat)) -> Option<(Vec3, Quat)> {
    let (seg_t, seg_q) = segment;
    let Some((acc_t, acc_q)) = acc else {
        return Some((seg_t, seg_q));
    };
    let translation = seg_q * acc_t + seg_t;
    let rotation = (seg_q * acc_q).normalize();
    (translation.is_finite() && rotation.is_finite()).then_some((translation, rotation))
}

/// Root-motion delta over an interval `[from_t, from_t + dt]`, summing across
/// the clip's loop wrap (including large `dt` spanning several loops). On a
/// non-loop clip the interval clamps at the clip end. Returns `None` when
/// there is no root joint/channel or the sample times are invalid.
fn root_motion_delta_over_interval(
    source_asset: Option<&ModelAsset>,
    retarget_clip: Option<&str>,
    target_asset: &ModelAsset,
    clip_name: &str,
    from_t: f32,
    dt: f32,
    duration_s: f32,
    loop_: bool,
) -> Option<(Vec3, Quat)> {
    if dt <= 0.0 || !dt.is_finite() {
        return None;
    }
    let duration_s = duration_s.max(1e-6);
    let from = from_t.clamp(0.0, duration_s);
    let from = if loop_ && from >= duration_s - 1e-9 {
        0.0
    } else {
        from
    };
    if !loop_ {
        let to = (from + dt).min(duration_s);
        if to <= from {
            return None;
        }
        return root_motion_delta_selected_by_name(
            source_asset,
            retarget_clip,
            target_asset,
            clip_name,
            from,
            to,
        );
    }
    let mut acc: Option<(Vec3, Quat)> = None;
    let mut t = from;
    let mut remaining = dt;
    let mut guard = 0usize;
    while remaining > 1e-9 && guard < 512 {
        guard += 1;
        let step = remaining.min(duration_s - t).max(1e-9);
        let to = (t + step).min(duration_s);
        let seg = root_motion_delta_selected_by_name(
            source_asset,
            retarget_clip,
            target_asset,
            clip_name,
            t,
            to,
        )?;
        acc = compose_root_delta(acc, seg);
        remaining -= step;
        t = if to >= duration_s - 1e-9 { 0.0 } else { to };
    }
    if remaining > 1e-6 {
        // Extremely large dt beyond the segment guard: finish one more partial
        // clamp so the caller still gets a finite delta.
        let to = remaining.min(duration_s);
        let seg = root_motion_delta_selected_by_name(
            source_asset,
            retarget_clip,
            target_asset,
            clip_name,
            0.0,
            to,
        )?;
        acc = compose_root_delta(acc, seg);
    }
    acc
}

fn apply_clip_root_motion_to_entity(
    state: &mut State,
    id: EntityId,
    asset: &ModelAsset,
    source_asset: Option<&ModelAsset>,
    retarget_clip: Option<&str>,
    clip_name: &str,
    from_t: f32,
    dt: f32,
    loop_: bool,
) {
    if dt <= 0.0 {
        return;
    }
    let Some(effective) = effective_clip_by_name(source_asset, retarget_clip, asset, clip_name)
    else {
        return;
    };
    let duration_s = effective.clip.duration_s;
    let Some((delta, rotation)) = root_motion_delta_over_interval(
        source_asset,
        retarget_clip,
        asset,
        clip_name,
        from_t,
        dt,
        duration_s,
        loop_,
    ) else {
        return;
    };
    let Some(transform) = state.world.get_mut::<Transform>(id) else {
        return;
    };
    apply_root_motion_to_transform(transform, delta, rotation);
}

/// Applies a root-motion delta to an entity transform exactly once: planar
/// (XZ) translation in the entity's local frame, and the extracted yaw delta
/// composed onto the rotation. Vertical component is ignored (physics/gravity
/// owns Y for grounded characters).
fn apply_root_motion_to_transform(transform: &mut Transform, delta: Vec3, rotation: Quat) {
    let planar = Vec3::new(delta.x, 0.0, delta.z);
    if planar.length_squared() > 1e-10 {
        let scaled = Vec3::new(
            planar.x * transform.scale.x,
            0.0,
            planar.z * transform.scale.z,
        );
        transform.position += transform.rotation * scaled;
    }
    let local_yaw = extract_yaw_quat(rotation);
    if local_yaw != Quat::IDENTITY {
        transform.rotation = (transform.rotation * local_yaw).normalize();
    }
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
    let globals = retarget_asset_globals(asset, &locals);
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
    let globals = retarget_asset_globals(target_asset, &locals);
    let global = *globals.get(target_joint)?;
    let norm = target_asset.mesh_normalize;
    Some(norm * global * norm.inverse())
}

/// Root-motion delta for a target-side clip selection, applying phase 3b
/// clip/root resolution: under an active retarget (see [`effective_clip`])
/// the locomotion root is resolved on the *source* asset/clip, mapped onto
/// the target rig via [`mapped_target_root_joint`], and the delta is
/// measured between the retargeted target poses at that joint. In every
/// other case — no source, gate failure (non-retargetable map), no
/// homonymous source clip, or a source root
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
    retarget_clip: Option<&str>,
    target_asset: &ModelAsset,
    target_clip: &AnimationClip,
    from_t: f32,
    to_t: f32,
) -> Option<(Vec3, Quat)> {
    if let Some(delta) = root_motion_delta_selected_by_name(
        source_asset,
        retarget_clip,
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
    retarget_clip: Option<&str>,
    target_asset: &ModelAsset,
    clip_name: &str,
    from_t: f32,
    to_t: f32,
) -> Option<(Vec3, Quat)> {
    let effective = effective_clip_by_name(source_asset, retarget_clip, target_asset, clip_name)?;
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

    pub(super) fn test_asset() -> ModelAsset {
        ModelAsset {
            instance_id: model_asset::next_model_asset_id(),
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

    pub(super) fn translation_clip() -> AnimationClip {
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
    use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4, PI};

    // Joint positions shared by the source/target test rigs below:
    // 0 Hips, 1 Spine, 2 Chest, 3 Head, 4/5 UpperArm L/R,
    // 6/7 LowerArm L/R, 8/9 UpperLeg L/R, 10/11 LowerLeg L/R, 12/13 Foot L/R.
    const JOINTS: usize = 14;
    const HIPS: usize = 0;
    const SPINE: usize = 1;
    const HEAD: usize = 3;
    const UPPER_ARM_L: usize = 4;
    const UPPER_ARM_R: usize = 5;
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
            instance_id: model_asset::next_model_asset_id(),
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

        // UpperArmL (flat rig, world == local): the source bone underwent
        // the world rotation RotX90 from its identity bind, so the
        // world-space delta premultiplies RotX90 onto the target bind
        // RotZ90: RotX90 * RotZ90 (X->Z, Y->-X, Z->-Y). A naive copy would
        // keep X->X; the old local-frame delta would give RotZ90 * RotX90.
        let (_, upper_rot, upper_translation) = locals[UPPER_ARM_L].to_scale_rotation_translation();
        assert_vec_close(upper_rot * Vec3::X, Vec3::Z);
        assert_vec_close(upper_rot * Vec3::Y, -Vec3::X);
        assert_vec_close(upper_rot * Vec3::Z, -Vec3::Y);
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
    fn retarget_bind_pose_from_ibm_uses_inverse_bind_bind_pose() {
        // IBM rigs carry TRS ≈ identity in bind_local; the true bind pose
        // lives in the inverse bind matrices. Retarget derives both rigs'
        // bind globals from IBM and transfers the world delta.
        let source_bind_global = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
            Vec3::new(0.25, 0.0, 0.0),
        );
        let mut source = test_asset(&source_names(), vec![Mat4::IDENTITY; JOINTS]);
        source.bind_pose_from_ibm = true;
        source.inverse_bind[UPPER_ARM_L] = source_bind_global.inverse().to_cols_array_2d();

        let mut target = test_asset(&target_names(), vec![Mat4::IDENTITY; JOINTS]);
        target.bind_pose_from_ibm = true;
        assert!(can_retarget(&source, &target));
        assert_eq!(
            retarget_diagnostics(&source, &target).rejection_reason,
            None
        );

        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![rotation_channel(
                UPPER_ARM_L,
                Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            )],
        };

        let mut actual = vec![Mat4::IDENTITY; JOINTS];
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut actual
        ));
        // Source animated global = bind * local (IBM formula); its world
        // delta is `RotZ90 * RotX90 * RotZ90^-1`; target bind is identity.
        let expected_rot = Quat::from_axis_angle(Vec3::Z, FRAC_PI_2)
            * Quat::from_axis_angle(Vec3::X, FRAC_PI_2)
            * Quat::from_axis_angle(Vec3::Z, -FRAC_PI_2);
        let globals = retarget_asset_globals(&target, &actual);
        let (_, got_rot, _) = globals[UPPER_ARM_L].to_scale_rotation_translation();
        assert_vec_close(got_rot * Vec3::X, expected_rot * Vec3::X);
        assert_vec_close(got_rot * Vec3::Z, expected_rot * Vec3::Z);
        assert_ne!(actual[UPPER_ARM_L], Mat4::IDENTITY);
    }

    #[test]
    fn retarget_world_delta_compensates_parent_bind_in_hierarchy() {
        // Chain Hips -> Spine -> UpperArmL (real joint_parents, not flat).
        // The rigs differ ONLY in the parent (Spine) bind rotation: source
        // Spine binds RotX90, target Spine binds identity; UpperArm binds
        // identity on both. The clip keeps Spine at its source bind and
        // rotates UpperArm locally by RotY90.
        //
        // Source UpperArm world goes from RotX90 (bind) to RotX90*RotY90
        // (anim): the world-frame delta it underwent is
        // RotX90*RotY90*RotX-90 = RotZ90 (conjugation moves the Y axis to
        // Z). Premultiplying that delta onto the target bind world
        // (identity) must give RotZ90 in world: X -> Y.
        //
        // The old per-bone local delta gave UpperArm local
        // identity*identity*RotY90 and, with the target Spine at identity,
        // world RotY90 (X -> X): the parent bind mismatch leaked into the
        // child. This test is red under the local method and green under
        // the world-space delta.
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
        target_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        let mut target = test_asset(&target_names(), target_bind.clone());
        target.joint_parents[SPINE] = Some(HIPS);
        target.joint_parents[UPPER_ARM_L] = Some(SPINE);

        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                rotation_channel(SPINE, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
                rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::Y, FRAC_PI_2)),
            ],
        };

        let mut locals = target_bind.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut locals
        ));
        let globals = asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &target);
        let (_, global_upper_rot, _) = globals[UPPER_ARM_L].to_scale_rotation_translation();
        assert_vec_close(global_upper_rot * Vec3::X, Vec3::Y);
        assert_vec_close(global_upper_rot * Vec3::Y, -Vec3::X);
        assert_vec_close(global_upper_rot * Vec3::Z, Vec3::Z);
        assert!(
            (global_upper_rot * Vec3::X - Vec3::X).length() > 0.5,
            "local delta would keep world X->X (RotY90); world delta must compensate the parent bind"
        );

        // Bind preservation in hierarchy: animation equal to the source
        // bind locals on the same chain yields exactly the target bind
        // world rotations (UpperArm identity).
        let bind_clip = AnimationClip {
            name: "bind".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                rotation_channel(SPINE, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
                rotation_channel(UPPER_ARM_L, Quat::IDENTITY),
            ],
        };
        let globals =
            asset_joint_globals_with_clip_retargeted(&source, Some(&bind_clip), 0.0, &target);
        let (_, global_bind_rot, _) = globals[UPPER_ARM_L].to_scale_rotation_translation();
        assert_vec_close(global_bind_rot * Vec3::X, Vec3::X);
        assert_vec_close(global_bind_rot * Vec3::Y, Vec3::Y);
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
            retarget_model_wide: source_asset.map(|asset| RetargetModelWideBinding {
                source_model_id: "test_source".to_string(),
                source_asset: Some(asset),
            }),
            retarget_clips: Vec::new(),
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
            binding.primary_source_asset(),
            &clip,
            &target,
            0.0,
            &mut selected_locals,
        ));
        assert_eq!(selected_locals, expected_locals);

        assert_eq!(
            asset_joint_globals_with_clip_selected(
                binding.primary_source_asset(),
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
        let source = binding.primary_source_asset().expect("source asset");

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
            binding.primary_source_asset(),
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
            binding.primary_source_asset(),
            &clip,
            &target,
            0.0,
            &mut selected_locals,
        ));
        assert_eq!(selected_locals, expected_locals);
        assert_eq!(
            asset_joint_globals_with_clip_selected(
                binding.primary_source_asset(),
                Some(&clip),
                0.0,
                &target,
            ),
            asset_joint_globals_with_clip(&target, Some(&clip), 0.0)
        );

        // An IBM-bind source now retargets using the IBM bind pose.
        let mut ibm_source = test_asset(&source_names(), vec![Mat4::IDENTITY; JOINTS]);
        ibm_source.bind_pose_from_ibm = true;
        let ibm_binding = test_binding(Some(Arc::new(ibm_source)));
        let mut ibm_locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_selected(
            ibm_binding.primary_source_asset(),
            &clip,
            &target,
            0.0,
            &mut ibm_locals,
        ));
        assert_ne!(ibm_locals, expected_locals);
    }

    #[test]
    fn phase3b_without_source_selection_and_root_match_legacy_exactly() {
        let (_source, mut target) = selected_test_rigs();
        target.clips = vec![selected_test_clip()];
        let target_clip = &target.clips[0];
        let binding = test_binding(None);

        let effective = effective_clip(binding.primary_source_asset(), None, &target, target_clip);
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
            root_motion_delta_selected(None, None, &target, target_clip, 0.0, 0.5),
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
        let source_ref = binding.primary_source_asset().expect("source asset");
        let target_clip = &target.clips[0];

        let effective = effective_clip(binding.primary_source_asset(), None, &target, target_clip);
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

        let effective = effective_clip(binding.primary_source_asset(), None, &target, target_clip);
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
                binding.primary_source_asset(),
                None,
                &target,
                target_clip,
                0.0,
                0.5
            ),
            root_motion_delta(&target, target_clip, 0.0, 0.5)
        );

        // An IBM-bind source is now retargeted (bind read from inverse bind
        // matrices), so a homonym still resolves to the source clip.
        let (mut ibm_source, _unused) = selected_test_rigs();
        ibm_source.clips = vec![selected_test_clip()];
        ibm_source.bind_pose_from_ibm = true;
        let ibm_binding = test_binding(Some(Arc::new(ibm_source)));
        let ibm_effective = effective_clip(
            ibm_binding.primary_source_asset(),
            None,
            &target,
            target_clip,
        );
        assert!(ibm_effective.source.is_some());
    }

    #[test]
    fn source_only_clip_resolves_retargeted_by_name() {
        let (mut source, mut target) = selected_test_rigs();
        source.clips = vec![selected_test_clip()];
        target.clips = Vec::new();
        let binding = test_binding(Some(Arc::new(source)));
        let source_ref = binding.primary_source_asset().expect("source asset");

        assert!(can_retarget(source_ref, &target));
        let effective =
            effective_clip_by_name(binding.primary_source_asset(), None, &target, "wave")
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
        assert!(effective_clip_by_name(None, None, &target, "wave").is_none());

        // Gate fallido (origen sin huesos humanoides requeridos): tampoco
        // resuelve, ni como legado.
        source.joint_names = (0..source.joint_names.len())
            .map(|i| format!("bone_{i}"))
            .collect();
        assert!(!can_retarget(&source, &target));
        assert!(effective_clip_by_name(Some(&source), None, &target, "wave").is_none());
        assert!(
            root_motion_delta_selected_by_name(Some(&source), None, &target, "wave", 0.0, 0.5)
                .is_none()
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

        let merged = merge_source_clip_infos(&target_infos, Some(&source), &target, None, |name| {
            name == "wave"
        });
        let names: Vec<&str> = merged.iter().map(|clip| clip.name.as_str()).collect();
        assert_eq!(names, vec!["idle", "wave"]);
        // El homónimo retargeteado publica la duración/fps efectivas del clip
        // origen que realmente se reproduce (el del target quedaba obsoleto).
        assert_eq!(merged[0].duration_s, 1.0);
        assert!(merged[1].root_motion);

        // Sin fuente resoluble, la lista queda intacta (legacy exacto).
        let legacy = merge_source_clip_infos(&target_infos, None, &target, None, |_| true);
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].name, "idle");
        assert_eq!(legacy[0].duration_s, 2.0);
    }

    #[test]
    fn per_clip_transfer_restricts_retarget_to_sent_clip() {
        // Source offers wave (source-only), run (homonym) and jump
        // (source-only); target offers run (homonym) and idle. Sending
        // only "wave" must retarget wave alone: run/idle keep playing the
        // target's own clips, and jump is neither merged nor playable.
        let (mut source, mut target) = selected_test_rigs();
        let named = |name: &str, duration_s: f32| AnimationClip {
            name: name.to_string(),
            duration_s,
            fps: 30.0,
            channels: vec![rotation_channel(
                UPPER_ARM_L,
                Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            )],
        };
        source.clips = vec![named("wave", 1.0), named("run", 2.0), named("jump", 3.0)];
        target.clips = vec![named("run", 4.0), named("idle", 5.0)];
        let source_asset = Arc::new(source);
        let mut binding = test_binding(None);
        binding.retarget_clips = vec![RetargetClipBinding {
            clip: "wave".to_string(),
            source_model_id: "test_source".to_string(),
            source_asset: Some(Arc::clone(&source_asset)),
        }];
        assert!(binding.retarget_applies_to("wave"));
        assert!(!binding.retarget_applies_to("run"));
        let source_ref = binding.primary_source_asset().expect("source asset");
        let (_, sent) = binding.retarget_for_clip("wave");

        // Sent clip: retargeted from the source (source-only here).
        let wave = effective_clip_by_name(Some(source_ref), sent, &target, "wave")
            .expect("sent source-only clip resolves");
        assert!(wave.source.is_some());
        assert!(std::ptr::eq(wave.clip, &source_ref.clips[0]));
        assert!(wave.target_clip.is_none());

        // Non-sent homonym: exact legacy target clip, no source.
        let run = effective_clip_by_name(Some(source_ref), sent, &target, "run")
            .expect("target homonym resolves legacy");
        assert!(run.source.is_none());
        assert!(std::ptr::eq(run.clip, &target.clips[0]));

        // Target-only clip: legacy as if no source were bound.
        let idle = effective_clip_by_name(Some(source_ref), sent, &target, "idle")
            .expect("target-only clip resolves legacy");
        assert!(idle.source.is_none());
        assert!(std::ptr::eq(idle.clip, &target.clips[1]));

        // Non-sent source-only clip: not playable through this binding.
        assert!(effective_clip_by_name(Some(source_ref), sent, &target, "jump").is_none());

        // Model-wide legacy (`None` restriction) keeps the old behavior:
        // the homonym retargets from the source.
        let run_wide = effective_clip_by_name(Some(source_ref), None, &target, "run")
            .expect("model-wide homonym resolves");
        assert!(run_wide.source.is_some());
        assert!(std::ptr::eq(run_wide.clip, &source_ref.clips[1]));

        // Clip list merge is equally restricted: only the sent clip is
        // appended; jump never enters the receiver's panel.
        let target_infos: Vec<ModelClipInfoEvent> = target
            .clips
            .iter()
            .map(|c| ModelClipInfoEvent {
                name: c.name.clone(),
                duration_s: c.duration_s,
                fps: c.fps,
                root_motion: false,
            })
            .collect();
        let merged =
            merge_source_clip_infos(&target_infos, Some(source_ref), &target, sent, |name| {
                name == "wave"
            });
        let names: Vec<&str> = merged.iter().map(|clip| clip.name.as_str()).collect();
        assert_eq!(names, vec!["run", "idle", "wave"]);
        assert!(merged[2].root_motion);
        let merged_wide =
            merge_source_clip_infos(&target_infos, Some(source_ref), &target, None, |_| false);
        let names_wide: Vec<&str> = merged_wide.iter().map(|clip| clip.name.as_str()).collect();
        assert_eq!(names_wide, vec!["run", "idle", "wave", "jump"]);
    }

    #[test]
    fn entity_retarget_from_saved_prefers_clip_list_and_falls_back_to_legacy_pair() {
        let list = vec![
            RetargetClipSource {
                clip: "wave".to_string(),
                source_model_id: "model_hero".to_string(),
            },
            RetargetClipSource {
                clip: "jump".to_string(),
                source_model_id: "model_other".to_string(),
            },
        ];
        let state = EntityRetarget::from_saved(Some("model_legacy"), Some("run"), &list, None);
        assert_eq!(state.model_wide, None);
        assert_eq!(state.clips, list);

        // Saves de clip único (sin lista): la pareja singular se convierte
        // en una entrada por clip.
        let single = EntityRetarget::from_saved(Some("model_hero"), Some("wave"), &[], None);
        assert_eq!(single.model_wide, None);
        assert_eq!(
            single.clips,
            vec![RetargetClipSource {
                clip: "wave".to_string(),
                source_model_id: "model_hero".to_string(),
            }]
        );

        // `retarget_clip = null` es la fuente model-wide legacy.
        let wide = EntityRetarget::from_saved(Some("model_hero"), None, &[], None);
        assert_eq!(wide.model_wide.as_deref(), Some("model_hero"));
        assert!(wide.clips.is_empty());

        // Model-wide legacy + lista acumulada conviven (save antiguo que
        // después recibió un envío por clip); la clave explícita conserva
        // la fuente model-wide aunque la pareja singular apunte al último
        // envío.
        let wide_plus_list =
            EntityRetarget::from_saved(Some("model_other"), Some("run"), &list, Some("model_hero"));
        assert_eq!(wide_plus_list.model_wide.as_deref(), Some("model_hero"));
        assert_eq!(wide_plus_list.clips, list);

        let none = EntityRetarget::from_saved(None, None, &[], None);
        assert!(none.is_empty());
    }

    #[test]
    fn accumulated_per_clip_transfers_keep_previous_sends() {
        // Sending "wave" then "jump" to the same target accumulates both
        // entries: the second send must not replace the first one, the
        // target's own clips stay untouched, and unsent source clips never
        // enter the list.
        let (mut source, mut target) = selected_test_rigs();
        let named = |name: &str, duration_s: f32| AnimationClip {
            name: name.to_string(),
            duration_s,
            fps: 30.0,
            channels: vec![rotation_channel(
                UPPER_ARM_L,
                Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            )],
        };
        source.clips = vec![named("wave", 1.0), named("run", 2.0), named("jump", 3.0)];
        target.clips = vec![named("idle", 5.0)];
        let source_asset = Arc::new(source);
        let target_infos: Vec<ModelClipInfoEvent> = target
            .clips
            .iter()
            .map(|c| ModelClipInfoEvent {
                name: c.name.clone(),
                duration_s: c.duration_s,
                fps: c.fps,
                root_motion: false,
            })
            .collect();

        let mut state = EntityRetarget::default();
        state.upsert_clip("source_model", "wave");
        state.upsert_clip("source_model", "jump");
        // Re-sending the same clip replaces its source instead of duplicating.
        state.upsert_clip("other_model", "wave");
        assert_eq!(state.clips.len(), 2);
        assert_eq!(state.clips[0].source_model_id, "other_model");
        state.upsert_clip("source_model", "wave");

        let mut binding = test_binding(None);
        binding.retarget_clips = state
            .clips
            .iter()
            .map(|entry| RetargetClipBinding {
                clip: entry.clip.clone(),
                source_model_id: entry.source_model_id.clone(),
                source_asset: Some(Arc::clone(&source_asset)),
            })
            .collect();
        let source_ref = binding.primary_source_asset().expect("source asset");
        for name in ["wave", "jump"] {
            let (selected_source, restriction) = binding.retarget_for_clip(name);
            assert!(std::ptr::eq(selected_source.expect("source"), source_ref));
            assert_eq!(restriction, Some(name));
            let effective = effective_clip_by_name(selected_source, restriction, &target, name)
                .expect("sent source-only clip resolves");
            assert!(effective.source.is_some());
            assert!(effective.target_clip.is_none());
        }
        let (idle_source, idle_restriction) = binding.retarget_for_clip("idle");
        assert!(idle_source.is_none());
        assert!(idle_restriction.is_none());

        let merged =
            merge_retarget_clip_infos(&target_infos, &binding, &target, |name| name == "jump");
        let names: Vec<&str> = merged.iter().map(|clip| clip.name.as_str()).collect();
        assert_eq!(names, vec!["idle", "wave", "jump"]);
        assert!(!merged[1].root_motion);
        assert!(merged[2].root_motion);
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
            root_motion_delta_selected_by_name(Some(&source), None, &target, "run", 0.0, 1.0)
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

        let effective = effective_clip(Some(&source), None, &target, target_clip);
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
            root_motion_delta_selected(Some(&source), None, &target, target_clip, 0.0, 1.0)
                .unwrap();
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
        let effective = effective_clip(Some(&source), None, &target, target_clip);
        assert!(effective.source.is_some());
        assert!(std::ptr::eq(effective.clip, source_clip));

        // ...but delta is the exact legacy target delta.
        assert_eq!(
            root_motion_delta_selected(Some(&source), None, &target, target_clip, 0.0, 1.0),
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

        let effective = effective_clip(Some(&source), None, &target, source_clip);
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
            root_motion_delta_selected(Some(&source), None, &target, target_clip, 0.0, 1.0),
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

    /// glTF scene-hierarchy rigs (the real imported shape): `joint_parents`
    /// all `None`, parents only exist as `gltf_scene_parents` chains through
    /// non-joint nodes (an `Armature` root and an intermediate node between
    /// Chest and UpperArmL), and bind locals are the joint nodes' locals.
    fn gltf_scene_rig(
        names: &[&str],
        bind_local: Vec<Mat4>,
        armature_bind: Mat4,
        between_bind: Mat4,
    ) -> ModelAsset {
        // Joint node ids 0..JOINTS; 100 = Armature root, 101 = intermediate
        // between Chest (2) and UpperArmL (4).
        let mut parents: HashMap<usize, usize> = HashMap::new();
        parents.insert(0, 100);
        parents.insert(1, 0);
        parents.insert(2, 1);
        parents.insert(3, 2);
        parents.insert(4, 101);
        parents.insert(101, 2);
        parents.insert(5, 2);
        parents.insert(6, 4);
        parents.insert(7, 5);
        parents.insert(8, 0);
        parents.insert(9, 0);
        parents.insert(10, 8);
        parents.insert(11, 9);
        parents.insert(12, 10);
        parents.insert(13, 11);
        let mut bind_node_local: HashMap<usize, Mat4> = HashMap::new();
        bind_node_local.insert(100, armature_bind);
        bind_node_local.insert(101, between_bind);
        for (ji, local) in bind_local.iter().enumerate() {
            bind_node_local.insert(ji, *local);
        }
        let mut asset = test_asset(names, bind_local);
        asset.joint_gltf_nodes = (0..JOINTS).collect();
        asset.gltf_scene_parents = parents;
        asset.gltf_bind_node_local = bind_node_local;
        asset
    }

    #[test]
    fn gltf_scene_hierarchy_retarget_changes_pose_and_matches_world_delta() {
        let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
        source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.8, 0.0));
        source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        source_bind[LOWER_LEG_L] = Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0));
        let source = gltf_scene_rig(&source_names(), source_bind, Mat4::IDENTITY, Mat4::IDENTITY);

        let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
        target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
        target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.4, 0.0));
        target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
            Vec3::new(0.15, 0.0, 0.0),
        );
        target_bind[LOWER_LEG_L] = Mat4::from_translation(Vec3::new(0.0, -0.2, 0.0));
        let target = gltf_scene_rig(
            &target_names(),
            target_bind.clone(),
            Mat4::from_rotation_x(FRAC_PI_2),
            Mat4::from_rotation_translation(
                Quat::from_axis_angle(Vec3::Z, FRAC_PI_4),
                Vec3::new(0.1, 0.0, 0.0),
            ),
        );

        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                translation_channel(HIPS, [0.2, 1.1, -0.4]),
                rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
                rotation_channel(LOWER_LEG_L, Quat::from_axis_angle(Vec3::Y, FRAC_PI_4)),
            ],
        };

        // Self-retarget invariance on the glTF scene path: retargeting a rig
        // onto itself must reproduce its own animated globals exactly.
        let own_globals = asset_joint_globals_with_clip(&source, Some(&clip), 0.0);
        let self_globals =
            asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &source);
        assert_matrices_close(&self_globals, &own_globals);

        let mut locals = target_bind.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut locals,
        ));
        for ji in [UPPER_ARM_L, LOWER_LEG_L] {
            assert!(
                locals[ji] != target_bind[ji],
                "joint {ji} local must differ from bind under the retargeted clip"
            );
        }

        // World rotation at UpperArmL must equal the world-space delta
        // premultiplied onto the target bind world rotation.
        let src_anim = asset_joint_globals_with_clip(&source, Some(&clip), 0.0);
        let src_bind = asset_joint_globals_with_clip(&source, None, 0.0);
        let tgt_bind = asset_joint_globals_with_clip(&target, None, 0.0);
        let (_, src_anim_rot, _) = src_anim[UPPER_ARM_L].to_scale_rotation_translation();
        let (_, src_bind_rot, _) = src_bind[UPPER_ARM_L].to_scale_rotation_translation();
        let (_, tgt_bind_rot, _) = tgt_bind[UPPER_ARM_L].to_scale_rotation_translation();
        let desired = src_anim_rot * src_bind_rot.inverse() * tgt_bind_rot;
        let retargeted =
            asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &target);
        let (_, got_rot, _) = retargeted[UPPER_ARM_L].to_scale_rotation_translation();
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            assert_vec_close(got_rot * axis, desired * axis);
        }
        // The descendant LowerArmL follows its animated parent: its world
        // pose must differ from the target bind world pose.
        assert!(retargeted[LOWER_ARM_L] != tgt_bind[LOWER_ARM_L]);
    }

    fn mark_as_skin_bound(mut asset: ModelAsset, bind_world: &[Mat4]) -> ModelAsset {
        asset.inverse_bind = bind_world
            .iter()
            .map(|global| global.inverse().to_cols_array_2d())
            .collect();
        asset.parts = vec![crate::engine3d::config_3d::model_asset::SkinnedMeshPart {
            name: "bind_marker".to_string(),
            material_index: 0,
            mesh: crate::engine3d::config_3d::model_asset::SkinnedMeshData {
                vertices: Vec::new(),
                indices: Vec::new(),
                rgba: Vec::new(),
                width: 0,
                height: 0,
            },
            mesh_bind_world: Mat4::IDENTITY,
            inverse_bind: asset.inverse_bind.clone(),
            base_color_factor: [1.0; 4],
            emissive_factor: [0.0; 3],
            normal_scale: 1.0,
            alpha_mode: 0,
            alpha_cutoff: 0.5,
        }];
        asset
    }

    /// Regression for FBX/Sketchfab glTF rigs (su_vgdc.glb style): joint nodes
    /// sit in a posed stance while the skin bind pose encoded in IBM differs
    /// (and may live in another axis/frame). The retarget bind MUST share the
    /// space of the animated hierarchy globals (`node-rest` when
    /// `bind_pose_from_ibm == false`); taking `inv(IBM)` here used to mix
    /// spaces and fold a constant static delta into every frame.
    #[test]
    fn retarget_uses_same_bind_space_as_animated_globals() {
        // Source node-rest stance: Spine bent 90° around X; UpperArmL child of
        // Spine inherits that bend.
        let mut source_rest = vec![Mat4::IDENTITY; JOINTS];
        source_rest[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_rest[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.8, 0.0));
        source_rest[SPINE] = Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            Vec3::new(0.0, 0.2, 0.0),
        );
        source_rest[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        source_rest[LOWER_LEG_L] = Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0));
        let source_rest_rig = gltf_scene_rig(
            &source_names(),
            source_rest.clone(),
            Mat4::IDENTITY,
            Mat4::IDENTITY,
        );
        // A populated skin IBM (neutral T-pose) that differs from node-rest
        // but is NOT the renderer bind path (`bind_pose_from_ibm == false`).
        let t_pose_local: Vec<Mat4> = source_rest
            .iter()
            .map(|local| Mat4::from_translation(local.to_scale_rotation_translation().2))
            .collect();
        let t_pose_rig = gltf_scene_rig(
            &source_names(),
            t_pose_local,
            Mat4::IDENTITY,
            Mat4::IDENTITY,
        );
        let t_pose_globals = asset_joint_globals_with_locals(&t_pose_rig, &t_pose_rig.bind_local);
        let source = mark_as_skin_bound(source_rest_rig, &t_pose_globals);

        let mut target = gltf_scene_rig(
            &target_names(),
            vec![Mat4::IDENTITY; JOINTS],
            Mat4::IDENTITY,
            Mat4::IDENTITY,
        );
        let target_bind = asset_joint_globals_with_locals(&target, &target.bind_local);
        target = mark_as_skin_bound(target, &target_bind);

        // Clip equal to the source node-rest pose -> identity delta on target.
        let bind_clip = AnimationClip {
            name: "rest".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                rotation_channel(SPINE, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
                rotation_channel(UPPER_ARM_L, Quat::IDENTITY),
            ],
        };
        let mut locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &bind_clip,
            &target,
            0.0,
            &mut locals,
        ));
        assert_matrices_close(&locals, &target.bind_local);
        let globals = asset_joint_globals_with_locals(&target, &locals);
        let (_, spine_bind_rot, _) = globals[SPINE].to_scale_rotation_translation();
        assert_vec_close(spine_bind_rot * Vec3::Y, Vec3::Y);
        assert_vec_close(spine_bind_rot * Vec3::X, Vec3::X);

        // Clip that straightens Spine to identity is a -90° X delta relative
        // to the node-rest Spine (not zero relative to the IBM T-pose).
        let straight_clip = AnimationClip {
            name: "straight".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![rotation_channel(SPINE, Quat::IDENTITY)],
        };
        let mut locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &straight_clip,
            &target,
            0.0,
            &mut locals,
        ));
        let globals = asset_joint_globals_with_locals(&target, &locals);
        let (_, spine_rot, _) = globals[SPINE].to_scale_rotation_translation();
        let expected = Quat::from_axis_angle(Vec3::X, -FRAC_PI_2);
        assert_vec_close(spine_rot * Vec3::Y, expected * Vec3::Y);
        assert_vec_close(spine_rot * Vec3::Z, expected * Vec3::Z);
    }

    /// Regression for su_vgdc-style armature chains: the source Hips
    /// translation lives in a rotated armature frame. It must be transferred
    /// as a world-space displacement into the target parent frame, not copied
    /// verbatim into the target's local axes (which mapped vertical/forward
    /// motion to the wrong world axes).
    #[test]
    fn retarget_maps_hips_translation_through_world_frame() {
        let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
        source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.8, 0.0));
        source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        let source = gltf_scene_rig(
            &source_names(),
            source_bind,
            Mat4::from_rotation_y(FRAC_PI_2),
            Mat4::IDENTITY,
        );

        let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
        target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
        target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.4, 0.0));
        target_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.15, 0.0, 0.0));
        let target = gltf_scene_rig(
            &target_names(),
            target_bind.clone(),
            Mat4::IDENTITY,
            Mat4::IDENTITY,
        );

        let clip = AnimationClip {
            name: "run".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![moving_translation_channel(
                HIPS,
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 0.2],
            )],
        };

        let mut locals = target_bind.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            1.0,
            &mut locals,
        ));
        let (_, _, hips_local) = locals[HIPS].to_scale_rotation_translation();
        // Source armature rotates local +Z to world +X; height ratio is 0.5.
        assert_vec_close(hips_local, Vec3::new(0.1, 0.5, 0.0));

        let globals = asset_joint_globals_with_locals(&target, &locals);
        let (_, _, hips_world) = globals[HIPS].to_scale_rotation_translation();
        assert_vec_close(hips_world, Vec3::new(0.1, 0.5, 0.0));
    }

    /// Regression for left/right-mirrored humanoid rigs: when the target's
    /// `Left*` bones sit on the opposite lateral side of the source's, lateral
    /// rotations must be cross-mapped (source Left drives target Right and
    /// vice versa) or arms/legs rotate inward instead of outward.
    #[test]
    fn retarget_cross_maps_left_right_on_mirrored_rest_skeletons() {
        let canonical_names: Vec<String> = HumanoidBone::ALL
            .iter()
            .map(|bone| bone.as_str().to_string())
            .collect();
        let name_refs: Vec<&str> = canonical_names.iter().map(String::as_str).collect();
        let bone_index = |names: &[String], bone: HumanoidBone| -> usize {
            names
                .iter()
                .position(|name| name == bone.as_str())
                .expect("canonical bone name")
        };

        let mut source_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
        source_bind[bone_index(&canonical_names, HumanoidBone::Hips)] =
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[bone_index(&canonical_names, HumanoidBone::Head)] =
            Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        source_bind[bone_index(&canonical_names, HumanoidBone::UpperArmL)] =
            Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
        source_bind[bone_index(&canonical_names, HumanoidBone::UpperArmR)] =
            Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
        source_bind[bone_index(&canonical_names, HumanoidBone::FootL)] =
            Mat4::from_translation(Vec3::new(0.1, 0.1, 0.0));
        source_bind[bone_index(&canonical_names, HumanoidBone::FootR)] =
            Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.0));
        source_bind[bone_index(&canonical_names, HumanoidBone::ToesL)] =
            Mat4::from_translation(Vec3::new(0.1, 0.1, 0.15));
        source_bind[bone_index(&canonical_names, HumanoidBone::ToesR)] =
            Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.15));
        let source = test_asset(&name_refs, source_bind);

        let mut target_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
        target_bind[bone_index(&canonical_names, HumanoidBone::Hips)] =
            Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
        target_bind[bone_index(&canonical_names, HumanoidBone::Head)] =
            Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0));
        target_bind[bone_index(&canonical_names, HumanoidBone::UpperArmL)] =
            Mat4::from_translation(Vec3::new(-0.15, 1.4, 0.0));
        target_bind[bone_index(&canonical_names, HumanoidBone::UpperArmR)] =
            Mat4::from_translation(Vec3::new(0.15, 1.4, 0.0));
        target_bind[bone_index(&canonical_names, HumanoidBone::FootL)] =
            Mat4::from_translation(Vec3::new(-0.08, 0.1, 0.0));
        target_bind[bone_index(&canonical_names, HumanoidBone::FootR)] =
            Mat4::from_translation(Vec3::new(0.08, 0.1, 0.0));
        target_bind[bone_index(&canonical_names, HumanoidBone::ToesL)] =
            Mat4::from_translation(Vec3::new(-0.08, 0.1, 0.12));
        target_bind[bone_index(&canonical_names, HumanoidBone::ToesR)] =
            Mat4::from_translation(Vec3::new(0.08, 0.1, 0.12));
        let target = test_asset(&name_refs, target_bind.clone());

        let source_upper_l = bone_index(&canonical_names, HumanoidBone::UpperArmL);
        let clip = AnimationClip {
            name: "raise".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![rotation_channel(
                source_upper_l,
                Quat::from_axis_angle(Vec3::Z, FRAC_PI_4),
            )],
        };

        let mut locals = target_bind;
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut locals,
        ));
        let globals = asset_joint_globals_with_locals(&target, &locals);
        let target_upper_r = bone_index(&canonical_names, HumanoidBone::UpperArmR);
        let target_upper_l = bone_index(&canonical_names, HumanoidBone::UpperArmL);
        let (_, rot_r, _) = globals[target_upper_r].to_scale_rotation_translation();
        assert_vec_close(
            rot_r * Vec3::X,
            Vec3::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0),
        );
        let (_, rot_l, _) = globals[target_upper_l].to_scale_rotation_translation();
        assert_vec_close(rot_l * Vec3::X, Vec3::X);
    }

    #[test]
    #[ignore = "usa dev/3D Models/GLB/Characters/su_vgdc.glb, que no está en todos los entornos"]
    fn su_vgdc_run_retargets_with_skin_bind_and_drives_chest() {
        let source_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../dev/3D Models/GLB/Characters/su_vgdc.glb");
        let source = model_asset::load_model_asset(&source_path, None).expect("su_vgdc.glb loads");
        let target_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/Models/player_demo_model.glb");
        let target =
            model_asset::load_model_asset(&target_path, None).expect("player_demo_model.glb loads");

        let source_map = HumanoidMap::resolve_asset(&source);
        assert_eq!(
            source_map.get(HumanoidBone::Chest),
            source
                .joint_names
                .iter()
                .position(|n| n == "mixamorig:Spine2_04"),
            "Spine2_04 must resolve to Chest"
        );
        assert!(can_retarget(&source, &target));
        let target_map = HumanoidMap::resolve_asset(&target);

        let run = source
            .clips
            .iter()
            .find(|clip| clip.name == "Run")
            .expect("Run clip");
        let mut locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source,
            run,
            &target,
            0.3,
            &mut locals,
        ));
        let globals = asset_joint_globals_with_locals(&target, &locals);

        // Chest is driven by source Spine2 instead of staying in bind pose.
        let chest = target_map.get(HumanoidBone::Chest).expect("target Chest");
        assert!(
            (locals[chest] - target.bind_local[chest])
                .to_cols_array()
                .iter()
                .any(|v| v.abs() > 1e-3),
            "target Chest local must be driven by source Spine2"
        );
        // The player model's rest skeleton is left/right-mirrored relative to
        // su_vgdc (source Left is +X, target Left is -X), so source LeftArm
        // drives target RightUpperArm. Bind comes from the node-rest hierarchy
        // (same space as the animated globals), so Run's offset at frame 0 is
        // a plausible limb delta, not a 90°+ twisted pose.
        let upper = target_map
            .get(HumanoidBone::UpperArmR)
            .expect("target UpperArmR");
        let (_, upper_rot, _) = globals[upper].to_scale_rotation_translation();
        let angle_deg = upper_rot.angle_between(Quat::IDENTITY).to_degrees();
        assert!(
            (5.0..100.0).contains(&angle_deg),
            "target UpperArmR rotation {angle_deg}° should stay in a plausible range"
        );
        // Source RightArm drives target LeftUpperArm under the mirror mapping.
        let upper_left = target_map
            .get(HumanoidBone::UpperArmL)
            .expect("target UpperArmL");
        let (_, upper_left_rot, _) = globals[upper_left].to_scale_rotation_translation();
        let angle_left_deg = upper_left_rot.angle_between(Quat::IDENTITY).to_degrees();
        assert!(
            (10.0..140.0).contains(&angle_left_deg),
            "target UpperArmL rotation {angle_left_deg}° should come from source RightArm"
        );
        // Hips follow source Run crouch relative to the skin bind T-pose.
        let hips = target_map.get(HumanoidBone::Hips).expect("target Hips");
        let (_, _, hips_pos) = globals[hips].to_scale_rotation_translation();
        let (_, _, hips_bind) = target.bind_local[hips].to_scale_rotation_translation();
        assert!(
            hips_pos.y < hips_bind.y - 0.08,
            "target Hips should lower for the run crouch: {} vs bind {}",
            hips_pos.y,
            hips_bind.y
        );
    }

    #[test]
    fn shipped_demo_player_precocido_accepts_retargeted_clip() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/Models/player_demo_model.raiasset");
        let loaded =
            crate::engine3d::assets::load::load_raiasset_cpu(&path).expect("demo raiasset loads");
        let target = loaded.anim_asset.expect("demo anim asset");
        let (mut source, _unused) = selected_test_rigs();
        source.clips = vec![selected_test_clip()];

        let effective = effective_clip_by_name(Some(&source), Some("wave"), &target, "wave")
            .expect("sent clip resolves on demo receiver");
        assert!(
            effective.source.is_some(),
            "gate must pass for demo receiver"
        );

        let joint_count = target.joint_parents.len().min(MAX_JOINTS);
        let mut locals = target.bind_local[..joint_count].to_vec();
        assert!(apply_clip_to_locals_selected(
            effective.source,
            effective.clip,
            &target,
            0.0,
            &mut locals,
        ));
        // The demo rest skeleton may be L/R-mirrored relative to the synthetic
        // source (facing metadata differs); the animated source LeftArm maps
        // to the mirrored target side (or same side when not mirrored).
        let mirrored = retarget_diagnostics(&source, &target).mirrored;
        let upper_bone = if mirrored {
            HumanoidBone::UpperArmR
        } else {
            HumanoidBone::UpperArmL
        };
        let upper = HumanoidMap::resolve_asset(&target)
            .get(upper_bone)
            .expect("demo mapped upper arm");
        assert_ne!(
            locals[upper], target.bind_local[upper],
            "demo mapped upper arm local must differ from bind"
        );
        let globals = retarget_asset_globals(&target, &locals[..joint_count]);
        let bind_globals = retarget_asset_globals(&target, &target.bind_local[..joint_count]);
        assert_ne!(globals[upper], bind_globals[upper]);
    }

    #[test]
    fn shipped_demo_player_glb_self_retarget_invariant() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/Models/player_demo_model.glb");
        let target = crate::engine3d::config_3d::model_asset::load_model_asset(&path, None)
            .expect("demo glb loads");
        assert!(can_retarget(&target, &target), "demo rig self-gate");
        // Synthetic clip authored on the demo rig itself (joint indices from
        // its own humanoid map), like a real sender clip.
        let map = HumanoidMap::resolve_asset(&target);
        let upper = map.get(HumanoidBone::UpperArmL).expect("upper arm");
        let lower = map.get(HumanoidBone::LowerArmL).expect("lower arm");
        let hips = map.get(HumanoidBone::Hips).expect("hips");
        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                translation_channel(hips, [0.1, 0.05, 0.2]),
                rotation_channel(upper, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
                rotation_channel(lower, Quat::from_axis_angle(Vec3::Y, FRAC_PI_4)),
            ],
        };
        let own = asset_joint_globals_with_clip(&target, Some(&clip), 0.0);
        let retargeted =
            asset_joint_globals_with_clip_retargeted(&target, Some(&clip), 0.0, &target);
        assert_matrices_close(&retargeted, &own);
        let bind_globals = asset_joint_globals_with_clip(&target, None, 0.0);
        assert_ne!(
            retargeted[upper], bind_globals[upper],
            "retargeted globals must differ from bind at UpperArmL"
        );
    }

    /// Regression for the "movement attempts but the base pose does not
    /// change" report: a sender GLB whose rotation accessors are quantized
    /// (I16 normalized, as meshoptimizer-style exporters emit) must keep its
    /// rotation channels through parsing. Dropping them left a clip with
    /// only the Hips translation channel: root motion still moved the
    /// entity while every limb stayed exactly in bind pose.
    #[test]
    fn quantized_rotation_clip_retargets_instead_of_staying_in_bind_pose() {
        use crate::engine3d::config_3d::model_asset;
        // Minimal GLB: node 0 = Hips (F32 translation channel), node 1 =
        // LeftArm (I16-normalized rotation channel, identity -> RotX90).
        let mut bin: Vec<u8> = Vec::new();
        for t in [0.0f32, 1.0] {
            bin.extend_from_slice(&t.to_le_bytes());
        }
        for v in [[0.0f32, 1.0, 0.0], [0.5, 1.0, 0.0]] {
            for c in v {
                bin.extend_from_slice(&c.to_le_bytes());
            }
        }
        const HALF: i16 = 23170; // sqrt(2)/2 * 32767
        for q in [[0i16, 0, 0, 32767], [HALF, 0, 0, HALF]] {
            for c in q {
                bin.extend_from_slice(&c.to_le_bytes());
            }
        }
        let json = format!(
            r#"{{"asset":{{"version":"2"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"name":"mixamorig:Hips","children":[1]}},{{"name":"mixamorig:LeftArm"}}],"buffers":[{{"byteLength":{}}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":8}},{{"buffer":0,"byteOffset":8,"byteLength":24}},{{"buffer":0,"byteOffset":32,"byteLength":16}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":2,"type":"SCALAR","min":[0.0],"max":[1.0]}},{{"bufferView":1,"componentType":5126,"count":2,"type":"VEC3"}},{{"bufferView":2,"componentType":5122,"count":2,"type":"VEC4","normalized":true}}],"animations":[{{"name":"wave","channels":[{{"sampler":0,"target":{{"node":0,"path":"translation"}}}},{{"sampler":1,"target":{{"node":1,"path":"rotation"}}}}],"samplers":[{{"input":0,"output":1}},{{"input":0,"output":2}}]}}]}}"#,
            bin.len()
        );
        let json_padded = json.len().div_ceil(4) * 4;
        let bin_padded = bin.len().div_ceil(4) * 4;
        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend_from_slice(b"glTF");
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&((12 + 8 + json_padded + 8 + bin_padded) as u32).to_le_bytes());
        bytes.extend_from_slice(&(json_padded as u32).to_le_bytes());
        bytes.extend_from_slice(b"JSON");
        bytes.extend_from_slice(json.as_bytes());
        bytes.resize(bytes.len() + (json_padded - json.len()), b' ');
        bytes.extend_from_slice(&(bin_padded as u32).to_le_bytes());
        bytes.extend_from_slice(b"BIN\0");
        bytes.extend_from_slice(&bin);
        bytes.resize(bytes.len() + (bin_padded - bin.len()), 0);
        let path = std::env::temp_dir().join(format!(
            "rai_quantized_rot_{}_{}.glb",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&path, &bytes).expect("write quantized glb");
        let file = model_asset::import_gltf_uncached(&path).expect("import quantized glb");
        let anim = file.doc.animations().next().expect("one animation");
        let node_to_joint: HashMap<usize, usize> =
            [(0, HIPS), (1, UPPER_ARM_L)].into_iter().collect();
        let clip = model_asset::parse_gltf_animation(&anim, &file.buffers, &node_to_joint)
            .expect("clip parses");
        let _ = std::fs::remove_file(&path);

        let rotation = clip
            .channels
            .iter()
            .find(|c| matches!(c.property, AnimProperty::Rotation) && c.joint_index == UPPER_ARM_L)
            .expect("quantized rotation channel must survive parsing");
        let last = rotation.keyframes.last().expect("rotation keys");
        let rot = last.rotation.expect("rotation values");
        assert!((rot[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert!(rot[1].abs() < 1e-3 && rot[2].abs() < 1e-3);
        assert!((rot[3] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);

        // Full retarget chain at t=1 (RotX90 keyframe): the pose must leave
        // bind at UpperArmL, not only move Hips/root.
        let (mut source, target) = selected_test_rigs();
        source.clips = vec![clip];
        let effective = effective_clip_by_name(Some(&source), Some("wave"), &target, "wave")
            .expect("sent clip resolves");
        assert!(effective.source.is_some());
        let mut locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_selected(
            effective.source,
            effective.clip,
            &target,
            1.0,
            &mut locals,
        ));
        assert_ne!(
            locals[UPPER_ARM_L], target.bind_local[UPPER_ARM_L],
            "retargeted UpperArmL must differ from bind under the quantized clip"
        );
        let (_, _, hips_translation) = locals[HIPS].to_scale_rotation_translation();
        let (_, _, hips_bind) = target.bind_local[HIPS].to_scale_rotation_translation();
        assert!(
            (hips_translation - hips_bind).length() > 0.1,
            "root translation must survive too: {hips_translation:?} vs bind {hips_bind:?}"
        );
    }

    #[test]
    fn active_model_clip_drives_pose_and_finish_returns_to_bind() {
        let (mut source, target) = selected_test_rigs();
        let key = |time: f32, rotation: Quat| AnimKeyframe {
            time,
            translation: None,
            rotation: Some([rotation.x, rotation.y, rotation.z, rotation.w]),
            scale: None,
        };
        // Like many authored clips (e.g. "Walking"), its first frame is the
        // bind/T-pose; only advancing time moves the pose away from it.
        let clip = AnimationClip {
            name: "walk".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![AnimChannel {
                joint_index: UPPER_ARM_L,
                property: AnimProperty::Rotation,
                keyframes: vec![
                    key(0.0, Quat::IDENTITY),
                    key(1.0, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
                ],
            }],
        };
        source.clips = vec![clip];
        let source = Arc::new(source);
        let binding = test_binding(Some(Arc::clone(&source)));
        let bind = asset_joint_globals_with_clip(&target, None, 0.0);

        let pose_at_start = asset_joint_globals_with_clip_selected(
            binding.primary_source_asset(),
            Some(&source.clips[0]),
            0.0,
            &target,
        );
        assert_matrices_close(&pose_at_start, &bind);

        let mut active = ActiveModelClip {
            clip_name: "walk".to_string(),
            time_s: 0.0,
            loop_: false,
            playing: true,
            finished: false,
            blend_from: None,
        };
        // A script calling play_animation("walk") every tick must not restart
        // the clip at t=0 while it is already playing.
        assert!(model_clip_play_is_noop(Some(&active), "walk"));
        assert!(!model_clip_play_is_noop(Some(&active), "other"));
        assert!(!model_clip_play_is_noop(None, "walk"));

        let (mid_time, finished) =
            advance_model_clip_time(active.time_s, 0.5, source.clips[0].duration_s, active.loop_);
        assert!(!finished);
        active.time_s = mid_time;
        let pose_mid = asset_joint_globals_with_clip_selected(
            binding.primary_source_asset(),
            Some(&source.clips[0]),
            active.time_s,
            &target,
        );
        assert!(
            pose_mid[UPPER_ARM_L] != bind[UPPER_ARM_L],
            "the active clip must control the pose once time advances"
        );

        let (end_time, finished) =
            advance_model_clip_time(active.time_s, 0.5, source.clips[0].duration_s, active.loop_);
        assert!(finished && (end_time - 1.0).abs() < 1e-6);
        active.time_s = end_time;
        active.playing = false;
        active.finished = true;
        assert!(!active.is_playing());
        assert!(!model_clip_play_is_noop(Some(&active), "walk"));

        // Once finished, update_skinned_animations falls back to the bind pose
        // (clip None) instead of keeping the last animated pose.
        let restored = asset_joint_globals_with_clip_selected(
            binding.primary_source_asset(),
            None,
            0.0,
            &target,
        );
        assert_matrices_close(&restored, &bind);
    }

    fn simple_rig(names: &[&str], bind_local: Vec<Mat4>) -> ModelAsset {
        test_asset(names, bind_local)
    }

    fn rig_bind_local() -> Vec<Mat4> {
        let mut bind = vec![Mat4::IDENTITY; JOINTS];
        bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        bind[LOWER_ARM_L] = Mat4::from_translation(Vec3::new(0.3, 0.0, 0.0));
        bind[LOWER_LEG_L] = Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0));
        bind
    }

    #[test]
    fn retarget_aligns_bind_frame_for_rotated_target_armature() {
        for angle in [FRAC_PI_2, -FRAC_PI_2, PI] {
            let bind = rig_bind_local();
            let source = gltf_scene_rig(
                &source_names(),
                bind.clone(),
                Mat4::IDENTITY,
                Mat4::IDENTITY,
            );
            let mut plain_target = gltf_scene_rig(
                &target_names(),
                bind.clone(),
                Mat4::IDENTITY,
                Mat4::IDENTITY,
            );
            plain_target.facing_forward_xz = glam::Vec2::X;
            let mut rotated_target = gltf_scene_rig(
                &target_names(),
                bind.clone(),
                Mat4::from_rotation_y(angle),
                Mat4::IDENTITY,
            );
            // Mesh facing metadata rotates with the armature node.
            rotated_target.facing_forward_xz = glam::Vec2::new(angle.cos(), -angle.sin());

            let clip = AnimationClip {
                name: "wave".to_string(),
                duration_s: 1.0,
                fps: 30.0,
                channels: vec![
                    translation_channel(HIPS, [0.2, 1.1, -0.3]),
                    rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
                ],
            };

            let plain =
                asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &plain_target);
            let rotated = asset_joint_globals_with_clip_retargeted(
                &source,
                Some(&clip),
                0.0,
                &rotated_target,
            );
            let armature = Mat4::from_rotation_y(angle);
            let expected: Vec<Mat4> = plain.iter().map(|global| armature * *global).collect();
            assert_matrices_close(&rotated, &expected);
            let diag = retarget_diagnostics(&source, &rotated_target);
            assert!(
                (diag.alignment.angle_between(Quat::from_rotation_y(angle))).abs() < 1e-4,
                "angle {angle}: alignment {:?}",
                diag.alignment
            );
        }
    }

    #[test]
    fn retarget_mirror_detection_falls_back_without_toes() {
        let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
        source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
        source_bind[UPPER_ARM_R] = Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
        let mut source = simple_rig(&source_names(), source_bind);
        source.facing_forward_xz = glam::Vec2::new(0.0, 1.0);

        let mut target_bind = source.bind_local.clone();
        target_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
        target_bind[UPPER_ARM_R] = Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
        let mut target = simple_rig(&target_names(), target_bind.clone());
        target.facing_forward_xz = glam::Vec2::new(0.0, 1.0);
        assert!(source_map_has_no_toes(&source));
        assert!(retarget_diagnostics(&source, &target).mirrored);

        let clip = AnimationClip {
            name: "raise".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![rotation_channel(
                UPPER_ARM_L,
                Quat::from_axis_angle(Vec3::Z, FRAC_PI_4),
            )],
        };
        let mut locals = target_bind;
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut locals
        ));
        // Source Left drives target Right under mirrored mapping.
        assert_eq!(locals[UPPER_ARM_L], target.bind_local[UPPER_ARM_L]);
        assert_ne!(locals[UPPER_ARM_R], target.bind_local[UPPER_ARM_R]);
    }

    fn source_map_has_no_toes(asset: &ModelAsset) -> bool {
        let map = HumanoidMap::resolve_asset(asset);
        map.get(HumanoidBone::ToesL).is_none() && map.get(HumanoidBone::ToesR).is_none()
    }

    #[test]
    fn root_lock_is_world_space_on_rotated_x90_armature() {
        let mut bind = vec![Mat4::IDENTITY; JOINTS];
        bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
        bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.3, 0.0));
        let target = gltf_scene_rig(
            &target_names(),
            bind.clone(),
            Mat4::from_rotation_x(-FRAC_PI_2),
            Mat4::IDENTITY,
        );
        let bind_globals = asset_joint_globals_with_locals(&target, &bind);
        let bind_world = bind_globals[HIPS].transform_point3(Vec3::ZERO);

        let mut locals = bind.clone();
        locals[HIPS] = Mat4::from_translation(Vec3::new(0.4, 0.9, -0.3));
        let before_globals = asset_joint_globals_with_locals(&target, &locals);
        let before_world = before_globals[HIPS].transform_point3(Vec3::ZERO);
        lock_root_planar_translation(&mut locals, &target, HIPS);
        let after_globals = asset_joint_globals_with_locals(&target, &locals);
        let after_world = after_globals[HIPS].transform_point3(Vec3::ZERO);
        assert!(
            (after_world.x - bind_world.x).abs() < 1e-5,
            "{after_world:?} vs {:?}",
            bind_world
        );
        assert!(
            (after_world.z - bind_world.z).abs() < 1e-5,
            "{after_world:?} vs {:?}",
            bind_world
        );
        assert!(
            (after_world.y - before_world.y).abs() < 1e-5,
            "{after_world:?} vs {before_world:?}"
        );
    }

    #[test]
    fn relaxed_gate_retargets_rig_without_spine_or_feet() {
        let names = [
            "Hips",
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
        ];
        let mut bind = vec![Mat4::IDENTITY; names.len()];
        bind[0] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        bind[2] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        let source = simple_rig(&names, bind.clone());
        let target = simple_rig(&names, bind.clone());
        assert!(can_retarget(&source, &target));
        assert_eq!(
            retarget_diagnostics(&source, &target).rejection_reason,
            None
        );
        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![rotation_channel(
                1,
                Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            )],
        };
        let mut locals = bind.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut locals
        ));
        assert_ne!(locals[1], bind[1], "Chest covers torso without Spine");
    }

    #[test]
    fn retarget_plan_cache_reuses_identical_plan_and_results() {
        let (source, target) = selected_test_rigs();
        let clip = selected_test_clip();
        let plan_a = cached_retarget_plan(&source, &target, JOINTS);
        let plan_b = cached_retarget_plan(&source, &target, JOINTS);
        assert!(Arc::ptr_eq(&plan_a, &plan_b));
        let mut first = target.bind_local.clone();
        let mut second = target.bind_local.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source, &clip, &target, 0.25, &mut first
        ));
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.25,
            &mut second
        ));
        assert_eq!(first, second);
    }

    #[test]
    fn keyframe_binary_search_matches_linear_scan() {
        let keys: Vec<AnimKeyframe> = [0.0, 0.25, 0.5, 1.0]
            .iter()
            .map(|&time| AnimKeyframe {
                time,
                translation: Some([time, time * 2.0, -time]),
                rotation: None,
                scale: None,
            })
            .collect();
        for t in [-0.1, 0.0, 0.1, 0.25, 0.4, 0.5, 0.75, 1.0, 1.5] {
            let sample = sample_translation(&keys, t).expect("sampled");
            let clamped = t.clamp(0.0, 1.0);
            assert_vec_close(sample, Vec3::new(clamped, clamped * 2.0, -clamped));
        }
    }

    #[test]
    fn relative_height_ratio_is_origin_shift_invariant() {
        let make_source = |shift: f32| {
            let bind = rig_bind_local();
            let mut asset = simple_rig(&source_names(), bind);
            asset.joint_prefix_world =
                vec![Mat4::from_translation(Vec3::new(0.0, shift, 0.0)); JOINTS];
            asset
        };
        let (_, target) = selected_test_rigs();
        let clip = AnimationClip {
            name: "run".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![moving_translation_channel(
                HIPS,
                [0.0, 1.0, 0.0],
                [0.2, 1.1, 0.0],
            )],
        };
        let source_plain = make_source(0.0);
        let source_shifted = make_source(50.0);
        assert!(
            (retarget_diagnostics(&source_plain, &target).height_ratio
                - retarget_diagnostics(&source_shifted, &target).height_ratio)
                .abs()
                < 1e-5
        );
        let mut plain_locals = target.bind_local.clone();
        let mut shifted_locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source_plain,
            &clip,
            &target,
            0.5,
            &mut plain_locals
        ));
        assert!(apply_clip_to_locals_retargeted(
            &source_shifted,
            &clip,
            &target,
            0.5,
            &mut shifted_locals
        ));
        assert_matrices_close(&plain_locals, &shifted_locals);
    }

    #[test]
    fn retarget_clip_validation_rejects_unknown_clip_without_body_change() {
        let (mut source, _target) = selected_test_rigs();
        source.clips = vec![selected_test_clip()];
        assert_eq!(
            validate_retarget_clip(&source, Some("missing")),
            Err("clip_not_found".to_string())
        );
        assert_eq!(validate_retarget_clip(&source, Some("wave")), Ok(()));
        assert_eq!(validate_retarget_clip(&source, None), Ok(()));
        assert_eq!(validate_retarget_clip(&source, Some("  ")), Ok(()));
    }

    #[test]
    fn unresolved_per_clip_entry_does_not_mask_resolved_model_wide_fallback() {
        let (source, mut target) = selected_test_rigs();
        target.clips = vec![selected_test_clip()];
        let source_asset = Arc::new(source);
        let mut binding = test_binding(Some(Arc::clone(&source_asset)));
        binding.retarget_clips = vec![RetargetClipBinding {
            clip: "wave".to_string(),
            source_model_id: "missing_source".to_string(),
            source_asset: None,
        }];
        let (selected, restriction) = binding.retarget_for_clip("wave");
        assert!(
            selected.is_some(),
            "model-wide fallback must win when per-clip is unresolved"
        );
        assert_eq!(restriction, None);

        let lookup = PoseRetargetLookup::from_binding(&binding);
        let (lookup_source, lookup_restriction) = lookup.for_clip("wave");
        assert!(lookup_source.is_some());
        assert_eq!(lookup_restriction, None);
    }

    #[test]
    fn merged_clip_names_include_source_only_and_metadata_uses_source_timing() {
        let (mut source, mut target) = selected_test_rigs();
        let named = |name: &str, duration_s: f32, fps: f32| AnimationClip {
            name: name.to_string(),
            duration_s,
            fps,
            channels: vec![rotation_channel(
                UPPER_ARM_L,
                Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
            )],
        };
        source.clips = vec![
            named("wave", 1.5, 24.0),
            named("run", 2.5, 24.0),
            named("jump", 3.5, 24.0),
        ];
        target.clips = vec![named("run", 4.0, 30.0), named("idle", 5.0, 30.0)];
        let source_asset = Arc::new(source);
        let mut binding = test_binding(None);
        binding.retarget_clips = vec![RetargetClipBinding {
            clip: "wave".to_string(),
            source_model_id: "test_source".to_string(),
            source_asset: Some(Arc::clone(&source_asset)),
        }];
        assert_eq!(
            merged_model_clip_names(&target, &binding),
            vec!["run", "idle", "wave"]
        );
        let target_infos: Vec<ModelClipInfoEvent> = target
            .clips
            .iter()
            .map(|c| ModelClipInfoEvent {
                name: c.name.clone(),
                duration_s: c.duration_s,
                fps: c.fps,
                root_motion: false,
            })
            .collect();
        let merged = merge_retarget_clip_infos(&target_infos, &binding, &target, |_| false);
        let run = merged.iter().find(|c| c.name == "run").expect("run row");
        assert_eq!(run.duration_s, 4.0, "unsent homonym keeps target metadata");
        let merged_wide =
            merge_source_clip_infos(&target_infos, Some(&source_asset), &target, None, |_| false);
        let run_wide = merged_wide
            .iter()
            .find(|c| c.name == "run")
            .expect("run row");
        assert_eq!(run_wide.duration_s, 2.5);
        assert_eq!(run_wide.fps, 24.0);
    }

    #[test]
    fn entity_retarget_remove_transfer_clears_clip_or_all() {
        let mut state = EntityRetarget {
            model_wide: Some("wide".to_string()),
            clips: Vec::new(),
        };
        state.upsert_clip("hero", "wave");
        state.upsert_clip("hero", "jump");
        assert_eq!(
            state.remove_transfer(Some("wave")),
            Some("hero".to_string())
        );
        assert_eq!(state.clips.len(), 1);
        assert_eq!(state.clips[0].clip, "jump");
        assert_eq!(state.remove_transfer(Some("missing")), None);
        assert_eq!(state.remove_transfer(None), Some("hero".to_string()));
        assert!(state.is_empty());
    }

    #[test]
    fn root_motion_delta_sums_across_loop_wrap_and_large_dt() {
        let mut asset = root_motion_tests::test_asset();
        asset.clips = vec![root_motion_tests::translation_clip()];
        let clip = asset.clips[0].clone();
        // clip: translation 0 -> 2 over 1s.
        let (wrap_delta, _) =
            root_motion_delta_over_interval(None, None, &asset, "walk", 0.9, 0.2, 1.0, true)
                .expect("wrap delta");
        assert!((wrap_delta.x - 0.4).abs() < 1e-4, "{wrap_delta:?}");
        let (large_delta, _) =
            root_motion_delta_over_interval(None, None, &asset, "walk", 0.0, 2.2, 1.0, true)
                .expect("large dt delta");
        assert!((large_delta.x - 4.4).abs() < 1e-3, "{large_delta:?}");
        let _ = clip;
    }

    #[test]
    fn noncanonical_root_above_hips_maps_to_hips_and_locks_planar() {
        let mut source_names_ext: Vec<String> = vec!["Root".to_string()];
        source_names_ext.extend(source_names().iter().map(|n| n.to_string()));
        let refs: Vec<&str> = source_names_ext.iter().map(String::as_str).collect();
        let source_joints = refs.len();
        let mut source_bind = vec![Mat4::IDENTITY; source_joints];
        let hips = 1;
        let head = 4;
        source_bind[hips] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[head] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        let mut source = simple_rig(&refs, source_bind);
        source.joint_parents[hips] = Some(0);
        source.clips = vec![AnimationClip {
            name: "run".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![moving_translation_channel(
                0,
                [0.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
            )],
        }];
        let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
        target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        let target = simple_rig(&target_names(), target_bind.clone());
        let clip = source.clips[0].clone();
        assert_eq!(
            mapped_target_root_joint(&source, &clip, &target),
            Some(HIPS)
        );
        let (delta, _) =
            root_motion_delta_selected_by_name(Some(&source), None, &target, "run", 0.0, 1.0)
                .expect("root motion through mapped Hips");
        assert!((delta.x - 2.0).abs() < 1e-4, "{delta:?}");

        let effective = effective_clip_by_name(Some(&source), None, &target, "run")
            .expect("source-only resolves");
        let mut locals = target_bind.clone();
        assert!(apply_clip_to_locals_selected(
            effective.source,
            effective.clip,
            &target,
            1.0,
            &mut locals
        ));
        lock_root_planar_translation_selected(&mut locals, &target, &effective);
        let (_, _, hips_t) = locals[HIPS].to_scale_rotation_translation();
        assert_vec_close(hips_t, Vec3::new(0.0, 1.0, 0.0));
    }

    #[test]
    fn root_rotation_is_stripped_from_pose_and_applied_once_to_entity() {
        let (mut source, mut target) = selected_test_rigs();
        let yaw = Quat::from_axis_angle(Vec3::Y, FRAC_PI_2);
        let key = |time: f32, rotation: Quat| AnimKeyframe {
            time,
            translation: None,
            rotation: Some([rotation.x, rotation.y, rotation.z, rotation.w]),
            scale: None,
        };
        let clip = AnimationClip {
            name: "turn".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![AnimChannel {
                joint_index: HIPS,
                property: AnimProperty::Rotation,
                keyframes: vec![key(0.0, Quat::IDENTITY), key(1.0, yaw)],
            }],
        };
        source.clips = vec![clip.clone()];
        target.clips = vec![clip.clone()];
        let effective = effective_clip(Some(&source), None, &target, &clip);
        let mut locals_plain = target.bind_local.clone();
        assert!(apply_clip_to_locals_selected(
            effective.source,
            effective.clip,
            &target,
            1.0,
            &mut locals_plain
        ));
        // Without stripping, the Hips world rotation includes the yaw.
        let plain_globals = retarget_asset_globals(&target, &locals_plain);
        let (_, plain_rot, _) = plain_globals[HIPS].to_scale_rotation_translation();
        assert!(plain_rot.angle_between(yaw) < 1e-3);

        let mut locals_stripped = target.bind_local.clone();
        assert!(apply_clip_to_locals_selected_with_options(
            effective.source,
            effective.clip,
            &target,
            1.0,
            &mut locals_stripped,
            true
        ));
        let stripped_globals = retarget_asset_globals(&target, &locals_stripped);
        let (_, stripped_rot, _) = stripped_globals[HIPS].to_scale_rotation_translation();
        assert!(
            stripped_rot.angle_between(Quat::IDENTITY) < 1e-3,
            "root yaw must be removed from the pose: {stripped_rot:?}"
        );
        // Legacy (target-owned) clip path strips the yaw the same way.
        let mut locals_legacy = target.bind_local.clone();
        assert!(!apply_clip_to_locals_selected_with_options(
            None,
            &clip,
            &target,
            1.0,
            &mut locals_legacy,
            true,
        ));
        let legacy_globals = retarget_asset_globals(&target, &locals_legacy);
        let (_, legacy_rot, _) = legacy_globals[HIPS].to_scale_rotation_translation();
        assert!(legacy_rot.angle_between(Quat::IDENTITY) < 1e-3);

        let (delta, rotation) =
            root_motion_delta_selected_by_name(Some(&source), None, &target, "turn", 0.0, 1.0)
                .expect("root delta");
        assert!(delta.length() < 1e-4);
        let extracted = extract_yaw_quat(rotation);
        assert!(extracted.angle_between(yaw) < 1e-3);

        let mut transform = Transform {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_axis_angle(Vec3::Y, PI / 6.0),
            scale: Vec3::ONE,
        };
        let start_rot = transform.rotation;
        apply_root_motion_to_transform(&mut transform, Vec3::new(1.0, 0.0, 0.0), rotation);
        let expected_rot = (start_rot * extracted).normalize();
        assert!(transform.rotation.angle_between(expected_rot) < 1e-4);
        let expected_pos = Vec3::new(1.0, 2.0, 3.0) + start_rot * Vec3::X;
        assert_vec_close(transform.position, expected_pos);
    }

    #[test]
    fn blending_interpolates_rotation_with_slerp_and_translation_with_lerp() {
        let from = vec![Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0))];
        let to = vec![Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Y, FRAC_PI_2),
            Vec3::new(2.0, 0.0, 0.0),
        )];
        let mid = blend_local_poses(&from, &to, 0.5);
        let (_, rot, trans) = mid[0].to_scale_rotation_translation();
        let expected_rot = Quat::from_axis_angle(Vec3::Y, FRAC_PI_4);
        assert!(rot.angle_between(expected_rot) < 1e-4, "{rot:?}");
        assert_vec_close(trans, Vec3::new(1.0, 0.0, 0.0));

        let mut active = ActiveModelClip {
            clip_name: "run".to_string(),
            time_s: 0.0,
            loop_: true,
            playing: true,
            finished: false,
            blend_from: Some(ClipBlendState {
                clip_name: "walk".to_string(),
                time_s: 0.2,
                loop_: true,
                elapsed_s: 0.1,
                duration_s: 0.2,
            }),
        };
        assert!(active.blending());
        assert!((active.blend_weight() - 0.5).abs() < 1e-5);
        assert!(model_clip_play_is_noop(Some(&active), "run"));
        active.blend_from = None;
        assert!(!active.blending());
        assert!((active.blend_weight() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn spine1_and_fingers_retarget_onto_demo_player() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/Models/player_demo_model.raiasset");
        let loaded =
            crate::engine3d::assets::load::load_raiasset_cpu(&path).expect("demo raiasset loads");
        let target = loaded.anim_asset.expect("demo anim asset");
        let target_map = HumanoidMap::resolve_asset(&target);
        assert!(target_map.get(HumanoidBone::Spine1).is_some());
        assert!(target_map.get(HumanoidBone::Index1L).is_some());
        assert!(target_map.get(HumanoidBone::Pinky3R).is_some());

        let canonical_names: Vec<String> = HumanoidBone::ALL
            .iter()
            .map(|bone| bone.as_str().to_string())
            .collect();
        let refs: Vec<&str> = canonical_names.iter().map(String::as_str).collect();
        let mut source_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
        let bone_index = |bone: HumanoidBone| -> usize {
            canonical_names
                .iter()
                .position(|name| name == bone.as_str())
                .expect("canonical bone")
        };
        source_bind[bone_index(HumanoidBone::Hips)] =
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[bone_index(HumanoidBone::Head)] =
            Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        source_bind[bone_index(HumanoidBone::Spine1)] =
            Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
        let source = simple_rig(&refs, source_bind);
        // Mirror-aware: target maps an animated source Left bone to its own
        // right side when the demo skeleton is mirrored.
        let mirrored = retarget_diagnostics(&source, &target).mirrored;
        let target_bone_for = |source_bone: HumanoidBone| {
            if mirrored {
                mirror_humanoid_bone(source_bone)
            } else {
                source_bone
            }
        };
        let spine1_src = bone_index(HumanoidBone::Spine1);
        let thumb_src = bone_index(HumanoidBone::Thumb1L);
        let index_src = bone_index(HumanoidBone::Index2L);
        let pinky_src = bone_index(HumanoidBone::Pinky3R);
        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                rotation_channel(spine1_src, Quat::from_axis_angle(Vec3::Z, FRAC_PI_4)),
                rotation_channel(thumb_src, Quat::from_axis_angle(Vec3::X, FRAC_PI_4)),
                rotation_channel(index_src, Quat::from_axis_angle(Vec3::Y, FRAC_PI_4)),
                rotation_channel(pinky_src, Quat::from_axis_angle(Vec3::Z, FRAC_PI_4)),
            ],
        };
        let joint_count = target.joint_parents.len().min(MAX_JOINTS);
        let mut locals = target.bind_local[..joint_count].to_vec();
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            0.0,
            &mut locals
        ));
        let checks = [
            target_bone_for(HumanoidBone::Spine1),
            target_bone_for(HumanoidBone::Thumb1L),
            target_bone_for(HumanoidBone::Index2L),
            target_bone_for(HumanoidBone::Pinky3R),
        ];
        for bone in checks {
            let joint = target_map.get(bone).expect("target bone mapped");
            assert_ne!(
                locals[joint],
                target.bind_local[joint],
                "{} must change relative to bind",
                bone.as_str()
            );
        }
    }

    #[test]
    fn empty_restore_resets_binding_retarget_and_async_loader_reads_animation_asset() {
        let (source, _target) = selected_test_rigs();
        let binary = test_binding(Some(Arc::new(source)));
        let mut binding = binary.clone();
        binding.retarget_clips = vec![RetargetClipBinding {
            clip: "wave".to_string(),
            source_model_id: "test_source".to_string(),
            source_asset: None,
        }];
        assert!(reset_binding_retarget(&mut binding));
        assert!(!binding.has_retarget());
        assert!(!reset_binding_retarget(&mut binding));

        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/Models/player_demo_model.raiasset");
        let loaded = load_retarget_source_asset(&path).expect("demo raiasset anim asset");
        assert!(loaded.joint_names.len() > 10);
        assert!(!loaded.bind_local.is_empty());

        let mut state = EntityRetarget {
            model_wide: Some("wide".to_string()),
            clips: Vec::new(),
        };
        state.upsert_clip("hero", "wave");
        state.upsert_clip("wide", "idle");
        assert_eq!(
            retarget_sources_to_warmup(&state),
            vec!["hero".to_string(), "wide".to_string()]
        );

        // The worker path used by restore reports the asset asynchronously
        // through the channel without touching the engine thread.
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_retarget_source_load(tx, "model_test".to_string(), path)
            .expect("spawn retarget source load")
            .join()
            .expect("worker thread");
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("async source result");
        assert_eq!(result.key, "model_test");
        assert!(result.asset.is_some());
    }

    #[test]
    #[ignore = "data-driven: busca un GLB con bind_pose_from_ibm en dev/3D Models/GLB/Characters"]
    fn ibm_bind_glb_retargets_onto_player_if_present() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev/3D Models/GLB/Characters");
        let target_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/Models/player_demo_model.glb");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        let target = model_asset::load_model_asset(&target_path, None).expect("target glb loads");
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("glb") {
                continue;
            }
            let Some(source) = model_asset::load_model_asset(&path, None) else {
                continue;
            };
            if !source.bind_pose_from_ibm {
                continue;
            }
            let diag = retarget_diagnostics(&source, &target);
            if !diag.gate_passed || source.clips.is_empty() {
                continue;
            }
            let clip = &source.clips[0];
            let joint_count = target.joint_parents.len().min(MAX_JOINTS);
            let mut locals = target.bind_local[..joint_count].to_vec();
            assert!(
                apply_clip_to_locals_retargeted(&source, clip, &target, 0.3, &mut locals),
                "IBM GLB {} should retarget",
                path.display()
            );
            assert!(
                locals
                    .iter()
                    .zip(target.bind_local.iter())
                    .any(|(a, b)| a != b),
                "IBM GLB {} should change target pose",
                path.display()
            );
            return;
        }
    }

    #[test]
    #[ignore = "data-driven: recorre dev/3D Models/GLB/Characters/*.glb (no disponible en CI)"]
    fn retarget_diagnostics_data_driven_characters() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev/3D Models/GLB/Characters");
        let target_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/Models/player_demo_model.glb");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        let target = model_asset::load_model_asset(&target_path, None).expect("target glb loads");
        let mut checked = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("glb") {
                continue;
            }
            let Some(asset) = model_asset::load_model_asset(&path, None) else {
                log::warn!("[retarget-diag] no se pudo cargar {}", path.display());
                continue;
            };
            let diag = retarget_diagnostics(&asset, &target);
            checked += 1;
            log::info!(
                "[retarget-diag] {}: gate={} reason={:?} source_resolved={} missing_req={:?} ibm={} mirrored={} ratio={:.3} alignment={:?}",
                path.display(),
                diag.gate_passed,
                diag.rejection_reason,
                diag.source_resolved.len(),
                diag.source_missing_required
                    .iter()
                    .map(|b| b.as_str())
                    .collect::<Vec<_>>(),
                diag.source_bind_pose_from_ibm,
                diag.mirrored,
                diag.height_ratio,
                diag.alignment,
            );
            assert_eq!(diag.gate_passed, diag.rejection_reason.is_none());
            assert_eq!(diag.gate_passed, can_retarget(&asset, &target));
            if diag.gate_passed {
                assert!(diag.source_missing_required.is_empty());
                assert!(diag.target_missing_required.is_empty());
                assert!(diag.mapped_bones > 0);
            }
        }
        assert!(checked > 0, "no GLB characters under {}", dir.display());
    }

    fn synthetic_rest_clip(asset: &ModelAsset) -> AnimationClip {
        let mut channels = Vec::new();
        for (ji, local) in asset
            .bind_local
            .iter()
            .take(asset.joint_parents.len().min(MAX_JOINTS))
            .enumerate()
        {
            let (_, r, t) = local.to_scale_rotation_translation();
            channels.push(AnimChannel {
                joint_index: ji,
                property: AnimProperty::Rotation,
                keyframes: vec![AnimKeyframe {
                    time: 0.0,
                    translation: None,
                    rotation: Some([r.x, r.y, r.z, r.w]),
                    scale: None,
                }],
            });
            channels.push(AnimChannel {
                joint_index: ji,
                property: AnimProperty::Translation,
                keyframes: vec![AnimKeyframe {
                    time: 0.0,
                    translation: Some([t.x, t.y, t.z]),
                    rotation: None,
                    scale: None,
                }],
            });
        }
        AnimationClip {
            name: "rest".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels,
        }
    }

    fn max_local_matrix_delta(a: &[Mat4], b: &[Mat4]) -> f32 {
        a.iter()
            .zip(b.iter())
            .flat_map(|(x, y)| {
                let xc = x.to_cols_array();
                let yc = y.to_cols_array();
                (0..16).map(move |i| (xc[i] - yc[i]).abs())
            })
            .fold(0.0f32, f32::max)
    }

    #[test]
    fn root_selection_ignores_limbs_and_props_when_gltf_hierarchy_is_used() {
        let names = ["LeftArm", "Hips", "Gun", "Root"];
        let mut bind = vec![Mat4::IDENTITY; names.len()];
        bind[1] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        let mut asset = test_asset(&names, bind);
        asset.joint_gltf_nodes = (0..names.len()).collect();
        asset.gltf_scene_parents = [
            (0usize, 1usize), // LeftArm -> Hips
            (1, 3),           // Hips -> Root
            (2, 3),           // Gun -> Root
            (3, 100),         // Root -> Armature (non-joint)
        ]
        .into_iter()
        .collect();
        for node in 0..names.len() {
            asset
                .gltf_bind_node_local
                .insert(node, asset.bind_local[node]);
        }
        asset.gltf_bind_node_local.insert(100, Mat4::IDENTITY);

        let all_translation = AnimationClip {
            name: "all".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: (0..names.len())
                .map(|ji| moving_translation_channel(ji, [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]))
                .collect(),
        };
        // Hips always beats arms/hands/props even though every node has TRS.
        assert_eq!(root_joint_index(&asset, &all_translation), Some(1));

        // Without Hips/root channels only limbs + props remain: no root.
        let limbs_and_props = AnimationClip {
            name: "limbs".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                moving_translation_channel(0, [0.0; 3], [1.0, 0.0, 0.0]),
                moving_translation_channel(2, [0.0; 3], [1.0, 0.0, 0.0]),
            ],
        };
        assert_eq!(root_joint_index(&asset, &limbs_and_props), None);

        // A non-canonical Root ancestor of Hips is a valid locomotion root
        // when Hips has no translation channel.
        let root_and_props = AnimationClip {
            name: "root".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                moving_translation_channel(2, [0.0; 3], [1.0, 0.0, 0.0]),
                moving_translation_channel(3, [0.0; 3], [0.5, 0.0, 0.0]),
            ],
        };
        assert_eq!(root_joint_index(&asset, &root_and_props), Some(3));
    }

    #[test]
    fn mirrored_hips_translation_reflects_lateral_axis() {
        let canonical_names: Vec<String> = HumanoidBone::ALL
            .iter()
            .map(|bone| bone.as_str().to_string())
            .collect();
        let name_refs: Vec<&str> = canonical_names.iter().map(String::as_str).collect();
        let bone_index = |bone: HumanoidBone| -> usize {
            canonical_names
                .iter()
                .position(|name| name == bone.as_str())
                .expect("canonical bone name")
        };
        let mut source_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
        source_bind[bone_index(HumanoidBone::Hips)] =
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        source_bind[bone_index(HumanoidBone::Head)] =
            Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        source_bind[bone_index(HumanoidBone::UpperArmL)] =
            Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
        source_bind[bone_index(HumanoidBone::UpperArmR)] =
            Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
        source_bind[bone_index(HumanoidBone::FootL)] =
            Mat4::from_translation(Vec3::new(0.1, 0.1, 0.0));
        source_bind[bone_index(HumanoidBone::FootR)] =
            Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.0));
        source_bind[bone_index(HumanoidBone::ToesL)] =
            Mat4::from_translation(Vec3::new(0.1, 0.1, 0.15));
        source_bind[bone_index(HumanoidBone::ToesR)] =
            Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.15));
        let source = test_asset(&name_refs, source_bind);

        let mut target_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
        target_bind[bone_index(HumanoidBone::Hips)] =
            Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        target_bind[bone_index(HumanoidBone::Head)] =
            Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
        target_bind[bone_index(HumanoidBone::UpperArmL)] =
            Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
        target_bind[bone_index(HumanoidBone::UpperArmR)] =
            Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
        target_bind[bone_index(HumanoidBone::FootL)] =
            Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.0));
        target_bind[bone_index(HumanoidBone::FootR)] =
            Mat4::from_translation(Vec3::new(0.1, 0.1, 0.0));
        target_bind[bone_index(HumanoidBone::ToesL)] =
            Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.15));
        target_bind[bone_index(HumanoidBone::ToesR)] =
            Mat4::from_translation(Vec3::new(0.1, 0.1, 0.15));
        let target = test_asset(&name_refs, target_bind.clone());

        let source_hips = bone_index(HumanoidBone::Hips);
        let target_hips = source_hips;
        let clip = AnimationClip {
            name: "strafe".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![moving_translation_channel(
                source_hips,
                [0.0, 1.0, 0.0],
                [0.2, 1.0, 0.0],
            )],
        };
        let diagnostics = retarget_diagnostics(&source, &target);
        assert!(diagnostics.mirrored);
        let mut locals = target_bind;
        assert!(apply_clip_to_locals_retargeted(
            &source,
            &clip,
            &target,
            1.0,
            &mut locals,
        ));
        let globals = asset_joint_globals_with_locals(&target, &locals);
        let (_, _, hips_pos) = globals[target_hips].to_scale_rotation_translation();
        assert_vec_close(hips_pos, Vec3::new(-0.2, 1.0, 0.0));
    }

    /// Real GLB matrix: su_vgdc, fsb_operator and player_demo_model in every
    /// direction. Rest clips must be exact bind (zero static delta) and first
    /// clip frames / non-player transitions must stay finite and bounded.
    #[test]
    fn real_glb_retarget_pairs_are_stable() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let paths = [
            ("player", root.join("assets/Models/player_demo_model.glb")),
            ("su", root.join("dev/3D Models/GLB/Characters/su_vgdc.glb")),
            (
                "fsb",
                root.join("dev/3D Models/GLB/Characters/fsb_operator.glb"),
            ),
        ];
        if !paths.iter().all(|(_, p)| p.is_file()) {
            return;
        }
        let assets: Vec<(&str, Arc<ModelAsset>)> = paths
            .iter()
            .map(|(name, path)| {
                let asset = model_asset::load_model_asset(path, None)
                    .unwrap_or_else(|| panic!("no carga {}", path.display()));
                (*name, asset)
            })
            .collect();
        for (source_name, source) in &assets {
            for (target_name, target) in &assets {
                let diag = retarget_diagnostics(source, target);
                assert!(
                    diag.gate_passed && can_retarget(source, target),
                    "{source_name}->{target_name}: {:?}",
                    diag.rejection_reason
                );
                assert!(diag.height_ratio.is_finite() && diag.height_ratio > 0.0);
                assert!(diag.alignment.is_finite());

                let rest_clip = synthetic_rest_clip(source);
                let mut locals = target.bind_local.clone();
                assert!(apply_clip_to_locals_retargeted(
                    source,
                    &rest_clip,
                    target,
                    0.0,
                    &mut locals,
                ));
                let max_delta = max_local_matrix_delta(&locals, &target.bind_local);
                assert!(
                    max_delta < 1e-3,
                    "{source_name}->{target_name}: rest clip local delta {max_delta}"
                );

                let source_map = HumanoidMap::resolve_asset(source);
                let target_map = HumanoidMap::resolve_asset(target);
                let hips_joint = target_map.get(HumanoidBone::Hips).expect("Hips");
                let target_bind = asset_joint_globals_with_clip(target, None, 0.0);
                let hips_bind = target_bind[hips_joint].transform_point3(Vec3::ZERO);
                let height = diag.target_height.max(1e-3);
                for clip in &source.clips {
                    let globals =
                        asset_joint_globals_with_clip_retargeted(source, Some(clip), 0.0, target);
                    assert!(
                        globals.iter().all(Mat4::is_finite),
                        "{source_name}->{target_name} clip {} non-finite at t=0",
                        clip.name
                    );
                    let hips_pos = globals[hips_joint].transform_point3(Vec3::ZERO);
                    assert!(
                        (hips_pos - hips_bind).length() < height,
                        "{source_name}->{target_name} clip {} hips {:?} far from bind {:?}",
                        clip.name,
                        hips_pos,
                        hips_bind
                    );
                    if clip.name == "Idle" || clip.name == "Animation" {
                        let mid = clip.duration_s * 0.5;
                        let mid_globals = asset_joint_globals_with_clip_retargeted(
                            source,
                            Some(clip),
                            mid,
                            target,
                        );
                        assert!(mid_globals.iter().all(Mat4::is_finite));
                        let mid_hips = mid_globals[hips_joint].transform_point3(Vec3::ZERO);
                        assert!(
                            (mid_hips - hips_bind).length() < 0.2 * height,
                            "{source_name}->{target_name} clip {} mid hips {:?} vs bind {:?}",
                            clip.name,
                            mid_hips,
                            hips_bind
                        );
                        for bone in HumanoidBone::ALL {
                            let source_bone = if diag.mirrored {
                                mirror_humanoid_bone(bone)
                            } else {
                                bone
                            };
                            let (Some(_), Some(tj)) =
                                (source_map.get(source_bone), target_map.get(bone))
                            else {
                                continue;
                            };
                            let (_, rot, _) = mid_globals[tj].to_scale_rotation_translation();
                            let (_, bind_rot, _) = target_bind[tj].to_scale_rotation_translation();
                            let angle = rot
                                .normalize()
                                .angle_between(bind_rot.normalize())
                                .to_degrees();
                            assert!(
                                angle < 45.0,
                                "{source_name}->{target_name} clip {} {} delta {angle}°",
                                clip.name,
                                bone.as_str()
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod skinned_gpu_slot_tests {
    use super::{GpuSkinnedMeshEntry, MAX_JOINTS, select_skinned_gpu_slot};

    fn released_entry() -> GpuSkinnedMeshEntry {
        GpuSkinnedMeshEntry {
            mesh: None,
            joint_palette: Vec::new(),
            joint_count: 0,
        }
    }

    #[test]
    fn releasing_a_skinned_entry_frees_its_palette_and_stays_reusable() {
        let mut entry = GpuSkinnedMeshEntry {
            mesh: None,
            joint_palette: vec![glam::Mat4::IDENTITY.to_cols_array_2d(); MAX_JOINTS],
            joint_count: 4,
        };
        assert_eq!(entry.palette_slice().len(), 4);
        entry.release();
        assert!(!entry.is_live());
        assert!(entry.joint_palette.is_empty());
        assert_eq!(entry.joint_palette.capacity(), 0);
        assert_eq!(entry.joint_count, 0);
        assert!(entry.palette_slice().is_empty());
    }

    #[test]
    fn freed_skinned_slots_are_reused_before_growing_the_vec() {
        assert_eq!(select_skinned_gpu_slot(&[]), 0);
        let entries = vec![released_entry(), released_entry()];
        assert_eq!(select_skinned_gpu_slot(&entries), 0);
    }
}
