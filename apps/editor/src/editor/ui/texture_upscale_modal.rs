//! Native windows of the Texture Upscale plugin: the compact main window
//! (backend status line, category + model selects, pack summary and the
//! single "Generate next tier" action), the small independent progress
//! modal shown while a pack generates, and the before/after pack review
//! window that appears when a pack finishes.
//!
//! Spatial layout (skill `egui-spatial-layout-design`): native-modal
//! surface, skeleton copied from `create_scene_modal.rs` (`modal_panel`,
//! caption stacks, right-aligned footer actions). The main window height
//! is measured from its content (dynamic size); title bar already carries
//! the window name, so there is no repeated interior title or Close
//! button — the native X closes it without cancelling background packs.

use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::texture_upscale::{
    PackState, available_model_categories, filtered_model_entries, pack_button_enabled,
    pack_part_caption, pack_summary, tier_label, vram_budget_label, vram_budget_options_mb,
};

use super::components::{self as ui_kit, ModalButtonStyle};

/// Vertical reserves subtracted from `ui.available_height()` captured
/// AFTER the one-line header and the Full/100% toggle (so a header that
/// wraps at narrow widths shrinks the viewer instead of clipping the
/// actions, and the toggle never eats into these reserves). Breakdown of
/// everything between that capture point and the bottom, viewer
/// excluded, item spacing (6) included between stacked elements:
/// last page — add_space(8) before the viewer row (8) + add_space(8)
/// below the viewer (8) + Accept/Reject button row (30) = 46, plus
/// 4 item gaps (header->pre-space, pre-space->viewer, viewer->
/// post-space, post-space->button row = 24) = 70. Non-last pages
/// render no actions strip, so only the pre-viewer space remains:
/// add_space(8) + 2 item gaps (12) = 20, and the viewer expands into
/// the freed space. Navigation lives in side slots beside the viewer,
/// so no bottom navigation row is reserved on either page kind.
const REVIEW_LAST_PAGE_ACTIONS_RESERVE: f32 = 70.0;
const REVIEW_NON_LAST_PAGE_RESERVE: f32 = 20.0;
/// Width of each side navigation slot beside the review viewer (matches
/// the modal-button width used for Previous/Next before they moved).
const REVIEW_NAV_WIDTH: f32 = 110.0;
/// Width of the category filter select (model select takes the remainder).
const CATEGORY_SELECT_WIDTH: f32 = 150.0;
/// Width of the VRAM budget select: fits the longest budget labels
/// ("Automatisch" / "Automático", "32 GB") at the catalog button font.
const VRAM_SELECT_WIDTH: f32 = 140.0;

