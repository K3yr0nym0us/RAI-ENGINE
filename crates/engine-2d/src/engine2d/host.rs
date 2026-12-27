use std::collections::HashSet;

use gilrs::{Button as GamepadButton, Gilrs};
use winit::event_loop::EventLoop;

use crate::engine2d::ipc::EngineCommand;

mod events;
mod input;
mod lifecycle;

// ---------------------------------------------------------------------------
// Estructura principal de la aplicación winit
// ---------------------------------------------------------------------------
pub struct App {
    state: Option<crate::engine2d::engine::State>,
    // ── Navegación del editor
    mouse_right: bool,  // botón derecho  → pan
    mouse_middle: bool, // botón central  → pan
    last_cursor: Option<(f32, f32)>,
    // Picking con click izquierdo
    left_click_pos: Option<(f32, f32)>, // posición al presionar
    /// Press derecho durante edición: si se suelta sin arrastrar (no panea),
    /// abre la modal de propiedades de la entidad bajo el cursor.
    right_click_pos: Option<(f32, f32)>,
    // Drag de gizmo
    gizmo_drag_axis: Option<usize>, // eje activo (0=X,1=Y)
    gizmo_drag_start: Option<Vec<crate::engine2d::engine::types::EntityTransformSnapshot>>,
    // Teclas modificadoras
    /// Fingers on the screen; three open the pause menu.
    touches: HashSet<u64>,
    ctrl_held: bool, // Ctrl izquierdo o derecho presionado
    shift_held: bool,
    player_ui_left_press: Option<(f32, f32)>,
    /// Ratón izquierdo pulsado sobre el menú abierto (bloquea el hover).
    ui_menu_mouse_pressed: bool,
    keyboard_mouse_pressed: HashSet<String>,
    // Input de mando (gamepad)
    gilrs: Option<Gilrs>,
    gamepad_pressed: HashSet<GamepadButton>,
    // Frame rate cap: tiempo objetivo del próximo frame (evita busy loop)
    next_frame_at: std::time::Instant,
    target_fps: u64,
}

pub fn run() {
    // Logs van a stderr; IPC usa stdout. Capas ajustables en el editor o con
    // RAI_LOG_LAYERS en el motor autónomo.
    rai_engine_core::logging::init(rai_engine_core::logging::LogLayers::default());

    // `--build-dir <ruta>` (o `--build-dir=<ruta>`): raíz de un build de juego
    // (carpeta con `build.json`) cuando no vive junto al ejecutable.
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = if arg == "--build-dir" {
            args.next()
        } else {
            arg.strip_prefix("--build-dir=").map(str::to_string)
        };
        if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
            rai_engine_core::startup_config::set_build_dir(Some(std::path::PathBuf::from(value)));
        }
    }

    // Canal IPC: hilo stdin → event loop vía EventLoopProxy (despierta el loop inmediatamente)
    let event_loop = EventLoop::<EngineCommand>::with_user_event()
        .build()
        .expect("No se pudo crear EventLoop");
    let proxy = event_loop.create_proxy();
    crate::engine2d::ipc::start_ipc_thread(proxy);

    // ControlFlow se gestiona dinámicamente en about_to_wait con WaitUntil(next_frame).
    // NO usar Poll aquí: Poll + request_redraw en RedrawRequested = busy loop al 100% CPU.

    log::info!("Modo standalone (GPU: Vulkan)");

    let mut app = App {
        state: None,
        mouse_right: false,
        mouse_middle: false,
        last_cursor: None,
        left_click_pos: None,
        right_click_pos: None,
        gizmo_drag_axis: None,
        gizmo_drag_start: None,
        ctrl_held: false,
        shift_held: false,
        player_ui_left_press: None,
        ui_menu_mouse_pressed: false,
        keyboard_mouse_pressed: HashSet::new(),
        gilrs: Gilrs::new().ok(),
        gamepad_pressed: HashSet::new(),
        touches: HashSet::new(),
        next_frame_at: std::time::Instant::now(),
        target_fps: 0,
    };
    event_loop
        .run_app(&mut app)
        .expect("Error en el event loop");
}
