use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::piece_animation;
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};
use rai_engine_3d::config_3d::piece_animation::PieceInterpolation;

fn parse_f32(text: &str) -> Option<f32> {
    let value = text.trim().replace(',', ".").parse::<f32>().ok()?;
    value.is_finite().then_some(value)
}

pub fn show(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let clips = piece_animation::load_clips(app);
    let selected_clip_id = app
        .timeline
        .selected_clip
        .clone()
        .filter(|id| clips.iter().any(|clip| &clip.id == id))
        .or_else(|| clips.first().map(|clip| clip.id.clone()));
    app.timeline.selected_clip = selected_clip_id.clone();

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui_kit::modal_title(ui, tr(locale, "Piece animation"));
        if ui_kit::modal_button(
            ui,
            icons::PLUS,
            tr(locale, "New clip"),
            ModalButtonStyle::Primary,
            120.0,
            true,
        ) {
            let _ = piece_animation::create_clip(app, tr(locale, "Animation"));
        }
        if let Some(clip_id) = selected_clip_id.as_deref() {
            if ui_kit::modal_button(
                ui,
                icons::TRASH,
                tr(locale, "Delete clip"),
                ModalButtonStyle::Danger,
                130.0,
                true,
            ) {
                piece_animation::delete_clip(app, clip_id);
            }
        }
        if ui_kit::modal_button(
            ui,
            icons::X,
            tr(locale, "Close"),
            ModalButtonStyle::Secondary,
            90.0,
            true,
        ) {
            piece_animation::stop_timeline_preview(app);
            app.timeline.open = false;
        }
    });

    let Some(clip_id) = selected_clip_id.clone() else {
        ui.add_space(6.0);
        ui_kit::body_text(ui, tr(locale, "Create a clip to animate separate pieces."));
        return;
    };
    let Some(mut clip) = clips.into_iter().find(|clip| clip.id == clip_id) else {
        return;
    };

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui_kit::caption(ui, tr(locale, "Clip"));
        let mut name = clip.name.clone();
        let name_response = ui_kit::text_field_sized(ui, 180.0, &mut name, tr(locale, "Name"));
        if name_response.changed() {
            clip.name = name.clone();
            piece_animation::rename_clip(app, &clip.id, &name);
        }
        ui_kit::caption(ui, tr(locale, "Duration (s)"));
        let mut duration_text = format!("{:.2}", clip.duration);
        let duration_response = ui_kit::text_field_sized(ui, 72.0, &mut duration_text, "1.00");
        if duration_response.lost_focus()
            && let Some(duration) = parse_f32(&duration_text)
        {
            piece_animation::set_clip_duration(app, &clip.id, duration);
            if let Some(updated) = piece_animation::find_clip(app, &clip.id) {
                clip = updated;
            }
        }
        let mut loop_ = clip.loop_;
        if ui_kit::switch_value(ui, &mut loop_, tr(locale, "Loop")) {
            piece_animation::set_clip_flags(app, &clip.id, Some(loop_), None);
            clip.loop_ = loop_;
        }
        let mut reverse = clip.reverse;
        if ui_kit::switch_value(ui, &mut reverse, tr(locale, "Reverse")) {
            piece_animation::set_clip_flags(app, &clip.id, None, Some(reverse));
            clip.reverse = reverse;
        }
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let has_selection =
            app.selected_entity.is_some() || !app.entity_properties.multi_ids.is_empty();
        if ui_kit::modal_button(
            ui,
            icons::CUBE,
            tr(locale, "Add selected piece"),
            ModalButtonStyle::Secondary,
            170.0,
            has_selection,
        ) {
            let _ = piece_animation::add_selected_pieces(app, &clip.id);
            if let Some(updated) = piece_animation::find_clip(app, &clip.id) {
                clip = updated;
            }
        }
        let track_id = app.timeline.selected_track;
        if ui_kit::modal_button(
            ui,
            icons::MINUS,
            tr(locale, "Remove piece"),
            ModalButtonStyle::Secondary,
            140.0,
            track_id.is_some(),
        ) && let Some(entity_id) = track_id
        {
            piece_animation::remove_piece_track(app, &clip.id, entity_id);
            if let Some(updated) = piece_animation::find_clip(app, &clip.id) {
                clip = updated;
            }
        }
        if ui_kit::modal_button(
            ui,
            icons::KEY,
            tr(locale, "Add keyframe"),
            ModalButtonStyle::Secondary,
            140.0,
            track_id.is_some(),
        ) && let Some(entity_id) = track_id
        {
            let _ = piece_animation::add_keyframe_from_selection(
                app,
                &clip.id,
                entity_id,
                app.timeline.time,
                PieceInterpolation::Linear,
            );
            if let Some(updated) = piece_animation::find_clip(app, &clip.id) {
                clip = updated;
            }
        }
        let has_key = track_id.is_some() && app.timeline.selected_key.is_some();
        if ui_kit::modal_button(
            ui,
            icons::TRASH_SIMPLE,
            tr(locale, "Delete keyframe"),
            ModalButtonStyle::Secondary,
            150.0,
            has_key,
        ) && let (Some(entity_id), Some(key_index)) = (track_id, app.timeline.selected_key)
        {
            piece_animation::delete_keyframe(app, &clip.id, entity_id, key_index);
            if let Some(updated) = piece_animation::find_clip(app, &clip.id) {
                clip = updated;
            }
        }
        if let (Some(entity_id), Some(key_index)) = (track_id, app.timeline.selected_key) {
            let current = clip
                .tracks
                .iter()
                .find(|t| t.entity_id == entity_id)
                .and_then(|t| t.keyframes.get(key_index))
                .map(|k| k.interpolation);
            if let Some(current) = current {
                ui_kit::caption(ui, tr(locale, "Interpolation"));
                if ui_kit::modal_button(
                    ui,
                    icons::MINUS,
                    "Linear",
                    ModalButtonStyle::Secondary,
                    90.0,
                    current != PieceInterpolation::Linear,
                ) {
                    piece_animation::set_keyframe_interpolation(
                        app,
                        &clip.id,
                        entity_id,
                        key_index,
                        PieceInterpolation::Linear,
                    );
                    if let Some(updated) = piece_animation::find_clip(app, &clip.id) {
                        clip = updated;
                    }
                }
                if ui_kit::modal_button(
                    ui,
                    icons::WAVE_SINE,
                    "Ease",
                    ModalButtonStyle::Secondary,
                    80.0,
                    current != PieceInterpolation::Ease,
                ) {
                    piece_animation::set_keyframe_interpolation(
                        app,
                        &clip.id,
                        entity_id,
                        key_index,
                        PieceInterpolation::Ease,
                    );
                    if let Some(updated) = piece_animation::find_clip(app, &clip.id) {
                        clip = updated;
                    }
                }
            }
        }
        let (play_icon, play_label) = if app.timeline.playing {
            (icons::STOP, tr(locale, "Stop"))
        } else {
            (icons::PLAY, tr(locale, "Preview"))
        };
        if ui_kit::modal_button(
            ui,
            play_icon,
            play_label,
            ModalButtonStyle::Primary,
            110.0,
            true,
        ) {
            if app.timeline.playing {
                piece_animation::stop_timeline_preview(app);
            } else {
                piece_animation::play_timeline_preview(app, &clip.id, false);
            }
        }
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui_kit::caption(ui, tr(locale, "Time"));
        let mut time = app.timeline.time.clamp(0.0, clip.duration.max(0.001));
        if ui_kit::range_slider(
            ui,
            &mut time,
            0.0,
            clip.duration.max(0.001),
            0.01,
            theme::ACCENT,
        ) {
            piece_animation::scrub_timeline(app, &clip.id, time);
        }
        ui_kit::caption(
            ui,
            &format!("{:.2}s / {:.2}s", app.timeline.time, clip.duration),
        );
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.vertical(|ui| {
            ui.set_min_width(220.0);
            ui_kit::caption(ui, tr(locale, "Pieces"));
            if clip.tracks.is_empty() {
                ui_kit::hint(
                    ui,
                    tr(locale, "No pieces in this clip. Select a piece and add it."),
                );
            }
            for track in &clip.tracks {
                let selected = app.timeline.selected_track == Some(track.entity_id);
                let color = if selected { theme::ACCENT } else { theme::TEXT };
                let response = ui_kit::wide_button_click_sized(
                    ui,
                    210.0,
                    icons::CUBE,
                    &format!("#{}", track.entity_id),
                    "",
                    color,
                );
                if response {
                    app.timeline.selected_track = Some(track.entity_id);
                    app.timeline.selected_key = None;
                }
            }
            if let Some(entity_id) = app.timeline.selected_track
                && let Some(track) = clip.tracks.iter().find(|t| t.entity_id == entity_id)
            {
                ui.add_space(6.0);
                ui_kit::caption(ui, tr(locale, "Pivot (local)"));
                let mut pivot = track.pivot;
                let mut changed = false;
                for (axis, value) in ["X", "Y", "Z"].into_iter().zip(pivot.iter_mut()) {
                    ui.horizontal(|ui| {
                        ui_kit::caption(ui, axis);
                        let mut text = format!("{:.3}", *value);
                        let response = ui_kit::text_field_sized(ui, 70.0, &mut text, "0.0");
                        if response.lost_focus()
                            && let Some(parsed) = parse_f32(&text)
                        {
                            *value = parsed;
                            changed = true;
                        }
                    });
                }
                if changed {
                    piece_animation::set_track_pivot(app, &clip.id, entity_id, pivot);
                    if let Some(updated) = piece_animation::find_clip(app, &clip.id) {
                        clip = updated;
                    }
                }
            }
        });

        ui.vertical(|ui| {
            let rows: Vec<ui_kit::PieceTimelineRow> = clip
                .tracks
                .iter()
                .map(|track| ui_kit::PieceTimelineRow {
                    keyframe_times: track.keyframes.iter().map(|k| k.time).collect(),
                })
                .collect();
            let selected = match (app.timeline.selected_track, app.timeline.selected_key) {
                (Some(track_id), Some(key_index)) => clip
                    .tracks
                    .iter()
                    .position(|track| track.entity_id == track_id)
                    .map(|row| (row, key_index)),
                _ => None,
            };
            let width = (ui.available_width() - 8.0).max(120.0);
            let height = ui_kit::piece_timeline_height(rows.len()).max(64.0);
            let response = ui_kit::piece_timeline_sized(
                ui,
                width,
                height,
                clip.duration.max(0.001),
                app.timeline.time,
                &rows,
                selected,
            );
            if let Some((row, key)) = response.selected_keyframe
                && let Some(track) = clip.tracks.get(row)
            {
                app.timeline.selected_track = Some(track.entity_id);
                app.timeline.selected_key = Some(key);
            }
            if let Some(time) = response.clicked_time {
                piece_animation::scrub_timeline(app, &clip.id, time);
            }
            if let Some((row, key, time)) = response.moved_keyframe
                && let Some(track) = clip.tracks.get(row)
            {
                if let Some(new_index) =
                    piece_animation::move_keyframe_local(app, &clip.id, track.entity_id, key, time)
                {
                    app.timeline.selected_key = Some(new_index);
                    app.timeline.selected_track = Some(track.entity_id);
                }
                app.timeline.time = time;
            }
            if response.drag_stopped {
                piece_animation::commit_pending_keyframe_move(app, &clip.id);
            }
        });
    });
}
