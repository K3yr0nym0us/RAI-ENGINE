//! Ventana nativa de propiedades de entidad.
//!
//! Toolbar, sección de física, selector de vista (transform / animaciones /
//! scripting / huesos / proyectil) y diálogo de confirmación. Los comandos
//! enviados al motor se construyen aquí.

use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind, Vec2};
use egui_code_editor::CodeEditor;
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::assets::{AssetEntry, AssetLists};
use crate::editor::cli::Locale;
use crate::editor::entity_properties::{
    AnimationSendDraft, AnimationSendPhase, ConfirmAction, ConvertBlueprintDraft,
    EntityPropertiesState, ModelChoice, ModelPicker, NativeNested, ProjectileCfg, PropTab,
};
use crate::editor::i18n::tr;
use crate::editor::theme;
use crate::editor::ui::number_draft::format_number;
use crate::editor::ui::sidebar_right::particles::emitter_command_for;
use rai_engine_3d::ipc::normalize_model_library_category;

use super::convert_blueprint_modal::CONVERT_BLUEPRINT_ICON;
use super::particles_config_modal::particle_properties_fields;
use super::scene_script_modal::{RAI_THEME, rhai_syntax};
use super::widgets;

fn t(locale: Locale, en: &'static str) -> String {
    tr(locale, en).to_string()
}

fn muted(text: &str, size: f32) -> RichText {
    RichText::new(text).size(size).color(theme::TEXT_MUTED)
}

fn body(text: &str, size: f32) -> RichText {
    RichText::new(text).size(size).color(theme::TEXT)
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(muted(text, 12.0));
}

/// Botón con borde (equivalente a `.btn-outline-*` de Bootstrap), icono centrado
/// y ancho calculado a partir del texto.
fn outline_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    color: Color32,
    enabled: bool,
    width: Option<f32>,
) -> bool {
    let font = FontId::proportional(12.5);
    let text = if icon.is_empty() {
        label.to_string()
    } else {
        format!("{icon}  {label}")
    };
    let measured = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), color)
        .size()
        .x;
    let width = width.unwrap_or(measured + 20.0).max(30.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let alpha = if enabled { 1.0 } else { 0.45 };
    let fill = if enabled && response.hovered() {
        color.gamma_multiply(0.14)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        fill,
        Stroke::new(1.0, color.gamma_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        color.gamma_multiply(alpha),
    );
    enabled && response.clicked()
}

/// Botón cuadrado de icono (Edit, copiar ID, borrar, play, ...).
fn icon_button(
    ui: &mut egui::Ui,
    icon: &str,
    color: Color32,
    tooltip: &str,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let alpha = if enabled { 1.0 } else { 0.4 };
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        Color32::TRANSPARENT,
        Stroke::new(1.0, color.gamma_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(14.0),
        color.gamma_multiply(alpha),
    );
    let response = response.on_hover_text(tooltip);
    enabled && response.clicked()
}

/// Rangos/pasos del stepper de Transform (catálogo, `axis_number_input`).
/// `set_transform` no clampea posición/escala/rotación en el motor
/// (`resolve_axis_update`/`resolve_set_transform_rotation` aceptan cualquier
/// finito, incluidos negativos y cero en escala), así que el rango es
/// generoso y finito; en grados las vueltas no se recortan (el despacho ya
/// envuelve con `shortest_delta` donde aplica) y el cuaternión 2D va por
/// componente en −1..1.
const POSITION_MIN: f32 = -1_000_000.0;
const POSITION_MAX: f32 = 1_000_000.0;
const POSITION_STEP: f32 = 0.1;
const ROTATION_DEGREES_MIN: f32 = -36_000.0;
const ROTATION_DEGREES_MAX: f32 = 36_000.0;
const ROTATION_DEGREES_STEP: f32 = 1.0;
const QUAT_MIN: f32 = -1.0;
const QUAT_MAX: f32 = 1.0;
const QUAT_STEP: f32 = 0.1;
const SCALE_MIN: f32 = -10_000.0;
const SCALE_MAX: f32 = 10_000.0;
const SCALE_STEP: f32 = 0.1;
/// Candado de escala (ghost, solo el glifo): caja clicable de 30 px como el
/// antiguo botón con borde, pero sin pintar recto ni borde; el glifo va a
/// 14 px, a la par del `section_label` de «Scale».
const SCALE_LOCK_BUTTON_SIZE: f32 = 30.0;
const SCALE_LOCK_ICON_GLYPH: f32 = 14.0;

/// Glifo del candado de escala: cerrado si bloquea, abierto si no.
fn scale_lock_icon(locked: bool) -> &'static str {
    if locked {
        icons::LOCK
    } else {
        icons::LOCK_OPEN
    }
}

/// Reparte el ancho disponible en `count` celdas iguales para los campos de
/// transformación. Se calcula una sola vez: `ui.available_width()` se reduce en
/// cada iteración dentro de un `horizontal`, lo que daba inputs de tamaños
/// distintos (el primero ancho, el último estrecho).
fn axis_width(ui: &egui::Ui, count: usize) -> f32 {
    let gap = 4.0;
    (ui.available_width() - gap * (count - 1) as f32) / count as f32
}

/// Etiqueta y color de eje (X rojo, Y verde, Z azul, W gris) para la celda
/// del input-group de `axis_number_input` (el pintado vive en el catálogo).
fn axis_text(axis: usize) -> (&'static str, Color32) {
    match axis {
        0 => ("X", theme::DANGER),
        1 => ("Y", theme::SUCCESS),
        2 => ("Z", theme::INFO),
        _ => ("W", theme::TEXT_MUTED),
    }
}

fn parse_f32(draft: &str) -> Option<f32> {
    draft.trim().parse::<f32>().ok()
}

/// Ancho del stepper entero del editor de animación anidado (modal de 440 px).
const ANIMATION_STEPPER_WIDTH: f32 = 110.0;

/// Stepper entero sobre un `u32` sin draft propio (los campos fps/columnas/
/// filas del enum anidado): el texto se reconstruye desde el valor y se
/// espeja en cada frame desde lo tecleado; el stepper clampea al confirmar
/// (paso ▲/▼ o blur/Enter).
fn u32_number_stepper(
    ui: &mut egui::Ui,
    width: f32,
    value: &mut u32,
    min: f32,
    max: f32,
    id_salt: &str,
) {
    let mut text = value.to_string();
    if let Some(committed) = widgets::number_input_stepper_text(
        ui,
        width,
        &mut text,
        *value as f32,
        min,
        max,
        1.0,
        id_salt,
    ) {
        *value = committed.round().clamp(min, max) as u32;
    } else if let Some(parsed) = parse_f32(&text) {
        *value = parsed.clamp(0.0, u32::MAX as f32) as u32;
    }
}

/// Dibuja la ventana completa.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    {
        let mut props = std::mem::take(&mut app.entity_properties);
        props.refresh(app);
        app.entity_properties = props;
    }

    let locale = app.cli.locale;
    let ctx = ui.ctx().clone();
    let mut commands: Vec<Value> = Vec::new();
    // La modal debe usar la biblioteca viva del motor (`models_list` /
    // `model_asset_loaded`), no el snapshot del manifest: `project_state.models`
    // nunca se actualiza tras importar un modelo y guarda `category: object`.
    // Se clona antes de tomar `&mut app.entity_properties` más abajo.
    let models = app.assets.models.clone();
    let active_scene_id = app.scenes.active_scene_id;
    let tooltip_modal_open = app.left_sidebar.tooltip_modal_open;

    let frame = egui::Frame::new()
        .fill(theme::PANEL_BG)
        .inner_margin(egui::Margin::same(12));
    let mut measured_content_height = 0.0;
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        let scroll = egui::ScrollArea::vertical()
            .id_salt("entity_properties_scroll")
            .show(ui, |ui| {
                let state = &mut app.entity_properties;
                if state.multi_ids.len() > 1 {
                    multi_selection(ui, state, locale, &mut commands);
                } else if state.entity.is_some() || state.particle_draft.is_some() {
                    toolbar(ui, state, locale, &mut commands);
                    ui.add_space(6.0);
                    model_actions(ui, state, &models, active_scene_id, locale);
                    ui.add_space(8.0);
                    tabs(
                        ui,
                        state,
                        locale,
                        &mut commands,
                        &models,
                        &app.project_state.interaction_tooltips,
                        &mut app.left_sidebar,
                        tooltip_modal_open,
                    );
                } else {
                    ui.label(
                        RichText::new(t(locale, "Click on an object to view it"))
                            .size(12.0)
                            .italics()
                            .color(theme::TEXT_MUTED),
                    );
                }
            });
        measured_content_height = scroll.content_size.y;
    });

    // Alto real del contenido (scroll) + márgenes del frame (12 px × 2): la
    // ventana nativa se reajusta a él en cada frame. No usar
    // `ui.min_rect()`: el ScrollArea ocupa el alto de la ventana y eso fijaba
    // el alto inicial aunque la vista activa fuera corta.
    app.entity_properties.content_height = measured_content_height + 24.0;

    // Diálogos anidados: se pintan encima de todo el contenido. El selector de
    // modelos NO está aquí: es una ventana nativa aparte (`NativeModal::ModelPicker`).
    confirm_dialog(&ctx, app, locale, &mut commands);
    nested_dialog(&ctx, app, locale, &mut commands);
    tooltip_delete_overlay(&ctx, app, &mut commands);

    // El checkbox de root motion vive en `entityMeta[id].animations[]`; el motor
    // recibe el comando, y el editor actualiza la fuente de verdad del `.save`.
    for command in &commands {
        if command.get("cmd").and_then(Value::as_str) != Some("set_animation_root_motion") {
            continue;
        }
        let Some(id) = command.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let Some(name) = command.get("name").and_then(Value::as_str) else {
            continue;
        };
        let enabled = command
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if let Some(meta) = app.project_state.entity_meta.get_mut(&id.to_string())
            && let Some(animations) = meta.get_mut("animations").and_then(Value::as_array_mut)
            && let Some(anim) = animations
                .iter_mut()
                .find(|a| a.get("name").and_then(Value::as_str) == Some(name))
        {
            anim["root_motion"] = json!(enabled);
        }
    }

    for command in &commands {
        if command.get("cmd").and_then(Value::as_str) != Some("remove_retarget_source") {
            continue;
        }
        let Some(target_id) = command.get("target_id").and_then(Value::as_u64) else {
            continue;
        };
        let clip_name = command
            .get("clip_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|clip| !clip.is_empty())
            .map(str::to_string);
        let pending = crate::editor::retarget::PendingRetargetRemoval {
            target_id,
            clip_name,
        };
        app.pending_retarget_removals.retain(|existing| {
            !(existing.target_id == pending.target_id && existing.clip_name == pending.clip_name)
        });
        app.pending_retarget_removals.push(pending);
    }

    for command in commands {
        app.send_engine(command);
    }

    // Tras «Aplicar» en la pestaña de partículas, la fila del sidebar (fuente de
    // los snapshots y del próximo click derecho) refleja los valores editados.
    if app.entity_properties.particle_applied {
        app.entity_properties.particle_applied = false;
        if let Some(draft) = app.entity_properties.particle_draft.clone()
            && let Some(row) = app
                .right_sidebar
                .particles
                .emitters
                .iter_mut()
                .find(|row| row.id == draft.id)
        {
            *row = draft;
        }
    }
}

fn multi_selection(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let count = state.multi_ids.len();
    ui.label(body(
        &format!("{} {}", count, t(locale, "entities selected")),
        12.0,
    ));
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(8.0);

    if state.is_3d && state.multi_already_merged {
        ui.label(
            RichText::new(t(locale, "Entities already merged"))
                .size(12.0)
                .italics()
                .color(theme::TEXT_MUTED),
        );
    } else if state.is_3d {
        let label = t(locale, "Merge entities");
        if outline_button(
            ui,
            icons::LINK,
            &label,
            theme::INFO,
            true,
            Some(ui.available_width()),
        ) {
            commands.push(json!({ "cmd": "merge_entities", "ids": state.multi_ids }));
        }
    }
    ui.add_space(6.0);
    let label = format!("{} ({})", t(locale, "Delete"), count);
    if outline_button(
        ui,
        icons::TRASH,
        &label,
        theme::DANGER,
        true,
        Some(ui.available_width()),
    ) {
        state.confirm = Some(crate::editor::entity_properties::ConfirmDialog {
            title: t(locale, "Confirm action"),
            message: format!(
                "{} {count} \n\n{}",
                t(locale, "Are you sure you want to delete"),
                t(locale, "This action cannot be undone.")
            ),
            confirm_label: format!("{} {}", t(locale, "Yes,"), t(locale, "delete")),
            action: ConfirmAction::RemoveMultiple(state.multi_ids.clone()),
        });
    }
}

/// Botón de borrado de la toolbar: siempre visible; en el Player va
/// deshabilitado con su tooltip (la selección múltiple no usa esta decisión).
fn player_delete_button(is_player: bool) -> (bool, &'static str) {
    if is_player {
        (false, "The player cannot be deleted")
    } else {
        (true, "Delete")
    }
}

