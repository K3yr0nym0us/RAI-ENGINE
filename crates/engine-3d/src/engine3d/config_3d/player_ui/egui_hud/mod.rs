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
//!   de UI del editor) y su propio renderer, creados perezosamente en el
//!   primer frame con HUD visible. Usa el pase overlay compartido de
//!   `rai_engine_ui::overlay` y `rai_engine_ui::textures::EguiTextureSync`.
//!   Coexisten con los del editor en proceso: cada renderer sube sus
//!   texturas en el mismo command buffer y dibuja en su pase de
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

mod button;
mod context;
mod dispatch;
mod input;
mod layout;
mod outcome;
mod snapshot;
mod snapshot_build;
mod state;
mod style;
mod theme;
mod widgets;

pub(in crate::engine3d::config_3d::player_ui) use layout::ndc_rect_to_points;
pub(in crate::engine3d::config_3d::player_ui) use style::{color32, scaled_alpha};

pub use context::EguiHud;
pub use input::EguiHudInput;

/// Clave del panel contenedor de la plantilla de inventario
/// (`inventory_panel` en core): fondo pasivo en play, sin hover/pressed/
/// click/foco ni scripts, para que un click en su zona vacía no robe el
/// orden de Areas sobre las casillas. Identificación exacta por key, igual
/// que las firmas de reparación de la plantilla.
pub(crate) const INVENTORY_PANEL_KEY: &str = "inventory_panel";
