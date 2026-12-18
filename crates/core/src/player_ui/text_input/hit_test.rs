//! Hit-test y helpers de resize/snap para edición HUD (sin dependencia de `State`).

use crate::player_ui::config::{
    self, HasUiHudRect, PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject,
    PlayerUiRadioGroup, PlayerUiRange, PlayerUiResizeHandle, PlayerUiSelect, PlayerUiTextBox,
    PlayerUiTextInput, UiHudRect, box_corners,
};
use crate::player_ui::geometry::point_in_polygon;
use crate::player_ui::grid::{
    player_ui_grid_steps, snap_ndc_point_to_grid, snap_ui_hud_rect_to_grid,
};
use crate::player_ui::hud_layers::{self, HudLayerKind};
use crate::player_ui::text_input::types::{HANDLE_RADIUS, MIN_BOX_H, MIN_BOX_W, PlayerUiHitTarget};

pub fn hit_test_box(boxes: &[PlayerUiTextBox], id: u32, ndc: [f32; 2]) -> bool {
    let Some(b) = boxes.iter().find(|b| b.id == id) else {
        return false;
    };
    let (x0, y0, x1, y1) = box_corners(b.ui_hud_rect());
    ndc_in_rect(ndc, x0, y0, x1, y1)
}

pub fn hit_test_handle_at_rect(rect: UiHudRect, ndc: [f32; 2]) -> Option<PlayerUiResizeHandle> {
    let (x0, y0, x1, y1) = config::box_corners(rect);
    let corners = [
        (PlayerUiResizeHandle::TopLeft, x0, y1),
        (PlayerUiResizeHandle::TopRight, x1, y1),
        (PlayerUiResizeHandle::BottomLeft, x0, y0),
        (PlayerUiResizeHandle::BottomRight, x1, y0),
    ];
    for (handle, cx, cy) in corners {
        let dx = ndc[0] - cx;
        let dy = ndc[1] - cy;
        if dx * dx + dy * dy <= HANDLE_RADIUS * HANDLE_RADIUS {
            return Some(handle);
        }
    }
    None
}

pub fn hit_test_text_handle(
    boxes: &[PlayerUiTextBox],
    selected_id: u32,
    ndc: [f32; 2],
) -> Option<PlayerUiResizeHandle> {
    let b = boxes.iter().find(|b| b.id == selected_id)?;
    hit_test_handle_at_rect(b.ui_hud_rect(), ndc)
}

pub fn hit_test_image_handle(
    images: &[PlayerUiImage],
    selected_id: u32,
    ndc: [f32; 2],
) -> Option<PlayerUiResizeHandle> {
    let img = images.iter().find(|i| i.id == selected_id)?;
    hit_test_handle_at_rect(img.ui_hud_rect(), ndc)
}

pub fn hit_test_button_handle(
    buttons: &[PlayerUiButton],
    selected_id: u32,
    ndc: [f32; 2],
) -> Option<PlayerUiResizeHandle> {
    let btn = buttons.iter().find(|b| b.id == selected_id)?;
    hit_test_handle_at_rect(btn.ui_hud_rect(), ndc)
}

pub fn hit_test_life_bar_handle(
    bars: &[PlayerUiLifeBar],
    selected_id: u32,
    ndc: [f32; 2],
) -> Option<PlayerUiResizeHandle> {
    let bar = bars.iter().find(|b| b.id == selected_id)?;
    hit_test_handle_at_rect(bar.ui_hud_rect(), ndc)
}

/// Barra de vida bajo un punto en edición, por `z_index` descendente (con
/// `id` como desempate, el mismo orden que `hud_hit_test_order`): la barra
/// de más arriba captura el clic. Las bloqueadas no capturan, igual que el
/// resto de capas en `hit_test_top_hud`.
pub fn hit_test_life_top(bars: &[PlayerUiLifeBar], ndc: [f32; 2]) -> Option<PlayerUiHitTarget> {
    let mut ordered: Vec<&PlayerUiLifeBar> = bars.iter().collect();
    ordered.sort_by_key(|a| std::cmp::Reverse((a.z_index, a.id)));
    ordered
        .into_iter()
        .find(|bar| !bar.locked && hit_test_hud_rect(bar.ui_hud_rect(), ndc))
        .map(|bar| PlayerUiHitTarget::LifeBar(bar.id))
}

