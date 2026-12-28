use egui::{Color32, FontId, Vec2};
use rai_engine_core::i18n::TextValue;
use rai_engine_core::player_ui::config::{
    HasUiHudRect, PlayerLife, PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject,
    PlayerUiRadioGroup, PlayerUiRange, PlayerUiSelect, PlayerUiTextBox, PlayerUiTextInput,
    UiHudRect, hud_layout_scale, vertices_bbox,
};
use rai_engine_core::player_ui::game_menu::{BACKDROP_KEY, MenuItemView, MenuRole, menu_role};
use rai_engine_core::player_ui::script_hud::ITEM_ICON_PREFIX;
use rai_engine_core::player_ui::text_input::types::PlayerUiHitTarget;
use rai_engine_core::player_ui::{
    HUD_REFERENCE_HEIGHT_PX, HudAnimationConfig, HudAnimationTransform, HudLayerKind,
};

use super::layout::{
    button_script_key, effective_rect_points, range_action_value, sort_hud_refs,
    text_box_font_size_pts, transformed_effective_rect_points,
};
use super::life::build_life_bar_draw;
use super::snapshot::{
    ButtonDraw, HudRef, HudSnapshot, ImageItem, ObjectItem, RadioItem, RangeItem, SelectItem,
    TextInputItem, TextItem, button_interaction,
};
use super::style::{HANDLE_RADIUS_NDC, color32, scaled_alpha, scaled_alpha_opt, text_frame_colors};

/// Source of HUD state/data for building an egui snapshot. Implemented by each engine State.
pub trait HudSnapshotSource {
    fn hud_edit_active(&self) -> bool;
    fn hud_preview_playing(&self) -> bool;
    fn hud_render_screen_layers(&self) -> Vec<(String, bool)>;
    fn hud_active_layers(&self) -> Vec<(String, bool)>;
    fn hud_effective_marked(&self) -> Vec<PlayerUiHitTarget>;
    fn hud_group_bbox_rect(&self) -> Option<UiHudRect>;
    fn hud_menu_focused_key(&self) -> Option<String>;
    /// Game menu state of a keyed element of a menu screen.
    fn hud_menu_item(&mut self, screen_key: &str, key: &str) -> Option<MenuItemView>;
    fn hud_menu_pressed_key(&self) -> Option<String>;
    fn hud_text_editing_id(&self) -> Option<u32>;
    fn hud_element_animation(
        &mut self,
        key: &str,
        kind: HudLayerKind,
        id: u32,
        enter: HudAnimationConfig,
        exit: HudAnimationConfig,
        edit_active: bool,
    ) -> Option<(HudAnimationTransform, bool)>;
    fn hud_text_boxes(&self, key: &str) -> Vec<PlayerUiTextBox>;
    fn hud_buttons(&self, key: &str) -> Vec<PlayerUiButton>;
    fn hud_images(&self, key: &str) -> Vec<PlayerUiImage>;
    fn hud_objects(&self, key: &str) -> Vec<PlayerUiObject>;
    fn hud_text_inputs(&self, key: &str) -> Vec<PlayerUiTextInput>;
    fn hud_ranges(&self, key: &str) -> Vec<PlayerUiRange>;
    fn hud_selects(&self, key: &str) -> Vec<PlayerUiSelect>;
    fn hud_radios(&self, key: &str) -> Vec<PlayerUiRadioGroup>;
    fn hud_life_bars(&self, key: &str) -> Vec<PlayerUiLifeBar>;
    fn hud_player_life(&self) -> PlayerLife;
    fn hud_resolve_text(&mut self, value: &TextValue, what: &str) -> String;
    fn hud_font_family(
        &mut self,
        path: &str,
        name: &str,
        what: &str,
        fonts: &mut Vec<(String, String)>,
    ) -> egui::FontFamily;
}

fn ui_hud_rect_from_vertices(vertices: &[[f32; 2]]) -> UiHudRect {
    vertices_bbox(vertices).unwrap_or(UiHudRect {
        center_x: 0.0,
        center_y: 0.0,
        width: 0.0,
        height: 0.0,
    })
}

