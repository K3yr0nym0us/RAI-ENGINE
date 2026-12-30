//! Native window that edits the shared properties of a blueprint registered in
//! the engine (world generator scatter blueprints). Applying sends
//! `update_blueprint` so the registry, queued scatter jobs and every spawned
//! instance change together.

use egui::Vec2;
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::i18n::{t_ctx, tr};
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle, NumberDraft};

const AXIS_HEIGHT: f32 = 26.0;
const SCALE_MIN: f32 = -10_000.0;
const SCALE_MAX: f32 = 10_000.0;
const SCALE_STEP: f32 = 0.1;
const ROTATION_MIN: f32 = -36_000.0;
const ROTATION_MAX: f32 = 36_000.0;
const ROTATION_STEP: f32 = 1.0;
const MAX_BLEND_HEIGHT: f32 = 2.0;
const BLEND_STEP: f32 = 0.05;

const CATEGORY_KEYS: [&str; 7] = [
    "character",
    "environment",
    "object",
    "weapon",
    "projectile",
    "animal",
    "creature",
];

#[derive(Debug, Clone)]
pub(crate) struct BlueprintPropertiesDraft {
    pub blueprint_id: String,
    pub name: String,
    pub category: String,
    pub scale: [NumberDraft; 3],
    pub rotation: [NumberDraft; 3],
    pub collision: bool,
    pub physics_type: String,
    pub blend_ground: bool,
    pub blend_height: NumberDraft,
}

fn floats<const N: usize>(value: Option<&Value>, default: [f32; N]) -> [f32; N] {
    value
        .and_then(Value::as_array)
        .and_then(|values| {
            let values: Vec<f32> = values
                .iter()
                .filter_map(Value::as_f64)
                .map(|value| value as f32)
                .collect();
            <[f32; N]>::try_from(values).ok()
        })
        .unwrap_or(default)
}

fn drafts<const N: usize>(values: [f32; N]) -> [NumberDraft; N] {
    std::array::from_fn(|index| {
        let mut draft = NumberDraft::default();
        draft.force(values[index]);
        draft
    })
}

/// JSON number with the shortest decimal that round-trips to the `f32`.
fn json_f32(value: f32) -> Value {
    value
        .to_string()
        .parse::<f64>()
        .map_or(Value::Null, Value::from)
}

fn category_labels(locale: crate::editor::cli::Locale) -> Vec<String> {
    vec![
        tr(locale, "Characters").to_string(),
        t_ctx(locale, "Environment", "world").to_string(),
        tr(locale, "Objects").to_string(),
        tr(locale, "Weapons").to_string(),
        tr(locale, "Projectiles").to_string(),
        tr(locale, "Animals").to_string(),
        tr(locale, "Creatures").to_string(),
    ]
}

fn axis_style(axis: usize) -> (&'static str, egui::Color32) {
    match axis {
        0 => ("X", theme::DANGER),
        1 => ("Y", theme::SUCCESS),
        _ => ("Z", theme::INFO),
    }
}

