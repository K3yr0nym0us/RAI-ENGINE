//! Tier global de texturas: selección de variantes GLB por tope de resolución,
//! LOD por distancia y reparto del tope a todos los arrays de texturas.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::engine3d::assets::texture_work::{WorkKey, WorkKind};
use crate::engine3d::config_3d::model_asset::MaterialTextureCpu;
use crate::engine3d::config_3d::static_model_cache::{
    CachedStaticModelPart, play_character_base_key, play_character_cache_key,
};
use crate::engine3d::config_3d::texture_graphics::{
    self, DEFAULT_TEXTURE_DETAIL_NEAR_M, TextureGraphicsTier,
};
use crate::engine3d::ecs::{EntityId, StaticModelPart, Transform};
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
    let (owner, material, slot) = parse_any_material_slot_key(key)?;
    (owner == model).then_some((material, slot))
}

/// Descompone cualquier clave `{model}::mat{N}[::ranura]` en sus tres partes.
/// `None` si la clave no es de una ranura de material (texturas embebidas).
fn parse_any_material_slot_key(key: &str) -> Option<(&str, u32, MaterialSlot)> {
    let (model, rest) = key.split_once("::mat")?;
    let (index, slot) = match rest.split_once("::") {
        Some((index, slot)) => (index, MaterialSlot::from_suffix(slot)?),
        None => (rest, MaterialSlot::Base),
    };
    Some((model, index.parse().ok()?, slot))
}

/// Orden de las cinco ranuras tal y como viajan en las piezas cacheadas.
const MATERIAL_SLOT_ORDER: [MaterialSlot; 5] = [
    MaterialSlot::Base,
    MaterialSlot::MetallicRoughness,
    MaterialSlot::Occlusion,
    MaterialSlot::Emissive,
    MaterialSlot::Normal,
];

/// `tex_idx` de las cinco ranuras de una pieza cacheada del jugador.
fn cached_part_slot_indices(part: &CachedStaticModelPart) -> [usize; 5] {
    [
        part.tex_idx,
        part.mr_tex_idx,
        part.ao_tex_idx,
        part.emissive_tex_idx,
        part.normal_tex_idx,
    ]
}

fn set_cached_part_slot_index(
    part: &mut CachedStaticModelPart,
    slot: MaterialSlot,
    tex_idx: usize,
) {
    match slot {
        MaterialSlot::Base => part.tex_idx = tex_idx,
        MaterialSlot::MetallicRoughness => part.mr_tex_idx = tex_idx,
        MaterialSlot::Occlusion => part.ao_tex_idx = tex_idx,
        MaterialSlot::Emissive => part.emissive_tex_idx = tex_idx,
        MaterialSlot::Normal => part.normal_tex_idx = tex_idx,
    }
}

fn set_static_part_slot_index(part: &mut StaticModelPart, slot: MaterialSlot, tex_idx: usize) {
    match slot {
        MaterialSlot::Base => part.tex_idx = tex_idx,
        MaterialSlot::MetallicRoughness => part.mr_tex_idx = tex_idx,
        MaterialSlot::Occlusion => part.ao_tex_idx = tex_idx,
        MaterialSlot::Emissive => part.emissive_tex_idx = tex_idx,
        MaterialSlot::Normal => part.normal_tex_idx = tex_idx,
    }
}

/// Capas nuevas de las cinco ranuras de una pieza del jugador tras re-subir el
/// tier. Solo devuelve `Some` en las ranuras cuya capa vieja fue reemplazada; el
/// albedo y los cuatro mapas siguen el mismo recambio.
fn relinked_cached_part_layers(
    tex_indices: [usize; 5],
    tex_layers: &[crate::engine3d::texture::TextureLayer],
    remap: &HashMap<crate::engine3d::texture::TextureLayer, crate::engine3d::texture::TextureLayer>,
) -> [Option<crate::engine3d::texture::TextureLayer>; 5] {
    let mut layers = [None; 5];
    for (index, tex_idx) in tex_indices.into_iter().enumerate() {
        let Some(&old) = tex_layers.get(tex_idx) else {
            continue;
        };
        if let Some(&new) = remap.get(&old) {
            layers[index] = Some(new);
        }
    }
    layers
}

