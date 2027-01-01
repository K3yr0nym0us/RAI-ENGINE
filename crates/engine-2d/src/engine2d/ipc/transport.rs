use std::{
    io::{self, BufRead, Write},
    sync::{OnceLock, mpsc},
    thread,
};

use winit::event_loop::EventLoopProxy;

use super::events::EngineEvent;
use super::project_loaded::ProjectLoaded2dEvent;
use super::snapshots::SaveSceneSnapshotPayload;
use crate::engine2d::engine_command::EngineCommand;

/// Escribe `project_loaded_2d` en stdout (claves camelCase = `ProjectLoaded2dPayload` en TS).
pub fn send_project_loaded_2d_event(payload: &ProjectLoaded2dEvent) {
    if let Ok(json) = serde_json::to_string(payload) {
        emit_json(&json);
    }
}

/// Fin de carga 2D desde `extract_dir` (el front sincroniza con snapshot).
pub fn send_project_load_2d_complete_event() {
    if let Ok(json) = serde_json::to_string(&serde_json::json!({
        "event": "project_load_2d_complete",
    })) {
        emit_json(&json);
    }
}

/// Progreso humano de `load_proyect` (stdout + panel del editor).
pub fn send_load_progress(message: &str, step_ms: Option<u64>, total_ms: Option<u64>) {
    send_event(&EngineEvent::LoadProgress {
        message: message.to_string(),
        step_ms,
        total_ms,
    });
}

/// Serializa un evento JSON. Con sink in-process (editor) va por canal;
/// si no, a stdout con flush (motor standalone).
pub fn send_event(event: &EngineEvent) {
    if let Ok(json) = serde_json::to_string(event) {
        emit_json(&json);
    }
}

/// In-process event the editor's engine thread consumes in FIFO order.
/// `SaveSnapshot` avoids serializing the huge save snapshot on the main thread.
pub enum EngineEventSinkItem {
    Json(String),
    SaveSnapshot(Box<SaveSceneSnapshotPayload>),
}

static EVENT_SINK: OnceLock<mpsc::Sender<EngineEventSinkItem>> = OnceLock::new();

/// Instala el sink de eventos del editor. Solo tiene efecto la primera vez.
pub fn install_event_sink(tx: mpsc::Sender<EngineEventSinkItem>) {
    let _ = EVENT_SINK.set(tx);
}

/// Envía el snapshot de guardado sin serializarlo en el hilo principal.
/// `Err` devuelve el payload para el camino standalone.
pub fn try_send_save_snapshot(
    payload: Box<SaveSceneSnapshotPayload>,
) -> Result<(), Box<SaveSceneSnapshotPayload>> {
    let Some(sink) = EVENT_SINK.get() else {
        return Err(payload);
    };
    match sink.send(EngineEventSinkItem::SaveSnapshot(payload)) {
        Ok(()) => Ok(()),
        Err(mpsc::SendError(EngineEventSinkItem::SaveSnapshot(payload))) => Err(payload),
        Err(mpsc::SendError(EngineEventSinkItem::Json(_))) => Ok(()),
    }
}

/// Parsea un comando IPC desde el JSON que construye el editor.
pub fn parse_command(value: &serde_json::Value) -> Option<EngineCommand> {
    serde_json::from_value(value.clone()).ok()
}

/// Entrega una línea JSON al editor si hay sink; si no, la escribe en stdout.
fn emit_json(json: &str) {
    if let Some(sink) = EVENT_SINK.get() {
        let _ = sink.send(EngineEventSinkItem::Json(json.to_string()));
        return;
    }
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    let _ = writeln!(handle, "{json}");
    let _ = handle.flush();
}

/// Lanza un hilo dedicado que lee stdin línea a línea y envía
/// los comandos parseados al event loop del motor vía EventLoopProxy.
/// El proxy despierta el event loop inmediatamente (sin esperar el siguiente frame),
/// lo que elimina la latencia de hasta 16 ms del canal mpsc + WaitUntil.
pub fn start_ipc_thread(proxy: EventLoopProxy<EngineCommand>) {
    thread::Builder::new()
        .name("ipc-stdin".into())
        .spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines() {
                match line {
                    Ok(line) if !line.trim().is_empty() => {
                        match serde_json::from_str::<EngineCommand>(&line) {
                            Ok(cmd) => {
                                if proxy.send_event(cmd).is_err() {
                                    break; // El event loop cerró el proxy
                                }
                            }
                            Err(e) => eprintln!("[ipc] parse error: {e}"),
                        }
                    }
                    Err(_) => break, // stdin cerrado
                    _ => {}
                }
            }
        })
        .expect("No se pudo crear el hilo IPC");
}
