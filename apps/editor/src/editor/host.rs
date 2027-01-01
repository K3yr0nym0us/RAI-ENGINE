//! Host winit del editor egui de RAI-ENGINE.

pub(super) use std::io::BufRead;
pub(super) use std::io::Write;
pub(super) use std::sync::Arc;
pub(super) use std::sync::mpsc;
pub(super) use std::time::{Duration, Instant};

pub(super) use serde_json::{Value, json};
pub(super) use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};

pub(super) use crate::editor::app::{EditorApp, EditorStatus, ExitAction};
pub(super) use crate::editor::cli::{Cli, Locale};
pub(super) use crate::editor::i18n::tr;
pub(super) use crate::editor::modal_window::{ModalWindow, NativeModal, tooltip_slot_kind};
pub(super) use crate::editor::user_event::{LogEvent, UserEvent};
pub(super) use rai_engine_vulkan::VulkanOptions;

mod agent_camera;
mod app;
mod app_events;
mod app_window_handlers;
mod dialog_window;
mod editor_window;
pub(crate) mod frame_timing;
mod mcp;
#[cfg(test)]
mod tests;
mod window_sync;

/// Editor profiling scope: expands to a puffin scope only with the
/// `profiling` feature; without it the invocation compiles to nothing,
/// so release builds never reference puffin.
#[cfg(feature = "profiling")]
#[macro_export]
macro_rules! editor_profile_scope {
    ($name:expr) => {
        ::puffin::profile_scope!($name);
    };
}

#[cfg(not(feature = "profiling"))]
#[macro_export]
macro_rules! editor_profile_scope {
    ($name:expr) => {};
}

/// Present de ventanas modal / selector de modelos, independiente del FPS del
/// viewport. Con «Sin límites» el editor hace `Poll`; estas superficies no
/// deben presentar Vulkan a ese ritmo. El input de la modal sigue pidiendo
/// redraw al instante (`handle_modal_window_event`).
pub(super) const AUX_WINDOW_FPS: u64 = 30;

/// Finished (or failed) agent snapshot PNG: saved path and image result.
pub(crate) type AgentCameraPng = (String, Result<(u32, u32), String>);
/// One agent's independent inspection camera.
pub(crate) type AgentCamera = rai_engine_3d::config_3d::agent_camera::AgentCamera;

/// Motor in-process del editor: 3D o 2D según el tipo de proyecto.
pub(crate) enum InProcessEngine {
    Three(Box<rai_engine_3d::host::App>),
    Two(Box<rai_engine_2d::host::App>),
}

impl InProcessEngine {
    pub(crate) fn tick(&mut self) {
        if let Self::Three(app) = self {
            app.tick();
        }
    }

    pub(crate) fn frame_update(&mut self) {
        match self {
            Self::Three(app) => app.frame_update(),
            Self::Two(app) => app.frame_update(),
        }
    }

    pub(crate) fn point_cursor_at(&mut self, position: PhysicalPosition<f64>) {
        if let Self::Three(app) = self {
            app.point_cursor_at(position.x as f32, position.y as f32);
        }
    }

    pub(crate) fn handle_command(&mut self, command: &Value) {
        match self {
            Self::Three(app) => {
                if let Some(parsed) = rai_engine_3d::ipc::parse_command(command) {
                    app.handle_command(parsed);
                } else {
                    log::warn!("[editor] comando 3D no parseado: {command}");
                }
            }
            Self::Two(app) => {
                if let Some(parsed) = rai_engine_2d::ipc::parse_command(command) {
                    app.handle_command(parsed);
                } else {
                    log::warn!("[editor] comando 2D no parseado: {command}");
                }
            }
        }
    }

    /// Alive entity ids of the active scene (used to report ids created by a command).
    pub(crate) fn entity_ids(&self) -> Vec<u32> {
        match self {
            Self::Three(app) => app.entity_ids(),
            Self::Two(app) => app.entity_ids(),
        }
    }