/// Resumen de depuración de una ranura: capa y lado efectivo del tier vivo.
pub(crate) fn slot_side_debug(state: &State, key: &str) -> String {
    match state.texture_path_layers.get(key) {
        Some(&layer) => format!(
            "{layer} ({}px)",
            state
                .texture_cache_effective_side
                .get(key)
                .copied()
                .unwrap_or(0)
        ),
        None => "sin capa".to_string(),
    }
}

/// `model_id`s del jugador que entran en el repack del tier: su variante
/// `::play_character` ya está en GPU o su reemplazo sigue en cola. Se devuelve la
/// clave real del modelo (sin el sufijo de la variante), que es con la que se
/// cachean las capas `{model}::mat{N}`.
fn play_character_model_ids<'a>(
    has_player: bool,
    cached_keys: impl IntoIterator<Item = &'a str>,
    pending_model: Option<&str>,
) -> HashSet<String> {
    let mut models = HashSet::new();
    if !has_player {
        return models;
    }
    for key in cached_keys {
        if let Some(model) = play_character_base_key(key) {
            models.insert(model.to_string());
        }
    }
    if let Some(model) = pending_model {
        models.insert(model.to_string());
    }
    models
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
        crate::engine3d::texture::MaterialTextureRole,
    )>,
}

/// Tiempo del refresh por distancia aplicado al cerrar el job: solo lo lee el
/// `log::debug!` de cierre (cuántas entidades refrescó y cuánto costó).
#[derive(Debug, Clone, Copy)]
pub struct TierApplyTiming {
    /// Refresh por distancia de las entidades, diferido y repartido por frames.
    pub refresh: Duration,
}

impl TierApplyTiming {
    fn new() -> Self {
        Self {
            refresh: Duration::ZERO,
        }
    }
}

/// Cola del refresh por distancia que el cambio de tier programa pero **no**
/// ejecuta: la consume el job del repack cuando cierra (o en los frames
/// siguientes, con presupuesto). `arm` es idempotente para que un job sin
/// modelos que re-subir también acabe refrescando las entidades una sola vez.
#[derive(Debug, Default)]
pub struct DeferredEntityRefresh {
    pending: VecDeque<(EntityId, u32)>,
    armed: bool,
    applied: usize,
    /// Entidades cuyo modelo no iba en el repack: son las que pueden releer su
    /// `.raiasset` en el hilo del motor (la instrumentación las cuenta).
    uncovered: usize,
}

impl DeferredEntityRefresh {
    /// Programa el refresh una única vez. Las entidades llevan el tope ya
    /// calculado en el frame del cambio, así el resultado no depende de dónde
    /// esté la cámara cuando el job cierre.
    pub fn arm(&mut self, entries: impl IntoIterator<Item = (EntityId, u32)>) {
        if self.armed {
            return;
        }
        self.armed = true;
        self.pending.extend(entries);
    }

    fn take(&mut self) -> Option<(EntityId, u32)> {
        self.pending.pop_front()
    }

    fn is_done(&self) -> bool {
        self.armed && self.pending.is_empty()
    }

    fn record_applied(&mut self, uncovered: bool) {
        self.applied += 1;
        if uncovered {
            self.uncovered += 1;
        }
    }
}

/// Conteo de las capas de terreno que el hilo de preparación entrega al job:
/// el job no cierra hasta recibirlas todas (o hasta que la fase se dé por
/// terminada sin más capas en camino). Una capa que falla al prepararse cuenta
/// como recibida — conserva su contenido anterior — y no bloquea el cierre,
/// igual que el repack monolítico continuaba con la siguiente foto.
#[derive(Debug, Default)]
pub struct TerrainTierQueue {
    /// Capas esperadas (las fotos de terreno junto al plugin).
    total: usize,
    /// Capas recibidas, subidas o fallidas.
    received: usize,
    armed: bool,
    /// No va a llegar ninguna capa más: sin terreno, sin hilo o hilo muerto.
    closed: bool,
}

