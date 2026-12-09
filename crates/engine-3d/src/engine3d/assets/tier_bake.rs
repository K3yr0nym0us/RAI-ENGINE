//! Estado del horneado de tiers de un modelo importado.
//!
//! Al importar se hornea primero el tier activo: su cadena se codifica desde el
//! lado del tier hacia abajo y los niveles por encima no se comprimen ni se
//! guardan. Después, en el mismo hilo y sin bloquear la UI, se hornean los tiers
//! superiores que falten, todos en un único recorrido paralelo sobre
//! `(tier, textura)`. Mientras dure, el modelo queda en `baking_tiers`; el editor
//! lee ese estado del motor y mantiene bloqueado el selector de resolución hasta
//! que todos los tiers están en disco.
//!
//! El estado sale del propio trabajo (`Started`/`Finished`), no de listar el
//! directorio: el hilo que escribe los `.raiasset` no puede adelantarse al que
//! decide el estado.

use std::collections::HashSet;
use std::sync::mpsc;

use rai_engine_core::assets::AssetState;

use crate::engine3d::assets::texture_work::WorkKey;
use crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier;
use crate::engine3d::engine::State;

/// Resultado del lote de tiers superiores de un modelo.
pub struct TierBakeReport {
    pub model_id: String,
    /// Tiers que se intentaron hornear en este lote (lados en px).
    pub tiers: Vec<u16>,
    /// `(lado, error)` de los que fallaron.
    pub failures: Vec<(u16, String)>,
    pub elapsed_ms: u128,
}

/// Mensajes del hilo de importación al motor.
pub enum TierBakeMsg {
    /// El lote va a empezar a comprimir: mientras no llegue `Finished`, el
    /// modelo no puede quedar `ready`.
    Started { model_id: String, tiers: Vec<u16> },
    /// El lote terminó, con o sin fallos.
    Finished(TierBakeReport),
}

pub type TierBakeTx = mpsc::Sender<TierBakeMsg>;
pub type TierBakeRx = mpsc::Receiver<TierBakeMsg>;

pub fn channel() -> (TierBakeTx, TierBakeRx) {
    mpsc::channel()
}

/// Estado del modelo mientras se hornean los tiers superiores: `baking_tiers`
/// hasta el último y `ready` solo cuando no queda ninguno.
pub fn state_with_pending_tiers(pending_upper: usize) -> AssetState {
    if pending_upper == 0 {
        AssetState::Ready
    } else {
        AssetState::BakingTiers
    }
}

/// Tiers pendientes que declara el primer `mark_baked`. Si el lote ya está en
/// vuelo, que el disco todavía no liste ficheros —o que el hilo que escribe se
/// adelante— no puede cerrar el modelo en `ready`: queda al menos uno pendiente
/// hasta que llegue el `Finished`.
pub fn pending_upper_tiers_after_publish(pending_on_disk: usize, batch_in_flight: bool) -> usize {
    if batch_in_flight {
        pending_on_disk.max(1)
    } else {
        pending_on_disk
    }
}

/// Lotes de horneado en vuelo y cambio de tier encolado mientras dura el lote.
///
/// Se añade en `Started` y se quita en `Finished`; el tier pedido mientras hay
/// un lote se aplica solo cuando el conjunto queda vacío.
#[derive(Default, Debug)]
pub struct TierBakeTracker {
    in_flight: HashSet<String>,
    pending_tier: Option<TextureGraphicsTier>,
}

impl TierBakeTracker {
    /// Hay algún lote comprimiendo tiers ahora mismo.
    pub fn is_in_flight(&self) -> bool {
        !self.in_flight.is_empty()
    }

    /// Este modelo concreto está horneando tiers.
    pub fn is_baking(&self, model_id: &str) -> bool {
        self.in_flight.contains(model_id)
    }

    /// Registra un `Started`; `true` si el lote no estaba ya contado.
    pub fn mark_started(&mut self, model_id: &str) -> bool {
        self.in_flight.insert(model_id.to_string())
    }

    /// Registra un `Finished`; `true` si el lote estaba en vuelo.
    pub fn mark_finished(&mut self, model_id: &str) -> bool {
        self.in_flight.remove(model_id)
    }

