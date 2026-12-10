//! Tipos y utilidades compartidas de la UI HUD del jugador.

use crate::i18n::TextValue;

use super::animation::HudElementAnimation;

/// Rectángulo en NDC (centro + tamaño).
#[derive(Clone, Copy, Debug)]
pub struct UiHudRect {
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug)]
pub struct PlayerUiTextBox {
    pub id: u32,
    pub font_path: String,
    pub font_name: String,
    pub text: TextValue,
    /// Color del texto RGBA (el alfa vive en `color[3]`; a diferencia del
    /// botón no hay `transparency_text` que lo multiplique). Siempre
    /// presente en snapshots; el alta nace con [`DEFAULT_TEXT_COLOR`].
    pub text_color: [f32; 4],
    /// Tamaño de la fuente en píxeles lógicos a la altura de referencia de
    /// 1080p (misma semántica que [`PlayerUiButton::font_size`]): el render
    /// lo escala por `viewport_h / 1080` dentro del rect existente (la caja
    /// NO crece con el contenido, a diferencia del botón; su tamaño lo fijan
    /// `width`/`height` por drag/resize). Siempre presente en snapshots; el
    /// alta nace con [`DEFAULT_TEXT_FONT_SIZE`] y el rango se valida al
    /// importar/aplicar (`TEXT_FONT_SIZE_RANGE`). Un `0` en memoria (instancia
    /// creada por código sin pasar por el alta) cae al tamaño histórico
    /// derivado de la altura del rect (`hud_style`, `0.62·h`).
    pub font_size: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation`); el alta
    /// nace con `None`/`DEFAULT_ANIMATION_DURATION`/`DEFAULT_ANIMATION_DELAY`.
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

pub trait HasUiHudRect {
    fn ui_hud_rect(&self) -> UiHudRect;
}

impl HasUiHudRect for PlayerUiTextBox {
    fn ui_hud_rect(&self) -> UiHudRect {
        UiHudRect {
            center_x: self.center_x,
            center_y: self.center_y,
            width: self.width,
            height: self.height,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PlayerUiButton {
    pub id: u32,
    /// Clave estable para scripts de menú (`on_ui_click("vsync")`).
    pub key: String,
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
    /// Animación básica del elemento (ver `player_ui::animation`).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

/// Altura de referencia (px) para los campos de botón expresados en píxeles
/// (`round`, `border_weight`, `font_size`, `padding`): la misma constante
/// isotrópica que ya usan los renders HUD (`2 / 1080` NDC por px).
pub const HUD_REFERENCE_HEIGHT_PX: f32 = 1080.0;

/// Tamaño de fuente por defecto de un botón nuevo, en px lógicos a 1080p.
///
/// Equivale al tamaño histórico del rect por defecto (`0.09` NDC de alto):
/// `0.09 * 0.5 * 1080 * 0.62 ≈ 30.1`.
pub const DEFAULT_BUTTON_FONT_SIZE: f32 = 30.0;
/// Padding por defecto de un botón nuevo (px de referencia, por lado y eje).
pub const DEFAULT_BUTTON_PADDING: f32 = 12.0;
/// Rango editable del tamaño de fuente (px lógicos a 1080p).
pub const BUTTON_FONT_SIZE_RANGE: (f32, f32) = (8.0, 120.0);
/// Rango editable del padding (px de referencia, por lado).
pub const BUTTON_PADDING_RANGE: (f32, f32) = (0.0, 64.0);

/// Color de texto por defecto de una caja nueva: el blanco puro que el render
/// de texto usaba hasta ahora como tinte fijo (`[1.0; 4]`), para que una caja
/// recién creada se vea igual que antes de existir el campo.
pub const DEFAULT_TEXT_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Tamaño de fuente por defecto de una caja de texto nueva, en px lógicos a
/// 1080p.
///
/// Equivale al tamaño histórico que `hud_style` derivaba de la altura por
/// defecto de una caja nueva (`DEFAULT_BOX_H = 0.09` NDC):
/// `0.09 * 0.5 * 1080 * 0.62 ≈ 30.1`, redondeado igual que
/// [`DEFAULT_BUTTON_FONT_SIZE`] (30.0) porque el alto por defecto coincide.
pub const DEFAULT_TEXT_FONT_SIZE: f32 = 30.0;

/// Rango editable del tamaño de fuente de una caja de texto (px lógicos a
/// 1080p). Es el mismo rango semántico que el del botón
/// ([`BUTTON_FONT_SIZE_RANGE`]): ambos son el tamaño en px del glifo a la
/// referencia isotrópica de 1080p, así que se aliasa para que UI y validación
/// compartan un único recorrido `8..=120`.
pub const TEXT_FONT_SIZE_RANGE: (f32, f32) = BUTTON_FONT_SIZE_RANGE;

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

impl PlayerUiButton {
    pub fn sync_height_for_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
        self.height = ndc_height_for_width(self.width, self.source_aspect, viewport_w, viewport_h);
    }

    /// Ajusta el rect al contenido en ambas direcciones: lo fija a
    /// `text_w_px × text_h_px` medidos (a [`PlayerUiButton::font_size`])
    /// más `2·padding_x` / `2·padding_y`. Crece y encoge según suban o
    /// bajen fuente/padding/texto, nunca por debajo de contener el texto
    /// actual con el padding vigente. El centro (`center_x`/`center_y`)
    /// no se toca: el cambio es simétrico respecto al centro. Fija
    /// `source_aspect` al rect resultante para que el sync por viewport
    /// no revierta el tamaño ajustado.
    pub fn fit_to_content(
        &mut self,
        text_w_px: f32,
        text_h_px: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) {
        let (need_w, need_h) = button_size_ndc_for_text(
            text_w_px,
            text_h_px,
            self.padding_x,
            self.padding_y,
            viewport_w,
            viewport_h,
        );
        if need_w != self.width || need_h != self.height {
            self.width = need_w;
            self.height = need_h;
            self.source_aspect = source_aspect_from_ndc_rect(
                self.width,
                self.height,
                viewport_w.max(1.0),
                viewport_h.max(1.0),
            );
        }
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

impl HasUiHudRect for PlayerUiButton {
    fn ui_hud_rect(&self) -> UiHudRect {
        UiHudRect {
            center_x: self.center_x,
            center_y: self.center_y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Campo de texto editable en play ("elementos comunes").
///
/// A diferencia de [`PlayerUiTextBox`] (texto decorativo del HUD), este tipo
/// captura teclado en play cuando tiene el foco (solo el menú 3D implementa
/// ese foco hoy; en 2D se renderiza con su valor guardado — asimetría
/// documentada igual que hover/pressed en la rebanada 4). Sin colores de
/// botón: fondo/borde/tinta son constantes del render de cada motor; lo
/// editable de texto (fuente/tamaño/padding) sí se comparte con el botón.
#[derive(Clone, Debug)]
pub struct PlayerUiTextInput {
    pub id: u32,
    /// Identidad estable para scripts (`ui_set_text`-like, diseño futuro).
    pub key: String,
    pub visible: bool,
    /// Valor actual (en edición, el texto inicial).
    pub text: TextValue,
    /// Texto de ayuda cuando el valor está vacío (plano, en la lengua del autor).
    pub placeholder: String,
    /// Máximo de caracteres; `0` = sin límite.
    pub max_length: u32,
    pub read_only: bool,
    pub font_path: String,
    pub font_name: String,
    /// Px lógicos a 1080p (misma convención que el botón).
    pub font_size: f32,
    /// Px de referencia por lado para el ajuste al contenido (eje horizontal).
    pub padding_x: f32,
    /// Px de referencia por lado para el ajuste al contenido (eje vertical).
    pub padding_y: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
}

/// Slider numérico arrastrable en play (menú 3D; visual en 2D).
#[derive(Clone, Debug)]
pub struct PlayerUiRange {
    pub id: u32,
    pub key: String,
    pub visible: bool,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    /// Paso de cuantización; `<= 0` se trata como continuo al aplicar.
    pub step: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
}

/// Desplegable de opciones de texto; la lista abierta es estado transitorio
/// de play (3D), nunca se persiste.
#[derive(Clone, Debug)]
pub struct PlayerUiSelect {
    pub id: u32,
    pub key: String,
    pub visible: bool,
    pub options: Vec<String>,
    /// Índice seleccionado (clamp a `options.len() - 1` al aplicar/importar).
    pub selected: usize,
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
}

/// Grupo de radio: exactamente una opción marcada.
#[derive(Clone, Debug)]
pub struct PlayerUiRadioGroup {
    pub id: u32,
    pub key: String,
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    /// Padding vertical por fila (el alto del grupo lo manda `padding_y`).
    pub padding_y: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    /// Alto del grupo completo (suma de filas, ver [`radio_group_height_ndc`]).
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
}

macro_rules! impl_hud_rect {
    ($ty:ty) => {
        impl HasUiHudRect for $ty {
            fn ui_hud_rect(&self) -> UiHudRect {
                UiHudRect {
                    center_x: self.center_x,
                    center_y: self.center_y,
                    width: self.width,
                    height: self.height,
                }
            }
        }
    };
}

/// Barra de vida HUD: fondo completo + relleno según `current_health / max_health`.
///
/// `current_health` es el valor persistido al crear/editar (inicial en play);
/// en play los scripts lo mutan vía `engine.damage_life`/`heal_life`/`set_life`
/// (clamp `0..=max_health` siempre, ver métodos). Sin sistema de muerte:
/// llegar a 0 solo clampea. El diseño (colores/borde/radio/fuente) sigue el
/// patrón del botón: RGBA con el alfa en `color[3]` multiplicado por la
/// transparencia correspondiente (`transparency_background`/`transparency_fill`/
/// `transparency_text`), que se fija a `1.0` al aplicar un color nuevo desde
/// el editor (macro `hud_props`).
#[derive(Clone, Debug)]
pub struct PlayerUiLifeBar {
    pub id: u32,
    /// Clave estable para scripts (`engine.damage_life("life", 10)`).
    pub key: String,
    pub visible: bool,
    /// Script Rhai opcional (`fn on_life_change(key, value, max) { ... }`),
    /// ejecutado al cambiar la vida en play (mismo contexto UI que el botón).
    pub script_rhai: String,
    /// Vida máxima; saneada al importar/aplicar (`> 0`, si no: 100).
    pub max_health: f32,
    /// Vida actual (inicial persistida); clamp `0..=max_health` siempre.
    pub current_health: f32,
    /// Mostrar el texto `actual/max` centrado sobre la barra.
    pub show_text: bool,
    pub background_color: [f32; 4],
    pub transparency_background: f32,
    /// Color del relleno (fracción actual de la barra).
    pub fill_color: [f32; 4],
    pub transparency_fill: f32,
    pub text_color: [f32; 4],
    pub transparency_text: f32,
    pub border_color: [f32; 4],
    pub border_weight: f32,
    pub round: f32,
    pub font_path: String,
    pub font_name: String,
    /// Px lógicos a 1080p (misma convención que el botón).
    pub font_size: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
}

/// Vida máxima por defecto de una barra nueva.
pub const DEFAULT_LIFE_MAX_HEALTH: f32 = 100.0;
/// Fondo por defecto (track vacío), mismo tono que el fondo de botón nuevo.
pub const DEFAULT_LIFE_BACKGROUND_COLOR: [f32; 4] = [0.09, 0.10, 0.14, 1.0];
/// Relleno por defecto (verde de vida llena).
pub const DEFAULT_LIFE_FILL_COLOR: [f32; 4] = [0.16, 0.75, 0.35, 1.0];
/// Borde por defecto, mismo azul que el del botón nuevo.
pub const DEFAULT_LIFE_BORDER_COLOR: [f32; 4] = [0.25, 0.52, 0.92, 1.0];

/// Sanea un máximo de salud: finito y `> 0` se conserva; cualquier otro
/// valor (≤ 0 o no finito) cae al máximo por defecto.
pub fn sanitized_life_max_health(max_health: f32) -> f32 {
    if max_health.is_finite() && max_health > 0.0 {
        max_health
    } else {
        DEFAULT_LIFE_MAX_HEALTH
    }
}

/// Clamp de la vida actual al rango vivo `0..=max` (máximo ya saneado).
pub fn clamped_life_current_health(current_health: f32, max_health: f32) -> f32 {
    let max = sanitized_life_max_health(max_health);
    if current_health.is_finite() {
        current_health.clamp(0.0, max)
    } else {
        0.0
    }
}

/// Formatea un monto de vida: sin decimales cuando es entero
/// (`75` → `"75"`, `75.5` → `"75.5"`).
pub fn format_life_value(value: f32) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1.0e15 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value}")
    }
}

impl PlayerUiLifeBar {
    /// Sanea `max_health` (> 0) y clampea `current_health` a `0..=max`.
    /// Se aplica al importar desde save y al editar/aplicar props.
    pub fn sanitize_health(&mut self) {
        self.max_health = sanitized_life_max_health(self.max_health);
        self.current_health = clamped_life_current_health(self.current_health, self.max_health);
    }

    /// Fracción de barra `current/max` en `0.0..=1.0` (0 si el máximo no es válido).
    pub fn fraction(&self) -> f32 {
        let max = sanitized_life_max_health(self.max_health);
        clamped_life_current_health(self.current_health, max) / max
    }

    /// Aplica daño (monto ≤ 0 o no finito = sin efecto) y devuelve la vida actual.
    pub fn damage(&mut self, amount: f32) -> f32 {
        let amount = if amount.is_finite() {
            amount.max(0.0)
        } else {
            0.0
        };
        self.set_current_health(self.current_health - amount)
    }

    /// Aplica curación (monto ≤ 0 o no finito = sin efecto) y devuelve la vida actual.
    pub fn heal(&mut self, amount: f32) -> f32 {
        let amount = if amount.is_finite() {
            amount.max(0.0)
        } else {
            0.0
        };
        self.set_current_health(self.current_health + amount)
    }

    /// Fija la vida actual con clamp `0..=max` y devuelve el valor aplicado.
    pub fn set_current_health(&mut self, value: f32) -> f32 {
        self.max_health = sanitized_life_max_health(self.max_health);
        self.current_health = clamped_life_current_health(value, self.max_health);
        self.current_health
    }

    /// Texto numérico centrado `actual/max` (enteros sin decimales cuando aplica).
    pub fn display_text(&self) -> String {
        format!(
            "{}/{}",
            format_life_value(self.current_health),
            format_life_value(sanitized_life_max_health(self.max_health))
        )
    }
}

impl_hud_rect!(PlayerUiTextInput);
impl_hud_rect!(PlayerUiRange);
impl_hud_rect!(PlayerUiSelect);
impl_hud_rect!(PlayerUiRadioGroup);
impl_hud_rect!(PlayerUiLifeBar);

/// Cuantiza `value` al paso dentro de `[min, max]` (paso `<= 0` = continuo).
pub fn quantize_range_value(value: f32, min: f32, max: f32, step: f32) -> f32 {
    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
    let clamped = value.clamp(lo, hi);
    if step <= 0.0 || !step.is_finite() {
        return clamped;
    }
    (lo + ((clamped - lo) / step).round() * step).clamp(lo, hi)
}

/// Alto NDC de un grupo de radio: una fila por opción, cada una con la
/// altura de línea de la fuente más `2 * padding_y`, a la referencia 1080p.
pub fn radio_group_height_ndc(options: usize, font_size: f32, padding_y_px: f32) -> f32 {
    let rows = options.max(1) as f32;
    let row_px = (font_size.max(0.0) * 1.25) + 2.0 * padding_y_px.max(0.0);
    (rows * row_px * 2.0 / HUD_REFERENCE_HEIGHT_PX).min(2.0)
}

/// `true` si el punto NDC cae dentro del rect (bordes inclusivos).
pub fn point_in_hud_rect(rect: UiHudRect, x: f32, y: f32) -> bool {
    let (x0, y0, x1, y1) = box_corners(rect);
    x >= x0 && x <= x1 && y >= y0 && y <= y1
}

impl PlayerUiTextInput {
    /// Misma regla de ajuste que el botón: bidireccional, centro fijo y
    /// aspecto fijado al rect resultante (ver [`PlayerUiButton::fit_to_content`]).
    pub fn fit_to_content(
        &mut self,
        text_w_px: f32,
        text_h_px: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) {
        let (need_w, need_h) = button_size_ndc_for_text(
            text_w_px,
            text_h_px,
            self.padding_x,
            self.padding_y,
            viewport_w,
            viewport_h,
        );
        if need_w != self.width || need_h != self.height {
            self.width = need_w;
            self.height = need_h;
            self.source_aspect = source_aspect_from_ndc_rect(
                self.width,
                self.height,
                viewport_w.max(1.0),
                viewport_h.max(1.0),
            );
        }
    }

    /// Aplica el límite de longitud (en caracteres) al valor en curso.
    pub fn truncated_to_max_length(&self, value: &str) -> String {
        if self.max_length == 0 {
            return value.to_string();
        }
        value.chars().take(self.max_length as usize).collect()
    }
}

#[derive(Clone, Debug)]
pub struct PlayerUiImage {
    pub id: u32,
    pub image_path: String,
    pub image_name: String,
    pub center_x: f32,
    pub center_y: f32,
    /// Ancho en NDC; el alto se deriva de `source_aspect` y el viewport.
    pub width: f32,
    pub height: f32,
    /// Relación ancho/alto en píxeles del archivo fuente.
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation`).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

