//! Orden de dibujo y hit-test HUD por `z_index` (textos, botones, imágenes y objetos).

use super::config::{
    PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject, PlayerUiRadioGroup,
    PlayerUiRange, PlayerUiSelect, PlayerUiTextBox, PlayerUiTextInput,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HudLayerKind {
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

impl HudLayerKind {
    /// Mapea la clave IPC `element_kind` (`"text"`, `"button"`, …) al tipo de
    /// capa HUD. `None` si es desconocida.
    pub fn from_element_kind(value: &str) -> Option<Self> {
        match value {
            "text" => Some(Self::Text),
            "button" => Some(Self::Button),
            "image" => Some(Self::Image),
            "object" => Some(Self::Object),
            "text_input" => Some(Self::TextInput),
            "range" => Some(Self::Range),
            "select" => Some(Self::Select),
            "radio" => Some(Self::Radio),
            "life_bar" => Some(Self::LifeBar),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HudLayerRef {
    pub kind: HudLayerKind,
    pub index: usize,
}

/// Calcula el siguiente `z_index` libre en la pantalla.
pub fn next_z_index_for_screen(
    texts: Option<&[PlayerUiTextBox]>,
    buttons: Option<&[PlayerUiButton]>,
    images: Option<&[PlayerUiImage]>,
    objects: Option<&[PlayerUiObject]>,
) -> i32 {
    let mut max_z = 0i32;
    if let Some(list) = texts {
        max_z = max_z.max(list.iter().map(|b| b.z_index).max().unwrap_or(0));
    }
    if let Some(list) = buttons {
        max_z = max_z.max(list.iter().map(|b| b.z_index).max().unwrap_or(0));
    }
    if let Some(list) = images {
        max_z = max_z.max(list.iter().map(|i| i.z_index).max().unwrap_or(0));
    }
    if let Some(list) = objects {
        max_z = max_z.max(list.iter().map(|o| o.z_index).max().unwrap_or(0));
    }
    max_z.saturating_add(1)
}

/// Orden ascendente para dibujar (menor z_index primero).
pub fn hud_draw_order(
    texts: &[PlayerUiTextBox],
    buttons: &[PlayerUiButton],
    images: &[PlayerUiImage],
    objects: &[PlayerUiObject],
) -> Vec<HudLayerRef> {
    hud_draw_order_all(texts, buttons, images, objects, &[], &[], &[], &[], &[])
}

/// Orden de dibujo unificado de TODOS los tipos de elemento de una pantalla:
/// ascendente por `(z_index, id)` (el último de la lista se pinta encima).
/// Es la única fuente de orden visual: el hit-test recorre su reverso
/// ([`hud_hit_test_order_all`]), así lo visible encima captura el clic.
/// Con `z_index` empatado manda el `id` (creación posterior encima); ante
/// un empate exacto `(z_index, id)` entre tipos, el orden de inserción de
/// esta función deja encima al tipo empujado más tarde.
#[allow(clippy::too_many_arguments)]
pub fn hud_draw_order_all(
    texts: &[PlayerUiTextBox],
    buttons: &[PlayerUiButton],
    images: &[PlayerUiImage],
    objects: &[PlayerUiObject],
    text_inputs: &[PlayerUiTextInput],
    ranges: &[PlayerUiRange],
    selects: &[PlayerUiSelect],
    radios: &[PlayerUiRadioGroup],
    life_bars: &[PlayerUiLifeBar],
) -> Vec<HudLayerRef> {
    let mut layers = Vec::new();
    for (i, b) in texts.iter().enumerate() {
        layers.push((b.z_index, b.id, HudLayerKind::Text, i));
    }
    for (i, b) in buttons.iter().enumerate() {
        layers.push((b.z_index, b.id, HudLayerKind::Button, i));
    }
    for (i, img) in images.iter().enumerate() {
        layers.push((img.z_index, img.id, HudLayerKind::Image, i));
    }
    for (i, obj) in objects.iter().enumerate() {
        layers.push((obj.z_index, obj.id, HudLayerKind::Object, i));
    }
    for (i, item) in text_inputs.iter().enumerate() {
        layers.push((item.z_index, item.id, HudLayerKind::TextInput, i));
    }
    for (i, item) in ranges.iter().enumerate() {
        layers.push((item.z_index, item.id, HudLayerKind::Range, i));
    }
    for (i, item) in selects.iter().enumerate() {
        layers.push((item.z_index, item.id, HudLayerKind::Select, i));
    }
    for (i, item) in radios.iter().enumerate() {
        layers.push((item.z_index, item.id, HudLayerKind::Radio, i));
    }
    for (i, bar) in life_bars.iter().enumerate() {
        layers.push((bar.z_index, bar.id, HudLayerKind::LifeBar, i));
    }
    layers.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    layers
        .into_iter()
        .map(|(_, _, kind, index)| HudLayerRef { kind, index })
        .collect()
}

/// Orden descendente para hit-test (mayor z_index encima).
pub fn hud_hit_test_order(
    texts: &[PlayerUiTextBox],
    buttons: &[PlayerUiButton],
    images: &[PlayerUiImage],
    objects: &[PlayerUiObject],
) -> Vec<HudLayerRef> {
    let mut order = hud_draw_order(texts, buttons, images, objects);
    order.reverse();
    order
}

/// Reverso exacto de [`hud_draw_order_all`]: el primer elemento que casa
/// bajo el puntero es el visualmente encima.
#[allow(clippy::too_many_arguments)]
pub fn hud_hit_test_order_all(
    texts: &[PlayerUiTextBox],
    buttons: &[PlayerUiButton],
    images: &[PlayerUiImage],
    objects: &[PlayerUiObject],
    text_inputs: &[PlayerUiTextInput],
    ranges: &[PlayerUiRange],
    selects: &[PlayerUiSelect],
    radios: &[PlayerUiRadioGroup],
    life_bars: &[PlayerUiLifeBar],
) -> Vec<HudLayerRef> {
    let mut order = hud_draw_order_all(
        texts,
        buttons,
        images,
        objects,
        text_inputs,
        ranges,
        selects,
        radios,
        life_bars,
    );
    order.reverse();
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::TextValue;
    use crate::player_ui::animation::HudElementAnimation;

    fn text_box(id: u32, z_index: i32) -> PlayerUiTextBox {
        PlayerUiTextBox {
            id,
            font_path: String::new(),
            font_name: String::new(),
            text: TextValue::literal("t"),
            text_color: [1.0; 4],
            font_size: 30.0,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
            source_aspect: 4.0,
            z_index,
            locked: false,
            animation: HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        }
    }

    fn range(id: u32, z_index: i32) -> PlayerUiRange {
        PlayerUiRange {
            id,
            key: format!("range_{id}"),
            visible: true,
            value: 25.0,
            min: 0.0,
            max: 100.0,
            step: 1.0,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
            source_aspect: 4.0,
            z_index,
            locked: false,
            animation: HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        }
    }

    fn life_bar(id: u32, z_index: i32) -> PlayerUiLifeBar {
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
            locked: false,
            animation: HudElementAnimation::None,
            animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: HudElementAnimation::None,
            exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        }
    }

    #[test]
    fn draw_order_all_is_ascending_by_z_then_id_across_kinds() {
        // Repro del reporte: z0 debe dibujarse ANTES que z1 (z1 encima), con
        // negativos primero y el id como desempate en z igual.
        let texts = [text_box(2, 1), text_box(1, 0), text_box(3, 0)];
        let ranges = [range(9, -3)];
        let life_bars = [life_bar(5, 1)];
        let order = hud_draw_order_all(&texts, &[], &[], &[], &[], &ranges, &[], &[], &life_bars);
        assert_eq!(
            order,
            vec![
                HudLayerRef {
                    kind: HudLayerKind::Range,
                    index: 0
                },
                HudLayerRef {
                    kind: HudLayerKind::Text,
                    index: 1
                },
                HudLayerRef {
                    kind: HudLayerKind::Text,
                    index: 2
                },
                HudLayerRef {
                    kind: HudLayerKind::Text,
                    index: 0
                },
                HudLayerRef {
                    kind: HudLayerKind::LifeBar,
                    index: 0
                },
            ]
        );
        // El hit-test es el reverso exacto: en z=1 empatan texto (id2) y
        // barra (id5) y manda el id mayor, el mismo que se pinta encima.
        let hit_order =
            hud_hit_test_order_all(&texts, &[], &[], &[], &[], &ranges, &[], &[], &life_bars);
        assert_eq!(hit_order[0].kind, HudLayerKind::LifeBar);
        assert_eq!(hit_order[1].kind, HudLayerKind::Text);
        assert_eq!(hit_order[1].index, 0);
    }

    #[test]
    fn draw_order_core4_keeps_z0_before_z1() {
        let texts = [text_box(1, 1), text_box(2, 0)];
        let order = hud_draw_order(&texts, &[], &[], &[]);
        assert_eq!(order[0].index, 1);
        assert_eq!(order[1].index, 0);
        let hit_order = hud_hit_test_order(&texts, &[], &[], &[]);
        assert_eq!(hit_order[0].index, 0);
    }
}
