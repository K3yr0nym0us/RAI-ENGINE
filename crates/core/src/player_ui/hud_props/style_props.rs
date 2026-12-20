use crate::player_ui::animation::HudElementAnimation;

/// Formas de botón que saben pintar ambos motores (`button_render`).
pub const BUTTON_SHAPE_TYPES: [&str; 4] = ["rect", "circle", "diamond", "triangle"];

/// `true` si `shape` es una forma de botón soportada por el render HUD.
pub fn is_supported_button_shape_type(shape: &str) -> bool {
    BUTTON_SHAPE_TYPES.contains(&shape)
}

/// Propiedades de estilo de un elemento HUD enviadas por el editor.
///
/// Agrupa los campos visuales ya persistidos en los tipos core (`PlayerUiButton`
/// y, en `PlayerUiTextBox`, `font_path`/`text_color`/`font_size`) para no inflar
/// la firma del macro de props. `None` significa «sin cambio». En
/// `texture_path`, `Some("")` limpia la textura. Los colores
/// `background_color`/`text_color` llevan el alfa en `color[3]`; en el botón
/// al aplicarlos se fija la transparencia correspondiente a `1.0` (mismo
/// criterio que `ui_menu_set_color` en 3D) para no multiplicar el alfa dos
/// veces en el render; la caja de texto no tiene transparencia que fijar.
///
/// Los colores de estado (`hover_*`/`pressed_*`) son `Option<Option<RGBA>>`:
/// el `Option` exterior ausente = «sin cambio», `Some(None)` = limpiar el
/// estado a «sin color de estado» (hereda la base) y `Some(Some(rgba))` = fijar
/// el color. A diferencia de la base, aplicarlos NO toca
/// `transparency_background`/`transparency_text`: el RGBA de estado ya lleva
/// su alfa completo y el render lo usa tal cual. Solo el render 3D los aplica
/// (2D no tiene menú/foco en play); este macro compartido los persiste igual
/// en ambos motores.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HudElementStyleProps {
    /// Solo botones: una de [`BUTTON_SHAPE_TYPES`].
    pub shape_type: Option<String>,
    /// Solo botones: radio de esquina en píxeles, `0..=64`.
    pub round: Option<f32>,
    /// Solo botones: color de fondo RGBA.
    pub background_color: Option<[f32; 4]>,
    /// Botones y cajas de texto: color del texto RGBA (en el botón el alfa
    /// aplicado fija `transparency_text = 1.0`; la caja no tiene esa
    /// transparencia y el RGBA manda solo).
    pub text_color: Option<[f32; 4]>,
    /// Solo botones: color del borde RGBA.
    pub border_color: Option<[f32; 4]>,
    /// Solo botones: grosor del borde (`>= 0`).
    pub border_weight: Option<f32>,
    /// Solo botones: ruta de textura (`""` limpia).
    pub texture_path: Option<String>,
    /// Solo botones: fondo en hover (`Some(None)` limpia el estado).
    pub hover_background_color: Option<Option<[f32; 4]>>,
    /// Solo botones: fondo al activar (`Some(None)` limpia el estado).
    pub pressed_background_color: Option<Option<[f32; 4]>>,
    /// Solo botones: texto en hover (`Some(None)` limpia el estado).
    pub hover_text_color: Option<Option<[f32; 4]>>,
    /// Solo botones: texto al activar (`Some(None)` limpia el estado).
    pub pressed_text_color: Option<Option<[f32; 4]>>,
    /// Textos y botones: ruta de fuente registrada (`""` vuelve a la fuente por defecto).
    pub font_path: Option<String>,
    /// Botones, elementos comunes con texto y cajas de texto: tamaño de
    /// fuente en px lógicos a 1080p (`BUTTON_FONT_SIZE_RANGE` /
    /// `TEXT_FONT_SIZE_RANGE`, el mismo rango). En botón y comunes el rect
    /// crece para contener el texto actual con su padding (macro compartido);
    /// en la caja de texto solo cambia el glifo dentro de su rect
    /// (drag/resize), sin padding ni crecimiento.
    pub font_size: Option<f32>,
    /// Botones y elementos comunes con texto: padding horizontal en px de
    /// referencia por lado (`BUTTON_PADDING_RANGE`); mismo ajuste que `font_size`.
    pub padding_x: Option<f32>,
    /// Botones y elementos comunes con texto: padding vertical en px de
    /// referencia por lado (`BUTTON_PADDING_RANGE`); mismo ajuste que `font_size`.
    pub padding_y: Option<f32>,
    /// Solo text input: texto de ayuda con el valor vacío.
    pub placeholder: Option<String>,
    /// Solo text input: máximo de caracteres (`0` = sin límite).
    pub max_length: Option<u32>,
    /// Solo text input: campo de solo lectura en play.
    pub read_only: Option<bool>,
    /// Solo range: valor/min/max/paso (`None` = sin cambio en cada uno).
    pub range_value: Option<f32>,
    pub range_min: Option<f32>,
    pub range_max: Option<f32>,
    pub range_step: Option<f32>,
    /// Solo select/radio: lista completa de opciones de texto.
    pub options: Option<Vec<String>>,
    /// Solo select/radio: índice seleccionado.
    pub selected_index: Option<usize>,
    /// Solo life bar: color del relleno RGBA (fracción de vida).
    pub fill_color: Option<[f32; 4]>,
    /// Solo life bar: vida máxima (se sanea a `> 0` al aplicar).
    pub life_max_health: Option<f32>,
    /// Solo life bar: vida actual inicial (clamp `0..=max` al aplicar).
    pub life_current_health: Option<f32>,
    /// Solo life bar: mostrar el texto `actual/max` centrado.
    pub life_show_text: Option<bool>,
    /// Solo life bar: marcar como barra activa de la pantalla (radio: al
    /// aplicar `true` se desmarcan las demás de la misma pantalla).
    pub life_active: Option<bool>,
    /// Animación de entrada (al mostrarse; antes único campo `animation`).
    pub animation: Option<HudElementAnimation>,
    /// Duración de la animación de entrada en segundos.
    pub animation_duration: Option<f32>,
    /// Retraso de la animación de entrada en segundos.
    pub animation_delay: Option<f32>,
    /// Repetir en bucle la animación de entrada.
    pub animation_loop: Option<bool>,
    /// Animación de salida (al ocultarse/desaparecer).
    pub exit_animation: Option<HudElementAnimation>,
    /// Duración de la animación de salida en segundos.
    pub exit_animation_duration: Option<f32>,
    /// Retraso de la animación de salida en segundos.
    pub exit_animation_delay: Option<f32>,
    /// Repetir en bucle la animación de salida (la salida igualmente termina
    /// y oculta el elemento al cumplir `delay + duration`).
    pub exit_animation_loop: Option<bool>,
}