pub fn hit_test_top_hud(
    texts: &[PlayerUiTextBox],
    buttons: &[PlayerUiButton],
    images: &[PlayerUiImage],
    objects: &[PlayerUiObject],
    ndc: [f32; 2],
) -> Option<PlayerUiHitTarget> {
    let order = hud_layers::hud_hit_test_order(texts, buttons, images, objects);
    for layer in order {
        match layer.kind {
            HudLayerKind::Object => {
                let obj = &objects[layer.index];
                if obj.locked {
                    continue;
                }
                if point_in_polygon(ndc, &obj.vertices) {
                    return Some(PlayerUiHitTarget::Object(obj.id));
                }
            }
            HudLayerKind::Image => {
                let img = &images[layer.index];
                if img.locked {
                    continue;
                }
                if hit_test_hud_rect(img.ui_hud_rect(), ndc) {
                    return Some(PlayerUiHitTarget::Image(img.id));
                }
            }
            HudLayerKind::Button => {
                let btn = &buttons[layer.index];
                if btn.locked {
                    continue;
                }
                if hit_test_hud_rect(btn.ui_hud_rect(), ndc) {
                    return Some(PlayerUiHitTarget::Button(btn.id));
                }
            }
            HudLayerKind::Text => {
                let b = &texts[layer.index];
                if b.locked {
                    continue;
                }
                if hit_test_hud_rect(b.ui_hud_rect(), ndc) {
                    return Some(PlayerUiHitTarget::Text(b.id));
                }
            }
            // `hud_hit_test_order` solo produce los cuatro tipos clásicos.
            _ => {}
        }
    }
    None
}

/// Hit-test de elementos comunes bajo un punto (solo consulta): orden
/// descendente por `(z_index, id)` entremezclando los cuatro tipos, el
/// reverso exacto del orden de dibujo (`hud_draw_order_all`), así lo
/// pintado encima captura el clic también entre tipos distintos. Los
/// bloqueados no capturan, igual que en `hit_test_top_hud`.
pub fn hit_test_common_top(
    text_inputs: &[PlayerUiTextInput],
    ranges: &[PlayerUiRange],
    selects: &[PlayerUiSelect],
    radios: &[PlayerUiRadioGroup],
    ndc: [f32; 2],
) -> Option<PlayerUiHitTarget> {
    // El mismo orden que `hud_hit_test_order` vía `hud_layers`: se materializa
    // con índices de las cuatro listas y se recorre de arriba abajo.
    let empties: &[PlayerUiTextBox] = &[];
    let order = hud_layers::hud_hit_test_order_all(
        empties,
        &[],
        &[],
        &[],
        text_inputs,
        ranges,
        selects,
        radios,
        &[],
    );
    for layer in order {
        match layer.kind {
            HudLayerKind::Radio => {
                let radio = &radios[layer.index];
                if !radio.locked && hit_test_hud_rect(radio.ui_hud_rect(), ndc) {
                    return Some(PlayerUiHitTarget::Radio(radio.id));
                }
            }
            HudLayerKind::Select => {
                let select = &selects[layer.index];
                if !select.locked && hit_test_hud_rect(select.ui_hud_rect(), ndc) {
                    return Some(PlayerUiHitTarget::Select(select.id));
                }
            }
            HudLayerKind::Range => {
                let range = &ranges[layer.index];
                if !range.locked && hit_test_hud_rect(range.ui_hud_rect(), ndc) {
                    return Some(PlayerUiHitTarget::Range(range.id));
                }
            }
            HudLayerKind::TextInput => {
                let input = &text_inputs[layer.index];
                if !input.locked && hit_test_hud_rect(input.ui_hud_rect(), ndc) {
                    return Some(PlayerUiHitTarget::TextInput(input.id));
                }
            }
            _ => {}
        }
    }
    None
}

/// Alterna la marca de un elemento en la multiselección de edición HUD
/// (Ctrl+click): si ya está marcado se quita; si no, se añade al final.
/// El resto de marcas no se toca.
pub fn toggle_player_ui_mark(marked: &mut Vec<PlayerUiHitTarget>, target: PlayerUiHitTarget) {
    if let Some(pos) = marked.iter().position(|t| *t == target) {
        marked.remove(pos);
    } else {
        marked.push(target);
    }
}

