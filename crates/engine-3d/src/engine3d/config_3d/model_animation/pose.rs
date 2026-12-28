use super::*;

/// Lightweight per-tick snapshot of a binding's retarget lookup: avoids
/// cloning the full `ModelAnimationBinding` (texture layer vectors, part
/// indices) every frame while preserving the same precedence.
#[derive(Clone, Default)]
pub(crate) struct PoseRetargetLookup {
    pub(super) wide: Option<Arc<ModelAsset>>,
    pub(super) clips: Vec<(String, Option<Arc<ModelAsset>>)>,
}

impl PoseRetargetLookup {
    pub(super) fn from_binding(binding: &ModelAnimationBinding) -> Self {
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

    pub(super) fn for_clip<'a>(
        &'a self,
        clip_name: &str,
    ) -> (Option<&'a ModelAsset>, Option<&'a str>) {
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
pub(super) fn blend_local_poses(from: &[Mat4], to: &[Mat4], weight: f32) -> Vec<Mat4> {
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
pub(super) struct BlendPose<'a> {
    pub(super) clip_name: &'a str,
    pub(super) time_s: f32,
    pub(super) weight: f32,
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
    /// Playback rate; negative plays backwards.
    pub speed: f32,
    /// Keeps showing the last frame of a finished clip while still asked for.
    pub held: bool,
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
pub(super) fn advance_model_clip_time(
    time_s: f32,
    dt: f32,
    duration_s: f32,
    loop_: bool,
) -> (f32, bool) {
    let mut new_time = time_s.min(duration_s) + dt;
    if new_time < 0.0 {
        if !loop_ {
            return (0.0, true);
        }
        new_time = new_time.rem_euclid(duration_s.max(1e-6));
    }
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
    /// palette_slice without neck and head, filled for the player's parts
    /// while playing; empty for everything else.
    pub first_person_palette: Vec<[[f32; 4]; 4]>,
}

impl GpuSkinnedMeshEntry {
    /// Palette the main camera draws with.
    pub fn view_palette(&self, first_person: bool) -> &[[[f32; 4]; 4]] {
        if first_person && !self.first_person_palette.is_empty() {
            &self.first_person_palette
        } else {
            self.palette_slice()
        }
    }

    pub fn is_live(&self) -> bool {
        self.mesh.is_some()
    }

    /// Releases the GPU mesh and its palette allocation while keeping the slot
    /// index stable for reuse.
    pub fn release(&mut self) {
        self.mesh = None;
        self.joint_palette = Vec::new();
        self.first_person_palette = Vec::new();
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

pub(super) fn select_skinned_gpu_slot(entries: &[GpuSkinnedMeshEntry]) -> usize {
    entries
        .iter()
        .position(|entry| !entry.is_live())
        .unwrap_or(entries.len())
}

pub(super) fn clamp_palette_slice(
    palette: &[[[f32; 4]; 4]],
    joint_count: usize,
) -> &[[[f32; 4]; 4]] {
    &palette[..joint_count.min(palette.len())]
}

/// Mayor índice de joint referenciado por los vértices, +1 (0 si no hay
/// vértices), capado a `MAX_JOINTS`. Se calcula una sola vez al subir la
/// pieza: es la cota que hace segura la paleta recortada sin depender de
/// cómo cada ruta de importación remapeó los índices.
pub(super) fn authored_joint_count(vertices: &[SkinnedVertex]) -> usize {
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
pub(super) fn fill_joint_palette(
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
pub(super) fn merge_source_clip_infos(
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
pub(super) fn merge_retarget_clip_infos(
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
