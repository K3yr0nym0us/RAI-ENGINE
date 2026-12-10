//! Fase 1 de la migración del Player UI a egui real: el botón (`Button`) se
//! pinta y se sensa con widgets egui dentro del motor, conviviendo con el
//! render NDC a medida del resto de tipos (Text/Image/Object/TextInput/
//! Range/Select/Radio siguen por el camino viejo hasta migrarlos).
//!
//! Arquitectura del pase:
//! - Un único `egui::Context` del juego (tema mínimo propio en
//!   `apply_game_theme`, con el panel transparente; sin arrastre del crate
//!   de UI del editor) y su propio `egui-ash-renderer` + `EguiTextureSync`
//!   de este crate, creados perezosamente en el primer frame con HUD
//!   visible. Coexisten con los del editor en proceso:
//!   cada renderer sube sus texturas en el mismo command buffer y dibuja en
//!   su pase de *dynamic rendering* con `LOAD` sobre la escena.
//! - El pase va al final de `State::render_into`, inmediatamente después del
//!   pase de escena (`FrameRenderer::record` deja la imagen en
//!   `COLOR_ATTACHMENT_OPTIMAL`, igual que espera el pase egui del editor) y
//!   antes de `finish_present` en standalone. Cubre standalone y embebido
//!   con el mismo código: en embebido el `FrameTarget` es el sub-rect del
//!   viewport, así que el área de dibujo recorta al viewport y las primitivas
//!   se desplazan por el offset del viewport (en puntos) antes de dibujar.
//! - Coordenadas egui siempre *locales al viewport* (0,0 arriba-izquierda en
//!   puntos). El host del editor ya traduce el cursor a píxeles del viewport
//!   antes de reenviarlo, y el standalone usa la ventana entera como
//!   viewport, así que el mismo mapeo sirve en ambos contextos.
//! - El input solo se reenvía al ctx cuando hay menú UI abierto o edición
//!   HUD activa (la misma condición que gobierna el ratón de juego hoy). La
//!   activación por click al soltar, el foco por teclado y los scripts por
//!   key siguen viniendo del flujo existente (`menu.rs`/`common_play.rs`):
//!   el widget egui aporta el render y el hover/pressed visual de egui, sin
//!   disparar un segundo click (su `clicked()` queda como fuente futura).

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use ash::vk;
use egui::epaint::{EllipseShape, Primitive, Shape, StrokeKind};
use egui::{
    Color32, CornerRadius, Event, FontFamily, FontId, Id, Modifiers, PointerButton, RawInput, Rect,
    Sense, Stroke, Vec2, ViewportId, ViewportInfo,
};
use egui_ash_renderer::{
    DynamicRendering, Options, RenderMode, Renderer, allocator::DefaultAllocator,
};
use rai_engine_core::player_ui::config::{HasUiHudRect, UiHudRect};

use super::egui_textures::{EguiTextureSync, PendingTextureOp};
use rai_engine_vulkan::{FRAMES_IN_FLIGHT, FrameTarget, SharedGpu, select::is_srgb_format};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

use super::config::PlayerUiButton;
use crate::engine3d::engine::State;

/// Un botón está migrado a egui si no lleva textura propia: la textura de
/// botón sigue por el camino viejo (ella y su etiqueta) hasta que exista
/// subida de imágenes HUD como texturas egui (fase Image/Object).
pub fn button_uses_egui(btn: &PlayerUiButton) -> bool {
    btn.texture_path
        .as_deref()
        .is_none_or(|path| path.trim().is_empty())
}

/// Cola de input para el ctx egui del juego. Vive siempre en `State` (aunque
/// el ctx aún no exista) para no perder eventos entre la apertura del menú
/// y el primer frame con HUD.
#[derive(Debug)]
pub struct EguiHudInput {
    pub(crate) events: Vec<Event>,
    modifiers: Modifiers,
    /// Última posición del puntero en píxeles físicos del viewport.
    pointer_pos_px: Option<(f32, f32)>,
    /// Píxeles por punto vigente (se refresca en cada pase de render).
    ppp: f32,
    focused: bool,
    /// Claves ya avisadas por log (el snapshot corre cada frame).
    warned: HashSet<String>,
}

impl Default for EguiHudInput {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            modifiers: Modifiers::default(),
            pointer_pos_px: None,
            ppp: 1.0,
            focused: true,
            warned: HashSet::new(),
        }
    }
}

impl EguiHudInput {
    fn points(&self, pos_px: (f32, f32)) -> egui::Pos2 {
        egui::pos2(pos_px.0 / self.ppp, pos_px.1 / self.ppp)
    }

    fn warn_once(&mut self, key: String, message: String) {
        if self.warned.insert(key) {
            log::warn!("{message}");
        }
    }

