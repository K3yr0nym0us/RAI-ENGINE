//! Host winit del editor egui de RAI-ENGINE.

use std::io::BufRead;
use std::io::Write;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};

use crate::editor::app::{EditorApp, EditorStatus, ExitAction};
use crate::editor::cli::{Cli, Locale};
use crate::editor::i18n::tr;
use crate::editor::modal_window::{ModalWindow, NativeModal, tooltip_slot_kind};
use crate::editor::user_event::{LogEvent, UserEvent};
use rai_engine_vulkan::VulkanOptions;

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
const AUX_WINDOW_FPS: u64 = 30;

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
                }
            }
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

/// Icono de ventana, el mismo PNG que usa el launcher (`assets/RAI-ENGINE-LOGO.png`).
const APP_ICON_PNG: &[u8] = include_bytes!("../../../../assets/RAI-ENGINE-LOGO.png");

/// Tamaño inicial del viewport central antes del primer layout de egui.
fn initial_viewport_size(window: &Window) -> PhysicalSize<u32> {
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
/// tras confirmar la salida o escribir el `.save` no hay nada pendiente que perder.
fn exit_editor_now(temp_extract_dir: Option<&std::path::Path>) -> ! {
    // process::exit runs no Drop: stop this session's OpenCode server first.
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

fn app_window_icon() -> Option<winit::window::Icon> {
    let image = image::load_from_memory(APP_ICON_PNG).ok()?;
    let resized = image.resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    winit::window::Icon::from_rgba(rgba.into_raw(), width, height).ok()
}

struct EditorWindow {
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
    /// del motor). Ya no gobierna el gate de ESC en `forward_input` (en play
    /// sin edición HUD el ESC se reenvía siempre, abierto o cerrado); se
    /// conserva como espejo del estado del menú del motor.
    play_ui_menu_open: bool,
    /// Kept last: fields drop in declaration order, so the native window must
    /// outlive the embedded engine `State` and its GPU/surface teardown.
    window: Arc<Window>,
}

/// Clase de evento a efectos del gate de reenvío al motor (sin winit: el
/// enrutado se decide y testea sin eventos reales).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ForwardEventKind {
    CursorMoved,
    MouseInput,
    MouseWheel,
    Other,
}

fn forward_event_kind(event: &WindowEvent) -> ForwardEventKind {
    match event {
        WindowEvent::CursorMoved { .. } => ForwardEventKind::CursorMoved,
        WindowEvent::MouseInput { .. } => ForwardEventKind::MouseInput,
        WindowEvent::MouseWheel { .. } => ForwardEventKind::MouseWheel,
        _ => ForwardEventKind::Other,
    }
}

/// En play el ratón pertenece a la superficie del juego: sus eventos no
/// pasan por el gate de egui (áreas flotantes del editor sobre el viewport
/// se tragaban pulsación y arrastre de la UI del juego). Fuera de play el
/// gate protege el cromo del editor como siempre.
fn mouse_bypasses_egui_gate_in_preview(preview: bool, kind: ForwardEventKind) -> bool {
    preview && kind != ForwardEventKind::Other
}

/// ¿Puede presentarse la ventana principal? Minimizada, ocluida o con tamaño
/// cero, presentar bloquea en el `acquire` de DWM y congela el event loop (que
/// así nunca procesa la restauración); las aux y el launcher ya se gatean así.
/// Puro (sin winit) para testear la transición minimizada → restaurada.
fn main_can_present(occluded: bool, minimized: bool, size: PhysicalSize<u32>) -> bool {
    !occluded && !minimized && size.width > 0 && size.height > 0
}

/// Nombre de control de una tecla física: el mismo mapeo que aplican los
/// hosts de los motores (`map_keyboard_control_key`) para resolver las
/// `open_key` de las pantallas de menú ("TAB", "ESC", "I", "UP"…). Sin nombre
/// (F2, F3…) la tecla nunca es del sistema de menú y sigue el camino
/// normal (los atajos del editor se leen del input de egui en `top_bar.rs`).
fn keyboard_control_name(code: winit::keyboard::KeyCode) -> Option<String> {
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
struct PlayMenuKeyContext {
    preview: bool,
    menu_open: bool,
    hud_edit_active: bool,
    top_modal: bool,
    native_modal_open: bool,
    text_edit_focused: bool,
    /// Ctrl/Cmd+S o Ctrl/Cmd+C: atajos del editor (guardar / copia global).
    editor_shortcut: bool,
}

/// Ruta de una tecla del sistema de menú del motor en play embebido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayMenuKeyRoute {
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
fn play_menu_key_route(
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

impl EditorWindow {
    fn new(window: Arc<Window>, cli: Cli) -> Result<Self, String> {
        let mut options = if cli.context.is_3d() {
            VulkanOptions::three_d()
        } else {
            VulkanOptions::default()
        };
        // La capa se elige aquí; el check «Vulkan» solo deja la preferencia para
        // el próximo arranque.
        options.validation = Some(crate::editor::vulkan_debug::effective());
        let gpu = crate::editor::render::EditorGpu::new(window.as_ref(), options)?;

        let egui_ctx = egui::Context::default();
        crate::editor::theme::apply(&egui_ctx);
        crate::editor::theme::set_font_language(&egui_ctx, cli.locale);

        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(gpu.max_texture_dimension_2d() as usize),
        );

        let mut app = EditorApp::new(cli);
        // VRAM budget for the texture-upscale tiles (device-local heaps).
        app.texture_upscale.vram_mb =
            crate::editor::texture_upscale::vram_mb_from_gpu(&gpu.shared_gpu());

        Ok(Self {
            engine: None,
            gpu,
            egui_ctx,
            egui_state,
            app,
            paused: false,
            occluded: false,
            modal_window: None,
            model_picker_window: None,
            texture_progress_window: None,
            tooltip_window: None,
            terraform_window: None,
            #[cfg(feature = "profiling")]
            profiler_window: None,
            element_config_window: None,
            particle_placement_active: false,
            play_ui_menu_open: false,
            window,
        })
    }

    /// Lanza la construcción del motor del proyecto en un hilo aparte.
    fn spawn_engine_loader(&mut self, proxy: EventLoopProxy<UserEvent>) -> Result<(), String> {
        if self.app.cli.context.is_3d() {
            self.spawn_engine3d_loader(proxy)
        } else {
            self.spawn_engine2d_loader(proxy)
        }
    }

    /// Lanza la construcción del motor 3D en un hilo aparte.
    ///
    /// El event loop sigue libre: la UI pinta el spinner y la consola recibe los
    /// `load_progress` del motor en vivo. Al terminar llega `UserEvent::EngineReady`.
    fn spawn_engine3d_loader(&mut self, proxy: EventLoopProxy<UserEvent>) -> Result<(), String> {
        let cli = self.app.cli.clone();
        // Explicit in-process startup config replaces process env mutation and is
        // installed before the engine threads spawn.
        let from_save = cli.save_path.is_some();
        rai_engine_core::startup_config::configure(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: cli.extract_dir.clone(),
                save_path: cli.save_path.clone(),
                start_from_save: from_save,
                build_dir: None,
            },
        );

        // El sink debe existir antes de construir el estado: la carga inicial ya emite eventos.
        let (sink_tx, sink_rx) = mpsc::channel::<String>();
        rai_engine_3d::ipc::install_event_sink(sink_tx);

        let events_proxy = proxy.clone();
        std::thread::Builder::new()
            .name("engine-events".into())
            .spawn(move || {
                for line in sink_rx {
                    // In-process: el editor consume el JSON por UserEvent.
                    // El launcher no interpreta eventos del motor; reenviarlos
                    // a stdout saturaba la consola.
                    if let Ok(value) = serde_json::from_str::<Value>(&line)
                        && events_proxy
                            .send_event(UserEvent::EngineEvent(value))
                            .is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|error| format!("no se pudo crear el hilo de eventos del motor: {error}"))?;

        let window = Arc::clone(&self.window);
        let gpu = self.gpu.shared_gpu();
        std::thread::Builder::new()
            .name("engine-init".into())
            .spawn(move || {
                let result = rai_engine_3d::engine::State::with_context(window, gpu);
                match result {
                    Ok(mut state) => {
                        state.embedded = true;
                        if from_save {
                            state.setup_empty_3d();
                            rai_engine_3d::ipc::send_event(
                                &rai_engine_3d::ipc::EngineEvent::Ready {
                                    gravity: state.physics.gravity_magnitude(),
                                },
                            );
                        } else {
                            state.setup_default_3d_scene();
                        }
                        let _ = proxy.send_event(UserEvent::EngineReady(Box::new(state)));
                    }
                    Err(error) => {
                        let _ = proxy.send_event(UserEvent::EngineFailed(error.message));
                    }
                }
            })
            .map_err(|error| format!("no se pudo crear el hilo de carga del motor: {error}"))?;

        Ok(())
    }

    /// Lanza la construcción del motor 2D en un hilo aparte sobre el `SharedGpu` del editor.
    fn spawn_engine2d_loader(&mut self, proxy: EventLoopProxy<UserEvent>) -> Result<(), String> {
        let cli = self.app.cli.clone();
        rai_engine_core::startup_config::configure(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: cli.extract_dir.clone(),
                save_path: cli.save_path.clone(),
                start_from_save: cli.save_path.is_some(),
                build_dir: None,
            },
        );

        let (sink_tx, sink_rx) = mpsc::channel::<String>();
        rai_engine_2d::ipc::install_event_sink(sink_tx);

        let events_proxy = proxy.clone();
        std::thread::Builder::new()
            .name("engine2d-events".into())
            .spawn(move || {
                for line in sink_rx {
                    if let Ok(value) = serde_json::from_str::<Value>(&line)
                        && events_proxy
                            .send_event(UserEvent::EngineEvent(value))
                            .is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|error| format!("no se pudo crear el hilo de eventos 2D: {error}"))?;

        let window = Arc::clone(&self.window);
        let gpu = self.gpu.shared_gpu();
        let save_path = cli.save_path.clone();
        let extract_dir = cli.extract_dir.clone();
        std::thread::Builder::new()
            .name("engine2d-init".into())
            .spawn(move || {
                let size = initial_viewport_size(window.as_ref());
                let result = (|| -> Result<_, String> {
                    let vulkan = Arc::new(
                        rai_engine_2d::vulkan::Vulkan2d::with_gpu(gpu)
                            .map_err(|error| error.to_string())?,
                    );
                    let mut state = rai_engine_2d::engine::State::with_vulkan(
                        Arc::clone(&window),
                        vulkan,
                        size,
                    )
                    .map_err(|error| error.message)?;
                    state.embedded = true;
                    state.setup_editor_project(save_path.as_deref(), extract_dir.as_deref());
                    Ok(state)
                })();
                match result {
                    Ok(state) => {
                        rai_engine_2d::ipc::send_event(&rai_engine_2d::ipc::EngineEvent::Ready {
                            gravity: state.physics_2d.gravity_magnitude(),
                        });
                        let _ = proxy.send_event(UserEvent::Engine2dReady(Box::new(state)));
                    }
                    Err(message) => {
                        let _ = proxy.send_event(UserEvent::EngineFailed(message));
                    }
                }
            })
            .map_err(|error| format!("no se pudo crear el hilo de carga 2D: {error}"))?;
        Ok(())
    }

    /// Al abrir un `.save` el motor arranca con el mundo vacío (`setup_empty_3d`)
    /// y espera un `set_scene` para montar la escena con el directorio extraído.
    fn mount_saved_scene(&self) {
        if let Some(command) = crate::editor::cli::saved_scene_command(&self.app.cli) {
            self.app.send_engine(command);
        }
    }

    /// El hilo de carga terminó: el motor pasa a ser propiedad del editor.
    fn attach_engine(&mut self, state: rai_engine_3d::engine::State) {
        self.engine = Some(InProcessEngine::Three(Box::new(
            rai_engine_3d::host::App::new_in_editor(state),
        )));
        self.app.engine_loading = false;
        self.app.engine_error = None;
        self.app.send_engine(serde_json::json!({
            "cmd": "set_language",
            "language": self.app.cli.locale.as_str(),
        }));
        self.mount_saved_scene();
        self.window.request_redraw();
    }

    /// El hilo de carga 2D terminó: el motor pasa a ser propiedad del editor.
    fn attach_engine2d(&mut self, state: rai_engine_2d::engine::State) {
        self.engine = Some(InProcessEngine::Two(Box::new(
            rai_engine_2d::host::App::new_in_editor(state),
        )));
        self.app.engine_loading = false;
        self.app.engine_error = None;
        self.app.send_engine(serde_json::json!({
            "cmd": "set_language",
            "language": self.app.cli.locale.as_str(),
        }));
        self.mount_saved_scene();
        self.window.request_redraw();
    }

    fn fail_engine(&mut self, message: String) {
        log::error!("[editor] {message}");
        self.app.engine_loading = false;
        self.app.engine_error = Some(message.clone());
        self.app.status = EditorStatus::Error;
        self.app.push_log(format!("[Editor] {message}"), true);
        self.window.request_redraw();
    }

    /// Comando que debe llegar al motor en proceso.
    fn handle_engine_command(&mut self, command: &Value) {
        if let Some(engine) = self.engine.as_mut() {
            engine.handle_command(command);
        }
        // Generar mundo fija el tamaño del mundo al del plugin; el panel lee
        // las caras nuevas del motor.
        if command.get("cmd").and_then(Value::as_str) == Some("world_gen_start")
            && let Some(radius) = self.engine.as_ref().and_then(InProcessEngine::world_radius)
        {
            self.app.world.set_faces(radius, radius, radius, radius);
        }
    }

    /// Limpia el foco de teclado de egui del editor: un botón/sidebar que lo
    /// retiene captura flechas/Enter/Espacio y bloquea el teclado del juego.
    /// Se llama una vez por transición a play (`preview_playing_changed`) y al
    /// interceptar una tecla de menú; nunca por frame.
    fn clear_editor_keyboard_focus(&mut self) {
        if let Some(id) = self.egui_ctx.memory(|memory| memory.focused()) {
            self.egui_ctx
                .memory_mut(|memory| memory.surrender_focus(id));
        }
    }

    /// Ruta de una tecla de la ventana principal en play embebido (ver
    /// `play_menu_key_route`): las precedencias se leen del estado actual —
    /// play y menú abiertos los manda el motor/espejo, modal y texto los
    /// manda egui, la edición HUD el espejo del editor.
    fn play_menu_key_route_for(&self, event: &WindowEvent) -> PlayMenuKeyRoute {
        let WindowEvent::KeyboardInput {
            event: key_event,
            is_synthetic,
            ..
        } = event
        else {
            return PlayMenuKeyRoute::Normal;
        };
        if *is_synthetic {
            return PlayMenuKeyRoute::Normal;
        }
        let winit::keyboard::PhysicalKey::Code(code) = key_event.physical_key else {
            return PlayMenuKeyRoute::Normal;
        };
        let editor_shortcut = self
            .egui_ctx
            .input(|input| input.modifiers.ctrl || input.modifiers.command)
            && matches!(
                code,
                winit::keyboard::KeyCode::KeyS | winit::keyboard::KeyCode::KeyC
            );
        let ctx = PlayMenuKeyContext {
            preview: self
                .engine
                .as_ref()
                .is_some_and(|engine| engine.is_preview_playing()),
            menu_open: self.play_ui_menu_open,
            hud_edit_active: crate::editor::hud_editor::hud_edit_active(&self.app),
            top_modal: self
                .egui_ctx
                .memory(|memory| memory.top_modal_layer().is_some()),
            native_modal_open: self.modal_window.is_some(),
            text_edit_focused: self.egui_ctx.text_edit_focused(),
            editor_shortcut,
        };
        let open_keys: Vec<String> = self
            .app
            .ui_screens
            .menu
            .iter()
            .map(|screen| screen.open_key.clone())
            .filter(|open_key| !open_key.is_empty())
            .collect();
        play_menu_key_route(code, ctx, &open_keys)
    }

    /// Reenvía input a la escena cuando el puntero está en el viewport.
    /// `block_play_menu_key`: tecla de menú del motor con precedencia del
    /// editor ya resuelta en `window_event` (llega a egui, nunca al motor).
    fn forward_input(
        &mut self,
        event: &WindowEvent,
        egui_consumed: bool,
        block_play_menu_key: bool,
    ) {
        // `response.consumed` es global: también es true sobre el viewport vacío. Solo
        // se bloquea si egui está usando el puntero o hay una capa flotante (modal,
        // popup, menú) encima; si no, el motor debe recibir el input del viewport.
        //
        // Excepción en play: el ratón sobre la superficie del juego es del motor.
        // Las áreas flotantes del editor siempre presentes en la ventana
        // (mascota/chat del asistente, sugerencias) pueden quedar sobre el
        // viewport en play, y el gate se tragaba entonces la pulsación y el
        // arrastre de los elementos de UI del juego (range/select): el motor
        // recibía el down suelto de un click simple pero nunca el move
        // sostenido del arrastre. En preview los eventos de ratón no pasan
        // por el gate (ver `mouse_bypasses_egui_gate_in_preview`); egui sigue
        // recibiendo el evento por su camino normal.
        let preview_early = self
            .engine
            .as_ref()
            .is_some_and(|engine| engine.is_preview_playing());
        if !mouse_bypasses_egui_gate_in_preview(preview_early, forward_event_kind(event))
            && egui_consumed
            && (self.egui_ctx.egui_is_using_pointer()
                || self
                    .egui_ctx
                    .pointer_latest_pos()
                    .and_then(|pos| self.egui_ctx.layer_id_at(pos))
                    .is_some_and(|layer| layer != egui::LayerId::background()))
        {
            return;
        }
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let pixels_per_point = self.egui_ctx.pixels_per_point();
        let viewport = self.app.viewport_rect;
        let preview = engine.is_preview_playing();

        let to_scene = |position: PhysicalPosition<f64>, rect: egui::Rect| {
            let offset_x = (rect.min.x * pixels_per_point).round();
            let offset_y = (rect.min.y * pixels_per_point).round();
            PhysicalPosition::new(position.x - offset_x as f64, position.y - offset_y as f64)
        };
        let inside = |position: PhysicalPosition<f64>| {
            viewport.is_some_and(|rect| {
                let min_x = rect.min.x * pixels_per_point;
                let min_y = rect.min.y * pixels_per_point;
                let max_x = rect.max.x * pixels_per_point;
                let max_y = rect.max.y * pixels_per_point;
                position.x >= min_x as f64
                    && position.x <= max_x as f64
                    && position.y >= min_y as f64
                    && position.y <= max_y as f64
            })
        };

        match event {
            WindowEvent::CursorMoved {
                device_id,
                position,
                ..
            } => {
                if !inside(*position) && !preview {
                    return;
                }
                let Some(rect) = viewport else { return };
                engine.handle_window_event(WindowEvent::CursorMoved {
                    device_id: *device_id,
                    position: to_scene(*position, rect),
                });
            }
            WindowEvent::CursorLeft { .. } => {
                engine.handle_window_event(event.clone());
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => {
                let cursor_inside = self
                    .app
                    .viewport_rect
                    .zip(self.egui_ctx.pointer_latest_pos())
                    .is_some_and(|(rect, position)| rect.contains(position));
                if !cursor_inside && !preview {
                    return;
                }
                engine.handle_window_event(event.clone());
            }
            WindowEvent::Focused(_) => {
                // El foco debe llegar siempre al motor: de él depende liberar el cursor.
                engine.handle_window_event(event.clone());
            }
            WindowEvent::KeyboardInput { .. }
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::Ime(_) => {
                // Tecla de menú del motor con precedencia del editor (modal,
                // texto enfocado, edición HUD, atajo): egui ya la procesó y
                // al motor no llega. Sin precedencia ni se llega aquí: en
                // `window_event` se interceptó antes de alimentar egui.
                if block_play_menu_key {
                    return;
                }
                // ESC ya no sale del play (solo F2): es el toggle del menú UI
                // del juego, así que en play SIN edición HUD se reenvía siempre
                // (el motor abre si está cerrado y cierra si está abierto). Con
                // edición HUD activa, el ESC es del editor (dibujo → anidados →
                // texto → salir de edición) y no llega al motor como toggle.
                // egui recibió el evento antes (on_window_event), así que
                // modales y texto conservan su ESC.
                let escape_in_play = preview
                    && matches!(
                        event,
                        WindowEvent::KeyboardInput { event: key_event, .. }
                            if key_event.physical_key
                                == winit::keyboard::PhysicalKey::Code(
                                    winit::keyboard::KeyCode::Escape,
                                )
                    );
                if escape_in_play && crate::editor::hud_editor::hud_edit_active(&self.app) {
                    return;
                }
                if self.egui_ctx.egui_wants_keyboard_input() && !escape_in_play {
                    return;
                }
                engine.handle_window_event(event.clone());
            }
            _ => {}
        }

        let _ = egui_consumed;
    }

    fn device_motion(&mut self, delta_x: f64, delta_y: f64) {
        if let Some(engine) = self.engine.as_mut() {
            engine.handle_device_motion(delta_x as f32, delta_y as f32);
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) -> Result<(), String> {
        self.gpu.resize(size)
    }

    /// Minimizada, ocluida o 0×0: no se presenta (ver `main_can_present`).
    fn can_present(&self) -> bool {
        main_can_present(
            self.occluded,
            self.window.is_minimized().unwrap_or(false),
            self.window.inner_size(),
        )
    }

    /// ¿Hay alguna ventana aux abierta que deba seguir repintando aunque la
    /// principal esté minimizada (su loop la mantiene a 30 FPS)?
    fn has_aux_window(&self) -> bool {
        #[cfg(feature = "profiling")]
        {
            self.modal_window.is_some()
                || self.model_picker_window.is_some()
                || self.texture_progress_window.is_some()
                || self.tooltip_window.is_some()
                || self.terraform_window.is_some()
                || self.element_config_window.is_some()
                || self.profiler_window.is_some()
        }
        #[cfg(not(feature = "profiling"))]
        {
            self.modal_window.is_some()
                || self.model_picker_window.is_some()
                || self.texture_progress_window.is_some()
                || self.tooltip_window.is_some()
                || self.terraform_window.is_some()
                || self.element_config_window.is_some()
        }
    }

    fn render(&mut self) -> Result<(), String> {
        if self.paused || !self.can_present() {
            return Ok(());
        }
        let EditorWindow {
            engine,
            gpu,
            egui_ctx,
            egui_state,
            app,
            paused: _,
            occluded: _,
            modal_window: _,
            model_picker_window: _,
            texture_progress_window: _,
            tooltip_window: _,
            terraform_window: _,
            #[cfg(feature = "profiling")]
                profiler_window: _,
            element_config_window: _,
            particle_placement_active: _,
            play_ui_menu_open: _,
            window,
        } = self;

        // Puffin is off by default: sync capturing with the toggle and
        // flush the previous frame's scopes once per rendered frame.
        #[cfg(feature = "profiling")]
        {
            puffin::set_scopes_on(app.show_profiling);
            if app.show_profiling {
                puffin::GlobalProfiler::lock().new_frame();
            }
        }

        if let Some(engine) = engine.as_mut() {
            // Los comandos de la UI se aplican siempre, incluso pausado, para que
            // los botones sigan respondiendo (play, debug, guardar, etc.).
            let mut pending: Vec<Value> = app.pending_engine.borrow_mut().drain(..).collect();
            crate::editor::blueprint_inheritance::process_commands(app, &mut pending);
            let inherited = std::mem::take(&mut app.blueprint_sync_commands);
            for command in inherited.into_iter().chain(pending) {
                engine.handle_command(&command);
            }

            {
                crate::editor_profile_scope!("editor/tick");
                engine.tick();
                engine.frame_update();
            }
            // Métricas en caliente: se leen del motor cada frame, no del evento
            // `debug_metrics` (1 Hz). CPU sigue viniendo de ese evento porque
            // muestrearlo con sysinfo en cada frame es demasiado costoso.
            if let Some((fps, frame_ms, draws, bodies, gpu_percent, water)) =
                engine.live_frame_metrics()
            {
                let metrics = app
                    .metrics
                    .get_or_insert_with(crate::editor::app::DebugMetrics::default);
                metrics.fps = fps;
                metrics.frame_time_ms = frame_ms;
                metrics.draw_calls = u64::from(draws);
                metrics.physics_bodies = u64::from(bodies);
                if gpu_percent.is_some() {
                    metrics.gpu_percent = gpu_percent;
                }
                // B9: copia barata por frame (campos, sin muestreo). `None`
                // (2D o sin celdas) deja los contadores a 0 y el overlay oculta
                // la fila.
                let water = water.unwrap_or_default();
                metrics.water_steps = water.steps;
                metrics.water_cells = water.cells as u64;
                metrics.water_mesh_vertices = water.mesh_vertices as u64;
                metrics.water_mesh_indices = water.mesh_indices as u64;
            }
            // Posición de cámara en caliente para la píldora del viewport: se
            // lee tras tick/frame_update (mismo frame que el render), como las
            // métricas, para que siga a la órbita/pan/zoom sin lag de eventos.
            app.camera_position = engine.live_camera_position();
        }

        // Rect del frame anterior como fallback: el layout de egui se conoce al
        // terminar de construir la UI, y el build de este mismo frame devuelve
        // el rect vigente (el que la escena usa para componer el HUD); este solo
        // cubre un build que no haya dejado rect.
        let viewport = app.viewport_rect;
        // `about_to_wait` es el único que marca el siguiente frame: pedir otro redraw aquí
        // saltaba el `WaitUntil` y el loop corría a la frecuencia del monitor (200 Hz).
        {
            crate::editor_profile_scope!("editor/render");
            // Cursor de resize sobre las esquinas del HUD en edición (solo
            // dentro del viewport; fuera manda el cursor normal de egui).
            let hud_resize_cursor = engine.as_ref().and_then(|e| e.hud_resize_cursor());
            let _ = gpu.render(
                window.as_ref(),
                egui_ctx,
                egui_state,
                |ui| {
                    if let Some(icon) = hud_resize_cursor
                        && ui.ctx().pointer_latest_pos().is_some_and(|pos| {
                            app.viewport_rect.is_some_and(|rect| rect.contains(pos))
                        })
                    {
                        ui.ctx().set_cursor_icon(icon);
                    }
                    app.ui(ui);
                    // Rect que ESTE layout dejó en el CentralPanel: la escena
                    // lo usa en este mismo frame (nunca el del anterior), así el
                    // HUD se recompone al instante ante cambios de rect sin
                    // resize (sidebars, consola) o durante un resize continuo.
                    app.viewport_rect
                },
                engine.as_mut(),
                viewport,
            )?;
        }
        Ok(())
    }

    /// El editor de emisores es una modal egui dentro de la ventana principal;
    /// aquí solo se sincroniza el tool de colocación del ghost en el viewport.
    fn sync_particle_window(&mut self, _event_loop: &ActiveEventLoop) {
        // El ghost aparece SOLO después de cerrar la modal, cuando el borrador
        // confirmado espera la posición en el mundo.
        let wants_ghost = self.app.right_sidebar.particles.pending_placement.is_some();
        if wants_ghost != self.particle_placement_active && self.app.cli.context.is_3d() {
            let tool = if wants_ghost {
                "place_particle_emitter"
            } else {
                ""
            };
            self.app.send_engine(serde_json::json!({
                "cmd": "set_active_tool",
                "tool": tool,
            }));
            self.app.placement_hint = if wants_ghost {
                Some(
                    crate::editor::i18n::tr(
                        self.app.cli.locale,
                        "Move the cursor and click in the world to place the emitter",
                    )
                    .to_string(),
                )
            } else {
                None
            };
            self.particle_placement_active = wants_ghost;
        }
    }

    /// Mantiene abierta la ventana aparte del selector «Reemplazar modelo».
    /// Se crea después del inspector (ambas `AlwaysOnTop`), de modo que queda
    /// por encima sin ocultar la ventana de propiedades.
    fn sync_model_picker_window(&mut self, event_loop: &ActiveEventLoop) {
        let wants = self.app.entity_properties.model_picker.is_some();
        if wants == self.model_picker_window.is_some() {
            return;
        }
        if !wants {
            self.model_picker_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = tr(locale, "Replace model").to_string();
        // Centrado sobre el inspector (si está abierto) o sobre el editor.
        let parent = self
            .modal_window
            .as_ref()
            .map(|modal| modal.window())
            .unwrap_or(self.window.as_ref());
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            parent,
            app_window_icon(),
            NativeModal::ModelPicker,
            title,
        ) {
            Ok(window) => self.model_picker_window = Some(window),
            Err(error) => {
                log::error!("[editor] ventana de selector de modelos: {error}");
                self.app.entity_properties.model_picker = None;
                // No se pudo abrir: restaura el inspector como en una cancelación.
                if self.app.entity_properties.reopen_after_model_picker {
                    self.app.entity_properties.reopen_after_model_picker = false;
                    self.app.entity_properties.open = true;
                }
            }
        }
    }

    /// Mantiene abierta la modal pequeña de progreso del pack de texturas
    /// (slot auxiliar: coexiste con la ventana principal del plugin y no
    /// pisa la cadena principal donde vive la revisión al terminar).
    fn sync_texture_progress_window(&mut self, event_loop: &ActiveEventLoop) {
        let wants = self.app.texture_upscale.progress_open;
        if wants == self.texture_progress_window.is_some() {
            // El idioma puede cambiar con la ventana abierta: refresca el título.
            if let Some(window) = self.texture_progress_window.as_mut()
                && window.locale() != self.app.cli.locale
            {
                let title = Self::modal_title(NativeModal::TextureUpscaleProgress, &self.app);
                window.set_locale(self.app.cli.locale, title);
            }
            return;
        }
        if !wants {
            self.texture_progress_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = Self::modal_title(NativeModal::TextureUpscaleProgress, &self.app);
        let parent = self
            .modal_window
            .as_ref()
            .map(|modal| modal.window())
            .unwrap_or(self.window.as_ref());
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            parent,
            app_window_icon(),
            NativeModal::TextureUpscaleProgress,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(locale, title);
                self.texture_progress_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana de progreso de texturas: {error}");
                self.app.texture_upscale.progress_open = false;
            }
        }
    }

    /// Mantiene abierta la ventana nativa del selector de forma de
    /// terraformación (auxiliar y coexistente, como el selector de modelos).
    fn sync_terraform_window(&mut self, event_loop: &ActiveEventLoop) {
        let wants = self.app.left_sidebar.terraform_picker_open;
        if wants == self.terraform_window.is_some() {
            return;
        }
        if !wants {
            self.terraform_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = tr(locale, "Terraforming tool").to_string();
        let parent = self.window.as_ref();
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            parent,
            app_window_icon(),
            NativeModal::TerraformShape,
            title,
        ) {
            Ok(window) => self.terraform_window = Some(window),
            Err(error) => {
                log::error!("[editor] ventana de forma de terraformación: {error}");
                self.app.left_sidebar.terraform_picker_open = false;
            }
        }
    }

    /// Mantiene abierta la ventana nativa del panel de profiling de puffin.
    /// Es auxiliar y coexistente (como el selector de modelos): no entra en la
    /// cadena exclusiva de `modal_window`. Apagar el toggle la destruye; la X
    /// apaga el toggle (`handle_profiler_window_event`).
    #[cfg(feature = "profiling")]
    fn sync_profiler_window(&mut self, event_loop: &ActiveEventLoop) {
        let wants = self.app.show_profiling;
        if wants == self.profiler_window.is_some() {
            // El idioma puede cambiar con la ventana abierta: refresca el título.
            if let Some(window) = self.profiler_window.as_mut()
                && window.locale() != self.app.cli.locale
            {
                let title = Self::modal_title(NativeModal::Profiler, &self.app);
                window.set_locale(self.app.cli.locale, title);
            }
            return;
        }
        if !wants {
            self.profiler_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = Self::modal_title(NativeModal::Profiler, &self.app);
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            self.window.as_ref(),
            app_window_icon(),
            NativeModal::Profiler,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(locale, title);
                self.profiler_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana del profiler: {error}");
                self.app.show_profiling = false;
            }
        }
    }

    /// Mantiene abierta la ventana nativa de config del elemento HUD en
    /// miniatura. Es otro slot coexistente (como el selector/profiler): vive
    /// mientras `mini_element.is_some()` y sin play, TAMBIÉN con la modal
    /// grande abierta; cambiar de elemento cambia título/contenido sin
    /// duplicar ventanas. La posición inicial es la esquina superior
    /// izquierda del viewport (pantalla física: origen de la ventana padre
    /// + rect del CentralPanel × escala), calculada solo al crearla.
    fn sync_element_config_window(&mut self, event_loop: &ActiveEventLoop) {
        // La resolución del alta vive AQUÍ (por frame), no dentro de la
        // ventana: si viviera en su contenido, la ventana nunca se crearía
        // porque `wants` exige `mini_element` ya fijado.
        crate::editor::hud_editor::resolve_creation(&mut self.app);
        let wants = self.app.hud_editor.mini_element.is_some() && !self.app.preview_playing;
        if wants {
            if let Some(window) = self.element_config_window.as_mut() {
                let title = Self::modal_title(NativeModal::ElementConfig, &self.app);
                if window.locale() != self.app.cli.locale || window.title_needs_refresh(&title) {
                    window.set_locale(self.app.cli.locale, title);
                }
                return;
            }
        } else {
            self.element_config_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = Self::modal_title(NativeModal::ElementConfig, &self.app);
        let position = self.element_config_initial_position();
        match ModalWindow::open_at(
            event_loop,
            self.gpu.shared_gpu(),
            self.window.as_ref(),
            app_window_icon(),
            NativeModal::ElementConfig,
            title.clone(),
            position,
        ) {
            Ok(mut window) => {
                window.set_locale(locale, title);
                self.element_config_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana de config de elemento HUD: {error}");
                self.app.hud_editor.mini_element = None;
            }
        }
    }

    /// Esquina superior izquierda del viewport en píxeles de pantalla:
    /// posición exterior de la ventana padre + `viewport_rect` (puntos
    /// egui relativos al interior) × escala, más 12 px lógicos de margen.
    fn element_config_initial_position(&self) -> Option<winit::dpi::PhysicalPosition<i32>> {
        let parent = self.window.inner_position().ok()?;
        let viewport = self.app.viewport_rect?;
        let scale = self.window.scale_factor();
        let margin = 12.0 * scale;
        Some(winit::dpi::PhysicalPosition::new(
            parent.x + (viewport.min.x as f64 * scale + margin) as i32,
            parent.y + (viewport.min.y as f64 * scale + margin) as i32,
        ))
    }

    /// Título de una modal, calculado desde el app para poder refrescarlo
    /// también cuando cambia el idioma con la ventana ya abierta.
    fn modal_title(kind: NativeModal, app: &EditorApp) -> String {
        let locale = app.cli.locale;
        match kind {
            NativeModal::RemoveAsset => tr(locale, "Delete asset").to_string(),
            NativeModal::ExitConfirm => tr(locale, "Exit RAI-ENGINE").to_string(),
            NativeModal::DeleteScene => {
                let draft = app
                    .left_sidebar
                    .pending_delete_scene
                    .as_ref()
                    .map(|draft| (draft.name.as_str(), draft.blocked));
                match draft {
                    Some((name, true)) => format!("{} {name}", tr(locale, "Cannot delete")),
                    Some((name, false)) => {
                        format!("{} {name}", tr(locale, "Delete"))
                    }
                    None => tr(locale, "Delete scene").to_string(),
                }
            }
            NativeModal::CreateScene => tr(locale, "Create new scene").to_string(),
            NativeModal::DeleteUiScreen => tr(locale, "Confirm deletion").to_string(),
            NativeModal::CreateUiScreen => tr(locale, "New UI screen").to_string(),
            NativeModal::RenameUiScreen => tr(locale, "Rename UI menu").to_string(),
            NativeModal::ControlBindings => {
                if app.control_bindings.mode
                    == crate::editor::control_bindings::ControlDeviceMode::Gamepad
                {
                    tr(locale, "Controls: Gamepads").to_string()
                } else {
                    tr(locale, "Controls: Keyboard + Mouse").to_string()
                }
            }
            NativeModal::WorldGen => tr(locale, "World Generator").to_string(),
            NativeModal::WorldGenBiomeTexturePreview => {
                let name = app
                    .worldgen
                    .biome_texture_preview
                    .map(|index| {
                        crate::editor::ui::worldgen_modal::biome_texture_name_for_host(
                            index, locale,
                        )
                    })
                    .unwrap_or_else(|| tr(locale, "Texture preview").to_string());
                format!("{}: {name}", tr(locale, "Texture preview"))
            }
            NativeModal::Plugins => tr(locale, "Plugins").to_string(),
            NativeModal::BuildGame => tr(locale, "Build game").to_string(),
            NativeModal::TextureUpscale => tr(locale, "Texture Upscale").to_string(),
            NativeModal::TextureUpscaleReview => tr(locale, "Texture finished").to_string(),
            NativeModal::TextureUpscaleProgress => {
                tr(locale, "Texture improvement progress").to_string()
            }
            NativeModal::HudEditor => {
                let name = app.hud_editor.name_draft.clone();
                let title = if app.hud_editor.scope == "menu" {
                    tr(locale, "Edit UI")
                } else {
                    tr(locale, "Edit HUD")
                };
                format!("{title}: {name}")
            }
            NativeModal::QuickBuild => tr(locale, "Construction").to_string(),
            NativeModal::ModelLibrary => tr(locale, "Models").to_string(),
            NativeModal::CreateEntity => tr(locale, "Create entity").to_string(),
            NativeModal::ModelSplit => tr(locale, "Import model variants").to_string(),
            NativeModal::EntityProperties => tr(locale, "Entity properties").to_string(),
            NativeModal::ModelPicker => tr(locale, "Replace model").to_string(),
            NativeModal::TerraformShape => tr(locale, "Terraforming tool").to_string(),
            NativeModal::PluginUi => {
                if !app.plugin_ui_modal.title.is_empty() {
                    app.plugin_ui_modal.title.clone()
                } else if !app.plugin_ui_modal.plugin_name.is_empty() {
                    app.plugin_ui_modal.plugin_name.clone()
                } else {
                    app.plugin_ui_modal.plugin_id.clone()
                }
            }
            NativeModal::Profiler => tr(locale, "Profiler").to_string(),
            NativeModal::ElementConfig => {
                match app.hud_editor.mini_element.and_then(|(kind, id)| {
                    app.hud_elements
                        .items
                        .iter()
                        .find(|e| e.kind == kind && e.id == id)
                }) {
                    Some(element) => {
                        let label = crate::editor::ui::hud_editor_modal::element_mini_title(
                            element, locale,
                        );
                        format!("{}: {}", tr(locale, "Edit HUD"), label)
                    }
                    None => tr(locale, "Edit HUD").to_string(),
                }
            }
            NativeModal::ConvertToBlueprint => tr(locale, "Convert to Blueprint").to_string(),
            NativeModal::AnimationSend => tr(locale, "Send to another character").to_string(),
            NativeModal::InteractionTooltip => tr(locale, "Interaction tooltip").to_string(),
            NativeModal::TooltipScriptEditor => tr(locale, "Edit tooltip script").to_string(),
            NativeModal::RemoveTooltipScript => tr(locale, "Remove script").to_string(),
            NativeModal::SocketConfig => tr(locale, "Socket configuration").to_string(),
            NativeModal::SceneScript => {
                let scene_id = app
                    .left_sidebar
                    .scene_script_open
                    .unwrap_or(app.scenes.active_scene_id);
                format!(
                    "{}: {}",
                    tr(locale, "Scene script"),
                    app.scenes.name_for(scene_id)
                )
            }
            NativeModal::UiScreenScript => {
                let name = app
                    .left_sidebar
                    .ui_screen_script
                    .as_ref()
                    .map(|draft| draft.name.as_str())
                    .unwrap_or("");
                format!("{}: {name}", tr(locale, "UI script"))
            }
            NativeModal::SceneVisualScript => {
                if app.visual_script.context == crate::editor::visual_script::GraphContext::Entity {
                    format!(
                        "{}: {}",
                        tr(locale, "Entity logic"),
                        app.visual_script.entity_name
                    )
                } else {
                    format!(
                        "{}: {}",
                        tr(locale, "Scene logic"),
                        app.visual_script.scene_name
                    )
                }
            }
        }
    }

    /// Mantiene abierta la ventana del editor de tooltip, coexistente con el
    /// inspector de entidad (slot propio, como el selector de modelos): la
    /// cadena definición → script → grafo vive aquí y nunca sustituye a la
    /// ventana principal, así que la de entidad no se cierra ni se recrea.
    fn sync_tooltip_window(&mut self, event_loop: &ActiveEventLoop) {
        let wanted = tooltip_slot_kind(
            self.app.left_sidebar.tooltip_modal_open,
            self.app.left_sidebar.tooltip_script_editor.is_some(),
            self.app.left_sidebar.pending_remove_tooltip_script,
            self.app.visual_script.open,
        );
        if wanted == self.tooltip_window.as_ref().map(ModalWindow::kind) {
            if let (Some(kind), Some(modal)) = (wanted, self.tooltip_window.as_mut())
                && modal.locale() != self.app.cli.locale
            {
                let title = Self::modal_title(kind, &self.app);
                modal.set_locale(self.app.cli.locale, title);
            }
            return;
        }
        self.tooltip_window = None;
        let Some(kind) = wanted else {
            return;
        };
        let title = Self::modal_title(kind, &self.app);
        // Padre = ventana del editor, NO el inspector: `parent_outer` alimenta
        // los topes del 90 % de `fit_to_content`, y la ventana de entidad en
        // vistas cortas (Tooltips) es baja — con ella de padre, el editor de
        // tooltip quedaba topado a ~340 px y el formulario, cortado.
        let parent = self.window.as_ref();
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            parent,
            app_window_icon(),
            kind,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(self.app.cli.locale, title);
                self.tooltip_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana de tooltip: {error}");
                match kind {
                    NativeModal::InteractionTooltip => {
                        self.app.left_sidebar.tooltip_modal_open = false;
                        self.app.left_sidebar.tooltip_draft = Default::default();
                    }
                    NativeModal::TooltipScriptEditor => {
                        self.app.left_sidebar.tooltip_script_editor = None;
                    }
                    NativeModal::RemoveTooltipScript => {
                        self.app.left_sidebar.pending_remove_tooltip_script = false;
                    }
                    NativeModal::SceneVisualScript => {
                        self.app.visual_script.open = false;
                    }
                    _ => {}
                }
            }
        }
    }

    /// Abre/cierra la ventana modal externa según el estado pedido por las modales.
    fn sync_modal_window(&mut self, event_loop: &ActiveEventLoop) {
        let wanted = if self.app.exit_confirm_open {
            Some(NativeModal::ExitConfirm)
        } else if self.app.left_sidebar.pending_remove_asset.is_some() {
            Some(NativeModal::RemoveAsset)
        } else if self.app.left_sidebar.pending_delete_scene.is_some() {
            Some(NativeModal::DeleteScene)
        } else if self.app.left_sidebar.pending_create_scene.is_some() {
            Some(NativeModal::CreateScene)
        } else if self.app.left_sidebar.pending_delete_ui_screen.is_some() {
            Some(NativeModal::DeleteUiScreen)
        } else if self.app.left_sidebar.pending_create_ui_screen.is_some() {
            Some(NativeModal::CreateUiScreen)
        } else if self.app.left_sidebar.pending_rename_ui_screen.is_some() {
            Some(NativeModal::RenameUiScreen)
        } else if self.app.control_bindings.open {
            Some(NativeModal::ControlBindings)
        } else if self.app.texture_upscale.review_open {
            // Independent review of a finished job: it interrupts the main
            // plugin window (which stays open underneath in app state).
            Some(NativeModal::TextureUpscaleReview)
        } else if self.app.worldgen.biome_texture_preview.is_some() {
            Some(NativeModal::WorldGenBiomeTexturePreview)
        } else if self.app.worldgen.open {
            Some(NativeModal::WorldGen)
        } else if self.app.plugin_ui_modal.open {
            Some(NativeModal::PluginUi)
        } else if self.app.plugins_modal.open {
            Some(NativeModal::Plugins)
        } else if self.app.build_modal_open {
            Some(NativeModal::BuildGame)
        } else if self.app.texture_upscale.open {
            Some(NativeModal::TextureUpscale)
        } else if self.app.hud_editor.open {
            Some(NativeModal::HudEditor)
        } else if self.app.left_sidebar.quick_build_open {
            Some(NativeModal::QuickBuild)
        } else if self.app.model_split.open {
            Some(NativeModal::ModelSplit)
        } else if self.app.left_sidebar.model_library_open {
            // Lower priority than the split modal: importing a multi-variant
            // file opens it over the library, which comes back when it closes.
            Some(NativeModal::ModelLibrary)
        } else if self.app.left_sidebar.create_entity_open {
            Some(NativeModal::CreateEntity)
        } else if self.app.entity_properties.animation_send.is_some() {
            Some(NativeModal::AnimationSend)
        } else if self.app.entity_properties.convert_blueprint.is_some() {
            Some(NativeModal::ConvertToBlueprint)
        } else if self.app.entity_properties.open {
            Some(NativeModal::EntityProperties)
        } else if self.app.socket_config.open {
            Some(NativeModal::SocketConfig)
        } else if self.app.left_sidebar.ui_screen_script.is_some() {
            Some(NativeModal::UiScreenScript)
        } else if self.app.left_sidebar.scene_script_open.is_some() {
            Some(NativeModal::SceneScript)
        } else if self.app.visual_script.open && !self.app.left_sidebar.tooltip_modal_open {
            // Con el editor de tooltip abierto, su grafo vive en el slot
            // coexistente; aquí solo el grafo de entidad/programación.
            Some(NativeModal::SceneVisualScript)
        } else {
            None
        };
        if wanted == self.modal_window.as_ref().map(ModalWindow::kind) {
            // El idioma puede cambiar desde el sidebar con la modal abierta:
            // refresca el título (se calculó al crear la ventana) y repinta.
            if let (Some(kind), Some(modal)) = (wanted, self.modal_window.as_mut())
                && modal.locale() != self.app.cli.locale
            {
                let title = Self::modal_title(kind, &self.app);
                modal.set_locale(self.app.cli.locale, title);
            }
            return;
        }
        // La biblioteca de modelos (y «Crear entidad», que comparte su caché)
        // sube sus miniaturas al contexto egui de esta ventana: al cerrarla
        // (o sustituirla por otra modal) los handles dejan de ser válidos y se
        // sueltan antes de destruir el contexto.
        if matches!(
            self.modal_window.as_ref().map(ModalWindow::kind),
            Some(NativeModal::ModelLibrary)
                | Some(NativeModal::CreateEntity)
                | Some(NativeModal::AnimationSend)
        ) {
            self.app.model_thumbnails.clear_textures();
        }
        if matches!(
            self.modal_window.as_ref().map(ModalWindow::kind),
            Some(NativeModal::TextureUpscaleReview)
        ) {
            self.app.texture_upscale.clear_review_textures();
        }
        self.modal_window = None;
        let Some(kind) = wanted else {
            return;
        };
        let title = Self::modal_title(kind, &self.app);
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            self.window.as_ref(),
            app_window_icon(),
            kind,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(self.app.cli.locale, title);
                self.modal_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana modal: {error}");
                // Evita reintentar indefinidamente: la acción se cancela.
                match kind {
                    NativeModal::ExitConfirm => {
                        self.app.exit_confirm_open = false;
                        self.app.pending_exit_action = Some(ExitAction::Cancel);
                    }
                    NativeModal::RemoveAsset => {
                        self.app.left_sidebar.pending_remove_asset = None;
                    }
                    NativeModal::DeleteScene => {
                        self.app.left_sidebar.pending_delete_scene = None;
                    }
                    NativeModal::CreateScene => {
                        self.app.left_sidebar.pending_create_scene = None;
                    }
                    NativeModal::DeleteUiScreen => {
                        self.app.left_sidebar.pending_delete_ui_screen = None;
                    }
                    NativeModal::CreateUiScreen => {
                        self.app.left_sidebar.pending_create_ui_screen = None;
                    }
                    NativeModal::RenameUiScreen => {
                        self.app.left_sidebar.pending_rename_ui_screen = None;
                    }
                    NativeModal::ControlBindings => {
                        self.app.control_bindings.open = false;
                        self.app.control_bindings.editor = None;
                    }
                    NativeModal::WorldGen => {
                        self.app.worldgen.open = false;
                    }
                    NativeModal::WorldGenBiomeTexturePreview => {
                        self.app.worldgen.biome_texture_preview = None;
                    }
                    NativeModal::PluginUi => {
                        self.app.plugin_ui_modal.close();
                    }
                    NativeModal::Plugins => {
                        self.app.plugins_modal.open = false;
                    }
                    NativeModal::BuildGame => {
                        self.app.build_modal_open = false;
                    }
                    NativeModal::TextureUpscale => {
                        self.app.texture_upscale.open = false;
                    }
                    NativeModal::TextureUpscaleReview => {
                        self.app.texture_upscale.review_open = false;
                        self.app.texture_upscale.clear_review_textures();
                    }
                    NativeModal::TextureUpscaleProgress => {
                        self.app.texture_upscale.progress_open = false;
                    }
                    NativeModal::HudEditor => {
                        // La X de la grande solo la oculta: la edición HUD
                        // continúa (salida solo por ESC).
                        crate::editor::hud_editor::close_window(&mut self.app);
                    }
                    NativeModal::QuickBuild => {
                        self.app.left_sidebar.quick_build_open = false;
                    }
                    NativeModal::ModelLibrary => {
                        self.app.left_sidebar.model_library_open = false;
                    }
                    NativeModal::CreateEntity => {
                        self.app.left_sidebar.create_entity_open = false;
                        self.app.model_thumbnails.clear_textures();
                    }
                    NativeModal::ModelSplit => {
                        self.app.cancel_model_split();
                    }
                    NativeModal::EntityProperties => {
                        self.app.entity_properties.open = false;
                        self.app.entity_properties.model_picker = None;
                        self.app.entity_properties.reopen_after_model_picker = false;
                    }
                    NativeModal::ModelPicker => {
                        self.app.entity_properties.model_picker = None;
                    }
                    NativeModal::TerraformShape => {
                        self.app.left_sidebar.terraform_picker_open = false;
                    }
                    NativeModal::ConvertToBlueprint => {
                        // La conversión se cancela y se vuelve al inspector.
                        self.app.entity_properties.convert_blueprint = None;
                        self.app.entity_properties.open = true;
                    }
                    NativeModal::AnimationSend => {
                        // No se pudo abrir: el envío se cancela y se vuelve
                        // al inspector sin cambios.
                        self.app.entity_properties.animation_send = None;
                        self.app.entity_properties.open = true;
                    }
                    NativeModal::TooltipScriptEditor => {
                        self.app.left_sidebar.tooltip_script_editor = None;
                    }
                    NativeModal::RemoveTooltipScript => {
                        self.app.left_sidebar.pending_remove_tooltip_script = false;
                    }
                    NativeModal::InteractionTooltip => {
                        // Vive en el slot coexistente; este brazo es defensivo.
                        self.app.left_sidebar.tooltip_modal_open = false;
                        self.app.left_sidebar.tooltip_draft = Default::default();
                    }
                    NativeModal::SocketConfig => {
                        self.app.socket_config.open = false;
                    }
                    NativeModal::SceneScript => {
                        self.app.left_sidebar.scene_script_open = None;
                        self.app.left_sidebar.scene_script_source = None;
                    }
                    NativeModal::UiScreenScript => {
                        if let Some(draft) = self.app.left_sidebar.ui_screen_script.take()
                            && draft.element_id.is_some()
                        {
                            crate::editor::hud_editor::begin_edit(
                                &mut self.app,
                                &draft.scope,
                                &draft.id,
                            );
                        }
                    }
                    NativeModal::SceneVisualScript => {
                        self.app.visual_script.open = false;
                        self.app.visual_script.loaded = false;
                    }
                    NativeModal::Profiler => {
                        #[cfg(feature = "profiling")]
                        {
                            self.app.show_profiling = false;
                        }
                    }
                    // Slot coexistente: nunca entra en la cadena principal;
                    // si llegara, equivale a cerrar la mini sin más.
                    NativeModal::ElementConfig => {
                        self.app.hud_editor.mini_element = None;
                    }
                }
            }
        }
    }
}

struct EditorApplication {
    cli: Cli,
    proxy: EventLoopProxy<UserEvent>,
    editor: Option<EditorWindow>,
    next_frame_at: Instant,
    /// Próximo present de modal / model picker (`AUX_WINDOW_FPS`).
    next_aux_frame_at: Instant,
    target_fps: u64,
    /// Tras guardar desde la modal de salida, cerrar el editor.
    exit_after_save: bool,
    /// Hay una confirmación de salida abierta.
    exit_request_pending: bool,
    /// Logs recibidos antes de que exista la ventana (arranque del editor).
    pending_logs: Vec<LogEvent>,
}

impl Drop for EditorApplication {
    fn drop(&mut self) {
        if let Some(dir) = self.cli.temp_extract_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn monitor_refresh_hz(window: &Window) -> u32 {
    window
        .current_monitor()
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .map(|millihertz| ((millihertz as f64 / 1000.0).round() as u32).max(1))
        .unwrap_or(60)
}

fn max_monitor_refresh_hz(window: &Window) -> u32 {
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

impl EditorApplication {
    fn request_editor_redraw(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(editor) = self.editor.as_mut() {
            editor.sync_particle_window(event_loop);
            editor.sync_modal_window(event_loop);
            editor.sync_model_picker_window(event_loop);
            editor.sync_texture_progress_window(event_loop);
            editor.sync_tooltip_window(event_loop);
            editor.sync_terraform_window(event_loop);
            editor.sync_element_config_window(event_loop);
            #[cfg(feature = "profiling")]
            editor.sync_profiler_window(event_loop);
            if editor.can_present() {
                editor.window.request_redraw();
            }
            #[cfg(feature = "profiling")]
            let has_aux = editor.modal_window.is_some()
                || editor.model_picker_window.is_some()
                || editor.texture_progress_window.is_some()
                || editor.tooltip_window.is_some()
                || editor.terraform_window.is_some()
                || editor.element_config_window.is_some()
                || editor.profiler_window.is_some();
            #[cfg(not(feature = "profiling"))]
            let has_aux = editor.modal_window.is_some()
                || editor.model_picker_window.is_some()
                || editor.texture_progress_window.is_some()
                || editor.tooltip_window.is_some()
                || editor.terraform_window.is_some()
                || editor.element_config_window.is_some();
            if has_aux {
                let now = Instant::now();
                if now >= self.next_aux_frame_at {
                    self.next_aux_frame_at =
                        now + Duration::from_nanos(1_000_000_000 / AUX_WINDOW_FPS);
                    if let Some(modal) = editor.modal_window.as_ref() {
                        modal.request_redraw();
                    }
                    if let Some(picker) = editor.model_picker_window.as_ref() {
                        picker.request_redraw();
                    }
                    if let Some(progress) = editor.texture_progress_window.as_ref() {
                        progress.request_redraw();
                    }
                    if let Some(tooltip) = editor.tooltip_window.as_ref() {
                        tooltip.request_redraw();
                    }
                    if let Some(terraform) = editor.terraform_window.as_ref() {
                        terraform.request_redraw();
                    }
                    if let Some(config) = editor.element_config_window.as_ref() {
                        config.request_redraw();
                    }
                    #[cfg(feature = "profiling")]
                    if let Some(profiler) = editor.profiler_window.as_ref() {
                        profiler.request_redraw();
                    }
                }
            }
        }
    }

    fn send_engine(&mut self, command: Value) {
        // Motor in-process: si ya está cargado se despacha ya; si no, se encola para
        // el primer frame tras `attach_engine`.
        if let Some(editor) = self.editor.as_mut() {
            if editor.engine.is_some() {
                editor.handle_engine_command(&command);
            } else {
                editor.app.send_engine(command);
            }
        }
    }

    /// Aplica la acción de salida de la modal nativa o del puente de mensajes.
    /// Devuelve `true` si el host debe terminar el proceso ahora.
    fn apply_exit_action(&mut self, action: ExitAction) -> bool {
        self.exit_request_pending = false;
        match action {
            ExitAction::Cancel => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.exit_confirm_open = false;
                    editor.paused = false;
                    editor.window.request_redraw();
                }
                false
            }
            ExitAction::Save => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.exit_confirm_open = false;
                    editor.paused = false;
                    if editor.app.can_save() {
                        if editor.app.begin_save(false).is_some() {
                            self.exit_after_save = true;
                        }
                    } else {
                        return true;
                    }
                    editor.window.request_redraw();
                }
                false
            }
            ExitAction::Discard => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.exit_confirm_open = false;
                }
                true
            }
        }
    }

    fn handle_message(&mut self, message: Value) -> bool {
        let kind = message.get("type").and_then(Value::as_str).unwrap_or("");

        match kind {
            "engine_command" => {
                if let Some(command) = message.get("command") {
                    if command.get("cmd").and_then(Value::as_str) == Some("set_autosave") {
                        let enabled = command
                            .get("enabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        if let Some(editor) = self.editor.as_mut() {
                            // El autosave lo ejecuta el editor Rust al recibir `autosave_tick`.
                            editor.app.auto_save_enabled = enabled && editor.app.has_saved_once;
                        }
                    }
                    if let Some(editor) = self.editor.as_mut() {
                        editor.app.apply_engine_command(command);
                    }
                    self.send_engine(command.clone());
                }
            }
            "viewport_bounds" => {
                // La geometría del motor la manda el editor.
            }
            "editor_state" => {
                if let Some(editor) = self.editor.as_mut() {
                    if let Some(enabled) = message.get("auto_save_enabled").and_then(Value::as_bool)
                    {
                        editor.app.auto_save_enabled = enabled;
                    }
                    if let Some(saved) = message.get("has_saved_once").and_then(Value::as_bool) {
                        editor.app.has_saved_once = saved;
                    }
                    if let Some(saving) = message.get("saving").and_then(Value::as_bool) {
                        editor.app.saving = saving;
                    }
                }
            }
            "save_request" => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.begin_save(false);
                }
            }
            "exit_cancelled" => {
                self.apply_exit_action(ExitAction::Cancel);
            }
            "exit_after_save" => return self.apply_exit_action(ExitAction::Save),
            "exit" => return self.apply_exit_action(ExitAction::Discard),
            _ => {}
        }

        false
    }

    /// Procesa eventos del motor que afectan al guardado y a los ajustes de mundo.
    fn handle_engine_save_event(&mut self, value: &Value) {
        match value.get("event").and_then(Value::as_str).unwrap_or("") {
            "save_snapshot_ready" => {
                let scene = value.get("scene").cloned().unwrap_or(Value::Null);
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.apply_world_snapshot(&scene);
                }
                self.start_save_write(scene);
            }
            "autosave_tick" => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.on_autosave_tick();
                }
            }
            "ready" => self.schedule_world_sync(),
            "editor_scene_switched" | "project_loaded_2d" | "project_loaded_3d" => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.request_world_sync();
                    editor.app.request_asset_sync();
                }
            }
            "editor_scenes_updated" => {
                let reason = value
                    .get("update_reason")
                    .and_then(Value::as_str)
                    .unwrap_or("sync");
                if matches!(reason, "boot" | "project_loaded" | "scene_deleted")
                    && let Some(editor) = self.editor.as_mut()
                {
                    editor.app.request_world_sync();
                }
            }
            _ => {}
        }
    }

    /// Pide un snapshot de mundo tras `ready` (deja aplicar la escena de arranque).
    fn schedule_world_sync(&self) {
        let proxy = self.proxy.clone();
        std::thread::Builder::new()
            .name("world-sync".into())
            .spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1200));
                let _ = proxy.send_event(UserEvent::WorldSync);
            })
            .ok();
    }

    /// Ensambla y escribe el `.save` en un hilo aparte.
    fn start_save_write(&mut self, engine_scene: Value) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some((save_path, mut state)) = editor.app.take_pending_save() else {
            return;
        };
        // Las pantallas UI las gestiona el editor nativo, no el snapshot de React.
        state.player_ui_screens = editor
            .app
            .ui_screens
            .player
            .iter()
            .map(|screen| {
                json!({
                    "id": screen.id,
                    "name": screen.name,
                    "active": screen.active,
                    "enabled": screen.enabled,
                    "script_rhai": screen.script_rhai,
                    "open_key": screen.open_key,
                })
            })
            .collect();
        state.menu_ui_screens = editor
            .app
            .ui_screens
            .menu
            .iter()
            .map(|screen| {
                json!({
                    "id": screen.id,
                    "name": screen.name,
                    "active": screen.active,
                    "enabled": screen.enabled,
                    "script_rhai": screen.script_rhai,
                    "open_key": screen.open_key,
                })
            })
            .collect();
        // Los scripts Rhai también viven en el editor desde su ventana nativa.
        for scene in state.scenes.iter_mut() {
            if let Some(id) = scene.get("id").and_then(Value::as_u64)
                && let Some(script) = editor.app.scene_scripts.get(&id)
            {
                scene["sceneScriptRhai"] = json!(script);
            }
        }
        // Blueprints y metadatos de entidad también los gestiona el editor.
        state.blueprints = editor.app.project_state.blueprints.clone();
        state.entity_meta = editor.app.project_state.entity_meta.clone();

        let project_type = editor.app.project_type_string(&state);
        let game_style = editor.app.game_style_string(&state);
        let extract_dir = editor.app.extract_dir.clone();
        editor.app.push_log("[Guardar] empaquetando .save…", false);
        let proxy = self.proxy.clone();

        let spawned = std::thread::Builder::new()
            .name("save-writer".into())
            .spawn(move || {
                let result = crate::editor::save::write_save(
                    &engine_scene,
                    &state,
                    &project_type,
                    &game_style,
                    &save_path,
                    extract_dir.as_deref(),
                );
                let _ = proxy.send_event(UserEvent::SaveFinished(result));
            });

        if let Err(error) = spawned {
            editor.app.complete_save(Err(format!(
                "no se pudo crear el hilo de guardado: {error}"
            )));
        }
    }

    /// Cierra la ventana modal externa cancelando la acción en curso.
    fn cancel_modal_window(&mut self) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let kind = editor.modal_window.as_ref().map(ModalWindow::kind);
        editor.modal_window = None;
        match kind {
            Some(NativeModal::ExitConfirm) => {
                self.apply_exit_action(ExitAction::Cancel);
            }
            Some(NativeModal::RemoveAsset) => {
                editor.app.left_sidebar.pending_remove_asset = None;
            }
            Some(NativeModal::DeleteScene) => {
                editor.app.left_sidebar.pending_delete_scene = None;
            }
            Some(NativeModal::CreateScene) => {
                editor.app.left_sidebar.pending_create_scene = None;
            }
            Some(NativeModal::DeleteUiScreen) => {
                editor.app.left_sidebar.pending_delete_ui_screen = None;
            }
            Some(NativeModal::CreateUiScreen) => {
                editor.app.left_sidebar.pending_create_ui_screen = None;
            }
            Some(NativeModal::RenameUiScreen) => {
                editor.app.left_sidebar.pending_rename_ui_screen = None;
            }
            Some(NativeModal::ControlBindings) => {
                editor.app.control_bindings.open = false;
                editor.app.control_bindings.editor = None;
            }
            Some(NativeModal::WorldGen) => {
                editor.app.worldgen.open = false;
            }
            Some(NativeModal::WorldGenBiomeTexturePreview) => {
                editor.app.worldgen.biome_texture_preview = None;
            }
            Some(NativeModal::PluginUi) => {
                editor.app.plugin_ui_modal.close();
            }
            Some(NativeModal::Plugins) => {
                editor.app.plugins_modal.open = false;
            }
            Some(NativeModal::BuildGame) => {
                editor.app.build_modal_open = false;
            }
            Some(NativeModal::TextureUpscale) => {
                // Closing the plugin window never cancels background jobs.
                editor.app.texture_upscale.open = false;
            }
            Some(NativeModal::TextureUpscaleReview) => {
                // Closing the review defers the decision: the finished
                // texture stays pending in the main plugin window.
                editor.app.texture_upscale.review_open = false;
                editor.app.texture_upscale.clear_review_textures();
            }
            Some(NativeModal::TextureUpscaleProgress) => {
                editor.app.texture_upscale.progress_open = false;
            }
            Some(NativeModal::HudEditor) => {
                // Cancelar la grande solo la oculta (salida solo por ESC).
                crate::editor::hud_editor::close_window(&mut editor.app);
            }
            Some(NativeModal::QuickBuild) => {
                editor.app.left_sidebar.quick_build_open = false;
            }
            Some(NativeModal::ModelLibrary) => {
                editor.app.left_sidebar.model_library_open = false;
            }
            Some(NativeModal::CreateEntity) => {
                editor.app.left_sidebar.create_entity_open = false;
            }
            Some(NativeModal::ModelSplit) => {
                editor.app.cancel_model_split();
            }
            Some(NativeModal::EntityProperties) => {
                editor.app.entity_properties.open = false;
                editor.app.entity_properties.confirm = None;
                editor.app.entity_properties.convert_blueprint = None;
                // Cerrar el inspector también cierra su selector (ventana aparte).
                editor.app.entity_properties.model_picker = None;
                editor.app.entity_properties.reopen_after_model_picker = false;
            }
            Some(NativeModal::ModelPicker) => {
                editor.app.entity_properties.model_picker = None;
            }
            Some(NativeModal::TerraformShape) => {
                editor.app.left_sidebar.terraform_picker_open = false;
            }
            Some(NativeModal::ConvertToBlueprint) => {
                // Cerrar con la X equivale a cancelar: vuelve al inspector.
                editor.app.entity_properties.convert_blueprint = None;
                editor.app.entity_properties.open = true;
            }
            Some(NativeModal::AnimationSend) => {
                // Cerrar con la X equivale a cancelar: vuelve al inspector
                // sin cambios (un resultado tardío del motor, si llegó,
                // ya quedó registrado al procesar el evento).
                editor.app.entity_properties.animation_send = None;
                editor.app.entity_properties.open = true;
            }
            Some(NativeModal::TooltipScriptEditor) => {
                editor.app.left_sidebar.tooltip_script_editor = None;
            }
            Some(NativeModal::InteractionTooltip) => {
                // Vive en el slot coexistente; este brazo es defensivo.
                editor.app.left_sidebar.tooltip_modal_open = false;
                editor.app.left_sidebar.tooltip_draft = Default::default();
            }
            Some(NativeModal::RemoveTooltipScript) => {
                editor.app.left_sidebar.pending_remove_tooltip_script = false;
            }
            Some(NativeModal::SocketConfig) => {
                // La X cierra la ventana: desactivar también el modo pick del viewport.
                editor.app.socket_config.open = false;
                editor.app.socket_config.bone_pick_active = false;
                editor.app.send_engine(json!({
                    "cmd": "set_socket_bone_pick_mode",
                    "entity_id": editor.app.socket_config.target_id.unwrap_or(0),
                    "active": false,
                }));
            }
            Some(NativeModal::SceneScript) => {
                editor.app.left_sidebar.scene_script_open = None;
                editor.app.left_sidebar.scene_script_source = None;
            }
            Some(NativeModal::UiScreenScript) => {
                if let Some(draft) = editor.app.left_sidebar.ui_screen_script.take()
                    && draft.element_id.is_some()
                {
                    crate::editor::hud_editor::begin_edit(&mut editor.app, &draft.scope, &draft.id);
                }
            }
            Some(NativeModal::SceneVisualScript) => {
                editor.app.visual_script.open = false;
                editor.app.visual_script.loaded = false;
            }
            Some(NativeModal::Profiler) => {
                #[cfg(feature = "profiling")]
                {
                    editor.app.show_profiling = false;
                }
            }
            // Slot coexistente: nunca es la modal principal.
            Some(NativeModal::ElementConfig) => {
                editor.app.hud_editor.mini_element = None;
            }
            None => {}
        }
    }

    /// Eventos de la ventana del selector de modelos: la X equivale a Cancelar.
    fn handle_model_picker_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                editor.app.entity_properties.model_picker = None;
                editor.model_picker_window = None;
                // Cancelar: vuelve el inspector del que se abrió el selector.
                if editor.app.entity_properties.reopen_after_model_picker {
                    editor.app.entity_properties.reopen_after_model_picker = false;
                    editor.app.entity_properties.open = true;
                }
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.model_picker_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana selector modelos: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana selector modelos: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana selector modelos: {error}");
                }
            }
            _ => {}
        }
    }

    /// Eventos de la modal de progreso de texturas: la X solo la oculta;
    /// el pack sigue en segundo plano (cancelar es el botón de la modal).
    fn handle_texture_progress_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                editor.app.texture_upscale.progress_open = false;
                editor.texture_progress_window = None;
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.texture_progress_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana progreso texturas: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana progreso texturas: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana progreso texturas: {error}");
                }
            }
            _ => {}
        }
    }

    /// Eventos de la ventana del editor de tooltip (slot coexistente): la X
    /// cancela solo el paso actual de la cadena (definición/script/grafo) y
    /// el siguiente sync restaura el anterior con el borrador intacto; la
    /// ventana de entidad nunca se toca.
    fn handle_tooltip_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                let kind = editor.tooltip_window.as_ref().map(ModalWindow::kind);
                editor.tooltip_window = None;
                match kind {
                    Some(NativeModal::InteractionTooltip) => {
                        editor.app.left_sidebar.tooltip_modal_open = false;
                        editor.app.left_sidebar.tooltip_draft = Default::default();
                    }
                    Some(NativeModal::TooltipScriptEditor) => {
                        editor.app.left_sidebar.tooltip_script_editor = None;
                    }
                    Some(NativeModal::RemoveTooltipScript) => {
                        editor.app.left_sidebar.pending_remove_tooltip_script = false;
                    }
                    Some(NativeModal::SceneVisualScript) => {
                        editor.app.visual_script.open = false;
                        editor.app.visual_script.loaded = false;
                    }
                    _ => {}
                }
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.tooltip_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana tooltip: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana tooltip: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana tooltip: {error}");
                }
            }
            _ => {}
        }
    }

    /// Eventos de la ventana del selector de forma de terraformación:
    /// la X equivale a Cancelar (no activa la herramienta).
    fn handle_terraform_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                editor.app.left_sidebar.terraform_picker_open = false;
                editor.terraform_window = None;
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.terraform_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana terraformación: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana terraformación: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana terraformación: {error}");
                }
            }
            _ => {}
        }
    }

    /// Eventos de la ventana nativa de config de elemento HUD: la X cierra
    /// SOLO la mini (limpia `mini_element`); el motor sigue en edición HUD
    /// (salida solo por ESC).
    fn handle_element_config_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                editor.element_config_window = None;
                editor.app.hud_editor.mini_element = None;
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.element_config_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana config elemento HUD: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana config elemento HUD: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana config elemento HUD: {error}");
                }
            }
            _ => {}
        }
    }

    /// Eventos de la ventana del profiler: la X apaga el toggle (y con él la
    /// captura de scopes, vía `set_scopes_on(app.show_profiling)`).
    #[cfg(feature = "profiling")]
    fn handle_profiler_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                editor.app.show_profiling = false;
                editor.profiler_window = None;
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.profiler_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana del profiler: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana del profiler: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana del profiler: {error}");
                }
            }
            _ => {}
        }
    }

    /// Eventos de la ventana modal externa: la X equivale a Cancelar.
    fn handle_modal_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            self.cancel_modal_window();
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };

        {
            let Some(modal) = editor.modal_window.as_mut() else {
                return;
            };
            let response = modal.on_window_event(&event);
            let is_redraw = matches!(event, WindowEvent::RedrawRequested);
            // egui_winit no marca `repaint` en un `MouseInput` de pulsación: solo
            // lo hace al mover el cursor. Sin este redraw, un clic (p. ej. abrir un
            // ComboBox) queda en la cola de input hasta que el usuario mueve el
            // ratón. Igual para teclado y rueda.
            let is_input = matches!(
                event,
                WindowEvent::MouseInput { .. }
                    | WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::KeyboardInput { .. }
            );
            if (response.repaint || is_input) && !is_redraw {
                modal.request_redraw();
            }
            if response.consumed && !is_redraw {
                return;
            }

            match event {
                WindowEvent::Occluded(occluded) => {
                    modal.set_occluded(occluded);
                    if !occluded {
                        modal.request_redraw();
                    }
                }
                WindowEvent::Resized(size) => {
                    if let Err(error) = modal.resize(size) {
                        log::error!("[editor] ventana modal: {error}");
                    }
                    modal.request_redraw();
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    let size = modal.inner_size();
                    if let Err(error) = modal.resize(size) {
                        log::error!("[editor] ventana modal: {error}");
                    }
                    modal.request_redraw();
                }
                WindowEvent::RedrawRequested => {
                    if let Err(error) = modal.render(&mut editor.app) {
                        log::error!("[editor] ventana modal: {error}");
                    }
                }
                _ => {}
            }
        }
    }
}