/// Delta efectivo de un drag de grupo a partir del puntero: sin snap es el
/// delta crudo; con snap (Shift) se ajusta la posición del líder (su rect a
/// la grilla, o su centroide si es un objeto) y el delta resultante es el
/// que se aplica a todos los miembros, conservando los offsets relativos.
pub fn group_drag_delta(
    leader_start_center: [f32; 2],
    leader_width: f32,
    leader_height: f32,
    leader_is_object: bool,
    start_mouse: [f32; 2],
    cur_mouse: [f32; 2],
    vw: f32,
    vh: f32,
    snap: bool,
) -> [f32; 2] {
    let dx = cur_mouse[0] - start_mouse[0];
    let dy = cur_mouse[1] - start_mouse[1];
    if !snap {
        return [dx, dy];
    }
    if leader_is_object {
        let (step_x, step_y) = player_ui_grid_steps(vw, vh);
        let snapped = snap_ndc_point_to_grid(
            leader_start_center[0] + dx,
            leader_start_center[1] + dy,
            step_x,
            step_y,
        );
        [
            snapped[0] - leader_start_center[0],
            snapped[1] - leader_start_center[1],
        ]
    } else {
        let (cx, cy) = snap_player_ui_element_move(
            leader_start_center[0] + dx,
            leader_start_center[1] + dy,
            leader_width,
            leader_height,
            vw,
            vh,
        );
        [cx - leader_start_center[0], cy - leader_start_center[1]]
    }
}

/// Caja envolvente (unión) de un conjunto de rects HUD, en el espacio
/// autorado de cada elemento. `None` si la lista está vacía.
pub fn union_bbox(rects: &[UiHudRect]) -> Option<UiHudRect> {
    let mut iter = rects.iter();
    let first = iter.next()?;
    let (mut x0, mut y0, mut x1, mut y1) = box_corners(*first);
    for rect in iter {
        let (rx0, ry0, rx1, ry1) = box_corners(*rect);
        x0 = x0.min(rx0);
        y0 = y0.min(ry0);
        x1 = x1.max(rx1);
        y1 = y1.max(ry1);
    }
    Some(UiHudRect {
        center_x: (x0 + x1) * 0.5,
        center_y: (y0 + y1) * 0.5,
        width: (x1 - x0).max(0.0),
        height: (y1 - y0).max(0.0),
    })
}

/// ¿Está el punto dentro del bbox de grupo (bordes incluidos)? Es la zona
/// de «interior/marco vacío» que arrastra al grupo sin capturar elemento.
pub fn point_in_bbox(ndc: [f32; 2], bbox: UiHudRect) -> bool {
    let (x0, y0, x1, y1) = box_corners(bbox);
    ndc_in_rect(ndc, x0, y0, x1, y1)
}

/// Transformación de un resize de grupo desde una esquina del bbox:
/// devuelve `(ancla, escala)` donde el ancla es la esquina opuesta a la
/// arrastrada (fija) y la escala es el cociente entre el tamaño nuevo y
/// el inicial del bbox por eje. El tamaño del bbox se clampa a
/// `MIN_BOX_W`/`MIN_BOX_H` para que la escala nunca sea negativa ni cero.
pub fn group_resize_transform(
    start_bbox: UiHudRect,
    handle: PlayerUiResizeHandle,
    start_mouse: [f32; 2],
    cur_mouse: [f32; 2],
) -> ([f32; 2], [f32; 2]) {
    let (sx0, sy0, sx1, sy1) = box_corners(start_bbox);
    let dx = cur_mouse[0] - start_mouse[0];
    let dy = cur_mouse[1] - start_mouse[1];
    let (anchor, new_w, new_h) = match handle {
        PlayerUiResizeHandle::TopLeft => {
            let nx0 = (sx0 + dx).min(sx1 - MIN_BOX_W);
            let ny1 = (sy1 + dy).max(sy0 + MIN_BOX_H);
            ([sx1, sy0], sx1 - nx0, ny1 - sy0)
        }
        PlayerUiResizeHandle::TopRight => {
            let nx1 = (sx1 + dx).max(sx0 + MIN_BOX_W);
            let ny1 = (sy1 + dy).max(sy0 + MIN_BOX_H);
            ([sx0, sy0], nx1 - sx0, ny1 - sy0)
        }
        PlayerUiResizeHandle::BottomLeft => {
            let nx0 = (sx0 + dx).min(sx1 - MIN_BOX_W);
            let ny0 = (sy0 + dy).min(sy1 - MIN_BOX_H);
            ([sx1, sy1], sx1 - nx0, sy1 - ny0)
        }
        PlayerUiResizeHandle::BottomRight => {
            let nx1 = (sx1 + dx).max(sx0 + MIN_BOX_W);
            let ny0 = (sy0 + dy).min(sy1 - MIN_BOX_H);
            ([sx0, sy1], nx1 - sx0, sy1 - ny0)
        }
    };
    let start_w = (sx1 - sx0).max(f32::MIN_POSITIVE);
    let start_h = (sy1 - sy0).max(f32::MIN_POSITIVE);
    (anchor, [new_w / start_w, new_h / start_h])
}