    /// Traduce un `WindowEvent` del host a eventos egui. El host ya entrega
    /// el cursor en píxeles del viewport (el editor lo traduce; en
    /// standalone la ventana es el viewport).
    pub(crate) fn on_window_event(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let pos_px = (position.x as f32, position.y as f32);
                self.pointer_pos_px = Some(pos_px);
                let pos = self.points(pos_px);
                self.events.push(Event::PointerMoved(pos));
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer_pos_px = None;
                self.events.push(Event::PointerGone);
            }
            WindowEvent::MouseInput { button, state, .. } => {
                let Some(button) = map_pointer_button(*button) else {
                    return;
                };
                let Some(pos_px) = self.pointer_pos_px else {
                    return;
                };
                self.events.push(Event::PointerButton {
                    pos: self.points(pos_px),
                    button,
                    pressed: *state == ElementState::Pressed,
                    modifiers: self.modifiers,
                });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (unit, delta) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        (egui::MouseWheelUnit::Line, egui::vec2(*x, *y))
                    }
                    MouseScrollDelta::PixelDelta(pos) => (
                        egui::MouseWheelUnit::Point,
                        egui::vec2(pos.x as f32, pos.y as f32),
                    ),
                };
                self.events.push(Event::MouseWheel {
                    unit,
                    delta,
                    phase: egui::TouchPhase::Move,
                    modifiers: self.modifiers,
                });
            }
            WindowEvent::KeyboardInput {
                event: key_event, ..
            } => {
                let pressed = key_event.state == ElementState::Pressed;
                if let PhysicalKey::Code(code) = key_event.physical_key
                    && let Some(key) = map_key_code(code)
                {
                    self.events.push(Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed,
                        repeat: key_event.repeat,
                        modifiers: self.modifiers,
                    });
                }
                if pressed
                    && let Some(text) = key_event.text.as_deref()
                    && !text.is_empty()
                    && !self.modifiers.ctrl
                    && !self.modifiers.command
                {
                    self.events.push(Event::Text(text.to_owned()));
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers_from_state(modifiers.state());
                self.events.push(Event::ModifiersChanged(self.modifiers));
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.events.push(Event::Text(text.clone()));
            }
            WindowEvent::Focused(focused) => {
                self.focused = *focused;
            }
            _ => {}
        }
    }
}

fn modifiers_from_state(state: ModifiersState) -> Modifiers {
    let command = state.contains(ModifiersState::CONTROL) || state.contains(ModifiersState::SUPER);
    Modifiers {
        alt: state.contains(ModifiersState::ALT),
        ctrl: state.contains(ModifiersState::CONTROL),
        shift: state.contains(ModifiersState::SHIFT),
        mac_cmd: false,
        command,
    }
}

fn map_pointer_button(button: MouseButton) -> Option<PointerButton> {
    match button {
        MouseButton::Left => Some(PointerButton::Primary),
        MouseButton::Right => Some(PointerButton::Secondary),
        MouseButton::Middle => Some(PointerButton::Middle),
        _ => None,
    }
}

/// Mapeo físico (posición en el teclado) de `KeyCode` a `Key` de egui, como
/// hace el resto del motor con las teclas de juego. Lo no mapeado no llega
/// a egui (ningún widget de la fase 1 lo necesita).
fn map_key_code(code: KeyCode) -> Option<egui::Key> {
    use egui::Key;
    Some(match code {
        KeyCode::ArrowDown => Key::ArrowDown,
        KeyCode::ArrowLeft => Key::ArrowLeft,
        KeyCode::ArrowRight => Key::ArrowRight,
        KeyCode::ArrowUp => Key::ArrowUp,
        KeyCode::Escape => Key::Escape,
        KeyCode::Tab => Key::Tab,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Enter => Key::Enter,
        KeyCode::Space => Key::Space,
        KeyCode::Insert => Key::Insert,
        KeyCode::Delete => Key::Delete,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::KeyA => Key::A,
        KeyCode::KeyB => Key::B,
        KeyCode::KeyC => Key::C,
        KeyCode::KeyD => Key::D,
        KeyCode::KeyE => Key::E,
        KeyCode::KeyF => Key::F,
        KeyCode::KeyG => Key::G,
        KeyCode::KeyH => Key::H,
        KeyCode::KeyI => Key::I,
        KeyCode::KeyJ => Key::J,
        KeyCode::KeyK => Key::K,
        KeyCode::KeyL => Key::L,
        KeyCode::KeyM => Key::M,
        KeyCode::KeyN => Key::N,
        KeyCode::KeyO => Key::O,
        KeyCode::KeyP => Key::P,
        KeyCode::KeyQ => Key::Q,
        KeyCode::KeyR => Key::R,
        KeyCode::KeyS => Key::S,
        KeyCode::KeyT => Key::T,
        KeyCode::KeyU => Key::U,
        KeyCode::KeyV => Key::V,
        KeyCode::KeyW => Key::W,
        KeyCode::KeyX => Key::X,
        KeyCode::KeyY => Key::Y,
        KeyCode::KeyZ => Key::Z,
        KeyCode::Digit0 | KeyCode::Numpad0 => Key::Num0,
        KeyCode::Digit1 | KeyCode::Numpad1 => Key::Num1,
        KeyCode::Digit2 | KeyCode::Numpad2 => Key::Num2,
        KeyCode::Digit3 | KeyCode::Numpad3 => Key::Num3,
        KeyCode::Digit4 | KeyCode::Numpad4 => Key::Num4,
        KeyCode::Digit5 | KeyCode::Numpad5 => Key::Num5,
        KeyCode::Digit6 | KeyCode::Numpad6 => Key::Num6,
        KeyCode::Digit7 | KeyCode::Numpad7 => Key::Num7,
        KeyCode::Digit8 | KeyCode::Numpad8 => Key::Num8,
        KeyCode::Digit9 | KeyCode::Numpad9 => Key::Num9,
        KeyCode::F1 => Key::F1,
        KeyCode::F2 => Key::F2,
        KeyCode::F3 => Key::F3,
        KeyCode::F4 => Key::F4,
        KeyCode::F5 => Key::F5,
        KeyCode::F6 => Key::F6,
        KeyCode::F7 => Key::F7,
        KeyCode::F8 => Key::F8,
        KeyCode::F9 => Key::F9,
        KeyCode::F10 => Key::F10,
        KeyCode::F11 => Key::F11,
        KeyCode::F12 => Key::F12,
        KeyCode::Minus => Key::Minus,
        KeyCode::Equal => Key::Equals,
        KeyCode::BracketLeft => Key::OpenBracket,
        KeyCode::BracketRight => Key::CloseBracket,
        KeyCode::Semicolon => Key::Semicolon,
        KeyCode::Quote => Key::Quote,
        KeyCode::Backslash => Key::Backslash,
        KeyCode::Comma => Key::Comma,
        KeyCode::Period => Key::Period,
        KeyCode::Slash => Key::Slash,
        KeyCode::Backquote => Key::Backtick,
        _ => return None,
    })
}

