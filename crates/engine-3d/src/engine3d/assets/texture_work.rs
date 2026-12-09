//! Cola global y autoritativa del trabajo de texturas.
//!
//! Import (bake del tier activo), bake de tiers superiores, subida a GPU y
//! cambio/aplicación de tier pasan por aquí. El selector de resolución del
//! editor se bloquea con un único valor derivado de esta cola: mientras quede
//! un trabajo pendiente (o un cambio de tier en vuelo) no se puede cambiar.
//!
//! Cada trabajo tiene un [`WorkId`] monotónico y se cierra exactamente una vez,
//! por éxito, fallo o drenaje. Varias peticiones del mismo
//! `(modelo, tipo, tier, textura)` se fusionan en un solo item con contador de
//! referencias: no se libera hasta que la última petición termina.

use std::collections::HashMap;

use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event};

/// Token monotónico de un trabajo encolado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WorkId(u64);

impl WorkId {
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// Tipo de trabajo de texturas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkKind {
    /// Bake del tier activo o de un tier superior.
    BakeTier,
    /// Subida a GPU del tier activo.
    GpuUpload,
    /// Aplicación de un tier: tope, re-apuntado de assets y arranque del repack.
    TierApply,
    /// Re-subida a GPU de las texturas de un modelo durante el cambio de tier.
    Repack,
}

impl WorkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BakeTier => "bake_tier",
            Self::GpuUpload => "gpu_upload",
            Self::TierApply => "tier_apply",
            Self::Repack => "repack",
        }
    }
}

/// Identidad de un trabajo: dos peticiones con la misma clave se fusionan.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WorkKey {
    pub model_id: String,
    pub kind: WorkKind,
    pub tier: Option<u16>,
    /// Clave de la textura concreta; `None` = lote completo del modelo.
    pub texture: Option<String>,
}

impl WorkKey {
    fn new(model_id: impl Into<String>, kind: WorkKind, tier: Option<u16>) -> Self {
        Self {
            model_id: model_id.into(),
            kind,
            tier,
            texture: None,
        }
    }

    /// Bake del tier activo de una importación (el tier no forma parte de la
    /// clave: un cambio de tier espera a que este trabajo cierre).
    pub fn active_bake(model_id: impl Into<String>) -> Self {
        Self::new(model_id, WorkKind::BakeTier, None)
    }

    /// Bake de un tier superior concreto.
    pub fn tier_bake(model_id: impl Into<String>, tier: u16) -> Self {
        Self::new(model_id, WorkKind::BakeTier, Some(tier))
    }

    /// Subida a GPU del tier activo.
    pub fn gpu_upload(model_id: impl Into<String>) -> Self {
        Self::new(model_id, WorkKind::GpuUpload, None)
    }

    pub fn tier_apply(model_id: impl Into<String>, tier: u16) -> Self {
        Self::new(model_id, WorkKind::TierApply, Some(tier))
    }

    pub fn repack(model_id: impl Into<String>, tier: u16) -> Self {
        Self::new(model_id, WorkKind::Repack, Some(tier))
    }

    /// Misma textura concreta de un modelo en otro tipo de trabajo.
    pub fn with_texture(mut self, texture: impl Into<String>) -> Self {
        self.texture = Some(texture.into());
        self
    }
}

/// Estado de un trabajo. `Done`/`Failed` no se guardan: al cerrar se devuelve el
/// item y se elimina de la cola.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkState {
    Queued,
    Running,
    Done,
    Failed(String),
}

/// Un trabajo de texturas encolado.
#[derive(Clone, Debug)]
pub struct WorkItem {
    pub id: WorkId,
    pub key: WorkKey,
    pub state: WorkState,
    /// Peticiones fusionadas: el item no se cierra hasta que todas terminan.
    pub refs: u32,
}

impl WorkItem {
    pub fn is_pending(&self) -> bool {
        matches!(self.state, WorkState::Queued | WorkState::Running)
    }
}

