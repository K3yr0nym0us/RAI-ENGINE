//! Captura de logs por hilo para tests del pipeline de assets.
//!
//! Solo registra las líneas emitidas desde el hilo que llamó a [`start_capture`]:
//! los tests que corren en paralelo no contaminan lo capturado.

use std::cell::{Cell, RefCell};

thread_local! {
    static LOG_LINES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static CAPTURING: Cell<bool> = const { Cell::new(false) };
}

struct ThreadLocalLogger;

static LOGGER: ThreadLocalLogger = ThreadLocalLogger;

impl log::Log for ThreadLocalLogger {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        if CAPTURING.with(Cell::get) {
            LOG_LINES.with(|lines| lines.borrow_mut().push(record.args().to_string()));
        }
    }

    fn flush(&self) {}
}

/// Empieza a capturar las líneas de log de este hilo.
pub fn start_capture() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let _ = log::set_logger(&LOGGER);
        // Los tests comprueban el detalle del pipeline (`[raiasset]`,
        // `skinned=2`), que vive en `debug` desde que `info` se reserva para
        // arranque/resumen.
        log::set_max_level(log::LevelFilter::Debug);
    });
    LOG_LINES.with(|lines| lines.borrow_mut().clear());
    CAPTURING.with(|flag| flag.set(true));
}

/// Líneas capturadas desde [`start_capture`]; deja de capturar.
pub fn captured_lines() -> Vec<String> {
    CAPTURING.with(|flag| flag.set(false));
    LOG_LINES.with(|lines| lines.borrow().clone())
}