/// Initial editor window: 80% of the monitor width and height.
fn initial_window_size(event_loop: &ActiveEventLoop) -> LogicalSize<f64> {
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

fn window_size_from_monitor(logical_width: f64, logical_height: f64) -> (f64, f64) {
    (
        (logical_width * 0.8).max(f64::from(crate::editor::theme::MIN_WINDOW_WIDTH)),
        (logical_height * 0.8).max(f64::from(crate::editor::theme::MIN_WINDOW_HEIGHT)),
    )
}

impl ApplicationHandler<UserEvent> for EditorApplication {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.editor.is_some() {
            return;
        }

        let attributes = Window::default_attributes()
            .with_title(crate::editor::i18n::text(self.cli.locale).window_title)
            .with_maximized(true)
            .with_window_icon(app_window_icon())
            .with_inner_size(initial_window_size(event_loop))
            .with_min_inner_size(LogicalSize::new(
                crate::editor::theme::MIN_WINDOW_WIDTH,
                crate::editor::theme::MIN_WINDOW_HEIGHT,
            ));

        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .expect("No se pudo crear la ventana del editor"),
        );

        match EditorWindow::new(Arc::clone(&window), self.cli.clone()) {
            Ok(editor) => {
                log::info!(
                    "[editor] ventana lista (proyecto={}, estilo={}, locale={})",
                    self.cli.context.project_type.as_str(),
                    self.cli.context.game_style.as_str(),
                    self.cli.locale.as_str()
                );
                self.editor = Some(editor);
                window.focus_window();

                // Las líneas de arranque llegaron antes de crear la ventana.
                let pending = std::mem::take(&mut self.pending_logs);
                if let Some(editor) = self.editor.as_mut() {
                    for entry in pending {
                        editor
                            .app
                            .push_log_line(entry.text, entry.level, entry.layer);
                    }
                }

                // La UI se pinta ya; el motor se construye en un hilo y avisa al terminar.
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.proxy = Some(self.proxy.clone());
                    editor.app.engine_loading = true;
                    editor.app.engine_error = None;
                    let engine_label = if self.cli.context.is_3d() { "3D" } else { "2D" };
                    editor
                        .app
                        .push_log(format!("[Editor] Cargando motor {engine_label}…"), false);
                    if let Err(message) = editor.spawn_engine_loader(self.proxy.clone()) {
                        editor.fail_engine(message);
                    }
                }

                window.request_redraw();
            }
            Err(message) => {
                log::error!("[editor] {message}");
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::EngineEvent(value) => {
                // Las miniaturas llevan píxeles RGBA: se enrutan al backend de
                // previews y no pasan por el log ni por el handler general.
                if value.get("event").and_then(Value::as_str) == Some("model_thumbnail") {
                    if let Some(editor) = self.editor.as_mut() {
                        editor.app.model_thumbnails.handle_engine_event(&value);
                        editor.window.request_redraw();
                    }
                    return;
                }
                self.handle_engine_save_event(&value);
                if let Some(editor) = self.editor.as_mut() {
                    // Espejo del menú UI del juego (informativo: el gate de ESC
                    // en forward_input ahora depende de la edición HUD, no de esto).
                    match value.get("event").and_then(Value::as_str) {
                        Some("ui_menu_changed") => {
                            editor.play_ui_menu_open =
                                value.get("open").and_then(Value::as_bool).unwrap_or(false);
                        }
                        Some("preview_playing_changed")
                            if value.get("playing").and_then(Value::as_bool) == Some(false) =>
                        {
                            editor.play_ui_menu_open = false;
                        }
                        Some("preview_playing_changed")
                            if value.get("playing").and_then(Value::as_bool) == Some(true) =>
                        {
                            // Al entrar en play el foco de egui queda limpio:
                            // ningún botón del sidebar retiene el teclado
                            // (flechas/Enter/Espacio) frente al motor.
                            editor.clear_editor_keyboard_focus();
                        }
                        _ => {}
                    }
                    editor.app.log_engine_event(&value);
                    editor.app.handle_engine_event(&value);
                    editor.window.request_redraw();
                }
            }
            UserEvent::StdinMessage(value) => {
                let should_exit = self.handle_message(value);
                if should_exit {
                    exit_editor_now(self.cli.temp_extract_dir.as_deref());
                }
                if let Some(editor) = self.editor.as_mut() {
                    editor.window.request_redraw();
                }
            }
            UserEvent::SaveFinished(result) => {
                let success = result.is_ok();
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.complete_save(result);
                    editor.window.request_redraw();
                }
                if self.exit_after_save {
                    if success {
                        exit_editor_now(self.cli.temp_extract_dir.as_deref());
                    } else {
                        self.exit_after_save = false;
                    }
                }
            }
            UserEvent::SaveTimeout(id) => {
                self.exit_after_save = false;
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.timeout_save(id);
                    editor.window.request_redraw();
                }
            }
            UserEvent::WorldSync => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.app.request_world_sync();
                    editor.app.request_asset_sync();
                    editor.window.request_redraw();
                }
            }
            UserEvent::EngineReady(state) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.attach_engine(*state);
                    editor
                        .app
                        .send_engine(crate::editor::ui::sidebar_left::sync_command(&editor.app));
                }
            }
            UserEvent::Engine2dReady(state) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.attach_engine2d(*state);
                }
            }
            UserEvent::EngineFailed(message) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.fail_engine(message);
                }
            }
            UserEvent::PluginProgress(payload) => {
                if let Some(editor) = self.editor.as_mut() {
                    crate::editor::plugin_runtime::apply_progress(&mut editor.app, &payload);
                    editor.window.request_redraw();
                }
            }
            UserEvent::PluginFinished(payload) => {
                if let Some(editor) = self.editor.as_mut() {
                    crate::editor::plugin_runtime::apply_finished(&mut editor.app, &payload);
                    editor.window.request_redraw();
                }
            }
            UserEvent::Log(entry) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor
                        .app
                        .push_log_line(entry.text, entry.level, entry.layer);
                    editor.window.request_redraw();
                } else {
                    self.pending_logs.push(entry);
                }
            }
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        if let winit::event::DeviceEvent::MouseMotion { delta } = event
            && let Some(editor) = self.editor.as_mut()
        {
            editor.device_motion(delta.0, delta.1);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let is_model_picker = self.editor.as_ref().is_some_and(|editor| {
            editor
                .model_picker_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_model_picker {
            self.handle_model_picker_window_event(event);
            return;
        }
        let is_texture_progress = self.editor.as_ref().is_some_and(|editor| {
            editor
                .texture_progress_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_texture_progress {
            self.handle_texture_progress_window_event(event);
            return;
        }
        let is_tooltip = self.editor.as_ref().is_some_and(|editor| {
            editor
                .tooltip_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_tooltip {
            self.handle_tooltip_window_event(event);
            return;
        }
        let is_terraform = self.editor.as_ref().is_some_and(|editor| {
            editor
                .terraform_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_terraform {
            self.handle_terraform_window_event(event);
            return;
        }
        let is_element_config = self.editor.as_ref().is_some_and(|editor| {
            editor
                .element_config_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_element_config {
            self.handle_element_config_window_event(event);
            return;
        }
        #[cfg(feature = "profiling")]
        let is_profiler = self.editor.as_ref().is_some_and(|editor| {
            editor
                .profiler_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        #[cfg(feature = "profiling")]
        if is_profiler {
            self.handle_profiler_window_event(event);
            return;
        }
        let is_modal = self.editor.as_ref().is_some_and(|editor| {
            editor
                .modal_window
                .as_ref()
                .is_some_and(|window| window.window_id() == window_id)
        });
        if is_modal {
            self.handle_modal_window_event(event);
            return;
        }

        let is_main = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.window.id() == window_id);
        if !is_main {
            return;
        }

        // Al perder foco u ocultarse la ventana, soltar siempre el clip del cursor
        // antes de que egui pueda consumir el evento.
        if matches!(
            event,
            WindowEvent::Focused(false) | WindowEvent::Occluded(true)
        ) && let Some(editor) = self.editor.as_mut()
            && let Some(engine) = editor.engine.as_mut()
        {
            engine.release_cursor_for_focus_loss();
        }

        if matches!(event, WindowEvent::CloseRequested) {
            if !self.cli.confirm_exit {
                exit_editor_now(self.cli.temp_extract_dir.as_deref());
            }
            if self.exit_request_pending {
                return;
            }
            self.exit_request_pending = true;
            if let Some(editor) = self.editor.as_mut() {
                // La modal nativa se dibuja en el propio editor: no lo pausamos
                // (pausado no se producen frames y no se podría interactuar).
                if let Some(engine) = editor.engine.as_mut() {
                    engine.release_cursor();
                }
                editor.app.exit_confirm_open = true;
                editor.window.request_redraw();
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };

        // Escape cancela la colocación pendiente del emisor de partículas.
        if matches!(
            &event,
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == winit::event::ElementState::Pressed
                    && key.physical_key == winit::keyboard::KeyCode::Escape
        ) && (editor
            .app
            .right_sidebar
            .particles
            .pending_placement
            .is_some()
            || editor.app.right_sidebar.particles.awaiting_config)
        {
            editor.app.right_sidebar.particles.pending_placement = None;
            editor.app.right_sidebar.particles.awaiting_config = false;
            editor
                .app
                .push_log("[Partículas] Colocación cancelada", false);
        }

        // ESC es la ÚNICA salida del modo edición HUD (con precedencias):
        // dibujo de objeto en curso → lo cancela el motor al reenviar el ESC
        // (no sale); diálogo anidado abierto o texto en edición en el
        // viewport → egui/motor lo consumen primero (no sale); resto con
        // edición activa → `end_edit` completo. Cerrar ventanas (X) ya no
        // sale de edición: solo ESC (ver `hud_editor::close_for_placement`).
        // La decisión es pura y testeable (`hud_editor::hud_escape_action`).
        let is_escape_press = matches!(
            &event,
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == winit::event::ElementState::Pressed
                    && !key.repeat
                    && key.physical_key == winit::keyboard::KeyCode::Escape
        );
        if is_escape_press && !editor.app.preview_playing {
            let nested_open = editor.app.hud_editor.nested.is_some();
            let action = crate::editor::hud_editor::hud_escape_action(
                crate::editor::hud_editor::HudEscapeContext {
                    hud_edit_active: crate::editor::hud_editor::hud_edit_active(&editor.app),
                    object_draw_active: editor.app.hud_editor.object_draw_active,
                    nested_open,
                    text_editing: false,
                },
            );
            if action == crate::editor::hud_editor::HudEscapeAction::ExitHudEdit {
                crate::editor::hud_editor::end_edit(&mut editor.app);
                return;
            }
        }

        // En play embebido las teclas del sistema de menú del motor (TAB/ESC,
        // las `open_key` configuradas y la navegación con menú abierto) se
        // interceptan ANTES de alimentar egui: egui consume TAB en su
        // traversal de foco (enfoca el primer widget al pintar el frame
        // siguiente: el primer TAB llegaba al motor y el segundo ya no,
        // porque con un widget enfocado `egui_wants_keyboard_input()`
        // bloqueaba el reenvío en `forward_input`), y con un widget enfocado
        // flechas/Enter/Espacio activarían widgets del editor. Con
        // precedencia del editor (modal, texto enfocado, edición HUD, atajo)
        // la tecla sigue el camino normal y `forward_input` no la reenvía.
        let play_menu_route = editor.play_menu_key_route_for(&event);
        if play_menu_route == PlayMenuKeyRoute::Intercept {
            editor.clear_editor_keyboard_focus();
            if let Some(engine) = editor.engine.as_mut() {
                engine.handle_window_event(event.clone());
            }
            return;
        }

        let response = editor
            .egui_state
            .on_window_event(editor.window.as_ref(), &event);
        // NO se pide redraw aquí: `about_to_wait` ya programa uno por frame al
        // FPS objetivo. egui devuelve `repaint` en cada `CursorMoved`, así que
        // pedirlo por evento lanzaba un render completo de escena por cada
        // movimiento del mouse (CPU disparada e ignorando el límite de FPS).
        let _ = response.repaint;

        // Copia global de la consola. En play el motor captura el teclado, así que
        // egui no recibe el `Copy` y Ctrl+C no copiaba nada. Si egui ya consumió
        // el evento (un TextEdit con selección), respetamos su copia.
        let copy_shortcut = editor
            .egui_ctx
            .input(|input| input.modifiers.ctrl || input.modifiers.command)
            && matches!(
                &event,
                WindowEvent::KeyboardInput { event: key, .. }
                    if key.state == winit::event::ElementState::Pressed
                        && key.physical_key == winit::keyboard::KeyCode::KeyC
            );
        if !response.consumed && copy_shortcut {
            let text = editor.app.log_as_text();
            editor.egui_ctx.copy_text(text);
            return;
        }

        // Al motor solo le llega lo que ocurre dentro del viewport (o todo en play).
        editor.forward_input(
            &event,
            response.consumed,
            play_menu_route == PlayMenuKeyRoute::EditorOwns,
        );
        if response.consumed {
            return;
        }

        match event {
            WindowEvent::Occluded(occluded) => {
                editor.occluded = occluded;
                if !occluded {
                    editor.window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                // Restaurar llega con tamaño real: la ventana vuelve a ser
                // presentable aunque el `Occluded(false)` aún no haya llegado.
                if size.width > 0 && size.height > 0 {
                    editor.occluded = false;
                }
                if let Err(error) = editor.resize(size) {
                    log::error!("[editor] {error}");
                }
                editor.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = editor.window.inner_size();
                if let Err(error) = editor.resize(size) {
                    log::error!("[editor] {error}");
                }
                editor.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = editor.render() {
                    log::error!("[editor] {error}");
                }
                editor.sync_particle_window(event_loop);
                editor.sync_modal_window(event_loop);
                editor.sync_model_picker_window(event_loop);
                editor.sync_texture_progress_window(event_loop);
                editor.sync_tooltip_window(event_loop);
                editor.sync_terraform_window(event_loop);
                editor.sync_element_config_window(event_loop);
                #[cfg(feature = "profiling")]
                editor.sync_profiler_window(event_loop);
            }
            _ => {}
        }
    }

    /// Mantiene el editor al FPS configurado por el proyecto: el motor en proceso
    /// necesita frames continuos y egui solo pide repintar cuando hay animaciones/cambios.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // La modal nativa de salida deja la acción aquí; el host la aplica una vez
        // por frame (mismo camino que los mensajes `exit_*`).
        if let Some(action) = self
            .editor
            .as_ref()
            .and_then(|editor| editor.app.pending_exit_action)
        {
            if let Some(editor) = self.editor.as_mut() {
                editor.app.pending_exit_action = None;
            }
            if self.apply_exit_action(action) {
                exit_editor_now(self.cli.temp_extract_dir.as_deref());
            }
        }
        if self.editor.as_ref().is_some_and(|editor| editor.paused) {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        // Minimizada/oculta y sin aux abiertas: dormir hasta el próximo evento
        // del OS (la restauración despierta con `Resized`/`Occluded`); sin este
        // gate cada frame intentaba presentar una surface que DWM no completa.
        // Con una aux abierta el temporizador sigue para repintarla a 30 FPS
        // (su propio `can_present` ya filtra sus redraws).
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.can_present() && !editor.has_aux_window())
        {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let now = Instant::now();
        let (monitor_hz, monitor_max_hz) = self
            .editor
            .as_ref()
            .map(|editor| {
                (
                    monitor_refresh_hz(editor.window.as_ref()),
                    max_monitor_refresh_hz(editor.window.as_ref()),
                )
            })
            .unwrap_or((60, 60));
        if let Some(editor) = self.editor.as_mut() {
            editor.app.monitor_max_fps = monitor_max_hz;
        }
        // El limitador de la UI (`set_target_fps`) se aplica aquí; sin él el motor
        // recibiría `update()` a la frecuencia del monitor.
        let requested = {
            let raw = self.editor.as_ref().map_or(self.target_fps, |editor| {
                u64::from(editor.app.world.target_fps)
            });
            if raw == 0 { 0 } else { raw.clamp(1, 1000) }
        };
        if requested != self.target_fps {
            self.target_fps = requested;
            self.next_frame_at = now;
        }

        // «Sin límite» (0) se presenta como ilimitado, pero se acota al refresco
        // real del monitor actual para no renderizar frames que no se pueden mostrar.
        let effective_fps = if self.target_fps == 0 {
            u64::from(monitor_hz.max(1))
        } else {
            self.target_fps.max(1)
        };

        let frame_duration = Duration::from_nanos(1_000_000_000 / effective_fps);
        if now >= self.next_frame_at {
            self.request_editor_redraw(event_loop);
            self.next_frame_at += frame_duration;
            if self.next_frame_at < now {
                self.next_frame_at = now + frame_duration;
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame_at));
    }
}

fn spawn_stdin_reader(proxy: EventLoopProxy<UserEvent>) {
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
fn install_log_sink(proxy: EventLoopProxy<UserEvent>) {
    use rai_engine_core::logging::LogLine;

    rai_engine_core::logging::set_sink(Some(Arc::new(move |line: LogLine| {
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

pub fn run() {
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
        exit_after_save: false,
        exit_request_pending: false,
        pending_logs: Vec::new(),
    };
    event_loop
        .run_app(&mut application)
        .expect("Error en el event loop del editor");
}

#[cfg(test)]
mod window_size_tests {
    use super::window_size_from_monitor;

    #[test]
    fn editor_uses_eighty_percent_of_monitor_width_and_height() {
        assert_eq!(window_size_from_monitor(1920.0, 1080.0), (1536.0, 864.0));
        assert_eq!(window_size_from_monitor(2560.0, 1440.0), (2048.0, 1152.0));
    }

    #[test]
    fn editor_never_starts_below_the_minimum_size() {
        assert_eq!(window_size_from_monitor(800.0, 640.0), (900.0, 600.0));
    }
}

#[cfg(test)]
mod minimized_gate_tests {
    use winit::dpi::PhysicalSize;

    use super::main_can_present;

    fn size(width: u32, height: u32) -> PhysicalSize<u32> {
        PhysicalSize { width, height }
    }

    #[test]
    fn visible_window_with_size_can_present() {
        assert!(main_can_present(false, false, size(800, 600)));
    }

    #[test]
    fn minimized_or_occluded_or_zero_size_cannot_present() {
        // Minimizada: tamaño 0×0 en Windows, y `is_minimized` manda aunque la
        // plataforma conserve el último tamaño (Linux).
        assert!(!main_can_present(false, true, size(0, 0)));
        assert!(!main_can_present(false, true, size(800, 600)));
        assert!(!main_can_present(true, false, size(800, 600)));
        assert!(!main_can_present(false, false, size(0, 0)));
        assert!(!main_can_present(false, false, size(800, 0)));
    }

    #[test]
    fn restored_window_can_present_again() {
        // Transición minimizada (0×0) → restaurada (tamaño real): vuelve a
        // presentar y a repintar en el mismo gesto de restauración.
        assert!(!main_can_present(true, true, size(0, 0)));
        assert!(main_can_present(false, false, size(800, 600)));
    }
}

#[cfg(test)]
mod forward_gate_tests {
    use winit::keyboard::KeyCode;

    use super::{
        ForwardEventKind, PlayMenuKeyContext, PlayMenuKeyRoute,
        mouse_bypasses_egui_gate_in_preview, play_menu_key_route,
    };

    fn preview_ctx() -> PlayMenuKeyContext {
        PlayMenuKeyContext {
            preview: true,
            ..Default::default()
        }
    }

    #[test]
    fn preview_mouse_events_bypass_the_egui_gate() {
        // En play el ratón es de la superficie del juego (down + arrastre de
        // la UI del juego): ningún evento de ratón pasa por el gate de egui.
        for kind in [
            ForwardEventKind::CursorMoved,
            ForwardEventKind::MouseInput,
            ForwardEventKind::MouseWheel,
        ] {
            assert!(
                mouse_bypasses_egui_gate_in_preview(true, kind),
                "preview + {kind:?} debe saltarse el gate"
            );
        }
        // El resto de eventos (teclado, foco, resize…) sigue gated en preview.
        assert!(!mouse_bypasses_egui_gate_in_preview(
            true,
            ForwardEventKind::Other
        ));
    }

    #[test]
    fn preview_tab_intercepts_to_the_engine_with_or_without_menu() {
        // El bug: el primer TAB abría el inventario y el segundo no llegaba
        // (egui retenía el foco). En play TAB siempre va directo al motor y
        // no alimenta el traversal de foco del editor, haya menú o no.
        assert_eq!(
            play_menu_key_route(KeyCode::Tab, preview_ctx(), &[]),
            PlayMenuKeyRoute::Intercept
        );
        assert_eq!(
            play_menu_key_route(
                KeyCode::Tab,
                PlayMenuKeyContext {
                    menu_open: true,
                    ..preview_ctx()
                },
                &[]
            ),
            PlayMenuKeyRoute::Intercept
        );
        assert_eq!(
            play_menu_key_route(KeyCode::Escape, preview_ctx(), &[]),
            PlayMenuKeyRoute::Intercept
        );
    }

    #[test]
    fn preview_configured_open_keys_intercept_only_when_configured() {
        let open_keys = vec!["I".to_string(), "TAB".to_string()];
        assert_eq!(
            play_menu_key_route(KeyCode::KeyI, preview_ctx(), &open_keys),
            PlayMenuKeyRoute::Intercept
        );
        // Sin pantalla con esa tecla, una letra normal no es del menú.
        assert_eq!(
            play_menu_key_route(KeyCode::KeyI, preview_ctx(), &[]),
            PlayMenuKeyRoute::Normal
        );
        assert_eq!(
            play_menu_key_route(KeyCode::KeyW, preview_ctx(), &open_keys),
            PlayMenuKeyRoute::Normal
        );
    }

    #[test]
    fn preview_menu_navigation_intercepts_only_when_menu_open() {
        for code in [
            KeyCode::ArrowDown,
            KeyCode::ArrowUp,
            KeyCode::Enter,
            KeyCode::Space,
        ] {
            assert_eq!(
                play_menu_key_route(
                    code,
                    PlayMenuKeyContext {
                        menu_open: true,
                        ..preview_ctx()
                    },
                    &[]
                ),
                PlayMenuKeyRoute::Intercept,
                "con menú abierto {code:?} debe ir al motor"
            );
            assert_eq!(
                play_menu_key_route(code, preview_ctx(), &[]),
                PlayMenuKeyRoute::Normal,
                "sin menú abierto {code:?} sigue el camino normal"
            );
        }
    }

    #[test]
    fn preview_editor_precedences_keep_tab_in_the_editor() {
        // Modal (egui o nativa), texto del editor enfocado, edición HUD y
        // atajo Ctrl/Cmd: TAB sigue siendo del editor aunque haya play detrás.
        for ctx in [
            PlayMenuKeyContext {
                top_modal: true,
                ..preview_ctx()
            },
            PlayMenuKeyContext {
                native_modal_open: true,
                ..preview_ctx()
            },
            PlayMenuKeyContext {
                text_edit_focused: true,
                ..preview_ctx()
            },
            PlayMenuKeyContext {
                hud_edit_active: true,
                ..preview_ctx()
            },
            PlayMenuKeyContext {
                editor_shortcut: true,
                ..preview_ctx()
            },
        ] {
            assert_eq!(
                play_menu_key_route(KeyCode::Tab, ctx, &[]),
                PlayMenuKeyRoute::EditorOwns,
                "precedencia del editor: TAB no se reenvía ({ctx:?})"
            );
        }
    }

    #[test]
    fn outside_preview_and_editor_shortcuts_stay_normal() {
        // Fuera de play el TAB del editor cicla su foco como siempre.
        assert_eq!(
            play_menu_key_route(KeyCode::Tab, PlayMenuKeyContext::default(), &[]),
            PlayMenuKeyRoute::Normal
        );
        // F2/F3/F5 no tienen nombre de control: nunca se interceptan y los
        // sigue resolviendo `top_bar::handle_shortcuts` desde egui.
        for code in [KeyCode::F2, KeyCode::F3, KeyCode::F5] {
            assert_eq!(
                play_menu_key_route(code, preview_ctx(), &[]),
                PlayMenuKeyRoute::Normal,
                "{code:?} no es tecla de menú"
            );
        }
    }

    #[test]
    fn edit_mode_mouse_events_keep_the_egui_gate() {
        // Fuera de play el cromo de egui manda como siempre.
        for kind in [
            ForwardEventKind::CursorMoved,
            ForwardEventKind::MouseInput,
            ForwardEventKind::MouseWheel,
            ForwardEventKind::Other,
        ] {
            assert!(
                !mouse_bypasses_egui_gate_in_preview(false, kind),
                "sin preview, {kind:?} no debe saltarse el gate"
            );
        }
    }
}