/// Tema visual y fuentes del HUD del juego.
///
/// Valores mínimos copiados de `crates/ui/src/theme.rs` (`apply` e
/// `install_fonts`, sin Phosphor: son iconos del editor, no del juego) para
/// que el binario standalone no arrastre el crate de UI del editor. Las
/// fuentes salen de `rai_engine_core::embedded_fonts` (infra compartida del
/// motor, ningún crate de editor). El panel es transparente: el HUD se
/// compone sobre la escena 3D, no sobre un fondo de ventana.
fn apply_game_theme(ctx: &egui::Context) {
    install_game_fonts(ctx);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = Color32::from_rgb(0x09, 0x0b, 0x18);
        visuals.faint_bg_color = Color32::from_rgb(0x0f, 0x12, 0x25);
        visuals.extreme_bg_color = Color32::from_rgb(0x1f, 0x22, 0x37);
        visuals.override_text_color = Some(Color32::from_rgb(0xee, 0xf2, 0xff));
        visuals.selection.bg_fill = Color32::from_rgb(0x03, 0x55, 0xc4);
        visuals.hyperlink_color = Color32::from_rgb(0x4a, 0x90, 0xe8);
        let border = Stroke::new(1.0, Color32::from_rgb(0x2c, 0x31, 0x52));
        visuals.widgets.noninteractive.bg_stroke = border;
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x12, 0x16, 0x2b);
        visuals.widgets.inactive.bg_stroke = border;
        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.animation_time = 0.20;
        style.interaction.show_tooltips_only_when_still = false;
        style.interaction.tooltip_delay = 0.0;
        style.interaction.tooltip_grace_time = 0.0;
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(13.5));
        style
            .text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(12.0));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    });
}

/// Fuentes del HUD del juego: Inter (Regular/Bold según peso) como
/// proporcional, con el fallback multilengüe empaquetado en core. Sin el
/// orden JP preferente del editor: la familia incluye ambas Noto y el
/// orden solo afecta a glifos solapados SC/JP.
fn install_game_fonts(ctx: &egui::Context) {
    use rai_engine_core::embedded_fonts as fonts_data;

    let mut fonts = egui::FontDefinitions::default();
    let insert = |fonts: &mut egui::FontDefinitions, name: &str, data: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(egui::FontData::from_static(data)));
    };
    insert(&mut fonts, "inter-regular", fonts_data::INTER_REGULAR);
    insert(&mut fonts, "inter-bold", fonts_data::INTER_BOLD);
    insert(&mut fonts, "Noto Sans SC", fonts_data::NOTO_SANS_SC_MEDIUM);
    insert(
        &mut fonts,
        "Noto Sans SC Bold",
        fonts_data::NOTO_SANS_SC_BOLD,
    );
    insert(&mut fonts, "Noto Sans JP", fonts_data::NOTO_SANS_JP_MEDIUM);
    insert(
        &mut fonts,
        "Noto Sans JP Bold",
        fonts_data::NOTO_SANS_JP_BOLD,
    );
    insert(&mut fonts, "Noto Sans Hebrew", fonts_data::NOTO_SANS_HEBREW);
    insert(&mut fonts, "Noto Sans Arabic", fonts_data::NOTO_SANS_ARABIC);
    insert(&mut fonts, "Fira Mono", fonts_data::FIRA_MONO);

    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.clear();
        family.push("inter-regular".to_owned());
        family.push("Noto Sans SC".to_owned());
        family.push("Noto Sans JP".to_owned());
        family.push("Noto Sans Hebrew".to_owned());
        family.push("Noto Sans Arabic".to_owned());
        family.push("NotoEmoji-Regular".to_owned());
        family.push("emoji-icon-font".to_owned());
    }
    fonts.families.insert(
        FontFamily::Name("rai-bold".into()),
        vec![
            "inter-bold".to_owned(),
            "inter-regular".to_owned(),
            "Noto Sans SC Bold".to_owned(),
            "Noto Sans JP Bold".to_owned(),
            "Noto Sans Hebrew".to_owned(),
            "Noto Sans Arabic".to_owned(),
            "NotoEmoji-Regular".to_owned(),
            "emoji-icon-font".to_owned(),
        ],
    );
    if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
        family.clear();
        family.push("Hack".to_owned());
        family.push("Fira Mono".to_owned());
        family.push("Noto Sans SC".to_owned());
        family.push("Noto Sans JP".to_owned());
        family.push("Noto Sans Hebrew".to_owned());
        family.push("Noto Sans Arabic".to_owned());
        family.push("inter-regular".to_owned());
        family.push("NotoEmoji-Regular".to_owned());
        family.push("emoji-icon-font".to_owned());
    }
    ctx.set_fonts(fonts);
}