    /// Current save snapshot, same payload `export_save_snapshot` emits.
    pub(crate) fn save_snapshot_value(&self) -> Option<Value> {
        match self {
            Self::Three(app) => app.save_snapshot_value(),
            Self::Two(app) => app.save_snapshot_value(),
        }
    }

    /// Métricas instantáneas del motor (fps, frame ms, draws, bodies, GPU%, agua).
    /// El editor las lee cada frame para el overlay dentro del viewport.
    /// El agua es solo 3D: la rama 2D adapta su tupla de 5 sin tocar `engine-2d`.
    pub(crate) fn live_frame_metrics(&self) -> Option<rai_engine_3d::host::LiveFrameMetrics> {
        match self {
            Self::Three(app) => app.live_frame_metrics(),
            Self::Two(app) => {
                app.live_frame_metrics()
                    .map(|(fps, frame_ms, draws, bodies, gpu)| {
                        (fps, frame_ms, draws, bodies, gpu, None)
                    })
            }
        }
    }

    /// Posición instantánea de la cámara activa para la píldora del viewport.
    /// La rama 2D normaliza su (x, y) a `[x, y, 0.0]`; sin cámara ortográfica
    /// activa devuelve `None` y la píldora no se pinta.
    pub(crate) fn live_camera_position(&self) -> Option<[f32; 3]> {
        match self {
            Self::Three(app) => app.live_camera_position(),
            Self::Two(app) => app.live_camera_position().map(|[x, y]| [x, y, 0.0]),
        }
    }

    /// Radio del mundo 3D tras un comando que pueda haberlo cambiado.
    pub(crate) fn world_radius(&self) -> Option<f32> {
        match self {
            Self::Three(app) => app.world_radius(),
            Self::Two(_) => None,
        }
    }

    pub(crate) fn handle_window_event(&mut self, event: WindowEvent) {
        match self {
            Self::Three(app) => {
                app.handle_window_event(event);
            }
            Self::Two(app) => app.handle_window_event(event),
        }
    }

    pub(crate) fn handle_device_motion(&mut self, delta_x: f32, delta_y: f32) {
        if let Self::Three(app) = self {
            app.handle_device_motion(delta_x, delta_y);
        }
    }

    pub(crate) fn is_preview_playing(&self) -> bool {
        match self {
            Self::Three(app) => app.is_preview_playing(),
            Self::Two(app) => app.is_preview_playing(),
        }
    }

    pub(crate) fn is_cursor_captured(&self) -> bool {
        match self {
            Self::Three(app) => app.is_cursor_captured(),
            Self::Two(_) => false,
        }
    }

    pub(crate) fn is_editor_camera_flying(&self) -> bool {
        match self {
            Self::Three(app) => app.editor_camera_flying(),
            Self::Two(_) => false,
        }
    }

    pub(crate) fn set_agent_camera(
        &mut self,
        owner: &str,
        eye: [f32; 3],
        target: [f32; 3],
        fov_degrees: f32,
        now_ms: u64,
    ) -> Result<AgentCamera, String> {
        match self {
            Self::Three(app) => app.set_agent_camera(owner, eye, target, fov_degrees, now_ms),
            Self::Two(_) => Err("agent camera is only available for 3D projects".into()),
        }
    }

    pub(crate) fn clear_agent_camera(&mut self, owner: &str) -> Result<bool, String> {
        match self {
            Self::Three(app) => Ok(app.clear_agent_camera(owner)),
            Self::Two(_) => Err("agent camera is only available for 3D projects".into()),
        }
    }

    pub(crate) fn agent_camera(&mut self, owner: &str, now_ms: u64) -> Option<AgentCamera> {
        match self {
            Self::Three(app) => app.agent_camera(owner, now_ms),
            Self::Two(_) => None,
        }
    }

    pub(crate) fn begin_agent_camera_png(
        &mut self,
        owner: &str,
        path: &str,
        width: u32,
        height: u32,
        now_ms: u64,
        camera_override: Option<AgentCamera>,
    ) -> Result<(), String> {
        match self {
            Self::Three(app) => {
                app.begin_agent_camera_png(owner, path, width, height, now_ms, camera_override)
            }
            Self::Two(_) => Err("agent camera is only available for 3D projects".into()),
        }
    }