    /// Encola el tier si hay trabajo de texturas en vuelo; si no, lo devuelve
    /// para aplicarlo en el acto. Si se pide otro tier mientras hay uno
    /// encolado, gana el último. `busy` lo decide el llamador con la cola
    /// global, no este tracker.
    pub fn request_tier(
        &mut self,
        tier: TextureGraphicsTier,
        busy: bool,
    ) -> Option<TextureGraphicsTier> {
        if busy {
            self.pending_tier = Some(tier);
            None
        } else {
            Some(tier)
        }
    }

    /// Tier pendiente, solo cuando no queda trabajo de texturas en vuelo.
    pub fn take_pending_tier_if_idle(&mut self, busy: bool) -> Option<TextureGraphicsTier> {
        if busy {
            return None;
        }
        self.pending_tier.take()
    }

    /// Hay un cambio de tier esperando a que termine el trabajo en vuelo.
    pub fn has_pending_tier(&self) -> bool {
        self.pending_tier.is_some()
    }

    /// Descarta el tier encolado (el usuario volvió al que ya está aplicado).
    pub fn cancel_pending_tier(&mut self) {
        self.pending_tier = None;
    }

    /// Reset de escena o cierre: nada queda colgado de la escena anterior.
    pub fn clear(&mut self) {
        self.in_flight.clear();
        self.pending_tier = None;
    }
}

impl State {
    /// Recoge los mensajes del horneado. No bloquea: lo llama el poll de
    /// precargas de cada frame. El poll se ejecuta antes de procesar las
    /// precargas para que `Started` esté contado cuando llega el tier activo.
    pub fn poll_tier_bakes(&mut self) {
        let mut messages = Vec::new();
        while let Ok(message) = self.tier_bake_rx.try_recv() {
            messages.push(message);
        }
        for message in messages {
            match message {
                TierBakeMsg::Started { model_id, tiers } => {
                    self.on_tier_bake_started(&model_id, &tiers);
                }
                TierBakeMsg::Finished(report) => self.on_tier_bake_report(report),
            }
        }
        self.apply_pending_tier_change_if_idle();
        self.sync_texture_work_flag();
    }

    /// El lote empezó de verdad: cada tier pasa a la cola global como trabajo en
    /// ejecución y el modelo a `baking_tiers`. Idempotente si llega dos veces:
    /// la segunda suma una referencia que cerrará su propio `Finished`.
    fn on_tier_bake_started(&mut self, model_id: &str, tiers: &[u16]) {
        let was_baking = self.tier_bake_tracker.is_baking(model_id);
        self.tier_bake_tracker.mark_started(model_id);
        let keys: Vec<WorkKey> = tiers
            .iter()
            .map(|tier| WorkKey::tier_bake(model_id, *tier))
            .collect();
        let ids = self.begin_texture_work_batch(keys);
        for id in ids {
            self.texture_work_queue.mark_running(id);
        }
        if was_baking {
            return;
        }
        log::debug!(
            "[bake] {model_id}: {} tiers en horneado en segundo plano",
            tiers.len()
        );
        if self.imported_model_registry.get(model_id).is_some() {
            self.imported_model_registry
                .set_state(model_id, AssetState::BakingTiers);
            self.send_models_list();
        }
    }

    fn on_tier_bake_report(&mut self, report: TierBakeReport) {
        self.tier_bake_tracker.mark_finished(&report.model_id);
        for tier in &report.tiers {
            let key = WorkKey::tier_bake(&report.model_id, *tier);
            match report.failures.iter().find(|(failed, _)| failed == tier) {
                Some((_, error)) => {
                    self.fail_texture_work(&key, format!("tier {tier}px: {error}"));
                }
                None => {
                    self.finish_texture_work(&key);
                }
            }
        }
        for (tier, error) in &report.failures {
            log::error!(
                "[bake] {}: el tier {tier}px no se horneó: {error}",
                report.model_id
            );
        }
        log::info!(
            "[bake] {}: {} tiers en segundo plano en {} ms (fallos={})",
            report.model_id,
            report.tiers.len(),
            report.elapsed_ms,
            report.failures.len()
        );
        // Un tier que falló no puede dejar el modelo bloqueado en `baking_tiers`:
        // se sigue sirviendo con el mejor asset disponible. Solo se cierra si el
        // modelo sigue esperando tiers (una importación nueva no se toca).
        if self
            .imported_model_registry
            .get(&report.model_id)
            .is_some_and(|entry| entry.state == AssetState::BakingTiers)
        {
            self.imported_model_registry
                .set_state(&report.model_id, AssetState::Ready);
        }
        // El tier activo pudo cambiar mientras se horneaba: se re-apunta al
        // archivo correcto (ya está en disco, no se hornea nada) y se avisa a la
        // biblioteca de que el modelo pasó a `ready`.
        self.retarget_model_tier_asset(&report.model_id);
        self.send_models_list();
    }

