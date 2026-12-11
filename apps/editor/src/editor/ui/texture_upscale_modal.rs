//! Native windows of the Texture Upscale plugin: the model/texture browser
//! with its background job queue, and the independent before/after review
//! window that appears when a job finishes.
//!
//! Spatial layout (skill `egui-spatial-layout-design`): native-modal
//! surface, skeleton copied from `create_scene_modal.rs` (`modal_panel`,
//! caption stacks, separator + right-aligned footer). The texture/job
//! lists are the only scroll region; header and footer stay fixed.

use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::texture_upscale::{JobState, effective_target_tier, textures_by_tier};

use super::components::{self as ui_kit, ModalButtonStyle};

const REVIEW_IMAGE_MAX: f32 = 310.0;

/// Main plugin window: models -> textures by tier -> job queue.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    app.texture_upscale.poll();
    let locale = app.cli.locale;
    let plugin_ready = crate::editor::plugin_runtime::texture_upscale_ready();
    let backend = app
        .texture_upscale
        .backend_name
        .clone()
        .unwrap_or_else(|| "Real-ESRGAN ncnn-Vulkan (bundle)".to_string());
    let vram_mb = app.texture_upscale.vram_mb;
    let tile_side = app.texture_upscale.tile_side();

    // Default to the first GLB/glTF model so the window never opens empty
    // when the project has imported models.
    if app.texture_upscale.selected_model.is_none()
        && let Some(first) = app
            .assets
            .models
            .iter()
            .find(|model| is_supported_source(&model.path))
    {
        let path = first.path.clone();
        let extract = app.extract_dir.clone();
        app.texture_upscale.select_model(&path, extract.as_deref());
    }

    let mut close = false;
    let mut cancel_job: Option<u64> = None;
    let mut review_requested = false;

    ui_kit::modal_panel(ui, |ui| {
        ui_kit::modal_title(ui, tr(locale, "Texture Upscale"));
        ui.add_space(4.0);
        ui_kit::body_text(
            ui,
            &format!(
                "{}: {} · {} {} MB · {} {} px",
                tr(locale, "Backend"),
                backend,
                tr(locale, "VRAM"),
                vram_mb,
                tr(locale, "Tile"),
                tile_side,
            ),
        );
        ui.add_space(4.0);
        ui_kit::note(
            ui,
            tr(
                locale,
                "Real-ESRGAN runs locally on your GPU through the bundled ncnn-Vulkan binary. Tile size follows the detected VRAM budget.",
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
        let options: Vec<(String, String)> = app
            .assets
            .models
            .iter()
            .filter(|model| is_supported_source(&model.path))
            .map(|model| (model.path.clone(), model.name.clone()))
            .collect();
        if options.is_empty() {
            ui_kit::body_text(ui, tr(locale, "No imported .glb/.gltf models yet."));
        } else if ui_kit::combo_string(
            ui,
            "texture_upscale_model",
            width,
            &options,
            &mut app.texture_upscale.selected_model,
        ) && let Some(selected) = app.texture_upscale.selected_model.clone()
        {
            let extract = app.extract_dir.clone();
            app.texture_upscale
                .select_model(&selected, extract.as_deref());
        }

        ui.add_space(10.0);
        ui_kit::caption(ui, tr(locale, "Target tier"));
        ui.add_space(4.0);
        let tier_options: Vec<(u32, String)> = vec![
            (0, tr(locale, "Auto (next tier)").to_string()),
            (512, "512".to_string()),
            (1024, "1024".to_string()),
            (2048, "2048".to_string()),
            (4096, "4096".to_string()),
        ];
        let _ = ui_kit::combo_u32_labeled(
            ui,
            "texture_upscale_tier",
            width,
            &tier_options,
            &mut app.texture_upscale.target_tier,
        );

        ui.add_space(10.0);
        ui_kit::caption(ui, tr(locale, "Textures by resolution"));
        ui.add_space(4.0);

        // The list is the only scroll region (§2); header/footer stay fixed.
        egui::ScrollArea::vertical()
            .id_salt("texture_upscale_list")
            .max_height(320.0)
            .show(ui, |ui| {
                if let Some(error) = &app.texture_upscale.textures_error {
                    ui_kit::body_text(ui, error);
                    ui.add_space(6.0);
                    ui_kit::note(
                        ui,
                        tr(locale, "Only .glb/.gltf models expose their textures here."),
                    );
                    return;
                }
                if app.texture_upscale.textures.is_empty() {
                    ui_kit::body_text(ui, tr(locale, "This model has no textures."));
                    return;
                }
                let chosen_tier = app.texture_upscale.target_tier;
                let groups = textures_by_tier(&app.texture_upscale.textures);
                let mut enhance: Option<(usize, String, u32, u32, u32, u32, bool)> = None;
                for (tier_side, items) in &groups {
                    ui_kit::caption(ui, &format!("{} ≤ {tier_side}", tr(locale, "Tier")));
                    ui.add_space(4.0);
                    for info in items {
                        let target = effective_target_tier(info, chosen_tier);
                        let enabled =
                            plugin_ready && info.embedded && info.width > 0 && target.is_some();
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui_kit::body_text(
                                    ui,
                                    &format!("{} — {}×{}", info.label, info.width, info.height),
                                );
                                if !info.embedded {
                                    ui_kit::hint(
                                        ui,
                                        tr(locale, "External texture (no embedded copy)"),
                                    );
                                } else if target.is_none() {
                                    ui_kit::hint(ui, tr(locale, "Already at the 4096 ceiling"));
                                }
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui_kit::modal_button(
                                        ui,
                                        icons::SPARKLE,
                                        tr(locale, "Enhance texture"),
                                        ModalButtonStyle::Secondary,
                                        150.0,
                                        enabled,
                                    ) && let Some(tier) = target
                                    {
                                        enhance = Some((
                                            info.index,
                                            info.label.clone(),
                                            info.width,
                                            info.height,
                                            tier,
                                            info.tier_side,
                                            info.embedded,
                                        ));
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                    }
                    ui.add_space(4.0);
                }

                ui.separator();
                ui.add_space(8.0);
                ui_kit::caption(ui, tr(locale, "Jobs"));
                ui.add_space(4.0);
                if app.texture_upscale.jobs.is_empty() {
                    ui_kit::body_text(ui, tr(locale, "No enhancement jobs yet."));
                }
                let job_rows: Vec<(u64, String, String, Option<u32>, bool)> = app
                    .texture_upscale
                    .jobs
                    .iter()
                    .map(|job| {
                        let (state_text, percent, cancellable) = match &job.state {
                            JobState::Queued => (tr(locale, "Queued").to_string(), None, true),
                            JobState::Running { percent } => {
                                // Phase-based progress (the CLI reports no
                                // per-tile percentage): 10 preparing input,
                                // 50 inference running on the GPU.
                                let phase = if *percent < 50 {
                                    tr(locale, "Preparing…")
                                } else {
                                    tr(locale, "Running on GPU (Real-ESRGAN)…")
                                };
                                (phase.to_string(), Some(*percent), true)
                            }
                            JobState::AwaitingReview => {
                                (tr(locale, "Waiting for review").to_string(), None, false)
                            }
                            JobState::Accepted => (tr(locale, "Accepted").to_string(), None, false),
                            JobState::Rejected => (tr(locale, "Rejected").to_string(), None, false),
                            JobState::Failed(_) => (tr(locale, "Failed").to_string(), None, false),
                            JobState::Cancelled => {
                                (tr(locale, "Cancelled").to_string(), None, false)
                            }
                        };
                        (
                            job.id,
                            format!(
                                "{} — {} ({}×{} → {}×{})",
                                job.model_name,
                                job.texture_label,
                                job.src_width,
                                job.src_height,
                                job.dst_width,
                                job.dst_height
                            ),
                            state_text,
                            percent,
                            cancellable,
                        )
                    })
                    .collect();
                for (id, label, state_text, percent, cancellable) in job_rows {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui_kit::body_text(ui, &label);
                            ui_kit::hint(ui, &state_text);
                            if let Some(percent) = percent {
                                ui.add(
                                    egui::ProgressBar::new(percent as f32 / 100.0)
                                        .desired_width(180.0)
                                        .text(format!("{percent}%")),
                                );
                            }
                        });
                        if cancellable {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui_kit::modal_button(
                                        ui,
                                        icons::X,
                                        tr(locale, "Cancel"),
                                        ModalButtonStyle::Secondary,
                                        110.0,
                                        true,
                                    ) {
                                        cancel_job = Some(id);
                                    }
                                },
                            );
                        }
                    });
                    ui.add_space(6.0);
                }

                if let Some((index, label, sw, sh, tier, _, _)) = enhance {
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
                        let (dw, dh) =
                            crate::editor::texture_upscale::target_dimensions(sw, sh, tier);
                        app.texture_upscale.enqueue(
                            disk,
                            index,
                            entry.name.clone(),
                            label,
                            entry.path.clone(),
                            entry.name.clone(),
                            entry.category.clone(),
                            sw,
                            sh,
                            dw,
                            dh,
                            plugin_path,
                        );
                    }
                }
            });

        if !app.texture_upscale.reviews.is_empty() {
            ui.add_space(8.0);
            let width = ui.available_width();
            if ui_kit::modal_button(
                ui,
                icons::IMAGE,
                tr(locale, "Review finished texture"),
                ModalButtonStyle::Primary,
                width,
                true,
            ) {
                review_requested = true;
            }
        }

        ui.add_space(6.0);
        ui_kit::note(
            ui,
            tr(
                locale,
                "Closing this window does not cancel queued jobs; finished textures open their own review window.",
            ),
        );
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
                    close = true;
                }
            });
        });
    });

    if let Some(id) = cancel_job {
        app.texture_upscale.cancel_job(id);
    }
    if review_requested {
        app.texture_upscale.review_open = true;
    }
    if close {
        app.texture_upscale.open = false;
    }
}