    pub(crate) fn poll_agent_camera_png(&mut self) -> Option<AgentCameraPng> {
        match self {
            Self::Three(app) => app.poll_agent_camera_png(),
            Self::Two(_) => None,
        }
    }

    pub(crate) fn capture_blueprint_group(&self, ids: &[u32]) -> Result<Value, String> {
        match self {
            Self::Three(app) => app.capture_blueprint_group(ids),
            Self::Two(_) => Err("group blueprints are only available for 3D projects".into()),
        }
    }

    pub(crate) fn spawn_blueprint_instance(
        &mut self,
        blueprint: &Value,
        position: [f32; 3],
        rotation: Option<[f32; 4]>,
        scale: Option<[f32; 3]>,
    ) -> Result<Vec<u32>, String> {
        match self {
            Self::Three(app) => app.spawn_blueprint_instance(blueprint, position, rotation, scale),
            Self::Two(_) => Err("blueprints are only available for 3D projects".into()),
        }
    }

    /// Cursor de resize si el puntero está sobre una esquina del elemento HUD
    /// seleccionado (el motor resuelve el hit-test; aquí solo se mapea).
    pub(crate) fn hud_resize_cursor(&self) -> Option<egui::CursorIcon> {
        let handle = match self {
            Self::Three(app) => app.player_ui_resize_handle_at_pointer(),
            Self::Two(app) => app.player_ui_resize_handle_at_pointer(),
        }?;
        use rai_engine_core::player_ui::PlayerUiResizeHandle;
        Some(match handle {
            PlayerUiResizeHandle::TopLeft | PlayerUiResizeHandle::BottomRight => {
                egui::CursorIcon::ResizeNwSe
            }
            PlayerUiResizeHandle::TopRight | PlayerUiResizeHandle::BottomLeft => {
                egui::CursorIcon::ResizeNeSw
            }
        })
    }

    pub(crate) fn release_cursor(&mut self) {
        if let Self::Three(app) = self {
            app.release_cursor_for_dialog();
        }
    }

    /// Libera el cursor al perder foco/ocluirse la ventana, aunque egui consuma el evento.
    pub(crate) fn release_cursor_for_focus_loss(&mut self) {
        if let Self::Three(app) = self {
            app.release_cursor_for_dialog();
        }
    }
}

/// Tamaño inicial del viewport central antes del primer layout de egui.
pub(super) fn initial_viewport_size(window: &Window) -> PhysicalSize<u32> {
    let inner = window.inner_size();
    let scale = window.scale_factor() as f32;
    let sidebar = (crate::editor::theme::SIDEBAR_WIDTH * scale).round() as u32;
    let top = (crate::editor::theme::TOP_BAR_HEIGHT * scale).round() as u32;
    let console = (inner.height as f32 * 0.25).max(120.0 * scale) as u32;
    PhysicalSize::new(
        inner.width.saturating_sub(sidebar * 2).max(1),
        inner.height.saturating_sub(top + console).max(1),
    )
}

/// Cierra el proceso de inmediato tras liberar el cursor y vaciar stdout.
///
/// El `Drop` del `State`/Vulkan tarda ~3 s (debug) en destruir cientos de recursos;
/// tras confirmar la salida o escribir el proyecto no hay nada pendiente que perder.
pub(super) fn exit_editor_now(temp_extract_dir: Option<&std::path::Path>) -> ! {
    // process::exit runs no Drop: stop this session's MCP/OpenCode servers first.
    crate::editor::mcp::shutdown_for_exit();
    crate::editor::plugin_runtime::shutdown_for_exit();
    // Limpieza al cerrar: fuera el extract temporal propio (uno externo de
    // `--extract-dir` nunca se toca) y los artefactos que esta sesión quemó
    // en la caché de importados. Lo de otras sesiones queda intacto.
    if let Some(dir) = temp_extract_dir {
        let _ = std::fs::remove_dir_all(dir);
    }
    rai_engine_3d::assets::registry::cleanup_session_artifacts();
    rai_engine_core::platform::release_cursor_clip();
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    std::process::exit(0);
}

