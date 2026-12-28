use super::*;

/// Finite bound for free camera positions in the steppers: the engine does
/// not clamp the eye (3D) or X/Y (2D), but `number_input_stepper` requires
/// finite min/max. Generous enough never to clip legitimate world positions.
const CAMERA_POSITION_MIN: f32 = -1_000_000.0;
const CAMERA_POSITION_MAX: f32 = 1_000_000.0;

pub(super) fn camera_body(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    context: ProjectContext,
    camera: Option<Camera2d>,
    play_view: Option<PlayView>,
    ready: bool,
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    if context.is_3d() {
        widgets::caption(ui, crate::editor::i18n::tr(locale, "Camera type"));
        let current_view = play_view.map(|view| view.camera_view).unwrap_or_default();
        let labels: Vec<String> = crate::editor::app::CameraViewMode::ALL
            .iter()
            .map(|mode| crate::editor::i18n::tr(locale, mode.label_key()).to_owned())
            .collect();
        let mut selected = crate::editor::app::CameraViewMode::ALL
            .iter()
            .position(|mode| *mode == current_view)
            .unwrap_or(0);
        let width = ui.available_width();
        ui.add_enabled_ui(ready, |ui| {
            if widgets::select_index(ui, "editor_camera_view", width, &labels, &mut selected) {
                let mode = crate::editor::app::CameraViewMode::ALL[selected];
                actions.push(LeftAction::SetPlayCameraView(mode.as_str().to_string()));
            }
        });
        ui.add_space(8.0);

        let Some(view) = play_view else {
            widgets::note(
                ui,
                crate::editor::i18n::tr(locale, "No player in the scene yet."),
            );
            return;
        };
        if view.player_id.is_none() {
            widgets::note(
                ui,
                crate::editor::i18n::tr(locale, "No player in the scene yet."),
            );
            return;
        }

        if view.camera_view.shows_world_note() {
            let note_key = match view.camera_view {
                crate::editor::app::CameraViewMode::OverShoulder
                | crate::editor::app::CameraViewMode::ThirdPerson => {
                    "Mouse turns the camera. WASD moves the character."
                }
                _ => "Fixed camera angle. WASD moves according to the screen.",
            };
            widgets::note(ui, crate::editor::i18n::tr(locale, note_key));
            ui.add_space(8.0);
        }

        state.cam3_x.sync(view.eye[0]);
        state.cam3_y.sync(view.eye[1]);
        state.cam3_z.sync(view.eye[2]);
        state.cam3_yaw.sync(view.yaw.to_degrees());
        state.cam3_fov.sync(view.fov_y.to_degrees());
        state.cam3_frustum.sync(view.frustum_distance);
        state.cam3_clip.sync(view.camera_clip_radius);

        if view.camera_view.uses_free_position() {
            widgets::caption(ui, crate::editor::i18n::tr(locale, "Camera"));
            let mut axis = None;
            ui.add_enabled_ui(ready, |ui| {
                ui.columns(3, |columns| {
                    let salts = ["editor_cam3_x", "editor_cam3_y", "editor_cam3_z"];
                    for (index, draft) in [
                        (0usize, &mut state.cam3_x),
                        (1, &mut state.cam3_y),
                        (2, &mut state.cam3_z),
                    ] {
                        let width = columns[index].available_width();
                        columns[index].label(
                            RichText::new(["X", "Y", "Z"][index])
                                .size(11.5)
                                .color(crate::editor::theme::TEXT_MUTED),
                        );
                        if let Some(value) = widgets::number_input_stepper(
                            &mut columns[index],
                            width,
                            draft,
                            view.eye[index],
                            CAMERA_POSITION_MIN,
                            CAMERA_POSITION_MAX,
                            0.1,
                            salts[index],
                        ) {
                            axis = Some((index as u8, value));
                        }
                    }
                });
            });
            if let Some((axis, value)) = axis {
                actions.push(LeftAction::SetPlayCameraAxis { axis, value });
            }
        }

        let mut yaw = None;
        let mut fov = None;
        let mut frustum = None;
        let mut clip = None;
        ui.add_enabled_ui(ready, |ui| {
            let show_yaw = view.camera_view.uses_yaw();
            // Values in UI units (degrees for yaw/FOV). Ranges mirror the
            // engine clamps in `apply_play_camera_view_patch`: FOV
            // 0.1..PI/2-0.01 rad, frustum 0.5..50 m, clip 0..1. The engine
            // assigns yaw unclamped, so the stepper bound is presentation
            // only (-360..360 deg).
            #[derive(Clone, Copy)]
            enum CamField {
                Yaw,
                Fov,
                Frustum,
                Clip,
            }
            let fields: &[CamField] = if show_yaw {
                &[
                    CamField::Yaw,
                    CamField::Fov,
                    CamField::Frustum,
                    CamField::Clip,
                ]
            } else {
                &[CamField::Fov, CamField::Frustum, CamField::Clip]
            };
            ui.columns(fields.len(), |columns| {
                for (index, field) in fields.iter().copied().enumerate() {
                    let (label, current, min, max, step, salt, draft) = match field {
                        CamField::Yaw => (
                            crate::editor::i18n::tr(locale, "Yaw (°)"),
                            view.yaw.to_degrees(),
                            -360.0,
                            360.0,
                            1.0,
                            "editor_cam3_yaw",
                            &mut state.cam3_yaw,
                        ),
                        CamField::Fov => (
                            crate::editor::i18n::tr(locale, "FOV (°)"),
                            view.fov_y.to_degrees(),
                            0.1f32.to_degrees(),
                            (std::f32::consts::FRAC_PI_2 - 0.01).to_degrees(),
                            1.0,
                            "editor_cam3_fov",
                            &mut state.cam3_fov,
                        ),
                        CamField::Frustum => (
                            crate::editor::i18n::tr(locale, "F. Range (m)"),
                            view.frustum_distance,
                            0.5,
                            50.0,
                            0.5,
                            "editor_cam3_frustum",
                            &mut state.cam3_frustum,
                        ),
                        CamField::Clip => (
                            crate::editor::i18n::tr(locale, "Clip (m)"),
                            view.camera_clip_radius,
                            0.0,
                            1.0,
                            0.05,
                            "editor_cam3_clip",
                            &mut state.cam3_clip,
                        ),
                    };
                    let width = columns[index].available_width();
                    columns[index].label(
                        RichText::new(label)
                            .size(11.5)
                            .color(crate::editor::theme::TEXT_MUTED),
                    );
                    if let Some(value) = widgets::number_input_stepper(
                        &mut columns[index],
                        width,
                        draft,
                        current,
                        min,
                        max,
                        step,
                        salt,
                    ) {
                        match field {
                            CamField::Yaw => yaw = Some(value.to_radians()),
                            CamField::Fov => fov = Some(value.to_radians()),
                            CamField::Frustum => frustum = Some(value),
                            CamField::Clip => clip = Some(value),
                        }
                    }
                }
            });
        });
        if let Some(value) = yaw {
            actions.push(LeftAction::SetPlayCameraYaw(value));
        }
        if let Some(value) = fov {
            actions.push(LeftAction::SetPlayCameraFov(value));
        }
        if let Some(value) = frustum {
            actions.push(LeftAction::SetPlayCameraFrustum(value));
        }
        if let Some(value) = clip {
            actions.push(LeftAction::SetPlayCameraClipRadius(value));
        }

        // Sub-acordeón Filters: filtros del pase final de cámara (present).
        // Se combinan en orden fijo en el shader:
        // blur -> pixelado -> VHS -> blanco y negro -> bordes de color.
        let base_filters = view.camera_filters;
        let mut filters = base_filters;
        let mut pixel_scale_draft = std::mem::take(&mut state.cam_filter_pixel_scale);
        let mut vhs_draft = std::mem::take(&mut state.cam_filter_vhs_intensity);
        let mut blur_draft = std::mem::take(&mut state.cam_filter_blur_radius);
        let mut border_draft = std::mem::take(&mut state.cam_filter_border_thickness);
        sub_at(
            ui,
            &mut state.open_sub,
            "camera_filters",
            icons::MAGIC_WAND,
            crate::editor::i18n::tr(locale, "Filters"),
            |ui| {
                ui.add_enabled_ui(ready, |ui| {
                    use rai_engine_core::camera_filters as cf;
                    filter_switch(ui, locale, "Pixelated (retro PS1)", &mut filters.pixelated);
                    if filters.pixelated {
                        widgets::caption(ui, crate::editor::i18n::tr(locale, "Pixel scale"));
                        ui.add_space(4.0);
                        let width = ui.available_width();
                        if let Some(value) = widgets::number_input_stepper(
                            ui,
                            width,
                            &mut pixel_scale_draft,
                            filters.pixel_scale,
                            cf::PIXEL_SCALE_MIN,
                            cf::PIXEL_SCALE_MAX,
                            1.0,
                            "editor_cam_filter_pixel_scale",
                        ) {
                            filters.pixel_scale = value;
                        }
                        ui.add_space(6.0);
                    }

                    filter_switch(ui, locale, "VHS camera", &mut filters.vhs);
                    if filters.vhs {
                        widgets::caption(ui, crate::editor::i18n::tr(locale, "VHS intensity"));
                        ui.add_space(4.0);
                        let width = ui.available_width();
                        if let Some(value) = widgets::number_input_stepper(
                            ui,
                            width,
                            &mut vhs_draft,
                            filters.vhs_intensity,
                            cf::VHS_INTENSITY_MIN,
                            cf::VHS_INTENSITY_MAX,
                            0.05,
                            "editor_cam_filter_vhs_intensity",
                        ) {
                            filters.vhs_intensity = value;
                        }
                        ui.add_space(6.0);
                    }

                    filter_switch(ui, locale, "Blur", &mut filters.blur);
                    if filters.blur {
                        widgets::caption(ui, crate::editor::i18n::tr(locale, "Blur radius (px)"));
                        ui.add_space(4.0);
                        let width = ui.available_width();
                        if let Some(value) = widgets::number_input_stepper(
                            ui,
                            width,
                            &mut blur_draft,
                            filters.blur_radius,
                            cf::BLUR_RADIUS_MIN,
                            cf::BLUR_RADIUS_MAX,
                            0.5,
                            "editor_cam_filter_blur_radius",
                        ) {
                            filters.blur_radius = value;
                        }
                        ui.add_space(6.0);
                    }

                    filter_switch(ui, locale, "Color borders", &mut filters.color_borders);
                    if filters.color_borders {
                        widgets::caption(ui, crate::editor::i18n::tr(locale, "Border color"));
                        ui.add_space(4.0);
                        let _ = widgets::color_edit_button_rgba(ui, &mut filters.border_color);
                        ui.add_space(4.0);
                        widgets::caption(
                            ui,
                            crate::editor::i18n::tr(locale, "Border thickness (px)"),
                        );
                        ui.add_space(4.0);
                        let width = ui.available_width();
                        if let Some(value) = widgets::number_input_stepper(
                            ui,
                            width,
                            &mut border_draft,
                            filters.border_thickness,
                            cf::BORDER_THICKNESS_MIN,
                            cf::BORDER_THICKNESS_MAX,
                            1.0,
                            "editor_cam_filter_border_thickness",
                        ) {
                            filters.border_thickness = value;
                        }
                        ui.add_space(6.0);
                    }

                    filter_switch(ui, locale, "Black and white", &mut filters.black_and_white);
                    widgets::note(
                        ui,
                        crate::editor::i18n::tr(
                            locale,
                            "Combined order: blur, pixelated, VHS, black and white, color borders.",
                        ),
                    );
                });
            },
        );
        state.cam_filter_pixel_scale = pixel_scale_draft;
        state.cam_filter_vhs_intensity = vhs_draft;
        state.cam_filter_blur_radius = blur_draft;
        state.cam_filter_border_thickness = border_draft;
        if filters != base_filters {
            actions.push(LeftAction::SetCameraFilters(filters));
        }
        return;
    }

    let camera = camera.unwrap_or(Camera2d {
        x: 0.0,
        y: 0.0,
        half_h: 10.0,
    });
    state.cam_x.sync(camera.x);
    state.cam_y.sync(camera.y);
    state.cam_zoom.sync(camera.half_h);

    widgets::caption(ui, crate::editor::i18n::tr(locale, "Editor camera"));
    // Steppers: X/Y step 0.1 within the generous finite position bound; Zoom
    // (`half_h`) steps 0.5 within the engine clamp 1.0..50.0
    // (`SetCamera2d` in engine-2d commands).
    let mut changed_x = None;
    let mut changed_y = None;
    let mut changed_zoom = None;
    ui.columns(3, |columns| {
        let width = columns[0].available_width();
        columns[0].label(
            RichText::new("X")
                .size(11.5)
                .color(crate::editor::theme::TEXT_MUTED),
        );
        changed_x = widgets::number_input_stepper(
            &mut columns[0],
            width,
            &mut state.cam_x,
            camera.x,
            CAMERA_POSITION_MIN,
            CAMERA_POSITION_MAX,
            0.1,
            "editor_cam2d_x",
        );

        let width = columns[1].available_width();
        columns[1].label(
            RichText::new("Y")
                .size(11.5)
                .color(crate::editor::theme::TEXT_MUTED),
        );
        changed_y = widgets::number_input_stepper(
            &mut columns[1],
            width,
            &mut state.cam_y,
            camera.y,
            CAMERA_POSITION_MIN,
            CAMERA_POSITION_MAX,
            0.1,
            "editor_cam2d_y",
        );

        let width = columns[2].available_width();
        columns[2].label(
            RichText::new(crate::editor::i18n::tr(locale, "Zoom"))
                .size(11.5)
                .color(crate::editor::theme::TEXT_MUTED),
        );
        changed_zoom = widgets::number_input_stepper(
            &mut columns[2],
            width,
            &mut state.cam_zoom,
            camera.half_h,
            1.0,
            50.0,
            0.5,
            "editor_cam2d_zoom",
        );
    });

    // Joint commit: the changed field takes its stepper value (already
    // clamped); the others keep the current synced camera values.
    if changed_x.is_some() || changed_y.is_some() || changed_zoom.is_some() {
        actions.push(LeftAction::SetCamera2d {
            x: changed_x.unwrap_or(camera.x),
            y: changed_y.unwrap_or(camera.y),
            half_h: changed_zoom.unwrap_or(camera.half_h).max(1.0),
        });
    }
}

/// Fila etiqueta + switch del sub-acordeón Filters (patrón de
/// `sidebar_right/reflections.rs`).
fn filter_switch(ui: &mut egui::Ui, locale: Locale, label: &'static str, value: &mut bool) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(crate::editor::i18n::tr(locale, label))
                .size(12.0)
                .strong()
                .color(crate::editor::theme::TEXT_MUTED),
        );
        let _ = widgets::switch_value(ui, value, crate::editor::i18n::tr(locale, "Enable"));
    });
    ui.add_space(4.0);
}