/// Contexto egui del juego + renderer Vulkan. Se crea una vez, en el primer
/// frame con HUD visible; si la creación falla se marca no disponible y el
/// HUD sigue por el camino viejo sin reintentar cada frame.
pub struct EguiHud {
    ctx: egui::Context,
    renderer: Renderer<DefaultAllocator>,
    textures: EguiTextureSync,
    pending: Vec<PendingTextureOp>,
    started: Instant,
    registered_fonts: HashSet<String>,
}

impl EguiHud {
    fn new(gpu: &SharedGpu) -> Result<Self, String> {
        let ctx = egui::Context::default();
        apply_game_theme(&ctx);
        // Frame de calentamiento: carga las fuentes del tema (el acceso a
        // `ctx.fonts()` para registrar fuentes de proyecto exige un run
        // previo) y deja el delta de la textura de fuentes en `pending`.
        let mut warmup = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1.0, 1.0))),
                ..RawInput::default()
            },
            |_| {},
        );
        let mut pending: Vec<PendingTextureOp> = Vec::new();
        let frees: Vec<_> = warmup.textures_delta.free.drain().collect();
        let sets: Vec<_> = warmup.textures_delta.set.drain().collect();
        EguiTextureSync::stash_skipped(&mut pending, sets, frees);

        let format = gpu.swapchain_format();
        let renderer = Renderer::with_default_allocator(
            gpu.instance(),
            gpu.physical_device(),
            gpu.device().clone(),
            RenderMode::DynamicRendering(DynamicRendering {
                color_attachment_format: format,
                depth_attachment_format: None,
                stencil_attachment_format: None,
            }),
            Options {
                in_flight_frames: FRAMES_IN_FLIGHT,
                enable_depth_test: false,
                enable_depth_write: false,
                srgb_framebuffer: is_srgb_format(format),
            },
        )
        .map_err(|error| format!("No se pudo crear el renderer egui del HUD: {error}"))?;
        let textures = EguiTextureSync::new(gpu.clone())?;
        Ok(Self {
            ctx,
            renderer,
            textures,
            pending,
            started: Instant::now(),
            registered_fonts: HashSet::new(),
        })
    }

    /// Registra una fuente de proyecto (mismo archivo que carga el
    /// `TextSystem` vía i18n) en el atlas egui, una sola vez por ruta.
    fn register_font(&mut self, path: &str, alias: &str) {
        if self.registered_fonts.contains(path) {
            return;
        }
        let Ok(bytes) = std::fs::read(path) else {
            log::warn!("[player-ui] no se pudo leer la fuente del botón: {path}");
            return;
        };
        let mut definitions = self.ctx.fonts(|fonts| fonts.definitions().clone());
        definitions.font_data.insert(
            alias.to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        let mut family = vec![alias.to_owned()];
        if let Some(fallback) = definitions.families.get(&FontFamily::Proportional) {
            family.extend(fallback.iter().cloned());
        }
        definitions
            .families
            .insert(FontFamily::Name(alias.into()), family);
        self.ctx.set_fonts(definitions);
        self.registered_fonts.insert(path.to_owned());
    }
}

/// Datos ya resueltos de un botón para pintar en un frame (sin referencias
/// al `State`: el closure de egui no puede pedir prestados los mapas).
struct ButtonDraw {
    id: u32,
    rect: Rect,
    shape_type: String,
    corner_radius: f32,
    border_weight: f32,
    border_color: Color32,
    fill_base: Color32,
    fill_hover: Option<Color32>,
    fill_pressed: Option<Color32>,
    text: String,
    text_base: Color32,
    text_hover: Option<Color32>,
    text_pressed: Option<Color32>,
    font_id: FontId,
    legacy_focused: bool,
    legacy_pressed: bool,
    outline_width: f32,
}