/// Opens the properties editor for the engine blueprint `blueprint_id`.
pub(crate) fn open(app: &mut EditorApp, blueprint_id: &str) {
    let Some(blueprint) = app.worldgen.find_engine_blueprint(blueprint_id).cloned() else {
        return;
    };
    let id = blueprint
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or(blueprint_id)
        .to_string();
    let name = blueprint
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(id.as_str())
        .to_string();
    let category = blueprint
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("environment")
        .to_string();
    let scale = floats(blueprint.get("scale"), [1.0, 1.0, 1.0]);
    let rotation_quat = floats(blueprint.get("rotation"), [0.0, 0.0, 0.0, 1.0]);
    let quat = glam::Quat::from_xyzw(
        rotation_quat[0],
        rotation_quat[1],
        rotation_quat[2],
        rotation_quat[3],
    );
    let (yaw, pitch, roll) = quat.to_euler(glam::EulerRot::YXZ);
    let rotation = [pitch.to_degrees(), yaw.to_degrees(), roll.to_degrees()];
    let collision = blueprint
        .get("physics_enabled")
        .or_else(|| blueprint.get("colision"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let physics_type = blueprint
        .get("physics_type")
        .and_then(Value::as_str)
        .unwrap_or("static")
        .to_string();
    let blend = blueprint
        .get("ground_blend")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let blend = blend.clamp(0.0, MAX_BLEND_HEIGHT);
    let mut blend_height = NumberDraft::default();
    blend_height.force(blend.max(BLEND_STEP));
    app.left_sidebar.blueprint_properties = Some(BlueprintPropertiesDraft {
        blueprint_id: id,
        name,
        category,
        scale: drafts(scale),
        rotation: drafts(rotation),
        collision,
        physics_type,
        blend_ground: blend > 0.0,
        blend_height,
    });
}

fn apply_draft(app: &mut EditorApp, draft: &BlueprintPropertiesDraft) {
    let name = draft.name.trim();
    if name.is_empty() {
        return;
    }
    let scale: [f32; 3] = std::array::from_fn(|axis| {
        draft.scale[axis]
            .parsed()
            .unwrap_or_else(|| draft.scale[axis].synced_value())
    });
    let degrees: [f32; 3] = std::array::from_fn(|axis| {
        draft.rotation[axis]
            .parsed()
            .unwrap_or_else(|| draft.rotation[axis].synced_value())
    });
    let quat = glam::Quat::from_euler(
        glam::EulerRot::YXZ,
        degrees[1].to_radians(),
        degrees[0].to_radians(),
        degrees[2].to_radians(),
    );
    let rotation = [quat.x, quat.y, quat.z, quat.w];
    let blend = if draft.blend_ground {
        draft
            .blend_height
            .parsed()
            .unwrap_or_else(|| draft.blend_height.synced_value())
            .clamp(0.0, MAX_BLEND_HEIGHT)
    } else {
        0.0
    };
    let patch = json!({
        "name": name,
        "category": draft.category,
        "scale": scale.map(json_f32),
        "rotation": rotation.map(json_f32),
        "physics_enabled": draft.collision,
        "colision": draft.collision,
        "physics_type": draft.physics_type,
        "ground_blend": json_f32(blend),
    });
    let mut command = json!({
        "cmd": "update_blueprint",
        "blueprint_id": draft.blueprint_id,
    });
    if let (Some(target), Some(fields)) = (command.as_object_mut(), patch.as_object()) {
        target.extend(fields.clone());
    }
    app.send_engine(command);
    app.worldgen
        .update_engine_blueprint_local(&draft.blueprint_id, &patch);
    app.left_sidebar.blueprint_properties = None;
}

/// Draws the body of the properties window.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let Some(mut draft) = app.left_sidebar.blueprint_properties.clone() else {
        return;
    };
    if app
        .worldgen
        .find_engine_blueprint(&draft.blueprint_id)
        .is_none()
    {
        app.left_sidebar.blueprint_properties = None;
        return;
    }
    let categories = category_labels(locale);
    let mut category_index = CATEGORY_KEYS
        .iter()
        .position(|key| *key == draft.category)
        .unwrap_or(1);
    let physics_labels = vec![
        tr(locale, "Dynamic (gravity)").to_string(),
        tr(locale, "Static (does not move)").to_string(),
        tr(locale, "Kinematic (by code)").to_string(),
    ];
    let physics_keys = ["dynamic", "static", "kinematic"];
    let mut physics_index = physics_keys
        .iter()
        .position(|key| *key == draft.physics_type)
        .unwrap_or(1);
    let can_apply = !draft.name.trim().is_empty();
    let mut apply = false;
    let mut cancel = false;

    ui_kit::modal_panel(ui, |ui| {
        let width = ui.available_width();
        ui_kit::caption(ui, tr(locale, "Name"));
        ui.add_space(4.0);
        ui_kit::text_field(ui, &mut draft.name, tr(locale, "Name"));
        ui.add_space(8.0);

        ui_kit::caption(ui, tr(locale, "Category"));
        ui.add_space(4.0);
        if ui_kit::select_index(
            ui,
            "blueprint_properties_category",
            width,
            &categories,
            &mut category_index,
        ) {
            draft.category = CATEGORY_KEYS[category_index].to_string();
        }
        ui.add_space(8.0);

        ui_kit::caption(ui, tr(locale, "Scale"));
        ui.add_space(4.0);
        let axis_width = (width - ui.spacing().item_spacing.x * 2.0) / 3.0;
        ui.horizontal(|ui| {
            for axis in 0..3 {
                let (label, color) = axis_style(axis);
                let draft = &mut draft.scale[axis];
                let value = draft.synced_value();
                ui.allocate_ui_with_layout(
                    Vec2::new(axis_width, AXIS_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if let Some(committed) = ui_kit::axis_number_input(
                            ui,
                            axis_width,
                            label,
                            color,
                            &mut draft.text,
                            value,
                            SCALE_MIN,
                            SCALE_MAX,
                            SCALE_STEP,
                            &format!("blueprint_properties_scale_{axis}"),
                        ) {
                            draft.force(committed);
                        }
                    },
                );
            }
        });
        ui.add_space(8.0);

        ui_kit::caption(ui, tr(locale, "Rotation (degrees)"));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for axis in 0..3 {
                let (label, color) = axis_style(axis);
                let draft = &mut draft.rotation[axis];
                let value = draft.synced_value();
                ui.allocate_ui_with_layout(
                    Vec2::new(axis_width, AXIS_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if let Some(committed) = ui_kit::axis_number_input(
                            ui,
                            axis_width,
                            label,
                            color,
                            &mut draft.text,
                            value,
                            ROTATION_MIN,
                            ROTATION_MAX,
                            ROTATION_STEP,
                            &format!("blueprint_properties_rotation_{axis}"),
                        ) {
                            draft.force(committed);
                        }
                    },
                );
            }
        });
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui_kit::switch_value(ui, &mut draft.collision, "");
            ui_kit::body_text(ui, tr(locale, "With collision"));
        });
        if draft.collision {
            ui.add_space(8.0);
            ui_kit::caption(ui, tr(locale, "Physics type"));
            ui.add_space(4.0);
            if ui_kit::select_index(
                ui,
                "blueprint_properties_physics_type",
                width,
                &physics_labels,
                &mut physics_index,
            ) {
                draft.physics_type = physics_keys[physics_index].to_string();
            }
        }
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui_kit::switch_value(ui, &mut draft.blend_ground, "");
            ui_kit::body_text(ui, tr(locale, "Blend with ground"));
        });
        if draft.blend_ground {
            ui.add_space(8.0);
            ui_kit::caption(ui, tr(locale, "Blend height (m)"));
            ui.add_space(4.0);
            let value = draft.blend_height.synced_value();
            if let Some(committed) = ui_kit::number_input_stepper(
                ui,
                width,
                &mut draft.blend_height,
                value,
                0.0,
                MAX_BLEND_HEIGHT,
                BLEND_STEP,
                "blueprint_properties_blend_height",
            ) {
                draft.blend_height.force(committed);
            }
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui_kit::modal_button(
                    ui,
                    icons::CHECK,
                    tr(locale, "Apply"),
                    ModalButtonStyle::Primary,
                    130.0,
                    can_apply,
                ) {
                    apply = true;
                }
                if ui_kit::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Cancel"),
                    ModalButtonStyle::Secondary,
                    100.0,
                    true,
                ) {
                    cancel = true;
                }
            });
        });
    });

    if cancel {
        app.left_sidebar.blueprint_properties = None;
    } else if apply {
        apply_draft(app, &draft);
    } else {
        app.left_sidebar.blueprint_properties = Some(draft);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::cli::Cli;
    use serde_json::json;

    fn app_with_generated_blueprint() -> EditorApp {
        let mut app = EditorApp::new(Cli::default());
        app.worldgen.apply_engine_blueprints(&json!({
            "blueprints": [{
                "id": "worldgen:biome:forest:fir_tree_01:0",
                "name": "Fir Tree",
                "model": "C:/models/fir_tree_01.glb",
                "category": "environment",
                "colision": false,
                "physics_enabled": false,
                "physics_type": "static",
                "scale": [1.0, 1.0, 1.0],
                "rotation": [0.0, 0.0, 0.0, 1.0],
                "scripts": [],
                "ground_blend": 0.0,
                "worldgen": true
            }]
        }));
        app
    }

    #[test]
    fn applying_sends_group_update_and_updates_the_local_list() {
        let mut app = app_with_generated_blueprint();
        let id = "worldgen:biome:forest:fir_tree_01:0";
        open(&mut app, id);
        let mut draft = app
            .left_sidebar
            .blueprint_properties
            .clone()
            .expect("draft");
        draft.name = "Pine".into();
        draft.collision = true;
        draft.physics_type = "static".into();
        draft.scale[0].force(2.0);
        draft.blend_ground = true;
        draft.blend_height.force(0.4);
        draft.rotation[1].force(90.0);
        apply_draft(&mut app, &draft);

        let commands = app.pending_engine.borrow();
        let command = commands.last().expect("command");
        assert_eq!(command["cmd"], json!("update_blueprint"));
        assert_eq!(command["blueprint_id"], json!(id));
        assert_eq!(command["name"], json!("Pine"));
        assert_eq!(command["physics_enabled"], json!(true));
        assert_eq!(command["colision"], json!(true));
        assert_eq!(command["physics_type"], json!("static"));
        assert_eq!(command["scale"], json!([2.0, 1.0, 1.0]));
        assert_eq!(command["ground_blend"], json!(0.4));
        let y = command["rotation"][1].as_f64().expect("rotation y");
        assert!((y - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-4);
        drop(commands);

        let entry = app.worldgen.find_engine_blueprint(id).expect("entry");
        assert_eq!(entry["name"], json!("Pine"));
        assert_eq!(entry["physics_enabled"], json!(true));
        assert!(app.left_sidebar.blueprint_properties.is_none());
    }

    #[test]
    fn engine_list_hides_generated_blueprints_when_world_is_cleared() {
        let mut app = app_with_generated_blueprint();
        assert!(
            app.worldgen
                .find_engine_blueprint("worldgen:biome:forest:fir_tree_01:0")
                .is_some()
        );
        app.handle_engine_event(&json!({ "event": "engine_blueprints", "blueprints": [] }));
        assert!(
            app.worldgen
                .find_engine_blueprint("worldgen:biome:forest:fir_tree_01:0")
                .is_none()
        );
    }
}
