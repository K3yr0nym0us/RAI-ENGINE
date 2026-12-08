//! Estado del horneado de tiers de un modelo importado.
//!
//! Al importar se hornea primero el tier activo: su cadena se codifica desde el
//! lado del tier hacia abajo y los niveles por encima no se comprimen ni se
//! guardan. Después, en el mismo hilo y sin bloquear la UI, se hornean los tiers
//! superiores que falten, todos en un único recorrido paralelo sobre
//! `(tier, textura)`. Mientras dure, el modelo queda en `baking_tiers`; el editor
//! lee ese estado del motor y mantiene bloqueado el selector de resolución hasta
//! que todos los tiers están en disco.

use std::sync::mpsc;

use rai_engine_core::assets::AssetState;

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

pub type TierBakeTx = mpsc::Sender<TierBakeReport>;
pub type TierBakeRx = mpsc::Receiver<TierBakeReport>;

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

impl State {
    /// Recoge los lotes de tiers ya terminados. No bloquea: lo llama el poll de
    /// precargas de cada frame.
    pub fn poll_tier_bakes(&mut self) {
        let mut reports = Vec::new();
        while let Ok(report) = self.tier_bake_rx.try_recv() {
            reports.push(report);
        }
        for report in reports {
            self.on_tier_bake_report(report);
        }
    }

    fn on_tier_bake_report(&mut self, report: TierBakeReport) {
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
    use super::state_with_pending_tiers;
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
}