    /// Aplica el cambio de tier que esperó a que terminara el último trabajo de
    /// texturas (bake, subida GPU o repack).
    fn apply_pending_tier_change_if_idle(&mut self) {
        let in_flight = self.texture_work_in_flight();
        let Some(tier) = self.tier_bake_tracker.take_pending_tier_if_idle(in_flight) else {
            return;
        };
        log::info!("[texturas] trabajo de texturas terminado: se aplica el tier {tier:?} encolado");
        // Sin trabajo en vuelo: `set_graphics_texture_tier` aplica en el acto y
        // emite el evento y el readback del script cuando de verdad se aplica.
        self.set_graphics_texture_tier(tier);
    }

    /// Hay lotes de horneado comprimiendo tiers ahora mismo.
    pub fn tier_bake_in_flight(&self) -> bool {
        self.tier_bake_tracker.is_in_flight()
    }

    /// Tiers superiores que todavía no están en disco para este modelo.
    pub fn pending_upper_tiers(&self, model_id: &str) -> usize {
        let Some(entry) = self.imported_model_registry.get(model_id) else {
            return 0;
        };
        // Asset empaquetado o legado: la cadena completa ya sirve a todo tier.
        let Some(from) = entry.raiasset_path.file_name().and_then(|name| {
            super::registry::tier_side_from_file_name(model_id, &name.to_string_lossy())
        }) else {
            return 0;
        };
        let dir = entry
            .raiasset_path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(super::registry::imported_models_dir);
        super::registry::missing_upper_tiers(&dir, model_id, from).len()
    }

    /// Re-apunta el modelo al `.raiasset` del tier activo (o al mejor disponible).
    ///
    /// No hornea ni encola nada: los tiers se hornean al importar, así que cuando
    /// el usuario cambia de tier el archivo ya está. Solo los assets antiguos con
    /// cadena completa (`bake_tier == 0`) y los empaquetados se quedan como están.
    pub fn retarget_model_tier_asset(&mut self, model_id: &str) -> Option<std::path::PathBuf> {
        let entry = self.imported_model_registry.get(model_id)?.clone();
        let desired = self.graphics_texture_tier.max_dimension();
        let path = entry.raiasset_for_tier(desired);
        if entry.raiasset_path != path {
            self.imported_model_registry
                .set_raiasset_path(model_id, path.clone());
        }
        Some(path)
    }