impl PlayerUiImage {
    pub fn sync_height_for_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
        self.height = ndc_height_for_width(self.width, self.source_aspect, viewport_w, viewport_h);
    }

    pub fn ui_hud_rect(&self) -> UiHudRect {
        UiHudRect {
            center_x: self.center_x,
            center_y: self.center_y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Polígono relleno en NDC (objeto visual HUD).
#[derive(Clone, Debug)]
pub struct PlayerUiObject {
    pub id: u32,
    pub vertices: Vec<[f32; 2]>,
    pub fill_color: [f32; 4],
    pub texture_path: Option<String>,
    pub z_index: i32,
    pub locked: bool,
    /// Animación básica del elemento (ver `player_ui::animation`).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
}

/// Alto NDC para conservar proporción de píxeles en pantalla.
pub fn ndc_height_for_width(
    width_ndc: f32,
    source_aspect: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> f32 {
    if source_aspect <= 0.0 || viewport_w <= 0.0 || viewport_h <= 0.0 {
        return width_ndc;
    }
    width_ndc * viewport_h / (viewport_w * source_aspect)
}

/// Relación ancho/alto en píxeles equivalente al rect NDC actual en pantalla.
pub fn source_aspect_from_ndc_rect(
    width_ndc: f32,
    height_ndc: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> f32 {
    if height_ndc <= 0.0 || viewport_w <= 0.0 || viewport_h <= 0.0 {
        return 1.0;
    }
    (width_ndc * viewport_h / (height_ndc * viewport_w)).max(0.01)
}

pub fn default_image_width_ndc(source_aspect: f32) -> f32 {
    let _ = source_aspect;
    0.28_f32
}

pub fn default_button_size_ndc(shape_type: &str) -> (f32, f32) {
    match shape_type {
        "diamond" | "triangle" | "circle" => (0.14, 0.14),
        _ => (0.36, 0.09),
    }
}

pub fn parse_hex_color_rgba(hex: &str, alpha_percent: f32) -> [f32; 4] {
    let v = hex.trim().trim_start_matches('#');
    let (r, g, b) = if v.len() == 3 {
        (
            u8::from_str_radix(&v[0..1], 16).unwrap_or(0),
            u8::from_str_radix(&v[1..2], 16).unwrap_or(0),
            u8::from_str_radix(&v[2..3], 16).unwrap_or(0),
        )
    } else if v.len() >= 6 {
        (
            u8::from_str_radix(&v[0..2], 16).unwrap_or(0),
            u8::from_str_radix(&v[2..4], 16).unwrap_or(0),
            u8::from_str_radix(&v[4..6], 16).unwrap_or(0),
        )
    } else {
        (37, 99, 235)
    };
    let a = (alpha_percent.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0);
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
}

pub fn box_corners(rect: UiHudRect) -> (f32, f32, f32, f32) {
    let hw = rect.width * 0.5;
    let hh = rect.height * 0.5;
    (
        rect.center_x - hw,
        rect.center_y - hh,
        rect.center_x + hw,
        rect.center_y + hh,
    )
}

pub const BOX_STACK_GAP: f32 = 0.11;

/// Esquinas para redimensionar elementos HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerUiResizeHandle {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Redimensiona un rectángulo HUD manteniendo `source_aspect` (escala uniforme desde la esquina opuesta).
pub fn apply_resize_locked_aspect(
    rect: &mut UiHudRect,
    start: UiHudRect,
    handle: PlayerUiResizeHandle,
    start_mouse: [f32; 2],
    cur_mouse: [f32; 2],
    source_aspect: f32,
    viewport_w: f32,
    viewport_h: f32,
    min_width: f32,
) {
    let (sx0, sy0, sx1, sy1) = box_corners(start);
    let min_height = min_width * 0.25;

    let (anchor_x, anchor_y) = match handle {
        PlayerUiResizeHandle::TopLeft => (sx1, sy0),
        PlayerUiResizeHandle::TopRight => (sx0, sy0),
        PlayerUiResizeHandle::BottomLeft => (sx1, sy1),
        PlayerUiResizeHandle::BottomRight => (sx0, sy1),
    };

    let mut free = start;
    apply_resize_free(
        &mut free,
        start,
        handle,
        start_mouse,
        cur_mouse,
        min_width,
        min_height,
    );

    let (fx0, fy0, fx1, fy1) = box_corners(free);
    let mut cand_w = (fx1 - fx0).max(min_width);
    let mut cand_h = (fy1 - fy0).max(min_height);

    if source_aspect > 0.0 && viewport_w > 0.0 && viewport_h > 0.0 {
        let pixel_aspect = viewport_w / viewport_h;
        let w_from_h = cand_h * source_aspect / pixel_aspect;
        let h_from_w = ndc_height_for_width(cand_w, source_aspect, viewport_w, viewport_h);
        if w_from_h >= cand_w {
            cand_w = w_from_h.max(min_width);
            cand_h =
                ndc_height_for_width(cand_w, source_aspect, viewport_w, viewport_h).max(min_height);
        } else {
            cand_h = h_from_w.max(min_height);
            cand_w = (cand_h * source_aspect / pixel_aspect).max(min_width);
            cand_h =
                ndc_height_for_width(cand_w, source_aspect, viewport_w, viewport_h).max(min_height);
        }
    }

    let (x0, y0, x1, y1) = match handle {
        PlayerUiResizeHandle::TopLeft => (anchor_x - cand_w, anchor_y, anchor_x, anchor_y + cand_h),
        PlayerUiResizeHandle::TopRight => {
            (anchor_x, anchor_y, anchor_x + cand_w, anchor_y + cand_h)
        }
        PlayerUiResizeHandle::BottomLeft => {
            (anchor_x - cand_w, anchor_y - cand_h, anchor_x, anchor_y)
        }
        PlayerUiResizeHandle::BottomRight => {
            (anchor_x, anchor_y - cand_h, anchor_x + cand_w, anchor_y)
        }
    };

    rect.center_x = (x0 + x1) * 0.5;
    rect.center_y = (y0 + y1) * 0.5;
    rect.width = (x1 - x0).max(min_width);
    rect.height = (y1 - y0).max(min_height);
}

/// Redimensiona un rectángulo HUD sin bloquear proporción (ancho y alto independientes).
pub fn apply_resize_free(
    rect: &mut UiHudRect,
    start: UiHudRect,
    handle: PlayerUiResizeHandle,
    start_mouse: [f32; 2],
    cur_mouse: [f32; 2],
    min_width: f32,
    min_height: f32,
) {
    let (sx0, sy0, sx1, sy1) = box_corners(start);
    let dx = cur_mouse[0] - start_mouse[0];
    let dy = cur_mouse[1] - start_mouse[1];
    let (mut x0, mut y0, mut x1, mut y1) = (sx0, sy0, sx1, sy1);
    match handle {
        PlayerUiResizeHandle::TopLeft => {
            x0 = (sx0 + dx).min(sx1 - min_width);
            y1 = (sy1 + dy).max(sy0 + min_height);
        }
        PlayerUiResizeHandle::TopRight => {
            x1 = (sx1 + dx).max(sx0 + min_width);
            y1 = (sy1 + dy).max(sy0 + min_height);
        }
        PlayerUiResizeHandle::BottomLeft => {
            x0 = (sx0 + dx).min(sx1 - min_width);
            y0 = (sy0 + dy).min(sy1 - min_height);
        }
        PlayerUiResizeHandle::BottomRight => {
            x1 = (sx1 + dx).max(sx0 + min_width);
            y0 = (sy0 + dy).min(sy1 - min_height);
        }
    }
    rect.center_x = (x0 + x1) * 0.5;
    rect.center_y = (y0 + y1) * 0.5;
    rect.width = (x1 - x0).max(min_width);
    rect.height = (y1 - y0).max(min_height);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button_with_states() -> PlayerUiButton {
        PlayerUiButton {
            id: 1,
            key: "play".to_string(),
            visible: true,
            script_rhai: String::new(),
            shape_type: "rect".to_string(),
            round: 4.0,
            background_color: [0.0, 0.0, 0.0, 1.0],
            texture_path: None,
            transparency_background: 0.5,
            text: TextValue::literal("Play"),
            text_color: [1.0, 1.0, 1.0, 1.0],
            transparency_text: 1.0,
            hover_background_color: Some([0.1, 0.2, 0.3, 0.4]),
            pressed_background_color: Some([0.5, 0.6, 0.7, 0.8]),
            hover_text_color: Some([0.9, 0.8, 0.7, 0.6]),
            pressed_text_color: None,
            font_path: String::new(),
            font_name: String::new(),
            font_size: DEFAULT_BUTTON_FONT_SIZE,
            padding_x: DEFAULT_BUTTON_PADDING,
            padding_y: DEFAULT_BUTTON_PADDING,
            border_color: [0.25, 0.52, 0.92, 1.0],
            border_weight: 1.4,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
            source_aspect: 4.0,
            z_index: 0,
            locked: false,
            animation: crate::player_ui::HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
        }
    }

    #[test]
    fn button_size_ndc_for_text_adds_padding_per_axis() {
        // Viewport 1920x1080: texto 100x20 px actuales, padding_x=10 y
        // padding_y=5 (px a 1080p, distintos por eje). Horizontal escala a
        // 10·(1920/1080)=17.78 px actuales → 135.56 px → NDC 135.56·2/1920.
        // Vertical escala ×(1080/1080)=1 → 20+2·5=30 px → 30·2/1080.
        let (w, h) = button_size_ndc_for_text(100.0, 20.0, 10.0, 5.0, 1920.0, 1080.0);
        let expect_w = (100.0 + 2.0 * 10.0 * (1920.0 / 1080.0)) * 2.0 / 1920.0;
        let expect_h = 30.0 * 2.0 / 1080.0;
        assert!((w - expect_w).abs() < 1e-6, "w={w} expect={expect_w}");
        assert!((h - expect_h).abs() < 1e-6, "h={h} expect={expect_h}");
        // El padding horizontal efectivo ya no es el isotrópico 1080p.
        assert!((w - 120.0 * 2.0 / 1080.0).abs() > 1e-3);
        // Sin padding el mínimo es el propio texto; un texto enorme no
        // supera la pantalla en NDC.
        let (w, h) = button_size_ndc_for_text(10_000.0, 10_000.0, 0.0, 0.0, 1920.0, 1080.0);
        assert_eq!((w, h), (2.0, 2.0));
    }

    #[test]
    fn fit_to_content_grows_and_shrinks_around_a_fixed_center() {
        let mut button = button_with_states();
        button.center_x = 0.2;
        button.center_y = -0.1;
        button.width = 0.10;
        button.height = 0.05;
        button.padding_x = 10.0;
        button.padding_y = 6.0;
        button.fit_to_content(100.0, 20.0, 1920.0, 1080.0);
        let (need_w, need_h) = button_size_ndc_for_text(100.0, 20.0, 10.0, 6.0, 1920.0, 1080.0);
        assert!((button.width - need_w).abs() < 1e-6);
        assert!((button.height - need_h).abs() < 1e-6);
        // Centro fijo: el ajuste es simétrico en ambos ejes.
        assert_eq!((button.center_x, button.center_y), (0.2, -0.1));
        // `source_aspect_from_ndc_rect` pondera por el aspecto del viewport.
        let expected = (need_w * 1080.0 / (need_h * 1920.0)).max(0.01);
        assert!((button.source_aspect - expected).abs() < 1e-4);

        // Bajar texto/padding encoge el rect al nuevo contenido (mismo centro).
        button.padding_x = 2.0;
        button.padding_y = 1.0;
        button.fit_to_content(20.0, 10.0, 1920.0, 1080.0);
        let (need_w, need_h) = button_size_ndc_for_text(20.0, 10.0, 2.0, 1.0, 1920.0, 1080.0);
        assert!((button.width - need_w).abs() < 1e-6);
        assert!((button.height - need_h).abs() < 1e-6);
        assert!(button.width < 0.10 && button.height < 0.05);
        assert_eq!((button.center_x, button.center_y), (0.2, -0.1));
    }

    #[test]
    fn quantize_range_value_clamps_and_snaps_to_step() {
        assert_eq!(quantize_range_value(42.4, 0.0, 100.0, 1.0), 42.0);
        assert_eq!(quantize_range_value(42.6, 0.0, 100.0, 5.0), 45.0);
        assert_eq!(quantize_range_value(-5.0, 0.0, 100.0, 1.0), 0.0);
        assert_eq!(quantize_range_value(500.0, 0.0, 100.0, 1.0), 100.0);
        // Paso no positivo = continuo dentro del rango.
        assert_eq!(quantize_range_value(42.4, 0.0, 100.0, 0.0), 42.4);
        // min/max invertidos se normalizan.
        assert_eq!(quantize_range_value(42.4, 100.0, 0.0, 0.0), 42.4);
    }

    #[test]
    fn radio_height_grows_with_option_count() {
        let one = radio_group_height_ndc(1, 20.0, 10.0);
        let three = radio_group_height_ndc(3, 20.0, 10.0);
        assert!((three - 3.0 * one).abs() < 1e-6, "{one} -> {three}");
        // Sin opciones cuenta como una fila (nunca altura cero).
        assert_eq!(radio_group_height_ndc(0, 20.0, 10.0), one);
    }

    #[test]
    fn point_in_hud_rect_includes_borders() {
        let rect = UiHudRect {
            center_x: 0.0,
            center_y: 0.0,
            width: 0.4,
            height: 0.2,
        };
        assert!(point_in_hud_rect(rect, 0.2, 0.1));
        assert!(point_in_hud_rect(rect, -0.2, -0.1));
        assert!(!point_in_hud_rect(rect, 0.21, 0.0));
        assert!(!point_in_hud_rect(rect, 0.0, -0.11));
    }

    fn life_bar(max_health: f32, current_health: f32) -> PlayerUiLifeBar {
        PlayerUiLifeBar {
            id: 1,
            key: "life_1".to_string(),
            visible: true,
            script_rhai: String::new(),
            max_health,
            current_health,
            show_text: true,
            background_color: DEFAULT_LIFE_BACKGROUND_COLOR,
            transparency_background: 1.0,
            fill_color: DEFAULT_LIFE_FILL_COLOR,
            transparency_fill: 1.0,
            text_color: DEFAULT_TEXT_COLOR,
            transparency_text: 1.0,
            border_color: DEFAULT_LIFE_BORDER_COLOR,
            border_weight: 1.4,
            round: 4.0,
            font_path: String::new(),
            font_name: String::new(),
            font_size: DEFAULT_BUTTON_FONT_SIZE,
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
    fn life_bar_sanitize_fixes_non_positive_max_and_clamps_current() {
        let mut bar = life_bar(0.0, 50.0);
        bar.sanitize_health();
        assert_eq!(bar.max_health, DEFAULT_LIFE_MAX_HEALTH);
        assert_eq!(bar.current_health, 50.0);

        let mut bar = life_bar(-10.0, 999.0);
        bar.sanitize_health();
        assert_eq!(bar.max_health, 100.0);
        assert_eq!(bar.current_health, 100.0);

        let mut bar = life_bar(80.0, -5.0);
        bar.sanitize_health();
        assert_eq!(bar.current_health, 0.0);

        assert_eq!(sanitized_life_max_health(f32::NAN), 100.0);
        assert_eq!(clamped_life_current_health(150.0, 100.0), 100.0);
    }

    #[test]
    fn life_bar_fraction_is_zero_half_and_full() {
        assert_eq!(life_bar(100.0, 0.0).fraction(), 0.0);
        assert_eq!(life_bar(100.0, 50.0).fraction(), 0.5);
        assert_eq!(life_bar(100.0, 100.0).fraction(), 1.0);
        // Fuera de rango clampea antes de fraccionar; máximo inválido no divide por cero.
        assert_eq!(life_bar(100.0, 250.0).fraction(), 1.0);
        assert_eq!(life_bar(0.0, 0.0).fraction(), 0.0);
    }

    #[test]
    fn life_bar_damage_heal_and_set_clamp_to_range() {
        let mut bar = life_bar(100.0, 80.0);
        assert_eq!(bar.damage(30.0), 50.0);
        assert_eq!(bar.damage(999.0), 0.0);
        assert_eq!(bar.heal(25.0), 25.0);
        assert_eq!(bar.heal(999.0), 100.0);
        assert_eq!(bar.set_current_health(42.5), 42.5);
        assert_eq!(bar.set_current_health(-1.0), 0.0);
        // Montos inválidos/no positivos no tienen efecto.
        assert_eq!(bar.heal(-10.0), 0.0);
        assert_eq!(bar.damage(f32::NAN), 0.0);
    }

    #[test]
    fn life_bar_display_text_drops_decimals_for_integers() {
        assert_eq!(life_bar(100.0, 75.0).display_text(), "75/100");
        assert_eq!(life_bar(100.0, 75.5).display_text(), "75.5/100");
        assert_eq!(life_bar(0.0, 0.0).display_text(), "0/100");
    }

    #[test]
    fn state_colors_resolve_pressed_then_hover_then_none() {
        let button = button_with_states();
        // Sin estado: el render cae al color base (con su transparencia).
        assert_eq!(button.state_background_color(false, false), None);
        assert_eq!(button.state_text_color(false, false), None);
        // Hover: RGBA de estado tal cual (sin multiplicar por transparency_*).
        assert_eq!(
            button.state_background_color(true, false),
            Some([0.1, 0.2, 0.3, 0.4])
        );
        assert_eq!(
            button.state_text_color(true, false),
            Some([0.9, 0.8, 0.7, 0.6])
        );
        // Pressed gana al hover cuando está definido.
        assert_eq!(
            button.state_background_color(true, true),
            Some([0.5, 0.6, 0.7, 0.8])
        );
        // Pressed sin color propio cae en cascada al hover, no a la base.
        assert_eq!(
            button.state_text_color(true, true),
            Some([0.9, 0.8, 0.7, 0.6])
        );
        // Pressed sin foco (activación por teclado) sigue aplicando pressed.
        assert_eq!(
            button.state_background_color(false, true),
            Some([0.5, 0.6, 0.7, 0.8])
        );
    }
}