fn color32(color: [f32; 4]) -> Color32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        channel(color[3]),
    )
}

/// Fondo/tinta efectiva por estado, con la misma cascada que el render
/// viejo: `pressed` → `hover` → base (ver `state_background_color` en core
/// y `effective_button_fill` en `button_render`).
fn state_color(
    base: Color32,
    hover: Option<Color32>,
    pressed: Option<Color32>,
    hovered: bool,
    is_pressed: bool,
) -> Color32 {
    if is_pressed && let Some(color) = pressed {
        return color;
    }
    if hovered && let Some(color) = hover {
        return color;
    }
    base
}

/// Rect NDC (centro+tamaño) a rect egui en puntos del viewport.
/// `viewport_pts` es el tamaño del viewport en puntos (px / ppp).
fn ndc_rect_to_points(rect: UiHudRect, viewport_pts: Vec2) -> Rect {
    let x = (rect.center_x - rect.width * 0.5 + 1.0) * 0.5 * viewport_pts.x;
    let y = (1.0 - (rect.center_y + rect.height * 0.5)) * 0.5 * viewport_pts.y;
    Rect::from_min_size(
        egui::pos2(x, y),
        egui::vec2(
            rect.width.max(0.0) * 0.5 * viewport_pts.x,
            rect.height.max(0.0) * 0.5 * viewport_pts.y,
        ),
    )
}

const HOVER_OUTLINE_COLOR: [f32; 4] = [0.35, 0.75, 1.0, 0.95];

/// egui 0.36 guarda el radio de esquina en puntos como `u8`.
fn corner_radius(radius_pts: f32) -> CornerRadius {
    CornerRadius::same(radius_pts.round().clamp(0.0, 255.0) as u8)
}

impl State {
    /// `true` cuando el ctx egui del juego debe recibir input: menú UI
    /// abierto en play o edición HUD (misma condición que el ratón de
    /// juego en `host.rs`).
    pub fn egui_hud_input_active(&self) -> bool {
        self.ui_menu_open() || self.player_ui_edit_active
    }

    /// Reenvía un evento de ventana al HUD egui si el input está activo.
    pub fn egui_hud_on_window_event(&mut self, event: &WindowEvent) {
        if self.egui_hud_input_active() {
            self.egui_hud_input.on_window_event(event);
        }
    }

    /// Snapshot de los botones migrados de la pantalla activa, en el orden
    /// de dibujo del HUD. Resuelve i18n/fuentes y devuelve además las
    /// fuentes de proyecto a registrar en egui esta frame.
    fn egui_button_snapshot(
        &mut self,
        viewport_pts: Vec2,
        ppp: f32,
    ) -> (Vec<ButtonDraw>, Vec<(String, String)>) {
        let Some(key) = self.player_ui_screen_key() else {
            return (Vec::new(), Vec::new());
        };
        let buttons = self
            .player_ui_buttons
            .get(&key)
            .cloned()
            .unwrap_or_default();
        // El orden entremezcla tipos (z): se respeta el orden de dibujo
        // relativo entre botones; el resto de tipos sigue en NDC y este
        // pase va encima de la escena (ver limitaciones de la fase 1).
        let text_boxes = self
            .player_ui_text_boxes
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let images = self.player_ui_images.get(&key).cloned().unwrap_or_default();
        let objects = self
            .player_ui_objects
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let draw_order =
            super::hud_layers::hud_draw_order(&text_boxes, &buttons, &images, &objects);
        let focused_key = self.player_ui_menu_focused_key.clone();
        let pressed_key = self.player_ui_menu_pressed_key.clone();
        let vh_pts = viewport_pts.y;
        let round_scale = vh_pts / super::config::HUD_REFERENCE_HEIGHT_PX;
        let mut draws = Vec::new();
        let mut fonts = Vec::new();
        for layer in &draw_order {
            if layer.kind != super::hud_layers::HudLayerKind::Button {
                continue;
            }
            let btn = &buttons[layer.index];
            if !button_uses_egui(btn) || !(self.player_ui_edit_active || btn.visible) {
                continue;
            }
            let text = match self.i18n.resolve(&btn.text) {
                Ok(resolved) => resolved.display,
                Err(_) => {
                    self.egui_hud_input.warn_once(
                        format!("text:{}", btn.id),
                        format!(
                            "[player-ui] no se pudo resolver texto para botón {}",
                            btn.id
                        ),
                    );
                    String::new()
                }
            };
            let (family, register) = if btn.font_path.trim().is_empty() {
                (FontFamily::Proportional, None)
            } else {
                match self.i18n.ensure_font(&btn.font_path, &btn.font_name) {
                    Ok(rai_engine_core::text::FontFamily::Custom(alias)) => {
                        let register = Some((btn.font_path.clone(), alias.clone()));
                        (FontFamily::Name(alias.into()), register)
                    }
                    Ok(_) => (FontFamily::Proportional, None),
                    Err(error) => {
                        self.egui_hud_input.warn_once(
                            format!("font:{}", btn.font_path),
                            format!(
                                "[player-ui] no se pudo cargar fuente para botón {}: {error}",
                                btn.id
                            ),
                        );
                        (FontFamily::Proportional, None)
                    }
                }
            };
            if let Some(register) = register {
                fonts.push(register);
            }
            let font_size_pts = btn.font_size * round_scale;
            let mut fill_base = btn.background_color;
            fill_base[3] *= btn.transparency_background.clamp(0.0, 1.0);
            let mut text_base = btn.text_color;
            text_base[3] *= btn.transparency_text.clamp(0.0, 1.0);
            let rect = ndc_rect_to_points(btn.ui_hud_rect(), viewport_pts);
            let corner_radius = (btn.round.clamp(0.0, 64.0) * round_scale)
                .min(rect.width() * 0.5)
                .min(rect.height() * 0.5)
                .max(0.0);
            // Misma regla que `button_matches_focus_key` del camino viejo.
            let legacy_focused =
                !btn.key.is_empty() && focused_key.as_deref() == Some(btn.key.as_str());
            let legacy_pressed =
                pressed_key.as_deref() == Some(btn.key.as_str()) && !btn.key.is_empty();
            draws.push(ButtonDraw {
                id: btn.id,
                rect,
                shape_type: btn.shape_type.clone(),
                corner_radius,
                border_weight: (btn.border_weight * round_scale).max(0.0),
                border_color: color32(btn.border_color),
                fill_base: color32(fill_base),
                fill_hover: btn.hover_background_color.map(color32),
                fill_pressed: btn.pressed_background_color.map(color32),
                text,
                text_base: color32(text_base),
                text_hover: btn.hover_text_color.map(color32),
                text_pressed: btn.pressed_text_color.map(color32),
                font_id: FontId::new(font_size_pts.max(1.0), family),
                legacy_focused,
                legacy_pressed,
                outline_width: 1.0 / ppp.max(0.01),
            });
        }
        (draws, fonts)
    }