pub(super) fn app_window_icon() -> Option<winit::window::Icon> {
    rai_engine_core::platform::app_window_icon()
}

/// Main window title: the open engine plus the project name (its folder).
pub(super) fn main_window_title(is_3d: bool, project_dir: Option<&std::path::Path>) -> String {
    let engine = if is_3d { "3D" } else { "2D" };
    match project_dir.and_then(std::path::Path::file_name) {
        Some(name) => format!("RAI Engine {engine} — {}", name.to_string_lossy()),
        None => format!("RAI Engine {engine}"),
    }
}

pub(super) struct EditorWindow {
    /// Motor in-process (solo proyectos 3D o 2D). Se declara antes que `gpu` para que sus
    /// recursos Vulkan se liberen antes del device compartido.
    engine: Option<InProcessEngine>,
    gpu: crate::editor::render::EditorGpu,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    app: EditorApp,
    /// Congelado mientras se muestra la confirmación de salida.
    paused: bool,
    /// `WindowEvent::Occluded` de la ventana principal (como en las aux):
    /// minimizada/oculta no se presenta ni se pide redraw de esta ventana.
    occluded: bool,
    /// Ventana nativa aparte para las modales (borrar recurso / salida).
    modal_window: Option<ModalWindow>,
    /// Confirmation or small form over the editor and its windows (`ui::dialogs`).
    dialog_window: Option<ModalWindow>,
    /// Selector de modelos: ventana aparte abierta desde propiedades de entidad,
    /// para que pueda permanecer abierta junto al inspector (como en la UI nativa).
    model_picker_window: Option<ModalWindow>,
    /// Progreso del pack de texturas: ventana auxiliar independiente que
    /// coexiste con la ventana principal del plugin y con la de revisión
    /// (su X solo la oculta; el pack sigue en segundo plano).
    texture_progress_window: Option<ModalWindow>,
    /// Editor de tooltip de interacción: ventana aparte coexistente con el
    /// inspector (su cadena definición/script/grafo vive en este slot).
    tooltip_window: Option<ModalWindow>,
    /// Selector de forma de terraformación: ventana nativa auxiliar.
    terraform_window: Option<ModalWindow>,
    /// Figure picker: native auxiliary window (coexists with the editor).
    shapes_window: Option<ModalWindow>,
    /// RAI-AGENT settings (auxiliary, coexists and never blocks).
    assistant_window: Option<ModalWindow>,
    /// Panel de profiling de puffin: ventana nativa auxiliar independiente del
    /// `egui_ctx` principal, creada/destruida con el toggle «Profiler».
    #[cfg(feature = "profiling")]
    profiler_window: Option<ModalWindow>,
    /// Config de un elemento HUD colocado (alta o clic derecho): ventana
    /// nativa auxiliar coexistente, creada/destruida con `mini_element`.
    element_config_window: Option<ModalWindow>,
    /// `true` mientras el ghost de colocación del emisor está activo en el motor.
    particle_placement_active: bool,
    /// Espejo del menú UI del juego abierto en play (evento `ui_menu_changed`
    /// del motor). No gobierna el gate de ESC en `forward_input`: en play sin
    /// edición HUD el ESC se reenvía siempre, abierto o cerrado.
    play_ui_menu_open: bool,
    /// Mouse buttons whose press reached the engine: their release must too.
    engine_held_buttons: std::collections::HashSet<winit::event::MouseButton>,
    /// Keys whose press reached the engine: their release must too, even if
    /// egui later takes keyboard focus or the pointer moves over editor UI.
    engine_held_keys: std::collections::HashSet<winit::keyboard::KeyCode>,
    /// MCP agent-camera screenshots queued while the offscreen capture runs.
    pending_agent_screenshots: std::collections::VecDeque<agent_camera::PendingAgentScreenshot>,
    /// Idempotency cache for `engine_command`/`editor_action` request keys.
    mcp_request_cache: crate::editor::mcp::idempotency::RequestCache,
    /// Kept last: fields drop in declaration order, so the native window must
    /// outlive the embedded engine `State` and its GPU/surface teardown.
    window: Arc<Window>,
}

