use serde_json::{Value, json};

use crate::editor::cli::Locale;
use crate::editor::entity_properties::{
    EntityPropertiesState, ProjectileCfg, euler_degrees_to_quat,
};
use crate::editor::theme;

use super::super::widgets;
use super::common::*;

/// Campo numérico de proyectil: etiqueta + stepper del catálogo a ancho
/// completo. Devuelve el valor confirmado (`Some`); el despacho es
/// `commit_projectile` sobre los drafts `String` del estado.
pub(super) fn projectile_number_field(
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

pub(super) fn projectile_tab(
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
        // El socket de origen se referencia por su id estable.
        section_label(ui, &t(locale, "Muzzle socket ID"));
        if widgets::text_field_sized(ui, ui.available_width(), &mut state.muzzle_draft, "sock_…")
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

    if is_3d {
        section_label(ui, &t(locale, "Rotation (degrees)"));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            let w = axis_width(ui, 3);
            let mut changed = false;
            for axis in 0..3 {
                let (label, color) = axis_text(axis);
                let value = state.model_rotation_focus_deg[axis];
                let salt = format!("entity_props_projectile_rot_deg_{axis}");
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(w, 26.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let mut draft = state.model_rotation_draft[axis].clone();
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
                            state.model_rotation_focus_deg[axis] = value.round();
                            changed = true;
                        }
                        state.model_rotation_draft[axis] = draft;
                    },
                );
            }
            if changed {
                commit_projectile(state, &mut cfg, id, commands, None);
            }
        });
        ui.add_space(4.0);
    }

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
pub(super) fn commit_projectile(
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
    cfg.model_rotation = euler_degrees_to_quat(state.model_rotation_focus_deg);
    cfg.muzzle_socket = state.muzzle_draft.trim().to_string();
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
        "model_rotation": cfg.model_rotation,
        "muzzle_socket": cfg.muzzle_socket,
        "max_bounces": cfg.max_bounces,
        "bounce_speed_loss": cfg.bounce_speed_loss,
        "hardness": cfg.hardness,
    }));
    cfg.clone()
}