impl TerrainTierQueue {
    /// Programa la recepción de `total` capas. Idempotente.
    fn arm(&mut self, total: usize) {
        if self.armed {
            return;
        }
        self.armed = true;
        self.total = total;
        self.closed = total == 0;
    }

    /// Sin terreno que re-subir (sin base empaquetada o sin fotos): la fase
    /// queda terminada sin lanzar ningún hilo.
    fn skip(&mut self) {
        if self.armed {
            return;
        }
        self.armed = true;
        self.closed = true;
    }

    /// Una capa más entregada por el hilo, subida o fallida.
    fn record_received(&mut self) {
        self.received += 1;
    }

    /// El hilo de preparación terminó sin entregar el resto de capas.
    fn finish_disconnected(&mut self) {
        self.closed = true;
    }

    fn is_armed(&self) -> bool {
        self.armed
    }

    fn is_done(&self) -> bool {
        self.armed && (self.closed || self.received >= self.total)
    }
}

/// Un paso del re-enlace final: un binding skinned o las piezas del jugador
/// de un modelo. Se aplica de uno en uno con presupuesto, nunca todos en un
/// solo frame.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RelinkStep {
    Binding(EntityId),
    PlayCharacter(String),
}

/// Cola del re-enlace (bindings + jugador) que el job aplica al cerrar,
/// tras el refresh. `arm` es idempotente y la cola solo se da por terminada
/// cuando se consume entera: hasta entonces el job no emite `Finished` ni
/// drena los items `TierApply`/`Repack` que bloquean el selector.
#[derive(Debug, Default)]
pub struct DeferredRelink {
    pending: VecDeque<RelinkStep>,
    armed: bool,
}

impl DeferredRelink {
    fn arm(&mut self, steps: impl IntoIterator<Item = RelinkStep>) {
        if self.armed {
            return;
        }
        self.armed = true;
        self.pending.extend(steps);
    }

    fn take(&mut self) -> Option<RelinkStep> {
        self.pending.pop_front()
    }

    fn is_armed(&self) -> bool {
        self.armed
    }

    fn is_done(&self) -> bool {
        self.armed && self.pending.is_empty()
    }
}

/// Job de re-subida de texturas al cambiar de tier. La lectura del `.raiasset`
/// ocurre en un hilo; el motor sube una **textura** por vuelta con presupuesto de
/// 8 ms para no congelar la UI. Al cerrar el repack el mismo job aplica, en
/// orden y también por frames, el refresh por distancia, el terreno (decodificado
/// en fondo y subido capa a capa) y el re-enlace de bindings/jugador. El job no
/// cierra —ni drena `TierApply`/`Repack`, ni emite `Finished`— hasta agotar las
/// tres colas.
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
        crate::engine3d::texture::MaterialTextureRole,
    )>,
    /// Modelo cuyas texturas están en `pending` (`None` si no hay ninguno).
    pub current_model: Option<String>,
    /// Recambio de capas producido por este job (`capa vieja -> capa nueva`).
    /// Lo usan las piezas del jugador para re-apuntar sus cinco ranuras.
    pub layer_remap:
        HashMap<crate::engine3d::texture::TextureLayer, crate::engine3d::texture::TextureLayer>,
    /// El worker terminó: puede quedar `pending` por subir.
    pub rx_closed: bool,
    /// Alguna textura no quedó en la resolución del tier: se avisa al enlazar y
    /// su capa queda en blanco (no se puede enseñar contenido a medias).
    pub upload_failed: bool,
    /// El repack terminó: toca refresh por distancia, terreno y cierre.
    pub repack_done: bool,
    /// Entidades que faltan por refrescar (una por paso, con presupuesto).
    pub deferred_refresh: DeferredEntityRefresh,
    /// Canal del hilo de preparación de terreno; entrega una capa preparada
    /// por mensaje para subirla en el paso del poll que toca.
    pub terrain_rx: Option<
        std::sync::mpsc::Receiver<crate::engine3d::config_3d::worldgen::PreparedTerrainTierLayer>,
    >,
    /// Capas de terreno recibidas/subidas de la fase diferida.
    pub terrain_queue: TerrainTierQueue,
    /// Bindings y jugador que faltan por re-enlazar (uno por paso).
    pub relink_queue: DeferredRelink,
    /// Tiempo del refresh diferido, para el `log::debug!` de cierre.
    pub timing: TierApplyTiming,
}

