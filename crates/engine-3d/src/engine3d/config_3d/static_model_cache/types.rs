//! Tipos, claves y canal de precarga del caché de modelos estáticos.

use super::*;

#[derive(Clone, Copy)]
pub struct CachedStaticModelPart {
    pub mesh_idx: usize,
    pub tex_idx: usize,
    pub mr_tex_idx: usize,
    pub ao_tex_idx: usize,
    pub emissive_tex_idx: usize,
    pub normal_tex_idx: usize,
    pub local_bounds: ([f32; 3], [f32; 3]),
    pub forward_xz: glam::Vec2,
    pub roughness: f32,
    pub metallic: f32,
    pub ior: f32,
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 3],
    pub normal_scale: f32,
    /// glTF `alphaMode`/`alphaCutoff` de la pieza (ver `CpuModelMeshPart`).
    pub alpha_mode: u8,
    pub alpha_cutoff: f32,
}

pub struct ModelPreloadCpuResult {
    pub path: String,
    pub parts: Vec<CpuModelMeshPart>,
    pub anim_asset: Option<Arc<model_asset::ModelAsset>>,
    /// Variante jugador (`::play_character`); no aplica a props/entorno.
    pub warm_play_character: bool,
    /// Mallas jugador parseadas en el hilo de precarga (sin re-leer disco al warm GPU).
    pub play_character_parts: Option<Vec<CpuModelMeshPart>>,
    /// Job de solo variante jugador: `path` ya es la clave `::play_character` y
    /// `parts` viene vacío. Se sube con el presupuesto por frame de la cola GPU.
    pub play_only: bool,
}

pub type ModelPreloadRx = mpsc::Receiver<Result<ModelPreloadCpuResult, (String, String)>>;

pub type ModelPreloadTx = mpsc::Sender<Result<ModelPreloadCpuResult, (String, String)>>;

pub type StaticModelCache = HashMap<String, Vec<CachedStaticModelPart>>;

/// `load_model` recibido mientras la precarga GPU del path sigue en curso.
pub struct PendingLoadModel {
    pub path: String,
    pub entity_category: Option<String>,
    pub single_instance: bool,
    pub kind: String,
}

/// `replace_entity_model` recibido mientras la precarga GPU del path sigue en curso.
pub struct PendingEntityModelReplace {
    pub id: EntityId,
    pub path: String,
}

/// Resultado de intentar dejar un modelo en la caché GPU **sin** esperar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticModelCacheOutcome {
    /// La malla ya está en la caché GPU: se puede instanciar de inmediato.
    Ready,
    /// La importación/precarga sigue en curso: el llamador encola su trabajo y
    /// el flush de la precarga lo reintentará en un frame posterior.
    Pending,
}

/// `¿listo o encolar?` para una carga que puede llegar durante una precarga.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelCacheReadiness {
    /// Ya está en GPU.
    Ready,
    /// Hay una importación/subida en curso que la completará: encolar.
    Enqueue,
    /// No hay trabajo pendiente que vaya a completarla: error visible.
    Unavailable,
}

/// Decisión pura (sin estado del motor) entre instanciar, encolar o fallar.
pub fn model_cache_readiness(
    cached: bool,
    preload_inflight: bool,
    queued_for_gpu: bool,
) -> ModelCacheReadiness {
    if cached {
        ModelCacheReadiness::Ready
    } else if preload_inflight || queued_for_gpu {
        ModelCacheReadiness::Enqueue
    } else {
        ModelCacheReadiness::Unavailable
    }
}

/// `¿swap ya, seguir esperando o descartar?` del reemplazo aplazado del jugador.
///
/// Se apoya en [`model_cache_readiness`] para la malla `::play_character`: la
/// variante en GPU manda aunque un `Failed` posterior haya tocado el registro.
pub fn play_character_swap_readiness(
    play_variant_cached: bool,
    work_in_flight: bool,
    queued_for_gpu: bool,
) -> ModelCacheReadiness {
    model_cache_readiness(play_variant_cached, work_in_flight, queued_for_gpu)
}