/// Cola global de trabajo de texturas (ver documentación del módulo).
#[derive(Default, Debug)]
pub struct TextureWorkQueue {
    next_id: u64,
    items: Vec<WorkItem>,
    index: HashMap<WorkKey, WorkId>,
}

impl TextureWorkQueue {
    /// Anota un trabajo. Si ya hay uno pendiente con la misma clave, suma una
    /// referencia y devuelve el mismo token en vez de duplicar el item.
    pub fn enqueue(&mut self, key: WorkKey) -> WorkId {
        if let Some(&id) = self.index.get(&key)
            && let Some(item) = self.items.iter_mut().find(|item| item.id == id)
        {
            item.refs += 1;
            return id;
        }
        self.next_id += 1;
        let id = WorkId(self.next_id);
        self.index.insert(key.clone(), id);
        self.items.push(WorkItem {
            id,
            key,
            state: WorkState::Queued,
            refs: 1,
        });
        id
    }

    /// Marca el trabajo como en ejecución. `false` si ya no existe o ya corría.
    pub fn mark_running(&mut self, id: WorkId) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        if item.state == WorkState::Queued {
            item.state = WorkState::Running;
            true
        } else {
            false
        }
    }

    /// Cierra una petición. Con referencias pendientes el item sigue vivo
    /// (`None`); al cerrar la última se elimina y se devuelve como `Done`.
    pub fn complete(&mut self, id: WorkId) -> Option<WorkItem> {
        let position = self.items.iter().position(|item| item.id == id)?;
        if self.items[position].refs > 1 {
            self.items[position].refs -= 1;
            return None;
        }
        let mut item = self.items.remove(position);
        self.index.remove(&item.key);
        item.state = WorkState::Done;
        Some(item)
    }

    /// Cierra el trabajo entero como fallido, aunque queden referencias: un
    /// fallo no puede dejar el selector bloqueado esperando lotes que no llegan.
    pub fn fail(&mut self, id: WorkId, reason: String) -> Option<WorkItem> {
        let position = self.items.iter().position(|item| item.id == id)?;
        let mut item = self.items.remove(position);
        self.index.remove(&item.key);
        item.state = WorkState::Failed(reason);
        Some(item)
    }

    pub fn id_for_key(&self, key: &WorkKey) -> Option<WorkId> {
        self.index.get(key).copied()
    }

    /// Elimina todos los trabajos de un modelo (y de sus variantes
    /// `modelo::sufijo`, como la del jugador) y los devuelve.
    pub fn drain_model(&mut self, model_id: &str) -> Vec<WorkItem> {
        let prefix = format!("{model_id}::");
        self.drain_where(|item| {
            item.key.model_id == model_id || item.key.model_id.starts_with(&prefix)
        })
    }

    /// Elimina todos los trabajos de un tipo y los devuelve.
    pub fn drain_kind(&mut self, kind: WorkKind) -> Vec<WorkItem> {
        self.drain_where(|item| item.key.kind == kind)
    }

    /// Vacía la cola (reset de escena, cierre).
    pub fn drain_all(&mut self) -> Vec<WorkItem> {
        self.drain_where(|_| true)
    }

    fn drain_where(&mut self, predicate: impl Fn(&WorkItem) -> bool) -> Vec<WorkItem> {
        let (drained, kept): (Vec<WorkItem>, Vec<WorkItem>) = std::mem::take(&mut self.items)
            .into_iter()
            .partition(|item| predicate(item));
        self.items = kept;
        self.index.clear();
        for item in &self.items {
            self.index.insert(item.key.clone(), item.id);
        }
        drained
    }

    /// Hay algún trabajo pendiente.
    pub fn is_busy(&self) -> bool {
        self.items.iter().any(WorkItem::is_pending)
    }

    /// Trabajos pendientes (items, no referencias).
    pub fn pending_count(&self) -> usize {
        self.items.iter().filter(|item| item.is_pending()).count()
    }

    pub fn item(&self, id: WorkId) -> Option<&WorkItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn items(&self) -> &[WorkItem] {
        &self.items
    }
}