/// Snapshot completo para el pase egui: todas las capas de
/// `hud_render_screen_layers` en orden (en play con men�, la
/// pantalla del jugador primero y la del men� encima), cada una con sus
/// tipos visibles, resueltos (i18n/fuentes) y en orden de dibujo unificado
/// por z dentro de la capa.
pub fn build_hud_snapshot(
    source: &mut impl HudSnapshotSource,
    viewport_pts: Vec2,
    _ppp: f32,
) -> HudSnapshot {
    let mut snapshot = HudSnapshot::default();
    let layers = source.hud_render_screen_layers();
    let menu_open = layers.iter().any(|(_, is_menu_layer)| *is_menu_layer)
        && source.hud_preview_playing()
        && !source.hud_edit_active();
    if layers.is_empty() {
        return snapshot;
    }
    let edit_active = source.hud_edit_active();
    // Uniform layout scale (same source as rects): ref px -> points.
    let round_scale = hud_layout_scale(viewport_pts.x, viewport_pts.y);
    let handle_radius = HANDLE_RADIUS_NDC * HUD_REFERENCE_HEIGHT_PX * 0.5 * round_scale;
    // Selecci�n efectiva de edici�n (marcas m�ltiples Ctrl+click o la
    // �nica heredada); sin exactamente una, sin discos de resize.
    let effective_marked: Vec<PlayerUiHitTarget> = if edit_active {
        source.hud_effective_marked()
    } else {
        Vec::new()
    };
    let show_handles = effective_marked.len() == 1;
    let item_handle_radius = if show_handles { handle_radius } else { 0.0 };
    let active_layers = source.hud_active_layers();
    for (key, is_menu_layer) in &layers {
        let layer_active = active_layers
            .iter()
            .any(|(active_key, _)| active_key == key);
        let layer_interact =
            *is_menu_layer && layer_active && source.hud_preview_playing() && !edit_active;
        push_egui_hud_screen_items(
            source,
            &mut snapshot,
            key,
            layer_interact,
            menu_open,
            edit_active,
            viewport_pts,
            round_scale,
            item_handle_radius,
            &effective_marked,
        );
    }
    // Gizmo de grupo: bbox envolvente autorado de las marcas (=2),
    // al mismo espacio de puntos que los rects de los elementos.
    if edit_active
        && effective_marked.len() > 1
        && let Some(bbox) = source.hud_group_bbox_rect()
    {
        snapshot.group_bbox = Some(effective_rect_points(bbox, viewport_pts));
        snapshot.group_handle_radius = handle_radius;
    }
    snapshot
}

