//! Eventos que llegan al event loop del editor desde otros hilos.

use rai_engine_core::logging::LogLayer;
use serde_json::Value;

/// Eventos internos del editor (motor y guardado).
pub enum UserEvent {
    /// Línea JSON emitida por el motor.
    EngineEvent(Value),
    /// Snapshot de guardado tipado, ya convertido fuera del hilo principal.
    SaveSnapshot {
        scene: Box<Value>,
        mirror: Box<crate::editor::app::SaveSnapshotMirror>,
    },
    /// Mensaje JSON recibido por stdin.
    StdinMessage(Value),
    /// El hilo de escritura del proyecto terminó.
    SaveFinished(Result<crate::editor::save::SaveSuccess, String>),
    /// Un guardado excedió el tiempo máximo esperando el estado/snapshot.
    SaveTimeout(u64),
    /// Pide sincronizar los ajustes de mundo desde el motor.
    WorldSync,
    /// El motor 3D terminó de construirse en el hilo de carga.
    EngineReady(Box<rai_engine_3d::engine::State>),
    /// El motor 2D terminó de construirse en el hilo de carga.
    Engine2dReady(Box<rai_engine_2d::engine::State>),
    /// El motor no pudo arrancar.
    EngineFailed(String),
    /// Línea de `log` del motor (o del editor) para la consola inferior.
    Log(LogEvent),
    /// Progreso de una instalación de plugin.
    PluginProgress(Value),
    /// Resultado de una operación de plugins.
    PluginFinished(Value),
    /// Llamada MCP desde el servidor local al hilo de UI.
    Mcp(crate::editor::mcp::UiCall),
}

/// Versión editor de `rai_engine_core::logging::LogLine`, con su capa y nivel
/// para poder filtrarla después desde el historial.
pub struct LogEvent {
    pub text: String,
    pub layer: LogLayer,
    pub level: log::Level,
}