impl State {
    /// Hay trabajo de texturas en vuelo: cola pendiente o repack del cambio de
    /// tier. No cuenta el tier encolado a la espera (eso lo mira [`Self::texture_work_busy`]).
    pub(crate) fn texture_work_in_flight(&self) -> bool {
        self.texture_work_queue.is_busy() || self.texture_tier_job.is_some()
    }

    /// Valor único que bloquea el selector de resolución del editor: hay trabajo
    /// de texturas en vuelo o un cambio de tier encolado esperándolo.
    pub fn texture_work_busy(&self) -> bool {
        self.texture_work_in_flight() || self.tier_bake_tracker.has_pending_tier()
    }

    /// Trabajos pendientes en la cola (sin contar el cambio de tier en vuelo).
    pub fn texture_work_pending(&self) -> usize {
        self.texture_work_queue.pending_count()
    }

    /// Emite `models_list` solo si el flag global cambió respecto al último
    /// snapshot enviado: el editor lo lee de ahí y no hace falta spamear.
    pub fn sync_texture_work_flag(&mut self) {
        if self.texture_work_last_busy != self.texture_work_busy() {
            self.send_models_list();
        }
    }

    /// Anota trabajo y actualiza el flag si hizo falta.
    pub fn begin_texture_work(&mut self, key: WorkKey) -> WorkId {
        let id = self.texture_work_queue.enqueue(key);
        self.sync_texture_work_flag();
        id
    }

    /// Anota un lote de trabajos con un solo aviso al editor.
    pub fn begin_texture_work_batch(
        &mut self,
        keys: impl IntoIterator<Item = WorkKey>,
    ) -> Vec<WorkId> {
        let ids: Vec<WorkId> = keys
            .into_iter()
            .map(|key| self.texture_work_queue.enqueue(key))
            .collect();
        self.sync_texture_work_flag();
        ids
    }

    /// Cierra una petición de la clave dada. `true` si el item quedó cerrado.
    pub fn finish_texture_work(&mut self, key: &WorkKey) -> bool {
        let Some(id) = self.texture_work_queue.id_for_key(key) else {
            return false;
        };
        let closed = self.texture_work_queue.complete(id).is_some();
        self.sync_texture_work_flag();
        closed
    }

    /// Marca la clave como en ejecución (idempotente).
    pub fn run_texture_work(&mut self, key: &WorkKey) {
        if let Some(id) = self.texture_work_queue.id_for_key(key) {
            self.texture_work_queue.mark_running(id);
        }
    }

    /// Cierra la clave como fallida y avisa al editor. Un fallo nunca deja el
    /// item vivo: el selector no puede quedarse bloqueado para siempre.
    pub fn fail_texture_work(&mut self, key: &WorkKey, reason: String) -> bool {
        let Some(id) = self.texture_work_queue.id_for_key(key) else {
            return false;
        };
        let Some(item) = self.texture_work_queue.fail(id, reason.clone()) else {
            return false;
        };
        send_event(&EngineEvent::TextureWorkFailed {
            model_id: item.key.model_id.clone(),
            work: item.key.kind.as_str().to_string(),
            tier: item.key.tier,
            reason,
        });
        self.sync_texture_work_flag();
        true
    }

    /// Drena el trabajo de un modelo (borrado, fallo de carga) y actualiza el flag.
    pub fn drain_texture_work_for_model(&mut self, model_id: &str) {
        let drained = self.texture_work_queue.drain_model(model_id);
        for item in &drained {
            log::debug!(
                "[texturas] trabajo drenado: {} {:?} tier={:?}",
                item.key.model_id,
                item.key.kind,
                item.key.tier
            );
        }
        self.sync_texture_work_flag();
    }

    /// Drena la cola entera (reset de escena, cierre) y actualiza el flag.
    pub fn drain_all_texture_work(&mut self) {
        let drained = self.texture_work_queue.drain_all();
        for item in &drained {
            log::debug!(
                "[texturas] trabajo drenado: {} {:?} tier={:?}",
                item.key.model_id,
                item.key.kind,
                item.key.tier
            );
        }
        self.sync_texture_work_flag();
    }
}