/// Clase de evento a efectos del gate de reenvío al motor (sin winit: el
/// enrutado se decide y testea sin eventos reales).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ForwardEventKind {
    CursorMoved,
    MouseInput,
    MouseWheel,
    Other,
}

pub(super) fn forward_event_kind(event: &WindowEvent) -> ForwardEventKind {
    match event {
        WindowEvent::CursorMoved { .. } => ForwardEventKind::CursorMoved,
        WindowEvent::MouseInput { .. } => ForwardEventKind::MouseInput,
        WindowEvent::MouseWheel { .. } => ForwardEventKind::MouseWheel,
        _ => ForwardEventKind::Other,
    }
}

/// `true` when `event` releases a button the engine saw pressed. It must be
/// delivered wherever the pointer is, or a drag released over a side bar stays
/// stuck in the engine.
pub(super) fn ends_engine_press(
    held: &mut std::collections::HashSet<winit::event::MouseButton>,
    event: &WindowEvent,
) -> bool {
    matches!(
        event,
        WindowEvent::MouseInput {
            state: winit::event::ElementState::Released,
            button,
            ..
        } if held.remove(button)
    )
}

/// Records a key press/release the engine is about to receive.
pub(super) fn record_engine_key(
    held: &mut std::collections::HashSet<winit::keyboard::KeyCode>,
    code: winit::keyboard::KeyCode,
    pressed: bool,
) {
    if pressed {
        held.insert(code);
    } else {
        held.remove(&code);
    }
}

/// Records the keyboard press/release the engine is about to receive.
pub(super) fn record_engine_key_event(
    held: &mut std::collections::HashSet<winit::keyboard::KeyCode>,
    event: &WindowEvent,
) {
    if let WindowEvent::KeyboardInput { event: key, .. } = event
        && let winit::keyboard::PhysicalKey::Code(code) = key.physical_key
    {
        record_engine_key(held, code, key.state == winit::event::ElementState::Pressed);
    }
}

/// `true` when `code` is released after the engine saw its press. It must
/// bypass the egui/text/pointer gate, or holding R (or any key) over editor UI
/// or a focused text field leaves the engine stuck with the key held.
pub(super) fn ends_engine_key(
    held: &mut std::collections::HashSet<winit::keyboard::KeyCode>,
    code: Option<winit::keyboard::KeyCode>,
    released: bool,
) -> bool {
    released && code.is_some_and(|code| held.remove(&code))
}

/// `true` when `event` releases a key the engine saw pressed.
pub(super) fn ends_engine_key_press(
    held: &mut std::collections::HashSet<winit::keyboard::KeyCode>,
    event: &WindowEvent,
) -> bool {
    let WindowEvent::KeyboardInput { event: key, .. } = event else {
        return false;
    };
    let code = match key.physical_key {
        winit::keyboard::PhysicalKey::Code(code) => Some(code),
        _ => None,
    };
    ends_engine_key(
        held,
        code,
        key.state == winit::event::ElementState::Released,
    )
}

/// En play el ratón pertenece a la superficie del juego: sus eventos no
/// pasan por el gate de egui (áreas flotantes del editor sobre el viewport
/// se tragaban pulsación y arrastre de la UI del juego). Fuera de play el
/// gate protege el cromo del editor como siempre.
pub(super) fn mouse_bypasses_egui_gate_in_preview(preview: bool, kind: ForwardEventKind) -> bool {
    preview && kind != ForwardEventKind::Other
}

/// ¿Puede presentarse la ventana principal? Minimizada, ocluida o con tamaño
/// cero, presentar bloquea en el `acquire` de DWM y congela el event loop (que
/// así nunca procesa la restauración); las aux y el launcher ya se gatean así.
/// Puro (sin winit) para testear la transición minimizada → restaurada.
pub(super) fn main_can_present(occluded: bool, minimized: bool, size: PhysicalSize<u32>) -> bool {
    !occluded && !minimized && size.width > 0 && size.height > 0
}

