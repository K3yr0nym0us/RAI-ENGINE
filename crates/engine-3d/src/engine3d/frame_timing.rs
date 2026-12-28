//! Coste de CPU por frame, resumido en el log cada [`REPORT_EVERY`].
//!
//! Los tiempos se acumulan desde cualquier punto del frame (motor o editor que
//! lo hospeda) y [`end_frame`] cierra el frame. `espera GPU` es el tiempo parado
//! en el fence/acquire del swapchain (incluye V-Sync): si domina, el límite está
//! en la GPU; si no, en la CPU.

use std::sync::Mutex;
use std::time::{Duration, Instant};

const REPORT_EVERY: Duration = Duration::from_secs(5);

/// Tramo medido del frame.
#[derive(Debug, Clone, Copy)]
pub enum Stage {
    /// Lógica del motor completa (incluye `Worldgen` y `Physics`).
    Update,
    Worldgen,
    Physics,
    /// Preparar y grabar la escena (incluye `Commands`).
    Scene,
    /// Grabar los command buffers de Vulkan.
    Commands,
    GpuWait,
    /// UI del editor (egui).
    Ui,
    /// Envío y present del frame del editor.
    Present,
    /// Teselado, texturas y grabado de la UI del editor.
    Egui,
    /// Ventanas auxiliares del editor (modales, perfilador).
    AuxWindows,
    /// El bucle de eventos dormido hasta el siguiente frame (límite de FPS).
    Idle,
}

const STAGES: usize = 11;
const NAMES: [&str; STAGES] = [
    "lógica",
    "worldgen",
    "física",
    "escena",
    "comandos",
    "espera GPU",
    "UI",
    "presentar",
    "egui",
    "ventanas",
    "reposo",
];

/// Tramos que no se solapan entre sí; el resto del frame queda sin medir.
const TOP_LEVEL: [Stage; 8] = [
    Stage::Update,
    Stage::Scene,
    Stage::GpuWait,
    Stage::Ui,
    Stage::Present,
    Stage::Egui,
    Stage::AuxWindows,
    Stage::Idle,
];

/// Geometría enviada en el último frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameLoad {
    pub draw_calls: u32,
    pub triangles: u64,
    pub shadow_triangles: u64,
}

struct Window {
    since: Option<Instant>,
    frames: u32,
    totals: [Duration; STAGES],
}

static WINDOW: Mutex<Window> = Mutex::new(Window {
    since: None,
    frames: 0,
    totals: [Duration::ZERO; STAGES],
});

/// Suma al tramo el tiempo transcurrido desde `started`.
pub fn add_since(stage: Stage, started: Instant) {
    if let Ok(mut window) = WINDOW.lock() {
        window.totals[stage as usize] += started.elapsed();
    }
}

/// Mide un tramo hasta que se suelta.
pub struct Span(Stage, Instant);

impl Span {
    #[must_use]
    pub fn new(stage: Stage) -> Self {
        Self(stage, Instant::now())
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        add_since(self.0, self.1);
    }
}

/// Cierra un frame y, pasado el intervalo, escribe las medias en el log.
pub fn end_frame(load: FrameLoad) {
    let report = {
        let Ok(mut window) = WINDOW.lock() else {
            return;
        };
        let since = *window.since.get_or_insert_with(Instant::now);
        window.frames += 1;
        let elapsed = since.elapsed();
        if elapsed < REPORT_EVERY {
            return;
        }
        let report = format_report(elapsed, window.frames, &window.totals, load);
        window.since = Some(Instant::now());
        window.frames = 0;
        window.totals = [Duration::ZERO; STAGES];
        report
    };
    log::info!("{report}");
}

fn format_report(
    elapsed: Duration,
    frames: u32,
    totals: &[Duration; STAGES],
    load: FrameLoad,
) -> String {
    let frames_f = f64::from(frames.max(1));
    let stages = NAMES
        .iter()
        .zip(totals)
        .map(|(name, total)| format!("{name} {:.1}", total.as_secs_f64() * 1000.0 / frames_f))
        .collect::<Vec<_>>()
        .join(" · ");
    let measured: Duration = TOP_LEVEL.iter().map(|&stage| totals[stage as usize]).sum();
    let rest = elapsed.saturating_sub(measured).as_secs_f64() * 1000.0 / frames_f;
    format!(
        "[rendimiento] {:.1} FPS ({:.1} ms/frame) | ms: {stages} · resto {rest:.1} | {} draws, {} triángulos, {} en sombras",
        frames_f / elapsed.as_secs_f64(),
        elapsed.as_secs_f64() * 1000.0 / frames_f,
        load.draw_calls,
        load.triangles,
        load.shadow_triangles,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_averages_each_stage_over_the_frames() {
        let mut totals = [Duration::ZERO; STAGES];
        totals[Stage::GpuWait as usize] = Duration::from_millis(400);
        let load = FrameLoad {
            draw_calls: 12,
            triangles: 3_000,
            shadow_triangles: 9_000,
        };
        let text = format_report(Duration::from_secs(2), 40, &totals, load);
        assert!(text.contains("20.0 FPS (50.0 ms/frame)"), "{text}");
        assert!(text.contains("espera GPU 10.0"), "{text}");
        assert!(text.contains("resto 40.0"), "{text}");
        assert!(text.contains("12 draws, 3000 triángulos"), "{text}");
    }
}
