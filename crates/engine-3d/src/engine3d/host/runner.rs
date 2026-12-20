use std::collections::HashSet;
use std::sync::Arc;

use gilrs::Gilrs;

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::engine3d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent};
#[cfg(target_os = "linux")]
use crate::engine3d::platform::X11MouseMotionFilter;
use rai_engine_core::backend_policy::{EngineGpuProfile, resolve_backend};

use super::app_state::App;

pub(super) fn monitor_refresh_hz(window: &winit::window::Window) -> u32 {
    window
        .current_monitor()
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .map(|millihertz| ((millihertz as f64 / 1000.0).round() as u32).max(1))
        .unwrap_or(60)
}

impl ApplicationHandler<EngineCommand> for App {
    /// Llamado al iniciar (y al volver de suspensión en móvil).
    /// Aquí creamos la ventana y el estado wgpu.
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }

        // Atributos base
        let mut attrs = Window::default_attributes()
            .with_title("RAI-ENGINE - Viewport")
            .with_window_icon(rai_engine_core::platform::app_window_icon());

        attrs = attrs
            .with_inner_size(winit::dpi::LogicalSize::new(1280u32, 720u32))
            .with_decorations(true);

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("No se pudo crear la ventana"),
        );

        match pollster::block_on(crate::engine3d::engine::State::new(Arc::clone(&window))) {
            Ok(mut state) => {
                let from_save = rai_engine_core::startup_config::start_from_save();
                // Build de juego: si hay `build.json` junto al ejecutable, su
                // payload manda sobre la escena de arranque.
                let built_game = state.try_load_built_game();
                if built_game {
                    crate::engine3d::ipc::send_event(&EngineEvent::Ready {
                        gravity: state.physics.gravity_magnitude(),
                    });
                } else if from_save {
                    state.setup_empty_3d();
                    crate::engine3d::ipc::send_event(&EngineEvent::Ready {
                        gravity: state.physics.gravity_magnitude(),
                    });
                } else {
                    state.setup_default_3d_scene();
                }
                log::info!(
                    "[editor] navegación del viewport: RMB mirar · WASD volar · Space/C subir/bajar · Shift sprint · MMB órbita · Shift+MMB paneo · Ctrl+MMB dolly · rueda zoom · Numpad. encuadrar selección"
                );
                self.state = Some(state);
                if built_game {
                    // La partida de un build arranca directamente en play.
                    let _ = self.handle_command(EngineCommand::Common(
                        EngineCommandCommon::SetPreviewPlaying { playing: true },
                    ));
                }
            }
            Err(e) => {
                log::error!("Inicialización GPU fallida: {e}");
                crate::engine3d::ipc::send_event(&EngineEvent::Error { message: e.message });
            }
        }
    }
    fn user_event(&mut self, event_loop: &ActiveEventLoop, cmd: EngineCommand) {
        if self.handle_command(cmd) {
            event_loop.exit();
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if !self.cursor_captured
            || !self
                .state
                .as_ref()
                .is_some_and(|state| state.is_play_controller_active())
        {
            return;
        }

        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event
            && let Some((dx, dy)) = self.filter_device_motion(dx as f32, dy as f32)
            && let Some(state) = self.state.as_mut()
        {
            state.apply_fps_mouse_look(dx, dy);
        }
    }
    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        if self.handle_window_event(event) {
            event_loop.exit();
            return;
        }
        if is_redraw {
            self.render_standalone();
        }
    }

    /// Llamado cuando winit ha procesado todos los eventos pendientes del ciclo actual.
    /// Es el único lugar correcto para pedir el siguiente frame en modo Poll.
    /// Usando WaitUntil capamos al FPS objetivo y el CPU puede dormir entre frames.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.tick();

        let now = std::time::Instant::now();
        // «Sin límite» (0) se acota al refresco del monitor actual para evitar
        // renderizar frames que no se pueden mostrar.
        let effective_fps = if self.target_fps == 0 {
            let hz = self
                .state
                .as_ref()
                .map(|state| monitor_refresh_hz(state.window()))
                .unwrap_or(60);
            u64::from(hz.max(1))
        } else {
            self.target_fps.max(1)
        };

        let frame_duration = std::time::Duration::from_nanos(1_000_000_000 / effective_fps);

        if now >= self.next_frame_at {
            if let Some(state) = &self.state {
                state.window().request_redraw();
            }
            // Calcular el próximo tick desde el tiempo objetivo, no desde `now`,
            // para evitar drift acumulado si un frame tardó más de lo esperado.
            self.next_frame_at += frame_duration;
            // Si nos retrasamos más de un frame, resincronizar para evitar
            // ráfagas de frames de recuperación.
            if self.next_frame_at < now {
                self.next_frame_at = now + frame_duration;
            }
        }
        // Dormir hasta el próximo frame en lugar de hacer busy-wait
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame_at));
    }
}

pub fn run() {
    // Logs van a stderr; IPC usa stdout. Las capas se pueden ajustar en caliente
    // desde la consola del editor o con RAI_LOG_LAYERS en el motor autónomo.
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
    crate::engine3d::ipc::start_ipc_thread(proxy);

    // ControlFlow se gestiona dinámicamente en about_to_wait con WaitUntil(next_frame).
    // NO usar Poll aquí: Poll + request_redraw en RedrawRequested = busy loop al 100% CPU.

    let gpu = resolve_backend(EngineGpuProfile::ThreeD).label();
    log::info!("Modo standalone (GPU: {gpu})");

    let mut app = App {
        state: None,
        mouse_middle: false,
        mouse_right: false,
        editor_keys: HashSet::new(),
        last_cursor: None,
        left_click_pos: None,
        player_ui_left_press: None,
        entity_drag: None,
        entity_drag_start: None,
        entity_grab: None,
        right_click_pos: None,
        ctrl_held: false,
        shift_held: false,
        keyboard_mouse_pressed: HashSet::new(),
        gilrs: Gilrs::new().ok(),
        gamepad_pressed: HashSet::new(),
        next_frame_at: std::time::Instant::now(),
        target_fps: 0,
        cursor_captured: false,
        menu_cursor_released: false,
        editor_fly_capture: false,
        right_click_motion: (0.0, 0.0),
        clip_rect: None,
        #[cfg(target_os = "linux")]
        x11_mouse_motion: X11MouseMotionFilter::default(),
    };
    event_loop
        .run_app(&mut app)
        .expect("Error en el event loop");
    // Cierre limpio autónomo: fuera los artefactos que esta sesión quemó en
    // la caché de importados (nunca los de otras sesiones).
    crate::engine3d::assets::registry::cleanup_session_artifacts();
}