impl HudElementStyleProps {
    /// `true` si no trae ningún cambio de estilo.
    pub fn is_empty(&self) -> bool {
        self.shape_type.is_none()
            && self.round.is_none()
            && self.background_color.is_none()
            && self.text_color.is_none()
            && self.border_color.is_none()
            && self.border_weight.is_none()
            && self.texture_path.is_none()
            && self.hover_background_color.is_none()
            && self.pressed_background_color.is_none()
            && self.hover_text_color.is_none()
            && self.pressed_text_color.is_none()
            && self.font_path.is_none()
            && self.font_size.is_none()
            && self.padding_x.is_none()
            && self.padding_y.is_none()
            && self.placeholder.is_none()
            && self.max_length.is_none()
            && self.read_only.is_none()
            && self.range_value.is_none()
            && self.range_min.is_none()
            && self.range_max.is_none()
            && self.range_step.is_none()
            && self.options.is_none()
            && self.selected_index.is_none()
            && self.fill_color.is_none()
            && self.life_max_health.is_none()
            && self.life_current_health.is_none()
            && self.life_show_text.is_none()
            && self.life_active.is_none()
            && self.animation.is_none()
            && self.animation_duration.is_none()
            && self.animation_delay.is_none()
            && self.animation_loop.is_none()
            && self.exit_animation.is_none()
            && self.exit_animation_duration.is_none()
            && self.exit_animation_delay.is_none()
            && self.exit_animation_loop.is_none()
    }

