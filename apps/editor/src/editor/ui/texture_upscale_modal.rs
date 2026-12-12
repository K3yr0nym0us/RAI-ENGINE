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

const REVIEW_IMAGE_MAX_HEIGHT: f32 = 120.0;
const REVIEW_IMAGE_MAX_WIDTH: f32 = 300.0;
const REVIEW_LIST_MAX_HEIGHT: f32 = 360.0;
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
    let mut close_progress = false;

    ui_kit::modal_panel(ui, |ui| {
        let Some((pack_id, model_name, done, total, current_label, percent, state)) =
            pack_snapshot.clone()
        else {
            ui_kit::modal_title(ui, tr(locale, "Enhance texture pack"));
            ui.add_space(4.0);
            ui_kit::body_text(ui, tr(locale, "No pack is running."));
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui_kit::modal_button(
                        ui,
                        icons::X,
                        tr(locale, "Close"),
                        ModalButtonStyle::Secondary,
                        110.0,
                        true,
                    ) {
                        close_progress = true;
                    }
                });
            });
            return;
        };

        ui_kit::modal_title(ui, &model_name);
        ui.add_space(4.0);
        let phase = match &state {
            PackState::Failed(_) => tr(locale, "Failed"),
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
        if let PackState::Failed(message) = &state {
            ui.add_space(4.0);
            ui_kit::note(ui, message);
        }
        ui.add_space(6.0);
        ui_kit::note(
            ui,
            tr(
                locale,
                "Closing this window does not cancel the pack; it keeps running in the background.",
            ),
        );
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if matches!(state, PackState::Queued | PackState::Running) {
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
                } else if ui_kit::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Close"),
                    ModalButtonStyle::Secondary,
                    110.0,
                    true,
                ) {
                    close_progress = true;
                }
            });
        });
        let _ = pack_id;
    });

    if cancel_pack && let Some((pack_id, ..)) = &pack_snapshot {
        app.texture_upscale.cancel_pack(*pack_id);
    }
    if close_progress {
        app.texture_upscale.progress_open = false;
    }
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
    }

    // Snapshot rows (caption + handles + dims) before the panel closure.
    let rows: Vec<(
        String,
        egui::TextureHandle,
        egui::TextureHandle,
        u32,
        u32,
        u32,
        u32,
    )> = app.texture_upscale.reviews[0]
        .items
        .iter()
        .map(|item| {
            let (before_handle, after_handle) = app
                .texture_upscale
                .review_textures
                .get(&(pack_id, item.image_index))
                .expect("review handles cached above");
            (
                pack_part_caption(
                    &item.label,
                    item.src_width,
                    item.src_height,
                    item.dst_width,
                    item.dst_height,
                ),
                before_handle.clone(),
                after_handle.clone(),
                item.src_width,
                item.src_height,
                item.dst_width,
                item.dst_height,
            )
        })
        .collect();
    let (model_name, backend, pending_packs) = {
        let review = &app.texture_upscale.reviews[0];
        (
            review.model_name.clone(),
            review.backend.clone(),
            app.texture_upscale.reviews.len(),
        )
    };

    let mut accept = false;
    let mut reject = false;
    ui_kit::modal_panel(ui, |ui| {
        ui_kit::modal_title(ui, tr(locale, "Texture pack finished"));
        ui.add_space(4.0);
        ui_kit::body_text(
            ui,
            &format!(
                "«{}» — {} {}",
                model_name,
                rows.len(),
                tr(locale, "enhanced textures"),
            ),
        );
        ui.add_space(4.0);
        ui_kit::note(ui, &format!("{}: {}", tr(locale, "Backend"), backend));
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

        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .id_salt("texture_upscale_review_items")
            .max_height(REVIEW_LIST_MAX_HEIGHT)
            .show(ui, |ui| {
                for (caption, before_handle, after_handle, sw, sh, dw, dh) in &rows {
                    ui_kit::caption(ui, caption);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.vertical_centered(|ui| {
                            ui_kit::caption(ui, tr(locale, "Before"));
                            ui.add_space(4.0);
                            ui.add(
                                egui::Image::new(before_handle)
                                    .max_width(REVIEW_IMAGE_MAX_WIDTH)
                                    .max_height(REVIEW_IMAGE_MAX_HEIGHT),
                            );
                            ui_kit::hint(ui, &format!("{sw}×{sh}"));
                        });
                        ui.vertical_centered(|ui| {
                            ui_kit::caption(ui, tr(locale, "After"));
                            ui.add_space(4.0);
                            ui.add(
                                egui::Image::new(after_handle)
                                    .max_width(REVIEW_IMAGE_MAX_WIDTH)
                                    .max_height(REVIEW_IMAGE_MAX_HEIGHT),
                            );
                            ui_kit::hint(ui, &format!("{dw}×{dh}"));
                        });
                    });
                    ui.add_space(8.0);
                }
            });

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Primary first in right_to_left -> lands rightmost.
                if ui_kit::modal_button(
                    ui,
                    icons::CHECK,
                    tr(locale, "Accept pack"),
                    ModalButtonStyle::Primary,
                    150.0,
                    true,
                ) {
                    accept = true;
                }
                if ui_kit::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Reject"),
                    ModalButtonStyle::Secondary,
                    110.0,
                    true,
                ) {
                    reject = true;
                }
            });
        });
    });

    if accept {
        match app.texture_upscale.accept_pack(pack_id) {
            Ok((entry_path, entry_name, entry_category)) => {
                app.send_engine(serde_json::json!({
                    "cmd": "load_model_asset",
                    "path": entry_path,
                    "name": entry_name,
                    "category": entry_category,
                }));
                app.push_log(
                    "[Texturas] Pack aceptado: modelo reimportado para rehornear sus tiers"
                        .to_string(),
                    false,
                );
            }
            Err(error) => {
                app.push_log(
                    format!("[Texturas] No se pudo aceptar el pack: {error}"),
                    true,
                );
            }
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