/// Nombre de control de una tecla física: el mismo mapeo que aplican los
/// hosts de los motores (`map_keyboard_control_key`) para resolver las
/// `open_key` de las pantallas de menú ("TAB", "ESC", "I", "UP"…). Sin nombre
/// (F2, F3…) la tecla nunca es del sistema de menú y sigue el camino
/// normal (los atajos del editor se leen del input de egui en `top_bar.rs`).
pub(super) fn keyboard_control_name(code: winit::keyboard::KeyCode) -> Option<String> {
    let debug = format!("{code:?}");
    if let Some(letter) = debug.strip_prefix("Key")
        && letter.len() == 1
        && letter.as_bytes()[0].is_ascii_alphabetic()
    {
        return Some(letter.to_uppercase());
    }
    if let Some(digit) = debug.strip_prefix("Digit")
        && digit.len() == 1
        && digit.as_bytes()[0].is_ascii_digit()
    {
        return Some(digit.to_string());
    }
    match code {
        winit::keyboard::KeyCode::Space => Some("SPACE".to_string()),
        winit::keyboard::KeyCode::Tab => Some("TAB".to_string()),
        winit::keyboard::KeyCode::Escape => Some("ESC".to_string()),
        winit::keyboard::KeyCode::Enter => Some("ENTER".to_string()),
        winit::keyboard::KeyCode::ArrowUp => Some("UP".to_string()),
        winit::keyboard::KeyCode::ArrowDown => Some("DOWN".to_string()),
        winit::keyboard::KeyCode::ArrowLeft => Some("LEFT".to_string()),
        winit::keyboard::KeyCode::ArrowRight => Some("RIGHT".to_string()),
        winit::keyboard::KeyCode::ControlLeft | winit::keyboard::KeyCode::ControlRight => {
            Some("CTRL".to_string())
        }
        winit::keyboard::KeyCode::ShiftLeft | winit::keyboard::KeyCode::ShiftRight => {
            Some("SHIFT".to_string())
        }
        winit::keyboard::KeyCode::AltLeft | winit::keyboard::KeyCode::AltRight => {
            Some("ALT".to_string())
        }
        _ => None,
    }
}

/// Contexto de precedencia para enrutar una tecla en play embebido (sin winit
/// más allá del `KeyCode`: la decisión se testea sin eventos reales).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PlayMenuKeyContext {
    preview: bool,
    menu_open: bool,
    hud_edit_active: bool,
    top_modal: bool,
    native_modal_open: bool,
    text_edit_focused: bool,
    /// Ctrl/Cmd+S o Ctrl/Cmd+C: atajos del editor (guardar / copia global).
    editor_shortcut: bool,
}

/// Centre of the engine viewport as `(window, scene)` physical positions: the
/// first is where the OS cursor goes, the second what the engine receives.
pub(super) fn viewport_centre(
    viewport: egui::Rect,
    pixels_per_point: f32,
) -> (PhysicalPosition<f64>, PhysicalPosition<f64>) {
    let centre = viewport.center();
    let window = PhysicalPosition::new(
        f64::from((centre.x * pixels_per_point).round()),
        f64::from((centre.y * pixels_per_point).round()),
    );
    let scene = PhysicalPosition::new(
        window.x - f64::from((viewport.min.x * pixels_per_point).round()),
        window.y - f64::from((viewport.min.y * pixels_per_point).round()),
    );
    (window, scene)
}

/// Ruta de una tecla del sistema de menú del motor en play embebido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlayMenuKeyRoute {
    /// Camino normal: egui recibe el evento y `forward_input` decide.
    Normal,
    /// La tecla es del menú: va directa al motor SIN alimentar egui (su
    /// traversal de foco con TAB y la activación por Enter/Espacio de widgets
    /// del editor no deben verla).
    Intercept,
    /// La tecla sería del menú pero una precedencia del editor manda (modal,
    /// texto enfocado, edición HUD, atajo): egui la recibe y NO se reenvía.
    EditorOwns,
}

