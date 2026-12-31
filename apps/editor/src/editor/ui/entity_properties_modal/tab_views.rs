use egui::{FontId, Vec2};
use egui_phosphor::regular as icons;
use rai_engine_3d::engine3d::config_3d::npc_ai::NpcBehavior;
use rai_engine_3d::engine3d::mesh::{MIN_GLASS_ALPHA, figure_glass_alpha};
use serde_json::{Value, json};

use crate::editor::assets::AssetEntry;
use crate::editor::cli::Locale;
use crate::editor::entity_properties::{EntityPropertiesState, PropTab};
use crate::editor::i18n::tr;
use crate::editor::shape_edges;
use crate::editor::theme;
use crate::editor::ui::number_draft::format_number;
use crate::editor::ui::sidebar_right::particles::emitter_command_for;

use super::super::particles_config_modal::particle_properties_fields;
use super::super::widgets;
use super::animations::{animations_tab, shortest_delta};
use super::common::*;
use super::projectile::projectile_tab;
use super::scripting_tooltips::{bones_tab, scripting_tab, tooltips_tab};
use super::texture_picker::{selected_material, texture_picker};

/// Width of the blend height field.
const BLEND_HEIGHT_WIDTH: f32 = 84.0;
/// Same limit as the engine.
const MAX_BLEND_HEIGHT: f32 = 2.0;
/// Transparency slider ceiling: glass never reaches zero alpha.
const MAX_GLASS_TRANSPARENCY_PERCENT: f32 = (1.0 - MIN_GLASS_ALPHA) * 100.0;
/// Smallest slider ceiling for edge rounding, so tiny figures stay editable.
const MIN_EDGE_RADIUS_MAX: f32 = 0.05;

