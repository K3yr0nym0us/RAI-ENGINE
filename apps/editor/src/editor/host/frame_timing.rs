//! Diagnóstico barato de frames lentos del editor.
//!
//! Cada intervalo se atribuye al frame completo al que pertenece: su trabajo,
//! sus tramos y el hueco posterior hasta el siguiente `begin_frame`. El hueco se
//! reparte entre eventos del hilo principal (ventana, dispositivo, MCP, motor y
//! otros), reposo real del event loop y latencia del despertar programado. En
//! régimen normal el coste es un puñado de `Instant`.

use std::cell::RefCell;
use std::time::{Duration, Instant};

/// Separación mínima entre dos avisos para no inundar la consola.
const REPORT_GAP: Duration = Duration::from_secs(2);
const DEFAULT_TARGET: Duration = Duration::from_micros(16_667);

/// Umbrales de tirón visible en régimen normal.
const NORMAL_WORK_MIN: Duration = Duration::from_millis(33);
const NORMAL_INTERVAL_MIN: Duration = Duration::from_millis(50);
/// En vuelo de cámara el umbral baja: se nota antes en el movimiento.
const FLY_WORK_MIN: Duration = Duration::from_millis(20);
const FLY_INTERVAL_MIN: Duration = Duration::from_millis(30);
/// Se ignoran los sub-tramos por debajo de esto al formatear.
const FORMAT_EPSILON: Duration = Duration::from_micros(50);

const STAGE_COUNT: usize = 20;

/// Tramo medido del frame del editor. Los seis primeros son los grupos de
/// primer nivel; el resto son desgloses (no se suman otra vez al total).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Stage {
    Logic = 0,
    Ui = 1,
    Scene = 2,
    Egui = 3,
    GpuWait = 4,
    Present = 5,
    LogicCommands = 6,
    LogicEngineCommands = 7,
    LogicSaveSnapshot = 8,
    LogicEngineUpdate = 9,
    LogicMetrics = 10,
    UiPreamble = 11,
    UiSidebarLeft = 12,
    UiSidebarRight = 13,
    UiTopBar = 14,
    UiConsole = 15,
    UiViewport = 16,
    UiAssistant = 17,
    UiOverlays = 18,
    UiSavePrep = 19,
}

const TOP_STAGES: [(Stage, &str); 6] = [
    (Stage::Logic, "lógica"),
    (Stage::Ui, "UI"),
    (Stage::Scene, "escena"),
    (Stage::Egui, "egui"),
    (Stage::GpuWait, "espera GPU"),
    (Stage::Present, "presentar"),
];

const LOGIC_PARTS: [(Stage, &str); 5] = [
    (Stage::LogicCommands, "comandos"),
    (Stage::LogicEngineCommands, "órdenes motor"),
    (Stage::LogicSaveSnapshot, "guardado"),
    (Stage::LogicEngineUpdate, "actualizar motor"),
    (Stage::LogicMetrics, "métricas"),
];

const UI_PARTS: [(Stage, &str); 9] = [
    (Stage::UiPreamble, "sondeos"),
    (Stage::UiSidebarLeft, "sidebar izq"),
    (Stage::UiSidebarRight, "sidebar der"),
    (Stage::UiTopBar, "barra sup"),
    (Stage::UiConsole, "consola"),
    (Stage::UiViewport, "viewport"),
    (Stage::UiAssistant, "asistente"),
    (Stage::UiOverlays, "avisos"),
    (Stage::UiSavePrep, "guardado"),
];

/// Clase de evento del hilo principal fuera del frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EventClass {
    Window,
    Device,
    Mcp,
    Engine,
    OtherUser,
}

/// Sub-trabajo dentro de un evento (se muestra anidado, no suma dos veces).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GapDetail {
    EngineInput,
    SaveApply,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct GapBreakdown {
    window: Duration,
    device: Duration,
    mcp: Duration,
    engine: Duration,
    other_user: Duration,
    engine_input: Duration,
    save_apply: Duration,
    sleep: Duration,
    wake_late: Duration,
}

impl GapBreakdown {
    fn events(&self) -> Duration {
        self.window + self.device + self.mcp + self.engine + self.other_user
    }

