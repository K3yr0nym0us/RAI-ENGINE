//! HUD del juego en egui real (migración completa): todos los tipos del
//! Player UI (Text, Button con/sin textura, Image, TextInput, Range, Select,
//! RadioGroup y Object) se pintan y se sensan con widgets/painter de egui en
//! este pase, en orden `z_index` entremezclado. No hay camino NDC de dibujo
//! ni de hit-test para estos tipos: la interacción sale de la `Response` de
//! egui (`clicked()`, `changed()`, foco de teclado).
//!
//! Arquitectura del pase:
//! - Un único `egui::Context` del juego (tema mínimo propio en
//!   `apply_game_theme`, con el panel transparente; sin arrastre del crate
//!   de UI del editor) y su propio `egui-ash-renderer` + `EguiTextureSync`
//!   de este crate, creados perezosamente en el primer frame con HUD
//!   visible. Coexisten con los del editor en proceso: cada renderer sube
//!   sus texturas en el mismo command buffer y dibuja en su pase de
//!   *dynamic rendering* con `LOAD` sobre la escena.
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
//! - Cada elemento vive en un `Ui` hijo (Id estable pantalla+tipo+id) en la
//!   misma capa del pase, registrados en orden ascendente de `z_index`
//!   (último registrado encima, también para el hit-test de egui). Nada de
//!   `Area` por elemento: su apilado persiste entre frames y no seguía al
//!   `z_index` editado. El popup de un Select es un Area interno de egui
//!   sobre el tema del juego.
//! - Interacción real solo en play con el menú abierto
//!   (`preview_playing && !edit_active && ui_menu_open`): en edición los
//!   widgets se dibujan sin capturar (TextEdit no interactivo, Slider/Radio
//!   deshabilitados o con la salida ignorada, ComboBox sustituido por la
//!   caja cerrada pintada) para no pelear con el gizmo/drag del editor.
//!   En play con menú se componen dos capas (ver
//!   `player_ui_render_screen_layers`): la pantalla del jugador debajo, con
//!   `interact = false` por item (visible pero sin clicks ni cambios), y la
//!   del menú encima, interactiva; al cerrar el menú queda solo el jugador
//!   con su comportamiento habitual (sin interacción egui en play). El panel
//!   contenedor del inventario (`inventory_panel`) es pasivo también en la
//!   capa de menú: sin hover/pressed/click/foco y con su Area en
//!   `Order::Background` no interactuable, para que un click en su zona
//!   vacía nunca la eleve sobre las casillas (en edición no es pasivo).
//! - Foco de teclado: solo los TextEdit conservan el foco egui (para
//!   teclear). La navegación de menú con flechas/Enter/Espacio/mando sigue
//!   en `menu.rs` (estado `player_ui_menu_focused_key`, sin hit-test): los
//!   botones usan `Sense::CLICK` (no enfocable) para que egui nunca
//!   dispare una segunda activación por teclado, y Slider/Select/Radio
//!   sueltan el foco tras cada frame. El hover de ratón sincroniza ese
//!   foco de menú por borde de entrada (como el viejo `menu_hover_at`).
//! - Clicks de ratón: `clicked()` de egui (soltar sobre el mismo widget).
//!   Text/Image/Object sensan click en su rect (el bbox en Object) para
//!   bloquear lo que haya debajo y disparar `on_ui_click("<id>")` igual
//!   que el viejo `menu_click_at`; su dibujo no va por aquí (Text/Image en
//!   painter, Object en su pase NDC de siempre: ver abajo).
//! - Object (`PlayerUiObject`) es un polígono NDC: se compone fuera del
//!   pase egui (relleno en el overlay gizmo y textura en el atlas HUD, como
//!   hasta ahora, sin doble dibujo). El pase egui solo reserva su bbox en
//!   el orden z (bloqueo de click y hueco en la pila), sin pintar encima.
//! - Portapapeles del SO (arboard): el `OutputCommand::CopyText` de egui se
//!   escribe al portapapeles; Ctrl/Cmd+V se traduce a `Event::Paste` con
//!   el texto del SO (con respaldo interno si el SO no está disponible).
//! - Cursor: el `cursor_icon` de `PlatformOutput` se aplica a la ventana
//!   (en play; en embebido el cursor final lo fija el pase egui del editor,
//!   que va después en el mismo frame).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use ash::vk;
use egui::epaint::{EllipseShape, Primitive, Shape, StrokeKind};
use egui::{
    Color32, CornerRadius, Event, FontFamily, FontId, Id, Modifiers, OutputCommand, PointerButton,
    RawInput, Rect, RichText, Sense, Stroke, TextureId, Vec2, ViewportId, ViewportInfo,
};
use egui_ash_renderer::{
    DynamicRendering, Options, RenderMode, Renderer, allocator::DefaultAllocator,
};
use rai_engine_core::i18n::TextValue;
use rai_engine_core::player_ui::config::{
    HasUiHudRect, PlayerUiButton, UiHudRect, effective_hud_rect, quantize_range_value,
};
use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget as HitTarget;

use super::egui_textures::{EguiTextureSync, PendingTextureOp};
use super::object::ui_hud_rect_from_vertices;
use rai_engine_vulkan::{FRAMES_IN_FLIGHT, FrameTarget, SharedGpu, select::is_srgb_format};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

use crate::engine3d::engine::State;