pub(super) fn physics(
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
pub(super) fn visible_views(
    is_particle: bool,
    is_collider: bool,
    is_execution_area: bool,
    is_multi: bool,
    is_3d: bool,
    has_embedded: bool,
    can_have_bone_physics: bool,
    is_projectile: bool,
    is_editor_camera: bool,
    is_player: bool,
    is_shape: bool,
) -> Vec<PropTab> {
    if is_particle {
        // Un emisor solo ofrece transform, sus props y programación.
        return vec![PropTab::Transform, PropTab::Particles, PropTab::Scripting];
    }
    let mut list = vec![PropTab::Transform];
    if is_shape {
        list.push(PropTab::Shape);
    }
    if is_3d && !is_editor_camera && !is_player {
        list.push(PropTab::Npc);
    }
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
pub(super) fn resolve_active_tab(list: &[PropTab], active: PropTab) -> PropTab {
    if list.contains(&active) {
        active
    } else {
        list.first().copied().unwrap_or(PropTab::Transform)
    }
}

pub(super) fn tabs(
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

    let is_editor_camera = state.is_editor_camera && is_3d;
    let tabs = visible_views(
        state.particle_draft.is_some(),
        state.is_collider,
        state.is_execution_area,
        is_multi,
        is_3d,
        has_embedded,
        state.can_have_bone_physics,
        state.is_projectile,
        is_editor_camera,
        state.is_player,
        state.is_shape,
    );
    state.active_tab = resolve_active_tab(&tabs, state.active_tab);

    let labels: Vec<String> = tabs
        .iter()
        .map(|tab| match tab {
            PropTab::Transform => t(locale, "Transformations"),
            PropTab::Shape => t(locale, "Shape"),
            PropTab::Particles => t(locale, "Particles"),
            PropTab::Physics => t(locale, "Physics"),
            PropTab::Animations => t(locale, "Animations"),
            PropTab::Scripting => t(locale, "Program entity"),
            PropTab::Bones => t(locale, "Bones"),
            PropTab::Projectile => t(locale, "Projectile"),
            PropTab::Tooltips => t(locale, "Interaction tooltips"),
            PropTab::Npc => t(locale, "NPC (Non-Player Character)"),
        })
        .collect();
    // El Select no necesita el ancho de la fila de pestañas: la ventana se
    // dimensiona para el contenido más ancho de las vistas, Transform (los
    // grupos de eje en fila: 4 celdas con el cuaternión 2D, 3 en el resto),
    // sin que ninguna vista quede bajo el mínimo usable. El +80 cubre
    // márgenes del frame y barra de scroll; `modal_window` además aplica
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
        PropTab::Shape => shape_tab(ui, state, locale, commands),
        PropTab::Particles => particles_tab(ui, state, locale, commands),
        PropTab::Physics => {
            physics(ui, state, locale, commands);
            ground_blend_field(ui, state, locale, commands);
        }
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
        PropTab::Npc => npc_tab(ui, state, locale, commands),
    }
}

/// Pestaña condicional del inspector cuando el seleccionado es un emisor de
/// partículas. Reutiliza los mismos campos por material que la modal de emisores.
pub(super) fn particles_tab(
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

pub(super) fn transform_tab(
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

/// Ground blend of a generated model: switch and height in one row.
fn ground_blend_field(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let Some(current) = state.ground_blend else {
        return;
    };
    let Some(id) = state.entity.as_ref().map(|entity| entity.id) else {
        return;
    };
    let mut enabled = current > 0.0;
    let mut next = None;
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if super::super::components::check_value(
            ui,
            &mut enabled,
            t(locale, "Blend with ground"),
            &t(
                locale,
                "Blends the base of the model into the terrain under it",
            ),
        )
        .changed()
        {
            next = Some(if enabled {
                state.ground_blend_height
            } else {
                0.0
            });
        }
        if enabled {
            widgets::caption(ui, &t(locale, "Blend height (m)"));
            if let Some(height) = widgets::number_input_stepper_text(
                ui,
                BLEND_HEIGHT_WIDTH,
                &mut state.ground_blend_draft,
                current,
                0.05,
                MAX_BLEND_HEIGHT,
                0.05,
                "entity_ground_blend_height",
            ) {
                next = Some(height);
            }
        }
    });
    if let Some(height) = next {
        state.ground_blend = Some(height);
        if height > 0.0 {
            state.ground_blend_height = height;
            state.ground_blend_draft = format!("{height:.2}");
        }
        commands.push(json!({ "cmd": "set_ground_blend", "id": id, "height": height }));
    }
}

pub(super) fn npc_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let Some(id) = state.entity.as_ref().map(|entity| entity.id) else {
        return;
    };
    section_label(ui, &t(locale, "NPC"));
    ui.add_space(4.0);
    let mut is_npc = state.is_npc;
    if super::super::components::switch_value(
        ui,
        &mut is_npc,
        &t(locale, "Mark this entity as NPC"),
    ) {
        state.is_npc = is_npc;
        commands.push(json!({ "cmd": "set_entity_npc", "id": id, "is_npc": is_npc }));
    }
    if state.is_npc {
        npc_behavior(ui, state, id, locale, commands);
    }
}

