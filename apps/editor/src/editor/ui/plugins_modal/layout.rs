use crate::editor::app::EditorApp;
use crate::editor::plugins::CATALOG;

pub(super) const CARD_WIDTH: f32 = 200.0;
pub(super) const CARD_INSTALL_WIDTH: f32 = 220.0;
pub(super) const MIN_CARD_HEIGHT: f32 = 200.0;
pub(super) const ICON_SIZE: f32 = 88.0;
/// Gap entre tarjetas y entre filas de la rejilla.
pub(super) const CARD_GAP: f32 = 8.0;
/// Margen del marco exterior de la ventana (`Margin::same(OUTER_MARGIN)`).
pub(super) const OUTER_MARGIN: i8 = 12;
pub(super) const OUTER_MARGIN_PX: f32 = 12.0;
/// Tarjetas «Coming soon» que siempre se pintan tras el catálogo real.
pub(crate) const PLACEHOLDER_CARD_COUNT: usize = 2;
/// Máximo de columnas en pantalla ancha: el diseño `lg` original era de
/// 4 tarjetas (848 px con el marco). Con más tarjetas se envuelve a 2+ filas.
const MAX_COLUMNS: usize = 4;
/// Alto estimado de la tarjeta más alta (icono + título + badge + acciones +
/// marco), por encima del mínimo de 200 px. Solo fija el tamaño inicial de la
/// ventana; el alto en caliente se mide del contenido real en cada frame.
const ESTIMATED_CARD_HEIGHT: f32 = 264.0;
/// Espacio entre las tarjetas y el banner inferior de aviso/error.
pub(super) const BANNER_GAP: f32 = 8.0;
/// Alto estimado de un banner: márgenes 6 + 6 + dos líneas de texto.
pub(super) const BANNER_ESTIMATED_HEIGHT: f32 = 44.0;

pub(super) fn is_installing(app: &EditorApp, id: &str) -> bool {
    app.plugins_modal.busy_id.as_deref() == Some(id)
}

/// Una tarjeta que la modal realmente pinta, en orden de rejilla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PluginsCard {
    /// Entrada del catálogo (índice en [`CATALOG`]).
    Catalog(usize),
    /// Placeholder «Coming soon» con título (2D frame generation AI).
    ComingSoonTitled,
    /// Placeholder «Coming soon» sin título (solo icono + badge).
    ComingSoonUntitled,
}

/// Única verdad de lo que se pinta: la consumen el bucle de pintado de
/// [`show_in_window`] y el cálculo de tamaño ([`layout_for_app`]). Hoy no hay
/// filtrado (todas las entradas del catálogo se pintan siempre; la plataforma
/// o la publicación solo afectan al botón dentro de `plugin_card`): si algún
/// día una card se oculta según estado/plataforma, ese filtro va aquí y el
/// ancho de la ventana lo seguirá sin tocar nada más.
pub(crate) fn visible_cards() -> Vec<PluginsCard> {
    let mut cards: Vec<PluginsCard> = CATALOG
        .iter()
        .enumerate()
        .map(|(index, _)| PluginsCard::Catalog(index))
        .collect();
    for placeholder in 0..PLACEHOLDER_CARD_COUNT {
        cards.push(if placeholder == 0 {
            PluginsCard::ComingSoonTitled
        } else {
            PluginsCard::ComingSoonUntitled
        });
    }
    cards
}

/// Nº de tarjetas realmente pintadas (para el tamaño inicial sin `app`).
pub(crate) fn card_count() -> usize {
    visible_cards().len()
}

/// Tamaño derivado del contenido de la ventana nativa de Plugins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PluginsWindowLayout {
    /// Ancho interior: columnas × ancho de tarjeta + gaps + marco exterior.
    pub width: f32,
    /// Alto estimado (tarjetas + banner si hay mensaje + marco). Es el tamaño
    /// inicial al crear la ventana; en caliente manda el alto medido.
    pub estimated_height: f32,
    pub columns: usize,
    pub rows: usize,
}

/// Ancho interior mínimo de la ventana: una tarjeta + marco exterior. Es el
/// `min_inner_size` de Plugins al crearla (no el genérico de 320 px).
pub(crate) const MIN_WINDOW_WIDTH_PX: f32 = 2.0 * OUTER_MARGIN_PX + CARD_WIDTH;

/// Columnas que caben en un ancho interior dado, mínimo 1:
/// `floor((inner − márgenes + gap) / (ancho_card + gap))`.
fn columns_fit_in(inner_width: f32) -> usize {
    let budget = inner_width - 2.0 * OUTER_MARGIN_PX;
    if budget < CARD_WIDTH {
        return 1;
    }
    (((budget + CARD_GAP) / (CARD_WIDTH + CARD_GAP)).floor() as usize).max(1)
}

/// Ancho de la fila pintada más ancha al cortar `card_widths` en `columns`.
fn widest_row_width(card_widths: &[f32], columns: usize) -> f32 {
    if columns == 0 || card_widths.is_empty() {
        return CARD_WIDTH;
    }
    card_widths
        .chunks(columns)
        .map(|row| row.iter().sum::<f32>() + CARD_GAP * (row.len() - 1) as f32)
        .fold(0.0_f32, f32::max)
}

