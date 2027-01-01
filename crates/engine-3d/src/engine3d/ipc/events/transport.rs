use std::{
    io::{self, BufRead, Write},
    sync::{OnceLock, mpsc},
    thread,
};

use winit::event_loop::EventLoopProxy;

use super::super::EngineCommand;
use super::super::types::*;
use super::engine_event::EngineEvent;

/// Escribe `project_loaded_3d` en stdout (claves camelCase = `ProjectLoaded3dPayload` en TS).
pub fn send_project_loaded_3d_event(payload: &ProjectLoaded3dEvent) {
    if let Ok(json) = serde_json::to_string(payload) {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        let _ = writeln!(handle, "{json}");
        let _ = handle.flush();
    }
}

/// Fin de carga 3D desde `extract_dir` (el front sincroniza con snapshot).
pub fn send_project_load_3d_complete_event() {
    if let Ok(json) = serde_json::to_string(&serde_json::json!({
        "event": "project_load_3d_complete",
    })) {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        let _ = writeln!(handle, "{json}");
        let _ = handle.flush();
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

/// In-process event the editor's engine thread consumes in FIFO order.
/// `SaveSnapshot` avoids serializing the huge save snapshot on the main thread.
pub enum EngineEventSinkItem {
    Json(String),
    SaveSnapshot(Box<SaveSceneSnapshotPayload>),
}

/// Sink en proceso: cuando el editor hospeda el motor, los eventos van por canal en vez
/// de stdout/stderr y el editor los consume con el mismo JSON.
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

/// Parsea un comando IPC desde JSON.
pub fn parse_command(value: &serde_json::Value) -> Option<EngineCommand> {
    serde_json::from_value(value.clone()).ok()
}

fn emit(json: String, silent: bool) {
    if let Some(sink) = EVENT_SINK.get() {
        let _ = sink.send(EngineEventSinkItem::Json(json));
        return;
    }
    if silent {
        let stderr = io::stderr();
        let mut handle = stderr.lock();
        let _ = writeln!(handle, "[IPC_EVENT]{json}");
        let _ = handle.flush();
    } else {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        let _ = writeln!(handle, "{json}");
        let _ = handle.flush();
    }
}

/// Serializa un evento JSON. Con sink in-process (editor) va por canal;
/// si no, a stdout con flush (motor standalone).
pub fn send_event(event: &EngineEvent) {
    if let Ok(json) = serde_json::to_string(event) {
        emit(json, false);
    }
}

/// Escribe un evento JSON a stderr con prefijo `[IPC_EVENT]` para que el host
/// lo reconozca y lo reenvíe sin mostrarlo en la terminal.
/// Útil para eventos ruidosos como `entity_bones_list` / `entity_bone_physics_list`.
pub fn send_event_silent(event: &EngineEvent) {
    if let Ok(json) = serde_json::to_string(event) {
        emit(json, true);
    }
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