    fn add_event(&mut self, class: EventClass, elapsed: Duration) {
        match class {
            EventClass::Window => self.window += elapsed,
            EventClass::Device => self.device += elapsed,
            EventClass::Mcp => self.mcp += elapsed,
            EventClass::Engine => self.engine += elapsed,
            EventClass::OtherUser => self.other_user += elapsed,
        }
    }

    fn add_detail(&mut self, detail: GapDetail, elapsed: Duration) {
        match detail {
            GapDetail::EngineInput => self.engine_input += elapsed,
            GapDetail::SaveApply => self.save_apply += elapsed,
        }
    }
}

struct ActiveFrame {
    started: Instant,
    stages: [Duration; STAGE_COUNT],
}

struct CompletedFrame {
    started: Instant,
    end: Instant,
    work: Duration,
    stages: [Duration; STAGE_COUNT],
    flying: bool,
    quiet: bool,
}

struct State {
    frame: Option<ActiveFrame>,
    completed: Option<CompletedFrame>,
    target: Duration,
    gap: GapBreakdown,
    wait_started: Option<Instant>,
    wait_deadline: Option<Instant>,
    last_report: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        frame: None,
        completed: None,
        target: DEFAULT_TARGET,
        gap: GapBreakdown::default(),
        wait_started: None,
        wait_deadline: None,
        last_report: None,
    });
}

/// Marca el comienzo de un frame presentado y reinicia sus tramos. Antes
/// cierra el frame anterior (si lo hay) con el hueco que acaba de terminar.
pub(crate) fn begin_frame() {
    let now = Instant::now();
    let report = STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        accumulate_wait(&mut state, now);
        let gap = std::mem::take(&mut state.gap);
        let report = match state.completed.take() {
            Some(done) => {
                let stats = finalize(&done, now, gap, state.target);
                if should_report(&stats) && report_due(state.last_report, now) {
                    state.last_report = Some(now);
                    Some(format_report(&stats))
                } else {
                    None
                }
            }
            None => None,
        };
        state.frame = Some(ActiveFrame {
            started: now,
            stages: [Duration::ZERO; STAGE_COUNT],
        });
        report
    });
    if let Some(report) = report {
        log::warn!("{report}");
    }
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
            if let Some(frame) = state.frame.as_mut() {
                frame.stages[self.stage as usize] += elapsed;
            }
        });
    }
}

pub(crate) fn span(stage: Stage) -> Span {
    Span {
        stage,
        started: Instant::now(),
    }
}

/// Mide un evento del event loop para el hueco entre frames.
pub(crate) struct EventSpan {
    class: EventClass,
    started: Instant,
}

impl Drop for EventSpan {
    fn drop(&mut self) {
        let elapsed = self.started.elapsed();
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            if gap_open(&state) {
                state.gap.add_event(self.class, elapsed);
            }
        });
    }
}

pub(crate) fn event_span(class: EventClass) -> EventSpan {
    EventSpan {
        class,
        started: Instant::now(),
    }
}

/// Mide trabajo concreto dentro de un evento del hueco (entrada del motor,
/// aplicación de snapshot de guardado). Se muestra anidado en el informe.
pub(crate) struct DetailSpan {
    detail: GapDetail,
    started: Instant,
}

impl Drop for DetailSpan {
    fn drop(&mut self) {
        let elapsed = self.started.elapsed();
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            if gap_open(&state) {
                state.gap.add_detail(self.detail, elapsed);
            }
        });
    }
}

pub(crate) fn gap_detail_span(detail: GapDetail) -> DetailSpan {
    DetailSpan {
        detail,
        started: Instant::now(),
    }
}

/// Cierra el frame actual y guarda su trabajo para atribuirle el intervalo
/// cuando llegue el siguiente `begin_frame`.
pub(crate) fn end_frame(camera_flying: bool, quiet: bool) {
    let now = Instant::now();
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(frame) = state.frame.take() else {
            return;
        };
        let work = now.saturating_duration_since(frame.started);
        state.completed = Some(CompletedFrame {
            started: frame.started,
            end: now,
            work,
            stages: frame.stages,
            flying: camera_flying,
            quiet,
        });
        state.gap = GapBreakdown::default();
        state.wait_started = None;
        state.wait_deadline = None;
    });
}

/// Marca el inicio de una llamada del event loop (fin del reposo anterior).
pub(crate) fn note_loop_activity() {
    let now = Instant::now();
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        accumulate_wait(&mut state, now);
    });
}

