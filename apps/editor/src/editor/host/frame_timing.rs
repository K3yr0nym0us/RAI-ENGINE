//! Diagnóstico barato de frames lentos del editor.
//!
//! Mide el intervalo entre frames y el tiempo activo de cada tramo. Solo
//! escribe en el log (en español, con límite de frecuencia) cuando un frame
//! supera el umbral; en régimen normal el coste es un puñado de `Instant`.

use std::cell::RefCell;
use std::time::{Duration, Instant};

/// Trabajo activo mínimo para considerar un frame lento aunque el objetivo de
/// FPS sea alto.
const SLOW_WORK_MIN: Duration = Duration::from_millis(12);
/// Separación mínima entre dos avisos para no inundar la consola.
const REPORT_GAP: Duration = Duration::from_secs(2);
const DEFAULT_TARGET: Duration = Duration::from_micros(16_667);

const STAGES: usize = 6;

/// Tramo medido del frame del editor.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Stage {
    Logic = 0,
    Ui = 1,
    Scene = 2,
    Egui = 3,
    GpuWait = 4,
    Present = 5,
}

const STAGE_NAMES: [&str; STAGES] = ["lógica", "UI", "escena", "egui", "espera GPU", "presentar"];

struct State {
    frame_started: Option<Instant>,
    last_frame_started: Option<Instant>,
    frame_interval: Option<Duration>,
    target: Duration,
    stages: [Duration; STAGES],
    last_report: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        frame_started: None,
        last_frame_started: None,
        frame_interval: None,
        target: DEFAULT_TARGET,
        stages: [Duration::ZERO; STAGES],
        last_report: None,
    });
}

/// Marca el comienzo de un frame presentado y reinicia los tramos.
pub(crate) fn begin_frame() {
    let now = Instant::now();
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.frame_interval = state
            .last_frame_started
            .map(|started| now.saturating_duration_since(started));
        state.last_frame_started = Some(now);
        state.frame_started = Some(now);
        state.stages = [Duration::ZERO; STAGES];
    });
}

/// Fija el intervalo objetivo para distinguir el límite de FPS de un tirón.
pub(crate) fn set_target_interval(interval: Duration) {
    if !interval.is_zero() {
        STATE.with(|state| state.borrow_mut().target = interval);
    }
}

/// Mide un tramo hasta que se suelta.
pub(crate) struct Span {
    stage: Stage,
    started: Instant,
}

impl Drop for Span {
    fn drop(&mut self) {
        let elapsed = self.started.elapsed();
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.stages[self.stage as usize] += elapsed;
        });
    }
}

pub(crate) fn span(stage: Stage) -> Span {
    Span {
        stage,
        started: Instant::now(),
    }
}

/// Cierra el frame y, si fue lento y toca avisar, escribe el desglose.
pub(crate) fn end_frame() {
    let now = Instant::now();
    let report = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let started = state.frame_started.take()?;
        let work = now.saturating_duration_since(started);
        let interval = state.frame_interval.take().unwrap_or(work);
        let target = state.target;
        if !is_slow_frame(interval, work, target) || !report_due(state.last_report, now) {
            return None;
        }
        state.last_report = Some(now);
        Some(format_slow_frame(interval, work, &state.stages))
    });
    if let Some(report) = report {
        log::warn!("{report}");
    }
}

fn is_slow_frame(interval: Duration, work: Duration, target: Duration) -> bool {
    let work_limit = SLOW_WORK_MIN.max(target * 3 / 2);
    let interval_limit = target + (target / 2).max(Duration::from_millis(8));
    work > work_limit || interval > interval_limit
}

fn report_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= REPORT_GAP)
}

fn format_slow_frame(interval: Duration, work: Duration, stages: &[Duration; STAGES]) -> String {
    let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
    let measured: Duration = stages.iter().copied().sum();
    let other = work.saturating_sub(measured);
    let idle = interval.saturating_sub(work);
    let parts = STAGE_NAMES
        .iter()
        .zip(stages)
        .map(|(name, total)| format!("{name} {:.1}", ms(*total)))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "[rendimiento] frame lento: {:.1} ms de intervalo ({:.1} ms activos, {:.1} ms de espera) | ms: {parts}, resto {:.1}",
        ms(interval),
        ms(work),
        ms(idle),
        ms(other),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_fps_pause_is_not_a_slow_frame() {
        let target = Duration::from_micros(16_667);
        assert!(!is_slow_frame(target, Duration::from_millis(8), target));
        let thirty = Duration::from_millis(33);
        assert!(!is_slow_frame(thirty, Duration::from_millis(20), thirty));
    }

    #[test]
    fn long_active_work_or_late_interval_is_slow() {
        let target = Duration::from_micros(16_667);
        assert!(is_slow_frame(target, Duration::from_millis(30), target));
        assert!(is_slow_frame(
            Duration::from_millis(45),
            Duration::from_millis(10),
            target
        ));
    }

    #[test]
    fn report_is_rate_limited() {
        let now = Instant::now();
        assert!(report_due(None, now));
        assert!(!report_due(Some(now), now + Duration::from_millis(500)));
        assert!(report_due(Some(now), now + REPORT_GAP));
    }

    #[test]
    fn report_lists_each_stage_in_spanish() {
        let mut stages = [Duration::ZERO; STAGES];
        stages[Stage::Logic as usize] = Duration::from_millis(5);
        stages[Stage::Scene as usize] = Duration::from_millis(10);
        let text = format_slow_frame(
            Duration::from_millis(40),
            Duration::from_millis(30),
            &stages,
        );
        assert!(text.contains("frame lento"));
        assert!(text.contains("lógica 5.0"));
        assert!(text.contains("escena 10.0"));
        assert!(text.contains("resto 15.0"));
    }
}