fn toolbar(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let id = state
        .entity
        .as_ref()
        .map(|e| e.id)
        .or_else(|| state.particle_draft.as_ref().map(|d| d.id))
        .unwrap_or(0);
    let editing = state.editing_name;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        let name_width = (ui.available_width() - 112.0).max(60.0);
        let mut name = state.name_draft.clone();
        // El frame por defecto del TextEdit usa `PANEL_BG`, el mismo color que
        // el fondo de la modal, así que el campo casi no se ve. Le damos un
        // fondo y un borde propios (también cuando está deshabilitado, que es cuando
        // se muestra el nombre en modo lectura).
        let name_frame = egui::Frame::new()
            .fill(theme::INPUT_BG)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(6, 3));
        let name_resp = ui.add_enabled(
            editing,
            egui::TextEdit::singleline(&mut name)
                .frame(name_frame)
                .desired_width(name_width)
                .text_color(theme::TEXT),
        );
        state.name_draft = name;
        if editing && name_resp.lost_focus() {
            state.editing_name = false;
        }

        if editing {
            let trimmed = state.name_draft.trim().to_string();
            let can_save = !trimmed.is_empty();
            if icon_button(
                ui,
                icons::CHECK_SQUARE,
                theme::INFO,
                &t(locale, "Save changes"),
                can_save,
            ) {
                let old = state
                    .entity
                    .as_ref()
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                if trimmed != old {
                    commands.push(json!({ "cmd": "set_entity_name", "id": id, "name": trimmed }));
                }
                state.editing_name = false;
            }
        } else if icon_button(ui, icons::PENCIL, theme::WARNING, &t(locale, "Edit"), true) {
            state.editing_name = true;
        }

        let copied = state
            .copied_until
            .is_some_and(|until| until > std::time::Instant::now());
        let copy_tip = if copied {
            t(locale, "Entity ID copied")
        } else {
            t(locale, "Copy entity ID")
        };
        if icon_button(
            ui,
            if copied { icons::CHECK } else { icons::COPY },
            if copied {
                theme::SUCCESS
            } else {
                theme::OUTLINE_SECONDARY
            },
            &copy_tip,
            true,
        ) {
            ui.ctx().copy_text(id.to_string());
            state.copied_until =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }

        let (delete_enabled, delete_tip) = player_delete_button(state.is_player);
        if icon_button(
            ui,
            icons::TRASH,
            theme::DANGER,
            &t(locale, delete_tip),
            delete_enabled,
        ) {
            state.confirm = Some(crate::editor::entity_properties::ConfirmDialog {
                title: t(locale, "Confirm action"),
                message: format!(
                    "{}\n\n{}",
                    t(locale, "Are you sure you want to delete this entity?"),
                    t(locale, "This action cannot be undone.")
                ),
                confirm_label: format!("{} {}", t(locale, "Yes,"), t(locale, "delete")),
                action: ConfirmAction::RemoveEntity(id),
            });
        }
    });
}

/// Selector «Reemplazar modelo» a partir de la biblioteca viva del motor.
/// Muestra solo los modelos de la categoría de la entidad (la misma
/// normalización que el acordeón «Crear entidad») y deja el modelo actual en la
/// lista, preseleccionado, para que se vea qué tiene asignado.
fn model_picker_for(
    models: &[AssetEntry],
    active_scene_id: u64,
    intent: &str,
    current: &str,
) -> crate::editor::entity_properties::ModelPicker {
    let key = |v: &str| {
        v.replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase()
    };
    let base = |v: &str| key(v.rsplit(['/', '\\']).next().unwrap_or(v));
    let current_key = key(current);
    let current_base = base(current);
    let in_category = |m: &&crate::editor::assets::AssetEntry| {
        m.is_visible_in_scene(active_scene_id)
            && normalize_model_library_category(m.category.as_deref())
                .unwrap_or_else(|| "object".to_string())
                == match intent {
                    "character" => "character",
                    "environment" => "environment",
                    "weapon" => "weapon",
                    "projectile" => "projectile",
                    "animal" => "animal",
                    "creature" => "creature",
                    _ => "object",
                }
    };
    // El meta puede guardar la ruta de origen, el `model_id` o un marcador:
    // compara por path, por nombre de archivo, por label y por `model_id`.
    let is_current = |m: &&crate::editor::assets::AssetEntry| {
        let label = if m.name.trim().is_empty() {
            base(&m.path)
        } else {
            m.name.clone()
        };
        key(&m.path) == current_key
            || base(&m.path) == current_base
            || key(&label) == current_base
            || m.model_id
                .as_deref()
                .is_some_and(|id| key(id) == current_key)
    };

    // Nombre del modelo asignado, para mostrarlo encima del select.
    let current_label = models
        .iter()
        .find(|m| is_current(m))
        .map(|m| {
            if m.name.trim().is_empty() {
                base(&m.path)
            } else {
                m.name.clone()
            }
        })
        .unwrap_or_else(|| {
            if current.is_empty() {
                "-".to_string()
            } else {
                base(current)
            }
        });

    let mut choices: Vec<crate::editor::entity_properties::ModelChoice> = models
        .iter()
        .filter(|m| in_category(m))
        // El modelo ya asignado no es una opción válida de reemplazo.
        .filter(|m| !is_current(m))
        .map(|m| crate::editor::entity_properties::ModelChoice {
            label: if m.name.trim().is_empty() {
                base(&m.path)
            } else {
                m.name.clone()
            },
            path: m.path.clone(),
            state: m.state.clone().unwrap_or_else(|| "ready".to_string()),
        })
        .collect();
    choices.sort_by_key(|choice| choice.label.to_ascii_lowercase());

    crate::editor::entity_properties::ModelPicker {
        choices,
        // El select arranca vacío: el usuario elige explícitamente el nuevo modelo.
        selected: None,
        active_scene_id,
        intent: intent.to_string(),
        current: current.to_string(),
        current_label,
    }
}

/// `true` si la opción se puede elegir: mismo criterio que el motor, que deja
/// `baking_tiers` como usable (el modelo ya se dibuja).
fn choice_is_selectable(choice: &ModelChoice) -> bool {
    AssetLists::model_is_selectable(Some(choice.state.as_str()))
}

/// Conserva el modelo elegido en el frame anterior. La lista se reconstruye cada
/// frame desde la biblioteca viva del motor, así que sin esto la selección se
/// perdería; solo se descarta si el modelo desapareció o si el motor aún no lo
/// permite (`importing`/`failed`).
fn carry_selection(picker: &mut ModelPicker, previous: Option<&str>) {
    let still_selectable = previous.is_some_and(|path| {
        picker
            .choices
            .iter()
            .any(|choice| choice.path == path && choice_is_selectable(choice))
    });
    picker.selected = if still_selectable {
        previous.map(str::to_string)
    } else {
        None
    };
}

fn model_actions(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    models: &[AssetEntry],
    active_scene_id: u64,
    locale: Locale,
) {
    if state.is_collider || state.is_execution_area {
        return;
    }
    let is_3d = state.is_3d;
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);
    // Un emisor de partículas no usa modelo: solo se muestra «Convertir a
    // Blueprint» y ocupa todo el ancho. En entidades normales, 50% cada uno.
    let show_replace = is_3d && !state.is_from_blueprint && state.particle_draft.is_none();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        let half = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
        let action_width = if show_replace {
            half
        } else {
            ui.available_width()
        };
        if show_replace {
            let label = t(locale, "Replace model");
            if outline_button(ui, icons::CUBE, &label, theme::INFO, true, Some(half)) {
                // Cada entidad solo ofrece modelos de su propia categoría.
                let intent = if state.is_player || state.is_character {
                    "character"
                } else if state.is_projectile {
                    "projectile"
                } else if state.is_environment {
                    "environment"
                } else {
                    state.entity_category.as_deref().unwrap_or("object")
                };
                let current = state.current_model_path.clone().unwrap_or_default();
                state.model_picker =
                    Some(model_picker_for(models, active_scene_id, intent, &current));
                // El inspector se cierra mientras el selector está abierto. Si se
                // cancela (X de la ventana) se reabrirá; si se confirma, no.
                state.open = false;
                state.reopen_after_model_picker = true;
            }
        }
        if state.is_from_blueprint {
            let tooltip = match state.linked_blueprint_name.as_deref() {
                Some(name) => format!("{}: {}", t(locale, "Based on blueprint"), name),
                None => t(locale, "Based on blueprint"),
            };
            let label = t(locale, "Based on blueprint");
            let _ = outline_button(
                ui,
                icons::SQUARE,
                &label,
                theme::OUTLINE_SECONDARY,
                false,
                Some(action_width),
            );
            ui.label(RichText::new("").size(1.0)).on_hover_text(tooltip);
        } else {
            let label = t(locale, "Convert to Blueprint");
            if outline_button(
                ui,
                CONVERT_BLUEPRINT_ICON,
                &label,
                theme::ACCENT,
                true,
                Some(action_width),
            ) {
                // La confirmación es una ventana nativa aparte
                // (`NativeModal::ConvertToBlueprint`), como el resto de modales.
                // El inspector se cierra mientras está abierta y se reabre al
                // confirmar o cancelar.
                state.convert_blueprint = Some(ConvertBlueprintDraft {
                    entity_id: id,
                    entity_name: state
                        .entity
                        .as_ref()
                        .map(|e| e.name.clone())
                        .unwrap_or_default(),
                });
                state.open = false;
            }
        }
    });
}

/// Selector de modelos en su propia ventana nativa.
/// Se dibuja igual que el resto de modales del sistema: `CentralPanel` con el
/// frame y el espaciado de tema, sin un `egui::Window` anidado en el inspector.
pub(crate) fn model_picker_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let Some(previous) = app.entity_properties.model_picker.take() else {
        return;
    };
    let mut close = false;
    let mut commands: Vec<Value> = Vec::new();

    // Reconstruye la lista cada frame desde la biblioteca viva del motor. Un
    // modelo en `baking_tiers` ya es usable (el tier activo está en disco), así
    // que se puede elegir igual que uno `ready`; solo los que aún se importan o
    // fallaron quedan fuera.
    let models = app.assets.models.clone();
    let mut picker = model_picker_for(
        &models,
        previous.active_scene_id,
        &previous.intent,
        &previous.current,
    );
    carry_selection(&mut picker, previous.selected.as_deref());

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ui, |ui| {
            section_label(ui, &t(locale, "Current model:"));
            ui.label(body(&picker.current_label, 12.0));
            ui.add_space(8.0);
            section_label(ui, &t(locale, "New model"));

            let selected_label = picker
                .selected
                .as_deref()
                .and_then(|path| picker.choices.iter().find(|c| c.path == path))
                .map(|choice| choice.label.clone())
                .unwrap_or_else(|| "-".to_string());
            let mut changed: Option<String> = None;
            egui::ComboBox::from_id_salt("replace_model_picker")
                .width(ui.available_width())
                .selected_text(&selected_label)
                .show_ui(ui, |ui| {
                    for choice in &picker.choices {
                        // Solo `importing`/`failed` bloquean la opción: un modelo
                        // en `baking_tiers` es usable y se puede elegir.
                        let selectable = choice_is_selectable(choice);
                        let loading = choice.state == "importing";
                        // El spinner solo informa de que el modelo aún no se
                        // puede usar: `baking_tiers` se ve como cualquier otro.
                        ui.horizontal(|ui| {
                            if loading {
                                ui.add(egui::Spinner::new().size(12.0));
                            }
                            // Ocupa todo el ancho de la opción: el click debe
                            // funcionar en cualquier punto de la fila, no solo
                            // sobre el texto del nombre.
                            let width = ui.available_width();
                            let response = ui.add_enabled(
                                selectable,
                                egui::Button::selectable(
                                    picker.selected.as_deref() == Some(choice.path.as_str()),
                                    choice.label.clone(),
                                )
                                .frame(false)
                                .min_size(Vec2::new(width, 0.0)),
                            );
                            // `add_enabled` ya marca el Response como deshabilitado;
                            // la guarda extra evita cualquier selección residual.
                            if selectable && response.clicked() {
                                changed = Some(choice.path.clone());
                            }
                        });
                    }
                });
            if let Some(path) = changed {
                picker.selected = Some(path);
            }

            ui.add_space(12.0);
            // Se renderiza siempre, pero solo se habilita con un modelo elegido.
            if widgets::modal_button(
                ui,
                icons::CUBE,
                &t(locale, "Replace with this model"),
                widgets::ModalButtonStyle::Primary,
                ui.available_width(),
                picker.selected.is_some(),
            ) && let Some(path) = picker.selected.clone()
                && picker
                    .choices
                    .iter()
                    .find(|choice| choice.path == path)
                    .is_some_and(choice_is_selectable)
            {
                let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
                commands.push(json!({
                    "cmd": "replace_entity_model", "id": id, "path": path
                }));
                close = true;
            }
        });

    if !close {
        app.entity_properties.model_picker = Some(picker);
    } else {
        // Confirmado: no se reabre el inspector (la X del picker sí lo hará).
        app.entity_properties.reopen_after_model_picker = false;
    }
    for command in commands {
        app.send_engine(command);
    }
}

