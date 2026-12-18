//! Bloqueo y `z_index` de elementos HUD (editor), compartido entre motores.

use super::animation::HudElementAnimation;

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
                super::ANIMATION_DURATION_RANGE.0,
                super::ANIMATION_DURATION_RANGE.1,
            );
        }
        if let Some(delay) = self.animation_delay
            && delay.is_finite()
        {
            *animation_delay = delay.clamp(
                super::ANIMATION_DELAY_RANGE.0,
                super::ANIMATION_DELAY_RANGE.1,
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
                super::ANIMATION_DURATION_RANGE.0,
                super::ANIMATION_DURATION_RANGE.1,
            );
        }
        if let Some(delay) = self.exit_animation_delay
            && delay.is_finite()
        {
            *exit_animation_delay = delay.clamp(
                super::ANIMATION_DELAY_RANGE.0,
                super::ANIMATION_DELAY_RANGE.1,
            );
        }
        if let Some(looping) = self.exit_animation_loop {
            *exit_animation_loop = looping;
        }
    }
}

/// Genera en el motor el `impl State` de propiedades del HUD.
#[macro_export]
macro_rules! player_ui_hud_props_impl {
    ($state:ty $(,)?) => {
        impl $state {
            // Aridad de IPC (locked/z/text/key/visible + estilo agrupado); no hay struct común previo.
            #[allow(clippy::too_many_arguments)]
            pub(crate) fn set_player_ui_hud_element_props(
                &mut self,
                element_kind: &str,
                id: u32,
                locked: Option<bool>,
                z_index: Option<i32>,
                text: Option<rai_engine_core::i18n::TextValue>,
                name_key: Option<String>,
                visible: Option<bool>,
                style: &rai_engine_core::player_ui::HudElementStyleProps,
            ) -> Result<(), String> {
                if !self.player_ui_edit_active {
                    return Err("modo edición UI inactivo".into());
                }
                if locked.is_none()
                    && z_index.is_none()
                    && text.is_none()
                    && name_key.is_none()
                    && visible.is_none()
                    && style.is_empty()
                {
                    return Err("sin cambios".into());
                }
                if text.is_some()
                    && !matches!(element_kind, "text" | "button" | "text_input")
                {
                    return Err("texto no soportado para este tipo de elemento HUD".into());
                }
                if style.has_button_only_fields() && element_kind != "button" {
                    return Err(
                        "estilo de botón no soportado para este tipo de elemento HUD".into(),
                    );
                }
                // Fondo/borde/radio: botón y barra de vida (mismo modelo visual).
                if style.has_button_or_life_visual_fields()
                    && !matches!(element_kind, "button" | "life_bar")
                {
                    return Err(
                        "estilo visual no soportado para este tipo de elemento HUD".into(),
                    );
                }
                // Animación: todos los tipos de elemento HUD la soportan
                // (entrada + salida); ya no hay restricción por tipo.
                if style.has_life_bar_only_fields() && element_kind != "life_bar" {
                    return Err(
                        "propiedades de barra de vida no soportadas para este tipo de elemento HUD"
                            .into(),
                    );
                }
                // (barra de vida abajo)
                // El color de texto lo comparten el botón, la caja de texto
                // y la barra de vida (únicos tipos con ese campo en el
                // modelo); el resto de tipos con texto (text
                // input/select/radio) no lo tienen.
                if style.text_color.is_some()
                    && !matches!(element_kind, "button" | "text" | "life_bar")
                {
                    return Err(
                        "color de texto no soportado para este tipo de elemento HUD".into(),
                    );
                }
                // Tamaño de fuente: botón, comunes con texto, caja de texto
                // (solo el glifo, sin padding ni crecimiento) y barra de
                // vida. Padding: botón y comunes, nunca la caja ni la barra.
                if style.font_size.is_some()
                    && !matches!(
                        element_kind,
                        "button" | "text_input" | "select" | "radio" | "text" | "life_bar"
                    )
                {
                    return Err(
                        "tamaño de fuente no soportado para este tipo de elemento HUD".into(),
                    );
                }
                if style.has_padding_fields()
                    && !matches!(
                        element_kind,
                        "button" | "text_input" | "select" | "radio"
                    )
                {
                    return Err(
                        "padding no soportado para este tipo de elemento HUD".into(),
                    );
                }
                if (style.placeholder.is_some()
                    || style.max_length.is_some()
                    || style.read_only.is_some())
                    && element_kind != "text_input"
                {
                    return Err(
                        "propiedades de campo de texto no soportadas para este tipo de elemento HUD"
                            .into(),
                    );
                }
                if (style.range_value.is_some()
                    || style.range_min.is_some()
                    || style.range_max.is_some()
                    || style.range_step.is_some())
                    && element_kind != "range"
                {
                    return Err(
                        "propiedades de rango no soportadas para este tipo de elemento HUD"
                            .into(),
                    );
                }
                if (style.options.is_some() || style.selected_index.is_some())
                    && !matches!(element_kind, "select" | "radio")
                {
                    return Err(
                        "opciones no soportadas para este tipo de elemento HUD".into(),
                    );
                }
                if style.font_path.is_some()
                    && !matches!(
                        element_kind,
                        "text" | "button" | "text_input" | "select" | "radio" | "life_bar"
                    )
                {
                    return Err("fuente no soportada para este tipo de elemento HUD".into());
                }
                if let Some(shape_type) = style.shape_type.as_deref()
                    && !rai_engine_core::player_ui::is_supported_button_shape_type(shape_type)
                {
                    return Err(format!("forma de botón no soportada: {shape_type}"));
                }
                if let Some(font_path) = style.font_path.as_deref()
                    && !font_path.is_empty()
                    && !self.font_store.contains_key(font_path)
                {
                    return Err(format!("fuente no registrada: {font_path}"));
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;

                self.push_undo_player_ui_hud();

                // `text` se mueve dentro de las ramas; se lee antes del match.
                let text_changed = text.is_some();

                match element_kind {
                    "text" => {
                        let Some(list) = self.player_ui_text_boxes.get_mut(&key) else {
                            return Err(format!("cuadro de texto no encontrado: {id}"));
                        };
                        let Some(b) = list.iter_mut().find(|b| b.id == id) else {
                            return Err(format!("cuadro de texto no encontrado: {id}"));
                        };
                        if let Some(l) = locked {
                            b.locked = l;
                        }
                        if let Some(z) = z_index {
                            b.z_index = z;
                        }
                        if let Some(text) = text {
                            b.text = text;
                        }
                        if let Some(font_path) = style.font_path.as_ref() {
                            b.font_path = font_path.clone();
                            b.font_name = if font_path.is_empty() {
                                String::new()
                            } else {
                                self.font_store.get(font_path).cloned().unwrap_or_default()
                            };
                        }
                        if let Some(color) = style.text_color {
                            b.text_color = [
                                color[0].clamp(0.0, 1.0),
                                color[1].clamp(0.0, 1.0),
                                color[2].clamp(0.0, 1.0),
                                color[3].clamp(0.0, 1.0),
                            ];
                        }
                        if let Some(font_size) = style.font_size
                            && font_size.is_finite()
                        {
                            b.font_size = font_size.clamp(
                                rai_engine_core::player_ui::TEXT_FONT_SIZE_RANGE.0,
                                rai_engine_core::player_ui::TEXT_FONT_SIZE_RANGE.1,
                            );
                        }
                        style.apply_animations_to(
                            &mut b.animation,
                            &mut b.animation_duration,
                            &mut b.animation_delay,
                            &mut b.animation_loop,
                            &mut b.exit_animation,
                            &mut b.exit_animation_duration,
                            &mut b.exit_animation_delay,
                            &mut b.exit_animation_loop,
                        );
                    }
                    "button" => {
                        let Some(list) = self.player_ui_buttons.get_mut(&key) else {
                            return Err(format!("botón no encontrado: {id}"));
                        };
                        let Some(b) = list.iter_mut().find(|b| b.id == id) else {
                            return Err(format!("botón no encontrado: {id}"));
                        };
                        if let Some(l) = locked {
                            b.locked = l;
                        }
                        if let Some(z) = z_index {
                            b.z_index = z;
                        }
                        if let Some(text) = text {
                            b.text = text;
                        }
                        if let Some(name_key) = name_key {
                            b.key = name_key;
                        }
                        if let Some(visible) = visible {
                            b.visible = visible;
                        }
                        if let Some(shape_type) = style.shape_type.as_ref() {
                            b.shape_type = shape_type.clone();
                        }
                        if let Some(round) = style.round {
                            b.round = round.clamp(0.0, 64.0);
                        }
                        if let Some(color) = style.background_color {
                            b.background_color = [
                                color[0].clamp(0.0, 1.0),
                                color[1].clamp(0.0, 1.0),
                                color[2].clamp(0.0, 1.0),
                                color[3].clamp(0.0, 1.0),
                            ];
                            b.transparency_background = 1.0;
                        }
                        if let Some(color) = style.text_color {
                            b.text_color = [
                                color[0].clamp(0.0, 1.0),
                                color[1].clamp(0.0, 1.0),
                                color[2].clamp(0.0, 1.0),
                                color[3].clamp(0.0, 1.0),
                            ];
                            b.transparency_text = 1.0;
                        }
                        // Estados: RGBA completo tal cual, sin tocar las
                        // transparencias base (ver doc de `HudElementStyleProps`).
                        // `Some(None)` limpia el estado. El render 2D no los
                        // aplica (sin menú/foco en play); 3D sí (hover/pressed).
                        if let Some(state) = style.hover_background_color {
                            b.hover_background_color = state.map(|color| {
                                [
                                    color[0].clamp(0.0, 1.0),
                                    color[1].clamp(0.0, 1.0),
                                    color[2].clamp(0.0, 1.0),
                                    color[3].clamp(0.0, 1.0),
                                ]
                            });
                        }
                        if let Some(state) = style.pressed_background_color {
                            b.pressed_background_color = state.map(|color| {
                                [
                                    color[0].clamp(0.0, 1.0),
                                    color[1].clamp(0.0, 1.0),
                                    color[2].clamp(0.0, 1.0),
                                    color[3].clamp(0.0, 1.0),
                                ]
                            });
                        }
                        if let Some(state) = style.hover_text_color {
                            b.hover_text_color = state.map(|color| {
                                [
                                    color[0].clamp(0.0, 1.0),
                                    color[1].clamp(0.0, 1.0),
                                    color[2].clamp(0.0, 1.0),
                                    color[3].clamp(0.0, 1.0),
                                ]
                            });
                        }
                        if let Some(state) = style.pressed_text_color {
                            b.pressed_text_color = state.map(|color| {
                                [
                                    color[0].clamp(0.0, 1.0),
                                    color[1].clamp(0.0, 1.0),
                                    color[2].clamp(0.0, 1.0),
                                    color[3].clamp(0.0, 1.0),
                                ]
                            });
                        }
                        if let Some(color) = style.border_color {
                            b.border_color = [
                                color[0].clamp(0.0, 1.0),
                                color[1].clamp(0.0, 1.0),
                                color[2].clamp(0.0, 1.0),
                                color[3].clamp(0.0, 1.0),
                            ];
                        }
                        if let Some(border_weight) = style.border_weight {
                            b.border_weight = border_weight.max(0.0);
                        }
                        if let Some(texture_path) = style.texture_path.as_ref() {
                            b.texture_path = if texture_path.trim().is_empty() {
                                None
                            } else {
                                Some(texture_path.clone())
                            };
                        }
                        if let Some(font_path) = style.font_path.as_ref() {
                            b.font_path = font_path.clone();
                            b.font_name = if font_path.is_empty() {
                                String::new()
                            } else {
                                self.font_store.get(font_path).cloned().unwrap_or_default()
                            };
                        }
                        if let Some(font_size) = style.font_size
                            && font_size.is_finite()
                        {
                            b.font_size = font_size.clamp(
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                            );
                        }
                        if let Some(padding) = style.padding_x
                            && padding.is_finite()
                        {
                            b.padding_x = padding.clamp(
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                            );
                        }
                        if let Some(padding) = style.padding_y
                            && padding.is_finite()
                        {
                            b.padding_y = padding.clamp(
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                            );
                        }
                        style.apply_animations_to(
                            &mut b.animation,
                            &mut b.animation_duration,
                            &mut b.animation_delay,
                            &mut b.animation_loop,
                            &mut b.exit_animation,
                            &mut b.exit_animation_duration,
                            &mut b.exit_animation_delay,
                            &mut b.exit_animation_loop,
                        );
                    }
                    "text_input" => {
                        let Some(list) = self.player_ui_text_inputs.get_mut(&key) else {
                            return Err(format!("campo de texto no encontrado: {id}"));
                        };
                        let Some(b) = list.iter_mut().find(|b| b.id == id) else {
                            return Err(format!("campo de texto no encontrado: {id}"));
                        };
                        if let Some(l) = locked {
                            b.locked = l;
                        }
                        if let Some(z) = z_index {
                            b.z_index = z;
                        }
                        if let Some(text) = text {
                            b.text = text;
                        }
                        if let Some(name_key) = name_key {
                            b.key = name_key;
                        }
                        if let Some(visible) = visible {
                            b.visible = visible;
                        }
                        if let Some(placeholder) = style.placeholder.as_ref() {
                            b.placeholder = placeholder.clone();
                        }
                        if let Some(max_length) = style.max_length {
                            b.max_length = max_length;
                        }
                        if let Some(read_only) = style.read_only {
                            b.read_only = read_only;
                        }
                        if let Some(font_path) = style.font_path.as_ref() {
                            b.font_path = font_path.clone();
                            b.font_name = if font_path.is_empty() {
                                String::new()
                            } else {
                                self.font_store.get(font_path).cloned().unwrap_or_default()
                            };
                        }
                        if let Some(font_size) = style.font_size
                            && font_size.is_finite()
                        {
                            b.font_size = font_size.clamp(
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                            );
                        }
                        if let Some(padding) = style.padding_x
                            && padding.is_finite()
                        {
                            b.padding_x = padding.clamp(
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                            );
                        }
                        if let Some(padding) = style.padding_y
                            && padding.is_finite()
                        {
                            b.padding_y = padding.clamp(
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                            );
                        }
                        style.apply_animations_to(
                            &mut b.animation,
                            &mut b.animation_duration,
                            &mut b.animation_delay,
                            &mut b.animation_loop,
                            &mut b.exit_animation,
                            &mut b.exit_animation_duration,
                            &mut b.exit_animation_delay,
                            &mut b.exit_animation_loop,
                        );
                    }
                    "range" => {
                        let Some(list) = self.player_ui_ranges.get_mut(&key) else {
                            return Err(format!("rango no encontrado: {id}"));
                        };
                        let Some(r) = list.iter_mut().find(|r| r.id == id) else {
                            return Err(format!("rango no encontrado: {id}"));
                        };
                        if let Some(l) = locked {
                            r.locked = l;
                        }
                        if let Some(z) = z_index {
                            r.z_index = z;
                        }
                        if let Some(name_key) = name_key {
                            r.key = name_key;
                        }
                        if let Some(visible) = visible {
                            r.visible = visible;
                        }
                        if let Some(min) = style.range_min
                            && min.is_finite()
                        {
                            r.min = min;
                        }
                        if let Some(max) = style.range_max
                            && max.is_finite()
                        {
                            r.max = max;
                        }
                        if let Some(step) = style.range_step
                            && step.is_finite()
                        {
                            r.step = step.max(0.0);
                        }
                        if r.min > r.max {
                            std::mem::swap(&mut r.min, &mut r.max);
                        }
                        let wanted = style.range_value.filter(|v| v.is_finite()).unwrap_or(r.value);
                        r.value =
                            rai_engine_core::player_ui::quantize_range_value(
                                wanted, r.min, r.max, r.step,
                            );
                        style.apply_animations_to(
                            &mut r.animation,
                            &mut r.animation_duration,
                            &mut r.animation_delay,
                            &mut r.animation_loop,
                            &mut r.exit_animation,
                            &mut r.exit_animation_duration,
                            &mut r.exit_animation_delay,
                            &mut r.exit_animation_loop,
                        );
                    }
                    "select" => {
                        let Some(list) = self.player_ui_selects.get_mut(&key) else {
                            return Err(format!("desplegable no encontrado: {id}"));
                        };
                        let Some(s) = list.iter_mut().find(|s| s.id == id) else {
                            return Err(format!("desplegable no encontrado: {id}"));
                        };
                        if let Some(l) = locked {
                            s.locked = l;
                        }
                        if let Some(z) = z_index {
                            s.z_index = z;
                        }
                        if let Some(name_key) = name_key {
                            s.key = name_key;
                        }
                        if let Some(visible) = visible {
                            s.visible = visible;
                        }
                        if let Some(options) = style.options.as_ref()
                            && !options.is_empty()
                        {
                            s.options = options.clone();
                        }
                        if let Some(selected) = style.selected_index {
                            s.selected = selected;
                        }
                        s.selected = if s.options.is_empty() {
                            0
                        } else {
                            s.selected.min(s.options.len() - 1)
                        };
                        if let Some(font_path) = style.font_path.as_ref() {
                            s.font_path = font_path.clone();
                            s.font_name = if font_path.is_empty() {
                                String::new()
                            } else {
                                self.font_store.get(font_path).cloned().unwrap_or_default()
                            };
                        }
                        if let Some(font_size) = style.font_size
                            && font_size.is_finite()
                        {
                            s.font_size = font_size.clamp(
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                            );
                        }
                        if let Some(padding) = style.padding_x
                            && padding.is_finite()
                        {
                            s.padding_x = padding.clamp(
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                            );
                        }
                        if let Some(padding) = style.padding_y
                            && padding.is_finite()
                        {
                            s.padding_y = padding.clamp(
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                            );
                        }
                        style.apply_animations_to(
                            &mut s.animation,
                            &mut s.animation_duration,
                            &mut s.animation_delay,
                            &mut s.animation_loop,
                            &mut s.exit_animation,
                            &mut s.exit_animation_duration,
                            &mut s.exit_animation_delay,
                            &mut s.exit_animation_loop,
                        );
                    }
                    "radio" => {
                        let Some(list) = self.player_ui_radios.get_mut(&key) else {
                            return Err(format!("grupo de radio no encontrado: {id}"));
                        };
                        let Some(r) = list.iter_mut().find(|r| r.id == id) else {
                            return Err(format!("grupo de radio no encontrado: {id}"));
                        };
                        if let Some(l) = locked {
                            r.locked = l;
                        }
                        if let Some(z) = z_index {
                            r.z_index = z;
                        }
                        if let Some(name_key) = name_key {
                            r.key = name_key;
                        }
                        if let Some(visible) = visible {
                            r.visible = visible;
                        }
                        if let Some(options) = style.options.as_ref()
                            && !options.is_empty()
                        {
                            r.options = options.clone();
                        }
                        if let Some(selected) = style.selected_index {
                            r.selected = selected;
                        }
                        r.selected = if r.options.is_empty() {
                            0
                        } else {
                            r.selected.min(r.options.len() - 1)
                        };
                        if let Some(font_path) = style.font_path.as_ref() {
                            r.font_path = font_path.clone();
                            r.font_name = if font_path.is_empty() {
                                String::new()
                            } else {
                                self.font_store.get(font_path).cloned().unwrap_or_default()
                            };
                        }
                        if let Some(font_size) = style.font_size
                            && font_size.is_finite()
                        {
                            r.font_size = font_size.clamp(
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                            );
                        }
                        if let Some(padding) = style.padding_x
                            && padding.is_finite()
                        {
                            r.padding_x = padding.clamp(
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                            );
                        }
                        if let Some(padding) = style.padding_y
                            && padding.is_finite()
                        {
                            r.padding_y = padding.clamp(
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_PADDING_RANGE.1,
                            );
                        }
                        // El alto sigue al número de filas/fuente/padding.
                        r.height = rai_engine_core::player_ui::radio_group_height_ndc(
                            r.options.len(),
                            r.font_size,
                            r.padding_y,
                        );
                        // Authored height/aspect at the reference viewport
                        // (radio_group_height_ndc is already ref-based).
                        r.source_aspect =
                            rai_engine_core::player_ui::source_aspect_from_ndc_rect(
                                r.width,
                                r.height,
                                rai_engine_core::player_ui::HUD_REFERENCE_WIDTH_PX,
                                rai_engine_core::player_ui::HUD_REFERENCE_HEIGHT_PX,
                            );
                        style.apply_animations_to(
                            &mut r.animation,
                            &mut r.animation_duration,
                            &mut r.animation_delay,
                            &mut r.animation_loop,
                            &mut r.exit_animation,
                            &mut r.exit_animation_duration,
                            &mut r.exit_animation_delay,
                            &mut r.exit_animation_loop,
                        );
                    }
                    "life_bar" => {
                        let Some(list) = self.player_ui_life_bars.get_mut(&key) else {
                            return Err(format!("barra de vida no encontrada: {id}"));
                        };
                        let Some(b) = list.iter_mut().find(|b| b.id == id) else {
                            return Err(format!("barra de vida no encontrada: {id}"));
                        };
                        if let Some(l) = locked {
                            b.locked = l;
                        }
                        if let Some(z) = z_index {
                            b.z_index = z;
                        }
                        if let Some(name_key) = name_key {
                            b.key = name_key;
                        }
                        if let Some(visible) = visible {
                            b.visible = visible;
                        }
                        // Vida: primero el máximo saneado (> 0), después la
                        // actual clampeada a `0..=max`; el saneado final
                        // re-clampea si solo cambió el máximo.
                        if let Some(max) = style.life_max_health
                            && max.is_finite()
                        {
                            b.max_health =
                                rai_engine_core::player_ui::sanitized_life_max_health(max);
                        }
                        if let Some(current) = style.life_current_health
                            && current.is_finite()
                        {
                            b.current_health = rai_engine_core::player_ui::clamped_life_current_health(
                                current,
                                b.max_health,
                            );
                        }
                        b.sanitize_health();
                        if let Some(show_text) = style.life_show_text {
                            b.show_text = show_text;
                        }
                        if let Some(round) = style.round {
                            b.round = round.clamp(0.0, 64.0);
                        }
                        if let Some(color) = style.background_color {
                            b.background_color = [
                                color[0].clamp(0.0, 1.0),
                                color[1].clamp(0.0, 1.0),
                                color[2].clamp(0.0, 1.0),
                                color[3].clamp(0.0, 1.0),
                            ];
                            b.transparency_background = 1.0;
                        }
                        if let Some(color) = style.fill_color {
                            b.fill_color = [
                                color[0].clamp(0.0, 1.0),
                                color[1].clamp(0.0, 1.0),
                                color[2].clamp(0.0, 1.0),
                                color[3].clamp(0.0, 1.0),
                            ];
                            b.transparency_fill = 1.0;
                        }
                        if let Some(color) = style.text_color {
                            b.text_color = [
                                color[0].clamp(0.0, 1.0),
                                color[1].clamp(0.0, 1.0),
                                color[2].clamp(0.0, 1.0),
                                color[3].clamp(0.0, 1.0),
                            ];
                            b.transparency_text = 1.0;
                        }
                        if let Some(color) = style.border_color {
                            b.border_color = [
                                color[0].clamp(0.0, 1.0),
                                color[1].clamp(0.0, 1.0),
                                color[2].clamp(0.0, 1.0),
                                color[3].clamp(0.0, 1.0),
                            ];
                        }
                        if let Some(border_weight) = style.border_weight {
                            b.border_weight = border_weight.max(0.0);
                        }
                        if let Some(font_path) = style.font_path.as_ref() {
                            b.font_path = font_path.clone();
                            b.font_name = if font_path.is_empty() {
                                String::new()
                            } else {
                                self.font_store.get(font_path).cloned().unwrap_or_default()
                            };
                        }
                        if let Some(font_size) = style.font_size
                            && font_size.is_finite()
                        {
                            b.font_size = font_size.clamp(
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.0,
                                rai_engine_core::player_ui::BUTTON_FONT_SIZE_RANGE.1,
                            );
                        }
                        style.apply_animations_to(
                            &mut b.animation,
                            &mut b.animation_duration,
                            &mut b.animation_delay,
                            &mut b.animation_loop,
                            &mut b.exit_animation,
                            &mut b.exit_animation_duration,
                            &mut b.exit_animation_delay,
                            &mut b.exit_animation_loop,
                        );
                        // Activa (radio atómico): marcar esta desmarca las
                        // demás barras de la misma pantalla en esta misma
                        // aplicación (el undo ya se apiló arriba). Desmarcar
                        // solo la deja a ella inactiva (el ensure la
                        // re-marca en la próxima pasada de carga).
                        if let Some(active) = style.life_active {
                            if active {
                                rai_engine_core::player_ui::set_active_life_bar(list, id);
                            } else if let Some(bar) =
                                list.iter_mut().find(|bar| bar.id == id)
                            {
                                bar.active = false;
                            }
                        }
                    }
                    "image" => {
                        let Some(list) = self.player_ui_images.get_mut(&key) else {
                            return Err(format!("imagen no encontrada: {id}"));
                        };
                        let Some(img) = list.iter_mut().find(|i| i.id == id) else {
                            return Err(format!("imagen no encontrada: {id}"));
                        };
                        if let Some(l) = locked {
                            img.locked = l;
                        }
                        if let Some(z) = z_index {
                            img.z_index = z;
                        }
                        style.apply_animations_to(
                            &mut img.animation,
                            &mut img.animation_duration,
                            &mut img.animation_delay,
                            &mut img.animation_loop,
                            &mut img.exit_animation,
                            &mut img.exit_animation_duration,
                            &mut img.exit_animation_delay,
                            &mut img.exit_animation_loop,
                        );
                    }
                    "object" => {
                        let Some(list) = self.player_ui_objects.get_mut(&key) else {
                            return Err(format!("objeto no encontrado: {id}"));
                        };
                        let Some(obj) = list.iter_mut().find(|o| o.id == id) else {
                            return Err(format!("objeto no encontrado: {id}"));
                        };
                        if let Some(l) = locked {
                            obj.locked = l;
                        }
                        if let Some(z) = z_index {
                            obj.z_index = z;
                        }
                        style.apply_animations_to(
                            &mut obj.animation,
                            &mut obj.animation_duration,
                            &mut obj.animation_delay,
                            &mut obj.animation_loop,
                            &mut obj.exit_animation,
                            &mut obj.exit_animation_duration,
                            &mut obj.exit_animation_delay,
                            &mut obj.exit_animation_loop,
                        );
                    }
                    _ => return Err(format!("tipo de elemento HUD desconocido: {element_kind}")),
                };

                // Cambiar la animación la reinicia en la preview/play.
                if style.has_animation_fields() {
                    self.player_ui_animation_epoch = std::time::Instant::now();
                }

                // Ajuste al contenido del botón: si cambian texto, fuente,
                // tamaño de fuente o padding (x/y), el rect se reajusta en
                // ambas direcciones (centro fijo) al texto actual medido con
                // el `TextSystem` compartido a su `font_size` persistido más
                // el padding por eje. Mide fuera del borrow de la lista y
                // reaplica sobre el mismo botón; el `push_undo` de arriba ya
                // cubre el cambio completo.
                if matches!(element_kind, "button" | "text_input")
                    && (text_changed
                        || style.font_path.is_some()
                        || style.font_size.is_some()
                        || style.padding_x.is_some()
                        || style.padding_y.is_some()
                        || style.placeholder.is_some())
                {
                    // Para el text input se mide el valor actual o, si está
                    // vacío, el placeholder (lo que se ve en play).
                    let snapshot = if element_kind == "button" {
                        self.player_ui_buttons
                            .get(&key)
                            .and_then(|list| list.iter().find(|b| b.id == id))
                            .map(|b| {
                                (
                                    b.text.clone(),
                                    b.font_path.clone(),
                                    b.font_name.clone(),
                                    b.font_size,
                                )
                            })
                    } else {
                        self.player_ui_text_inputs
                            .get(&key)
                            .and_then(|list| list.iter().find(|b| b.id == id))
                            .map(|b| {
                                (
                                    if b.text.source_text().trim().is_empty() {
                                        rai_engine_core::i18n::TextValue::literal(
                                            b.placeholder.clone(),
                                        )
                                    } else {
                                        b.text.clone()
                                    },
                                    b.font_path.clone(),
                                    b.font_name.clone(),
                                    b.font_size,
                                )
                            })
                    };
                    if let Some((value, font_path, font_name, font_size)) = snapshot
                        && let Ok(resolved) = self.i18n.resolve(&value)
                        && !resolved.display.trim().is_empty()
                        && let Ok(family) = self.i18n.ensure_font(&font_path, &font_name)
                    {
                        let language = self.i18n.text_shaping_language(&value);
                        let mut measure_style =
                            rai_engine_core::text::TextStyle::new(family, font_size);
                        measure_style.language = Some(language);
                        let raster = self
                            .i18n
                            .text_system_mut()
                            .rasterize(&resolved.display, &measure_style);
                        let vw = self.size.width.max(1) as f32;
                        let vh = self.size.height.max(1) as f32;
                        if element_kind == "button" {
                            if let Some(list) = self.player_ui_buttons.get_mut(&key)
                                && let Some(b) = list.iter_mut().find(|b| b.id == id)
                            {
                                b.fit_to_content(
                                    raster.width as f32,
                                    raster.height as f32,
                                    vw,
                                    vh,
                                );
                            }
                        } else if let Some(list) = self.player_ui_text_inputs.get_mut(&key)
                            && let Some(b) = list.iter_mut().find(|b| b.id == id)
                        {
                            b.fit_to_content(
                                raster.width as f32,
                                raster.height as f32,
                                vw,
                                vh,
                            );
                        }
                    }
                }

                if locked == Some(true) {
                    if self.player_ui_selected_text_id == Some(id) && element_kind == "text" {
                        self.player_ui_selected_text_id = None;
                    }
                    if self.player_ui_selected_button_id == Some(id) && element_kind == "button" {
                        self.player_ui_selected_button_id = None;
                    }
                    if self.player_ui_selected_image_id == Some(id) && element_kind == "image" {
                        self.player_ui_selected_image_id = None;
                    }
                    if self.player_ui_selected_object_id == Some(id) && element_kind == "object" {
                        self.player_ui_selected_object_id = None;
                    }
                    if self.player_ui_selected_text_input_id == Some(id)
                        && element_kind == "text_input"
                    {
                        self.player_ui_selected_text_input_id = None;
                    }
                    if self.player_ui_selected_range_id == Some(id) && element_kind == "range" {
                        self.player_ui_selected_range_id = None;
                    }
                    if self.player_ui_selected_select_id == Some(id) && element_kind == "select" {
                        self.player_ui_selected_select_id = None;
                    }
                    if self.player_ui_selected_radio_id == Some(id) && element_kind == "radio" {
                        self.player_ui_selected_radio_id = None;
                    }
                    if self.player_ui_selected_life_bar_id == Some(id)
                        && element_kind == "life_bar"
                    {
                        self.player_ui_selected_life_bar_id = None;
                    }
                    if self.player_ui_text_editing_id == Some(id) && element_kind == "text" {
                        self.player_ui_text_editing_id = None;
                    }
                    self.player_ui_text_drag = None;
                }

                self.rebuild_player_ui_overlay();
                self.sync_life_bar_readback();
                self.emit_player_ui_text_boxes_list();
                Ok(())
            }

            pub(crate) fn set_player_ui_object_style(
                &mut self,
                id: u32,
                fill_color: Option<[f32; 4]>,
                texture_path: Option<String>,
                clear_texture: bool,
                live: bool,
                skip_undo: bool,
            ) -> Result<(), String> {
                if !self.player_ui_edit_active {
                    return Err("modo edición UI inactivo".into());
                }
                if fill_color.is_none() && texture_path.is_none() && !clear_texture {
                    return Err("sin cambios".into());
                }
                let key = self
                    .player_ui_screen_key()
                    .ok_or_else(|| "contexto de pantalla UI no definido".to_string())?;

                if !skip_undo && !self.preview_playing {
                    self.push_undo_player_ui_hud();
                }

                if let Some(ref path) = texture_path
                    && !path.trim().is_empty()
                    && !self.hud_image_store.contains_key(path)
                {
                    return Err(format!("imagen no registrada: {path}"));
                }

                let Some(list) = self.player_ui_objects.get_mut(&key) else {
                    return Err(format!("objeto no encontrado: {id}"));
                };
                let Some(obj) = list.iter_mut().find(|o| o.id == id) else {
                    return Err(format!("objeto no encontrado: {id}"));
                };

                if let Some(color) = fill_color {
                    obj.fill_color = color;
                }
                if clear_texture {
                    obj.texture_path = None;
                } else if let Some(path) = texture_path {
                    if path.trim().is_empty() {
                        obj.texture_path = None;
                    } else {
                        obj.texture_path = Some(path);
                    }
                }

                if live {
                    self.rebuild_player_ui_overlay_live();
                } else {
                    self.rebuild_player_ui_overlay();
                    self.emit_player_ui_text_boxes_list();
                    log::info!("[player-ui] estilo objeto actualizado: id={id}");
                }
                Ok(())
            }

            pub(crate) fn player_ui_text_locked(&self, id: u32) -> bool {
                self.player_ui_text_key()
                    .and_then(|key| self.player_ui_text_boxes.get(&key))
                    .and_then(|list| list.iter().find(|b| b.id == id))
                    .is_some_and(|b| b.locked)
            }

            pub(crate) fn player_ui_button_locked(&self, id: u32) -> bool {
                self.player_ui_text_key()
                    .and_then(|key| self.player_ui_buttons.get(&key))
                    .and_then(|list| list.iter().find(|b| b.id == id))
                    .is_some_and(|b| b.locked)
            }

            pub(crate) fn player_ui_image_locked(&self, id: u32) -> bool {
                self.player_ui_text_key()
                    .and_then(|key| self.player_ui_images.get(&key))
                    .and_then(|list| list.iter().find(|i| i.id == id))
                    .is_some_and(|i| i.locked)
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_props_empty_only_when_no_field_is_set() {
        assert!(HudElementStyleProps::default().is_empty());
        assert!(
            !HudElementStyleProps {
                round: Some(4.0),
                ..Default::default()
            }
            .is_empty()
        );
        assert!(
            !HudElementStyleProps {
                font_path: Some(String::new()),
                ..Default::default()
            }
            .is_empty()
        );
    }

    #[test]
    fn button_only_fields_exclude_font_path() {
        assert!(!HudElementStyleProps::default().has_button_only_fields());
        assert!(
            !HudElementStyleProps {
                font_path: Some("fonts/default.ttf".into()),
                ..Default::default()
            }
            .has_button_only_fields()
        );
        assert!(
            HudElementStyleProps {
                shape_type: Some("circle".into()),
                ..Default::default()
            }
            .has_button_only_fields()
        );
        assert!(
            HudElementStyleProps {
                texture_path: Some(String::new()),
                ..Default::default()
            }
            .has_button_only_fields()
        );
    }

    #[test]
    fn state_color_fields_are_button_only_and_clearing_counts_as_change() {
        // Fijar un color de estado: cambio exclusivo de botón.
        let set_hover = HudElementStyleProps {
            hover_background_color: Some(Some([2.0, -1.0, 0.5, 1.0])),
            ..Default::default()
        };
        assert!(!set_hover.is_empty());
        assert!(set_hover.has_button_only_fields());

        // Limpiar un estado (`Some(None)`) también es un cambio de botón:
        // sin esto el macro lo rechazaría como "sin cambios" o en tipos no botón.
        let clear_pressed_text = HudElementStyleProps {
            pressed_text_color: Some(None),
            ..Default::default()
        };
        assert!(!clear_pressed_text.is_empty());
        assert!(clear_pressed_text.has_button_only_fields());

        for props in [
            HudElementStyleProps {
                pressed_background_color: Some(Some([0.0; 4])),
                ..Default::default()
            },
            HudElementStyleProps {
                hover_text_color: Some(None),
                ..Default::default()
            },
        ] {
            assert!(!props.is_empty());
            assert!(props.has_button_only_fields());
        }
    }

    #[test]
    fn font_size_and_padding_are_font_metric_changes_not_button_only() {
        // Los comparten botón y elementos comunes con texto (text input,
        // select, radio): el macro los valida por tipo, no como solo-botón.
        let font_size = HudElementStyleProps {
            font_size: Some(42.0),
            ..Default::default()
        };
        assert!(!font_size.is_empty());
        assert!(!font_size.has_button_only_fields());
        assert!(font_size.has_font_metric_fields());
        let padding_y = HudElementStyleProps {
            padding_y: Some(8.0),
            ..Default::default()
        };
        assert!(!padding_y.is_empty());
        assert!(!padding_y.has_button_only_fields());
        assert!(padding_y.has_font_metric_fields());
        let padding_x = HudElementStyleProps {
            padding_x: Some(8.0),
            ..Default::default()
        };
        assert!(padding_x.has_font_metric_fields());

        let common = HudElementStyleProps {
            placeholder: Some("Nombre".into()),
            max_length: Some(20),
            read_only: Some(true),
            options: Some(vec!["A".into()]),
            selected_index: Some(0),
            ..Default::default()
        };
        assert!(!common.is_empty());
        assert!(!common.has_button_only_fields());
        assert!(!common.has_font_metric_fields());
    }

    #[test]
    fn text_color_and_text_font_size_are_not_button_only() {
        // `text_color` lo comparten botón y caja de texto: no cuenta como
        // exclusivo de botón (el macro lo valida aparte para ambos tipos).
        let text_color = HudElementStyleProps {
            text_color: Some([0.25, 0.5, 0.75, 1.0]),
            ..Default::default()
        };
        assert!(!text_color.is_empty());
        assert!(!text_color.has_button_only_fields());
        assert!(!text_color.has_font_metric_fields());
        assert!(!text_color.has_padding_fields());

        // El padding sigue siendo ajeno a la caja de texto (el macro lo
        // rechaza para `text` aunque viaje con `font_size` válido).
        let padding = HudElementStyleProps {
            padding_x: Some(4.0),
            ..Default::default()
        };
        assert!(padding.has_padding_fields());
        assert!(padding.has_font_metric_fields());
    }

    #[test]
    fn supported_button_shapes_match_render_branches() {
        for shape in ["rect", "circle", "diamond", "triangle"] {
            assert!(is_supported_button_shape_type(shape), "{shape}");
        }
        // "square" no tiene rama de render propia (caería al rect redondeado): fuera del catálogo.
        assert!(!is_supported_button_shape_type("square"));
        assert!(!is_supported_button_shape_type("hexagon"));
        assert!(!is_supported_button_shape_type(""));
    }

    #[test]
    fn animation_fields_are_changes_without_being_button_only() {
        let props = HudElementStyleProps {
            animation: Some(HudElementAnimation::FadeIn),
            animation_duration: Some(0.6),
            animation_delay: Some(0.1),
            animation_loop: Some(true),
            ..Default::default()
        };
        assert!(!props.is_empty());
        assert!(props.has_animation_fields());
        assert!(!props.has_button_only_fields());
        assert!(!HudElementStyleProps::default().has_animation_fields());
    }

    #[test]
    fn exit_animation_fields_are_changes_and_clamp_on_apply() {
        let props = HudElementStyleProps {
            exit_animation: Some(HudElementAnimation::FadeOut),
            exit_animation_duration: Some(100.0),
            exit_animation_delay: Some(-3.0),
            exit_animation_loop: Some(true),
            ..Default::default()
        };
        assert!(!props.is_empty());
        assert!(props.has_animation_fields());
        assert!(!props.has_button_only_fields());

        let mut animation = HudElementAnimation::None;
        let mut duration = crate::player_ui::DEFAULT_ANIMATION_DURATION;
        let mut delay = 0.0;
        let mut looping = false;
        let mut exit_animation = HudElementAnimation::None;
        let mut exit_duration = crate::player_ui::DEFAULT_ANIMATION_DURATION;
        let mut exit_delay = 0.0;
        let mut exit_looping = false;
        props.apply_animations_to(
            &mut animation,
            &mut duration,
            &mut delay,
            &mut looping,
            &mut exit_animation,
            &mut exit_duration,
            &mut exit_delay,
            &mut exit_looping,
        );
        assert_eq!(animation, HudElementAnimation::None);
        assert_eq!(exit_animation, HudElementAnimation::FadeOut);
        assert_eq!(exit_duration, crate::player_ui::ANIMATION_DURATION_RANGE.1);
        assert_eq!(exit_delay, crate::player_ui::ANIMATION_DELAY_RANGE.0);
        assert!(exit_looping);
    }
}
