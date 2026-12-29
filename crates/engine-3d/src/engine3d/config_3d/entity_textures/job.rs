use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use crate::engine3d::config_3d::model_asset::MaterialTextureCpu;
use crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier;
use crate::engine3d::ecs::EntityId;
use crate::engine3d::texture::MaterialTextureKind;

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
    pub(super) fn new() -> Self {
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
    pub(super) pending: VecDeque<(EntityId, u32)>,
    armed: bool,
    pub(super) applied: usize,
    /// Entidades cuyo modelo no iba en el repack: son las que pueden releer su
    /// `.raiasset` en el hilo del motor (la instrumentación las cuenta).
    pub(super) uncovered: usize,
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

    pub(super) fn take(&mut self) -> Option<(EntityId, u32)> {
        self.pending.pop_front()
    }

    pub(super) fn is_done(&self) -> bool {
        self.armed && self.pending.is_empty()
    }

    pub(super) fn record_applied(&mut self, uncovered: bool) {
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

impl TextureTierRepackJob {
    /// Repite la fase de terreno si aún no terminó: su hilo se prepara de
    /// nuevo con las fotos vigentes.
    pub(crate) fn restart_terrain_phase(&mut self) {
        if !self.terrain_queue.is_done() {
            self.terrain_rx = None;
            self.terrain_queue = TerrainTierQueue::default();
        }
    }
}

impl TerrainTierQueue {
    /// Programa la recepción de `total` capas. Idempotente.
    pub(super) fn arm(&mut self, total: usize) {
        if self.armed {
            return;
        }
        self.armed = true;
        self.total = total;
        self.closed = total == 0;
    }

    /// Sin terreno que re-subir (sin base empaquetada o sin fotos): la fase
    /// queda terminada sin lanzar ningún hilo.
    pub(super) fn skip(&mut self) {
        if self.armed {
            return;
        }
        self.armed = true;
        self.closed = true;
    }

    /// Una capa más entregada por el hilo, subida o fallida.
    pub(super) fn record_received(&mut self) {
        self.received += 1;
    }

    /// El hilo de preparación terminó sin entregar el resto de capas.
    pub(super) fn finish_disconnected(&mut self) {
        self.closed = true;
    }

    pub(super) fn is_armed(&self) -> bool {
        self.armed
    }

    pub(super) fn is_done(&self) -> bool {
        self.armed && (self.closed || self.received >= self.total)
    }
}

/// Un paso del re-enlace final: un binding skinned o las piezas del jugador
/// de un modelo. Se aplica de uno en uno con presupuesto, nunca todos en un
/// solo frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RelinkStep {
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
    pub(super) fn arm(&mut self, steps: impl IntoIterator<Item = RelinkStep>) {
        if self.armed {
            return;
        }
        self.armed = true;
        self.pending.extend(steps);
    }

    pub(super) fn take(&mut self) -> Option<RelinkStep> {
        self.pending.pop_front()
    }

    pub(super) fn is_armed(&self) -> bool {
        self.armed
    }

    pub(super) fn is_done(&self) -> bool {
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
pub(super) fn repack_job_completed(
    rx_closed: bool,
    pending: usize,
    has_current_model: bool,
) -> bool {
    rx_closed && pending == 0 && !has_current_model
}

/// El job solo puede cerrar (emitir `Finished` y drenar el bloqueo del
/// selector) cuando **todas** sus fases diferidas se agotaron: repack,
/// refresh, terreno y re-enlace. Mientras quede una capa de terreno por
/// subir o un binding por re-enlazar el selector sigue bloqueado.
pub(super) fn tier_job_can_finish(
    repack_done: bool,
    refresh_done: bool,
    terrain_done: bool,
    relink_done: bool,
) -> bool {
    repack_done && refresh_done && terrain_done && relink_done
}