/// `true` cuando no quedan piezas skinned por subir (o el asset no trae ninguna):
/// solo entonces el swap puede cerrarse en un frame.
pub fn play_character_skin_complete(parts_total: usize, parts_uploaded: usize) -> bool {
    parts_uploaded >= parts_total
}

/// CPU listo; subida a GPU pendiente (no bloquear el event loop de winit).
pub struct PendingGpuModelPreload {
    pub path: String,
    pub parts: Vec<CpuModelMeshPart>,
    pub uploaded: Vec<CachedStaticModelPart>,
    pub anim_asset: Option<Arc<model_asset::ModelAsset>>,
    /// Variante jugador (`::play_character`); no aplica a props/entorno.
    pub warm_play_character: bool,
    /// Malla en GPU; textura de la parte actual pendiente (presupuesto en pasos).
    pub pending_part_mesh_idx: Option<usize>,
    /// Tras este job, ejecutar flush de `load_model` / replace en cola.
    pub defer_flush_path: Option<String>,
    /// Solo calienta caché `::play_character` (sin repetir `ModelAssetLoaded`).
    pub play_character_warm_only: bool,
    /// Variante jugador ya parseada en CPU (precarga Recursos con warm).
    pub play_character_parts: Option<Vec<CpuModelMeshPart>>,
    /// Clave base para las capas de textura (`model_id`). El jugador reutiliza las
    /// capas del modelo normal en vez de duplicarlas bajo `::play_character`.
    pub texture_cache_key: Option<String>,
}

/// Pasos GPU (malla o textura) por frame durante precarga en editor (event loop / IPC).
pub const MODEL_GPU_PARTS_PER_FRAME: usize = 12;

/// Presupuesto mayor al cargar un proyecto o esperar precarga (sin redibujar ventana; ver `c51c943`).
pub const MODEL_GPU_PARTS_DURING_SAVE_LOAD: usize = 64;

/// Huella local de colisión de un modelo estático.
///
/// Toma el AABB XZ de los vértices cercanos a la base (15 % de la altura,
/// acotado a 0.25–2 m) y conserva la altura completa. Así un árbol/farola
/// colisiona por el tronco y no con un muro que va desde la copa hasta el suelo.
/// Devuelve `None` si el modelo no tiene vértices.
pub fn ground_collision_bounds(parts: &[CpuModelMeshPart]) -> Option<([f32; 3], [f32; 3])> {
    let points: Vec<[f32; 3]> = parts
        .iter()
        .flat_map(|part| part.vertices.iter().map(|v| v.position))
        .collect();
    collision_bounds_from_points(&points)
}