/// TAB/ESC, cualquier `open_key` configurada y —con menú abierto— la
/// navegación (flechas/Enter/Espacio) son del motor en play; el resto y todo
/// fuera de play es del editor. `open_keys` son las de `ui_screens.menu`
/// (las mismas que el editor sincroniza al motor con `sync_ui_menus`).
pub(super) fn play_menu_key_route(
    code: winit::keyboard::KeyCode,
    ctx: PlayMenuKeyContext,
    open_keys: &[String],
) -> PlayMenuKeyRoute {
    if !ctx.preview {
        return PlayMenuKeyRoute::Normal;
    }
    let Some(name) = keyboard_control_name(code) else {
        return PlayMenuKeyRoute::Normal;
    };
    let is_menu_navigation = matches!(
        name.as_str(),
        "UP" | "DOWN" | "LEFT" | "RIGHT" | "ENTER" | "SPACE"
    );
    let is_menu_key = name == "TAB"
        || name == "ESC"
        || open_keys
            .iter()
            .any(|open_key| open_key.eq_ignore_ascii_case(&name))
        || (ctx.menu_open && is_menu_navigation);
    if !is_menu_key {
        return PlayMenuKeyRoute::Normal;
    }
    if ctx.hud_edit_active
        || ctx.top_modal
        || ctx.native_modal_open
        || ctx.text_edit_focused
        || ctx.editor_shortcut
    {
        return PlayMenuKeyRoute::EditorOwns;
    }
    PlayMenuKeyRoute::Intercept
}

pub(super) struct EditorApplication {
    cli: Cli,
    proxy: EventLoopProxy<UserEvent>,
    editor: Option<EditorWindow>,
    next_frame_at: Instant,
    /// Próximo present de modal / model picker (`AUX_WINDOW_FPS`).
    next_aux_frame_at: Instant,
    target_fps: u64,
    /// Monitor refresh rates cached once per second: querying them every
    /// frame enumerates the displays through winit/Win32.
    monitor_hz: u32,
    monitor_max_hz: u32,
    monitor_hz_checked_at: Option<Instant>,
    /// Tras guardar desde la modal de salida, cerrar el editor.
    /// Hay una confirmación de salida abierta.
    exit_request_pending: bool,
    /// Deadline of an autosave deferred while the camera is flying.
    deferred_autosave_deadline: Option<Instant>,
    /// Logs recibidos antes de que exista la ventana (arranque del editor).
    pending_logs: Vec<LogEvent>,
}