/// Main plugin window: status line -> category/model selects -> pack
/// summary -> "Generate next tier". No per-texture picking and no jobs
/// section: generation progress lives in its own modal.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    app.texture_upscale.poll();
    let locale = app.cli.locale;

    // Reopening the plugin during a pack reopens its progress modal once
    // (guarded so the user's X close is not fought every frame).
    if let Some(active_id) = app.texture_upscale.active_pack().map(|pack| pack.id)
        && app.texture_upscale.progress_auto_pack != Some(active_id)
    {
        app.texture_upscale.progress_pack_id = Some(active_id);
        app.texture_upscale.progress_open = true;
        app.texture_upscale.progress_auto_pack = Some(active_id);
    }

    let plugin_ready = crate::editor::plugin_runtime::texture_upscale_ready();
    let backend = app
        .texture_upscale
        .backend_name
        .clone()
        .unwrap_or_else(|| "Real-ESRGAN ncnn-Vulkan (bundle)".to_string());
    let vram_mb = app.texture_upscale.vram_mb;
    // Reset a stored budget that no longer fits the detected total (cap =
    // 80% of total VRAM) before anything reads it; tile sizing also clamps.
    let vram_budget_options = vram_budget_options_mb(vram_mb);
    if app.texture_upscale.vram_budget_mb != 0
        && !vram_budget_options.contains(&app.texture_upscale.vram_budget_mb)
    {
        app.texture_upscale.vram_budget_mb = 0;
    }
    let vram_budget_mb = app.texture_upscale.vram_budget_mb;
    let tile_side = app.texture_upscale.tile_side();
    let vram_budget_suffix = if vram_budget_mb != 0 {
        format!(
            " · {} {}",
            tr(locale, "VRAM budget"),
            vram_budget_label(vram_budget_mb)
        )
    } else {
        String::new()
    };

    // Supported models (cloned once per frame, like the entity picker).
    let supported: Vec<crate::editor::assets::AssetEntry> = app
        .assets
        .models
        .iter()
        .filter(|model| is_supported_source(&model.path))
        .cloned()
        .collect();
    let categories = available_model_categories(&supported);
    if app.texture_upscale.category_index > categories.len() {
        app.texture_upscale.category_index = 0;
    }
    let selected_category = if app.texture_upscale.category_index == 0 {
        None
    } else {
        categories
            .get(app.texture_upscale.category_index - 1)
            .copied()
    };
    let filtered = filtered_model_entries(&supported, selected_category);
    if app.texture_upscale.selected_model.is_none() && !filtered.is_empty() {
        let extract = app.extract_dir.clone();
        app.texture_upscale
            .set_category_filter(&supported, selected_category, extract.as_deref());
    }

    let mut generate_pack = false;
    let mut review_requested = false;

    let scroll = egui::ScrollArea::vertical()
        .id_salt("texture_upscale_scroll")
        .show(ui, |ui| {
            ui_kit::modal_panel(ui, |ui| {
                ui_kit::body_text(
                    ui,
                    &format!(
                        "{}: {} · {} {} MB · {} {} px{}",
                        tr(locale, "Backend"),
                        backend,
                        tr(locale, "VRAM"),
                        vram_mb,
                        tr(locale, "Tile"),
                        tile_side,
                        vram_budget_suffix,
                    ),
                );
                if !plugin_ready {
                    ui.add_space(6.0);
                    ui_kit::body_text(
                        ui,
                        tr(
                            locale,
                            "Install and enable the Texture Upscale plugin from the plugins catalog to enhance textures.",
                        ),
                    );
                }

                ui.add_space(10.0);
                ui_kit::caption(ui, tr(locale, "Imported 3D model"));
                ui.add_space(4.0);
                let width = ui.available_width();
                let options: Vec<(String, String)> = filtered
                    .iter()
                    .map(|model| (model.path.clone(), model.name.clone()))
                    .collect();
                if options.is_empty() {
                    ui_kit::body_text(
                        ui,
                        tr(locale, "No imported .glb/.gltf models yet."),
                    );
                } else {
                    let mut category_labels: Vec<String> =
                        vec![tr(locale, "All").to_string()];
                    category_labels.extend(
                        categories
                            .iter()
                            .map(|category| tr(locale, category.title()).to_string()),
                    );
                    // Widths reserved up front: fixed category + fixed VRAM
                    // budget, model takes the remainder (`width` was captured
                    // before the row, plus the two item gaps between selects).
                    let gap = ui.spacing().item_spacing.x;
                    let model_width = (width
                        - CATEGORY_SELECT_WIDTH
                        - VRAM_SELECT_WIDTH
                        - 2.0 * gap)
                        .max(60.0);
                    let mut vram_budget_index = vram_budget_options
                        .iter()
                        .position(|&mb| mb == app.texture_upscale.vram_budget_mb)
                        .unwrap_or(0);
                    let vram_budget_labels: Vec<String> = vram_budget_options
                        .iter()
                        .map(|&mb| {
                            if mb == 0 {
                                tr(locale, "Auto").to_string()
                            } else {
                                vram_budget_label(mb)
                            }
                        })
                        .collect();
                    ui_kit::top_row(ui, |ui| {
                        let category_changed = ui_kit::select_index_truncated(
                            ui,
                            "texture_upscale_category",
                            CATEGORY_SELECT_WIDTH,
                            &category_labels,
                            &mut app.texture_upscale.category_index,
                        );
                        let model_changed = ui_kit::combo_string_truncated(
                            ui,
                            "texture_upscale_model",
                            model_width,
                            &options,
                            &mut app.texture_upscale.selected_model,
                        );
                        let vram_budget_changed = ui_kit::select_index_truncated(
                            ui,
                            "texture_upscale_vram_budget",
                            VRAM_SELECT_WIDTH,
                            &vram_budget_labels,
                            &mut vram_budget_index,
                        );
                        if vram_budget_changed {
                            app.texture_upscale.vram_budget_mb =
                                vram_budget_options[vram_budget_index];
                        }
                        if model_changed
                            && let Some(selected) =
                                app.texture_upscale.selected_model.clone()
                        {
                            let extract = app.extract_dir.clone();
                            app.texture_upscale
                                .select_model(&selected, extract.as_deref());
                        }
                        if category_changed {
                            let category = if app.texture_upscale.category_index == 0 {
                                None
                            } else {
                                categories
                                    .get(app.texture_upscale.category_index - 1)
                                    .copied()
                            };
                            let extract = app.extract_dir.clone();
                            app.texture_upscale.set_category_filter(
                                &supported,
                                category,
                                extract.as_deref(),
                            );
                        }
                    });
                }

                ui.add_space(10.0);
                ui_kit::caption(ui, tr(locale, "Texture pack"));
                ui.add_space(4.0);
                if app.texture_upscale.textures_loading {
                    ui_kit::note(ui, tr(locale, "Loading textures…"));
                } else if let Some(error) = &app.texture_upscale.textures_error {
                    ui_kit::body_text(ui, error);
                    ui.add_space(6.0);
                    ui_kit::note(
                        ui,
                        tr(locale, "Only .glb/.gltf models expose their textures here."),
                    );
                } else if app.texture_upscale.textures.is_empty() {
                    ui_kit::body_text(ui, tr(locale, "This model has no textures."));
                } else {
                    let summary = pack_summary(&app.texture_upscale.textures);
                    ui_kit::body_text(
                        ui,
                        &format!(
                            "{} {} · {} {}",
                            summary.embedded_count,
                            tr(locale, "embedded textures"),
                            tr(locale, "Textures up to"),
                            tier_label(summary.general_tier),
                        ),
                    );
                    let busy = app
                        .texture_upscale
                        .selected_model
                        .as_deref()
                        .is_some_and(|path| app.texture_upscale.pack_busy_for(path));
                    if summary.embedded_count == 0 {
                        ui.add_space(4.0);
                        ui_kit::note(ui, tr(locale, "No embedded textures to enhance."));
                    } else if summary.upgradable_count == 0 {
                        ui.add_space(4.0);
                        ui_kit::note(ui, tr(locale, "Already at the 4K maximum."));
                    } else if busy {
                        ui.add_space(4.0);
                        ui_kit::note(
                            ui,
                            tr(locale, "A pack job for this model is already running."),
                        );
                    }
                    ui.add_space(8.0);
                    let enabled = pack_button_enabled(&summary, plugin_ready, busy);
                    if ui_kit::modal_button(
                        ui,
                        icons::SPARKLE,
                        tr(locale, "Generate next tier"),
                        ModalButtonStyle::Primary,
                        width,
                        enabled,
                    ) {
                        generate_pack = true;
                    }
                }

                if !app.texture_upscale.reviews.is_empty() {
                    ui.add_space(8.0);
                    if ui_kit::modal_button(
                        ui,
                        icons::IMAGE,
                        tr(locale, "Review finished pack"),
                        ModalButtonStyle::Primary,
                        width,
                        true,
                    ) {
                        review_requested = true;
                    }
                }
            });
        });
    // Measured content height drives the dynamic window height (no
    // ScrollArea chrome when it fits, which is the normal compact case).
    app.texture_upscale.content_height = scroll.content_size.y;

    if generate_pack {
        let entry = app.texture_upscale.selected_model.clone().and_then(|path| {
            app.assets
                .models
                .iter()
                .find(|model| model.path == path)
                .cloned()
        });
        if let (Some(entry), Some(plugin_path)) = (
            entry,
            crate::editor::plugin_runtime::texture_upscale_library_path(),
        ) {
            let extract = app.extract_dir.clone();
            let disk = crate::editor::texture_upscale::resolve_source_path(
                &entry.path,
                extract.as_deref(),
            );
            // Enqueue only: every file read/parse/decode runs on the
            // worker. The main window closes and the small independent
            // progress modal takes over.
            if let Some(pack_id) = app.texture_upscale.enqueue_pack(
                disk,
                entry.name.clone(),
                entry.path.clone(),
                entry.name.clone(),
                entry.category.clone(),
                plugin_path,
                entry.model_id.clone(),
            ) {
                app.texture_upscale.progress_pack_id = Some(pack_id);
                app.texture_upscale.progress_open = true;
                app.texture_upscale.open = false;
            }
        }
    }
    if review_requested {
        app.texture_upscale.review_open = true;
    }
}

