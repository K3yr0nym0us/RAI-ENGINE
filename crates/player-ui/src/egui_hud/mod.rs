//! HUD del juego en egui real (migraci�n completa): todos los tipos del
//! Player UI (Text, Button con/sin textura, Image, TextInput, Range, Select,
//! RadioGroup y Object) se pintan y se sensan con widgets/painter de egui en
//! este pase, en orden `z_index` entremezclado. No hay camino NDC de dibujo
//! ni de hit-test para estos tipos: la interacci�n sale de la `Response` de
//! egui (`clicked()`, `changed()`, foco de teclado).
//!
//! Arquitectura del pase:
//! - Un �nico `egui::Context` del juego (tema m�nimo propio en
//!   `apply_game_theme`, con el panel transparente; sin arrastre del crate
//!   de UI del editor) y su propio renderer, creados perezosamente en el
//!   primer frame con HUD visible. Usa el pase overlay compartido de
//!   `rai_engine_ui::overlay` y `rai_engine_ui::textures::EguiTextureSync`.
//!   Coexisten con los del editor en proceso: cada renderer sube sus
//!   texturas en el mismo command buffer y dibuja en su pase de
//!   *dynamic rendering* con `LOAD` sobre la escena.
//! - El pase va al final de `State::render_into`, inmediatamente despu�s del
//!   pase de escena (`FrameRenderer::record` deja la imagen en
//!   `COLOR_ATTACHMENT_OPTIMAL`, igual que espera el pase egui del editor) y
//!   antes de `finish_present` en standalone. Cubre standalone y embebido
//!   con el mismo c�digo: en embebido el `FrameTarget` es el sub-rect del
//!   viewport, as� que el �rea de dibujo recorta al viewport y las primitivas
//!   se desplazan por el offset del viewport (en puntos) antes de dibujar.
//! - Coordenadas egui siempre *locales al viewport* (0,0 arriba-izquierda en
//!   puntos). El host del editor ya traduce el cursor a p�xeles del viewport
//!   antes de reenviarlo, y el standalone usa la ventana entera como
//!   viewport, as� que el mismo mapeo sirve en ambos contextos.
//! - Cada elemento vive en un `Ui` hijo (Id estable pantalla+tipo+id) en la
//!   misma capa del pase, registrados en orden ascendente de `z_index`
//!   (�ltimo registrado encima, tambi�n para el hit-test de egui). Nada de
//!   `Area` por elemento: su apilado persiste entre frames y no segu�a al
//!   `z_index` editado. El popup de un Select es un Area interno de egui
//!   sobre el tema del juego.
//! - Interacci�n real solo en play con el men� abierto
//!   (`preview_playing && !edit_active && ui_menu_open`): en edici�n los
//!   widgets se dibujan sin capturar (TextEdit no interactivo, Slider/Radio
//!   deshabilitados o con la salida ignorada, ComboBox sustituido por la
//!   caja cerrada pintada) para no pelear con el gizmo/drag del editor.
//!   En play con men� se componen dos capas (ver
//!   `player_ui_render_screen_layers`): la pantalla del jugador debajo, con
//!   `interact = false` por item (visible pero sin clicks ni cambios), y la
//!   del men� encima, interactiva; al cerrar el men� queda solo el jugador
//!   con su comportamiento habitual (sin interacci�n egui en play). El panel
//!   contenedor del inventario (`inventory_panel`) es pasivo tambi�n en la
//!   capa de men�: sin hover/pressed/click/foco y con su Area en
//!   `Order::Background` no interactuable, para que un click en su zona
//!   vac�a nunca la eleve sobre las casillas (en edici�n no es pasivo).
//! - Foco de teclado: solo los TextEdit conservan el foco egui (para
//!   teclear). La navegaci�n de men� con flechas/Enter/Espacio/mando sigue
//!   en `menu.rs` (estado `player_ui_menu_focused_key`, sin hit-test): los
//!   botones usan `Sense::CLICK` (no enfocable) para que egui nunca
//!   dispare una segunda activaci�n por teclado, y Slider/Select/Radio
//!   sueltan el foco tras cada frame. El hover de rat�n sincroniza ese
//!   foco de men� por borde de entrada (como el viejo `menu_hover_at`).
//! - Clicks de rat�n: `clicked()` de egui (soltar sobre el mismo widget).
//!   Text/Image/Object sensan click en su rect (el bbox en Object) para
//!   bloquear lo que haya debajo y disparar `on_ui_click("<id>")` igual
//!   que el viejo `menu_click_at`; su dibujo no va por aqu� (Text/Image en
//!   painter, Object en su pase NDC de siempre: ver abajo).
//! - Object (`PlayerUiObject`) es un pol�gono NDC: se compone fuera del
//!   pase egui (relleno en el overlay gizmo y textura en el atlas HUD, como
//!   hasta ahora, sin doble dibujo). El pase egui solo reserva su bbox en
//!   el orden z (bloqueo de click y hueco en la pila), sin pintar encima.
//! - Portapapeles del SO (arboard): el `OutputCommand::CopyText` de egui se
//!   escribe al portapapeles; Ctrl/Cmd+V se traduce a `Event::Paste` con
//!   el texto del SO (con respaldo interno si el SO no est� disponible).
//! - Cursor: el `cursor_icon` de `PlatformOutput` se aplica a la ventana
//!   (en play; en embebido el cursor final lo fija el pase egui del editor,
//!   que va despu�s en el mismo frame).

mod button;
mod context;
mod dispatch;
mod frame;
mod glue;
mod input;
mod layout;
mod life;
mod menu_button;
mod outcome;
mod snapshot;
mod snapshot_build;
mod style;
mod theme;
mod widgets;

pub use context::EguiHud;
pub use frame::{HudFrameParams, render_hud_frame};
pub use input::{EguiHudInput, winit_cursor_icon};
pub use layout::ndc_rect_to_points;
pub use life::{LifeBarDraw, build_life_bar_draw, paint_life_bar};
pub use outcome::{HudAction, HudOutcome};
pub use snapshot::HudSnapshot;
pub use snapshot_build::{HudSnapshotSource, build_hud_snapshot};
pub use style::{color32, scaled_alpha};

/// Clave del panel contenedor de la plantilla de inventario
/// (`inventory_panel` en core): fondo pasivo en play, sin hover/pressed/
/// click/foco ni scripts, para que un click en su zona vac�a no robe el
/// orden de Areas sobre las casillas. Identificaci�n exacta por key, igual
/// que las firmas de reparaci�n de la plantilla.
pub const INVENTORY_PANEL_KEY: &str = "inventory_panel";
