use egui::{RichText, Sense, Stroke};
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::assets::AssetEntry;
use crate::editor::cli::Locale;
use crate::editor::entity_properties::{
    AnimationSendDraft, AnimationSendPhase, ConfirmAction, EntityPropertiesState,
};
use crate::editor::theme;

use super::super::widgets;
use super::common::*;
use super::nested::open_nested;

pub(super) fn shortest_delta(prev: f32, next: f32) -> f32 {
    let mut delta = next - prev;
    while delta > 180.0 {
        delta -= 360.0;
    }
    while delta < -180.0 {
        delta += 360.0;
    }
    delta
}

/// Texto a copiar de una animación: su nombre, que es el identificador que
/// aceptan `play_animation` y los scripts. Sin nombre, `None` y el
/// botón de copiar va deshabilitado (nunca se copia vacío en silencio).
pub(super) fn animation_copy_text(name: &str) -> Option<String> {
    let trimmed = name.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Alto de los botones de acción de la fila de animación (solo icono):
/// 30 → 26 px (recorte moderado de padding vertical; sigue siendo el alto
/// mínimo de objetivo táctil/clic).
pub(super) const ANIMATION_ROW_BUTTON: f32 = 26.0;
/// Glifo de los iconos de la fila: va a la par del nombre (~12 px), no a la
/// caja de 26 px (a `size * 0.78` salía a ~23 px y se veía sobredimensionado).
pub(super) const ANIMATION_ROW_ICON_GLYPH: f32 = 15.0;
/// Hueco entre elementos de la fila de animación.
pub(super) const ANIMATION_ROW_GAP: f32 = 6.0;
/// Relleno del frame de la fila: horizontal intacto (6 px por lado);
/// vertical reducido de 6 → 4 px por lado (la fila tenía demasiado aire
/// vertical arriba/abajo del nombre y los iconos).
pub(super) const ANIMATION_ROW_PAD_X: i8 = 6;
pub(super) const ANIMATION_ROW_PAD_Y: i8 = 4;
/// Espacio entre filas de la lista: 4 → 3 px (mismo recorte moderado).
pub(super) const ANIMATION_ROW_SPACING: f32 = 3.0;
/// Ancho del check solo-cajita de root-motion (caja 16 + hueco 6, sin texto).
pub(super) const ANIMATION_ROW_CHECK_WIDTH: f32 = 22.0;
/// Alto máximo visible de la lista de animaciones: la modal no sigue
/// creciendo con el número de clips; dentro scrollea.
pub(super) const ANIMATION_LIST_MAX_HEIGHT: f32 = 300.0;

/// Ancho del nombre en una fila: el disponible menos la reserva COMPLETA del
/// grupo de acciones alineado a la derecha (de izquierda a derecha visual:
/// check si aplica, enviar si el modelo es personaje, copiar, play/stop y,
/// en 2D, editar/papelera, más sus huecos: un hueco por transición
/// nombre→grupo y entre acciones). El nombre es lo único que se encoge;
/// ningún elemento puede salirse del recto interior del frame.
pub(super) fn animation_row_name_width(
    available: f32,
    has_check: bool,
    has_send: bool,
    has_remove: bool,
    is_3d: bool,
) -> f32 {
    let mut actions = 2.0 * ANIMATION_ROW_BUTTON;
    let mut gaps = 2.0;
    if !is_3d {
        actions += 2.0 * ANIMATION_ROW_BUTTON;
        gaps += 2.0;
    }
    if has_check {
        actions += ANIMATION_ROW_CHECK_WIDTH;
        gaps += 1.0;
    }
    if has_send {
        actions += ANIMATION_ROW_BUTTON;
        gaps += 1.0;
    }
    if has_remove {
        actions += ANIMATION_ROW_BUTTON;
        gaps += 1.0;
    }
    (available - actions - gaps * ANIMATION_ROW_GAP).max(0.0)
}

/// `true` si el modelo actual de la entidad es de categoría personaje en la
/// biblioteca viva del motor (gate del botón «Enviar a otro personaje»).
/// Sin ruta de modelo o sin entrada en la biblioteca no hay botón: el
/// bundled del jugador sí está registrado con categoría `character`.
pub(super) fn source_model_is_character(
    models: &[AssetEntry],
    current_model_path: Option<&str>,
) -> bool {
    let Some(path) = current_model_path.filter(|path| !path.trim().is_empty()) else {
        return false;
    };
    super::super::animation_send_modal::find_model_entry(models, &[path])
        .is_some_and(super::super::animation_send_modal::model_entry_is_character)
}

/// Clave durable del modelo origen para `set_retarget_source`: el
/// `model_id` de la entrada de biblioteca si existe; si no, la referencia
/// del meta (ruta), que el motor resuelve igual que al spawnear.
pub(super) fn source_model_key(
    models: &[AssetEntry],
    current_model_path: Option<&str>,
) -> Option<String> {
    let path = current_model_path.filter(|path| !path.trim().is_empty())?;
    let by_id = super::super::animation_send_modal::find_model_entry(models, &[path])
        .and_then(|entry| entry.model_id.clone())
        .filter(|id| !id.is_empty());
    by_id.or_else(|| Some(path.to_string()))
}

pub(super) fn animations_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
    models: &[AssetEntry],
    is_3d: bool,
) {
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);
    // El botón de envío solo existe cuando el MODELO de esta entidad es de
    // categoría personaje (no la categoría de la entidad en el proyecto).
    let source_is_character =
        is_3d && source_model_is_character(models, state.current_model_path.as_deref());
    let source_model_id = state
        .current_model_path
        .as_deref()
        .and_then(|path| source_model_key(models, Some(path)));
    let animations = state
        .entity
        .as_ref()
        .map(|e| e.animations.clone())
        .unwrap_or_default();
    if !is_3d {
        let label = format!("{} {}", icons::PLUS, t(locale, "New animation"));
        if outline_button(
            ui,
            "",
            &label,
            theme::SUCCESS,
            true,
            Some(ui.available_width()),
        ) {
            open_nested("createAnimation", state, commands, locale);
        }
        ui.add_space(6.0);
        if animations.is_empty() {
            ui.label(
                RichText::new(t(locale, "No animations. Add a new one to start."))
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
            );
            return;
        }
    }
    if is_3d && animations.iter().any(|anim| anim.is_retargeted()) {
        let label = format!(
            "{} {}",
            icons::LINK_BREAK,
            t(locale, "Remove all transferred animations")
        );
        if outline_button(
            ui,
            "",
            &label,
            theme::DANGER,
            true,
            Some(ui.available_width()),
        ) {
            state.confirm = Some(crate::editor::entity_properties::ConfirmDialog {
                title: t(locale, "Confirm action"),
                message: t(
                    locale,
                    "Remove all transferred animations from this entity?",
                ),
                confirm_label: t(locale, "Yes, remove"),
                action: ConfirmAction::RemoveAllRetarget,
            });
        }
        ui.add_space(6.0);
    }
    // Lista acotada: la modal no crece con el número de clips; dentro scrollea.
    egui::ScrollArea::vertical()
        .max_height(ANIMATION_LIST_MAX_HEIGHT)
        .auto_shrink([true, true])
        .show(ui, |ui| {
            for (index, anim) in animations.iter().enumerate() {
                let can_play = if is_3d {
                    anim.embedded_in_model
                } else {
                    anim.frame_count > 0
                };
                let playing = state.playing_animation_id.as_deref() == Some(anim.id.as_str());
                let frame = egui::Frame::new()
                    .fill(theme::ACCORDION_BG)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(
                        ANIMATION_ROW_PAD_X,
                        ANIMATION_ROW_PAD_Y,
                    ));
                frame.show(ui, |ui| {
                    // egui encoge el Frame a su contenido: forzar el ancho del
                    // ui interior para que la fila ocupe todo el ancho
                    // disponible con cualquier nombre (mismo idioma que
                    // `worldgen_modal::fieldset`).
                    ui.set_width(ui.available_width());
                    // Fila: [nombre a la izquierda] [grupo de acciones a la derecha,
                    // visual: check] [copiar] [play/stop] [editar 2D] [papelera 2D].
                    // El nombre recibe el ancho restante tras reservar TODAS las
                    // acciones (check incluido); todo icono plano del catálogo,
                    // sin relleno ni borde.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = ANIMATION_ROW_GAP;
                        let has_check = is_3d && anim.embedded_in_model;
                        let has_send = anim.can_send(is_3d, source_is_character);
                        let has_remove = is_3d && anim.is_retargeted();
                        let copy_text = animation_copy_text(&anim.id);
                        let display = crate::editor::entity_properties::animation_clip_display_name(
                            &anim.name,
                        );
                        let name_width = animation_row_name_width(
                            ui.available_width(),
                            has_check,
                            has_send,
                            has_remove,
                            is_3d,
                        );
                        let display_text = if anim.is_retargeted() {
                            let origin_icon = if anim.retarget_source_missing {
                                icons::WARNING
                            } else if anim.retarget_pending {
                                icons::HOURGLASS
                            } else {
                                icons::LINK
                            };
                            format!("{origin_icon} {display}")
                        } else {
                            display.to_string()
                        };
                        let name_text = if anim.retarget_source_missing {
                            RichText::new(display_text)
                                .size(12.0)
                                .color(theme::WARNING)
                        } else if anim.retarget_pending {
                            RichText::new(display_text)
                                .size(12.0)
                                .color(theme::TEXT_MUTED)
                        } else {
                            body(&display_text, 12.0)
                        };
                        let mut hover = anim.name.clone();
                        if let Some(source) = anim.retarget_source_model_id.as_deref() {
                            let model_label = anim
                                .retarget_source_name
                                .clone()
                                .unwrap_or_else(|| source.to_string());
                            hover.push('\n');
                            hover.push_str(
                                &t(locale, "Transferred from {model}")
                                    .replace("{model}", &model_label),
                            );
                            if anim.retarget_source_missing {
                                hover.push('\n');
                                hover.push_str(&t(
                                    locale,
                                    "Source model not found in the library: the clip will stay unavailable until the model is restored.",
                                ));
                            } else if anim.retarget_pending {
                                hover.push('\n');
                                hover.push_str(&t(
                                    locale,
                                    "Waiting for the source model to load. The clip will be available when it is ready.",
                                ));
                            }
                        }
                        // main_align=Min: el recto asignado al label nace en el
                        // borde izquierdo de su recto (el layout LTR por defecto
                        // centra el recto dentro del add_sized: texto centrado).
                        ui.allocate_ui_with_layout(
                            egui::vec2(name_width, ANIMATION_ROW_BUTTON),
                            egui::Layout::left_to_right(egui::Align::Center)
                                .with_main_align(egui::Align::Min),
                            |ui| {
                                ui.add(
                                    egui::Label::new(name_text)
                                        .halign(egui::Align::Min)
                                        .truncate()
                                        .sense(Sense::hover()),
                                )
                            },
                        )
                        .response
                        .on_hover_text(&hover);
                        // Grupo de acciones alineado a la derecha (mismo
                        // mecanismo RTL que las filas de tooltips): en
                        // right_to_left lo primero añadido cae más a la
                        // derecha, así que se añade papelera, editar,
                        // play/stop, copiar, enviar y check para que el orden
                        // visual izquierda->derecha sea check, enviar (solo
                        // personaje), copiar, play/stop y (2D) editar,
                        // papelera, con el último pegado al borde interior
                        // derecho del frame.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = ANIMATION_ROW_GAP;
                            if !is_3d
                                && widgets::icon_action_with_glyph_size(
                                    ui,
                                    icons::TRASH,
                                    ANIMATION_ROW_BUTTON,
                                    ANIMATION_ROW_ICON_GLYPH,
                                    theme::DANGER,
                                    &t(locale, "Delete animation"),
                                )
                            {
                                state.confirm =
                                    Some(crate::editor::entity_properties::ConfirmDialog {
                                        title: t(locale, "Confirm action"),
                                        message: format!(
                                            "{} {}?",
                                            t(
                                                locale,
                                                "Are you sure you want to delete the animation"
                                            ),
                                            anim.name
                                        ),
                                        confirm_label: t(locale, "Yes, delete"),
                                        action: ConfirmAction::DeleteAnimation(index),
                                    });
                            }
                            if !is_3d
                                && ui
                                    .add_enabled_ui(can_play, |ui| {
                                        widgets::icon_action_with_glyph_size(
                                            ui,
                                            icons::PENCIL,
                                            ANIMATION_ROW_BUTTON,
                                            ANIMATION_ROW_ICON_GLYPH,
                                            theme::TEXT_MUTED,
                                            &t(locale, "Edit animation"),
                                        )
                                    })
                                    .inner
                            {
                                open_nested("editAnimation", state, commands, locale);
                            }
                            let play_hint = if playing { "Stop" } else { "Play" };
                            if ui
                                .add_enabled_ui(can_play, |ui| {
                                    widgets::icon_action_with_glyph_size(
                                        ui,
                                        if playing { icons::STOP } else { icons::PLAY },
                                        ANIMATION_ROW_BUTTON,
                                        ANIMATION_ROW_ICON_GLYPH,
                                        if playing {
                                            theme::DANGER
                                        } else {
                                            theme::SUCCESS
                                        },
                                        play_hint,
                                    )
                                })
                                .inner
                            {
                                if playing {
                                    commands.push(json!({ "cmd": "stop_animation", "id": id }));
                                    state.playing_animation_id = None;
                                } else {
                                    if state.playing_animation_id.is_some() {
                                        commands.push(json!({ "cmd": "stop_animation", "id": id }));
                                    }
                                    commands.push(json!({
                            "cmd": "play_animation", "id": id, "animation_id": anim.id, "loop": anim.loop_
                        }));
                                    state.playing_animation_id = Some(anim.id.clone());
                                }
                            }
                            if ui
                                .add_enabled_ui(copy_text.is_some(), |ui| {
                                    widgets::icon_action_with_glyph_size(
                                        ui,
                                        icons::COPY,
                                        ANIMATION_ROW_BUTTON,
                                        ANIMATION_ROW_ICON_GLYPH,
                                        theme::TEXT_MUTED,
                                        &t(locale, "Copy animation ID"),
                                    )
                                })
                                .inner
                                && let Some(text) = copy_text
                            {
                                ui.ctx().copy_text(text);
                            }
                            // Enviar a otro personaje: añadido antes del check
                            // en RTL, así que cae a su derecha en visual
                            // (check, enviar, copiar, play). Solo con modelo
                            // personaje; abre el picker en la ventana nativa.
                            if has_send
                                && let Some(source_key) = source_model_id.as_ref()
                                && widgets::icon_action_with_glyph_size(
                                    ui,
                                    icons::PAPER_PLANE,
                                    ANIMATION_ROW_BUTTON,
                                    ANIMATION_ROW_ICON_GLYPH,
                                    theme::TEXT_MUTED,
                                    &t(locale, "Send to another character"),
                                )
                            {
                                state.animation_send = Some(AnimationSendDraft {
                                    source_entity_id: id,
                                    source_model_id: source_key.clone(),
                                    clip_id: anim.id.clone(),
                                    clip_name: anim.name.clone(),
                                    clip_root_motion: anim.root_motion,
                                    phase: AnimationSendPhase::PickTarget,
                                });
                            }
                            // Quitar transferencia retargeteada: en RTL se añade
                            // después de enviar y antes del check, así que cae
                            // entre ambos en visual (check, quitar, enviar, copiar, play).
                            if has_remove
                                && widgets::icon_action_with_glyph_size(
                                    ui,
                                    icons::LINK_BREAK,
                                    ANIMATION_ROW_BUTTON,
                                    ANIMATION_ROW_ICON_GLYPH,
                                    theme::WARNING,
                                    &t(locale, "Remove transferred animation"),
                                )
                            {
                                let source = anim
                                    .retarget_source_model_id
                                    .clone()
                                    .unwrap_or_default();
                                state.confirm = Some(
                                    crate::editor::entity_properties::ConfirmDialog {
                                        title: t(locale, "Confirm action"),
                                        message: t(
                                            locale,
                                            "Remove transferred animation '{clip}' from this entity?",
                                        )
                                        .replace("{clip}", &anim.name),
                                        confirm_label: t(locale, "Yes, remove"),
                                        action: ConfirmAction::RemoveRetargetClip {
                                            entity_id: id,
                                            clip_id: anim.id.clone(),
                                            source_model_id: source,
                                        },
                                    },
                                );
                            }
                            // Check de root-motion: último añadido en RTL, primero
                            // del grupo a la izquierda (check, enviar, copiar, play).
                            if has_check {
                                let mut root_motion = anim.root_motion;
                                if widgets::check_value(
                                    ui,
                                    &mut root_motion,
                                    "",
                                    &t(locale, "This animation controls movement"),
                                )
                                .changed()
                                {
                                    if let Some(entity) = state.entity.as_mut()
                                        && let Some(a) = entity.animations.get_mut(index)
                                    {
                                        a.root_motion = root_motion;
                                    }
                                    commands.push(json!({
                                        "cmd": "set_animation_root_motion",
                                        "id": id,
                                        "animation_id": anim.id.clone(),
                                        "enabled": root_motion,
                                    }));
                                }
                            }
                        });
                    });
                });
                ui.add_space(ANIMATION_ROW_SPACING);
            }
        });
}