fn physics(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    if state.is_collider || state.is_execution_area {
        return;
    }
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);
    let physics_enabled = state
        .entity
        .as_ref()
        .map(|e| e.physics_enabled)
        .unwrap_or(false);
    let physics_type = state
        .entity
        .as_ref()
        .map(|e| e.physics_type.clone())
        .unwrap_or_else(|| "dynamic".to_string());

    if state.is_environment {
        let mut checked = physics_enabled;
        ui.horizontal(|ui| {
            if ui.checkbox(&mut checked, "").clicked() {
                commands.push(json!({
                    "cmd": "set_physics", "id": id, "enabled": checked, "body_type": "static"
                }));
            }
            ui.label(body(&t(locale, "With collision"), 12.0));
        });
    } else if state.is_player {
        ui.horizontal(|ui| {
            let mut checked = true;
            ui.add_enabled(false, egui::Checkbox::new(&mut checked, ""));
            ui.label(body(&t(locale, "Enable physics"), 12.0));
        });
        ui.add_enabled(
            false,
            egui::Label::new(body(&t(locale, "Dynamic (gravity)"), 12.0)),
        );
    } else {
        let mut checked = physics_enabled;
        ui.horizontal(|ui| {
            if ui.checkbox(&mut checked, "").clicked() {
                let body_type = if checked && state.is_character {
                    "kinematic".to_string()
                } else {
                    physics_type.clone()
                };
                commands.push(json!({
                    "cmd": "set_physics", "id": id, "enabled": checked, "body_type": body_type
                }));
            }
            ui.label(body(&t(locale, "Enable physics"), 12.0));
        });
        if physics_enabled {
            let mut selected = physics_type.as_str();
            egui::ComboBox::from_id_salt("entity_physics_type")
                .selected_text(selected)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for (value, label) in [
                        ("dynamic", t(locale, "Dynamic (gravity)")),
                        ("static", t(locale, "Static (does not move)")),
                        ("kinematic", t(locale, "Kinematic (by code)")),
                    ] {
                        if ui.selectable_label(selected == value, label).clicked() {
                            selected = value;
                            commands.push(json!({
                                "cmd": "set_physics", "id": id, "enabled": true, "body_type": value
                            }));
                        }
                    }
                });
        }
    }

    ui.add_space(6.0);
    section_label(ui, &t(locale, "Hardness"));
    let mut hardness = state.hardness_draft.clone();
    // Sin clamp en el despacho actual (`unwrap_or(0)` al parsear): rango
    // generoso = todo el `u32` que acepta `set_entity_hardness`.
    let hardness_value = state.entity_hardness as f32;
    if widgets::number_input_stepper_text(
        ui,
        ui.available_width(),
        &mut hardness,
        hardness_value,
        0.0,
        u32::MAX as f32,
        1.0,
        "entity_props_hardness",
    )
    .is_some()
    {
        state.hardness_draft = hardness;
        let value = state.hardness_draft.trim().parse::<u32>().unwrap_or(0);
        commands.push(json!({ "cmd": "set_entity_hardness", "id": id, "hardness": value }));
    } else {
        state.hardness_draft = hardness;
    }
    ui.label(muted(
        &t(locale, "0 = projectiles ignore this entity"),
        12.0,
    ));
}

/// Vistas disponibles según el tipo de entidad (misma lista condicional que
/// alimentaba las pestañas; el Select la muestra tal cual). Decisión pura.
fn visible_views(
    is_particle: bool,
    is_collider: bool,
    is_execution_area: bool,
    is_multi: bool,
    is_3d: bool,
    has_embedded: bool,
    can_have_bone_physics: bool,
    is_projectile: bool,
) -> Vec<PropTab> {
    if is_particle {
        // Un emisor solo ofrece transform, sus props y programación.
        return vec![PropTab::Transform, PropTab::Particles, PropTab::Scripting];
    }
    let mut list = vec![PropTab::Transform];
    if !is_collider && !is_execution_area {
        list.push(PropTab::Physics);
    }
    if !is_collider && !is_execution_area && (!is_3d || has_embedded) {
        list.push(PropTab::Animations);
    }
    if !is_collider {
        list.push(PropTab::Scripting);
    }
    if is_3d && can_have_bone_physics {
        list.push(PropTab::Bones);
    }
    if is_projectile && !is_multi {
        list.push(PropTab::Projectile);
    }
    if is_3d && !is_collider && !is_multi {
        list.push(PropTab::Tooltips);
    }
    list
}

/// Vista activa válida: la actual si sigue en la lista, si no la primera.
fn resolve_active_tab(list: &[PropTab], active: PropTab) -> PropTab {
    if list.contains(&active) {
        active
    } else {
        list.first().copied().unwrap_or(PropTab::Transform)
    }
}

fn tabs(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
    models: &[AssetEntry],
    tooltips: &[Value],
    sidebar: &mut crate::editor::ui::sidebar_left::SidebarLeftState,
    tooltip_modal_open: bool,
) {
    let is_3d = state.is_3d;
    let has_embedded = state
        .entity
        .as_ref()
        .is_some_and(|e| e.animations.iter().any(|a| a.embedded_in_model));
    let is_multi = state.multi_ids.len() > 1;

    let tabs = visible_views(
        state.particle_draft.is_some(),
        state.is_collider,
        state.is_execution_area,
        is_multi,
        is_3d,
        has_embedded,
        state.can_have_bone_physics,
        state.is_projectile,
    );
    state.active_tab = resolve_active_tab(&tabs, state.active_tab);

    let labels: Vec<String> = tabs
        .iter()
        .map(|tab| match tab {
            PropTab::Transform => t(locale, "Transformations"),
            PropTab::Particles => t(locale, "Particles"),
            PropTab::Physics => t(locale, "Physics"),
            PropTab::Animations => t(locale, "Animations"),
            PropTab::Scripting => t(locale, "Program entity"),
            PropTab::Bones => t(locale, "Bones"),
            PropTab::Projectile => t(locale, "Projectile"),
            PropTab::Tooltips => t(locale, "Interaction tooltips"),
        })
        .collect();
    // El Select no necesita el ancho de la fila de pestañas: la ventana se
    // dimensiona para el contenido más ancho de las vistas, Transform (los
    // grupos de eje en fila: 4 celdas con el cuaternión 2D, 3 en el resto),
    // sin que ninguna vista quede bajo el mínimo usable. Mismo +80 de antes
    // (márgenes del frame y barra de scroll); `modal_window` además aplica
    // su base de 360 px como suelo.
    let axis_count = if !is_3d && state.particle_draft.is_none() {
        4
    } else {
        3
    };
    let axis_cell_min =
        widgets::AXIS_NUMBER_LABEL_WIDTH + widgets::NUMBER_INPUT_STEPPER_WIDTH + 52.0;
    let transform_width = axis_count as f32 * axis_cell_min + (axis_count - 1) as f32 * 4.0;
    let font = FontId::proportional(13.5);
    let select_width = labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(label.clone(), font.clone(), theme::TEXT)
                .size()
                .x
                + 48.0
        })
        .fold(0.0f32, f32::max);
    state.content_width = transform_width.max(select_width) + 80.0;

    // El Select es la vista editable de `state.active_tab` (misma lista
    // condicional de arriba, con su fallback ya aplicado).
    let mut selected_index = tabs
        .iter()
        .position(|tab| *tab == state.active_tab)
        .unwrap_or(0);
    if widgets::select_index(
        ui,
        "entity_props_view_select",
        ui.available_width(),
        &labels,
        &mut selected_index,
    ) {
        state.active_tab = tabs[selected_index];
    }
    ui.add_space(10.0);

    match state.active_tab {
        PropTab::Transform => transform_tab(ui, state, locale, commands),
        PropTab::Particles => particles_tab(ui, state, locale, commands),
        PropTab::Physics => physics(ui, state, locale, commands),
        PropTab::Animations => animations_tab(ui, state, locale, commands, models, is_3d),
        PropTab::Scripting => scripting_tab(ui, state, locale, commands),
        PropTab::Bones => bones_tab(ui, state, locale, commands),
        PropTab::Projectile => projectile_tab(ui, state, locale, commands, is_3d),
        PropTab::Tooltips => tooltips_tab(
            ui,
            state,
            locale,
            commands,
            tooltips,
            sidebar,
            tooltip_modal_open,
        ),
    }
}

/// Pestaña condicional del inspector cuando el seleccionado es un emisor de
/// partículas. Reutiliza los mismos campos por material que la modal de emisores.
fn particles_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let Some(mut draft) = state.particle_draft.clone() else {
        return;
    };
    let material = crate::editor::ui::sidebar_right::particles::MATERIAL_OPTIONS
        .iter()
        .find(|(wire, _, _)| *wire == draft.material)
        .map(|option| tr(locale, option.2))
        .unwrap_or_else(|| draft.material);
    section_label(ui, material);
    ui.add_space(6.0);
    particle_properties_fields(ui, locale, &mut draft);

    ui.add_space(18.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::modal_button(
                ui,
                icons::CHECK,
                &t(locale, "Apply"),
                widgets::ModalButtonStyle::Primary,
                ui.available_width(),
                true,
            ) {
                commands.push(emitter_command_for(&draft));
                state.particle_applied = true;
                state.particle_draft = Some(draft);
            } else {
                state.particle_draft = Some(draft);
            }
        });
    });
}

fn transform_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let id = state
        .entity
        .as_ref()
        .map(|e| e.id)
        .or_else(|| state.particle_draft.as_ref().map(|d| d.id))
        .unwrap_or(0);
    let is_particle = state.particle_draft.is_some();
    let is_editor_camera = state.is_editor_camera && state.is_3d;
    let is_2d = !state.is_3d;
    let is_play_character =
        state.is_player && !state.is_collider && !state.is_execution_area && !is_2d;

    section_label(ui, &t(locale, "Position"));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        let w = axis_width(ui, 3);
        if is_particle {
            // La posición del emisor vive en su propia fila: al editarla se
            // reenvía el comando de upsert del emisor con la nueva posición.
            let mut row = state.particle_draft.clone().expect("is_particle");
            let mut changed = false;
            for (axis, draft) in row.position.iter_mut().enumerate() {
                let (label, color) = axis_text(axis);
                let value = draft.synced_value();
                let salt = format!("entity_props_particle_pos_{axis}");
                ui.allocate_ui_with_layout(
                    Vec2::new(w, 26.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if let Some(value) = widgets::axis_number_input(
                            ui,
                            w,
                            label,
                            color,
                            &mut draft.text,
                            value,
                            POSITION_MIN,
                            POSITION_MAX,
                            POSITION_STEP,
                            &salt,
                        ) {
                            draft.force(value);
                            changed = true;
                        }
                    },
                );
            }
            if changed {
                commands.push(emitter_command_for(&row));
                state.particle_applied = true;
            }
            state.particle_draft = Some(row);
        } else {
            for (axis, draft_value) in state.pos_draft.iter_mut().enumerate() {
                let (label, color) = axis_text(axis);
                let value = state
                    .entity
                    .as_ref()
                    .map(|e| e.position[axis])
                    .unwrap_or_else(|| parse_f32(draft_value).unwrap_or(0.0));
                let salt = format!("entity_props_pos_{axis}");
                ui.allocate_ui_with_layout(
                    Vec2::new(w, 26.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let mut draft = draft_value.clone();
                        if let Some(value) = widgets::axis_number_input(
                            ui,
                            w,
                            label,
                            color,
                            &mut draft,
                            value,
                            POSITION_MIN,
                            POSITION_MAX,
                            POSITION_STEP,
                            &salt,
                        ) {
                            commands.push(json!({
                                "cmd": "set_transform", "id": id,
                                "position_axis": { "axis": axis, "value": value }
                            }));
                        }
                        *draft_value = draft;
                    },
                );
            }
        }
    });
    ui.add_space(8.0);

    // Los emisores no tienen rotación: se omite por completo en partículas.
    if !is_editor_camera && !is_particle {
        if is_2d {
            section_label(ui, &t(locale, "Rotation (quaternion)"));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                let w = axis_width(ui, 4);
                for axis in 0..4 {
                    let (label, color) = axis_text(axis);
                    let value = state
                        .entity
                        .as_ref()
                        .map(|e| e.rotation[axis])
                        .unwrap_or_else(|| parse_f32(&state.rot_draft[axis]).unwrap_or(0.0));
                    let salt = format!("entity_props_rot_quat_{axis}");
                    ui.allocate_ui_with_layout(Vec2::new(w, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let mut draft = state.rot_draft[axis].clone();
                        if let Some(value) = widgets::axis_number_input(
                            ui, w, label, color, &mut draft, value, QUAT_MIN, QUAT_MAX, QUAT_STEP, &salt,
                        ) {
                            let mut drafts = state.rot_draft.clone();
                            drafts[axis] = format_number(value);
                            let values: Option<Vec<f32>> = drafts.iter().map(|v| parse_f32(v)).collect();
                            if let Some(values) = values
                                && !is_particle
                            {
                                commands.push(json!({ "cmd": "set_transform", "id": id, "rotation": values }));
                            }
                        }
                        state.rot_draft[axis] = draft;
                    });
                }
            });
        } else {
            section_label(ui, &t(locale, "Rotation (degrees)"));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                let w = axis_width(ui, 3);
                for axis in 0..3 {
                    let (label, color) = axis_text(axis);
                    let value = state.rot_focus_deg[axis];
                    let salt = format!("entity_props_rot_deg_{axis}");
                    ui.allocate_ui_with_layout(Vec2::new(w, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let mut draft = state.rot_draft[axis].clone();
                        if let Some(value) = widgets::axis_number_input(
                            ui,
                            w,
                            label,
                            color,
                            &mut draft,
                            value,
                            ROTATION_DEGREES_MIN,
                            ROTATION_DEGREES_MAX,
                            ROTATION_DEGREES_STEP,
                            &salt,
                        ) {
                            let rounded = value.round();
                            let base = state.rot_focus_deg[axis];
                            let delta = shortest_delta(base, rounded);
                            if delta.abs() > 1e-6 {
                                if !is_particle {
                                    if is_play_character {
                                        commands.push(json!({
                                            "cmd": "set_transform", "id": id,
                                            "body_rotation_only": true,
                                            "rotation_euler_delta": { "axis": axis, "degrees": delta }
                                        }));
                                    } else {
                                        let mut degrees = state.rot_focus_deg;
                                        degrees[axis] = rounded;
                                        commands.push(json!({
                                            "cmd": "set_transform", "id": id, "rotation_euler_degrees": degrees
                                        }));
                                    }
                                }
                                state.rot_focus_deg[axis] = rounded;
                            }
                        }
                        state.rot_draft[axis] = draft;
                    });
                }
            });
        }
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            section_label(ui, &t(locale, "Scale"));
            let lock_tip = if state.lock_proportions {
                t(locale, "Lock proportions")
            } else {
                t(locale, "Keep proportions")
            };
            // Solo el candado: ghost del catálogo (sin borde ni texto), caja
            // de 30 px estable para que la fila no salte al alternar.
            if widgets::icon_action_with_glyph_size(
                ui,
                scale_lock_icon(state.lock_proportions),
                SCALE_LOCK_BUTTON_SIZE,
                SCALE_LOCK_ICON_GLYPH,
                theme::INFO,
                &lock_tip,
            ) {
                state.lock_proportions = !state.lock_proportions;
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            let w = axis_width(ui, 3);
            for axis in 0..3 {
                let (label, color) = axis_text(axis);
                let value = state
                    .entity
                    .as_ref()
                    .map(|e| e.scale[axis])
                    .unwrap_or_else(|| parse_f32(&state.scl_draft[axis]).unwrap_or(0.0));
                let salt = format!("entity_props_scl_{axis}");
                ui.allocate_ui_with_layout(Vec2::new(w, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let mut draft = state.scl_draft[axis].clone();
                    if let Some(value) = widgets::axis_number_input(
                        ui,
                        w,
                        label,
                        color,
                        &mut draft,
                        value,
                        SCALE_MIN,
                        SCALE_MAX,
                        SCALE_STEP,
                        &salt,
                    ) {
                        if is_particle {
                            // El emisor no tiene transform: su «escala» es el tamaño
                            // de sus partículas. Uniforme en los tres ejes.
                            for axis_draft in state.scl_draft.iter_mut() {
                                *axis_draft = format_number(value);
                            }
                            if let Some(row) = state.particle_draft.as_mut() {
                                row.size.force(value);
                                commands.push(emitter_command_for(row));
                                state.particle_applied = true;
                            }
                        } else if state.lock_proportions {
                            let prev = state
                                .scl_draft
                                .iter()
                                .filter_map(|d| parse_f32(d))
                                .collect::<Vec<_>>();
                            if prev.len() == 3 {
                                let old = prev[axis];
                                if old.abs() > 1e-6 {
                                    let ratio = value / old;
                                    for (j, previous) in prev.iter().enumerate().take(3) {
                                        state.scl_draft[j] = format!("{:.3}", previous * ratio);
                                    }
                                }
                            }
                            let values: Option<Vec<f32>> =
                                state.scl_draft.iter().map(|d| parse_f32(d)).collect();
                            if let Some(values) = values {
                                commands
                                    .push(json!({ "cmd": "set_transform", "id": id, "scale": values }));
                            }
                        } else {
                            commands.push(json!({
                                "cmd": "set_transform", "id": id,
                                "scale_axis": { "axis": axis, "value": value }
                            }));
                        }
                    }
                    state.scl_draft[axis] = draft;
                });
            }
        });
    }
}