fn npc_behavior(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    id: u64,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    const BEHAVIORS: [(NpcBehavior, &str); 3] = [
        (NpcBehavior::Idle, "Stand still"),
        (NpcBehavior::Patrol, "Patrol"),
        (NpcBehavior::Chase, "Chase the player"),
    ];
    let mut config = state.npc_ai;
    let width = ui.available_width();

    ui.add_space(10.0);
    section_label(ui, &t(locale, "Behavior"));
    ui.add_space(4.0);
    let labels: Vec<String> = BEHAVIORS.iter().map(|(_, key)| t(locale, key)).collect();
    let mut selected = BEHAVIORS
        .iter()
        .position(|(behavior, _)| *behavior == config.behavior)
        .unwrap_or(0);
    if widgets::select_index(ui, "entity_npc_behavior", width, &labels, &mut selected) {
        config.behavior = BEHAVIORS[selected].0;
    }

    let walks = config.behavior != NpcBehavior::Idle;
    let chases = config.behavior == NpcBehavior::Chase;
    let [speed, vision, patrol, damage] = &mut state.npc_drafts;
    for (shown, key, draft, value, max, step, salt) in [
        (
            walks,
            "Speed",
            speed,
            &mut config.speed,
            20.0,
            0.5,
            "npc_speed",
        ),
        (
            chases,
            "Vision range",
            vision,
            &mut config.vision_range,
            200.0,
            1.0,
            "npc_vision",
        ),
        (
            walks,
            "Patrol distance",
            patrol,
            &mut config.patrol_radius,
            100.0,
            0.5,
            "npc_patrol",
        ),
        (
            true,
            "Damage per hit",
            damage,
            &mut config.damage,
            10_000.0,
            5.0,
            "npc_damage",
        ),
    ] {
        if !shown {
            continue;
        }
        ui.add_space(4.0);
        ui.label(body(&t(locale, key), 11.0));
        if let Some(next) =
            widgets::number_input_stepper(ui, width, draft, *value, 0.0, max, step, salt)
        {
            *value = next;
        }
    }

    if config != state.npc_ai {
        state.npc_ai = config;
        commands.push(json!({ "cmd": "set_npc_ai", "id": id, "config": config }));
    }
}
pub(super) fn shape_tab(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    commands: &mut Vec<Value>,
) {
    let Some(id) = state.entity.as_ref().map(|e| e.id) else {
        return;
    };
    let Some(mut shape) = state.box_shape.clone() else {
        ui.label(body(&t(locale, "No shape data"), 12.0));
        return;
    };

    let mut changed = false;
    section_label(ui, &t(locale, "Shape"));
    ui.add_space(4.0);

    let shapes: [(&str, &str); 14] = [
        ("cube", "Cube"),
        ("cylinder", "Cylinder"),
        ("sphere", "Sphere"),
        ("ramp", "Ramp"),
        ("stairs", "Stairs"),
        ("cone", "Cone"),
        ("pyramid", "Pyramid"),
        ("triangular_prism", "Triangular prism"),
        ("hexagonal_prism", "Hexagonal prism"),
        ("capsule", "Capsule"),
        ("hemisphere", "Hemisphere"),
        ("torus", "Torus"),
        ("tube", "Tube"),
        ("arch", "Arch"),
    ];
    let labels: Vec<String> = shapes.iter().map(|(_, key)| t(locale, key)).collect();
    let mut selected = shapes
        .iter()
        .position(|(k, _)| *k == shape.shape.as_str())
        .unwrap_or(0);
    if widgets::select_index(
        ui,
        "entity_shape_kind",
        ui.available_width(),
        &labels,
        &mut selected,
    ) {
        shape.shape = shapes[selected].0.to_string();
        changed = true;
    }

    ui.add_space(10.0);
    section_label(ui, &t(locale, "Size"));
    ui.add_space(4.0);
    let w = ui.available_width();
    ui.label(body(&t(locale, "Width"), 11.0));
    if let Some(v) = widgets::number_input_stepper(
        ui,
        w,
        &mut state.shape_drafts[0],
        shape.width,
        0.05,
        9999.0,
        0.1,
        "prop_shape_w",
    ) {
        shape.width = v.max(0.05);
        changed = true;
    }
    ui.add_space(4.0);
    ui.label(body(&t(locale, "Height"), 11.0));
    if let Some(v) = widgets::number_input_stepper(
        ui,
        w,
        &mut state.shape_drafts[1],
        shape.height,
        0.05,
        9999.0,
        0.1,
        "prop_shape_h",
    ) {
        shape.height = v.max(0.05);
        changed = true;
    }
    ui.add_space(4.0);
    ui.label(body(&t(locale, "Depth"), 11.0));
    if let Some(v) = widgets::number_input_stepper(
        ui,
        w,
        &mut state.shape_drafts[2],
        shape.depth,
        0.05,
        9999.0,
        0.1,
        "prop_shape_d",
    ) {
        shape.depth = v.max(0.05);
        changed = true;
    }

    if shape.shape == "cube" {
        edge_rounding_section(ui, state, locale, id, commands);
    }

    ui.add_space(10.0);
    section_label(ui, &t(locale, "Color"));
    ui.add_space(4.0);
    let mut color = shape.color;
    if widgets::color_edit_button_rgba(ui, &mut color) {
        color[3] = figure_glass_alpha(color[3]);
        shape.color = color;
        changed = true;
    }

    ui.add_space(10.0);
    section_label(ui, &t(locale, "Glass"));
    ui.add_space(4.0);
    let mut transparency = ((1.0 - figure_glass_alpha(shape.color[3])) * 100.0)
        .clamp(0.0, MAX_GLASS_TRANSPARENCY_PERCENT);
    widgets::caption(
        ui,
        &format!("{}: {:.0}%", t(locale, "Transparency"), transparency),
    );
    ui.add_space(4.0);
    if widgets::range_slider(
        ui,
        &mut transparency,
        0.0,
        MAX_GLASS_TRANSPARENCY_PERCENT,
        1.0,
        theme::ACCENT,
    ) {
        shape.color[3] = (1.0 - transparency / 100.0).clamp(MIN_GLASS_ALPHA, 1.0);
        changed = true;
    }

    ui.add_space(10.0);
    section_label(ui, &t(locale, "Texture library"));
    ui.add_space(4.0);
    if texture_picker(ui, locale, &mut shape, &state.user_textures) {
        // The steppers must show the new tiling.
        state.shape_drafts[3] = Default::default();
        state.shape_drafts[4] = Default::default();
        changed = true;
    }

    ui.add_space(10.0);
    section_label(ui, &t(locale, "Texture image (optional)"));
    ui.add_space(4.0);
    let tex_label = match selected_material(shape.texture_path.as_deref()) {
        Some(material) => t(locale, &material.name).to_string(),
        None => shape
            .texture_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .and_then(|p| p.rsplit(['/', '\\']).next())
            .unwrap_or(&t(locale, "Choose image"))
            .to_string(),
    };
    if widgets::wide_button_click_sized(
        ui,
        w,
        icons::IMAGE,
        &tex_label,
        &t(locale, "Choose image"),
        theme::ACCENT,
    ) && let Some(path) = rfd::FileDialog::new()
        .add_filter(
            crate::editor::i18n::tr(locale, "Image"),
            &["png", "jpg", "jpeg", "webp"],
        )
        .pick_file()
    {
        let chosen = path.to_string_lossy().to_string();
        shape.texture_path = Some(chosen);
        changed = true;
    }
    if shape
        .texture_path
        .as_deref()
        .is_some_and(|p| !p.trim().is_empty())
    {
        ui.add_space(4.0);
        if widgets::wide_button_click_sized(
            ui,
            w,
            icons::X,
            &t(locale, "Remove"),
            &t(locale, "Remove"),
            theme::DANGER,
        ) {
            shape.texture_path = None;
            changed = true;
        }
    }

    ui.add_space(10.0);
    section_label(ui, &t(locale, "Tiling"));
    ui.add_space(4.0);
    ui.label(body("U", 11.0));
    if let Some(v) = widgets::number_input_stepper(
        ui,
        w,
        &mut state.shape_drafts[3],
        shape.texture_repeat[0],
        0.01,
        999.0,
        0.1,
        "prop_shape_ru",
    ) {
        shape.texture_repeat[0] = v.max(0.01);
        changed = true;
    }
    ui.add_space(4.0);
    ui.label(body("V", 11.0));
    if let Some(v) = widgets::number_input_stepper(
        ui,
        w,
        &mut state.shape_drafts[4],
        shape.texture_repeat[1],
        0.01,
        999.0,
        0.1,
        "prop_shape_rv",
    ) {
        shape.texture_repeat[1] = v.max(0.01);
        changed = true;
    }

    if shape.shape == "stairs" {
        ui.add_space(10.0);
        section_label(ui, &t(locale, "Steps"));
        ui.add_space(4.0);
        if let Some(v) = widgets::number_input_stepper(
            ui,
            w,
            &mut state.shape_drafts[5],
            shape.steps as f32,
            1.0,
            64.0,
            1.0,
            "prop_shape_steps",
        ) {
            shape.steps = (v.round() as u32).clamp(1, 64);
            changed = true;
        }
    }

    ui.add_space(10.0);
    section_label(ui, &t(locale, "Collision"));
    ui.add_space(4.0);
    let mut collision = shape.collision;
    if widgets::switch_value(ui, &mut collision, &t(locale, "Collision")) {
        shape.collision = collision;
        changed = true;
    }

    if changed {
        state.box_shape = Some(shape.clone());
        if let Ok(mut shape_value) = serde_json::to_value(&shape) {
            if shape.shape == "cube" || state.edge_radii.has_edge_data() {
                shape_edges::write_edge_radii(&mut shape_value, &state.edge_radii.radii);
            }
            commands.push(json!({ "cmd": "set_box_shape", "id": id, "shape": shape_value }));
        }
    }
}

