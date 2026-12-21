use std::sync::OnceLock;

/// Hilos del pool de horneado para `cores` núcleos lógicos: siempre deja dos
/// libres (uno cuando la máquina tiene uno o dos) para el hilo de la UI y el
/// compositor.
pub(crate) fn bake_threads(cores: usize) -> usize {
    cores.saturating_sub(2).max(1)
}

static BAKE_POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();

/// Pool dedicado y reutilizado para todo el trabajo pesado de importación y
/// horneado. Se crea una sola vez por proceso; cualquier `par_iter` anidado usa
/// este pool en vez del global, que ocuparía todos los núcleos lógicos.
pub(crate) fn bake_pool() -> &'static rayon::ThreadPool {
    BAKE_POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1);
        let threads = bake_threads(cores);
        log::info!("[bake] pool de horneado: {threads} hilos (núcleos detectados: {cores})");
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|index| format!("rai-bake-{index}"))
            .build()
            .expect("no se pudo crear el pool de horneado")
    })
}

/// Instala el pool acotado alrededor de un bloque de trabajo pesado.
pub(crate) fn install_bake_pool<F, R>(work: F) -> R
where
    F: FnOnce() -> R + Send,
    R: Send,
{
    bake_pool().install(work)
}