/// Cola de input para el ctx egui del juego. Vive siempre en `State` (aunque
/// el ctx aún no exista) para no perder eventos entre la apertura del menú
/// y el primer frame con HUD.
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
    /// Portapapeles del SO perezoso (arboard); `None` si no está disponible.
    clipboard: Option<arboard::Clipboard>,
    /// Último texto copiado por el HUD (respaldo si el SO no responde).
    clipboard_fallback: String,
    /// Clave del botón bajo el cursor en el último pase interactivo
    /// (detección de borde para sincronizar el foco de menú).
    hovered_button_key: Option<String>,
    /// Widget egui enfocado en el último pase (un TextEdit en play).
    focused_widget_id: Option<Id>,
    /// Último cursor aplicado a la ventana.
    cursor_icon: Option<egui::CursorIcon>,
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
            clipboard: None,
            clipboard_fallback: String::new(),
            hovered_button_key: None,
            focused_widget_id: None,
            cursor_icon: None,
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

    /// Texto del portapapeles del SO para pegar (Ctrl/Cmd+V); si el SO no
    /// responde se usa el último copiado dentro del HUD.
    fn read_clipboard(&mut self) -> Option<String> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        if let Some(clipboard) = self.clipboard.as_mut()
            && let Ok(text) = clipboard.get_text()
            && !text.is_empty()
        {
            self.clipboard_fallback.clone_from(&text);
            return Some(text);
        }
        (!self.clipboard_fallback.is_empty()).then(|| self.clipboard_fallback.clone())
    }

    /// Texto a pegar para una tecla física: solo Ctrl/Cmd+V pulsado.
    fn paste_text_for(&mut self, pressed: bool, physical_key: PhysicalKey) -> Option<String> {
        if pressed
            && (self.modifiers.ctrl || self.modifiers.command)
            && matches!(physical_key, PhysicalKey::Code(KeyCode::KeyV))
        {
            self.read_clipboard()
        } else {
            None
        }
    }

    /// Escribe al portapapeles del SO lo que egui copió (`CopyText`).
    fn write_clipboard(&mut self, text: &str) {
        self.clipboard_fallback = text.to_owned();
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        if let Some(clipboard) = self.clipboard.as_mut() {
            let _ = clipboard.set_text(text.to_owned());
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
                // Ctrl/Cmd+V: egui espera que el host traduzca el atajo a
                // `Event::Paste` con el texto del portapapeles (como hace
                // egui-winit); el resto de atajos (copiar/cortar) los
                // resuelve el propio TextEdit desde `Event::Key`.
                let paste_text = self.paste_text_for(pressed, key_event.physical_key);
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
                if let Some(text) = paste_text
                    && !text.is_empty()
                {
                    self.events.push(Event::Paste(text));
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
/// hace el resto del motor con las teclas de juego.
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
/// frame con HUD visible; si la creación falla se marca no disponible.
pub struct EguiHud {
    ctx: egui::Context,
    renderer: Renderer<DefaultAllocator>,
    textures: EguiTextureSync,
    pending: Vec<PendingTextureOp>,
    started: Instant,
    registered_fonts: HashSet<String>,
    /// Texturas de imagen del HUD por ruta (botones texturizados e imágenes):
    /// se cargan una sola vez y el `TextureHandle` se conserva siempre
    /// (si se soltara, egui liberaría la textura gestionada).
    textures_by_path: HashMap<String, egui::TextureHandle>,
    /// Rutas que ya fallaron al cargar (aviso único, sin reintentar).
    failed_textures: HashSet<String>,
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
            textures_by_path: HashMap::new(),
            failed_textures: HashSet::new(),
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

    /// Textura egui para una imagen del HUD (ruta ya resuelta por el
    /// proyecto), cargada una sola vez y cacheada por ruta. Devuelve el
    /// `TextureId` gestionado o `None` si no se pudo leer/decodificar.
    fn ensure_texture(&mut self, path: &str) -> Option<TextureId> {
        if let Some(handle) = self.textures_by_path.get(path) {
            return Some(handle.id());
        }
        if self.failed_textures.contains(path) {
            return None;
        }
        let fail = |hud: &mut Self| {
            log::warn!("[player-ui] textura HUD no legible: {path}");
            hud.failed_textures.insert(path.to_owned());
            None
        };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(_) => return fail(self),
        };
        let img = match crate::engine3d::assets::image_decode::decode_image_bytes(&bytes)
            .map(|img| img.to_rgba8())
        {
            Some(img) => img,
            None => return fail(self),
        };
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 {
            return fail(self);
        }
        let color_image =
            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
        let handle =
            self.ctx
                .load_texture(path.to_owned(), color_image, egui::TextureOptions::LINEAR);
        let id = handle.id();
        self.textures_by_path.insert(path.to_owned(), handle);
        Some(id)
    }
}

// ---------------------------------------------------------------------------
// Snapshot del frame: datos ya resueltos (sin referencias al `State`, el
// closure de egui no puede pedir prestados los mapas).
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HudRef {
    Text(usize),
    Button(usize),
    Image(usize),
    Object(usize),
    TextInput(usize),
    Range(usize),
    Select(usize),
    Radio(usize),
    LifeBar(usize),
}

struct TextItem {
    id: u32,
    /// Pantalla de origen (`player:…`/`menu:…`): en play con menú se
    /// componen dos capas (jugador debajo, menú encima) y el Id de egui debe
    /// distinguirlas.
    screen_key: String,
    /// Interacción de esta capa: solo la capa de menú en play es interactiva.
    interact: bool,
    rect: Rect,
    text: String,
    color: Color32,
    font_id: FontId,
    /// Marco de edición (cromado del editor, solo en edición): relleno y
    /// borde ya resueltos para el estado (base/seleccionado/editando). Se
    /// pinta en la posición por z de este elemento, como el resto de
    /// widgets, para que lo visible coincida con el hit-test inverso; antes
    /// vivía en el pase NDC previo a egui y quedaba siempre bajo cualquier
    /// Button aunque el z del texto fuera mayor (el «cuadrito» de las
    /// cantidades de la plantilla de inventario).
    frame: Option<(Color32, Color32)>,
    selected: bool,
    handle_radius: f32,
}

/// Clave del panel contenedor de la plantilla de inventario
/// (`inventory_panel` en core): fondo pasivo en play, sin hover/pressed/
/// click/foco ni scripts, para que un click en su zona vacía no robe el
/// orden de Areas sobre las casillas. Identificación exacta por key, igual
/// que las firmas de reparación de la plantilla.
pub(crate) const INVENTORY_PANEL_KEY: &str = "inventory_panel";

/// Interacción efectiva de un botón del snapshot: `(interact,
/// passive_container)`. El panel contenedor es pasivo en toda capa visible
/// en play (con `interact = false` incluso en la capa de menú); en edición
/// no es pasivo y conserva el tratamiento normal de elemento HUD.
fn button_interaction(key: &str, layer_interact: bool, edit_active: bool) -> (bool, bool) {
    let passive_container = !edit_active && key == INVENTORY_PANEL_KEY;
    (layer_interact && !passive_container, passive_container)
}

/// Datos ya resueltos de un botón para pintar en un frame.
struct ButtonDraw {
    id: u32,
    /// Pantalla de origen (`player:…`/`menu:…`): ver `TextItem`.
    screen_key: String,
    /// Interacción de esta capa: solo la capa de menú en play es interactiva
    /// (y nunca el panel contenedor, ver `INVENTORY_PANEL_KEY`).
    interact: bool,
    /// Panel contenedor pasivo en play: su `Area` va en `Order::Background`
    /// no interactuable para que un click no la eleve sobre las casillas.
    passive_container: bool,
    /// Clave de script al clicar: `key` o el id si la clave está vacía
    /// (misma regla que el viejo hit-test de menú).
    script_key: String,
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
    /// Foco de navegación por teclado/mando (`menu.rs`), sin hit-test.
    keyboard_focused: bool,
    /// Flash de activación por teclado del frame anterior.
    keyboard_pressed: bool,
    /// Ruta de textura propia (el pase la resuelve a `TextureId`).
    texture_path: Option<String>,
    /// Tinte de la textura (blanco; la animación solo le multiplica el alfa).
    texture_tint: Color32,
    /// Seleccionado en el editor (contorno amarillo).
    selected: bool,
    handle_radius: f32,
}

struct ImageItem {
    id: u32,
    screen_key: String,
    interact: bool,
    rect: Rect,
    path: String,
    /// Tinte de la imagen (blanco; la animación solo le multiplica el alfa).
    tint: Color32,
    selected: bool,
    handle_radius: f32,
}

struct ObjectItem {
    id: u32,
    screen_key: String,
    interact: bool,
    rect: Rect,
}

struct TextInputItem {
    id: u32,
    screen_key: String,
    interact: bool,
    rect: Rect,
    alpha: f32,
    value: String,
    placeholder: String,
    max_length: u32,
    read_only: bool,
    font_id: FontId,
    selected: bool,
    handle_radius: f32,
}

struct RangeItem {
    id: u32,
    screen_key: String,
    interact: bool,
    rect: Rect,
    alpha: f32,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    selected: bool,
    handle_radius: f32,
}

struct SelectItem {
    id: u32,
    screen_key: String,
    interact: bool,
    rect: Rect,
    alpha: f32,
    options: Vec<String>,
    selected: usize,
    font_id: FontId,
    selected_edit: bool,
    handle_radius: f32,
}

struct RadioItem {
    id: u32,
    screen_key: String,
    interact: bool,
    rect: Rect,
    alpha: f32,
    options: Vec<String>,
    selected: usize,
    font_id: FontId,
    selected_edit: bool,
    handle_radius: f32,
}

#[derive(Default)]
struct HudSnapshot {
    order: Vec<HudRef>,
    texts: Vec<TextItem>,
    buttons: Vec<ButtonDraw>,
    images: Vec<ImageItem>,
    objects: Vec<ObjectItem>,
    text_inputs: Vec<TextInputItem>,
    ranges: Vec<RangeItem>,
    selects: Vec<SelectItem>,
    radios: Vec<RadioItem>,
    life_bars: Vec<super::life_egui::LifeBarDraw>,
    fonts: Vec<(String, String)>,
    texture_paths: Vec<String>,
    /// Bbox envolvente del grupo (≥2 marcas en edición), en puntos: se
    /// pinta sobre todos los items con discos de esquina de resize.
    group_bbox: Option<Rect>,
    group_handle_radius: f32,
}

impl HudSnapshot {
    /// `(rect, tipo, id, pantalla de origen, interactivo)`: con dos capas
    /// compuestas (jugador + menú) la pantalla y la interacción viajan por
    /// item, no globales del pase.
    fn item_rect(&self, reference: HudRef) -> (Rect, &'static str, u32, &str, bool) {
        match reference {
            HudRef::Text(i) => {
                let item = &self.texts[i];
                (item.rect, "text", item.id, &item.screen_key, item.interact)
            }
            HudRef::Button(i) => {
                let item = &self.buttons[i];
                (
                    item.rect,
                    "button",
                    item.id,
                    &item.screen_key,
                    item.interact,
                )
            }
            HudRef::Image(i) => {
                let item = &self.images[i];
                (item.rect, "image", item.id, &item.screen_key, item.interact)
            }
            HudRef::Object(i) => {
                let item = &self.objects[i];
                (
                    item.rect,
                    "object",
                    item.id,
                    &item.screen_key,
                    item.interact,
                )
            }
            HudRef::TextInput(i) => {
                let item = &self.text_inputs[i];
                (
                    item.rect,
                    "text_input",
                    item.id,
                    &item.screen_key,
                    item.interact,
                )
            }
            HudRef::Range(i) => {
                let item = &self.ranges[i];
                (item.rect, "range", item.id, &item.screen_key, item.interact)
            }
            HudRef::Select(i) => {
                let item = &self.selects[i];
                (
                    item.rect,
                    "select",
                    item.id,
                    &item.screen_key,
                    item.interact,
                )
            }
            HudRef::Radio(i) => {
                let item = &self.radios[i];
                (item.rect, "radio", item.id, &item.screen_key, item.interact)
            }
            HudRef::LifeBar(i) => {
                let item = &self.life_bars[i];
                // La barra solo se pinta: no sensa interacción egui.
                (item.rect, "life_bar", item.id, &item.screen_key, false)
            }
        }
    }
}

/// Cambios que produjo el pase egui, a aplicar sobre el `State` ya fuera
/// del cierre (el ctx egui no puede pedir prestados los mapas). Los
/// callbacks de script se disparan en ese momento, una sola vez.
enum HudAction {
    /// Click de ratón al soltar sobre el elemento (botón por clave, o
    /// Text/Image/Object por id, como el viejo `menu_click_at`).
    UiClick(String),
    TextChanged {
        screen_key: String,
        id: u32,
        value: String,
    },
    RangeChanged {
        screen_key: String,
        id: u32,
        value: f32,
    },
    SelectChanged {
        screen_key: String,
        id: u32,
        index: usize,
    },
    RadioChanged {
        screen_key: String,
        id: u32,
        index: usize,
    },
}

#[derive(Default)]
struct HudOutcome {
    actions: Vec<HudAction>,
    focused_text_input: Option<u32>,
    focused_widget_id: Option<Id>,
    hovered_button_key: Option<String>,
    cursor_icon: Option<egui::CursorIcon>,
    copied_texts: Vec<String>,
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

// Paleta constante de los elementos comunes (la misma del render viejo en
// `common_render`): fondo oscuro, borde azul y texto claro. Estos tipos no
// tienen colores propios en la config (`HudElementStyleProps` solo trae
// fondo/borde/estados para botones y texto para cajas de texto).
const COMMON_BG: [f32; 4] = [0.09, 0.10, 0.14, 0.94];
const COMMON_BORDER: [f32; 4] = [0.25, 0.52, 0.92, 1.0];
const COMMON_TEXT: [f32; 4] = [0.96, 0.97, 1.0, 1.0];
const COMMON_TEXT_MUTED: [f32; 4] = [0.55, 0.60, 0.72, 1.0];
const COMMON_TRACK: [f32; 4] = [0.30, 0.34, 0.44, 1.0];
/// Contorno amarillo de selección del editor (el mismo de los gizmos NDC).
const SELECTED_OUTLINE: [f32; 4] = [1.0, 0.85, 0.2, 0.95];
/// Radio de los discos de esquina de la selección, en NDC (el de los gizmos
/// del editor); el snapshot lo pasa a puntos por elemento.
const HANDLE_RADIUS_NDC: f32 = 0.008;

/// Fondo/tinta efectiva por estado, con la misma cascada que el render
/// viejo: `pressed` → `hover` → base (ver `state_background_color` en core
/// y `effective_button_fill` en el render viejo).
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

/// Color egui con el alfa multiplicado por `alpha` (la identidad no toca el
/// color, para no re-cuantizar).
fn scaled_alpha(color: Color32, alpha: f32) -> Color32 {
    if (alpha - 1.0).abs() < 1e-6 {
        return color;
    }
    // `Color32` guarda premultiplicado: desmultiplicar, escalar el alfa y
    // repremultiplicar (usar `r()/g()/b()` directos oscurecería dos veces).
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let alpha = ((a as f32) * alpha.clamp(0.0, 1.0))
        .round()
        .clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

fn scaled_alpha_opt(color: Option<Color32>, alpha: f32) -> Option<Color32> {
    color.map(|color| scaled_alpha(color, alpha))
}

/// Authored rect → points at this viewport, through the render-time
/// uniform layout transform (`effective_hud_rect`), so shapes, pitches
/// and gaps keep their proportions at any aspect.
fn effective_rect_points(authored: UiHudRect, viewport_pts: Vec2) -> Rect {
    ndc_rect_to_points(
        effective_hud_rect(authored, viewport_pts.x, viewport_pts.y),
        viewport_pts,
    )
}

/// Authored rect animated (offset in reference px → authored NDC, scale
/// about the centre, same semantics as the 2D `animated_rect` on rebuild
/// clones), then through the render-time Y transform to points. Returns
/// the rect and the alpha to multiply into the element colours.
fn transformed_effective_rect_points(
    authored: UiHudRect,
    tr: rai_engine_core::player_ui::HudAnimationTransform,
    viewport_pts: Vec2,
) -> (Rect, f32) {
    if tr.is_identity() {
        return (effective_rect_points(authored, viewport_pts), 1.0);
    }
    let animated = rai_engine_core::player_ui::hud_rect_with_transform(authored, tr);
    (
        effective_rect_points(animated, viewport_pts),
        tr.alpha.clamp(0.0, 1.0),
    )
}

const HOVER_OUTLINE_COLOR: [f32; 4] = [0.35, 0.75, 1.0, 0.95];

/// egui 0.36 guarda el radio de esquina en puntos como `u8`.
fn corner_radius(radius_pts: f32) -> CornerRadius {
    CornerRadius::same(radius_pts.round().clamp(0.0, 255.0) as u8)
}

/// Clave de script de un botón al clicar: su `key`, o el id si está vacía
/// (misma regla que el viejo `ui_menu_target_key`).
fn button_script_key(btn: &PlayerUiButton) -> String {
    let key = btn.key.trim();
    if key.is_empty() {
        btn.id.to_string()
    } else {
        key.to_string()
    }
}

/// Tamaño de fuente (puntos) de una caja de texto: el persistido reescalado
/// a 1080p, o el fallback histórico (`0.62·alto del rect`) si es `0`.
fn text_box_font_size_pts(font_size: f32, rect_height_pts: f32, round_scale: f32) -> f32 {
    if font_size > 0.0 && font_size.is_finite() {
        font_size * round_scale
    } else {
        rect_height_pts * 0.62
    }
}

/// Trunca por caracteres como `PlayerUiTextInput::truncated_to_max_length`.
fn truncate_chars(value: &str, max_length: u32) -> String {
    if max_length == 0 {
        return value.to_owned();
    }
    value.chars().take(max_length as usize).collect()
}

/// Valor cuantizado de un Range ya con el widget aplicado (paso `<= 0` =
/// continuo), con la misma regla de core que usaba el arrastre viejo.
fn range_action_value(value: f32, min: f32, max: f32, step: f32) -> f32 {
    quantize_range_value(value, min, max, step)
}

/// Orden de dibujo unificado: ascendente por (`z_index`, id), como el
/// `hud_draw_order_all` de core pero sobre los items ya resueltos del
/// snapshot (incluye elementos comunes y barras de vida).
fn sort_hud_refs(mut refs: Vec<(i32, u32, HudRef)>) -> Vec<HudRef> {
    refs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    refs.into_iter()
        .map(|(_, _, reference)| reference)
        .collect()
}

/// Altura de línea en puntos de una medida con esa fuente (para centrar
/// verticalmente los widgets en su rect).
fn line_height_pts(ui: &egui::Ui, font_id: &FontId) -> f32 {
    ui.painter()
        .layout(
            "Ag".to_owned(),
            font_id.clone(),
            Color32::WHITE,
            f32::INFINITY,
        )
        .size()
        .y
}

/// Caja común de TextInput/Range/Select/Radio: el fondo y el borde
/// constantes del render viejo (esquinas rectas, como entonces).
fn paint_common_frame(painter: &egui::Painter, rect: Rect) {
    painter.add(Shape::rect_filled(
        rect,
        CornerRadius::ZERO,
        color32(COMMON_BG),
    ));
    painter.add(Shape::rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, color32(COMMON_BORDER)),
        StrokeKind::Inside,
    ));
}

/// Contorno amarillo + discos de esquina de la selección en edición (en el
/// pase egui va encima del relleno del widget; en gizmos NDC quedaría
/// tapado por él).
fn paint_selected_outline(painter: &egui::Painter, rect: Rect, handle_radius: f32) {
    let color = color32(SELECTED_OUTLINE);
    painter.add(Shape::rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, color),
        StrokeKind::Inside,
    ));
    // Radio 0 = multiselección: contorno sin discos de resize.
    if handle_radius > 0.0 {
        for corner in [
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
        ] {
            painter.add(Shape::Ellipse(EllipseShape {
                center: corner,
                radius: egui::Vec2::splat(handle_radius),
                fill: color,
                stroke: Stroke::NONE,
                angle: 0.0,
            }));
        }
    }
}