/// Centro y tamaño de un miembro tras escalar el grupo desde `anchor` con
/// la escala dada: la posición se escala siempre desde el ancla; el
/// tamaño se clampa a los mínimos por elemento (`MIN_BOX_W`/`MIN_BOX_H`)
/// sin afectar al resto de miembros.
pub fn scaled_group_member(
    start_center: [f32; 2],
    start_size: [f32; 2],
    anchor: [f32; 2],
    scale: [f32; 2],
) -> ([f32; 2], [f32; 2]) {
    let center = [
        anchor[0] + (start_center[0] - anchor[0]) * scale[0],
        anchor[1] + (start_center[1] - anchor[1]) * scale[1],
    ];
    let size = [
        (start_size[0] * scale[0]).max(MIN_BOX_W),
        (start_size[1] * scale[1]).max(MIN_BOX_H),
    ];
    (center, size)
}

pub fn snap_player_ui_element_move(
    center_x: f32,
    center_y: f32,
    width: f32,
    height: f32,
    vw: f32,
    vh: f32,
) -> (f32, f32) {
    let (step_x, step_y) = player_ui_grid_steps(vw, vh);
    let mut rect = UiHudRect {
        center_x,
        center_y,
        width,
        height,
    };
    snap_ui_hud_rect_to_grid(&mut rect, step_x, step_y);
    (rect.center_x, rect.center_y)
}

pub fn apply_resize(
    b: &mut PlayerUiTextBox,
    start: &PlayerUiTextBox,
    handle: PlayerUiResizeHandle,
    start_mouse: [f32; 2],
    cur_mouse: [f32; 2],
) {
    let (sx0, sy0, sx1, sy1) = box_corners(start.ui_hud_rect());
    let dx = cur_mouse[0] - start_mouse[0];
    let dy = cur_mouse[1] - start_mouse[1];
    let (mut x0, mut y0, mut x1, mut y1) = (sx0, sy0, sx1, sy1);
    match handle {
        PlayerUiResizeHandle::TopLeft => {
            x0 = (sx0 + dx).min(sx1 - MIN_BOX_W);
            y1 = (sy1 + dy).max(sy0 + MIN_BOX_H);
        }
        PlayerUiResizeHandle::TopRight => {
            x1 = (sx1 + dx).max(sx0 + MIN_BOX_W);
            y1 = (sy1 + dy).max(sy0 + MIN_BOX_H);
        }
        PlayerUiResizeHandle::BottomLeft => {
            x0 = (sx0 + dx).min(sx1 - MIN_BOX_W);
            y0 = (sy0 + dy).min(sy1 - MIN_BOX_H);
        }
        PlayerUiResizeHandle::BottomRight => {
            x1 = (sx1 + dx).max(sx0 + MIN_BOX_W);
            y0 = (sy0 + dy).min(sy1 - MIN_BOX_H);
        }
    }
    b.center_x = (x0 + x1) * 0.5;
    b.center_y = (y0 + y1) * 0.5;
    b.width = (x1 - x0).max(MIN_BOX_W);
    b.height = (y1 - y0).max(MIN_BOX_H);
}

pub fn char_index_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(i, _)| i)
        .unwrap_or(text.len())
}

fn ndc_in_rect(ndc: [f32; 2], x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
    ndc[0] >= x0 && ndc[0] <= x1 && ndc[1] >= y0 && ndc[1] <= y1
}