    /// Pase egui del juego tras grabar la escena en `frame` (mismo command
    /// buffer). Nunca propaga error: si egui falla se loguea y la escena se
    /// presenta sin la capa egui (el HUD viejo de no migrados sigue ahí).
    pub fn render_egui_hud(&mut self, frame: &FrameTarget) {
        if self.egui_hud_unavailable {
            self.egui_hud_input.events.clear();
            return;
        }
        let hud_visible = self.player_ui_hud_visible();
        if self.egui_hud.is_none() {
            if !hud_visible {
                self.egui_hud_input.events.clear();
                return;
            }
            match EguiHud::new(&self.vulkan) {
                Ok(hud) => self.egui_hud = Some(hud),
                Err(error) => {
                    log::error!("[player-ui] HUD egui no disponible: {error}");
                    self.egui_hud_unavailable = true;
                    self.egui_hud_input.events.clear();
                    return;
                }
            }
        }

        let ppp = self.window.scale_factor() as f32;
        let ppp = if ppp > 0.0 { ppp } else { 1.0 };
        self.egui_hud_input.ppp = ppp;
        let viewport_pts = egui::vec2(
            frame.extent.width as f32 / ppp,
            frame.extent.height as f32 / ppp,
        );
        let (draws, fonts) = if hud_visible {
            self.egui_button_snapshot(viewport_pts, ppp)
        } else {
            (Vec::new(), Vec::new())
        };
        let interact = self.preview_playing && !self.player_ui_edit_active && self.ui_menu_open();
        let menu_open = self.ui_menu_open();

        let events = std::mem::take(&mut self.egui_hud_input.events);
        let focused = self.egui_hud_input.focused;
        let command = frame.command;
        let slot = frame.slot;
        let color_view = frame.color_view;
        let area = vk::Rect2D {
            offset: frame.offset,
            extent: frame.extent,
        };
        let offset_pts = egui::vec2(frame.offset.x as f32 / ppp, frame.offset.y as f32 / ppp);
        let device = self.vulkan.device().clone();
        let full_extent = self.vulkan.extent();

        let hud = self.egui_hud.as_mut().expect("HUD egui creado arriba");
        for (path, alias) in &fonts {
            hud.register_font(path, alias);
        }

        let mut viewports = egui::ViewportIdMap::default();
        viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                native_pixels_per_point: Some(ppp),
                ..ViewportInfo::default()
            },
        );
        let raw_input = RawInput {
            viewport_id: ViewportId::ROOT,
            viewports,
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, viewport_pts)),
            time: Some(hud.started.elapsed().as_secs_f64()),
            predicted_dt: 1.0 / 60.0,
            events,
            focused,
            ..RawInput::default()
        };
        let mut full_output = hud.ctx.run_ui(raw_input, |ui| {
            for btn in &draws {
                draw_button_widget(ui, btn, interact, menu_open);
            }
        });
        let texture_sets: Vec<(egui::TextureId, Vec<egui::epaint::ImageDelta>)> = full_output
            .textures_delta
            .set
            .drain()
            .map(|(id, deltas)| (id, deltas.into_iter().collect()))
            .collect();
        let texture_frees: Vec<egui::TextureId> = full_output.textures_delta.free.drain().collect();
        // `platform_output` no se aplica a propósito: en embebido el cursor
        // y el portapapeles son del ctx del editor en la misma ventana.
        let mut primitives = hud
            .ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        if let Err(error) = hud.textures.apply(
            &mut hud.renderer,
            command,
            slot,
            &mut hud.pending,
            texture_sets,
        ) {
            log::error!("[player-ui] no se pudieron subir texturas egui del HUD: {error}");
            hud.textures.queue_frees(slot, &texture_frees);
            return;
        }
        hud.textures.remap(&mut primitives);
        hud.textures.queue_frees(slot, &texture_frees);
        if primitives.is_empty() {
            return;
        }
        // Las primitivas van en puntos del viewport; el renderer dibuja en
        // espacio de ventana completa (viewport en (0,0) con la extensión
        // del swapchain), así que en embebido hay que desplazarlas por el
        // offset físico del viewport convertido a puntos. El área de
        // dibujo de abajo recorta al sub-rect real.
        if offset_pts != Vec2::ZERO {
            for primitive in &mut primitives {
                primitive.clip_rect = primitive.clip_rect.translate(offset_pts);
                match &mut primitive.primitive {
                    Primitive::Mesh(mesh) => {
                        for vertex in &mut mesh.vertices {
                            vertex.pos += offset_pts;
                        }
                    }
                    Primitive::Callback(callback) => {
                        callback.rect = callback.rect.translate(offset_pts);
                    }
                }
            }
        }

        unsafe {
            let attachment = vk::RenderingAttachmentInfo::default()
                .image_view(color_view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::STORE);
            let rendering = vk::RenderingInfo::default()
                .render_area(area)
                .layer_count(1)
                .color_attachments(std::slice::from_ref(&attachment));
            device.cmd_begin_rendering(command, &rendering);
        }
        if let Err(error) = hud.renderer.cmd_draw(
            command,
            full_extent,
            full_output.pixels_per_point,
            &primitives,
        ) {
            log::error!("[player-ui] no se pudo grabar el HUD egui: {error}");
        }
        unsafe {
            device.cmd_end_rendering(command);
        }
    }
}