fn winit_cursor_icon(icon: egui::CursorIcon) -> winit::window::CursorIcon {
    use egui::CursorIcon as E;
    use winit::window::CursorIcon as W;
    match icon {
        E::Default | E::None => W::Default,
        E::ContextMenu => W::ContextMenu,
        E::Help => W::Help,
        E::PointingHand => W::Pointer,
        E::Progress => W::Progress,
        E::Wait => W::Wait,
        E::Cell => W::Cell,
        E::Crosshair => W::Crosshair,
        E::Text => W::Text,
        E::VerticalText => W::VerticalText,
        E::Alias => W::Alias,
        E::Copy => W::Copy,
        E::Move => W::Move,
        E::NoDrop => W::NoDrop,
        E::NotAllowed => W::NotAllowed,
        E::Grab => W::Grab,
        E::Grabbing => W::Grabbing,
        E::AllScroll => W::AllScroll,
        E::ResizeHorizontal | E::ResizeColumn => W::EwResize,
        E::ResizeVertical | E::ResizeRow => W::NsResize,
        E::ResizeNeSw => W::NeswResize,
        E::ResizeNwSe => W::NwseResize,
        E::ResizeEast => W::EResize,
        E::ResizeNorth => W::NResize,
        E::ResizeNorthEast => W::NeResize,
        E::ResizeNorthWest => W::NwResize,
        E::ResizeSouth => W::SResize,
        E::ResizeSouthEast => W::SeResize,
        E::ResizeSouthWest => W::SwResize,
        E::ResizeWest => W::WResize,
        E::ZoomIn => W::ZoomIn,
        E::ZoomOut => W::ZoomOut,
    }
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

    /// `true` si un TextEdit del HUD tiene el foco en play (el host traga
    /// el teclado para que no llegue ni al menú ni al juego).
    pub fn ui_menu_text_input_focused(&self) -> bool {
        self.player_ui_focused_text_input_id.is_some()
    }

    /// Limpia el foco/transitorios comunes (cerrar menú, salir a edición):
    /// el foco de teclado egui vive en el ctx, así que también se suelta
    /// el widget enfocado conocido.
    pub fn clear_ui_common_play_state(&mut self) {
        self.player_ui_focused_text_input_id = None;
        self.egui_hud_input.hovered_button_key = None;
        let focused_widget = self.egui_hud_input.focused_widget_id.take();
        if let (Some(hud), Some(widget_id)) = (self.egui_hud.as_mut(), focused_widget) {
            hud.ctx
                .memory_mut(|memory| memory.surrender_focus(widget_id));
        }
    }

    /// Familia egui para una fuente de proyecto del elemento (resuelve vía
    /// i18n como el render viejo y anota la fuente a registrar en egui).
    /// `what` describe el elemento para el aviso único de carga.
    fn egui_font_family(
        &mut self,
        font_path: &str,
        font_name: &str,
        what: &str,
        fonts: &mut Vec<(String, String)>,
    ) -> FontFamily {
        if font_path.trim().is_empty() {
            return FontFamily::Proportional;
        }
        match self.i18n.ensure_font(font_path, font_name) {
            Ok(rai_engine_core::text::FontFamily::Custom(alias)) => {
                fonts.push((font_path.to_owned(), alias.clone()));
                FontFamily::Name(alias.into())
            }
            Ok(_) => FontFamily::Proportional,
            Err(error) => {
                self.egui_hud_input.warn_once(
                    format!("font:{font_path}"),
                    format!("[player-ui] no se pudo cargar fuente para {what}: {error}"),
                );
                FontFamily::Proportional
            }
        }
    }

    /// Texto resuelto (i18n) de un elemento, con aviso único si falla.
    fn egui_resolved_text(&mut self, value: &TextValue, what: &str) -> String {
        match self.i18n.resolve(value) {
            Ok(resolved) => resolved.display,
            Err(_) => {
                self.egui_hud_input.warn_once(
                    format!("text:{what}"),
                    format!("[player-ui] no se pudo resolver texto para {what}"),
                );
                String::new()
            }
        }
    }

    /// Snapshot completo para el pase egui: todas las capas de
    /// `player_ui_render_screen_layers` en orden (en play con menú, la
    /// pantalla del jugador primero y la del menú encima), cada una con sus
    /// tipos visibles (edición siempre muestra; en play manda `visible`),
    /// resueltos (i18n/fuentes) y en orden de dibujo unificado por z dentro
    /// de la capa. Los elementos comunes solo entran en edición o con el
    /// menú abierto (el contexto en que el render viejo los pintaba), en
    /// ambas capas; solo la capa de menú es interactiva en play.
    fn egui_hud_snapshot(&mut self, viewport_pts: Vec2, ppp: f32) -> HudSnapshot {
        let mut snapshot = HudSnapshot::default();
        let layers = self.player_ui_render_screen_layers();
        if layers.is_empty() {
            return snapshot;
        }
        let edit_active = self.player_ui_edit_active;
        // Uniform layout scale (same source as rects): ref px -> points.
        let round_scale = super::config::hud_layout_scale(viewport_pts.x, viewport_pts.y);
        let handle_radius =
            HANDLE_RADIUS_NDC * super::config::HUD_REFERENCE_HEIGHT_PX * 0.5 * round_scale;
        // Selección efectiva de edición (marcas múltiples Ctrl+click o la
        // única heredada); sin exactamente una, sin discos de resize.
        let effective_marked: Vec<HitTarget> = if edit_active {
            self.player_ui_effective_marked()
        } else {
            Vec::new()
        };
        let show_handles = effective_marked.len() == 1;
        let item_handle_radius = if show_handles { handle_radius } else { 0.0 };
        // Reloj de animaciones HUD (reiniciado al entrar en play/edición y al
        // cambiar props de animación); solo Text/Button/Image se animan aquí:
        // Object ya se anima en su pase NDC (`hud.rs`) y duplicarlo aquí lo
        // desincronizaría.
        let active_layers = self.player_ui_active_layers();
        for (key, is_menu_layer) in &layers {
            let layer_active = active_layers
                .iter()
                .any(|(active_key, _)| active_key == key);
            let layer_interact =
                *is_menu_layer && layer_active && self.preview_playing && !edit_active;
            self.push_egui_hud_screen_items(
                &mut snapshot,
                key,
                layer_interact,
                edit_active,
                viewport_pts,
                round_scale,
                item_handle_radius,
                &effective_marked,
            );
        }
        // Gizmo de grupo: bbox envolvente autorado de las marcas (≥2),
        // al mismo espacio de puntos que los rects de los elementos.
        if edit_active
            && effective_marked.len() > 1
            && let Some(bbox) = self.player_ui_group_bbox_rect()
        {
            snapshot.group_bbox = Some(effective_rect_points(bbox, viewport_pts));
            snapshot.group_handle_radius = handle_radius;
        }
        let _ = ppp;
        snapshot
    }

    /// Añade al snapshot los items de una pantalla (una capa): visibles y
    /// resueltos, con `interact` solo si es la capa de menú en play, y su
    /// orden por z se anexa al de las capas anteriores.
    #[allow(clippy::too_many_arguments)]
    fn push_egui_hud_screen_items(
        &mut self,
        snapshot: &mut HudSnapshot,
        key: &str,
        layer_interact: bool,
        edit_active: bool,
        viewport_pts: Vec2,
        round_scale: f32,
        item_handle_radius: f32,
        effective_marked: &[HitTarget],
    ) {
        let text_boxes = self
            .player_ui_text_boxes
            .get(key)
            .cloned()
            .unwrap_or_default();
        let buttons = self.player_ui_buttons.get(key).cloned().unwrap_or_default();
        let images = self.player_ui_images.get(key).cloned().unwrap_or_default();
        let objects = self.player_ui_objects.get(key).cloned().unwrap_or_default();
        // El foco/flash de teclado del menú solo aplica a su capa: la del
        // jugador se dibuja sin interacción y sin esos estados.
        let focused_key = layer_interact
            .then(|| self.player_ui_menu_focused_key.clone())
            .flatten();
        let pressed_key = layer_interact
            .then(|| self.player_ui_menu_pressed_key.clone())
            .flatten();

        let mut refs: Vec<(i32, u32, HudRef)> = Vec::new();

        for b in &text_boxes {
            let Some((tr, anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::Text,
                b.id,
                b.animation_config(),
                b.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let (rect, alpha) =
                transformed_effective_rect_points(b.ui_hud_rect(), tr, viewport_pts);
            let what = format!("cuadro {}", b.id);
            let text = self.egui_resolved_text(&b.text, &what);
            let family =
                self.egui_font_family(&b.font_path, &b.font_name, &what, &mut snapshot.fonts);
            let font_size_pts =
                text_box_font_size_pts(b.font_size, rect.height(), round_scale).max(1.0);
            refs.push((b.z_index, b.id, HudRef::Text(snapshot.texts.len())));
            let selected = effective_marked.contains(&HitTarget::Text(b.id));
            let editing = self.player_ui_text_editing_id == Some(b.id);
            let frame = edit_active.then(|| {
                let (fill, border) = text_frame_colors(selected, editing, item_handle_radius > 0.0);
                (color32(fill), color32(border))
            });
            snapshot.texts.push(TextItem {
                id: b.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
                text,
                // `text_color`/fuente del elemento se conservan: solo cambia el alfa.
                color: scaled_alpha(color32(b.text_color), alpha),
                font_id: FontId::new(font_size_pts, family),
                frame,
                selected,
                handle_radius: item_handle_radius,
            });
        }

        for btn in &buttons {
            let Some((tr, anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::Button,
                btn.id,
                btn.animation_config(),
                btn.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let what = format!("botón {}", btn.id);
            let text = self.egui_resolved_text(&btn.text, &what);
            let family =
                self.egui_font_family(&btn.font_path, &btn.font_name, &what, &mut snapshot.fonts);
            let font_size_pts = (btn.font_size * round_scale).max(1.0);
            let mut fill_base = btn.background_color;
            fill_base[3] *= btn.transparency_background.clamp(0.0, 1.0);
            let mut text_base = btn.text_color;
            text_base[3] *= btn.transparency_text.clamp(0.0, 1.0);
            let (rect, alpha) =
                transformed_effective_rect_points(btn.ui_hud_rect(), tr, viewport_pts);
            let corner_radius = (btn.round.clamp(0.0, 64.0) * round_scale)
                .min(rect.width() * 0.5)
                .min(rect.height() * 0.5)
                .max(0.0);
            let texture_path = btn
                .texture_path
                .as_deref()
                .filter(|path| !path.trim().is_empty())
                .map(str::to_owned);
            if let Some(path) = &texture_path {
                snapshot.texture_paths.push(path.clone());
            }
            // Foco/flash de la navegación por teclado del menú (sin hit-test:
            // el hover/pressed de ratón sale de la Response de egui). El
            // panel contenedor queda sin estados ni activación en play.
            let item_interact = layer_interact && anim_interact;
            let (item_interact, passive_container) =
                button_interaction(&btn.key, item_interact, edit_active);
            let keyboard_focused = item_interact
                && !btn.key.is_empty()
                && focused_key.as_deref() == Some(btn.key.as_str());
            let keyboard_pressed = item_interact
                && pressed_key.as_deref() == Some(btn.key.as_str())
                && !btn.key.is_empty();
            refs.push((btn.z_index, btn.id, HudRef::Button(snapshot.buttons.len())));
            snapshot.buttons.push(ButtonDraw {
                id: btn.id,
                screen_key: key.to_string(),
                interact: item_interact,
                passive_container,
                script_key: button_script_key(btn),
                rect,
                shape_type: btn.shape_type.clone(),
                corner_radius,
                border_weight: (btn.border_weight * round_scale).max(0.0),
                border_color: scaled_alpha(color32(btn.border_color), alpha),
                fill_base: scaled_alpha(color32(fill_base), alpha),
                fill_hover: scaled_alpha_opt(btn.hover_background_color.map(color32), alpha),
                fill_pressed: scaled_alpha_opt(btn.pressed_background_color.map(color32), alpha),
                text,
                text_base: scaled_alpha(color32(text_base), alpha),
                text_hover: scaled_alpha_opt(btn.hover_text_color.map(color32), alpha),
                text_pressed: scaled_alpha_opt(btn.pressed_text_color.map(color32), alpha),
                font_id: FontId::new(font_size_pts, family),
                keyboard_focused,
                keyboard_pressed,
                texture_path,
                texture_tint: scaled_alpha(Color32::WHITE, alpha),
                selected: effective_marked.contains(&HitTarget::Button(btn.id)),
                handle_radius: item_handle_radius,
            });
        }

        for img in &images {
            let Some((tr, anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::Image,
                img.id,
                img.animation_config(),
                img.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let path = img.image_path.trim().to_owned();
            if !path.is_empty() {
                snapshot.texture_paths.push(path.clone());
            }
            let (rect, alpha) =
                transformed_effective_rect_points(img.ui_hud_rect(), tr, viewport_pts);
            refs.push((img.z_index, img.id, HudRef::Image(snapshot.images.len())));
            snapshot.images.push(ImageItem {
                id: img.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
                path,
                tint: scaled_alpha(Color32::WHITE, alpha),
                selected: effective_marked.contains(&HitTarget::Image(img.id)),
                handle_radius: item_handle_radius,
            });
        }

        for obj in &objects {
            // Object se dibuja en su pase NDC (ver cabecera); aquí solo se
            // reserva su bbox en el orden z y se bloquea el click debajo.
            let Some((tr, anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::Object,
                obj.id,
                obj.animation_config(),
                obj.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let (rect, _alpha) = transformed_effective_rect_points(
                ui_hud_rect_from_vertices(&obj.vertices),
                tr,
                viewport_pts,
            );
            refs.push((obj.z_index, obj.id, HudRef::Object(snapshot.objects.len())));
            snapshot.objects.push(ObjectItem {
                id: obj.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
            });
        }

        {
            let text_inputs = self
                .player_ui_text_inputs
                .get(key)
                .cloned()
                .unwrap_or_default();
            for item in &text_inputs {
                let Some((tr, anim_interact)) = self.player_ui_element_animation(
                    key,
                    rai_engine_core::player_ui::HudLayerKind::TextInput,
                    item.id,
                    item.animation_config(),
                    item.exit_animation_config(),
                    edit_active,
                ) else {
                    continue;
                };
                let what = format!("elemento común {}", item.id);
                let value = self.egui_resolved_text(&item.text, &what);
                let family = self.egui_font_family(
                    &item.font_path,
                    &item.font_name,
                    &what,
                    &mut snapshot.fonts,
                );
                let (rect, alpha) =
                    transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
                let font_size_pts = (item.font_size * round_scale).max(1.0);
                refs.push((
                    item.z_index,
                    item.id,
                    HudRef::TextInput(snapshot.text_inputs.len()),
                ));
                snapshot.text_inputs.push(TextInputItem {
                    id: item.id,
                    screen_key: key.to_string(),
                    interact: layer_interact && anim_interact,
                    rect,
                    alpha,
                    value,
                    placeholder: item.placeholder.clone(),
                    max_length: item.max_length,
                    read_only: item.read_only,
                    font_id: FontId::new(font_size_pts, family),
                    selected: effective_marked.contains(&HitTarget::TextInput(item.id)),
                    handle_radius: item_handle_radius,
                });
            }

            let ranges = self.player_ui_ranges.get(key).cloned().unwrap_or_default();
            for item in &ranges {
                let Some((tr, anim_interact)) = self.player_ui_element_animation(
                    key,
                    rai_engine_core::player_ui::HudLayerKind::Range,
                    item.id,
                    item.animation_config(),
                    item.exit_animation_config(),
                    edit_active,
                ) else {
                    continue;
                };
                let (rect, alpha) =
                    transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
                refs.push((item.z_index, item.id, HudRef::Range(snapshot.ranges.len())));
                snapshot.ranges.push(RangeItem {
                    id: item.id,
                    screen_key: key.to_string(),
                    interact: layer_interact && anim_interact,
                    rect,
                    alpha,
                    value: range_action_value(item.value, item.min, item.max, item.step),
                    min: item.min,
                    max: item.max,
                    step: item.step,
                    selected: effective_marked.contains(&HitTarget::Range(item.id)),
                    handle_radius: item_handle_radius,
                });
            }

            let selects = self.player_ui_selects.get(key).cloned().unwrap_or_default();
            for item in &selects {
                let Some((tr, anim_interact)) = self.player_ui_element_animation(
                    key,
                    rai_engine_core::player_ui::HudLayerKind::Select,
                    item.id,
                    item.animation_config(),
                    item.exit_animation_config(),
                    edit_active,
                ) else {
                    continue;
                };
                let what = format!("elemento común {}", item.id);
                let family = self.egui_font_family(
                    &item.font_path,
                    &item.font_name,
                    &what,
                    &mut snapshot.fonts,
                );
                let selected = if item.options.is_empty() {
                    0
                } else {
                    item.selected.min(item.options.len() - 1)
                };
                refs.push((
                    item.z_index,
                    item.id,
                    HudRef::Select(snapshot.selects.len()),
                ));
                let (rect, alpha) =
                    transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
                snapshot.selects.push(SelectItem {
                    id: item.id,
                    screen_key: key.to_string(),
                    interact: layer_interact && anim_interact,
                    rect,
                    alpha,
                    options: item.options.clone(),
                    selected,
                    font_id: FontId::new((item.font_size * round_scale).max(1.0), family),
                    selected_edit: effective_marked.contains(&HitTarget::Select(item.id)),
                    handle_radius: item_handle_radius,
                });
            }

            let radios = self.player_ui_radios.get(key).cloned().unwrap_or_default();
            for item in &radios {
                let Some((tr, anim_interact)) = self.player_ui_element_animation(
                    key,
                    rai_engine_core::player_ui::HudLayerKind::Radio,
                    item.id,
                    item.animation_config(),
                    item.exit_animation_config(),
                    edit_active,
                ) else {
                    continue;
                };
                let what = format!("elemento común {}", item.id);
                let family = self.egui_font_family(
                    &item.font_path,
                    &item.font_name,
                    &what,
                    &mut snapshot.fonts,
                );
                let selected = if item.options.is_empty() {
                    0
                } else {
                    item.selected.min(item.options.len() - 1)
                };
                refs.push((item.z_index, item.id, HudRef::Radio(snapshot.radios.len())));
                let (rect, alpha) =
                    transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
                snapshot.radios.push(RadioItem {
                    id: item.id,
                    screen_key: key.to_string(),
                    interact: layer_interact && anim_interact,
                    rect,
                    alpha,
                    options: item.options.clone(),
                    selected,
                    font_id: FontId::new((item.font_size * round_scale).max(1.0), family),
                    selected_edit: effective_marked.contains(&HitTarget::Radio(item.id)),
                    handle_radius: item_handle_radius,
                });
            }
        }

        // Barras de vida de esta pantalla: entran en el MISMO orden por
        // z que el resto (antes se pintaban en bloque antes/después de los
        // items según la capa, ignorando su z frente a los demás tipos).
        // Sin gate de menú: visibles en edición o según `visible` en play.
        let life_bars = self
            .player_ui_life_bars
            .get(key)
            .cloned()
            .unwrap_or_default();
        let show_life_handles = effective_marked.len() == 1;
        for bar in &life_bars {
            let Some((tr, _anim_interact)) = self.player_ui_element_animation(
                key,
                rai_engine_core::player_ui::HudLayerKind::LifeBar,
                bar.id,
                bar.animation_config(),
                bar.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let selected = effective_marked.contains(&HitTarget::LifeBar(bar.id));
            let draw = self.build_life_bar_draw(
                bar,
                key,
                tr,
                viewport_pts,
                round_scale,
                selected,
                show_life_handles,
                &mut snapshot.fonts,
            );
            refs.push((
                bar.z_index,
                bar.id,
                HudRef::LifeBar(snapshot.life_bars.len()),
            ));
            snapshot.life_bars.push(draw);
        }

        snapshot.order.extend(sort_hud_refs(refs));
    }

    /// Aplica al `State` lo que el pase egui produjo (valores, foco de
    /// tecleo, sincronía de hover del menú, portapapeles y cursor) y
    /// dispara los scripts de click una sola vez, en el momento del soltar.
    fn apply_egui_hud_outcome(&mut self, outcome: HudOutcome, interact: bool) {
        self.player_ui_focused_text_input_id = outcome.focused_text_input;
        self.egui_hud_input.focused_widget_id = outcome.focused_widget_id;

        if interact {
            // Borde de entrada del hover: el foco de menú sigue al cursor,
            // como el viejo `menu_hover_at` (y consume el flash pressed).
            if self.egui_hud_input.hovered_button_key != outcome.hovered_button_key {
                self.egui_hud_input.hovered_button_key = outcome.hovered_button_key.clone();
                self.player_ui_menu_focused_key = outcome.hovered_button_key.clone();
                self.player_ui_menu_pressed_key = None;
            }
        } else {
            self.egui_hud_input.hovered_button_key = None;
        }

        for text in &outcome.copied_texts {
            self.egui_hud_input.write_clipboard(text);
        }

        // Cursor desde egui (en edición manda el editor: no tocar).
        if !self.player_ui_edit_active
            && let Some(icon) = outcome.cursor_icon
            && self.egui_hud_input.cursor_icon != Some(icon)
        {
            self.egui_hud_input.cursor_icon = Some(icon);
            self.window()
                .set_cursor(winit::window::Cursor::Icon(winit_cursor_icon(icon)));
        }

        // Cada cambio lleva su pantalla de origen: con dos capas compuestas
        // (jugador + menú) no hay una única clave para todo el pase.
        for action in outcome.actions {
            match action {
                HudAction::UiClick(target) => {
                    self.player_ui_menu_pressed_key = None;
                    self.run_ui_menu_click(&target);
                }
                HudAction::TextChanged {
                    screen_key,
                    id,
                    value,
                } => {
                    if let Some(list) = self.player_ui_text_inputs.get_mut(&screen_key)
                        && let Some(item) = list.iter_mut().find(|item| item.id == id)
                    {
                        item.text = TextValue::literal(value);
                    }
                }
                HudAction::RangeChanged {
                    screen_key,
                    id,
                    value,
                } => {
                    if let Some(list) = self.player_ui_ranges.get_mut(&screen_key)
                        && let Some(item) = list.iter_mut().find(|item| item.id == id)
                    {
                        item.value = value;
                    }
                }
                HudAction::SelectChanged {
                    screen_key,
                    id,
                    index,
                } => {
                    if let Some(list) = self.player_ui_selects.get_mut(&screen_key)
                        && let Some(item) = list.iter_mut().find(|item| item.id == id)
                    {
                        item.selected = index.min(item.options.len().saturating_sub(1));
                    }
                }
                HudAction::RadioChanged {
                    screen_key,
                    id,
                    index,
                } => {
                    if let Some(list) = self.player_ui_radios.get_mut(&screen_key)
                        && let Some(item) = list.iter_mut().find(|item| item.id == id)
                    {
                        item.selected = index.min(item.options.len().saturating_sub(1));
                    }
                }
            }
        }
    }

    /// Pase egui del juego tras grabar la escena en `frame` (mismo command
    /// buffer). Nunca propaga error: si egui falla se loguea y la escena se
    /// presenta sin la capa egui del HUD.
    pub fn render_egui_hud(&mut self, frame: &FrameTarget) {
        if self.egui_hud_unavailable {
            self.egui_hud_input.events.clear();
            self.player_ui_focused_text_input_id = None;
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
                    self.player_ui_focused_text_input_id = None;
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
        let edit_active = self.player_ui_edit_active;
        let menu_open = self.ui_menu_open();
        let interact = self.preview_playing && !edit_active && menu_open;
        let snapshot = if hud_visible {
            self.egui_hud_snapshot(viewport_pts, ppp)
        } else {
            HudSnapshot::default()
        };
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

        let mut outcome = HudOutcome::default();
        let mut primitives: Vec<egui::ClippedPrimitive>;
        let mut draw_failed = false;

        {
            let hud = self.egui_hud.as_mut().expect("HUD egui creado arriba");
            if !interact && let Some(widget_id) = self.egui_hud_input.focused_widget_id {
                // Sin interacción (edición o menú cerrado) el foco egui de
                // un TextEdit no debe sobrevivir al siguiente pase.
                hud.ctx
                    .memory_mut(|memory| memory.surrender_focus(widget_id));
            }
            for (path, alias) in &snapshot.fonts {
                hud.register_font(path, alias);
            }
            let textures_map: HashMap<String, TextureId> = snapshot
                .texture_paths
                .iter()
                .filter_map(|path| hud.ensure_texture(path).map(|id| (path.clone(), id)))
                .collect();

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
                // Un solo recorrido en el orden del snapshot (capas en
                // orden, z dentro de cada capa, barras de vida incluidas):
                // el orden de pintado y de registro de widgets de esta
                // pasada ES el orden visual, sin capas intermedias.
                for reference in &snapshot.order {
                    draw_hud_item(
                        ui,
                        &snapshot,
                        *reference,
                        &textures_map,
                        menu_open,
                        &mut outcome,
                    );
                }
                // Gizmo de grupo sobre todo el conjunto (marco + discos de
                // esquina para redimensionar el grupo).
                if let Some(rect) = snapshot.group_bbox {
                    paint_selected_outline(ui.painter(), rect, snapshot.group_handle_radius);
                }
            });
            outcome.cursor_icon = Some(full_output.platform_output.cursor_icon);
            outcome.copied_texts = full_output
                .platform_output
                .commands
                .iter()
                .filter_map(|command| match command {
                    OutputCommand::CopyText(text) => Some(text.clone()),
                    _ => None,
                })
                .collect();
            let texture_sets: Vec<(egui::TextureId, Vec<egui::epaint::ImageDelta>)> = full_output
                .textures_delta
                .set
                .drain()
                .map(|(id, deltas)| (id, deltas.into_iter().collect()))
                .collect();
            let texture_frees: Vec<egui::TextureId> =
                full_output.textures_delta.free.drain().collect();
            // `platform_output` más allá de cursor/copia no se aplica: en
            // embebido el resto del cursor lo fija el ctx del editor.
            primitives = hud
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
                draw_failed = true;
            } else {
                hud.textures.remap(&mut primitives);
                hud.textures.queue_frees(slot, &texture_frees);
            }
        }

        // Fuera del borrow del HUD: valores, scripts, portapapeles y cursor.
        self.apply_egui_hud_outcome(std::mem::take(&mut outcome), interact);

        if draw_failed || primitives.is_empty() {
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

        let hud = self.egui_hud.as_mut().expect("HUD egui creado arriba");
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
        if let Err(error) = hud
            .renderer
            .cmd_draw(command, full_extent, ppp, &primitives)
        {
            log::error!("[player-ui] no se pudo grabar el HUD egui: {error}");
        }
        unsafe {
            device.cmd_end_rendering(command);
        }
    }
}

/// Despacha un elemento del snapshot en el orden ya calculado (capas en
/// orden, z dentro de cada capa). La interacción es por item: solo los de
/// la capa de menú en play sensan clicks/cambios.
///
/// Cada elemento vive en un `Ui` hijo con `max_rect` = su rect pero en la
/// MISMA capa que el raíz, no en un `Area` propio: con Areas, egui guarda
/// un orden de apilado persistente entre frames (el clicado sube con
/// `move_to_top`) y el nuevo orden por z al editar dejaba de reflejarse —
/// lo pintado no seguía al `z_index`. En una sola capa, el orden de
/// registro de esta pasada es el orden de pintado y el de hit-test
/// (el último registrado gana el clic), reproducible cada frame.
fn draw_hud_item(
    ui: &mut egui::Ui,
    snapshot: &HudSnapshot,
    reference: HudRef,
    textures: &HashMap<String, TextureId>,
    menu_open: bool,
    outcome: &mut HudOutcome,
) {
    let (rect, tag, id, screen_key, interact) = snapshot.item_rect(reference);
    let area_id = Id::new(format!("hud:{tag}:{screen_key}:{id}"));
    // Panel contenedor pasivo en play: única excepción, conserva su `Area`
    // en `Order::Background` y no interactuable, para que nunca se pinte
    // sobre las casillas `Middle` aunque su z se edite por encima; el
    // fondo sí va sobre la escena y la capa del jugador.
    let passive_container =
        matches!(reference, HudRef::Button(i) if snapshot.buttons[i].passive_container);
    if passive_container {
        egui::Area::new(area_id)
            .fixed_pos(rect.min)
            .order(egui::Order::Background)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                draw_hud_widget(
                    ui, snapshot, reference, textures, menu_open, outcome, interact,
                );
            });
        return;
    }
    let mut child = ui.new_child(egui::UiBuilder::new().id(area_id).max_rect(rect));
    // El hijo recorta a su rect por defecto; los contornos de selección y
    // discos de resize se pintan justo fuera del rect (como con el Area,
    // cuyo clip era la pantalla), así que se restaura el clip del padre.
    child.set_clip_rect(ui.clip_rect());
    draw_hud_widget(
        &mut child, snapshot, reference, textures, menu_open, outcome, interact,
    );
}

/// Pinta/sensa un item del snapshot en el `Ui` dado (hijo en la capa raíz,
/// o el `Area` Background del panel pasivo).
fn draw_hud_widget(
    ui: &mut egui::Ui,
    snapshot: &HudSnapshot,
    reference: HudRef,
    textures: &HashMap<String, TextureId>,
    menu_open: bool,
    outcome: &mut HudOutcome,
    interact: bool,
) {
    let common_alpha = match reference {
        HudRef::TextInput(i) => Some(snapshot.text_inputs[i].alpha),
        HudRef::Range(i) => Some(snapshot.ranges[i].alpha),
        HudRef::Select(i) => Some(snapshot.selects[i].alpha),
        HudRef::Radio(i) => Some(snapshot.radios[i].alpha),
        _ => None,
    };
    if let Some(alpha) = common_alpha
        && (alpha - 1.0).abs() > 1e-6
    {
        ui.set_opacity(alpha.clamp(0.0, 1.0));
    }
    match reference {
        HudRef::Text(i) => draw_text_widget(ui, &snapshot.texts[i], interact, outcome),
        HudRef::Button(i) => {
            let btn = &snapshot.buttons[i];
            let texture = btn
                .texture_path
                .as_ref()
                .and_then(|path| textures.get(path).copied());
            draw_button_widget(ui, btn, texture, interact, menu_open, outcome);
        }
        HudRef::Image(i) => {
            let item = &snapshot.images[i];
            let texture = textures.get(&item.path).copied();
            draw_image_widget(ui, item, texture, interact, outcome);
        }
        HudRef::Object(i) => draw_object_widget(ui, &snapshot.objects[i], interact, outcome),
        HudRef::TextInput(i) => {
            draw_text_input_widget(ui, &snapshot.text_inputs[i], interact, outcome)
        }
        HudRef::Range(i) => draw_range_widget(ui, &snapshot.ranges[i], interact, outcome),
        HudRef::Select(i) => draw_select_widget(ui, &snapshot.selects[i], interact, outcome),
        HudRef::Radio(i) => draw_radio_widget(ui, &snapshot.radios[i], interact, outcome),
        HudRef::LifeBar(i) => super::life_egui::paint_life_bar(ui, &snapshot.life_bars[i]),
    }
}

/// Widget de botón del HUD: interacción real de egui (`interact`) + pintado
/// exacto de la caja del catálogo (forma, fondo/borde por estado y etiqueta
/// centrada; imagen de fondo si lleva textura). En edición o sin menú el
/// widget solo sensa hover (la manipulación es del editor, como hasta
/// ahora). El click (soltar) se reporta como acción para el pase de
/// aplicación, donde se dispara el script una sola vez.
fn draw_button_widget(
    ui: &mut egui::Ui,
    btn: &ButtonDraw,
    texture: Option<TextureId>,
    interact: bool,
    menu_open: bool,
    outcome: &mut HudOutcome,
) {
    let sense = if interact {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let mut response = ui.interact(
        btn.rect,
        Id::new(format!("hud_button:{}:{}", btn.screen_key, btn.id)),
        sense,
    );
    if interact {
        if response.clicked() {
            outcome
                .actions
                .push(HudAction::UiClick(btn.script_key.clone()));
        }
        if response.hovered() {
            outcome.hovered_button_key = Some(btn.script_key.clone());
            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    let hovered = btn.keyboard_focused || (interact && response.hovered());
    let pressed = btn.keyboard_pressed || (interact && response.is_pointer_button_down_on());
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
    if let Some(texture_id) = texture {
        // Botón con textura: imagen estirada al rect (como el quad viejo),
        // sin tinte de estado (el viejo tampoco lo aplicaba a la textura);
        // los colores de hover/pressed siguen mandando en la etiqueta.
        painter.image(
            texture_id,
            btn.rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            btn.texture_tint,
        );
    } else {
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
            Stroke::new(1.0, color32(HOVER_OUTLINE_COLOR)),
            StrokeKind::Inside,
        ));
    }
    if btn.selected {
        paint_selected_outline(&painter, btn.rect, btn.handle_radius);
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

/// Relleno y borde del marco de edición de una caja de texto según su
/// estado (los mismos tonos que el viejo marco NDC de `hud.rs`): editando
/// manda sobre seleccionado; seleccionado sin discos (multiselección)
/// lleva el borde amarillo de selección; sin selección, marco base tenue
/// que solo marca la extensión de la caja (imprescindible para ver y
/// clicar cajas vacías).
fn text_frame_colors(selected: bool, editing: bool, show_handles: bool) -> ([f32; 4], [f32; 4]) {
    let fill = if editing {
        [0.22_f32, 0.48, 0.95, 0.48]
    } else if selected {
        [0.2_f32, 0.46, 0.9, 0.42]
    } else {
        [0.18_f32, 0.42, 0.88, 0.38]
    };
    let border = if editing {
        [1.0_f32, 0.92, 0.35, 0.95]
    } else if selected && !show_handles {
        // Multiselección: contorno amarillo sin discos de resize.
        [1.0_f32, 0.85, 0.2, 0.95]
    } else if selected {
        [0.98_f32, 0.99, 1.0, 0.95]
    } else {
        [0.92_f32, 0.94, 1.0, 0.88]
    };
    (fill, border)
}

/// Caja de texto decorativa: etiqueta centrada y recortada a su rect (como
/// el raster viejo dentro de su caja, que no crece con el contenido). En
/// play con menú sensa el click para bloquear lo de debajo y disparar
/// `on_ui_click("<id>")`, igual que el viejo hit-test de menú. En edición
/// pinta primero su marco (cromado del editor) en su posición por z: el
/// glifo va siempre sobre el marco, como antes.
fn draw_text_widget(ui: &mut egui::Ui, item: &TextItem, interact: bool, outcome: &mut HudOutcome) {
    let sense = if interact {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let response = ui.interact(
        item.rect,
        Id::new(format!("hud_text:{}:{}", item.screen_key, item.id)),
        sense,
    );
    if interact && response.clicked() {
        outcome
            .actions
            .push(HudAction::UiClick(item.id.to_string()));
    }
    if let Some((fill, border)) = item.frame {
        let painter = ui.painter().with_clip_rect(ui.clip_rect());
        painter.add(Shape::rect_filled(item.rect, CornerRadius::ZERO, fill));
        painter.add(Shape::rect_stroke(
            item.rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        ));
        if item.selected && item.handle_radius > 0.0 {
            let discs = color32(SELECTED_OUTLINE);
            for corner in [
                item.rect.left_top(),
                item.rect.right_top(),
                item.rect.left_bottom(),
                item.rect.right_bottom(),
            ] {
                painter.add(Shape::Ellipse(EllipseShape {
                    center: corner,
                    radius: egui::Vec2::splat(item.handle_radius),
                    fill: discs,
                    stroke: Stroke::NONE,
                    angle: 0.0,
                }));
            }
        }
    }
    if !item.text.trim().is_empty() {
        let painter = ui.painter().with_clip_rect(item.rect);
        let galley = painter.layout(
            item.text.clone(),
            item.font_id.clone(),
            item.color,
            item.rect.width().max(1.0),
        );
        let pos = item.rect.center() - galley.size() * 0.5;
        painter.galley(pos, galley, item.color);
    }
}

/// Imagen del HUD: textura estirada a su rect (sin tinte ni radio en la
/// config, como el quad viejo). Click en play igual que en Text.
fn draw_image_widget(
    ui: &mut egui::Ui,
    item: &ImageItem,
    texture: Option<TextureId>,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let sense = if interact {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let response = ui.interact(
        item.rect,
        Id::new(format!("hud_image:{}:{}", item.screen_key, item.id)),
        sense,
    );
    if interact && response.clicked() {
        outcome
            .actions
            .push(HudAction::UiClick(item.id.to_string()));
    }
    if let Some(texture_id) = texture {
        ui.painter().image(
            texture_id,
            item.rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            item.tint,
        );
    }
    if item.selected {
        let painter = ui.painter().with_clip_rect(ui.clip_rect());
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
}

/// Object: el área egui reserva su bbox en la pila (bloqueo de click en
/// play, como el viejo `point_in_polygon` salvo que aquí manda el bbox);
/// el polígono en sí se sigue dibujando en su pase NDC (overlay gizmo +
/// atlas), sin pintar nada aquí para no duplicarlo.
fn draw_object_widget(
    ui: &mut egui::Ui,
    item: &ObjectItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let sense = if interact {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let response = ui.interact(
        item.rect,
        Id::new(format!("hud_object:{}:{}", item.screen_key, item.id)),
        sense,
    );
    if interact && response.clicked() {
        outcome
            .actions
            .push(HudAction::UiClick(item.id.to_string()));
    }
}

/// Campo de texto editable (`TextEdit` singleline: el tipo no define
/// multiline ni password). El valor vive en el snapshot (texto resuelto);
/// los cambios viajan como acción y se aplican al `TextValue` como literal
/// (igual que el tecleo viejo), truncados a `max_length`. En solo-lectura
/// el widget sigue sensando (foco y_keys consumidos por el host) pero los
/// cambios se descartan. En edición no es interactivo (lo pinta el editor
/// en su preview sin capturar).
fn draw_text_input_widget(
    ui: &mut egui::Ui,
    item: &TextInputItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    paint_common_frame(&painter, item.rect);
    if item.selected {
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
    let mut value = item.value.clone();
    let text_h = line_height_pts(ui, &item.font_id);
    let inset_y = ((item.rect.height() - text_h) * 0.5).max(0.0);
    let place_rect = Rect::from_min_size(
        egui::pos2(item.rect.min.x, item.rect.min.y + inset_y),
        egui::vec2(
            item.rect.width(),
            (item.rect.height() - 2.0 * inset_y).max(text_h),
        ),
    );
    let response = ui.place(
        place_rect,
        egui::TextEdit::singleline(&mut value)
            .hint_text(
                RichText::new(item.placeholder.clone())
                    .font(item.font_id.clone())
                    .color(color32(COMMON_TEXT_MUTED)),
            )
            .font(item.font_id.clone())
            .text_color(color32(COMMON_TEXT))
            .frame(egui::Frame::NONE)
            .desired_width(item.rect.width())
            .interactive(interact),
    );
    if interact && response.has_focus() {
        outcome.focused_text_input = Some(item.id);
        outcome.focused_widget_id = Some(response.id);
    }
    if interact && !item.read_only && response.changed() {
        let truncated = truncate_chars(&value, item.max_length);
        if truncated != item.value {
            outcome.actions.push(HudAction::TextChanged {
                screen_key: item.screen_key.clone(),
                id: item.id,
                value: truncated,
            });
        }
    }
}

/// Slider numérico `[min, max]` con paso: el valor se actualiza en vivo
/// durante el arrastre (acción por frame con `changed()`), igual que el
/// viejo arrastre por puntero, y se cuantiza con la regla de core. Sin
/// callbacks de script en el tipo (hoy tampoco los había): el valor queda
/// en la config. `min >= max` pinta solo la caja (degenerado).
fn draw_range_widget(
    ui: &mut egui::Ui,
    item: &RangeItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    paint_common_frame(&painter, item.rect);
    if item.selected {
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
    if item.min >= item.max {
        return;
    }
    let mut value = item.value;
    let mut slider = egui::Slider::new(&mut value, item.min..=item.max).show_value(false);
    if item.step > 0.0 {
        slider = slider.step_by(item.step as f64);
    }
    let text_h = line_height_pts(ui, &FontId::proportional(14.0));
    let inset_y = ((item.rect.height() - text_h) * 0.5).max(0.0);
    ui.add_space(inset_y);
    let response = ui.add_enabled(interact, slider);
    if response.has_focus() {
        // El foco de teclado es solo para los TextEdit (ver cabecera).
        response.surrender_focus();
    }
    if interact && response.changed() {
        let quantized = range_action_value(value, item.min, item.max, item.step);
        if quantized != item.value {
            outcome.actions.push(HudAction::RangeChanged {
                screen_key: item.screen_key.clone(),
                id: item.id,
                value: quantized,
            });
        }
    }
}

/// Desplegable: en play, `ComboBox` de egui (popup sobre el tema del
/// juego); en edición, la caja cerrada pintada con su chevron, sin popup
/// que capture. La selección viaja como acción al elegir en el popup.
fn draw_select_widget(
    ui: &mut egui::Ui,
    item: &SelectItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    paint_common_frame(&painter, item.rect);
    if item.selected_edit {
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
    let current = item.options.get(item.selected).cloned().unwrap_or_default();

    if !interact {
        // Caja cerrada como el render viejo: texto a la izquierda con su
        // padding (4 % del ancho), truncado antes del chevron (13 %).
        let strip_w = item.rect.width() * 0.13;
        let pad = item.rect.width() * 0.04;
        let sep_x = item.rect.max.x - strip_w;
        let clip = Rect::from_min_max(
            egui::pos2(item.rect.min.x, item.rect.min.y),
            egui::pos2(sep_x, item.rect.max.y),
        );
        if !current.is_empty() {
            let text_painter = painter.with_clip_rect(clip);
            let galley = text_painter.layout(
                current.clone(),
                item.font_id.clone(),
                color32(COMMON_TEXT),
                (clip.width() - pad).max(1.0),
            );
            let pos = egui::pos2(
                item.rect.min.x + pad,
                item.rect.center().y - galley.size().y * 0.5,
            );
            text_painter.galley(pos, galley, color32(COMMON_TEXT));
        }
        painter.line_segment(
            [
                egui::pos2(sep_x, item.rect.min.y),
                egui::pos2(sep_x, item.rect.max.y),
            ],
            Stroke::new(1.0, color32(COMMON_TRACK)),
        );
        let cx = sep_x + strip_w * 0.5;
        let cy = item.rect.center().y;
        let half_w = strip_w * 0.30;
        let half_h = item.rect.height() * 0.20;
        painter.add(Shape::convex_polygon(
            vec![
                egui::pos2(cx - half_w, cy + half_h),
                egui::pos2(cx + half_w, cy + half_h),
                egui::pos2(cx, cy - half_h),
            ],
            color32(COMMON_TEXT),
            Stroke::NONE,
        ));
        return;
    }

    let text_h = line_height_pts(ui, &item.font_id);
    let inset_y = ((item.rect.height() - text_h) * 0.5).max(0.0);
    ui.add_space(inset_y);
    let mut picked: Option<usize> = None;
    let combo = egui::ComboBox::from_id_salt(format!("hud_select:{}:{}", item.screen_key, item.id))
        .selected_text(
            RichText::new(current)
                .font(item.font_id.clone())
                .color(color32(COMMON_TEXT)),
        )
        .width(item.rect.width());
    let inner = combo.show_ui(ui, |ui| {
        for (index, option) in item.options.iter().enumerate() {
            let label = RichText::new(option.clone())
                .font(item.font_id.clone())
                .color(color32(COMMON_TEXT));
            if ui.selectable_label(item.selected == index, label).clicked() {
                picked = Some(index);
            }
        }
    });
    if inner.response.has_focus() {
        inner.response.surrender_focus();
    }
    // El botón del ComboBox pinta su propio fondo del tema; el borde azul
    // común se repinta encima para conservar la caja del tipo.
    painter.add(Shape::rect_stroke(
        item.rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, color32(COMMON_BORDER)),
        StrokeKind::Inside,
    ));
    if let Some(index) = picked
        && index != item.selected
    {
        outcome.actions.push(HudAction::SelectChanged {
            screen_key: item.screen_key.clone(),
            id: item.id,
            index,
        });
    }
}

/// Grupo de radio: un `RadioButton` por fila sobre la caja común. El
/// click elige al momento (el viejo elegía al pulsar, no al soltar).
fn draw_radio_widget(
    ui: &mut egui::Ui,
    item: &RadioItem,
    interact: bool,
    outcome: &mut HudOutcome,
) {
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    paint_common_frame(&painter, item.rect);
    if item.selected_edit {
        paint_selected_outline(&painter, item.rect, item.handle_radius);
    }
    if item.options.is_empty() {
        return;
    }
    let row_h = item.rect.height() / item.options.len() as f32;
    let text_h = line_height_pts(ui, &item.font_id);
    let pad_x = item.rect.width() * 0.04;
    for (index, option) in item.options.iter().enumerate() {
        let row_y = item.rect.min.y + row_h * index as f32;
        let inset_y = ((row_h - text_h) * 0.5).max(0.0);
        let place_rect = Rect::from_min_size(
            egui::pos2(item.rect.min.x + pad_x, row_y + inset_y),
            egui::vec2((item.rect.width() - 2.0 * pad_x).max(1.0), text_h.max(1.0)),
        );
        let label = RichText::new(option.clone())
            .font(item.font_id.clone())
            .color(color32(COMMON_TEXT));
        let response = ui.place(
            place_rect,
            egui::RadioButton::new(item.selected == index, label),
        );
        if response.has_focus() {
            response.surrender_focus();
        }
        if interact && response.clicked() && item.selected != index {
            outcome.actions.push(HudAction::RadioChanged {
                screen_key: item.screen_key.clone(),
                id: item.id,
                index,
            });
        }
    }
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
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        }
    }

    #[test]
    fn textured_buttons_keep_their_script_key_and_texture_path() {
        // Fase 2: el botón con textura también va por egui (no cae a legacy).
        let plain = test_button(None);
        assert_eq!(button_script_key(&plain), "play");

        let mut textured = test_button(Some("btn.png"));
        assert_eq!(button_script_key(&textured), "play");
        assert_eq!(
            textured.texture_path.as_deref(),
            Some("btn.png"),
            "la textura viaja en el snapshot para subirla a egui"
        );

        // Sin clave, el click cae al id (regla del viejo hit-test de menú).
        textured.key = "  ".to_string();
        textured.id = 42;
        assert_eq!(button_script_key(&textured), "42");
    }

    #[test]
    fn inventory_panel_is_passive_in_play_but_not_in_edit() {
        // (interact, passive_container) por capa y contexto.
        // En la capa de menú el panel no sensa click ni estados…
        assert_eq!(
            button_interaction(INVENTORY_PANEL_KEY, true, false),
            (false, true)
        );
        // …ni en la capa del jugador bajo el menú (play sin interacción).
        assert_eq!(
            button_interaction(INVENTORY_PANEL_KEY, false, false),
            (false, true)
        );
        // En edición no es pasivo: elemento HUD normal y seleccionable.
        assert_eq!(
            button_interaction(INVENTORY_PANEL_KEY, false, true),
            (false, false)
        );
        // Las casillas conservan la interacción de su capa.
        assert_eq!(button_interaction("slot_1", true, false), (true, false));
        assert_eq!(button_interaction("slot_1", false, false), (false, false));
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
        assert_eq!(map_key_code(KeyCode::KeyV), Some(egui::Key::V));
        assert_eq!(map_key_code(KeyCode::KeyC), Some(egui::Key::C));
        assert_eq!(map_key_code(KeyCode::Digit3), Some(egui::Key::Num3));
        assert_eq!(map_key_code(KeyCode::F5), Some(egui::Key::F5));
        assert_eq!(map_key_code(KeyCode::Space), Some(egui::Key::Space));
        assert_eq!(map_key_code(KeyCode::AltLeft), None);
    }

    #[test]
    fn hud_refs_sort_by_z_then_id_across_kinds() {
        let refs = sort_hud_refs(vec![
            (2, 5, HudRef::Text(0)),
            (1, 9, HudRef::Button(0)),
            (2, 3, HudRef::Range(0)),
            (1, 4, HudRef::Select(0)),
        ]);
        assert_eq!(
            refs,
            vec![
                HudRef::Select(0),
                HudRef::Button(0),
                HudRef::Range(0),
                HudRef::Text(0)
            ]
        );
    }

    #[test]
    fn hud_refs_sort_z0_before_z1_and_negatives_first() {
        // Repro del editor: z0 se dibuja primero (z1 encima) y los z
        // negativos van antes que el 0; la barra de vida compite en el
        // mismo orden que el resto de tipos.
        let refs = sort_hud_refs(vec![
            (1, 2, HudRef::Button(0)),
            (0, 1, HudRef::Text(0)),
            (-4, 7, HudRef::LifeBar(0)),
            (0, 3, HudRef::LifeBar(1)),
        ]);
        assert_eq!(
            refs,
            vec![
                HudRef::LifeBar(0),
                HudRef::Text(0),
                HudRef::LifeBar(1),
                HudRef::Button(0)
            ]
        );
    }

    #[test]
    fn text_box_font_size_falls_back_to_rect_height_when_zero() {
        // Persistido: 30 px a 1080p sobre viewport de 540 pt → 15 pt.
        assert!((text_box_font_size_pts(30.0, 100.0, 0.5) - 15.0).abs() < 1e-4);
        // Fallback histórico: 0.62 del alto del rect.
        assert!((text_box_font_size_pts(0.0, 100.0, 0.5) - 62.0).abs() < 1e-4);
    }

    #[test]
    fn text_frame_colors_match_the_old_ndc_gizmo_states() {
        // Base (sin selección): marco tenue de los elementos de plantilla.
        assert_eq!(
            text_frame_colors(false, false, false),
            ([0.18, 0.42, 0.88, 0.38], [0.92, 0.94, 1.0, 0.88])
        );
        // Seleccionado con selección única (discos): borde casi blanco.
        assert_eq!(
            text_frame_colors(true, false, true),
            ([0.2, 0.46, 0.9, 0.42], [0.98, 0.99, 1.0, 0.95])
        );
        // Multiselección (sin discos): borde amarillo de selección.
        assert_eq!(
            text_frame_colors(true, false, false),
            ([0.2, 0.46, 0.9, 0.42], [1.0, 0.85, 0.2, 0.95])
        );
        // Editando manda sobre seleccionado.
        assert_eq!(
            text_frame_colors(true, true, true),
            ([0.22, 0.48, 0.95, 0.48], [1.0, 0.92, 0.35, 0.95])
        );
    }

    #[test]
    fn range_action_quantizes_like_the_old_drag() {
        assert_eq!(range_action_value(26.0, 0.0, 100.0, 10.0), 30.0);
        assert_eq!(range_action_value(26.0, 0.0, 100.0, 1.0), 26.0);
        assert_eq!(range_action_value(150.0, 0.0, 100.0, 1.0), 100.0);
        assert!((range_action_value(26.0, 0.0, 100.0, 0.0) - 26.0).abs() < 1e-4);
    }

    #[test]
    fn truncate_chars_respects_max_length() {
        assert_eq!(truncate_chars("abcdef", 0), "abcdef");
        assert_eq!(truncate_chars("abcdef", 3), "abc");
        assert_eq!(truncate_chars("áéí", 2), "áé");
    }

    #[test]
    fn ctrl_v_is_the_only_paste_gesture() {
        let v = PhysicalKey::Code(KeyCode::KeyV);
        let with = |modifiers: Modifiers| EguiHudInput {
            modifiers,
            clipboard_fallback: "pegado".to_string(),
            ..EguiHudInput::default()
        };

        // Sin Ctrl/Cmd no hay pegado (el texto tecleado va por Event::Text).
        assert_eq!(with(Modifiers::default()).paste_text_for(true, v), None);
        let ctrl = || Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::default()
        };
        // Soltar la tecla tampoco pega.
        assert_eq!(with(ctrl()).paste_text_for(false, v), None);
        // Ctrl+otra tecla tampoco (copiar/cortar los resuelve el TextEdit).
        assert_eq!(
            with(ctrl()).paste_text_for(true, PhysicalKey::Code(KeyCode::KeyC)),
            None
        );
        // Ctrl+V pulsado: hay texto que pegar (SO o respaldo interno).
        let pasted = with(ctrl()).paste_text_for(true, v);
        assert!(pasted.is_some_and(|text| !text.is_empty()));
    }
}