/// Registra que el loop va a dormir hasta `deadline` (o despertar antes por un
/// evento); la llamada siguiente a `note_loop_activity` reparte ese tiempo.
pub(crate) fn note_wait_scheduled(deadline: Instant) {
    let now = Instant::now();
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        accumulate_wait(&mut state, now);
        if gap_open(&state) {
            state.wait_started = Some(now);
            state.wait_deadline = Some(deadline);
        }
    });
}

/// Descarta el frame anterior y el hueco en curso: pausa, ventana oculta o
/// minimizada, o cualquier etapa en la que el loop no programa otro frame.
pub(crate) fn note_idle() {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.frame = None;
        state.completed = None;
        state.gap = GapBreakdown::default();
        state.wait_started = None;
        state.wait_deadline = None;
    });
}

fn gap_open(state: &State) -> bool {
    state.frame.is_none() && state.completed.is_some()
}

fn accumulate_wait(state: &mut State, now: Instant) {
    let Some(since) = state.wait_started.take() else {
        state.wait_deadline = None;
        return;
    };
    let deadline = state.wait_deadline.take();
    let Some(deadline) = deadline else {
        return;
    };
    if !gap_open(state) {
        return;
    }
    let (sleep, late) = split_wait(since, deadline, now);
    state.gap.sleep += sleep;
    state.gap.wake_late += late;
}

/// Reparte una espera entre reposo real y latencia sobre el despertar previsto.
fn split_wait(since: Instant, deadline: Instant, woke: Instant) -> (Duration, Duration) {
    let elapsed = woke.saturating_duration_since(since);
    let late = woke.saturating_duration_since(deadline).min(elapsed);
    (elapsed.saturating_sub(late), late)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Thresholds {
    work: Duration,
    interval: Duration,
}

fn thresholds(target: Duration, camera_flying: bool) -> Thresholds {
    if camera_flying {
        Thresholds {
            work: (target + target / 2).max(FLY_WORK_MIN),
            interval: (target + (target / 2).max(Duration::from_millis(8))).max(FLY_INTERVAL_MIN),
        }
    } else {
        Thresholds {
            work: (target * 2).max(NORMAL_WORK_MIN),
            interval: (target * 2).max(NORMAL_INTERVAL_MIN),
        }
    }
}

#[derive(Clone, Debug)]
struct FrameStats {
    interval: Duration,
    work: Duration,
    gap: Duration,
    stages: [Duration; STAGE_COUNT],
    gap_breakdown: GapBreakdown,
    target: Duration,
    flying: bool,
    quiet: bool,
}

fn finalize(
    completed: &CompletedFrame,
    next_start: Instant,
    gap_breakdown: GapBreakdown,
    target: Duration,
) -> FrameStats {
    FrameStats {
        interval: next_start.saturating_duration_since(completed.started),
        work: completed.work,
        gap: next_start.saturating_duration_since(completed.end),
        stages: completed.stages,
        gap_breakdown,
        target,
        flying: completed.flying,
        quiet: completed.quiet,
    }
}

fn should_report(stats: &FrameStats) -> bool {
    if stats.quiet {
        return false;
    }
    let limits = thresholds(stats.target, stats.flying);
    stats.work > limits.work || stats.interval > limits.interval
}

fn report_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= REPORT_GAP)
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn format_event_list(breakdown: &GapBreakdown) -> String {
    let mut parts = Vec::new();
    let mut push = |label: &str, value: Duration, detail: &[(&str, Duration)]| {
        if value < FORMAT_EPSILON {
            return;
        }
        let nested: Vec<String> = detail
            .iter()
            .filter(|&&(_, duration)| duration >= FORMAT_EPSILON)
            .map(|&(name, duration)| format!("{name} {:.1}", ms(duration)))
            .collect();
        if nested.is_empty() {
            parts.push(format!("{label} {:.1}", ms(value)));
        } else {
            parts.push(format!("{label} {:.1} ({})", ms(value), nested.join(", ")));
        }
    };
    push(
        "ventana",
        breakdown.window,
        &[("entrada motor", breakdown.engine_input)],
    );
    push("dispositivo", breakdown.device, &[]);
    push("MCP", breakdown.mcp, &[]);
    push(
        "motor",
        breakdown.engine,
        &[("aplicar guardado", breakdown.save_apply)],
    );
    push("otros", breakdown.other_user, &[]);
    drop(push);
    if parts.is_empty() {
        "0.0".to_string()
    } else {
        parts.join(", ")
    }
}