fn shortest_delta(prev: f32, next: f32) -> f32 {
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
/// aceptan `play_animation` y los scripts. Sin nombre (legada), `None` y el
/// botón de copiar va deshabilitado (nunca se copia vacío en silencio).
fn animation_copy_text(name: &str) -> Option<String> {
    let trimmed = name.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Alto de los botones de acción de la fila de animación (solo icono):
/// 30 → 26 px (recorte moderado de padding vertical; sigue siendo el alto
/// mínimo de objetivo táctil/clic).
const ANIMATION_ROW_BUTTON: f32 = 26.0;
/// Glifo de los iconos de la fila: va a la par del nombre (~12 px), no a la
/// caja de 26 px (a `size * 0.78` salía a ~23 px y se veía sobredimensionado).
const ANIMATION_ROW_ICON_GLYPH: f32 = 15.0;
/// Hueco entre elementos de la fila de animación.
const ANIMATION_ROW_GAP: f32 = 6.0;
/// Relleno del frame de la fila: horizontal intacto (6 px por lado);
/// vertical reducido de 6 → 4 px por lado (la fila tenía demasiado aire
/// vertical arriba/abajo del nombre y los iconos).
const ANIMATION_ROW_PAD_X: i8 = 6;
const ANIMATION_ROW_PAD_Y: i8 = 4;
/// Espacio entre filas de la lista: 4 → 3 px (mismo recorte moderado).
const ANIMATION_ROW_SPACING: f32 = 3.0;
/// Ancho del check solo-cajita de root-motion (caja 16 + hueco 6, sin texto).
const ANIMATION_ROW_CHECK_WIDTH: f32 = 22.0;
/// Alto máximo visible de la lista de animaciones: la modal no sigue
/// creciendo con el número de clips; dentro scrollea.
const ANIMATION_LIST_MAX_HEIGHT: f32 = 300.0;

/// Ancho del nombre en una fila: el disponible menos la reserva COMPLETA del
/// grupo de acciones alineado a la derecha (de izquierda a derecha visual:
/// check si aplica, enviar si el modelo es personaje, copiar, play/stop y,
/// en 2D, editar/papelera, más sus huecos: un hueco por transición
/// nombre→grupo y entre acciones). El nombre es lo único que se encoge;
/// ningún elemento puede salirse del recto interior del frame.
fn animation_row_name_width(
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
fn source_model_is_character(models: &[AssetEntry], current_model_path: Option<&str>) -> bool {
    let Some(path) = current_model_path.filter(|path| !path.trim().is_empty()) else {
        return false;
    };
    super::animation_send_modal::find_model_entry(models, &[path])
        .is_some_and(super::animation_send_modal::model_entry_is_character)
}

/// Clave durable del modelo origen para `set_retarget_source`: el
/// `model_id` de la entrada de biblioteca si existe; si no, la referencia
/// del meta (ruta), que el motor resuelve igual que al spawnear.
fn source_model_key(models: &[AssetEntry], current_model_path: Option<&str>) -> Option<String> {
    let path = current_model_path.filter(|path| !path.trim().is_empty())?;
    let by_id = super::animation_send_modal::find_model_entry(models, &[path])
        .and_then(|entry| entry.model_id.clone())
        .filter(|id| !id.is_empty());
    by_id.or_else(|| Some(path.to_string()))
}

fn animations_tab(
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
            open_nested("createAnimation", state, commands);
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
                let playing = state.playing_animation_name.as_deref() == Some(anim.name.as_str());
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
                        let copy_text = animation_copy_text(&anim.name);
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
                                open_nested("editAnimation", state, commands);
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
                                    state.playing_animation_name = None;
                                } else {
                                    if state.playing_animation_name.is_some() {
                                        commands.push(json!({ "cmd": "stop_animation", "id": id }));
                                    }
                                    commands.push(json!({
                            "cmd": "play_animation", "id": id, "name": anim.name, "loop": anim.loop_
                        }));
                                    state.playing_animation_name = Some(anim.name.clone());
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
                                            clip_name: anim.name.clone(),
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
                                        "name": anim.name.clone(),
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

fn scripting_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);
    ui.add_space(4.0);
    let label = format!("{} {}", icons::NETWORK, t(locale, "Entity logic (nodes)"));
    if outline_button(
        ui,
        "",
        &label,
        theme::INFO,
        true,
        Some(ui.available_width()),
    ) {
        open_nested("visualScripting", state, commands);
    }
    ui.add_space(6.0);
    let label = format!("{} {}", icons::FILE_CODE, t(locale, "New script (Rhai)"));
    if outline_button(
        ui,
        "",
        &label,
        theme::WARNING,
        true,
        Some(ui.available_width()),
    ) {
        open_nested("scriptEditor", state, commands);
    }
    ui.add_space(8.0);

    if state.scripts.is_empty() {
        ui.label(muted(&t(locale, "No scripts attached."), 12.0));
        return;
    }
    for script in state.scripts.clone() {
        let frame = egui::Frame::new()
            .fill(theme::ACCORDION_BG)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(egui::CornerRadius::same(5))
            .inner_margin(egui::Margin::same(6));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(icons::FILE_CODE)
                        .size(14.0)
                        .color(theme::WARNING),
                );
                let name = ui
                    .label(body(&script.name, 12.0))
                    .on_hover_text(&script.source);
                let _ = name;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        icons::TRASH,
                        theme::DANGER,
                        &t(locale, "Remove script"),
                        true,
                    ) {
                        state.confirm = Some(crate::editor::entity_properties::ConfirmDialog {
                            title: t(locale, "Confirm action"),
                            message: format!(
                                "{} {}?",
                                t(locale, "Delete script confirm"),
                                script.name
                            ),
                            confirm_label: t(locale, "Yes, delete"),
                            action: ConfirmAction::DeleteScript(script.name.clone()),
                        });
                    }
                    if icon_button(
                        ui,
                        icons::PENCIL,
                        theme::INFO,
                        &t(locale, "Edit script"),
                        true,
                    ) {
                        state.nested = Some(NativeNested::ScriptEditor {
                            name: script.name.clone(),
                            source: script.source.clone(),
                        });
                    }
                });
            });
        });
        ui.add_space(4.0);
    }
    let _ = id;
}

fn bones_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);
    ui.add_space(4.0);
    if outline_button(
        ui,
        icons::CROSSHAIR,
        &t(locale, "Select bone"),
        theme::INFO,
        true,
        Some(ui.available_width()),
    ) {
        commands
            .push(json!({ "cmd": "set_bone_physics_pick_mode", "entity_id": id, "active": true }));
    }
    ui.add_space(6.0);
    ui.label(muted(
        &t(
            locale,
            "Click a bone in the viewport to assign bone physics.",
        ),
        12.0,
    ));
}

fn tooltip_def_id(definition: &Value) -> Option<&str> {
    definition.get("id").and_then(Value::as_str)
}

/// Propietario grabado en la definición (`owner_entity_id`); `None` = legado
/// (sin propietario: definiciones demo o anteriores a este modelo).
fn tooltip_owner_id(definition: &Value) -> Option<u64> {
    definition.get("owner_entity_id").and_then(Value::as_u64)
}

/// Definiciones que ESTA entidad lista como suyas: las de su propiedad más
/// la asignada legada sin propietario (adoptarla la pasa a su propiedad). El
/// runtime del motor solo admite un tooltip activo por entidad (el de su
/// `tooltip_id`), así que la «lista» vive en el editor y el check marca cuál.
fn own_tooltip_ids(tooltips: &[Value], entity_id: u64, assigned: Option<&str>) -> Vec<String> {
    tooltips
        .iter()
        .filter_map(|definition| {
            let id = tooltip_def_id(definition)?;
            let owner = tooltip_owner_id(definition);
            (owner == Some(entity_id) || (owner.is_none() && assigned == Some(id)))
                .then(|| id.to_string())
        })
        .collect()
}

/// La gestión (botón crear + lista) solo existe con la entidad interactuable.
fn tooltip_management_visible(enabled: bool) -> bool {
    enabled
}

/// Asignación tras alternar el check de una fila: marcada = esa es la activa;
/// desmarcada = la entidad queda interactuable sin tooltip asignado.
fn assignment_after_check(checked: bool, id: &str) -> Option<String> {
    checked.then(|| id.to_string())
}

/// La asignación vigente apunta fuera de la lista propia (borrada o de otro
/// propietario): hay que limpiarla con su commit, sin ids colgantes.
fn assignment_is_stale(assigned: Option<&str>, own_ids: &[String]) -> bool {
    assigned.is_some_and(|id| !own_ids.iter().any(|own| own == id))
}

fn tooltip_exists(tooltips: &[Value], id: &str) -> bool {
    tooltips.iter().any(|def| tooltip_def_id(def) == Some(id))
}

