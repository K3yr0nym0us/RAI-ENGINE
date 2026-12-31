#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorStatus {
    Starting,
    Ready,
    Error,
}

/// Acción elegida en la modal nativa de salida; el host la aplica en el frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExitAction {
    Save,
    Discard,
    Cancel,
}

/// Last successful project save: monotonic completion time and manifest
/// fingerprint of what was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecentSave {
    pub(crate) completed_at: std::time::Instant,
    pub(crate) fingerprint: u64,
}

/// Máximo de líneas visibles en la consola (la vista filtrada).
pub const MAX_LOG_ENTRIES: usize = 1000;

/// Máximo de líneas retenidas en el historial completo en segundo plano.
pub const MAX_LOG_HISTORY: usize = 10_000;