    /// Re-apunta al tier nuevo todos los modelos importados usables. Se llama en
    /// el cambio de tier gráfico, antes de re-subir texturas.
    pub fn retarget_imported_models_for_tier(&mut self) {
        let ids: Vec<String> = self
            .imported_model_registry
            .iter()
            .filter(|entry| entry.state.is_usable())
            .map(|entry| entry.model_id.clone())
            .collect();
        for id in ids {
            let _ = self.retarget_model_tier_asset(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{TierBakeTracker, pending_upper_tiers_after_publish, state_with_pending_tiers};
    use crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier;
    use rai_engine_core::assets::AssetState;

    #[test]
    fn a_model_is_baking_tiers_until_the_last_upper_tier_is_written() {
        // Tier activo recién horneado con 2048 y 4096 pendientes.
        assert_eq!(state_with_pending_tiers(2), AssetState::BakingTiers);
        assert_eq!(state_with_pending_tiers(1), AssetState::BakingTiers);
        // Solo al hornear el último pasa a `ready` (y el editor desbloquea).
        assert_eq!(state_with_pending_tiers(0), AssetState::Ready);
    }

    #[test]
    fn baking_tiers_keeps_the_model_usable_while_ready_is_the_final_state() {
        assert!(AssetState::BakingTiers.is_usable());
        assert!(AssetState::Ready.is_usable());
        assert!(!AssetState::Importing.is_usable());
        assert!(!AssetState::Failed.is_usable());
    }

    #[test]
    fn written_files_do_not_close_a_batch_that_is_still_in_flight() {
        // Diagnóstico B: el hilo que escribe puede dejar todos los ficheros
        // antes de que el hilo principal procese el tier activo, así que el
        // disco diría `pending=0`. El lote en vuelo manda: sigue en baking.
        let pending = pending_upper_tiers_after_publish(0, true);
        assert_eq!(pending, 1);
        assert_eq!(state_with_pending_tiers(pending), AssetState::BakingTiers);
        // Sin lote en vuelo, el disco sí decide y el modelo queda listo.
        assert_eq!(
            state_with_pending_tiers(pending_upper_tiers_after_publish(0, false)),
            AssetState::Ready
        );
        // Un pendiente real no se pierde.
        assert_eq!(pending_upper_tiers_after_publish(2, true), 2);
    }

    #[test]
    fn started_puts_the_model_in_baking_tiers() {
        let mut tracker = TierBakeTracker::default();
        assert!(tracker.mark_started("model_a"));
        assert!(tracker.is_baking("model_a"));
        assert_eq!(
            state_with_pending_tiers(usize::from(tracker.is_in_flight())),
            AssetState::BakingTiers
        );
    }

    #[test]
    fn finished_puts_the_model_in_ready() {
        let mut tracker = TierBakeTracker::default();
        tracker.mark_started("model_a");
        assert!(tracker.mark_finished("model_a"));
        assert!(!tracker.is_baking("model_a"));
        assert_eq!(
            state_with_pending_tiers(usize::from(tracker.is_in_flight())),
            AssetState::Ready
        );
    }

    #[test]
    fn a_failed_batch_finishes_in_ready_too() {
        // Los fallos viajan dentro del `Finished`: el modelo no queda bloqueado.
        let mut tracker = TierBakeTracker::default();
        tracker.mark_started("model_a");
        tracker.mark_finished("model_a");
        assert_eq!(
            state_with_pending_tiers(usize::from(tracker.is_in_flight())),
            AssetState::Ready
        );
    }

    #[test]
    fn started_twice_does_not_duplicate_the_batch() {
        let mut tracker = TierBakeTracker::default();
        assert!(tracker.mark_started("model_a"));
        assert!(!tracker.mark_started("model_a"));
        assert!(tracker.is_baking("model_a"));
        assert!(tracker.is_in_flight());
        tracker.mark_finished("model_a");
        assert!(!tracker.is_in_flight());
    }

    #[test]
    fn a_tier_requested_during_a_batch_waits_for_the_last_one() {
        let mut tracker = TierBakeTracker::default();
        tracker.mark_started("model_a");
        let busy = tracker.is_in_flight();
        assert_eq!(
            tracker.request_tier(TextureGraphicsTier::Ultra, busy),
            None,
            "con un lote en vuelo no se aplica el tier"
        );
        assert_eq!(tracker.take_pending_tier_if_idle(true), None);

        tracker.mark_started("model_b");
        tracker.mark_finished("model_a");
        assert_eq!(
            tracker.take_pending_tier_if_idle(true),
            None,
            "todavía queda un lote en vuelo"
        );

        tracker.mark_finished("model_b");
        assert_eq!(
            tracker.take_pending_tier_if_idle(false),
            Some(TextureGraphicsTier::Ultra),
            "al vaciarse los lotes se aplica el tier pedido"
        );
    }

    #[test]
    fn the_last_tier_request_wins() {
        let mut tracker = TierBakeTracker::default();
        tracker.mark_started("model_a");
        assert_eq!(tracker.request_tier(TextureGraphicsTier::High, true), None);
        assert_eq!(tracker.request_tier(TextureGraphicsTier::Ultra, true), None);
        tracker.mark_finished("model_a");
        assert_eq!(
            tracker.take_pending_tier_if_idle(false),
            Some(TextureGraphicsTier::Ultra)
        );
    }

    #[test]
    fn a_tier_requested_without_batches_is_applied_at_once() {
        let mut tracker = TierBakeTracker::default();
        assert_eq!(
            tracker.request_tier(TextureGraphicsTier::Medium, false),
            Some(TextureGraphicsTier::Medium)
        );
        assert_eq!(tracker.take_pending_tier_if_idle(false), None);
    }
}
