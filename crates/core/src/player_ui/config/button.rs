use crate::i18n::TextValue;

use super::rect::{
    HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, hud_layout_factors, impl_hud_rect,
    source_aspect_from_ndc_rect,
};
use crate::player_ui::animation::HudElementAnimation;

#[derive(Clone, Debug)]
pub struct PlayerUiButton {
    pub id: u32,
    /// Etiqueta opcional del usuario (solo interfaz).
    pub label: String,
    /// Rol interno de plantilla/menú (p. ej. `belt_1`, `opt_vsync`).
    pub role: String,
    /// Visibilidad en play; el editor siempre lo muestra.
    pub visible: bool,
    /// Script Rhai opcional del botón (`fn on_click() { ... }`).
    pub script_rhai: String,
    pub shape_type: String,
    pub round: f32,
    pub background_color: [f32; 4],
    pub texture_path: Option<String>,
    pub transparency_background: f32,
    pub text: TextValue,
    pub text_color: [f32; 4],
    pub transparency_text: f32,
    /// Color de fondo en hover/foco; `None` hereda el fondo base de ese frame.
    ///
    /// RGBA completo: el alfa vive en `color[3]` y NO se multiplica por
    /// `transparency_background` (por eso no hay `transparency_*` de estado).
    /// Hoy solo lo aplica el render 3D (único motor con menú/foco en play);
    /// 2D persiste/transporta el campo pero su render lo ignora.
    pub hover_background_color: Option<[f32; 4]>,
    /// Color de fondo al activar el botón; `None` cae a hover o al fondo base.
    pub pressed_background_color: Option<[f32; 4]>,
    /// Color del texto en hover/foco; `None` hereda el texto base de ese frame.
    pub hover_text_color: Option<[f32; 4]>,
    /// Color del texto al activar el botón; `None` cae a hover o al texto base.
    pub pressed_text_color: Option<[f32; 4]>,
    pub hover_sound: String,
    pub select_sound: String,
    pub font_path: String,
    pub font_name: String,
    /// Tamaño de la fuente del texto en píxeles lógicos a la altura de
    /// referencia de 1080p (la misma referencia isotrópica que `round`/
    /// `border_weight` usan para px→NDC). Siempre presente en snapshots;
    /// el rango se valida al importar/aplicar (`BUTTON_FONT_SIZE_RANGE`).
    pub font_size: f32,
    /// Relleno horizontal (px de referencia 1080) entre el texto y el borde
    /// izquierdo/derecho del botón; controla el ancho del rect.
    pub padding_x: f32,
    /// Relleno vertical (px de referencia 1080) entre el texto y el borde
    /// superior/inferior del botón; controla el alto del rect.
    pub padding_y: f32,
    pub border_color: [f32; 4],
    pub border_weight: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    /// Relación ancho/alto del marco HUD (proporción bloqueada al redimensionar).
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación de entrada del elemento (ver `player_ui::animation`).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    /// Animación de salida del elemento.
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
}

/// Tamaño de fuente por defecto de un botón nuevo, en px lógicos a 1080p.
///
/// Equivale al tamaño que corresponde al rect por defecto (`0.09` NDC de alto):
/// `0.09 * 0.5 * 1080 * 0.62 ≈ 30.1`.
pub const DEFAULT_BUTTON_FONT_SIZE: f32 = 30.0;
/// Padding por defecto de un botón nuevo (px de referencia, por lado y eje).
pub const DEFAULT_BUTTON_PADDING: f32 = 12.0;
/// Rango editable del tamaño de fuente (px lógicos a 1080p).
pub const BUTTON_FONT_SIZE_RANGE: (f32, f32) = (8.0, 120.0);
/// Rango editable del padding (px de referencia, por lado).
pub const BUTTON_PADDING_RANGE: (f32, f32) = (0.0, 64.0);