fn format_top(
    label: &str,
    parent: Stage,
    parts: &[(Stage, &str)],
    stages: &[Duration; STAGE_COUNT],
) -> String {
    let total = stages[parent as usize];
    let nested: Vec<String> = parts
        .iter()
        .filter_map(|&(stage, name)| {
            let value = stages[stage as usize];
            (value >= FORMAT_EPSILON).then(|| format!("{name} {:.1}", ms(value)))
        })
        .collect();
    if nested.is_empty() {
        format!("{label} {:.1}", ms(total))
    } else {
        format!("{label} {:.1} [{}]", ms(total), nested.join(", "))
    }
}

fn format_report(stats: &FrameStats) -> String {
    let gap_events = stats.gap_breakdown.events();
    let accounted = gap_events + stats.gap_breakdown.sleep + stats.gap_breakdown.wake_late;
    let gap_rest = stats.gap.saturating_sub(accounted);
    let title = if stats.flying {
        "frame lento en vuelo de cámara"
    } else {
        "frame lento"
    };
    // El resto del hueco es bucle/entrega de mensajes no medidos por eventos.
    let stages = [
        format_top("lógica", Stage::Logic, &LOGIC_PARTS, &stats.stages),
        format_top("UI", Stage::Ui, &UI_PARTS, &stats.stages),
        format_top("escena", Stage::Scene, &[], &stats.stages),
        format_top("egui", Stage::Egui, &[], &stats.stages),
        format_top("espera GPU", Stage::GpuWait, &[], &stats.stages),
        format_top("presentar", Stage::Present, &[], &stats.stages),
    ]
    .join(", ");

    let measured: Duration = TOP_STAGES
        .iter()
        .map(|&(stage, _)| stats.stages[stage as usize])
        .sum();
    let work_rest = stats.work.saturating_sub(measured);

    let events = if gap_events >= FORMAT_EPSILON {
        format!(
            "eventos {:.1} [{}]",
            ms(gap_events),
            format_event_list(&stats.gap_breakdown)
        )
    } else {
        "eventos 0.0".to_string()
    };
    format!(
        "[rendimiento] {title}: {:.1} ms de intervalo ({:.1} ms activos, {:.1} ms fuera del frame: {events}, reposo {:.1}, despertar tarde {:.1}, resto {:.1}) | ms: {stages}, resto {:.1}",
        ms(stats.interval),
        ms(stats.work),
        ms(stats.gap),
        ms(stats.gap_breakdown.sleep),
        ms(stats.gap_breakdown.wake_late),
        ms(gap_rest),
        ms(work_rest),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(interval_ms: u64, work_ms: u64, flying: bool) -> FrameStats {
        FrameStats {
            interval: Duration::from_millis(interval_ms),
            work: Duration::from_millis(work_ms),
            gap: Duration::from_millis(interval_ms.saturating_sub(work_ms)),
            stages: [Duration::ZERO; STAGE_COUNT],
            gap_breakdown: GapBreakdown::default(),
            target: DEFAULT_TARGET,
            flying,
            quiet: false,
        }
    }

    #[test]
    fn target_fps_pause_is_not_a_slow_frame() {
        let target = Duration::from_micros(16_667);
        let limits = thresholds(target, false);
        assert!(Duration::from_millis(8) <= limits.work);
        assert!(Duration::from_millis(16) <= limits.interval);
        let thirty = Duration::from_millis(33);
        let limits = thresholds(thirty, false);
        assert!(Duration::from_millis(20) <= limits.work);
        assert!(Duration::from_millis(33) <= limits.interval);
    }

    #[test]
    fn normal_jitter_is_ignored_and_visible_hitch_reports() {
        let quiet = stats(20, 5, false);
        assert!(!should_report(&quiet));
        let visible = stats(88, 5, false);
        assert!(should_report(&visible));
        let heavy_work = stats(34, 34, false);
        assert!(should_report(&heavy_work));
    }

    #[test]
    fn camera_flight_is_more_sensitive_and_names_it() {
        let target = Duration::from_micros(16_667);
        let mut flying = stats(32, 5, true);
        flying.target = target;
        assert!(should_report(&flying));
        assert!(!should_report(&FrameStats {
            flying: false,
            ..flying.clone()
        }));
        let text = format_report(&flying);
        assert!(text.contains("vuelo de cámara"));
    }

    #[test]
    fn quiet_frames_never_report() {
        let mut quiet = stats(320, 200, false);
        quiet.quiet = true;
        assert!(!should_report(&quiet));
    }

    #[test]
    fn interval_and_stages_belong_to_the_completed_frame() {
        let start = Instant::now();
        let end = start + Duration::from_millis(5);
        let mut stages = [Duration::ZERO; STAGE_COUNT];
        stages[Stage::Ui as usize] = Duration::from_millis(4);
        stages[Stage::UiConsole as usize] = Duration::from_millis(3);
        let completed = CompletedFrame {
            started: start,
            end,
            work: Duration::from_millis(5),
            stages,
            flying: false,
            quiet: false,
        };
        let next_start = end + Duration::from_millis(82);
        let breakdown = GapBreakdown {
            window: Duration::from_millis(10),
            ..GapBreakdown::default()
        };
        let stats = finalize(&completed, next_start, breakdown, DEFAULT_TARGET);
        assert_eq!(stats.work, Duration::from_millis(5));
        assert_eq!(stats.interval, Duration::from_millis(87));
        assert_eq!(stats.gap, Duration::from_millis(82));
        assert_eq!(
            stats.stages[Stage::UiConsole as usize],
            Duration::from_millis(3)
        );
        let text = format_report(&stats);
        assert!(text.contains("87.0 ms de intervalo (5.0 ms activos, 82.0 ms fuera del frame"));
        assert!(text.contains("consola 3.0"));
        assert!(text.contains("ventana 10.0"));
    }

    #[test]
    fn wait_split_separates_sleep_and_wake_lateness() {
        let start = Instant::now();
        let deadline = start + Duration::from_millis(16);
        let early = start + Duration::from_millis(10);
        assert_eq!(
            split_wait(start, deadline, early),
            (Duration::from_millis(10), Duration::ZERO)
        );
        let late = deadline + Duration::from_millis(25);
        assert_eq!(
            split_wait(start, deadline, late),
            (Duration::from_millis(16), Duration::from_millis(25))
        );
    }

    #[test]
    fn report_is_rate_limited() {
        let now = Instant::now();
        assert!(report_due(None, now));
        assert!(!report_due(Some(now), now + Duration::from_millis(500)));
        assert!(report_due(Some(now), now + REPORT_GAP));
    }

    #[test]
    fn report_lists_each_stage_and_gap_part_in_spanish() {
        let mut stats = stats(60, 30, false);
        stats.stages[Stage::Logic as usize] = Duration::from_millis(5);
        stats.stages[Stage::LogicEngineUpdate as usize] = Duration::from_millis(4);
        stats.stages[Stage::Scene as usize] = Duration::from_millis(10);
        stats.stages[Stage::Ui as usize] = Duration::from_millis(12);
        stats.stages[Stage::UiAssistant as usize] = Duration::from_millis(7);
        stats.gap_breakdown.window = Duration::from_millis(8);
        stats.gap_breakdown.engine_input = Duration::from_millis(6);
        stats.gap_breakdown.engine = Duration::from_millis(4);
        stats.gap_breakdown.mcp = Duration::from_millis(2);
        stats.gap_breakdown.sleep = Duration::from_millis(10);
        stats.gap_breakdown.wake_late = Duration::from_millis(3);
        let text = format_report(&stats);
        assert!(text.contains("frame lento"));
        assert!(text.contains("lógica 5.0"));
        assert!(text.contains("actualizar motor 4.0"));
        assert!(text.contains("UI 12.0"));
        assert!(text.contains("asistente 7.0"));
        assert!(text.contains("escena 10.0"));
        assert!(text.contains("ventana 8.0 (entrada motor 6.0)"));
        assert!(text.contains("MCP 2.0"));
        assert!(text.contains("motor 4.0"));
        assert!(text.contains("reposo 10.0"));
        assert!(text.contains("despertar tarde 3.0"));
        assert!(text.contains("resto 3.0"));
    }
}
