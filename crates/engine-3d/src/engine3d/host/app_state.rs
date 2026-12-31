use std::collections::HashSet;

use gilrs::{Button as GamepadButton, Gilrs};
use winit::keyboard::KeyCode;

#[cfg(target_os = "linux")]
use crate::engine3d::platform::X11MouseMotionFilter;

use super::drag::{EntityDragMode, EntityGrabMode};
use crate::engine3d::config_3d::agent_camera::AgentCamera;

/// Métricas instantáneas que el editor lee cada frame para su overlay:
/// (fps, frame_ms, draws, bodies, gpu%, agua B9 solo 3D). El agua es `None`
/// sin celdas activas. Alias para no repetir la tupla en cada firma
/// (clippy `type_complexity`).
pub type LiveFrameMetrics = (
    f32,
    f32,
    u32,
    u32,
    Option<f32>,
    Option<crate::engine3d::water::WaterStats>,
);

// ---------------------------------------------------------------------------
// Estructura principal de la aplicación winit
// ---------------------------------------------------------------------------
pub struct App {
    pub(super) state: Option<crate::engine3d::engine::State>,
    pub(super) touch_controls: crate::engine3d::touch_controls::TouchControlsState,
    // ── Cámara orbital (MMB + modificadores)
    pub(super) mouse_middle: bool,
    /// ── Cámara libre del editor: RMB mantiene pulsado el "mirar alrededor".
    pub(super) mouse_right: bool,
    /// Teclas actualmente presionadas para el vuelo del viewport (WASD / Space / C / Shift).
    pub(super) editor_keys: HashSet<KeyCode>,
    pub(super) last_cursor: Option<(f32, f32)>,
    // Picking con click izquierdo
    pub(super) left_click_pos: Option<(f32, f32)>, // posición al presionar
    /// Press derecho durante edición: si se suelta sin arrastrar (no orbita),
    /// abre la modal de propiedades de la entidad bajo el cursor.
    pub(super) right_click_pos: Option<(f32, f32)>,
    /// Press izquierdo durante edición UI (para click vs drag).
    pub(super) player_ui_left_press: Option<(f32, f32)>,
    // Drag de entidad / gizmo
    pub(super) entity_drag: Option<EntityDragMode>,
    pub(super) entity_drag_start:
        Option<Vec<crate::engine3d::engine::types::EntityTransformSnapshot>>,
    pub(super) entity_grab: Option<EntityGrabMode>,
    // Teclas modificadoras
    pub(super) ctrl_held: bool,  // Ctrl izquierdo o derecho presionado
    pub(super) shift_held: bool, // Shift izquierdo o derecho presionado
    pub(super) keyboard_mouse_pressed: HashSet<String>,
    /// Simulated taps still held, released after the next frame.
    pub(super) injected_taps: Vec<String>,
    // Input de mando (gamepad)
    pub(super) gilrs: Option<Gilrs>,
    pub(super) gamepad_pressed: HashSet<GamepadButton>,
    // Frame rate cap: tiempo objetivo del próximo frame (evita busy loop)
    pub(super) next_frame_at: std::time::Instant,
    pub(super) target_fps: u64,
    pub(super) quit_requested: bool,
    pub(super) cursor_captured: bool,
    /// El cursor se liberó al abrir un menú UI; recapturar al cerrar.
    pub(super) menu_cursor_released: bool,
    /// `true` mientras RMB mantiene capturado el cursor en modo editor (mirar).
    pub(super) editor_fly_capture: bool,
    /// Desplazamiento relativo acumulado desde el press derecho (px aproximados).
    /// Con `CursorGrabMode::Locked` el cursor no se mueve, así que `CursorMoved`
    /// no puede distinguir órbita de click; esto lo suple.
    pub(super) right_click_motion: (f32, f32),
    /// Rect físico del viewport con `ClipCursor` aplicado (editor).
    pub(super) clip_rect: Option<(i32, i32, u32, u32)>,
    /// Filtro Linux/X11 para punteros absolutos de RDP/WSLg y eventos duplicados.
    #[cfg(target_os = "linux")]
    pub(super) x11_mouse_motion: X11MouseMotionFilter,
}

impl App {
    /// Host del editor: el `State` ya existe y comparte el `SharedGpu` de la ventana.
    pub fn new_in_editor(state: crate::engine3d::engine::State) -> Self {
        Self {
            state: Some(state),
            touch_controls: crate::engine3d::touch_controls::TouchControlsState::default(),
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
            injected_taps: Vec::new(),
            gilrs: Gilrs::new().ok(),
            gamepad_pressed: HashSet::new(),
            next_frame_at: std::time::Instant::now(),
            target_fps: 0,
            quit_requested: false,
            cursor_captured: false,
            menu_cursor_released: false,
            editor_fly_capture: false,
            right_click_motion: (0.0, 0.0),
            clip_rect: None,
            #[cfg(target_os = "linux")]
            x11_mouse_motion: X11MouseMotionFilter::default(),
        }
    }

    /// Métricas instantáneas del motor para el overlay del editor.
    pub fn live_frame_metrics(&self) -> Option<LiveFrameMetrics> {
        self.state.as_ref().map(|state| state.live_frame_metrics())
    }

    /// Posición instantánea de la cámara activa para la píldora del editor:
    /// ojo orbital en edición y ojo FP en play (ramifica `camera_world_position`).
    pub fn live_camera_position(&self) -> Option<[f32; 3]> {
        self.state
            .as_ref()
            .map(|state| state.camera_world_position().to_array())
    }