/// Independent review window: before/after compare + Accept/Reject.
pub(crate) fn show_review_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    app.texture_upscale.poll();
    let locale = app.cli.locale;
    let Some(job_id) = app.texture_upscale.reviews.first().map(|r| r.job_id) else {
        ui_kit::modal_panel(ui, |ui| {
            ui_kit::body_text(ui, tr(locale, "No finished texture is waiting for review."));
        });
        app.texture_upscale.review_open = false;
        return;
    };

    // Cache egui handles for this window context (cleared on close).
    if !app.texture_upscale.review_textures.contains_key(&job_id) {
        let review = &app.texture_upscale.reviews[0];
        let before = ui.ctx().load_texture(
            format!("texture_upscale_before_{job_id}"),
            review.before.clone(),
            egui::TextureOptions::LINEAR,
        );
        let after = ui.ctx().load_texture(
            format!("texture_upscale_after_{job_id}"),
            review.after.clone(),
            egui::TextureOptions::LINEAR,
        );
        app.texture_upscale
            .review_textures
            .insert(job_id, (before, after));
    }
    let handles = app
        .texture_upscale
        .review_textures
        .get(&job_id)
        .expect("review handles cached above");
    let (before_handle, after_handle) = (handles.0.clone(), handles.1.clone());

    let mut accept = false;
    let mut reject = false;
    ui_kit::modal_panel(ui, |ui| {
        let review = &app.texture_upscale.reviews[0];
        ui_kit::modal_title(ui, tr(locale, "Texture finished"));
        ui.add_space(4.0);
        ui_kit::body_text(
            ui,
            &format!(
                "{} «{}» {} «{}»: {}×{} → {}×{}",
                tr(locale, "Texture"),
                review.texture_label,
                tr(locale, "of model"),
                review.model_name,
                review.src_width,
                review.src_height,
                review.dst_width,
                review.dst_height,
            ),
        );
        ui.add_space(4.0);
        ui_kit::note(
            ui,
            &format!("{}: {}", tr(locale, "Backend"), review.backend),
        );
        if app.texture_upscale.reviews.len() > 1 {
            ui.add_space(4.0);
            ui_kit::note(
                ui,
                &format!(
                    "{} {} {}",
                    app.texture_upscale.reviews.len(),
                    tr(locale, "textures are waiting for review."),
                    tr(locale, "Accepting or rejecting moves to the next one."),
                ),
            );
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.vertical_centered(|ui| {
                ui_kit::caption(ui, tr(locale, "Before"));
                ui.add_space(4.0);
                ui.add(
                    egui::Image::new(&before_handle)
                        .max_width(REVIEW_IMAGE_MAX)
                        .max_height(REVIEW_IMAGE_MAX),
                );
                ui_kit::hint(ui, &format!("{}×{}", review.src_width, review.src_height));
            });
            ui.vertical_centered(|ui| {
                ui_kit::caption(ui, tr(locale, "After"));
                ui.add_space(4.0);
                ui.add(
                    egui::Image::new(&after_handle)
                        .max_width(REVIEW_IMAGE_MAX)
                        .max_height(REVIEW_IMAGE_MAX),
                );
                ui_kit::hint(ui, &format!("{}×{}", review.dst_width, review.dst_height));
            });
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
                    tr(locale, "Accept"),
                    ModalButtonStyle::Primary,
                    130.0,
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
        match app.texture_upscale.accept_review(job_id) {
            Ok((entry_path, entry_name, entry_category)) => {
                app.send_engine(serde_json::json!({
                    "cmd": "load_model_asset",
                    "path": entry_path,
                    "name": entry_name,
                    "category": entry_category,
                }));
                app.push_log(
                    "[Texturas] Textura aceptada: modelo reimportado para rehornear sus tiers"
                        .to_string(),
                    false,
                );
            }
            Err(error) => {
                app.push_log(
                    format!("[Texturas] No se pudo aceptar la textura: {error}"),
                    true,
                );
            }
        }
    } else if reject {
        app.texture_upscale.reject_review(job_id);
    }
}

fn is_supported_source(path: &str) -> bool {
    let base = path.rsplit('#').next().unwrap_or(path);
    let lower = base.to_ascii_lowercase();
    lower.ends_with(".glb") || lower.ends_with(".gltf")
}