/// El job solo puede cerrarse cuando el worker terminó y no queda ninguna
/// textura pendiente del modelo en curso. Si se cierra antes, un cambio de tier
/// a mitad quedaría aplicado a medias.
fn repack_job_completed(rx_closed: bool, pending: usize, has_current_model: bool) -> bool {
    rx_closed && pending == 0 && !has_current_model
}

/// El job solo puede cerrar (emitir `Finished` y drenar el bloqueo del
/// selector) cuando **todas** sus fases diferidas se agotaron: repack,
/// refresh, terreno y re-enlace. Mientras quede una capa de terreno por
/// subir o un binding por re-enlazar el selector sigue bloqueado.
fn tier_job_can_finish(
    repack_done: bool,
    refresh_done: bool,
    terrain_done: bool,
    relink_done: bool,
) -> bool {
    repack_done && refresh_done && terrain_done && relink_done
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
    fn texture_model_id_for_asset(&self, asset_path: &str) -> String {
        let key = self.model_cache_key(asset_path);
        play_character_base_key(&key).unwrap_or(&key).to_string()
    }

    /// Re-apunta las cinco ranuras (albedo, MR, AO, emisivo y normal) de las
    /// piezas cacheadas del jugador a las capas nuevas del tier.
    fn relink_play_character_cached_parts(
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
        let cache_key_base = self.texture_model_id_for_asset(&asset_path);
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
        // Instrumentación del contrato del jugador: sus cinco capas por material
        // deben tener el lado efectivo del tier vivo en la instalación y tras
        // cada cambio (compara con una entidad normal en el mismo log).
        if self.play_character_entity == Some(entity_id) && log::log_enabled!(log::Level::Debug) {
            for part in &asset.parts {
                let base = format!("{cache_key_base}::mat{}", part.material_index);
                log::debug!(
                    "[texturas] jugador {cache_key_base} mat{}: albedo {} · mr {} · ao {} · emissive {} · normal {}",
                    part.material_index,
                    slot_side_debug(self, &base),
                    slot_side_debug(self, &format!("{base}::mr")),
                    slot_side_debug(self, &format!("{base}::ao")),
                    slot_side_debug(self, &format!("{base}::emissive")),
                    slot_side_debug(self, &format!("{base}::normal")),
                );
            }
        }
    }

    fn ensure_tex_idx_for_layer(&mut self, layer: crate::engine3d::texture::TextureLayer) -> usize {
        if let Some(idx) = self.tex_layers.iter().position(|&l| l == layer) {
            return idx;
        }
        let idx = self.tex_layers.len();
        self.tex_layers.push(layer);
        match crate::engine3d::texture::layer_block_array_slot(layer) {
            Some(crate::engine3d::texture::BlockArraySlot::Main) => {
                self.hi_res_tex_indices.insert(idx);
            }
            Some(crate::engine3d::texture::BlockArraySlot::Mid) => {
                self.mid_res_tex_indices.insert(idx);
            }
            None => {}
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
        let busy = state.texture_work_busy();
        // Restore del mundo con trabajo de texturas en marcha: se encola igual
        // que un cambio manual y se aplica cuando el último termine.
        if state.tier_bake_tracker.request_tier(t, busy).is_some() {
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
    fn deferred_refresh_is_armed_once_and_applies_each_entity_exactly_once() {
        let mut refresh = DeferredEntityRefresh::default();
        refresh.arm([(1, 256), (2, 512)]);
        // Un segundo armado (job reemplazado antes de arrancar) no duplica el
        // trabajo: el refresh se ejecuta una sola vez.
        refresh.arm([(1, 256), (2, 512), (3, 1024)]);
        assert_eq!(refresh.pending.len(), 2);
        assert!(!refresh.is_done());

        let mut seen = Vec::new();
        while let Some(entry) = refresh.take() {
            refresh.record_applied(false);
            seen.push(entry);
        }
        assert_eq!(seen, vec![(1, 256), (2, 512)]);
        assert_eq!(refresh.applied, 2);
        assert!(refresh.is_done());
        assert_eq!(refresh.take(), None);
        // Ya terminado, un nuevo armado tampoco lo reabre.
        refresh.arm([(4, 2048)]);
        assert!(refresh.is_done());
    }

    #[test]
    fn tier_change_without_repack_still_refreshes_the_entities() {
        // Repack sin modelos: el job cierra en la primera vuelta…
        assert!(repack_job_completed(true, 0, false));
        // …pero el refresh sigue armado y aplica cada entidad exactamente una
        // vez, sin depender de que hubiera texturas que re-subir.
        let mut refresh = DeferredEntityRefresh::default();
        refresh.arm([(7, 512), (9, 1024)]);
        assert!(!refresh.is_done());
        assert_eq!(refresh.take(), Some((7, 512)));
        refresh.record_applied(true);
        assert_eq!(refresh.take(), Some((9, 1024)));
        refresh.record_applied(false);
        assert!(refresh.is_done());
        assert_eq!(refresh.applied, 2);
        assert_eq!(refresh.uncovered, 1);
    }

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

    #[test]
    fn tier_job_only_finishes_when_terrain_and_relink_queues_are_drained() {
        // El drenaje de TierApply/Repack (el bloqueo del selector) solo ocurre
        // al cerrar el job: mientras quede terreno por subir o un binding por
        // re-enlazar, cerrar es imposible aunque repack y refresh terminasen.
        assert!(!tier_job_can_finish(false, true, true, true));
        assert!(!tier_job_can_finish(true, false, true, true));
        assert!(!tier_job_can_finish(true, true, false, true));
        assert!(!tier_job_can_finish(true, true, true, false));
        assert!(tier_job_can_finish(true, true, true, true));
    }

    #[test]
    fn terrain_queue_finishes_when_all_layers_arrive_including_failed_ones() {
        let mut queue = TerrainTierQueue::default();
        assert!(!queue.is_done(), "sin armar la fase no está terminada");
        queue.arm(7);
        // Un segundo armado no reabre ni duplica la espera.
        queue.arm(7);
        assert!(!queue.is_done());
        // Seis capas recibidas (una falló al prepararse: cuenta igual, su
        // capa conserva el contenido anterior y no bloquea el cierre).
        for _ in 0..6 {
            queue.record_received();
        }
        assert!(!queue.is_done());
        queue.record_received();
        assert!(queue.is_done());
    }

    #[test]
    fn terrain_queue_skipped_or_disconnected_still_finishes() {
        // Sin base empaquetada o sin fotos junto al plugin no se lanza hilo:
        // la fase termina en el acto y el job puede cerrar.
        let mut skipped = TerrainTierQueue::default();
        skipped.skip();
        assert!(skipped.is_done());

        // El hilo murió a mitad de camino: lo que no llegó no bloquea nunca.
        let mut cut = TerrainTierQueue::default();
        cut.arm(7);
        cut.record_received();
        assert!(!cut.is_done());
        cut.finish_disconnected();
        assert!(cut.is_done());
    }

    #[test]
    fn deferred_relink_applies_each_step_once_and_only_then_is_done() {
        // El re-enlace ya no recorre todos los bindings en un frame: se
        // consume paso a paso y solo al agotarlo el job puede cerrar.
        let mut relink = DeferredRelink::default();
        assert!(!relink.is_done());
        relink.arm([
            RelinkStep::Binding(1),
            RelinkStep::Binding(2),
            RelinkStep::PlayCharacter("model_p".to_string()),
        ]);
        // Un segundo armado (snapshot repetido) no duplica el trabajo.
        relink.arm([RelinkStep::Binding(3)]);
        assert!(!relink.is_done());
        assert_eq!(relink.take(), Some(RelinkStep::Binding(1)));
        assert!(!relink.is_done());
        assert_eq!(relink.take(), Some(RelinkStep::Binding(2)));
        assert!(!relink.is_done());
        assert_eq!(
            relink.take(),
            Some(RelinkStep::PlayCharacter("model_p".to_string()))
        );
        assert!(relink.is_done());
        assert_eq!(relink.take(), None);
    }

    fn cached_part_with_slots(slots: [usize; 5]) -> CachedStaticModelPart {
        CachedStaticModelPart {
            mesh_idx: 0,
            tex_idx: slots[0],
            mr_tex_idx: slots[1],
            ao_tex_idx: slots[2],
            emissive_tex_idx: slots[3],
            normal_tex_idx: slots[4],
            local_bounds: ([0.0; 3], [1.0; 3]),
            forward_xz: glam::Vec2::Y,
            roughness: 1.0,
            metallic: 0.0,
            ior: 0.0,
            base_color_factor: [1.0; 4],
            emissive_factor: [0.0; 3],
            normal_scale: 1.0,
            alpha_mode: 0,
            alpha_cutoff: 0.5,
        }
    }

    #[test]
    fn player_cached_parts_follow_all_five_repacked_slots() {
        let tex_layers = [10, 11, 12, 13, 14];
        let remap: HashMap<u32, u32> = (10..15).zip(100..105).collect();
        let mut part = cached_part_with_slots([0, 1, 2, 3, 4]);

        let layers =
            relinked_cached_part_layers(cached_part_slot_indices(&part), &tex_layers, &remap);
        assert_eq!(
            layers,
            [Some(100), Some(101), Some(102), Some(103), Some(104)],
            "albedo, MR, AO, emisivo y normal deben seguir el recambio"
        );
        for (index, layer) in layers.into_iter().enumerate() {
            if let Some(layer) = layer {
                set_cached_part_slot_index(&mut part, MATERIAL_SLOT_ORDER[index], layer as usize);
            }
        }
        assert_eq!(cached_part_slot_indices(&part), [100, 101, 102, 103, 104]);

        // Una ranura ausente (`usize::MAX`) no se inventa.
        let missing = cached_part_with_slots([0, 1, 2, usize::MAX, 4]);
        let layers =
            relinked_cached_part_layers(cached_part_slot_indices(&missing), &tex_layers, &remap);
        assert_eq!(layers[3], None);
        assert_eq!(layers[0], Some(100));
    }

    #[test]
    fn player_model_enters_repack_only_when_its_mesh_is_installed() {
        // Variante `::play_character` en GPU: el modelo real entra sin el sufijo.
        let models =
            play_character_model_ids(true, ["model_p", "model_jugador::play_character"], None);
        assert!(models.contains("model_jugador"));
        assert!(
            !models
                .iter()
                .any(|model| model.ends_with("::play_character"))
        );

        // Reemplazo en cola: también cuenta mientras espera la malla.
        let pending = play_character_model_ids(true, std::iter::empty(), Some("model_nuevo"));
        assert!(pending.contains("model_nuevo"));

        // Sin jugador no se añade nada aunque quede una variante cacheada.
        assert!(
            play_character_model_ids(
                false,
                ["model_jugador::play_character"],
                Some("model_nuevo")
            )
            .is_empty()
        );
    }
}