fn hit_test_hud_rect(rect: UiHudRect, ndc: [f32; 2]) -> bool {
    let (x0, y0, x1, y1) = config::box_corners(rect);
    ndc_in_rect(ndc, x0, y0, x1, y1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(id: u32, center_x: f32, center_y: f32, locked: bool) -> PlayerUiRange {
        PlayerUiRange {
            id,
            key: format!("range_{id}"),
            visible: true,
            value: 25.0,
            min: 0.0,
            max: 100.0,
            step: 1.0,
            center_x,
            center_y,
            width: 0.36,
            height: 0.09,
            source_aspect: 4.0,
            z_index: 0,
            locked,
            animation: crate::player_ui::HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: crate::player_ui::HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        }
    }

    #[test]
    fn common_top_resolves_range_under_point_for_edit_drag() {
        // El fallback de comunes de player_ui_mouse_down: un punto dentro
        // del rect del range resuelve a Range(id) para poder seleccionarlo
        // y armar el arrastre de posición en edición.
        let ranges = [range(7, 0.0, 0.12, false)];
        assert_eq!(
            hit_test_common_top(&[], &ranges, &[], &[], [0.05, 0.12]),
            Some(PlayerUiHitTarget::Range(7))
        );
        // Fuera del rect: sin objetivo (el down cae a deseleccionar).
        assert_eq!(
            hit_test_common_top(&[], &ranges, &[], &[], [0.05, 0.4]),
            None
        );
    }

    fn life_bar(id: u32, z_index: i32, locked: bool) -> PlayerUiLifeBar {
        PlayerUiLifeBar {
            id,
            key: format!("life_{id}"),
            visible: true,
            script_rhai: String::new(),
            active: false,
            max_health: 100.0,
            current_health: 100.0,
            show_text: true,
            background_color: [0.0; 4],
            transparency_background: 1.0,
            fill_color: [0.0; 4],
            transparency_fill: 1.0,
            text_color: [0.0; 4],
            transparency_text: 1.0,
            border_color: [0.0; 4],
            border_weight: 1.4,
            round: 4.0,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 30.0,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
            source_aspect: 4.0,
            z_index,
            locked,
            animation: crate::player_ui::HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: crate::player_ui::HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        }
    }

    #[test]
    fn life_top_prefers_higher_z_and_skips_locked() {
        // Gana la barra de mayor z (no la última creada).
        let bars = [life_bar(1, 5, false), life_bar(2, 9, false)];
        assert_eq!(
            hit_test_life_top(&bars, [0.0, 0.0]),
            Some(PlayerUiHitTarget::LifeBar(2))
        );
        // Bloqueada no captura: cae a la siguiente por z.
        let bars = [life_bar(1, 5, false), life_bar(2, 9, true)];
        assert_eq!(
            hit_test_life_top(&bars, [0.0, 0.0]),
            Some(PlayerUiHitTarget::LifeBar(1))
        );
        assert_eq!(hit_test_life_top(&bars, [0.9, 0.9]), None);
    }

    #[test]
    fn life_bar_handle_hit_test_uses_selected_bar_corners() {
        let bars = [life_bar(3, 0, false)];
        // Esquina superior derecha del rect (0.18, 0.045).
        assert_eq!(
            hit_test_life_bar_handle(&bars, 3, [0.18, 0.045]),
            Some(PlayerUiResizeHandle::TopRight)
        );
        assert_eq!(hit_test_life_bar_handle(&bars, 3, [0.0, 0.0]), None);
        assert_eq!(hit_test_life_bar_handle(&bars, 99, [0.18, 0.045]), None);
    }

    fn text_input(id: u32, z_index: i32) -> PlayerUiTextInput {
        PlayerUiTextInput {
            id,
            key: format!("input_{id}"),
            visible: true,
            text: crate::i18n::TextValue::literal(""),
            placeholder: String::new(),
            max_length: 0,
            read_only: false,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 30.0,
            padding_x: 8.0,
            padding_y: 4.0,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
            source_aspect: 4.0,
            z_index,
            locked: false,
            animation: crate::player_ui::HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: crate::player_ui::HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        }
    }

    #[test]
    fn common_top_prefers_higher_z_across_kinds() {
        // Repro del editor: el elemento con z mayor captura aunque sea de
        // otro tipo y aunque aparezca antes en su lista.
        let mut low = range(1, 0.0, 0.0, false);
        low.z_index = 0;
        let mut high = range(2, 0.0, 0.0, false);
        high.z_index = 7;
        let inputs = [text_input(3, 5)];
        assert_eq!(
            hit_test_common_top(&inputs, &[low, high], &[], &[], [0.0, 0.0]),
            Some(PlayerUiHitTarget::Range(2))
        );
        // Con z empatado manda el id mayor (el creado después, pintado encima).
        let inputs = [text_input(8, 7)];
        let mut tied = range(2, 0.0, 0.0, false);
        tied.z_index = 7;
        assert_eq!(
            hit_test_common_top(&inputs, &[tied], &[], &[], [0.0, 0.0]),
            Some(PlayerUiHitTarget::TextInput(8))
        );
    }

    #[test]
    fn common_top_skips_locked_and_prefers_last_range() {
        let ranges = [range(1, 0.0, 0.0, false), range(2, 0.0, 0.0, false)];
        // Mismo z: el id mayor (el último creado) gana en el mismo punto.
        assert_eq!(
            hit_test_common_top(&[], &ranges, &[], &[], [0.0, 0.0]),
            Some(PlayerUiHitTarget::Range(2))
        );
        // Bloqueado no captura: sin objetivo en ese punto.
        let locked = [range(3, 0.0, 0.0, true)];
        assert_eq!(
            hit_test_common_top(&[], &locked, &[], &[], [0.0, 0.0]),
            None
        );
    }

    #[test]
    fn toggle_mark_adds_removes_and_keeps_the_rest() {
        let mut marked = vec![PlayerUiHitTarget::Text(1), PlayerUiHitTarget::Button(2)];
        // Desmarcar uno conserva el resto.
        toggle_player_ui_mark(&mut marked, PlayerUiHitTarget::Text(1));
        assert_eq!(marked, vec![PlayerUiHitTarget::Button(2)]);
        // Marcar otro tipo distinto lo añade sin borrar los demás.
        toggle_player_ui_mark(&mut marked, PlayerUiHitTarget::Image(3));
        assert_eq!(
            marked,
            vec![PlayerUiHitTarget::Button(2), PlayerUiHitTarget::Image(3)]
        );
        // Alternar de nuevo lo quita.
        toggle_player_ui_mark(&mut marked, PlayerUiHitTarget::Image(3));
        assert_eq!(marked, vec![PlayerUiHitTarget::Button(2)]);
    }

    #[test]
    fn group_delta_without_snap_is_the_raw_pointer_delta() {
        let delta = group_drag_delta(
            [0.1, 0.1],
            0.36,
            0.09,
            false,
            [0.0, 0.0],
            [0.3, -0.2],
            1920.0,
            1080.0,
            false,
        );
        assert!((delta[0] - 0.3).abs() < 1e-6 && (delta[1] + 0.2).abs() < 1e-6);
    }

    #[test]
    fn group_delta_with_snap_moves_the_leader_and_keeps_offsets() {
        // Líder con rect: con snap (Shift) su nueva posición es la ajustada
        // a la grilla y el mismo delta aplicado al resto conserva offsets.
        let leader_start = [0.13, 0.07];
        let member_start = [0.53, -0.4];
        let raw = [0.111, 0.083];
        let delta = group_drag_delta(
            leader_start,
            0.36,
            0.09,
            false,
            [0.0, 0.0],
            raw,
            1920.0,
            1080.0,
            true,
        );
        let (expect_x, expect_y) = snap_player_ui_element_move(
            leader_start[0] + raw[0],
            leader_start[1] + raw[1],
            0.36,
            0.09,
            1920.0,
            1080.0,
        );
        assert!((leader_start[0] + delta[0] - expect_x).abs() < 1e-6);
        assert!((leader_start[1] + delta[1] - expect_y).abs() < 1e-6);
        let member_new = [member_start[0] + delta[0], member_start[1] + delta[1]];
        assert!((member_new[0] - (leader_start[0] + delta[0]) - 0.4).abs() < 1e-6);
        assert!((member_new[1] - (leader_start[1] + delta[1]) + 0.47).abs() < 1e-6);
    }

    #[test]
    fn group_delta_with_snap_object_leader_lands_on_grid() {
        // Líder objeto: se ajusta su centroide (punto) a la grilla.
        let leader_start = [0.1, 0.1];
        let delta = group_drag_delta(
            leader_start,
            0.4,
            0.3,
            true,
            [0.0, 0.0],
            [0.123, 0.087],
            1920.0,
            1080.0,
            true,
        );
        let landed = [leader_start[0] + delta[0], leader_start[1] + delta[1]];
        let (step_x, step_y) = player_ui_grid_steps(1920.0, 1080.0);
        let resnapped = snap_ndc_point_to_grid(landed[0], landed[1], step_x, step_y);
        assert!((resnapped[0] - landed[0]).abs() < 1e-5);
        assert!((resnapped[1] - landed[1]).abs() < 1e-5);
    }

    fn rect(center_x: f32, center_y: f32, width: f32, height: f32) -> UiHudRect {
        UiHudRect {
            center_x,
            center_y,
            width,
            height,
        }
    }

    #[test]
    fn union_bbox_covers_every_rect() {
        assert!(union_bbox(&[]).is_none());
        let bbox = union_bbox(&[
            rect(-0.5, 0.0, 0.4, 0.2),
            rect(0.5, 0.3, 0.2, 0.4),
            rect(0.0, -0.4, 0.6, 0.2),
        ])
        .expect("bbox");
        // x: -0.7..0.6, y: -0.5..0.5.
        assert!((bbox.center_x - (-0.05)).abs() < 1e-6);
        assert!((bbox.center_y - 0.0).abs() < 1e-6);
        assert!((bbox.width - 1.3).abs() < 1e-6);
        assert!((bbox.height - 1.0).abs() < 1e-6);
        assert!(point_in_bbox([0.55, 0.48], bbox));
        assert!(!point_in_bbox([0.61, 0.0], bbox));
    }

    #[test]
    fn group_resize_scales_positions_and_sizes_from_opposite_corner() {
        // BBox (-0.2,-0.1)-(0.2,0.1); arrastrar BottomRight a (0.4, 0.0)
        // lo ensancha a 0.6 x 0.3 (escala 1.5 en ambos ejes), ancla TL.
        let start_bbox = rect(0.0, 0.0, 0.4, 0.2);
        let (anchor, scale) = group_resize_transform(
            start_bbox,
            PlayerUiResizeHandle::BottomRight,
            [0.2, 0.1],
            [0.4, 0.0],
        );
        assert!((anchor[0] + 0.2).abs() < 1e-6 && (anchor[1] - 0.1).abs() < 1e-6);
        assert!((scale[0] - 1.5).abs() < 1e-6 && (scale[1] - 1.5).abs() < 1e-6);
        let (center, size) = scaled_group_member([0.1, 0.0], [0.2, 0.1], anchor, scale);
        assert!((center[0] - 0.25).abs() < 1e-6 && (center[1] + 0.05).abs() < 1e-6);
        assert!((size[0] - 0.3).abs() < 1e-6 && (size[1] - 0.15).abs() < 1e-6);
        // TopLeft: ancla en BottomRight, escala simétrica inversa.
        let (anchor_tl, scale_tl) = group_resize_transform(
            start_bbox,
            PlayerUiResizeHandle::TopLeft,
            [-0.2, 0.1],
            [-0.4, 0.2],
        );
        assert!((anchor_tl[0] - 0.2).abs() < 1e-6 && (anchor_tl[1] + 0.1).abs() < 1e-6);
        assert!((scale_tl[0] - 1.5).abs() < 1e-6 && (scale_tl[1] - 1.5).abs() < 1e-6);
    }

    #[test]
    fn group_resize_clamps_bbox_and_member_min_sizes() {
        // Arrastrar BottomRight muy adentro: el bbox queda en el mínimo
        // (0.06 x 0.03) y un miembro diminuto se clampa a MIN sin moverse
        // de su posición escalada desde el ancla.
        let start_bbox = rect(0.0, 0.0, 0.4, 0.2);
        let (anchor, scale) = group_resize_transform(
            start_bbox,
            PlayerUiResizeHandle::BottomRight,
            [0.2, 0.1],
            [-5.0, 5.0],
        );
        assert!(scale[0] > 0.0 && scale[1] > 0.0);
        assert!(((0.4 * scale[0]) - MIN_BOX_W).abs() < 1e-6);
        assert!(((0.2 * scale[1]) - MIN_BOX_H).abs() < 1e-6);
        let (_, size) = scaled_group_member([0.1, 0.0], [0.1, 0.05], anchor, scale);
        assert_eq!(size, [MIN_BOX_W, MIN_BOX_H]);
    }

    #[test]
    fn group_bbox_handle_hit_uses_bbox_corners() {
        let bbox = rect(0.0, 0.0, 0.4, 0.2);
        assert_eq!(
            hit_test_handle_at_rect(bbox, [0.2, 0.1]),
            Some(PlayerUiResizeHandle::TopRight)
        );
        assert_eq!(hit_test_handle_at_rect(bbox, [0.0, 0.0]), None);
    }
}