fn tooltips_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
    tooltips: &[Value],
    sidebar: &mut crate::editor::ui::sidebar_left::SidebarLeftState,
    tooltip_modal_open: bool,
) {
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);

    // Alta recién guardada en la ventana nativa coexistente: al aparecer la
    // definición queda asignada a esta entidad (y activada) con su commit.
    // Si la ventana se cerró sin guardar, el pendiente se descarta.
    if let Some(pending) = state.tooltip_create_pending.clone() {
        if tooltip_exists(tooltips, &pending) {
            state.tooltip_create_pending = None;
            state.interaction_enabled_draft = true;
            state.interaction_tooltip_id_draft = Some(pending);
            commit_interaction(state, id, commands);
        } else if !tooltip_modal_open {
            state.tooltip_create_pending = None;
        }
    }

    // Asignación fuera de la lista propia (definición borrada o adoptada por
    // otra entidad): se limpia con su commit, sin dejar ids colgantes.
    let own_ids = own_tooltip_ids(tooltips, id, state.interaction_tooltip_id_draft.as_deref());
    if assignment_is_stale(state.interaction_tooltip_id_draft.as_deref(), &own_ids) {
        state.interaction_tooltip_id_draft = None;
        commit_interaction(state, id, commands);
    }

    let mut enabled = state.interaction_enabled_draft;
    if widgets::check_value(ui, &mut enabled, t(locale, "Interactable"), "").changed() {
        state.interaction_enabled_draft = enabled;
        commit_interaction(state, id, commands);
    }
    // Sin interactuable no hay gestión: ni botón ni lista.
    if !tooltip_management_visible(enabled) {
        return;
    }
    ui.add_space(8.0);

    // Alta de un tooltip propio: abre la ventana nativa coexistente del
    // editor (slot propio del host); esta ventana no se cierra ni se recrea.
    if outline_button(
        ui,
        icons::PLUS,
        &t(locale, "Create tooltip"),
        theme::SUCCESS,
        true,
        Some(ui.available_width()),
    ) {
        use crate::editor::ui::sidebar_left::TooltipDraft;
        // Mismo esquema de id que el guardado de la definición sin id: se
        // fija aquí para activar la nueva al volver del overlay.
        let new_id = format!(
            "tt_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or_default()
        );
        sidebar.tooltip_draft = TooltipDraft {
            id: new_id.clone(),
            owner_entity_id: Some(id),
            ..Default::default()
        };
        sidebar.tooltip_modal_open = true;
        state.tooltip_create_pending = Some(new_id);
    }
    // Sus tooltips (propios + asignada legada): fila del antiguo accordion
    // con check de activar (la única marcada es la activa), lápiz y papelera.
    // Recalcular tras el check: su asignación puede haber cambiado la lista.
    let own_ids = own_tooltip_ids(tooltips, id, state.interaction_tooltip_id_draft.as_deref());
    for tid in own_ids {
        let Some(definition) = tooltips
            .iter()
            .find(|tooltip| tooltip_def_id(tooltip) == Some(tid.as_str()))
        else {
            continue;
        };
        let name = definition
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Tooltip")
            .to_string();
        ui.add_space(6.0);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .corner_radius(4)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let name_width = (ui.available_width() - 72.0).max(0.0);
                    ui.add_sized(
                        [name_width, 18.0],
                        egui::Label::new(body(&name, 12.0)).truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if widgets::icon_action(
                            ui,
                            icons::TRASH,
                            18.0,
                            theme::DANGER,
                            &t(locale, "Delete tooltip"),
                        ) {
                            state.tooltip_delete_pending = Some(tid.clone());
                        }
                        if widgets::icon_action(
                            ui,
                            icons::PENCIL,
                            18.0,
                            theme::INFO,
                            &t(locale, "Edit tooltip"),
                        ) {
                            use crate::editor::ui::sidebar_left::TooltipDraft;
                            let mut draft = TooltipDraft::from_value(definition);
                            // Editar desde aquí adopta la definición (si era
                            // legada sin propietario, pasa a ser de esta entidad).
                            draft.owner_entity_id = Some(id);
                            sidebar.tooltip_draft = draft;
                            sidebar.tooltip_modal_open = true;
                        }
                        let mut active =
                            state.interaction_tooltip_id_draft.as_deref() == Some(tid.as_str());
                        if widgets::check_value(ui, &mut active, "", "").changed() {
                            state.interaction_tooltip_id_draft =
                                assignment_after_check(active, &tid);
                            commit_interaction(state, id, commands);
                        }
                    });
                });
            });
    }
}

/// Ancho del overlay de confirmación de borrado de tooltip.
const TOOLTIP_DELETE_WIDTH: f32 = 360.0;

/// Confirmación de borrado de un tooltip propio, en overlay (patrón local de
/// confirmación de la ventana). Al confirmar sale del registro + sync, y si
/// era el activo de esta entidad su asignación se limpia con su commit.
fn tooltip_delete_overlay(ctx: &egui::Context, app: &mut EditorApp, commands: &mut Vec<Value>) {
    let Some(definition_id) = app.entity_properties.tooltip_delete_pending.clone() else {
        return;
    };
    let locale = app.cli.locale;
    let entity_id = app
        .entity_properties
        .entity
        .as_ref()
        .map(|entity| entity.id)
        .unwrap_or(0);
    let name = app
        .project_state
        .interaction_tooltips
        .iter()
        .find(|tooltip| tooltip_def_id(tooltip) == Some(definition_id.as_str()))
        .and_then(|tooltip| tooltip.get("name").and_then(Value::as_str))
        .unwrap_or("Tooltip")
        .to_string();
    let mut confirm = false;
    let mut cancel = false;
    let modal = egui::Modal::new(egui::Id::new("entity_props_tooltip_delete"))
        .frame(
            egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                .fill(theme::PANEL_BG)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(TOOLTIP_DELETE_WIDTH);
            ui.horizontal_wrapped(|ui| {
                ui.label(body(
                    &t(locale, "Are you sure you want to delete the tooltip"),
                    13.0,
                ));
                ui.label(RichText::new(&name).size(13.0).strong().color(theme::TEXT));
            });
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::modal_button(
                        ui,
                        icons::TRASH,
                        &t(locale, "Delete"),
                        widgets::ModalButtonStyle::Danger,
                        110.0,
                        true,
                    ) {
                        confirm = true;
                    }
                    if widgets::modal_button(
                        ui,
                        icons::X,
                        &t(locale, "Cancel"),
                        widgets::ModalButtonStyle::Secondary,
                        100.0,
                        true,
                    ) {
                        cancel = true;
                    }
                });
            });
        });

    if modal.should_close() || cancel {
        app.entity_properties.tooltip_delete_pending = None;
        return;
    }
    if confirm {
        app.project_state
            .interaction_tooltips
            .retain(|item| tooltip_def_id(item) != Some(definition_id.as_str()));
        app.send_engine(crate::editor::ui::sidebar_left::sync_command(app));
        app.entity_properties.tooltip_delete_pending = None;
        app.push_log("[Tooltip] Eliminado", false);
        if app
            .entity_properties
            .interaction_tooltip_id_draft
            .as_deref()
            == Some(definition_id.as_str())
        {
            app.entity_properties.interaction_tooltip_id_draft = None;
            commit_interaction(&app.entity_properties, entity_id, commands);
        }
    }
}

fn commit_interaction(state: &EntityPropertiesState, id: u64, commands: &mut Vec<Value>) {
    commands.push(json!({
        "cmd": "set_interactable",
        "id": id,
        "enabled": state.interaction_enabled_draft,
        "tooltip_id": state.interaction_tooltip_id_draft,
    }));
}

/// Campo numérico de proyectil: etiqueta + stepper del catálogo a ancho
/// completo. Devuelve el valor confirmado (`Some`) como antes devolvía el
/// `lost_focus()` sobre el texto; el despacho sigue siendo
/// `commit_projectile` sobre los drafts `String` del estado.
fn projectile_number_field(
    ui: &mut egui::Ui,
    label: String,
    draft: &mut String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    id_salt: &str,
) -> Option<f32> {
    section_label(ui, &label);
    let committed = widgets::number_input_stepper_text(
        ui,
        ui.available_width(),
        draft,
        value,
        min,
        max,
        step,
        id_salt,
    );
    ui.add_space(4.0);
    committed
}