#[cfg(test)]
mod tests {
    use super::{TextureWorkQueue, WorkKey, WorkState};

    fn bake(model: &str, tier: u16) -> WorkKey {
        WorkKey::tier_bake(model, tier)
    }

    #[test]
    fn enqueue_two_models_keeps_busy_until_both_finish() {
        let mut queue = TextureWorkQueue::default();
        let a = queue.enqueue(bake("model_a", 2048));
        let b = queue.enqueue(bake("model_b", 2048));
        assert!(queue.is_busy());
        assert_eq!(queue.pending_count(), 2);

        assert!(queue.complete(a).is_some());
        assert!(queue.is_busy(), "queda el lote de model_b");
        assert!(queue.complete(b).is_some());
        assert!(!queue.is_busy());
        assert_eq!(queue.pending_count(), 0);
    }

    #[test]
    fn failure_removes_the_item_and_reports_it() {
        let mut queue = TextureWorkQueue::default();
        let id = queue.enqueue(bake("model_a", 4096));
        let failed = queue.fail(id, "sin memoria".to_string()).expect("item");
        assert_eq!(failed.state, WorkState::Failed("sin memoria".into()));
        assert!(!queue.is_busy(), "un fallo no puede dejar la cola colgada");
        assert!(queue.item(id).is_none());
    }

    #[test]
    fn duplicate_model_tier_texture_merges_into_one_item() {
        let mut queue = TextureWorkQueue::default();
        let key = bake("model_a", 2048).with_texture("material_0:albedo");
        let first = queue.enqueue(key.clone());
        let second = queue.enqueue(key);
        assert_eq!(first, second, "misma clave, mismo token");
        assert_eq!(queue.pending_count(), 1);
        assert_eq!(queue.items()[0].refs, 2, "una referencia por petición");

        assert!(queue.complete(first).is_none(), "queda la segunda petición");
        assert!(queue.is_busy());
        assert!(queue.complete(second).is_some());
        assert!(!queue.is_busy());
    }

    #[test]
    fn overlapping_batches_for_one_model_need_both_tokens() {
        let mut queue = TextureWorkQueue::default();
        // Dos lotes del mismo modelo y tier, con texturas distintas.
        let a = queue.enqueue(bake("model_a", 2048).with_texture("material_0:albedo"));
        let b = queue.enqueue(bake("model_a", 2048).with_texture("material_1:normal"));
        assert!(queue.complete(a).is_some());
        assert!(queue.is_busy(), "el segundo lote sigue en vuelo");
        assert!(queue.complete(b).is_some());
        assert!(!queue.is_busy());
    }

    #[test]
    fn drain_model_empties_only_that_model() {
        let mut queue = TextureWorkQueue::default();
        queue.enqueue(bake("model_a", 2048));
        queue.enqueue(bake("model_a", 4096));
        // La variante del jugador cuelga del mismo modelo con sufijo.
        queue.enqueue(WorkKey::gpu_upload("model_a::play_character"));
        queue.enqueue(WorkKey::gpu_upload("model_b"));
        let drained = queue.drain_model("model_a");
        assert_eq!(drained.len(), 3);
        assert!(queue.is_busy(), "model_b sigue en cola");
        assert_eq!(queue.pending_count(), 1);
    }

    #[test]
    fn drain_all_on_scene_reset_leaves_the_queue_idle() {
        let mut queue = TextureWorkQueue::default();
        queue.enqueue(bake("model_a", 2048));
        queue.enqueue(WorkKey::gpu_upload("model_b"));
        queue.enqueue(WorkKey::tier_apply("model_c", 4096));
        let drained = queue.drain_all();
        assert_eq!(drained.len(), 3);
        assert!(!queue.is_busy());
        assert_eq!(queue.pending_count(), 0);
    }

    #[test]
    fn running_state_is_idempotent() {
        let mut queue = TextureWorkQueue::default();
        let id = queue.enqueue(WorkKey::gpu_upload("model_a"));
        assert!(queue.mark_running(id));
        assert!(!queue.mark_running(id));
        assert!(queue.complete(id).is_some());
    }
}