/// Small independent progress modal for the running pack. Closing it with
/// the native X only hides it (the pack keeps running in the background);
/// the Cancel button is what actually cancels the pack.
pub(crate) fn show_progress_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    app.texture_upscale.poll();
    let locale = app.cli.locale;
    let pack_snapshot = app.texture_upscale.progress_pack().map(|pack| {
        (
            pack.id,
            pack.model_name.clone(),
            pack.done,
            pack.total,
            pack.current_label.clone(),
            pack.current_percent,
            pack.state.clone(),
        )
    });
    let mut cancel_pack = false;
    // Measured from the inner `min_rect` (+ `modal_panel` margins 16+16
    // below), not the panel response rect: the latter is clipped by the
    // current window height and would be a false fixed point.
    let mut measured_height = 0.0;

    ui_kit::modal_panel(ui, |ui| {
        let Some((pack_id, model_name, done, total, current_label, percent, state)) =
            pack_snapshot.clone()
        else {
            ui_kit::modal_title(ui, tr(locale, "Enhance texture pack"));
            ui.add_space(4.0);
            ui_kit::body_text(ui, tr(locale, "No pack is running."));
            measured_height = ui.min_rect().height();
            return;
        };

        ui_kit::modal_title(
            ui,
            &format!("{}\n{model_name}", tr(locale, "Improving texture of:")),
        );
        ui.add_space(4.0);
        let phase = match &state {
            PackState::Failed(_) => tr(locale, "Error"),
            PackState::Cancelled => tr(locale, "Cancelled"),
            PackState::Running if percent >= 50 => tr(locale, "Running on GPU (Real-ESRGAN)…"),
            _ => tr(locale, "Preparing…"),
        };
        let mut status = format!("{phase} · {done}/{total}");
        if let Some(current) = &current_label {
            status = format!("{status} · {current}");
        }
        ui_kit::body_text(ui, &status);
        ui.add_space(4.0);
        let fraction = if total == 0 {
            0.0
        } else {
            done as f32 / total as f32
        };
        ui.add(
            egui::ProgressBar::new(fraction)
                .desired_width(ui.available_width())
                .text(format!("{done}/{total}")),
        );
        if !matches!(state, PackState::Failed(_) | PackState::Cancelled) {
            ui.add_space(6.0);
            ui_kit::note(
                ui,
                tr(
                    locale,
                    "Closing this window does not cancel the pack; it keeps running in the background.",
                ),
            );
        }
        // The native X hides this window, so only the running states need
        // an action row: Cancel pack (the X does not cancel).
        if matches!(state, PackState::Queued | PackState::Running) {
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui_kit::modal_button(
                        ui,
                        icons::X,
                        tr(locale, "Cancel pack"),
                        ModalButtonStyle::Danger,
                        140.0,
                        true,
                    ) {
                        cancel_pack = true;
                    }
                });
            });
        }
        let _ = pack_id;
        measured_height = ui.min_rect().height();
    });
    app.texture_upscale.progress_content_height = measured_height + 32.0;

    if cancel_pack && let Some((pack_id, ..)) = &pack_snapshot {
        app.texture_upscale.cancel_pack(*pack_id);
    }
}