fn projectile_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
    is_3d: bool,
) {
    let id = state.entity.as_ref().map(|e| e.id).unwrap_or(0);
    let mut cfg = state.projectile_config.clone().unwrap_or_default();

    // Rangos derivados de `ProjectileConfig::clamped()` en el motor
    // (speed ≥ 0, lifetime ≥ 0.05, gravity ≥ 0, bounces ≤ 64, loss 0..1);
    // sin techo en el motor, techo generoso finito aquí.
    let speed_value = cfg.speed;
    if projectile_number_field(
        ui,
        t(locale, "Speed (m/s)"),
        &mut state.speed_draft,
        speed_value,
        0.0,
        1_000_000.0,
        1.0,
        "entity_props_projectile_speed",
    )
    .is_some()
    {
        commit_projectile(state, &mut cfg, id, commands, None);
    }
    let lifetime_value = cfg.lifetime_s;
    if projectile_number_field(
        ui,
        t(locale, "Lifetime (s)"),
        &mut state.lifetime_draft,
        lifetime_value,
        0.05,
        100_000.0,
        0.1,
        "entity_props_projectile_lifetime",
    )
    .is_some()
    {
        commit_projectile(state, &mut cfg, id, commands, None);
    }

    let mut affected = state.affected_by_gravity_draft;
    ui.horizontal(|ui| {
        if ui.checkbox(&mut affected, "").clicked() {
            state.affected_by_gravity_draft = affected;
            if affected && parse_f32(&state.gravity_draft).unwrap_or(0.0) <= 0.0 {
                state.gravity_draft = "1".to_string();
            }
            cfg = commit_projectile(state, &mut cfg, id, commands, Some(affected));
        }
        ui.label(body(&t(locale, "Affected by gravity"), 12.0));
    });
    state.affected_by_gravity_draft = affected;

    if affected {
        let gravity_value = cfg.gravity_scale;
        if projectile_number_field(
            ui,
            t(locale, "Gravity scale"),
            &mut state.gravity_draft,
            gravity_value,
            0.0,
            100_000.0,
            0.1,
            "entity_props_projectile_gravity",
        )
        .is_some()
        {
            commit_projectile(state, &mut cfg, id, commands, None);
        }
    }
    if is_3d {
        // El socket de morro es un nombre, no un número: campo de texto del
        // catálogo (mismo commit al perder foco que antes).
        section_label(ui, &t(locale, "Muzzle socket"));
        if widgets::text_field_sized(ui, ui.available_width(), &mut state.muzzle_draft, "")
            .lost_focus()
        {
            commit_projectile(state, &mut cfg, id, commands, None);
        }
        ui.add_space(4.0);
    }

    let mut align = state.align_draft;
    ui.horizontal(|ui| {
        if ui.checkbox(&mut align, "").clicked() {
            state.align_draft = align;
            cfg = commit_projectile(state, &mut cfg, id, commands, None);
        }
        ui.label(body(&t(locale, "Align to velocity"), 12.0));
    });
    state.align_draft = align;

    let hardness_value = cfg.hardness as f32;
    if projectile_number_field(
        ui,
        t(locale, "Hardness"),
        &mut state.projectile_hardness_draft,
        hardness_value,
        0.0,
        u32::MAX as f32,
        1.0,
        "entity_props_projectile_hardness",
    )
    .is_some()
    {
        commit_projectile(state, &mut cfg, id, commands, None);
    }
    let bounces_value = cfg.max_bounces as f32;
    if projectile_number_field(
        ui,
        t(locale, "Max bounces"),
        &mut state.max_bounces_draft,
        bounces_value,
        0.0,
        64.0,
        1.0,
        "entity_props_projectile_max_bounces",
    )
    .is_some()
    {
        commit_projectile(state, &mut cfg, id, commands, None);
    }
    let bounce_loss_value = cfg.bounce_speed_loss;
    if projectile_number_field(
        ui,
        t(locale, "Hit speed loss (0–1)"),
        &mut state.bounce_loss_draft,
        bounce_loss_value,
        0.0,
        1.0,
        0.1,
        "entity_props_projectile_bounce_loss",
    )
    .is_some()
    {
        commit_projectile(state, &mut cfg, id, commands, None);
    }

    ui.add_space(8.0);
    let label = if is_3d {
        t(locale, "Test fire (forward -Z)")
    } else {
        t(locale, "Test fire (forward +X)")
    };
    if outline_button(
        ui,
        "",
        &label,
        theme::OUTLINE_SECONDARY,
        true,
        Some(ui.available_width()),
    ) {
        commit_projectile(state, &mut cfg, id, commands, None);
        let dir = if is_3d {
            [0.0, 0.0, -1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        commands.push(json!({
            "cmd": "fire_projectile", "template_id": id,
            "dir_x": dir[0], "dir_y": dir[1], "dir_z": dir[2]
        }));
    }
    ui.add_space(6.0);
    ui.label(muted(
        &t(locale, "Editor or Play. Origin: muzzle socket on from_id / attached weapon. Hits despawn + projectile_hit."),
        12.0,
    ));
}

/// Actualiza la configuración desde los drafts y envía el comando completo.
fn commit_projectile(
    state: &EntityPropertiesState,
    cfg: &mut ProjectileCfg,
    id: u64,
    commands: &mut Vec<Value>,
    override_affected: Option<bool>,
) -> ProjectileCfg {
    cfg.speed = parse_f32(&state.speed_draft).unwrap_or(cfg.speed);
    cfg.lifetime_s = parse_f32(&state.lifetime_draft).unwrap_or(cfg.lifetime_s);
    cfg.affected_by_gravity = override_affected.unwrap_or(state.affected_by_gravity_draft);
    cfg.gravity_scale = parse_f32(&state.gravity_draft).unwrap_or(cfg.gravity_scale);
    cfg.align_to_velocity = state.align_draft;
    cfg.muzzle_socket = state.muzzle_draft.trim().to_string();
    if cfg.muzzle_socket.is_empty() {
        cfg.muzzle_socket = "muzzle".to_string();
    }
    cfg.max_bounces = state
        .max_bounces_draft
        .trim()
        .parse::<u32>()
        .unwrap_or(cfg.max_bounces);
    cfg.bounce_speed_loss = parse_f32(&state.bounce_loss_draft).unwrap_or(cfg.bounce_speed_loss);
    cfg.hardness = state
        .projectile_hardness_draft
        .trim()
        .parse::<u32>()
        .unwrap_or(cfg.hardness);

    commands.push(json!({
        "cmd": "set_projectile_config",
        "id": id,
        "speed": cfg.speed,
        "lifetime_s": cfg.lifetime_s,
        "affected_by_gravity": cfg.affected_by_gravity,
        "gravity_scale": cfg.gravity_scale,
        "align_to_velocity": cfg.align_to_velocity,
        "muzzle_socket": cfg.muzzle_socket,
        "max_bounces": cfg.max_bounces,
        "bounce_speed_loss": cfg.bounce_speed_loss,
        "hardness": cfg.hardness,
    }));
    cfg.clone()
}

/// Abre un submodal nativo desde la pestaña correspondiente.
fn open_nested(kind: &str, state: &mut EntityPropertiesState, _commands: &mut Vec<Value>) {
    state.nested = Some(match kind {
        "scriptEditor" => NativeNested::ScriptEditor {
            name: String::new(),
            source: DEFAULT_ENTITY_SCRIPT.to_string(),
        },
        "createAnimation" => NativeNested::Animation {
            index: None,
            name: String::new(),
            sprite: String::new(),
            fps: 12,
            loop_: true,
            columns: 4,
            rows: 1,
        },
        "editAnimation" => {
            let (index, name, fps, loop_, columns) = state
                .entity
                .as_ref()
                .and_then(|entity| {
                    entity
                        .animations
                        .iter()
                        .enumerate()
                        .find(|(_, animation)| !animation.embedded_in_model)
                        .map(|(index, animation)| {
                            (
                                index,
                                animation.name.clone(),
                                animation.frame_count.max(1) as u32 * 4,
                                animation.loop_,
                                4u32,
                            )
                        })
                })
                .unwrap_or((0, String::new(), 12, true, 4));
            NativeNested::Animation {
                index: Some(index),
                name,
                sprite: String::new(),
                fps,
                loop_,
                columns,
                rows: 1,
            }
        }
        "visualScripting" => NativeNested::VisualScript,
        _ => return,
    });
}

const DEFAULT_ENTITY_SCRIPT: &str = "\
// Script de entidad — se ejecuta cada frame sobre la entidad seleccionada\n\
// API: engine.log(msg), entity.x / entity.y\n\
\n\
fn on_keep(entity) {\n\
    // Tu lógica aquí\n\
}\n";

/// Submodales nativos: editor Rhai, editor de animación y editor de nodos.
fn nested_dialog(
    ctx: &egui::Context,
    app: &mut EditorApp,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let Some(nested) = app.entity_properties.nested.clone() else {
        return;
    };

    // El editor de nodos es una ventana nativa aparte: solo hay que configurarla.
    if let NativeNested::VisualScript = nested {
        let id = app
            .entity_properties
            .entity
            .as_ref()
            .map(|entity| entity.id);
        let name = app
            .entity_properties
            .entity
            .as_ref()
            .map(|entity| entity.name.clone())
            .unwrap_or_default();
        app.visual_script.open = true;
        app.visual_script.context = crate::editor::visual_script::GraphContext::Entity;
        app.visual_script.entity_id = id;
        app.visual_script.entity_name = name;
        app.visual_script.scene_id = None;
        app.visual_script.loaded = false;
        app.visual_script.error = None;
        app.entity_properties.nested = None;
        return;
    }

    let (modal_id, title) = match &nested {
        NativeNested::ScriptEditor { name, .. } => (
            "entity_props_script_editor",
            if name.is_empty() {
                t(locale, "New script (Rhai)")
            } else {
                format!("{}: {name}", t(locale, "Edit script"))
            },
        ),
        NativeNested::Animation { index, .. } => (
            "entity_props_animation_editor",
            if index.is_some() {
                t(locale, "Edit animation")
            } else {
                t(locale, "New animation")
            },
        ),
        NativeNested::VisualScript => unreachable!(),
    };

    let mut save = false;
    let mut cancel = false;
    let syntax = rhai_syntax();
    let sprites: Vec<(String, String)> = app
        .assets
        .sprites
        .iter()
        .map(|sprite| (sprite.path.clone(), sprite.name.clone()))
        .collect();

    let modal = egui::Modal::new(egui::Id::new(modal_id))
        .frame(
            egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                .fill(theme::PANEL_BG)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(body(&title, 14.0));
            ui.add_space(8.0);
            match &mut app.entity_properties.nested {
                Some(NativeNested::ScriptEditor { name, source }) => {
                    ui.add(
                        egui::TextEdit::singleline(name)
                            .desired_width(f32::INFINITY)
                            .hint_text(t(locale, "Script name")),
                    );
                    ui.add_space(6.0);
                    CodeEditor::default()
                        .id_source("entity_props_rhai")
                        .with_rows(16)
                        .with_fontsize(13.0)
                        .with_theme(RAI_THEME)
                        .with_numlines(true)
                        .desired_width(ui.available_width())
                        .show(ui, source, &syntax);
                    save = !name.trim().is_empty();
                }
                Some(NativeNested::Animation {
                    name,
                    sprite,
                    fps,
                    loop_,
                    columns,
                    rows,
                    ..
                }) => {
                    egui::ComboBox::from_id_salt("entity_props_anim_sprite")
                        .selected_text(
                            sprites
                                .iter()
                                .find(|(path, _)| path == sprite)
                                .map(|(_, name)| name.clone())
                                .unwrap_or_else(|| sprite.clone()),
                        )
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for (path, label) in &sprites {
                                ui.selectable_value(sprite, path.clone(), label);
                            }
                        });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(muted(&t(locale, "Name"), 12.0));
                        ui.add(egui::TextEdit::singleline(name).desired_width(180.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label(muted(&t(locale, "FPS"), 12.0));
                        u32_number_stepper(
                            ui,
                            ANIMATION_STEPPER_WIDTH,
                            fps,
                            1.0,
                            60.0,
                            "entity_props_anim_fps",
                        );
                        ui.toggle_value(loop_, t(locale, "Loop"));
                    });
                    ui.horizontal(|ui| {
                        ui.label(muted(&t(locale, "Columns"), 12.0));
                        u32_number_stepper(
                            ui,
                            ANIMATION_STEPPER_WIDTH,
                            columns,
                            1.0,
                            32.0,
                            "entity_props_anim_columns",
                        );
                        ui.label(muted(&t(locale, "Rows"), 12.0));
                        u32_number_stepper(
                            ui,
                            ANIMATION_STEPPER_WIDTH,
                            rows,
                            1.0,
                            32.0,
                            "entity_props_anim_rows",
                        );
                    });
                    save = !name.trim().is_empty() && !sprite.is_empty();
                }
                _ => {}
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::modal_button(
                        ui,
                        icons::FLOPPY_DISK,
                        &t(locale, "Save"),
                        widgets::ModalButtonStyle::Primary,
                        100.0,
                        save,
                    ) {
                        save = true;
                    }
                    ui.add_space(6.0);
                    if widgets::modal_button(
                        ui,
                        icons::X,
                        &t(locale, "Cancel"),
                        widgets::ModalButtonStyle::Secondary,
                        100.0,
                        true,
                    ) {
                        cancel = true;
                    }
                });
            });
        });

    if modal.should_close() {
        cancel = true;
    }
    if cancel {
        app.entity_properties.nested = None;
        return;
    }
    if !save {
        return;
    }

    match nested {
        NativeNested::ScriptEditor { name, source } => {
            if let Some(entity) = app.entity_properties.entity.clone() {
                let key = entity.id.to_string();
                let mut scripts: Vec<Value> = app
                    .project_state
                    .entity_meta
                    .get(&key)
                    .and_then(|meta| meta.get("scripts"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if let Some(existing) = scripts
                    .iter_mut()
                    .find(|script| script.get("name").and_then(Value::as_str) == Some(name.trim()))
                {
                    existing["source"] = json!(source);
                } else {
                    scripts.push(json!({ "name": name.trim(), "source": source }));
                }
                // Las entidades creadas en la sesión aún no tienen meta: si no
                // se inserta, el script no queda en el editor y el blueprint
                // convertido no puede heredarlo.
                let kind = if app.entity_properties.is_character {
                    "character"
                } else if app.entity_properties.is_environment {
                    "scenario"
                } else {
                    "model"
                };
                let path = app
                    .entity_properties
                    .current_model_path
                    .clone()
                    .unwrap_or_default();
                let meta = app.project_state.entity_meta.entry(key).or_insert_with(|| {
                    json!({
                        "kind": kind,
                        "path": path,
                        "name": entity.name,
                    })
                });
                meta["scripts"] = json!(scripts);
                app.send_engine(json!({
                    "cmd": "load_script",
                    "id": entity.id,
                    "path": name.trim(),
                    "source": source,
                }));
            }
        }
        NativeNested::Animation {
            name,
            sprite,
            fps,
            loop_,
            columns,
            rows,
            ..
        } => {
            if let Some(entity) = app.entity_properties.entity.clone() {
                let cell_w = 64u32;
                let cell_h = 64u32;
                let frames: Vec<Value> = (0..columns.saturating_mul(rows))
                    .map(|index| {
                        json!({
                            "path": sprite,
                            "src_x": (index % columns) * cell_w,
                            "src_y": (index / columns) * cell_h,
                            "src_w": cell_w,
                            "src_h": cell_h,
                        })
                    })
                    .collect();
                commands.push(json!({
                    "cmd": "set_animation",
                    "id": entity.id,
                    "name": name.trim(),
                    "frames": frames,
                    "fps": fps,
                    "loop_": loop_,
                    "flip_horizontal": false,
                    "audio_path": Value::Null,
                    "logical_w": columns * cell_w,
                    "logical_h": rows * cell_h,
                    "scripts": [],
                    "is_cancelable": true,
                }));
            }
        }
        NativeNested::VisualScript => {}
    }
    app.entity_properties.nested = None;
}

fn confirm_dialog(
    ctx: &egui::Context,
    app: &mut EditorApp,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let Some(dialog) = app.entity_properties.confirm.clone() else {
        return;
    };
    let mut close = false;
    let mut confirmed = false;
    egui::Window::new(&dialog.title)
        .id(egui::Id::new("entity_properties_confirm"))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_min_width(280.0);
            ui.label(body(&dialog.message, 13.0));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cancel = t(locale, "Cancel");
                    let confirm = dialog.confirm_label.clone();
                    if outline_button(ui, "", &confirm, theme::DANGER, true, None) {
                        confirmed = true;
                    }
                    if outline_button(ui, "", &cancel, theme::OUTLINE_SECONDARY, true, None) {
                        close = true;
                    }
                });
            });
        });
    if confirmed {
        match dialog.action {
            ConfirmAction::RemoveEntity(id) => {
                commands.push(json!({ "cmd": "remove_entity", "id": id }));
            }
            ConfirmAction::RemoveMultiple(ids) => {
                for id in ids {
                    commands.push(json!({ "cmd": "remove_entity", "id": id }));
                }
            }
            ConfirmAction::DeleteAnimation(index) => {
                if let Some(anim) = app
                    .entity_properties
                    .entity()
                    .and_then(|e| e.animations.get(index))
                {
                    let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
                    commands.push(json!({ "cmd": "stop_animation", "id": id }));
                    commands.push(json!({
                        "cmd": "remove_animation", "id": id, "name": anim.name.clone()
                    }));
                }
            }
            ConfirmAction::DeleteScript(name) => {
                let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
                let remaining: Vec<Value> = app
                    .entity_properties
                    .scripts
                    .iter()
                    .filter(|s| s.name != name)
                    .map(|s| json!({ "name": s.name, "source": s.source }))
                    .collect();
                if remaining.is_empty() {
                    commands.push(json!({ "cmd": "unload_script", "id": id }));
                } else {
                    commands.push(json!({ "cmd": "unload_script", "id": id }));
                    for script in &remaining {
                        commands.push(json!({
                            "cmd": "load_script", "id": id,
                            "path": script["name"], "source": script["source"]
                        }));
                    }
                }
                if let Some(meta) = app.project_state.entity_meta.get_mut(&id.to_string()) {
                    meta["scripts"] = json!(remaining);
                }
            }
            ConfirmAction::RemoveRetargetClip {
                entity_id,
                clip_name,
                source_model_id,
            } => {
                commands.push(crate::editor::retarget::remove_command(
                    entity_id,
                    &source_model_id,
                    Some(&clip_name),
                ));
            }
            ConfirmAction::RemoveAllRetarget => {
                let id = app.entity_properties.entity().map(|e| e.id).unwrap_or(0);
                let source = app
                    .project_state
                    .entity_meta_for(id)
                    .and_then(|meta| {
                        meta.get("retarget_source_model_id")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| {
                                crate::editor::retarget::entries(meta)
                                    .first()
                                    .map(|entry| entry.source_model_id.clone())
                            })
                    })
                    .unwrap_or_default();
                commands.push(crate::editor::retarget::remove_command(id, &source, None));
            }
        }
    }
    if confirmed || close {
        app.entity_properties.confirm = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(path: &str, name: &str, category: Option<&str>, scene_id: Option<u32>) -> AssetEntry {
        AssetEntry {
            name: name.to_string(),
            path: path.to_string(),
            model_id: None,
            asset: None,
            category: category.map(str::to_string),
            state: Some("ready".to_string()),
            scene_id,
        }
    }

    fn model_with_state(path: &str, name: &str, category: Option<&str>, state: &str) -> AssetEntry {
        let mut entry = model(path, name, category, None);
        entry.state = Some(state.to_string());
        entry
    }

    fn paths(picker: &crate::editor::entity_properties::ModelPicker) -> Vec<&str> {
        picker.choices.iter().map(|c| c.path.as_str()).collect()
    }

    #[test]
    fn replacing_player_model_lists_only_character_models() {
        let models = vec![
            model("model_hero", "Hero", Some("character"), None),
            model("model_rock", "Rock", Some("object"), None),
            model("model_old", "Legacy", None, None),
        ];

        let for_player = model_picker_for(&models, 1, "character", "");
        assert_eq!(paths(&for_player), ["model_hero"]);
        assert_eq!(for_player.selected, None);

        let for_object = model_picker_for(&models, 1, "object", "");
        assert_eq!(paths(&for_object), ["model_old", "model_rock"]);
    }

    #[test]
    fn current_model_is_excluded_and_shown_above_the_select() {
        let models = vec![
            model("model_hero", "Hero", Some("character"), None),
            model("model_other", "Other", Some("character"), Some(7)),
            model("model_old_hero", "Old Hero", Some("character"), None),
        ];

        let picker = model_picker_for(&models, 1, "character", "model_old_hero");
        // El actual se excluye y se muestra arriba; el de otra escena se oculta.
        assert_eq!(paths(&picker), ["model_hero"]);
        assert_eq!(picker.current_label, "Old Hero");
        assert_eq!(picker.selected, None);
    }

    #[test]
    fn weapons_and_projectiles_only_list_their_own_category() {
        let models = vec![
            model("model_sword", "Sword", Some("weapon"), None),
            model("model_bullet", "Bullet", Some("projectile"), None),
            model("model_hero", "Hero", Some("character"), None),
        ];

        let weapon = model_picker_for(&models, 1, "weapon", "");
        assert_eq!(paths(&weapon), ["model_sword"]);
        let projectile = model_picker_for(&models, 1, "projectile", "");
        assert_eq!(paths(&projectile), ["model_bullet"]);
    }

    #[test]
    fn animals_and_creatures_only_list_their_own_category() {
        let models = vec![
            model("model_wolf", "Wolf", Some("animal"), None),
            model("model_dragon", "Dragon", Some("creature"), None),
            model("model_hero", "Hero", Some("character"), None),
        ];

        let animal = model_picker_for(&models, 1, "animal", "");
        assert_eq!(paths(&animal), ["model_wolf"]);
        let creature = model_picker_for(&models, 1, "creature", "");
        assert_eq!(paths(&creature), ["model_dragon"]);
    }

    #[test]
    fn loading_models_are_listed_with_their_state() {
        let models = vec![
            model("model_hero", "Hero", Some("character"), None),
            model_with_state("model_loading", "Loading", Some("character"), "importing"),
            model_with_state("model_failed", "Failed", Some("character"), "failed"),
        ];

        let picker = model_picker_for(&models, 1, "character", "");
        // Siguen en la lista (el combo los pinta con spinner / deshabilitados).
        assert_eq!(
            paths(&picker),
            ["model_failed", "model_hero", "model_loading"]
        );
        let states: Vec<&str> = picker
            .choices
            .iter()
            .map(|choice| choice.state.as_str())
            .collect();
        assert_eq!(states, ["failed", "ready", "importing"]);
    }

    #[test]
    fn baking_tiers_selection_survives_the_next_frame() {
        let models = vec![
            model("model_hero", "Hero", Some("character"), None),
            model_with_state("model_rock", "Rock", Some("character"), "baking_tiers"),
        ];

        // Frame del clic: la opción está habilitada y queda seleccionada.
        let mut picker = model_picker_for(&models, 1, "character", "model_hero");
        let rock = picker
            .choices
            .iter()
            .find(|choice| choice.path == "model_rock")
            .expect("el modelo en baking_tiers debe estar en el combo");
        assert!(choice_is_selectable(rock));
        picker.selected = Some("model_rock".to_string());

        // Frame siguiente: la lista se reconstruye y la selección se conserva.
        let mut next = model_picker_for(&models, 1, "character", "model_hero");
        carry_selection(&mut next, picker.selected.as_deref());
        assert_eq!(next.selected.as_deref(), Some("model_rock"));
    }

    #[test]
    fn tooltips_view_only_for_3d_non_collider_single_selection() {
        // (is_particle, is_collider, is_execution_area, is_multi, is_3d,
        // has_embedded, can_have_bone_physics, is_projectile)
        let base = visible_views(false, false, false, false, true, false, false, false);
        assert!(base.contains(&PropTab::Tooltips), "3D normal: {base:?}");

        let collider = visible_views(false, true, false, false, true, false, false, false);
        assert!(
            !collider.contains(&PropTab::Tooltips),
            "collider: {collider:?}"
        );

        let multi = visible_views(false, false, false, true, true, false, false, false);
        assert!(!multi.contains(&PropTab::Tooltips), "multi: {multi:?}");

        let flat_2d = visible_views(false, false, false, false, false, false, false, false);
        assert!(!flat_2d.contains(&PropTab::Tooltips), "2D: {flat_2d:?}");

        let particle = visible_views(true, false, false, false, true, false, false, false);
        assert_eq!(
            particle,
            vec![PropTab::Transform, PropTab::Particles, PropTab::Scripting]
        );
    }

    #[test]
    fn active_tab_falls_back_when_it_leaves_the_visible_list() {
        // La entidad cambia (p. ej. de 3D normal a collider): la vista
        // Tooltips desaparece y la activa cae a la primera de la lista.
        let collider_views = visible_views(false, true, false, false, true, false, false, false);
        assert_eq!(
            resolve_active_tab(&collider_views, PropTab::Tooltips),
            PropTab::Transform
        );
        // Si sigue visible, se conserva tal cual.
        let normal_views = visible_views(false, false, false, false, true, false, false, false);
        assert_eq!(
            resolve_active_tab(&normal_views, PropTab::Tooltips),
            PropTab::Tooltips
        );
        assert_eq!(
            resolve_active_tab(&[], PropTab::Tooltips),
            PropTab::Transform
        );
    }

    fn tooltip_def(id: &str, owner: Option<u64>) -> Value {
        let mut def = json!({ "id": id, "name": id });
        if let Some(owner) = owner {
            def["owner_entity_id"] = json!(owner);
        }
        def
    }

    #[test]
    fn own_tooltips_are_own_plus_assigned_legacy() {
        let defs = vec![
            tooltip_def("mine", Some(7)),
            tooltip_def("theirs", Some(9)),
            tooltip_def("demo_move", None),
            tooltip_def("orphan_legacy", None),
        ];
        // Entidad 7 con la demo legada asignada: ve la suya y la legada
        // asignada, ni la ajena ni la legada sin asignar.
        assert_eq!(
            own_tooltip_ids(&defs, 7, Some("demo_move")),
            vec!["mine".to_string(), "demo_move".to_string()]
        );
        // La misma legada asignada no aparece en otra entidad.
        assert_eq!(own_tooltip_ids(&defs, 9, None), vec!["theirs".to_string()]);
        // Una definición recién creada con owner aparece en su entidad.
        assert!(own_tooltip_ids(&defs, 7, None).contains(&"mine".to_string()));
    }

    #[test]
    fn tooltip_check_is_radio_and_stale_assignment_is_cleared() {
        // Marcar B la activa; desmarcarla deja la entidad sin asignado.
        assert_eq!(assignment_after_check(true, "b"), Some("b".to_string()));
        assert_eq!(assignment_after_check(false, "b"), None);
        // Borrar la activa: fuera de la lista propia → limpieza pendiente.
        let own = vec!["a".to_string()];
        assert!(assignment_is_stale(Some("b"), &own));
        // Borrar otra no toca la asignación vigente.
        assert!(!assignment_is_stale(Some("a"), &own));
        assert!(!assignment_is_stale(None, &own));
    }

    #[test]
    fn tooltip_management_only_when_interactable() {
        assert!(!tooltip_management_visible(false));
        assert!(tooltip_management_visible(true));
        // Recién marcada y sin tooltips: la lista propia queda vacía (solo
        // se pinta el botón de crear, nada más).
        assert!(own_tooltip_ids(&[], 7, None).is_empty());
    }

    #[test]
    fn animation_row_name_width_reserves_every_action() {
        // 3D con check: copiar 26 + play 26 + check 22 + 3 huecos de 6 = 92.
        assert_eq!(
            animation_row_name_width(300.0, true, false, false, true),
            208.0
        );
        // 3D sin check (no embebida): 52 + 2 huecos = 64.
        assert_eq!(
            animation_row_name_width(300.0, false, false, false, true),
            236.0
        );
        // 2D: copiar+play+editar+papelera = 104 + 4 huecos = 128.
        assert_eq!(
            animation_row_name_width(300.0, false, false, false, false),
            172.0
        );
        // Estrecho: el nombre es lo único que se encoge (a 0, sin negativo).
        assert_eq!(
            animation_row_name_width(50.0, true, false, false, true),
            0.0
        );
        // Con botón de envío (personaje): 26 más y un hueco más que con check.
        assert_eq!(
            animation_row_name_width(300.0, true, true, false, true),
            176.0
        );
        // Con botón de quitar transferencia: 26 más y un hueco más.
        assert_eq!(
            animation_row_name_width(300.0, true, false, true, true),
            176.0
        );
        assert_eq!(
            animation_row_name_width(300.0, true, true, true, true),
            144.0
        );
    }

    #[test]
    fn source_model_gate_only_opens_for_character_models() {
        let character = AssetEntry {
            name: "Hero".to_string(),
            path: "C:/models/hero.glb".to_string(),
            model_id: Some("model_hero".to_string()),
            asset: None,
            category: Some("character".to_string()),
            state: Some("ready".to_string()),
            scene_id: None,
        };
        let object = AssetEntry {
            name: "Rock".to_string(),
            path: "C:/models/rock.glb".to_string(),
            model_id: Some("model_object".to_string()),
            asset: None,
            category: Some("object".to_string()),
            state: Some("ready".to_string()),
            scene_id: None,
        };
        let models = vec![character, object];
        // Por model_id y por ruta fuente: personaje sí, objeto no.
        assert!(source_model_is_character(&models, Some("model_hero")));
        assert!(source_model_is_character(
            &models,
            Some("C:/models/hero.glb")
        ));
        assert!(!source_model_is_character(&models, Some("model_object")));
        // Sin ruta o sin entrada en la biblioteca: sin botón.
        assert!(!source_model_is_character(&models, None));
        assert!(!source_model_is_character(&models, Some("missing.glb")));
        assert_eq!(
            source_model_key(&models, Some("C:/models/hero.glb")).as_deref(),
            Some("model_hero")
        );
    }

    #[test]
    fn animation_row_icon_glyph_matches_row_text_size() {
        // La caja clicable es de 26 px; el glifo va a la par del nombre
        // (~12 px), lejos de los ~23 px de `size * 0.78` a caja de 30.
        assert!((14.0..=16.0).contains(&ANIMATION_ROW_ICON_GLYPH));
        assert_eq!(ANIMATION_ROW_BUTTON, 26.0);
    }

    /// Arnés headless de la lista con 20 clips: el nombre nace pegado al
    /// borde izquierdo interior del frame, ninguna acción sale del recto de
    /// la ventana y la lista se acota a su tope con scroll interno (el alto
    /// consumido no crece con el número de clips).
    #[test]
    fn animation_rows_fit_on_the_left_with_bounded_list_height() {
        use crate::editor::entity_properties::{PropAnimation, PropEntity};

        let ctx = egui::Context::default();
        rai_engine_ui::theme::apply(&ctx);
        let mut state = EntityPropertiesState::default();
        state.is_3d = true;
        state.entity = Some(PropEntity {
            id: 7,
            name: "Prueba".to_string(),
            position: [0.0; 3],
            rotation: [0.0; 4],
            scale: [1.0; 3],
            physics_enabled: false,
            physics_type: "static".to_string(),
            animations: (0..20)
                .map(|i| PropAnimation {
                    name: format!("Clip número {i} con un nombre bastante largo"),
                    loop_: true,
                    embedded_in_model: true,
                    ..Default::default()
                })
                .collect(),
        });
        state.playing_animation_name =
            Some("Clip número 1 con un nombre bastante largo".to_string());
        let locale = crate::editor::cli::Locale::parse("es");
        let mut commands: Vec<Value> = Vec::new();

        let mut first_name_rect: Option<egui::Rect> = None;
        let mut max_text_right = 0.0f32;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(440.0, 800.0),
                )),
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        animations_tab(ui, &mut state, locale, &mut commands, &[], true);
                    });
            });
            // Recto de cada texto pintado (pos + rect de la galley).
            fn collect_text_shapes(
                shapes: &[egui::epaint::ClippedShape],
                out: &mut Vec<(egui::Rect, String)>,
            ) {
                fn collect_shape(shape: &egui::Shape, out: &mut Vec<(egui::Rect, String)>) {
                    match shape {
                        egui::Shape::Text(text_shape) => {
                            let text: String =
                                text_shape.galley.rows.iter().map(|r| r.text()).collect();
                            let rect = egui::Rect::from_min_size(
                                text_shape.pos,
                                text_shape.galley.rect.size(),
                            );
                            out.push((rect, text));
                        }
                        egui::Shape::Vec(inner) => {
                            for inner_shape in inner {
                                collect_shape(inner_shape, out);
                            }
                        }
                        _ => {}
                    }
                }
                for clipped in shapes {
                    collect_shape(&clipped.shape, out);
                }
            }
            let mut texts = Vec::new();
            collect_text_shapes(&output.shapes, &mut texts);
            first_name_rect = texts
                .iter()
                .find(|(_, text)| text.contains("Clip número 0"))
                .map(|(rect, _)| *rect);
            max_text_right = texts
                .iter()
                .map(|(rect, _)| rect.max.x)
                .fold(0.0f32, f32::max);
            // Filas cuyo nombre cae dentro del viewport acotado (tope 300):
            // el contenido total son 20 clips, pero solo caben unas pocas en
            // pantalla — el resto scrollea dentro en vez de hacer crecer la
            // ventana (el cursor del panel raíz es infinito en el arnés, por
            // eso se mide por las shapes visibles).
            let visible_clips = texts
                .iter()
                .filter(|(rect, text)| {
                    text.contains("Clip número") && rect.min.y < ANIMATION_LIST_MAX_HEIGHT
                })
                .count();
            let total_clips = texts
                .iter()
                .filter(|(_, text)| text.contains("Clip número"))
                .count();
            println!("clips visibles={visible_clips} totales={total_clips}");
            output.drop_without_applying_deltas();
            // El ScrollArea solo pinta las filas del viewport (total ==
            // visibles): con 20 clips y tope de 300 solo caben unas pocas.
            assert!(
                (5..=8).contains(&visible_clips),
                "viewport no acotado a {ANIMATION_LIST_MAX_HEIGHT}px: visibles={visible_clips}"
            );
        }
        println!("nombre[0] rect={first_name_rect:?} max_text_right={max_text_right:?}");
        // (a) El nombre empieza pegado al borde izquierdo interior del frame.
        let name_rect = first_name_rect.expect("texto del primer clip pintado");
        assert!(
            name_rect.min.x < 24.0,
            "el nombre no está a la izquierda: {name_rect:?}"
        );
        // (b) Nada de lo pintado se sale de la ventana (440).
        assert!(
            max_text_right <= 440.0,
            "hay texto fuera de la ventana: max_x={max_text_right}"
        );
    }

    /// Regresión: con nombres cortos la fila de animación ocupaba solo el
    /// ancho del texto (egui encoge el `Frame` a su contenido); debe ocupar
    /// todo el ancho disponible, como el header de la sección. Además el
    /// grupo de acciones va a la derecha (check, copiar, play) con el alto
    /// de fila reducido (caja 26 + relleno vertical 4 por lado).
    #[test]
    fn animation_rows_span_full_width_with_short_names() {
        use crate::editor::entity_properties::{PropAnimation, PropEntity};

        let ctx = egui::Context::default();
        rai_engine_ui::theme::apply(&ctx);
        let mut state = EntityPropertiesState::default();
        state.is_3d = true;
        state.entity = Some(PropEntity {
            id: 7,
            name: "Prueba".to_string(),
            position: [0.0; 3],
            rotation: [0.0; 4],
            scale: [1.0; 3],
            physics_enabled: false,
            physics_type: "static".to_string(),
            animations: ["Idle", "Walk"]
                .iter()
                .map(|name| PropAnimation {
                    name: (*name).to_string(),
                    loop_: true,
                    embedded_in_model: true,
                    root_motion: true,
                    ..Default::default()
                })
                .collect(),
        });
        let locale = crate::editor::cli::Locale::parse("es");
        let mut commands: Vec<Value> = Vec::new();

        let mut row_rects = Vec::new();
        let mut texts: Vec<(egui::Rect, String)> = Vec::new();
        let mut check_rects: Vec<egui::Rect> = Vec::new();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(440.0, 800.0),
                )),
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        animations_tab(ui, &mut state, locale, &mut commands, &[], true);
                    });
            });
            fn collect_row_rects(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<egui::Rect>) {
                fn collect(shape: &egui::Shape, out: &mut Vec<egui::Rect>) {
                    match shape {
                        egui::Shape::Rect(rect_shape) if rect_shape.fill == theme::ACCORDION_BG => {
                            out.push(rect_shape.rect);
                        }
                        egui::Shape::Vec(inner) => {
                            for inner_shape in inner {
                                collect(inner_shape, out);
                            }
                        }
                        _ => {}
                    }
                }
                for clipped in shapes {
                    collect(&clipped.shape, out);
                }
            }
            row_rects.clear();
            collect_row_rects(&output.shapes, &mut row_rects);
            // Glifos de copiar/play (texto centrado en su caja de botón) y
            // caja del check (azul: root_motion=true en estas filas).
            fn collect_actions(
                shapes: &[egui::epaint::ClippedShape],
                out_texts: &mut Vec<(egui::Rect, String)>,
                out_checks: &mut Vec<egui::Rect>,
            ) {
                fn collect(
                    shape: &egui::Shape,
                    out_texts: &mut Vec<(egui::Rect, String)>,
                    out_checks: &mut Vec<egui::Rect>,
                ) {
                    match shape {
                        egui::Shape::Text(text_shape) => {
                            let text: String =
                                text_shape.galley.rows.iter().map(|r| r.text()).collect();
                            let rect = egui::Rect::from_min_size(
                                text_shape.pos,
                                text_shape.galley.rect.size(),
                            );
                            out_texts.push((rect, text));
                        }
                        egui::Shape::Rect(rect_shape) if rect_shape.fill == theme::CONTROL_BLUE => {
                            out_checks.push(rect_shape.rect);
                        }
                        egui::Shape::Vec(inner) => {
                            for inner_shape in inner {
                                collect(inner_shape, out_texts, out_checks);
                            }
                        }
                        _ => {}
                    }
                }
                for clipped in shapes {
                    collect(&clipped.shape, out_texts, out_checks);
                }
            }
            texts.clear();
            check_rects.clear();
            collect_actions(&output.shapes, &mut texts, &mut check_rects);
            output.drop_without_applying_deltas();
        }
        row_rects.sort_by(|a, b| a.min.y.partial_cmp(&b.min.y).unwrap());
        assert_eq!(row_rects.len(), 2, "filas pintadas: {row_rects:?}");
        // Alto reducido: caja de 26 + relleno vertical del frame + borde
        // (1 px por lado; antes 30 + 12 + 2 = 44, ahora 36).
        let expected_height = ANIMATION_ROW_BUTTON + 2.0 * ANIMATION_ROW_PAD_Y as f32 + 2.0;
        for rect in &row_rects {
            assert!(
                rect.max.x >= 435.0,
                "la fila no ocupa el ancho completo (440): {rect:?}"
            );
            assert!(rect.min.x < 2.0, "la fila no empieza en el borde: {rect:?}");
            assert!(
                (rect.height() - expected_height).abs() <= 1.0,
                "alto de fila no reducido como se espera ({expected_height}): {rect:?}"
            );
        }
        // Grupo de acciones a la derecha: orden visual check < copiar < play
        // y el play pegado al borde interior derecho de la fila.
        for rect in &row_rects {
            let in_row = |r: &egui::Rect| r.center().y >= rect.min.y && r.center().y <= rect.max.y;
            let copy_rect = texts
                .iter()
                .find(|(r, text)| text == icons::COPY && in_row(r))
                .map(|(r, _)| *r)
                .expect("glifo de copiar pintado");
            let play_rect = texts
                .iter()
                .find(|(r, text)| text == icons::PLAY && in_row(r))
                .map(|(r, _)| *r)
                .expect("glifo de play pintado");
            let check_rect = *check_rects
                .iter()
                .find(|r| in_row(r))
                .expect("caja del check pintada");
            println!("fila {rect:?} check={check_rect:?} copy={copy_rect:?} play={play_rect:?}");
            assert!(
                check_rect.center().x < copy_rect.center().x,
                "el check no va primero del grupo: check={check_rect:?} copy={copy_rect:?}"
            );
            assert!(
                copy_rect.center().x < play_rect.center().x,
                "copiar no va antes que play: copy={copy_rect:?} play={play_rect:?}"
            );
            let play_right = play_rect.center().x + ANIMATION_ROW_BUTTON * 0.5;
            let inner_right = rect.max.x - ANIMATION_ROW_PAD_X as f32 - 1.0;
            assert!(
                (play_right - inner_right).abs() <= 2.5,
                "play no está pegado al borde interior derecho ({inner_right}): {rect:?}"
            );
        }
    }

    /// Filas 2D: sin check, el grupo visual es copiar, play, editar, papelera
    /// y la papelera queda pegada al borde interior derecho (en RTL se añade
    /// la primera).
    #[test]
    fn animation_rows_2d_keep_edit_and_trash_after_play() {
        use crate::editor::entity_properties::{PropAnimation, PropEntity};

        let ctx = egui::Context::default();
        rai_engine_ui::theme::apply(&ctx);
        let mut state = EntityPropertiesState::default();
        state.is_3d = false;
        state.entity = Some(PropEntity {
            id: 7,
            name: "Prueba".to_string(),
            position: [0.0; 3],
            rotation: [0.0; 4],
            scale: [1.0; 3],
            physics_enabled: false,
            physics_type: "static".to_string(),
            animations: ["Idle", "Walk"]
                .iter()
                .map(|name| PropAnimation {
                    name: (*name).to_string(),
                    loop_: true,
                    frame_count: 12,
                    ..Default::default()
                })
                .collect(),
        });
        let locale = crate::editor::cli::Locale::parse("es");
        let mut commands: Vec<Value> = Vec::new();

        let mut row_rects = Vec::new();
        let mut texts: Vec<(egui::Rect, String)> = Vec::new();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(440.0, 800.0),
                )),
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        animations_tab(ui, &mut state, locale, &mut commands, &[], false);
                    });
            });
            fn collect(
                shapes: &[egui::epaint::ClippedShape],
                rows: &mut Vec<egui::Rect>,
                out_texts: &mut Vec<(egui::Rect, String)>,
            ) {
                fn walk(
                    shape: &egui::Shape,
                    rows: &mut Vec<egui::Rect>,
                    out_texts: &mut Vec<(egui::Rect, String)>,
                ) {
                    match shape {
                        egui::Shape::Rect(rect_shape) if rect_shape.fill == theme::ACCORDION_BG => {
                            rows.push(rect_shape.rect);
                        }
                        egui::Shape::Text(text_shape) => {
                            let text: String =
                                text_shape.galley.rows.iter().map(|r| r.text()).collect();
                            let rect = egui::Rect::from_min_size(
                                text_shape.pos,
                                text_shape.galley.rect.size(),
                            );
                            out_texts.push((rect, text));
                        }
                        egui::Shape::Vec(inner) => {
                            for inner_shape in inner {
                                walk(inner_shape, rows, out_texts);
                            }
                        }
                        _ => {}
                    }
                }
                for clipped in shapes {
                    walk(&clipped.shape, rows, out_texts);
                }
            }
            row_rects.clear();
            texts.clear();
            collect(&output.shapes, &mut row_rects, &mut texts);
            output.drop_without_applying_deltas();
        }
        row_rects.sort_by(|a, b| a.min.y.partial_cmp(&b.min.y).unwrap());
        assert_eq!(row_rects.len(), 2, "filas pintadas: {row_rects:?}");
        for rect in &row_rects {
            let in_row = |r: &egui::Rect| r.center().y >= rect.min.y && r.center().y <= rect.max.y;
            let glyph = |icon: &str| {
                texts
                    .iter()
                    .find(|(r, text)| text == icon && in_row(r))
                    .map(|(r, _)| *r)
                    .expect("glifo pintado")
            };
            let copy_rect = glyph(icons::COPY);
            let play_rect = glyph(icons::PLAY);
            let edit_rect = glyph(icons::PENCIL);
            let trash_rect = glyph(icons::TRASH);
            println!(
                "fila2d {rect:?} copy={copy_rect:?} play={play_rect:?} edit={edit_rect:?} trash={trash_rect:?}"
            );
            assert!(copy_rect.center().x < play_rect.center().x, "copiar < play");
            assert!(play_rect.center().x < edit_rect.center().x, "play < editar");
            assert!(
                edit_rect.center().x < trash_rect.center().x,
                "editar < papelera"
            );
            let trash_right = trash_rect.center().x + ANIMATION_ROW_BUTTON * 0.5;
            let inner_right = rect.max.x - ANIMATION_ROW_PAD_X as f32 - 1.0;
            assert!(
                (trash_right - inner_right).abs() <= 2.5,
                "la papelera no está pegada al borde interior derecho ({inner_right}): {rect:?}"
            );
        }
    }

    #[test]
    fn animation_copy_text_uses_the_clip_name_or_disables() {
        // El identificador útil para comandos/scripts es el nombre del clip.
        assert_eq!(
            animation_copy_text("Armature|Walk"),
            Some("Armature|Walk".to_string())
        );
        assert_eq!(animation_copy_text("  Walk  "), Some("Walk".to_string()));
        // Sin nombre no hay nada que copiar: botón deshabilitado.
        assert_eq!(animation_copy_text(""), None);
        assert_eq!(animation_copy_text("   "), None);
    }

    #[test]
    fn scale_lock_icon_matches_the_locked_state() {
        // Cerrado por defecto (ver `lock_proportions_defaults_to_locked`): el
        // glifo inicial es el candado cerrado y al desbloquear pasa al abierto.
        assert_eq!(scale_lock_icon(true), icons::LOCK);
        assert_eq!(scale_lock_icon(false), icons::LOCK_OPEN);
        assert!(EntityPropertiesState::default().lock_proportions);
        assert_eq!(
            scale_lock_icon(EntityPropertiesState::default().lock_proportions),
            icons::LOCK
        );
    }

    #[test]
    fn convert_to_blueprint_button_uses_the_shared_blueprint_icon() {
        assert_eq!(CONVERT_BLUEPRINT_ICON, icons::BLUEPRINT);
        assert_ne!(CONVERT_BLUEPRINT_ICON, icons::SQUARE);
    }

    #[test]
    fn player_delete_button_is_visible_but_disabled_with_its_tip() {
        assert_eq!(
            player_delete_button(true),
            (false, "The player cannot be deleted")
        );
        assert_eq!(player_delete_button(false), (true, "Delete"));
    }

    #[test]
    fn selection_is_dropped_while_importing_or_failed() {
        for state in ["importing", "failed"] {
            let models = vec![
                model("model_hero", "Hero", Some("character"), None),
                model_with_state("model_rock", "Rock", Some("character"), state),
            ];
            let mut picker = model_picker_for(&models, 1, "character", "model_hero");
            picker.selected = Some("model_rock".to_string());
            carry_selection(&mut picker, Some("model_rock"));
            assert_eq!(picker.selected, None, "estado {state}");
        }
    }
}