#[allow(clippy::too_many_arguments)]
fn push_egui_hud_screen_items(
    source: &mut impl HudSnapshotSource,
    snapshot: &mut HudSnapshot,
    key: &str,
    layer_interact: bool,
    menu_open: bool,
    edit_active: bool,
    viewport_pts: Vec2,
    round_scale: f32,
    item_handle_radius: f32,
    effective_marked: &[PlayerUiHitTarget],
) {
    let text_boxes = source.hud_text_boxes(key);
    let buttons = source.hud_buttons(key);
    let images = source.hud_images(key);
    let objects = source.hud_objects(key);
    // El foco/flash de teclado del men� solo aplica a su capa: la del
    // jugador se dibuja sin interacci�n y sin esos estados.
    let focused_key = layer_interact
        .then(|| source.hud_menu_focused_key())
        .flatten();
    let pressed_key = layer_interact
        .then(|| source.hud_menu_pressed_key())
        .flatten();

    let mut refs: Vec<(i32, u32, HudRef)> = Vec::new();

    for b in &text_boxes {
        let Some((tr, anim_interact)) = source.hud_element_animation(
            key,
            HudLayerKind::Text,
            b.id,
            b.animation_config(),
            b.exit_animation_config(),
            edit_active,
        ) else {
            continue;
        };
        let (rect, alpha) = transformed_effective_rect_points(b.ui_hud_rect(), tr, viewport_pts);
        let what = format!("cuadro {}", b.id);
        let text = source.hud_resolve_text(&b.text, &what);
        let family = source.hud_font_family(&b.font_path, &b.font_name, &what, &mut snapshot.fonts);
        let font_size_pts =
            text_box_font_size_pts(b.font_size, rect.height(), round_scale).max(1.0);
        refs.push((b.z_index, b.id, HudRef::Text(snapshot.texts.len())));
        let selected = effective_marked.contains(&PlayerUiHitTarget::Text(b.id));
        let editing = source.hud_text_editing_id() == Some(b.id);
        let frame = edit_active.then(|| {
            let (fill, border) = text_frame_colors(selected, editing, item_handle_radius > 0.0);
            (color32(fill), color32(border))
        });
        snapshot.texts.push(TextItem {
            id: b.id,
            screen_key: key.to_string(),
            interact: layer_interact && anim_interact,
            rect,
            text,
            // `text_color`/fuente del elemento se conservan: solo cambia el alfa.
            color: scaled_alpha(color32(b.text_color), alpha),
            font_id: FontId::new(font_size_pts, family),
            frame,
            selected,
            handle_radius: item_handle_radius,
        });
    }

    for btn in &buttons {
        let Some((tr, anim_interact)) = source.hud_element_animation(
            key,
            HudLayerKind::Button,
            btn.id,
            btn.animation_config(),
            btn.exit_animation_config(),
            edit_active,
        ) else {
            continue;
        };
        let view = source.hud_menu_item(key, &btn.key);
        if view.as_ref().is_some_and(|view| view.hidden) {
            continue;
        }
        let what = format!("bot�n {}", btn.id);
        let text = source.hud_resolve_text(&btn.text, &what);
        let family =
            source.hud_font_family(&btn.font_path, &btn.font_name, &what, &mut snapshot.fonts);
        let font_size_pts = (btn.font_size * round_scale).max(1.0);
        let mut fill_base = btn.background_color;
        fill_base[3] *= btn.transparency_background.clamp(0.0, 1.0);
        let mut text_base = btn.text_color;
        text_base[3] *= btn.transparency_text.clamp(0.0, 1.0);
        let mut authored = btn.ui_hud_rect();
        let appear = view.as_ref().map_or(1.0, |view| view.appear);
        if let Some(center_x) = view.as_ref().and_then(|view| view.center_x) {
            authored.center_x = center_x;
        }
        if let Some(center_y) = view.as_ref().and_then(|view| view.center_y) {
            authored.center_y = center_y;
        }
        let (mut rect, mut alpha) = transformed_effective_rect_points(authored, tr, viewport_pts);
        alpha *= appear;
        rect = rect.translate(egui::vec2((1.0 - appear) * rect.height() * 0.6, 0.0));
        // The dimming covers any aspect ratio.
        if view.is_some() && btn.key == BACKDROP_KEY && !edit_active {
            rect = egui::Rect::from_min_size(egui::Pos2::ZERO, viewport_pts);
        }
        let corner_radius = (btn.round.clamp(0.0, 64.0) * round_scale)
            .min(rect.width() * 0.5)
            .min(rect.height() * 0.5)
            .max(0.0);
        let texture_path = btn
            .texture_path
            .as_deref()
            .filter(|path| !path.trim().is_empty());
        let icon = texture_path.and_then(|path| path.strip_prefix(ITEM_ICON_PREFIX));
        let (texture_path, icon) = (icon.or(texture_path).map(str::to_owned), icon.is_some());
        if let Some(path) = &texture_path {
            snapshot.texture_paths.push(path.clone());
        }
        // Foco/flash de la navegaci�n por teclado del men� (sin hit-test:
        // el hover/pressed de rat�n sale de la Response de egui). El
        // panel contenedor queda sin estados ni activaci�n en play.
        // With a menu open the belt takes drags too.
        let belt_drop = menu_open && btn.key.starts_with("belt_");
        let item_interact = (layer_interact || belt_drop) && anim_interact;
        let (item_interact, passive_container) =
            button_interaction(&btn.key, item_interact, edit_active);
        // Panel, title and backdrop of the game menu only get drawn.
        let item_interact =
            item_interact && !(view.is_some() && menu_role(&btn.key) == Some(MenuRole::Decoration));
        let keyboard_focused = item_interact
            && !btn.key.is_empty()
            && focused_key.as_deref() == Some(btn.key.as_str());
        let keyboard_pressed = item_interact
            && pressed_key.as_deref() == Some(btn.key.as_str())
            && !btn.key.is_empty();
        refs.push((btn.z_index, btn.id, HudRef::Button(snapshot.buttons.len())));
        snapshot.buttons.push(ButtonDraw {
            id: btn.id,
            screen_key: key.to_string(),
            interact: item_interact,
            passive_container,
            script_key: button_script_key(btn),
            rect,
            shape_type: btn.shape_type.clone(),
            corner_radius,
            border_weight: (btn.border_weight * round_scale).max(0.0),
            border_color: scaled_alpha(color32(btn.border_color), alpha),
            fill_base: scaled_alpha(color32(fill_base), alpha),
            fill_hover: scaled_alpha_opt(btn.hover_background_color.map(color32), alpha),
            fill_pressed: scaled_alpha_opt(btn.pressed_background_color.map(color32), alpha),
            text,
            text_base: scaled_alpha(color32(text_base), alpha),
            text_hover: scaled_alpha_opt(btn.hover_text_color.map(color32), alpha),
            text_pressed: scaled_alpha_opt(btn.pressed_text_color.map(color32), alpha),
            font_id: FontId::new(font_size_pts, family),
            game_menu: view.is_some(),
            selected_tab: view.as_ref().is_some_and(|view| view.selected_tab),
            value: view.and_then(|view| view.value),
            keyboard_focused,
            keyboard_pressed,
            texture_path,
            icon,
            texture_tint: scaled_alpha(Color32::WHITE, alpha),
            selected: effective_marked.contains(&PlayerUiHitTarget::Button(btn.id)),
            handle_radius: item_handle_radius,
        });
    }

    for img in &images {
        let Some((tr, anim_interact)) = source.hud_element_animation(
            key,
            HudLayerKind::Image,
            img.id,
            img.animation_config(),
            img.exit_animation_config(),
            edit_active,
        ) else {
            continue;
        };
        let path = img.image_path.trim().to_owned();
        if !path.is_empty() {
            snapshot.texture_paths.push(path.clone());
        }
        let (rect, alpha) = transformed_effective_rect_points(img.ui_hud_rect(), tr, viewport_pts);
        refs.push((img.z_index, img.id, HudRef::Image(snapshot.images.len())));
        snapshot.images.push(ImageItem {
            id: img.id,
            screen_key: key.to_string(),
            interact: layer_interact && anim_interact,
            rect,
            path,
            tint: scaled_alpha(Color32::WHITE, alpha),
            selected: effective_marked.contains(&PlayerUiHitTarget::Image(img.id)),
            handle_radius: item_handle_radius,
        });
    }

    for obj in &objects {
        // Object se dibuja en su pase NDC (ver cabecera); aqu� solo se
        // reserva su bbox en la pila (bloqueo de click y hueco en la pila).
        let Some((tr, anim_interact)) = source.hud_element_animation(
            key,
            HudLayerKind::Object,
            obj.id,
            obj.animation_config(),
            obj.exit_animation_config(),
            edit_active,
        ) else {
            continue;
        };
        let (rect, _alpha) = transformed_effective_rect_points(
            ui_hud_rect_from_vertices(&obj.vertices),
            tr,
            viewport_pts,
        );
        refs.push((obj.z_index, obj.id, HudRef::Object(snapshot.objects.len())));
        snapshot.objects.push(ObjectItem {
            id: obj.id,
            screen_key: key.to_string(),
            interact: layer_interact && anim_interact,
            rect,
        });
    }

    {
        let text_inputs = source.hud_text_inputs(key);
        for item in &text_inputs {
            let Some((tr, anim_interact)) = source.hud_element_animation(
                key,
                HudLayerKind::TextInput,
                item.id,
                item.animation_config(),
                item.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let what = format!("elemento com�n {}", item.id);
            let value = source.hud_resolve_text(&item.text, &what);
            let family = source.hud_font_family(
                &item.font_path,
                &item.font_name,
                &what,
                &mut snapshot.fonts,
            );
            let (rect, alpha) =
                transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
            let font_size_pts = (item.font_size * round_scale).max(1.0);
            refs.push((
                item.z_index,
                item.id,
                HudRef::TextInput(snapshot.text_inputs.len()),
            ));
            snapshot.text_inputs.push(TextInputItem {
                id: item.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
                alpha,
                value,
                placeholder: item.placeholder.clone(),
                max_length: item.max_length,
                read_only: item.read_only,
                font_id: FontId::new(font_size_pts, family),
                selected: effective_marked.contains(&PlayerUiHitTarget::TextInput(item.id)),
                handle_radius: item_handle_radius,
            });
        }

        let ranges = source.hud_ranges(key);
        for item in &ranges {
            let Some((tr, anim_interact)) = source.hud_element_animation(
                key,
                HudLayerKind::Range,
                item.id,
                item.animation_config(),
                item.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let (rect, alpha) =
                transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
            refs.push((item.z_index, item.id, HudRef::Range(snapshot.ranges.len())));
            snapshot.ranges.push(RangeItem {
                id: item.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
                alpha,
                value: range_action_value(item.value, item.min, item.max, item.step),
                min: item.min,
                max: item.max,
                step: item.step,
                selected: effective_marked.contains(&PlayerUiHitTarget::Range(item.id)),
                handle_radius: item_handle_radius,
            });
        }

        let selects = source.hud_selects(key);
        for item in &selects {
            let Some((tr, anim_interact)) = source.hud_element_animation(
                key,
                HudLayerKind::Select,
                item.id,
                item.animation_config(),
                item.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let what = format!("elemento com�n {}", item.id);
            let family = source.hud_font_family(
                &item.font_path,
                &item.font_name,
                &what,
                &mut snapshot.fonts,
            );
            let selected = if item.options.is_empty() {
                0
            } else {
                item.selected.min(item.options.len() - 1)
            };
            refs.push((
                item.z_index,
                item.id,
                HudRef::Select(snapshot.selects.len()),
            ));
            let (rect, alpha) =
                transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
            snapshot.selects.push(SelectItem {
                id: item.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
                alpha,
                options: item.options.clone(),
                selected,
                font_id: FontId::new((item.font_size * round_scale).max(1.0), family),
                selected_edit: effective_marked.contains(&PlayerUiHitTarget::Select(item.id)),
                handle_radius: item_handle_radius,
            });
        }

        let radios = source.hud_radios(key);
        for item in &radios {
            let Some((tr, anim_interact)) = source.hud_element_animation(
                key,
                HudLayerKind::Radio,
                item.id,
                item.animation_config(),
                item.exit_animation_config(),
                edit_active,
            ) else {
                continue;
            };
            let what = format!("elemento com�n {}", item.id);
            let family = source.hud_font_family(
                &item.font_path,
                &item.font_name,
                &what,
                &mut snapshot.fonts,
            );
            let selected = if item.options.is_empty() {
                0
            } else {
                item.selected.min(item.options.len() - 1)
            };
            refs.push((item.z_index, item.id, HudRef::Radio(snapshot.radios.len())));
            let (rect, alpha) =
                transformed_effective_rect_points(item.ui_hud_rect(), tr, viewport_pts);
            snapshot.radios.push(RadioItem {
                id: item.id,
                screen_key: key.to_string(),
                interact: layer_interact && anim_interact,
                rect,
                alpha,
                options: item.options.clone(),
                selected,
                font_id: FontId::new((item.font_size * round_scale).max(1.0), family),
                selected_edit: effective_marked.contains(&PlayerUiHitTarget::Radio(item.id)),
                handle_radius: item_handle_radius,
            });
        }
    }

    // Barras de vida de esta pantalla: entran en el MISMO orden por
    // z que el resto (antes se pintaban en bloque antes/despu�s de los
    // items seg�n la capa, ignorando su z frente a los dem�s tipos).
    // Sin gate de men�: visibles en edici�n o seg�n `visible` en play.
    let life_bars = source.hud_life_bars(key);
    let life = source.hud_player_life();
    let show_life_handles = effective_marked.len() == 1;
    for bar in &life_bars {
        let Some((tr, _anim_interact)) = source.hud_element_animation(
            key,
            HudLayerKind::LifeBar,
            bar.id,
            bar.animation_config(),
            bar.exit_animation_config(),
            edit_active,
        ) else {
            continue;
        };
        let selected = effective_marked.contains(&PlayerUiHitTarget::LifeBar(bar.id));
        let draw = build_life_bar_draw(
            source,
            bar,
            &life,
            key,
            tr,
            viewport_pts,
            round_scale,
            selected,
            show_life_handles,
            &mut snapshot.fonts,
        );
        refs.push((
            bar.z_index,
            bar.id,
            HudRef::LifeBar(snapshot.life_bars.len()),
        ));
        snapshot.life_bars.push(draw);
    }

    snapshot.order.extend(sort_hud_refs(refs));
}