/// One review row snapshot for [`show_review_in_window`]: image index
/// (state key), caption, preview handles (full pair + center-crop pair)
/// and source/destination dims, taken before the panel closure borrows
/// the app.
struct ReviewRow {
    image_index: usize,
    caption: String,
    before: egui::TextureHandle,
    after: egui::TextureHandle,
    crop_before: egui::TextureHandle,
    crop_after: egui::TextureHandle,
    src_width: u32,
    src_height: u32,
    dst_width: u32,
    dst_height: u32,
    crop_width: u32,
    crop_height: u32,
}

/// Independent review window: before/after images per texture of the
/// finished pack + Accept pack / Reject.
pub(crate) fn show_review_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    app.texture_upscale.poll();
    let locale = app.cli.locale;
    let Some(pack_id) = app.texture_upscale.reviews.first().map(|r| r.pack_id) else {
        ui_kit::modal_panel(ui, |ui| {
            ui_kit::body_text(
                ui,
                tr(locale, "No finished texture pack is waiting for review."),
            );
        });
        app.texture_upscale.review_open = false;
        return;
    };

    // Cache egui handles per (pack, image) for this window context
    // (cleared on close); loaded once from the in-memory previews.
    {
        let missing: Vec<(usize, egui::ColorImage, egui::ColorImage)> = app.texture_upscale.reviews
            [0]
        .items
        .iter()
        .filter(|item| {
            !app.texture_upscale
                .review_textures
                .contains_key(&(pack_id, item.image_index))
        })
        .map(|item| (item.image_index, item.before.clone(), item.after.clone()))
        .collect();
        for (image_index, before_img, after_img) in missing {
            let before = ui.ctx().load_texture(
                format!("texture_upscale_before_{pack_id}_{image_index}"),
                before_img,
                egui::TextureOptions::LINEAR,
            );
            let after = ui.ctx().load_texture(
                format!("texture_upscale_after_{pack_id}_{image_index}"),
                after_img,
                egui::TextureOptions::LINEAR,
            );
            app.texture_upscale
                .review_textures
                .insert((pack_id, image_index), (before, after));
        }
        // Mirror loop for the center-crop ("100%") pair.
        let missing_crop: Vec<(usize, egui::ColorImage, egui::ColorImage)> =
            app.texture_upscale.reviews[0]
                .items
                .iter()
                .filter(|item| {
                    !app.texture_upscale
                        .review_crop_textures
                        .contains_key(&(pack_id, item.image_index))
                })
                .map(|item| {
                    (
                        item.image_index,
                        item.crop_before.clone(),
                        item.crop_after.clone(),
                    )
                })
                .collect();
        for (image_index, before_img, after_img) in missing_crop {
            let before = ui.ctx().load_texture(
                format!("texture_upscale_crop_before_{pack_id}_{image_index}"),
                before_img,
                egui::TextureOptions::LINEAR,
            );
            let after = ui.ctx().load_texture(
                format!("texture_upscale_crop_after_{pack_id}_{image_index}"),
                after_img,
                egui::TextureOptions::LINEAR,
            );
            app.texture_upscale
                .review_crop_textures
                .insert((pack_id, image_index), (before, after));
        }
    }

    // Snapshot rows before the panel closure.
    let rows: Vec<ReviewRow> = app.texture_upscale.reviews[0]
        .items
        .iter()
        .map(|item| {
            let (before_handle, after_handle) = app
                .texture_upscale
                .review_textures
                .get(&(pack_id, item.image_index))
                .expect("review handles cached above");
            let (crop_before_handle, crop_after_handle) = app
                .texture_upscale
                .review_crop_textures
                .get(&(pack_id, item.image_index))
                .expect("review crop handles cached above");
            let [crop_width, crop_height] = item.crop_before.size;
            ReviewRow {
                image_index: item.image_index,
                caption: pack_part_caption(
                    &item.label,
                    item.src_width,
                    item.src_height,
                    item.dst_width,
                    item.dst_height,
                ),
                before: before_handle.clone(),
                after: after_handle.clone(),
                crop_before: crop_before_handle.clone(),
                crop_after: crop_after_handle.clone(),
                src_width: item.src_width,
                src_height: item.src_height,
                dst_width: item.dst_width,
                dst_height: item.dst_height,
                crop_width: u32::try_from(crop_width).unwrap_or(u32::MAX),
                crop_height: u32::try_from(crop_height).unwrap_or(u32::MAX),
            }
        })
        .collect();
    let (model_name, pending_packs) = {
        let review = &app.texture_upscale.reviews[0];
        (review.model_name.clone(), app.texture_upscale.reviews.len())
    };
    // While the background accept runs, both decisions are disabled:
    // Accept must not double-start and Reject must not race the
    // worker's temp cleanup (the state also guards both).
    let accepting = app.texture_upscale.accepting_pack == Some(pack_id);

    // Paginated review (one texture per page): clamp the stored page
    // against this pack so a stale/short pack can never index past the
    // rows; an empty pack keeps page 0 and no viewer (existing behavior).
    let page = if rows.is_empty() {
        0
    } else {
        app.texture_upscale.review_page.min(rows.len() - 1)
    };
    app.texture_upscale.review_page = page;
    // Accept/Reject render only on the last page (a single-texture pack
    // is therefore decidable immediately); an empty pack shows neither
    // the viewer nor the actions.
    let is_last_page = rows.is_empty() || page + 1 >= rows.len();
    let show_actions = !rows.is_empty() && is_last_page;

    let mut accept = false;
    let mut reject = false;
    let mut go_prev = false;
    let mut go_next = false;
    ui_kit::modal_panel(ui, |ui| {
        // One-line header: the native window title already says the pack
        // finished ("Texture finished", host.rs `modal_title`), so there
        // is no repeated interior title and no backend note. Summary,
        // current-texture caption and page indicator share one
        // `body_text` line (it may wrap to two lines only at very narrow
        // widths; the viewer height below is measured after it renders).
        let summary = format!(
            "«{}» — {} {}",
            model_name,
            rows.len(),
            tr(locale, "enhanced textures"),
        );
        let header = match rows.get(page) {
            Some(row) => format!(
                "{summary} · {} · {} / {}",
                row.caption,
                page + 1,
                rows.len()
            ),
            None => summary,
        };
        ui_kit::body_text(ui, &header);
        if pending_packs > 1 {
            ui.add_space(4.0);
            ui_kit::note(
                ui,
                &format!(
                    "{} {} {}",
                    pending_packs,
                    tr(locale, "textures are waiting for review."),
                    tr(locale, "Accepting or rejecting moves to the next one."),
                ),
            );
        }

        // View mode toggle: full images vs center square crop at native
        // resolution ("100%"). Rendered BEFORE the viewer-height capture
        // below, so its row always shrinks the viewer instead of clipping
        // the actions; the reserves below stay unchanged.
        ui.add_space(4.0);
        let mut crop_mode = app.texture_upscale.review_crop;
        let mode_options = [
            (tr(locale, "Full"), !crop_mode),
            (tr(locale, "100%"), crop_mode),
        ];
        if let Some(index) = ui_kit::tier_row_choice(ui, &mode_options, tr(locale, "Zoom")) {
            crop_mode = index == 1;
            app.texture_upscale.review_crop = crop_mode;
        }

        // Capture the remaining height AFTER header + toggle: minus the
        // page-dependent reserve (last page only reserves the actions
        // strip below the viewer), the single viewer fills whatever the
        // (maximized) window offers — square textures fill the height,
        // wide ones the width (aspect-fit inside the widget).
        let below_viewer_reserve = if show_actions {
            REVIEW_LAST_PAGE_ACTIONS_RESERVE
        } else {
            REVIEW_NON_LAST_PAGE_RESERVE
        };
        let viewer_max_height = (ui.available_height() - below_viewer_reserve).max(0.0);
        if let Some(row) = rows.get(page) {
            // Viewer row: [Previous slot | viewer | Next slot], top-aligned
            // so the row is exactly the fitted viewer height; each side
            // slot is that height and centers its 30px button vertically
            // (the Next slot stays empty on the last page).
            // The viewer width is what remains after reserving both slots
            // and the two horizontal item gaps explicitly, so the side
            // buttons never overlap the draggable image rect.
            let gap_x = ui.spacing().item_spacing.x;
            let viewer_width =
                (ui.available_width() - 2.0 * REVIEW_NAV_WIDTH - 2.0 * gap_x).max(0.0);
            let [preview_w, preview_h] = if crop_mode {
                row.crop_before.size()
            } else {
                row.before.size()
            };
            let viewer_height = if preview_w > 0
                && preview_h > 0
                && viewer_width > 0.0
                && viewer_max_height > 0.0
            {
                // Same aspect-fit the widget applies (before-preview size
                // drives it), so the side slots match the painted image.
                let scale =
                    (viewer_width / preview_w as f32).min(viewer_max_height / preview_h as f32);
                preview_h as f32 * scale
            } else {
                viewer_max_height
            };
            ui.add_space(8.0);
            ui_kit::top_row(ui, |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(REVIEW_NAV_WIDTH, viewer_height),
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        if ui_kit::modal_button(
                            ui,
                            icons::ARROW_LEFT,
                            tr(locale, "Previous"),
                            ModalButtonStyle::Secondary,
                            REVIEW_NAV_WIDTH,
                            page > 0,
                        ) {
                            go_prev = true;
                        }
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(viewer_width, viewer_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(viewer_width);
                        // Stable explicit Id for the split widget: without
                        // it, any composition change above the viewer
                        // mid-drag (e.g. the pending-packs note appearing
                        // when another pack finishes) shifts the auto Id,
                        // the drag id no longer matches, and the divider
                        // freezes for the rest of that press.
                        ui.push_id(("split_compare", pack_id, row.image_index), |ui| {
                            let fraction = app
                                .texture_upscale
                                .review_split
                                .entry((pack_id, row.image_index))
                                .or_insert(0.5);
                            let (before, after, before_dims, after_dims) = if crop_mode {
                                (
                                    &row.crop_before,
                                    &row.crop_after,
                                    format!("{}×{}", row.crop_width, row.crop_height),
                                    format!("{}×{}", row.crop_width, row.crop_height),
                                )
                            } else {
                                (
                                    &row.before,
                                    &row.after,
                                    format!("{}×{}", row.src_width, row.src_height),
                                    format!("{}×{}", row.dst_width, row.dst_height),
                                )
                            };
                            ui_kit::split_image_compare(
                                ui,
                                before,
                                after,
                                tr(locale, "Before"),
                                tr(locale, "After"),
                                &before_dims,
                                &after_dims,
                                fraction,
                                viewer_max_height,
                            );
                        });
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(REVIEW_NAV_WIDTH, viewer_height),
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        // No Next at all on the last page (not even a
                        // disabled one); the slot itself stays allocated
                        // so the viewer keeps its width and position.
                        if !is_last_page
                            && ui_kit::modal_button(
                                ui,
                                icons::ARROW_RIGHT,
                                tr(locale, "Next"),
                                ModalButtonStyle::Secondary,
                                REVIEW_NAV_WIDTH,
                                page + 1 < rows.len(),
                            )
                        {
                            go_next = true;
                        }
                    },
                );
            });
        }

        // Accept/Reject only on the last page: a right-aligned pair at
        // the bottom-right of the panel (under the empty Next slot,
        // never centered under the image), with no separator/footer
        // block on any page.
        if show_actions {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Primary first in right_to_left -> lands rightmost.
                    // While accepting, the primary reads "Accepting…"
                    // (same 150px slot, so the footer reserve below the
                    // viewer never changes) and both buttons disable.
                    if ui_kit::modal_button(
                        ui,
                        icons::CHECK,
                        if accepting {
                            tr(locale, "Accepting…")
                        } else {
                            tr(locale, "Accept pack")
                        },
                        ModalButtonStyle::Primary,
                        150.0,
                        !accepting,
                    ) {
                        accept = true;
                    }
                    if ui_kit::modal_button(
                        ui,
                        icons::X,
                        tr(locale, "Reject"),
                        ModalButtonStyle::Secondary,
                        110.0,
                        !accepting,
                    ) {
                        reject = true;
                    }
                });
            });
        }
    });

    if go_prev {
        app.texture_upscale.review_page = page.saturating_sub(1);
    } else if go_next {
        app.texture_upscale.review_page = page + 1;
    }

    if accept {
        // Background only: the click just hands the job to the worker
        // and returns. Success (reimport send + log) and failure (log,
        // review/temps preserved) are drained by `EditorApp::ui` from
        // the state's pending queues once `poll` lands the outcome;
        // only synchronous validation errors surface here.
        if let Err(error) = app.texture_upscale.start_accept_pack(pack_id) {
            app.push_log(
                format!("[Texturas] No se pudo aceptar el pack: {error}"),
                true,
            );
        }
    } else if reject {
        app.texture_upscale.reject_pack(pack_id);
    }
}

fn is_supported_source(path: &str) -> bool {
    let base = path.rsplit('#').next().unwrap_or(path);
    let lower = base.to_ascii_lowercase();
    lower.ends_with(".glb") || lower.ends_with(".gltf")
}