/// Tamaño NDC para contener un texto de `text_w_px × text_h_px`
/// (medido con el `TextStyle` del motor a `font_size` px lógicos a 1080p,
/// reescalados a píxeles del viewport por el llamante) con `padding_x_px`
/// (horizontal) y `padding_y_px` (vertical) de margen por lado, en px de
/// referencia 1080p: ancho = texto + 2·padding_x, alto = texto + 2·padding_y.
///
/// Conversión **por eje** contra el viewport real (`px·2/vw`,
/// `px·2/vh`, la inversa de `hud_pixel_size`): el padding persistido es
/// nominal a 1080p, así que se escala a píxeles actuales por eje antes de
/// sumar (`padding_x` con `vw/1080`, `padding_y` con `vh/1080`). La
/// referencia isotrópica 1080 solo queda para el render de
/// glifos (`font_size·vh/1080`) y para `round`/`border_weight`, que no
/// reciben viewport. Nunca supera la pantalla (2.0 por eje).
pub fn button_size_ndc_for_text(
    text_w_px: f32,
    text_h_px: f32,
    padding_x_px: f32,
    padding_y_px: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> (f32, f32) {
    let pad_x = padding_x_px.max(0.0);
    let pad_y = padding_y_px.max(0.0);
    let vw = viewport_w.max(1.0);
    let vh = viewport_h.max(1.0);
    let scale_x = vw / HUD_REFERENCE_HEIGHT_PX;
    let scale_y = vh / HUD_REFERENCE_HEIGHT_PX;
    let need_w_px = text_w_px.max(0.0) + 2.0 * pad_x * scale_x;
    let need_h_px = text_h_px.max(0.0) + 2.0 * pad_y * scale_y;
    (
        (need_w_px * 2.0 / vw).min(2.0),
        (need_h_px * 2.0 / vh).min(2.0),
    )
}

pub(super) fn fit_text_rect_to_content(
    width: &mut f32,
    height: &mut f32,
    source_aspect: &mut f32,
    padding_x: f32,
    padding_y: f32,
    text_w_px: f32,
    text_h_px: f32,
    viewport_w: f32,
    viewport_h: f32,
) {
    let (need_w_rendered, need_h_rendered) = button_size_ndc_for_text(
        text_w_px, text_h_px, padding_x, padding_y, viewport_w, viewport_h,
    );
    let (fx, fy) = hud_layout_factors(viewport_w, viewport_h);
    let need_w = need_w_rendered / fx;
    let need_h = need_h_rendered / fy;
    if need_w != *width || need_h != *height {
        *width = need_w;
        *height = need_h;
        *source_aspect = source_aspect_from_ndc_rect(
            *width,
            *height,
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        );
    }
}

impl PlayerUiButton {
    pub fn sync_height_for_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
        super::rect::sync_height_for_viewport(
            &mut self.height,
            self.width,
            self.source_aspect,
            viewport_w,
            viewport_h,
        );
    }

    /// Ajusta el rect al contenido en ambas direcciones: lo fija a
    /// `text_w_px × text_h_px` medidos (a [`PlayerUiButton::font_size`])
    /// más `2·padding_x` / `2·padding_y`. Crece y encoge según suban o
    /// bajen fuente/padding/texto, nunca por debajo de contener el texto
    /// actual con el padding vigente. El centro (`center_x`/`center_y`)
    /// no se toca: el cambio es simétrico respecto al centro. El tamaño
    /// se mide para encajar en el viewport de edición y se guarda en el
    /// espacio autorado (referencia): cada eje se divide por su factor
    /// de [`hud_layout_factors`] y `source_aspect` se fija al rect
    /// autorado, para que el render a cualquier aspecto conserve la
    /// forma ajustada.
    pub fn fit_to_content(
        &mut self,
        text_w_px: f32,
        text_h_px: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) {
        fit_text_rect_to_content(
            &mut self.width,
            &mut self.height,
            &mut self.source_aspect,
            self.padding_x,
            self.padding_y,
            text_w_px,
            text_h_px,
            viewport_w,
            viewport_h,
        );
    }

    /// Override de fondo para el estado actual, si el autor lo definió.
    ///
    /// Precedencia en cascada: `pressed` (si `pressed`) → `hover` (si hover/foco)
    /// → `None` (el render usa el color base, con su `transparency_background`).
    /// Un color de estado se usa tal cual (RGBA completo, sin multiplicar).
    pub fn state_background_color(&self, hovered: bool, pressed: bool) -> Option<[f32; 4]> {
        if pressed && let Some(color) = self.pressed_background_color {
            return Some(color);
        }
        if hovered {
            return self.hover_background_color;
        }
        None
    }

    /// Override de texto para el estado actual; misma cascada que el fondo.
    pub fn state_text_color(&self, hovered: bool, pressed: bool) -> Option<[f32; 4]> {
        if pressed && let Some(color) = self.pressed_text_color {
            return Some(color);
        }
        if hovered {
            return self.hover_text_color;
        }
        None
    }
}

impl_hud_rect!(PlayerUiButton);

pub fn default_button_size_ndc(shape_type: &str) -> (f32, f32) {
    match shape_type {
        "diamond" | "triangle" | "circle" => (0.14, 0.14),
        _ => (0.36, 0.09),
    }
}