    /// `true` mientras el usuario vuela la cámara del editor (look con RMB,
    /// órbita con MMB o traslación con WASD/Espacio/C).
    pub fn editor_camera_flying(&self) -> bool {
        let Some(state) = self.state.as_ref() else {
            return false;
        };
        if !state.editor_fly_active() {
            return false;
        }
        let (forward, right, up, _) =
            crate::engine3d::config_3d::editor_fly::fly_axes_from_keys(&self.editor_keys);
        self.mouse_right || self.mouse_middle || forward != 0.0 || right != 0.0 || up != 0.0
    }

    /// Sets the independent inspection camera of one agent identity.
    pub fn set_agent_camera(
        &mut self,
        owner: &str,
        eye: [f32; 3],
        target: [f32; 3],
        fov_degrees: f32,
        now_ms: u64,
    ) -> Result<AgentCamera, String> {
        self.state
            .as_mut()
            .ok_or_else(|| "engine is not ready yet".to_string())?
            .set_agent_camera(owner, eye, target, fov_degrees, now_ms)
    }

    /// Clears one agent's camera and its edit-mode frustum.
    pub fn clear_agent_camera(&mut self, owner: &str) -> bool {
        self.state
            .as_mut()
            .is_some_and(|state| state.clear_agent_camera(owner))
    }

    /// Returns one agent's camera and refreshes its TTL.
    pub fn agent_camera(&mut self, owner: &str, now_ms: u64) -> Option<AgentCamera> {
        self.state
            .as_mut()
            .and_then(|state| state.agent_camera(owner, now_ms))
    }

    /// Drops idle agent cameras.
    pub fn prune_agent_cameras(&mut self, now_ms: u64) {
        if let Some(state) = self.state.as_mut() {
            state.prune_agent_cameras(now_ms);
        }
    }

    /// Captures a group of entities synchronously into blueprint placement data.
    pub fn capture_blueprint_group(&self, ids: &[u32]) -> Result<serde_json::Value, String> {
        let state = self
            .state
            .as_ref()
            .ok_or_else(|| "engine is not ready yet".to_string())?;
        let capture = state.capture_blueprint_group(ids)?;
        serde_json::to_value(capture)
            .map_err(|error| format!("could not serialize blueprint group: {error}"))
    }

    /// Instantiates a blueprint from its placement JSON at the given transform.
    pub fn spawn_blueprint_instance(
        &mut self,
        blueprint: &serde_json::Value,
        position: [f32; 3],
        rotation: Option<[f32; 4]>,
        scale: Option<[f32; 3]>,
    ) -> Result<Vec<u32>, String> {
        let meta: crate::engine3d::ipc::BlueprintPlacementMeta =
            serde_json::from_value(blueprint.clone())
                .map_err(|error| format!("invalid blueprint metadata: {error}"))?;
        let preview_path = meta.model.clone().unwrap_or_default();
        let bp = crate::engine3d::config_3d::quick_build::QuickBuildBlueprint::from_placement_meta(
            &meta,
            &preview_path,
        );
        let state = self
            .state
            .as_mut()
            .ok_or_else(|| "engine is not ready yet".to_string())?;
        state.place_blueprint_instance(&bp, position, rotation, scale)
    }

    /// Starts an offscreen PNG from one agent's camera (optionally setting it
    /// atomically first); never moves the user's editor or player camera.
    pub fn begin_agent_camera_png(
        &mut self,
        owner: &str,
        path: &str,
        width: u32,
        height: u32,
        now_ms: u64,
        camera_override: Option<AgentCamera>,
    ) -> Result<(), String> {
        self.state
            .as_mut()
            .ok_or_else(|| "engine is not ready yet".to_string())?
            .begin_agent_camera_png(owner, path, width, height, now_ms, camera_override)
    }

    /// Advances the pending agent camera screenshot without blocking.
    pub fn poll_agent_camera_png(
        &mut self,
    ) -> Option<crate::engine3d::engine::render::AgentCameraPng> {
        self.state
            .as_mut()
            .and_then(|state| state.poll_agent_camera_png())
    }

    pub fn is_preview_playing(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|state| state.is_preview_playing())
    }

    /// `true` mientras el modo play mantiene el cursor capturado (3D FPS).
    pub fn is_cursor_captured(&self) -> bool {
        self.cursor_captured
    }

    /// Esquina de resize HUD bajo el puntero (el editor la traduce a cursor).
    pub fn player_ui_resize_handle_at_pointer(
        &self,
    ) -> Option<rai_engine_core::player_ui::PlayerUiResizeHandle> {
        let state = self.state.as_ref()?;
        let (px, py) = self.last_cursor?;
        state.player_ui_resize_handle_at(px, py)
    }

    /// Moves the engine pointer without waiting for an OS event (the editor
    /// warps the cursor), so a placement ghost appears under it right away.
    pub fn point_cursor_at(&mut self, pixel_x: f32, pixel_y: f32) {
        self.last_cursor = Some((pixel_x, pixel_y));
        if let Some(state) = self.state.as_mut()
            && !state.is_preview_playing()
            && crate::engine3d::config_compat::is_editor_placement_tool(&state.active_tool)
        {
            state.update_tool_overlay_cursor_3d(pixel_x, pixel_y);
        }
    }

    /// Radio del mundo 3D, si el estado ya está creado.
    /// Solo lo consulta el editor tras `world_gen_start`.
    pub fn world_radius(&self) -> Option<f32> {
        self.state
            .as_ref()
            .map(|state| state.world_bounds_3d.radius())
    }

    /// Current save snapshot serialized as the editor's `save_snapshot_ready`
    /// scene payload.
    pub fn save_snapshot_value(&self) -> Option<serde_json::Value> {
        let state = self.state.as_ref()?;
        serde_json::to_value(state.save_snapshot_payload()).ok()
    }
}