fn edge_rounding_section(
    ui: &mut egui::Ui,
    state: &mut EntityPropertiesState,
    locale: Locale,
    id: u64,
    commands: &mut Vec<Value>,
) {
    let half_min_side = state
        .box_shape
        .as_ref()
        .map(|shape| {
            shape
                .width
                .abs()
                .min(shape.height.abs())
                .min(shape.depth.abs())
                * 0.5
        })
        .unwrap_or(1.0);
    let largest_radius = state
        .edge_radii
        .radii
        .iter()
        .copied()
        .fold(0.0_f32, f32::max);
    let max_radius = half_min_side.max(largest_radius).max(MIN_EDGE_RADIUS_MAX);

    ui.add_space(10.0);
    section_label(ui, &t(locale, "Edge rounding"));
    ui.add_space(4.0);
    let width = ui.available_width();
    if let Some(edge) = widgets::cube_edge_diagram(
        ui,
        width,
        &state.edge_radii.radii,
        &state.edge_radii.selected,
        &t(
            locale,
            "Click an edge to select it. Green edges are rounded.",
        ),
    ) {
        state.edge_radii.toggle_edge(edge);
    }

    ui.add_space(6.0);
    widgets::caption(
        ui,
        &format!(
            "{}: {:.2}",
            t(locale, "Radius (m)"),
            state.edge_radii.slider
        ),
    );
    ui.add_space(4.0);
    let has_selection = state.edge_radii.has_selection();
    let mut radius = state.edge_radii.slider.clamp(0.0, max_radius);
    let slider_changed = ui
        .add_enabled_ui(has_selection, |ui| {
            widgets::range_slider(ui, &mut radius, 0.0, max_radius, 0.01, theme::ACCENT)
        })
        .inner;
    if slider_changed {
        state.edge_radii.set_slider(radius);
    }
    if !has_selection {
        widgets::hint(ui, &t(locale, "Select one or more edges"));
    }
    let pointer_down = ui.input(|input| input.pointer.primary_down());
    if let Some(commit) = state.edge_radii.take_slider_commit(pointer_down) {
        commands.push(commit.command(id));
    }

    ui.add_space(8.0);
    ui.columns(2, |columns| {
        let width = columns[0].available_width();
        if widgets::wide_button_click_sized(
            &mut columns[0],
            width,
            icons::SQUARES_FOUR,
            &t(locale, "All"),
            &t(locale, "All"),
            theme::ACCENT,
        ) {
            state.edge_radii.select_group(&shape_edges::ALL_EDGES);
        }
        let width = columns[1].available_width();
        if widgets::wide_button_click_sized(
            &mut columns[1],
            width,
            icons::ARROWS_VERTICAL,
            &t(locale, "Vertical"),
            &t(locale, "Vertical"),
            theme::ACCENT,
        ) {
            state.edge_radii.select_group(&shape_edges::VERTICAL_EDGES);
        }
    });
    ui.columns(2, |columns| {
        let width = columns[0].available_width();
        if widgets::wide_button_click_sized(
            &mut columns[0],
            width,
            icons::ARROW_UP,
            &t(locale, "Top"),
            &t(locale, "Top"),
            theme::ACCENT,
        ) {
            state.edge_radii.select_group(&shape_edges::TOP_EDGES);
        }
        let width = columns[1].available_width();
        if widgets::wide_button_click_sized(
            &mut columns[1],
            width,
            icons::ARROW_DOWN,
            &t(locale, "Bottom"),
            &t(locale, "Bottom"),
            theme::ACCENT,
        ) {
            state.edge_radii.select_group(&shape_edges::BOTTOM_EDGES);
        }
    });
    ui.add_space(8.0);
    let can_reset = state.edge_radii.has_rounding();
    let reset_clicked = ui
        .add_enabled_ui(can_reset, |ui| {
            widgets::wide_button_click_sized(
                ui,
                width,
                icons::ARROW_COUNTER_CLOCKWISE,
                &t(locale, "Reset"),
                &t(locale, "Reset all edges"),
                theme::DANGER,
            )
        })
        .inner;
    if reset_clicked {
        commands.push(state.edge_radii.reset_all().command(id));
    }
}