impl Drop for EditorApplication {
    fn drop(&mut self) {
        crate::editor::mcp::shutdown_for_exit();
        if let Some(dir) = self.cli.temp_extract_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

pub(super) fn monitor_refresh_hz(window: &Window) -> u32 {
    rai_engine_core::platform::monitor_refresh_hz(window)
}

pub(super) fn max_monitor_refresh_hz(window: &Window) -> u32 {
    let mut max_hz = monitor_refresh_hz(window);
    for monitor in window.available_monitors() {
        if let Some(millihertz) = monitor.refresh_rate_millihertz() {
            let hz = ((millihertz as f64 / 1000.0).round() as u32).max(1);
            if hz > max_hz {
                max_hz = hz;
            }
        }
    }
    max_hz
}

pub(super) fn initial_window_size(event_loop: &ActiveEventLoop) -> LogicalSize<f64> {
    let monitor = event_loop
        .primary_monitor()
        .or_else(|| event_loop.available_monitors().next());
    let Some(monitor) = monitor else {
        return LogicalSize::new(1280.0, 800.0);
    };
    let scale = monitor.scale_factor();
    let logical_width = f64::from(monitor.size().width) / scale;
    let logical_height = f64::from(monitor.size().height) / scale;
    let (width, height) = window_size_from_monitor(logical_width, logical_height);
    LogicalSize::new(width, height)
}

pub(super) fn window_size_from_monitor(logical_width: f64, logical_height: f64) -> (f64, f64) {
    (
        (logical_width * 0.8).max(f64::from(crate::editor::theme::MIN_WINDOW_WIDTH)),
        (logical_height * 0.8).max(f64::from(crate::editor::theme::MIN_WINDOW_HEIGHT)),
    )
}

pub(super) fn spawn_stdin_reader(proxy: EventLoopProxy<UserEvent>) {
    std::thread::Builder::new()
        .name("stdin-reader".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            for line in stdin.lock().lines() {
                let Ok(line) = line else { break };
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                if let Ok(value) = serde_json::from_str::<Value>(line)
                    && proxy.send_event(UserEvent::StdinMessage(value)).is_err()
                {
                    break;
                }
            }
        })
        .expect("No se pudo crear el hilo de lectura de stdin");
}

/// Las líneas del logger llegan desde cualquier hilo: las reenviamos al event
/// loop para que las añada a la consola del editor en el hilo principal.
pub(super) fn install_log_sink(proxy: EventLoopProxy<UserEvent>) {
    use rai_engine_core::logging::LogLine;

    rai_engine_core::logging::set_sink(Some(Arc::new(move |line: LogLine| {
        // MCP ring buffer (bounded) for agent observation; independent of console.
        crate::editor::mcp::logs::record(&line);
        // Los avisos no son errores: se marcan como `[WARN]` (amarillo) para no
        // pintar en rojo, p. ej., los avisos benignos del validador de Vulkan.
        let text = format!("[{}] {}", line.tag, line.text);
        let text = if line.level == log::Level::Warn {
            format!("[WARN] {text}")
        } else {
            text
        };
        let _ = proxy.send_event(UserEvent::Log(LogEvent {
            text,
            layer: line
                .layer
                .unwrap_or(rai_engine_core::logging::LogLayer::Engine),
            level: line.level,
        }));
    })));
}

/// Writes panic details, recent RAI-AGENT/OpenCode breadcrumbs and a forced
/// backtrace to the editor crash log, since release builds run without a
/// console and an abort inside a window callback would otherwise leave no trace.
fn install_panic_log() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0);
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("unnamed").to_string();
        let location = info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown".to_string());
        let breadcrumbs = crate::editor::diagnostics::history().join("\n");
        let cursor = crate::editor::diagnostics::cursor();
        let thread_id = crate::editor::crash_handler::current_thread_id();
        let text = format!(
            "\n=== panic {stamp} thread={thread_name} tid={thread_id} cursor={cursor:?} at {location} ===\n{info}\n--- recent editor / RAI-AGENT / OpenCode activity ---\n{breadcrumbs}\n--- backtrace ---\n{}\n",
            std::backtrace::Backtrace::force_capture()
        );
        crate::editor::diagnostics::append_crash_log(&text);
        default_hook(info);
    }));
}

pub fn run() {
    install_panic_log();
    crate::editor::crash_handler::install();
    let default_locale = rai_engine_core::preferences::load_locale()
        .map(|value| Locale::parse(&value))
        .unwrap_or(Locale::parse("en"));
    let mut cli = Cli::parse_from_with_default(std::env::args(), default_locale);
    // Barrido de arranque antes de crear el extract propio: fuera los de
    // sesiones que murieron sin cerrar (pid ya inexistente).
    crate::editor::save_open::sweep_orphan_extract_dirs(&std::env::temp_dir());
    if let Err(error) = cli.resolve_save() {
        eprintln!("[editor] {error}");
        std::process::exit(1);
    }

    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("No se pudo crear el EventLoop del editor");

    let proxy = event_loop.create_proxy();
    install_log_sink(proxy.clone());
    rai_engine_core::logging::init(rai_engine_core::logging::LogLayers::default());

    log::info!("[editor] {}", Cli::usage());

    spawn_stdin_reader(proxy.clone());

    let mut application = EditorApplication {
        cli,
        proxy,
        editor: None,
        next_frame_at: Instant::now(),
        next_aux_frame_at: Instant::now(),
        target_fps: 0,
        monitor_hz: 60,
        monitor_max_hz: 60,
        monitor_hz_checked_at: None,
        exit_request_pending: false,
        deferred_autosave_deadline: None,
        pending_logs: Vec::new(),
    };
    event_loop
        .run_app(&mut application)
        .expect("Error en el event loop del editor");
}