/// Widget de botón del HUD: interacción real de egui (`interact`) + pintado
/// exacto de la caja del catálogo (forma, fondo/borde por estado y etiqueta
/// centrada). En edición o sin menú el widget solo sensa hover (la
/// manipulación es del editor, como hasta ahora).
fn draw_button_widget(ui: &mut egui::Ui, btn: &ButtonDraw, interact: bool, menu_open: bool) {
    let sense = if interact {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(btn.rect, Id::new(("hud_button", btn.id)), sense);
    let hovered = btn.legacy_focused || (interact && response.hovered());
    let pressed = btn.legacy_pressed || (interact && response.is_pointer_button_down_on());
    let fill = state_color(
        btn.fill_base,
        btn.fill_hover,
        btn.fill_pressed,
        hovered,
        pressed,
    );
    let text_color = state_color(
        btn.text_base,
        btn.text_hover,
        btn.text_pressed,
        hovered,
        pressed,
    );
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    let border =
        (btn.border_weight > 0.0).then(|| Stroke::new(btn.border_weight, btn.border_color));
    let rect_radius = if is_rect_shape(&btn.shape_type) {
        btn.corner_radius
    } else {
        0.0
    };
    match btn.shape_type.as_str() {
        "circle" => {
            painter.add(Shape::Ellipse(EllipseShape {
                center: btn.rect.center(),
                radius: btn.rect.size() * 0.5,
                fill,
                stroke: Stroke::NONE,
                angle: 0.0,
            }));
        }
        "diamond" => {
            let rect = btn.rect;
            painter.add(Shape::convex_polygon(
                vec![
                    egui::pos2(rect.center().x, rect.min.y),
                    egui::pos2(rect.max.x, rect.center().y),
                    egui::pos2(rect.center().x, rect.max.y),
                    egui::pos2(rect.min.x, rect.center().y),
                ],
                fill,
                Stroke::NONE,
            ));
        }
        "triangle" => {
            let rect = btn.rect;
            painter.add(Shape::convex_polygon(
                vec![
                    egui::pos2(rect.center().x, rect.min.y),
                    egui::pos2(rect.min.x, rect.max.y),
                    egui::pos2(rect.max.x, rect.max.y),
                ],
                fill,
                Stroke::NONE,
            ));
        }
        _ => {
            painter.add(Shape::rect_filled(
                btn.rect,
                corner_radius(btn.corner_radius),
                fill,
            ));
        }
    }
    if let Some(stroke) = border {
        // El camino viejo dibuja el marco rectangular también en las formas
        // no rectangulares; se conserva esa paridad.
        painter.add(Shape::rect_stroke(
            btn.rect,
            corner_radius(rect_radius),
            stroke,
            StrokeKind::Inside,
        ));
    }
    if menu_open && hovered {
        // Contorno azul de foco del menú (el mismo tono que
        // `append_button_hover_outline` en el camino viejo).
        painter.add(Shape::rect_stroke(
            btn.rect,
            corner_radius(rect_radius),
            Stroke::new(btn.outline_width, color32(HOVER_OUTLINE_COLOR)),
            StrokeKind::Inside,
        ));
    }
    if !btn.text.trim().is_empty() {
        let text_painter = painter.with_clip_rect(btn.rect);
        let galley = text_painter.layout(
            btn.text.clone(),
            btn.font_id.clone(),
            text_color,
            btn.rect.width().max(1.0),
        );
        let pos = btn.rect.center() - galley.size() * 0.5;
        text_painter.galley(pos, galley, text_color);
    }
}

fn is_rect_shape(shape_type: &str) -> bool {
    !matches!(shape_type, "circle" | "diamond" | "triangle")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_button(texture_path: Option<&str>) -> PlayerUiButton {
        PlayerUiButton {
            id: 1,
            key: "play".to_string(),
            visible: true,
            script_rhai: String::new(),
            shape_type: "rect".to_string(),
            round: 4.0,
            background_color: [0.0, 0.0, 0.0, 1.0],
            texture_path: texture_path.map(str::to_owned),
            transparency_background: 1.0,
            text: rai_engine_core::i18n::TextValue::literal("Play"),
            text_color: [1.0, 1.0, 1.0, 1.0],
            transparency_text: 1.0,
            hover_background_color: None,
            pressed_background_color: None,
            hover_text_color: None,
            pressed_text_color: None,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 30.0,
            padding_x: 12.0,
            padding_y: 12.0,
            border_color: [0.25, 0.52, 0.92, 1.0],
            border_weight: 1.4,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
            source_aspect: 4.0,
            z_index: 0,
            locked: false,
        }
    }

    #[test]
    fn only_untextured_buttons_migrate_to_egui() {
        assert!(button_uses_egui(&test_button(None)));
        assert!(button_uses_egui(&test_button(Some(""))));
        assert!(!button_uses_egui(&test_button(Some("btn.png"))));
    }

    #[test]
    fn ndc_rect_maps_to_viewport_points_top_left() {
        let rect = UiHudRect {
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
        };
        let points = ndc_rect_to_points(rect, egui::vec2(1000.0, 800.0));
        assert!((points.min.x - 410.0).abs() < 1e-4, "x={}", points.min.x);
        assert!((points.min.y - 382.0).abs() < 1e-4, "y={}", points.min.y);
        // 0.36 NDC de ancho sobre un rango NDC de 2.0 → 18 % de 1000 px.
        assert!((points.width() - 180.0).abs() < 1e-4);
        assert!((points.height() - 36.0).abs() < 1e-4);
        // Un rect pegado a la esquina superior derecha NDC (1, 1) toca el
        // borde superior y el derecho del viewport.
        let corner = ndc_rect_to_points(
            UiHudRect {
                center_x: 0.9,
                center_y: 0.9,
                width: 0.2,
                height: 0.2,
            },
            egui::vec2(1000.0, 800.0),
        );
        assert!((corner.max.x - 1000.0).abs() < 1e-4);
        assert!(corner.min.y.abs() < 1e-4);
    }

    #[test]
    fn color32_clamps_channels() {
        assert_eq!(
            color32([1.5, -0.5, 0.5, 1.0]),
            Color32::from_rgba_unmultiplied(255, 0, 128, 255)
        );
    }

    #[test]
    fn state_color_falls_back_pressed_to_hover_to_base() {
        let base = Color32::BLACK;
        let hover = Color32::WHITE;
        assert_eq!(state_color(base, Some(hover), None, true, true), hover);
        assert_eq!(state_color(base, Some(hover), None, false, false), base);
        let pressed = Color32::RED;
        assert_eq!(
            state_color(base, Some(hover), Some(pressed), true, true),
            pressed
        );
        assert_eq!(
            state_color(base, Some(hover), Some(pressed), true, false),
            hover
        );
    }

    #[test]
    fn key_mapping_covers_menu_and_typing_keys() {
        assert_eq!(map_key_code(KeyCode::Enter), Some(egui::Key::Enter));
        assert_eq!(map_key_code(KeyCode::Escape), Some(egui::Key::Escape));
        assert_eq!(map_key_code(KeyCode::ArrowDown), Some(egui::Key::ArrowDown));
        assert_eq!(map_key_code(KeyCode::KeyA), Some(egui::Key::A));
        assert_eq!(map_key_code(KeyCode::Digit3), Some(egui::Key::Num3));
        assert_eq!(map_key_code(KeyCode::F5), Some(egui::Key::F5));
        assert_eq!(map_key_code(KeyCode::Space), Some(egui::Key::Space));
        assert_eq!(map_key_code(KeyCode::AltLeft), None);
    }
}
