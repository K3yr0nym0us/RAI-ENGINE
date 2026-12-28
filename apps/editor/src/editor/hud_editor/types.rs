use rai_engine_core::i18n::TextValue;
use rai_engine_core::player_ui::HudElementAnimation;

use crate::editor::ui::components::NumberDraft;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HudElementKind {
    Text,
    Button,
    Image,
    Object,
    TextInput,
    Range,
    Select,
    Radio,
    LifeBar,
}

impl HudElementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Button => "button",
            Self::Image => "image",
            Self::Object => "object",
            Self::TextInput => "text_input",
            Self::Range => "range",
            Self::Select => "select",
            Self::Radio => "radio",
            Self::LifeBar => "life_bar",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HudElement {
    pub kind: HudElementKind,
    pub id: u32,
    /// Clave estable para scripts de men� (botones).
    pub role: String,
    /// Etiqueta opcional del usuario (solo interfaz).
    pub user_label: String,
    /// Script Rhai opcional del bot�n (`on_click`).
    pub script_rhai: String,
    pub label: String,
    pub text_value: Option<TextValue>,
    pub z_index: i32,
    pub locked: bool,
    pub fill_color: Option<[f32; 4]>,
    /// Solo botones: forma (`rect`/`circle`/`diamond`/`triangle`).
    pub shape_type: String,
    /// Solo botones: radio de esquina en p�xeles (`0..=64`).
    pub round: f32,
    /// Solo botones: color de fondo RGBA tal como lo persiste el motor.
    pub background_color: Option<[f32; 4]>,
    /// Solo botones: opacidad del fondo (`0..=1`), multiplicada en render.
    pub transparency_background: f32,
    /// Botones y cajas de texto: color del texto RGBA persistido.
    pub text_color: Option<[f32; 4]>,
    /// Solo botones: opacidad del texto (`0..=1`); la caja de texto no tiene
    /// transparencia (manda el alfa de `text_color`).
    pub transparency_text: f32,
    /// Solo botones: fondo en hover (`None` = sin estado, hereda la base).
    /// RGBA tal cual, sin multiplicar por `transparency_background`.
    pub hover_background_color: Option<[f32; 4]>,
    /// Solo botones: fondo al activar.
    pub pressed_background_color: Option<[f32; 4]>,
    /// Solo botones: texto en hover.
    pub hover_text_color: Option<[f32; 4]>,
    /// Solo botones: texto al activar.
    pub pressed_text_color: Option<[f32; 4]>,
    pub hover_sound: String,
    pub select_sound: String,
    /// Solo botones: color del borde RGBA.
    pub border_color: Option<[f32; 4]>,
    /// Solo botones: grosor del borde en p�xeles (`0..=8` en la UI; 0 = sin borde).
    pub border_weight: f32,
    /// Textos y botones: ruta y nombre de la fuente registrada.
    pub font_path: String,
    pub font_name: String,
    /// Botones, elementos comunes con texto y cajas de texto: tama�o (px a
    /// 1080p) persistido. Los paddings (horizontal/vertical, px a 1080p) son
    /// solo de botones y comunes; la caja de texto no tiene padding.
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    /// Solo text input: placeholder, m�ximo (`0` = sin l�mite) y solo lectura.
    pub placeholder: String,
    pub max_length: u32,
    pub read_only: bool,
    /// Solo range: valor/min/max/paso persistidos.
    pub range_value: f32,
    pub range_min: f32,
    pub range_max: f32,
    pub range_step: f32,
    /// Solo select/radio: opciones de texto e �ndice seleccionado.
    pub options: Vec<String>,
    pub selected_index: usize,
    pub texture_path: Option<String>,
    /// Animación de entrada (todos los tipos de elemento la soportan).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    /// Animaci�n de salida (al ocultarse/desaparecer).
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
    pub life_show_text: bool,
    pub transparency_fill: f32,
}

/// Submodal abierto sobre el editor de HUD.
#[derive(Debug, Clone)]
pub enum HudNested {
    SelectFont,
    /// Cambiar la fuente de un elemento con texto existente (kind, id).
    SelectFontFor(HudElementKind, u32),
    AddImage,
    AssignTexture(u32),
    ConfirmDelete(HudElementKind, u32, String),
}

/// Estado de la ventana nativa del editor de HUD.
#[derive(Debug, Clone, Default)]
pub struct HudEditorState {
    pub open: bool,
    /// `player` (HUD) o `menu` (UI Menu).
    pub scope: String,
    pub screen_id: String,
    pub name_draft: String,
    pub editing_name: bool,
    pub nested: Option<HudNested>,
    pub font_draft: String,
    pub image_draft: String,
    /// Tarjetas de elemento abiertas por el flujo de la mini-modal
    /// (`(kind, id)`, al llegar por clic derecho o por alta); la modal
    /// grande no lista elementos ni lee este conjunto.
    pub open_cards: std::collections::HashSet<(HudElementKind, u32)>,
    /// Texto en edici�n dentro de la modal (`(kind, id, campo)`): el borrador
    /// vive aqu�, no en el valor del motor, para no perder el cursor.
    pub text_drafts: HashMap<(HudElementKind, u32, &'static str), String>,
    /// Campos de texto enfocados en el frame anterior (para no pisar el
    /// borrador mientras se teclea; el id compuesto de egui no se compara
    /// por string de forma fiable).
    pub text_focused: std::collections::HashSet<(HudElementKind, u32, &'static str)>,
    /// Borrador de opciones en edici�n (`(kind, id)`) y paso de edici�n.
    pub options_drafts: HashMap<(HudElementKind, u32), Vec<String>>,
    pub option_edit_index: Option<((HudElementKind, u32), usize)>,
    /// Borradores num�ricos de range (min/max/paso, por campo).
    pub range_drafts: HashMap<(u32, &'static str), NumberDraft>,
    /// Borradores num�ricos persistidos de m�tricas HUD (padding_x,
    /// padding_y, border_weight) por `(id, campo)`.
    pub metric_drafts: HashMap<(u32, &'static str), NumberDraft>,
    /// Elemento reci�n creado cuya mini-modal de configuraci�n se pide al
    /// llegar en la lista del motor (`(kind, techo de id al crear)`).
    pub pending_creation: Option<(HudElementKind, Option<u32>)>,
    /// Elemento reci�n creado cuya mini-modal flotante muestra su tarjeta
    /// de configuraci�n en la ventana principal (`(kind, id)`).
    pub mini_element: Option<(HudElementKind, u32)>,
    /// Alto medido del cuerpo de la mini-modal nativa (ajuste din�mico).
    pub mini_content_height: f32,
    /// Espejo del modo edici�n del motor (`player_ui_edit_active`, la se�al
    /// que gobierna la grilla): `true` desde `begin_edit` hasta `end_edit`
    /// o un reset global (parada/cambio de escena/carga). NO sigue a la
    /// apertura de ventanas: cerrar la grande o la mini no lo toca.
    pub engine_edit_active: bool,
    pub object_draw_active: bool,
    /// Alto medido del cuerpo; la ventana nativa lo usa para ajustarse al contenido.
    pub content_height: f32,
    /// Borradores de z-index para no perder ediciones mientras llega el motor.
    pub z_drafts: HashMap<u32, NumberDraft>,
}

/// Lista de elementos del motor para la pantalla que se est� editando
/// (�ltima emisi�n recibida; los consumidores de la pantalla en edici�n
/// la leen directamente).
#[derive(Debug, Clone, Default)]
pub struct HudElements {
    pub scope: String,
    pub screen_id: String,
    pub items: Vec<HudElement>,
}