/// Baja columnas hasta que la fila más ancha quepa en `available` (sin
/// recorte): una card instalando (220) en una fila pensada para 200×n.
fn shrink_columns_to_fit(card_widths: &[f32], mut columns: usize, available: f32) -> usize {
    while columns > 1 && widest_row_width(card_widths, columns) > available {
        columns -= 1;
    }
    columns
}

/// Layout con columnas ya decididas: filas, ancho de la fila más ancha
/// pintada y alto estimado (banner si hay mensaje).
fn layout_with_columns(
    card_widths: &[f32],
    message_visible: bool,
    columns: usize,
) -> PluginsWindowLayout {
    let rows = if columns == 0 {
        0
    } else {
        card_widths.len().div_ceil(columns)
    };
    let width = 2.0 * OUTER_MARGIN_PX + widest_row_width(card_widths, columns);
    let rows_height = if rows == 0 {
        ESTIMATED_CARD_HEIGHT
    } else {
        rows as f32 * ESTIMATED_CARD_HEIGHT + (rows - 1) as f32 * CARD_GAP
    };
    let banner = if message_visible {
        BANNER_GAP + BANNER_ESTIMATED_HEIGHT
    } else {
        0.0
    };
    PluginsWindowLayout {
        width,
        estimated_height: 2.0 * OUTER_MARGIN_PX + rows_height + banner,
        columns,
        rows,
    }
}

/// Única fuente del tamaño de la ventana: columnas = nº de tarjetas pintadas
/// si caben en `max_width` (con el máximo razonable de [`MAX_COLUMNS`]); si
/// no, se envuelve a filas. El ancho es el de la fila realmente pintada más
/// ancha (suma de `card_widths` por fila + gaps + marco), así que una tarjeta
/// en instalación ([`CARD_INSTALL_WIDTH`]) solo ensancha si su fila manda.
pub(crate) fn window_layout_for_content(
    card_widths: &[f32],
    message_visible: bool,
    max_width: f32,
) -> PluginsWindowLayout {
    let columns = if card_widths.is_empty() {
        0
    } else {
        card_widths
            .len()
            .min(MAX_COLUMNS)
            .min(columns_fit_in(max_width))
    };
    let columns = shrink_columns_to_fit(
        card_widths,
        columns,
        (max_width - 2.0 * OUTER_MARGIN_PX).max(0.0),
    );
    layout_with_columns(card_widths, message_visible, columns)
}

/// Layout flex: columnas derivadas del ancho interior **vigente** de la
/// ventana (`window_layout_for_content` manda solo en modo auto y al crear).
/// `clamp(floor((inner − márgenes + gap) / (ancho_card + gap)), 1, 4)` y
/// `≤ nº de cards`, sin recorte: si la fila más ancha no cabe (instalando),
/// se baja una columna. El `width` devuelto es el de la fila pintada más
/// ancha (≤ `inner_width` salvo con una sola card más ancha que el hueco);
/// en modo manual `fit_to_content` no lo impone, manda el ancho del usuario.
pub(crate) fn window_layout_for_inner_width(
    card_widths: &[f32],
    message_visible: bool,
    inner_width: f32,
) -> PluginsWindowLayout {
    let columns = if card_widths.is_empty() {
        0
    } else {
        card_widths
            .len()
            .min(MAX_COLUMNS)
            .min(columns_fit_in(inner_width))
    };
    let columns = shrink_columns_to_fit(
        card_widths,
        columns,
        (inner_width - 2.0 * OUTER_MARGIN_PX).max(0.0),
    );
    layout_with_columns(card_widths, message_visible, columns)
}

/// Ancho que ocupa al pintarla cada tarjeta visible (instalando: 220).
pub(super) fn card_width(app: &EditorApp, card: &PluginsCard) -> f32 {
    match card {
        PluginsCard::Catalog(index) if is_installing(app, CATALOG[*index].id) => CARD_INSTALL_WIDTH,
        _ => CARD_WIDTH,
    }
}

/// Anchos pintados de las tarjetas visibles, en orden. Es la «firma de
/// contenido» para el ancho (nº de cards + card instalando) que usa
/// `ModalWindow` para decidir auto-fit vs. ancho manual.
pub(crate) fn card_widths_for_app(app: &EditorApp) -> Vec<f32> {
    visible_cards()
        .iter()
        .map(|card| card_width(app, card))
        .collect()
}

/// ¿Se pinta algún banner (error de plugin o aviso del LLM)? Solo afecta al
/// alto (medido en caliente), nunca al ancho.
pub(crate) fn message_visible(app: &EditorApp) -> bool {
    app.plugins_modal.error.is_some() || app.plugins_modal.llm.error.is_some()
}

/// Layout desde el estado actual: las tarjetas y anchos son exactamente los
/// que va a pintar [`show_in_window`] (misma lista, mismo `card_width`).
pub(crate) fn layout_for_app(app: &EditorApp, max_width: f32) -> PluginsWindowLayout {
    let card_widths = card_widths_for_app(app);
    window_layout_for_content(&card_widths, message_visible(app), max_width)
}

/// Layout para crear la ventana (sin `app` aún): anchos nominales de las
/// tarjetas visibles; el primer frame ya reajusta con [`layout_for_app`].
pub(crate) fn initial_layout(max_width: f32) -> PluginsWindowLayout {
    let card_widths = vec![CARD_WIDTH; card_count()];
    window_layout_for_content(&card_widths, false, max_width)
}