fn collision_bounds_from_points(points: &[[f32; 3]]) -> Option<([f32; 3], [f32; 3])> {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for p in points {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    if points.is_empty() {
        return None;
    }

    let height = (max[1] - min[1]).max(1e-4);
    let band = (height * 0.15).clamp(0.25, 2.0);
    let top = min[1] + band;
    let mut fmin = [f32::MAX; 3];
    let mut fmax = [f32::MIN; 3];
    let mut ground_any = false;
    for p in points {
        if p[1] > top {
            continue;
        }
        fmin[0] = fmin[0].min(p[0]);
        fmin[2] = fmin[2].min(p[2]);
        fmax[0] = fmax[0].max(p[0]);
        fmax[2] = fmax[2].max(p[2]);
        ground_any = true;
    }
    if !ground_any {
        return Some((min, max));
    }

    // Una huella de un solo vértice daría un collider casi inexistente.
    let cx = (fmin[0] + fmax[0]) * 0.5;
    let cz = (fmin[2] + fmax[2]) * 0.5;
    let half_x = ((fmax[0] - fmin[0]) * 0.5).max(0.05);
    let half_z = ((fmax[2] - fmin[2]) * 0.5).max(0.05);
    Some((
        [cx - half_x, min[1], cz - half_z],
        [cx + half_x, max[1], cz + half_z],
    ))
}

pub fn create_model_preload_channel() -> (ModelPreloadTx, ModelPreloadRx) {
    mpsc::channel()
}

pub fn normalize_model_path(path: &str) -> String {
    // Normalizamos la "cache key" de forma determinista para evitar misses
    // cuando el mismo archivo llega con variantes de string (p.ej. `\\?\` vs
    // rutas normales o separadores `\` vs `/`).
    let canonical = Path::new(path)
        .canonicalize()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string());

    let mut s = canonical.replace('\\', "/");

    // Convertir rutas device-prefix para que todas compartan la misma key.
    // Ej: `\\?\C:\x\y.glb` -> `C:/x/y.glb`
    // Ej: `\\?\UNC\server\share\...` -> `//server/share/...`
    if let Some(rest) = s.strip_prefix("//?/UNC/") {
        s = format!("//{rest}");
    } else if let Some(rest) = s.strip_prefix("//?/") {
        s = rest.to_string();
    }

    s
}

pub fn play_character_cache_key(canonical_path: &str) -> String {
    format!("{canonical_path}{PLAY_CHARACTER_VARIANT_SUFFIX}")
}

/// Sufijo de la clave GPU de la variante jugador (`::play_character`).
pub const PLAY_CHARACTER_VARIANT_SUFFIX: &str = "::play_character";

/// Clave del modelo base (`model_id` / ruta) de una variante jugador.
pub fn play_character_base_key(key: &str) -> Option<&str> {
    key.strip_suffix(PLAY_CHARACTER_VARIANT_SUFFIX)
}

/// Clave de `model_assets` (skinning/clips); distinta de la malla estática del editor.
///
/// Idempotente en el sufijo `::play_character`: el binding guarda la clave
/// ya variante (`asset_path`) y los resolutores por entidad la vuelven a
/// pedir; sin esto la clave se duplicaba (`::play_character::play_character`)
/// y el asset del jugador no se encontraba (huesos/overlay vacíos).
pub fn model_asset_cache_key(canonical_path: &str, normalize: Option<f32>) -> String {
    use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT;
    match normalize {
        None => canonical_path.to_string(),
        Some(h) if (h - PLAY_CHARACTER_BODY_HEIGHT).abs() < 0.05 => play_character_cache_key(
            play_character_base_key(canonical_path).unwrap_or(canonical_path),
        ),
        Some(h) => format!("{canonical_path}::norm_{h:.3}"),
    }
}

#[cfg(test)]
mod readiness_tests {
    use super::{
        ModelCacheReadiness, model_asset_cache_key, model_cache_readiness,
        play_character_skin_complete, play_character_swap_readiness,
    };

    #[test]
    fn play_character_asset_key_is_idempotent_for_binding_paths() {
        // El binding del jugador guarda la clave ya variante
        // (`model_<id>::play_character`); `get_model_asset_for_entity` la
        // vuelve a resolver para huesos/overlay/clips. Debe dar la misma
        // clave registrada, no duplicar el sufijo.
        use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT;

        let base = rai_engine_core::bundled_models::DEFAULT_PLAY_CHARACTER_MODEL_ID;
        let once = model_asset_cache_key(base, Some(PLAY_CHARACTER_BODY_HEIGHT));
        assert_eq!(once, format!("{base}::play_character"));
        assert_eq!(
            model_asset_cache_key(&once, Some(PLAY_CHARACTER_BODY_HEIGHT)),
            once,
            "resolver el asset_path del binding debe encontrar el asset registrado"
        );
        assert_eq!(model_asset_cache_key(base, None), base);
    }

    #[test]
    fn cached_model_is_ready_even_with_pending_work() {
        assert_eq!(
            model_cache_readiness(true, true, true),
            ModelCacheReadiness::Ready
        );
    }