    /// `true` si trae algún campo exclusivo de botón
    /// (forma/textura/estados). Ojo: `text_color` NO cuenta aquí
    /// porque también es válido en la caja de texto y en la barra de vida;
    /// el macro lo valida por tipo aparte. Fondo/borde/grosor/radio tampoco
    /// cuentan: los comparte la barra de vida (ver
    /// [`Self::has_button_or_life_visual_fields`]). Limpiar un estado
    /// (`Some(None)`) también cuenta: sigue siendo de botón.
    pub fn has_button_only_fields(&self) -> bool {
        self.shape_type.is_some()
            || self.texture_path.is_some()
            || self.hover_background_color.is_some()
            || self.pressed_background_color.is_some()
            || self.hover_text_color.is_some()
            || self.pressed_text_color.is_some()
    }

    /// `true` si trae campos visuales compartidos por botón y barra de vida
    /// (fondo, borde, grosor de borde, radio de esquina).
    pub fn has_button_or_life_visual_fields(&self) -> bool {
        self.round.is_some()
            || self.background_color.is_some()
            || self.border_color.is_some()
            || self.border_weight.is_some()
    }

    /// `true` si trae algún campo exclusivo de la barra de vida
    /// (relleno, vida máxima/actual, texto numérico visible).
    pub fn has_life_bar_only_fields(&self) -> bool {
        self.fill_color.is_some()
            || self.life_max_health.is_some()
            || self.life_current_health.is_some()
            || self.life_show_text.is_some()
            || self.life_active.is_some()
    }

    /// `true` si trae algún campo de animación (entrada o salida; válido en
    /// todos los tipos de elemento de la interfaz).
    pub fn has_animation_fields(&self) -> bool {
        self.animation.is_some()
            || self.animation_duration.is_some()
            || self.animation_delay.is_some()
            || self.animation_loop.is_some()
            || self.exit_animation.is_some()
            || self.exit_animation_duration.is_some()
            || self.exit_animation_delay.is_some()
            || self.exit_animation_loop.is_some()
    }

    /// `true` si trae tamaño de fuente o padding (botón, comunes con texto
    /// y, solo `font_size`, la caja de texto).
    pub fn has_font_metric_fields(&self) -> bool {
        self.font_size.is_some() || self.padding_x.is_some() || self.padding_y.is_some()
    }

    /// `true` si trae padding horizontal o vertical (botón y comunes con
    /// texto; la caja de texto no tiene padding).
    pub fn has_padding_fields(&self) -> bool {
        self.padding_x.is_some() || self.padding_y.is_some()
    }

    /// Aplica sobre los campos runtime del elemento los cambios de animación
    /// (entrada + salida) presentes en los props. Ausente = sin cambio.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_animations_to(
        &self,
        animation: &mut HudElementAnimation,
        animation_duration: &mut f32,
        animation_delay: &mut f32,
        animation_loop: &mut bool,
        exit_animation: &mut HudElementAnimation,
        exit_animation_duration: &mut f32,
        exit_animation_delay: &mut f32,
        exit_animation_loop: &mut bool,
    ) {
        if let Some(value) = self.animation {
            *animation = value;
        }
        if let Some(duration) = self.animation_duration
            && duration.is_finite()
        {
            *animation_duration = duration.clamp(
                crate::player_ui::ANIMATION_DURATION_RANGE.0,
                crate::player_ui::ANIMATION_DURATION_RANGE.1,
            );
        }
        if let Some(delay) = self.animation_delay
            && delay.is_finite()
        {
            *animation_delay = delay.clamp(
                crate::player_ui::ANIMATION_DELAY_RANGE.0,
                crate::player_ui::ANIMATION_DELAY_RANGE.1,
            );
        }
        if let Some(looping) = self.animation_loop {
            *animation_loop = looping;
        }
        if let Some(value) = self.exit_animation {
            *exit_animation = value;
        }
        if let Some(duration) = self.exit_animation_duration
            && duration.is_finite()
        {
            *exit_animation_duration = duration.clamp(
                crate::player_ui::ANIMATION_DURATION_RANGE.0,
                crate::player_ui::ANIMATION_DURATION_RANGE.1,
            );
        }
        if let Some(delay) = self.exit_animation_delay
            && delay.is_finite()
        {
            *exit_animation_delay = delay.clamp(
                crate::player_ui::ANIMATION_DELAY_RANGE.0,
                crate::player_ui::ANIMATION_DELAY_RANGE.1,
            );
        }
        if let Some(looping) = self.exit_animation_loop {
            *exit_animation_loop = looping;
        }
    }
}