    #[test]
    fn model_importing_or_in_gpu_queue_is_enqueued() {
        // Importación en curso (sin malla todavía).
        assert_eq!(
            model_cache_readiness(false, true, false),
            ModelCacheReadiness::Enqueue
        );
        // CPU lista y subida GPU esperando turno.
        assert_eq!(
            model_cache_readiness(false, false, true),
            ModelCacheReadiness::Enqueue
        );
    }

    #[test]
    fn model_without_pending_work_is_unavailable() {
        assert_eq!(
            model_cache_readiness(false, false, false),
            ModelCacheReadiness::Unavailable
        );
    }

    #[test]
    fn player_swap_waits_while_the_mesh_is_still_uploading() {
        // Variante leyéndose en el hilo de precarga: esperar, sin bloquear.
        assert_eq!(
            play_character_swap_readiness(false, true, false),
            ModelCacheReadiness::Enqueue
        );
        // Malla en la cola GPU: idem.
        assert_eq!(
            play_character_swap_readiness(false, false, true),
            ModelCacheReadiness::Enqueue
        );
    }

    #[test]
    fn player_swap_runs_when_the_mesh_is_already_in_gpu() {
        assert_eq!(
            play_character_swap_readiness(true, false, false),
            ModelCacheReadiness::Ready
        );
        // La caché ya subida gana a una precarga que siga en curso.
        assert_eq!(
            play_character_swap_readiness(true, true, true),
            ModelCacheReadiness::Ready
        );
    }

    #[test]
    fn player_swap_aborts_when_nothing_will_complete_it() {
        assert_eq!(
            play_character_swap_readiness(false, false, false),
            ModelCacheReadiness::Unavailable
        );
    }

    #[test]
    fn player_swap_closes_only_when_no_skinned_parts_are_left() {
        // Sin piezas skinned (modelo estático): el swap no espera skinning.
        assert!(play_character_skin_complete(0, 0));
        // 41 piezas: seguir subiendo con presupuesto hasta la última.
        assert!(!play_character_skin_complete(41, 0));
        assert!(!play_character_skin_complete(41, 12));
        assert!(!play_character_skin_complete(41, 40));
        assert!(play_character_skin_complete(41, 41));
    }
}

#[cfg(test)]
mod collision_bounds_tests {
    use super::collision_bounds_from_points;

    #[test]
    fn tree_uses_trunk_footprint_not_the_canopy() {
        // Base (tronco) de 1 m y copa de 10 m a 8 m de altura.
        let points = [
            [-0.5, 0.0, -0.5],
            [0.5, 0.0, 0.5],
            [-0.5, 8.0, -0.5],
            [0.5, 8.0, 0.5],
            [-5.0, 8.0, -5.0],
            [5.0, 8.0, 5.0],
            [-5.0, 12.0, -5.0],
            [5.0, 12.0, 5.0],
        ];
        let (min, max) = collision_bounds_from_points(&points).unwrap();
        // Huella = tronco (no la copa de ±5 m) y altura completa.
        assert!((max[0] - min[0] - 1.0).abs() < 1e-4);
        assert!((max[2] - min[2] - 1.0).abs() < 1e-4);
        assert!((min[1] - 0.0).abs() < 1e-4);
        assert!((max[1] - 12.0).abs() < 1e-4);
    }

    #[test]
    fn flat_box_keeps_its_full_base() {
        let mut points = Vec::new();
        for x in [-1.0f32, 1.0] {
            for z in [-2.0f32, 2.0] {
                for y in [0.0f32, 1.0] {
                    points.push([x, y, z]);
                }
            }
        }
        let (min, max) = collision_bounds_from_points(&points).unwrap();
        assert!((max[0] - min[0] - 2.0).abs() < 1e-4);
        assert!((max[2] - min[2] - 4.0).abs() < 1e-4);
    }
}
