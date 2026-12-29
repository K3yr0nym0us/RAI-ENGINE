use egui::RichText;
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::theme;
use crate::editor::worldgen;

use super::super::widgets;
use super::blueprints::distribute_blueprints;
use super::common::{
    Btn, DANGER_BG, DANGER_TEXT, bootstrap_button, generation_progress, localize_toast, t,
};
use super::terrain::{terrain_configuration, terrain_min_width};
use super::textures::send_surface_textures;

/// Width of the "distribute across the world" panel.
const SCATTER_PANEL_WIDTH: f32 = 320.0;
/// Margin of the window around its content.
const WINDOW_MARGIN: i8 = 12;

/// Sizes reported by a frame of the window.
pub(crate) struct WorldGenWindowSize {
    /// Inner size the content asks for.
    pub window: egui::Vec2,
    /// Width the two panels were laid out in.
    #[cfg_attr(not(test), allow(dead_code))]
    pub layout_width: f32,
    /// Width they really took; wider than `layout_width` means an overflow.
    #[cfg_attr(not(test), allow(dead_code))]
    pub content_width: f32,
}
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) -> WorldGenWindowSize {
    // Sync overrides desde proyecto cargado (persistencia).
    if !app.worldgen.biome_textures_synced {
        app.worldgen.panel.biome_texture_overrides =
            app.project_state.worldgen_biome_textures.clone();
        app.worldgen.panel.biome_footstep_sounds = app
            .project_state
            .worldgen_biome_footsteps
            .clone()
            .unwrap_or_else(rai_engine_core::footsteps::default_biome_footsteps);
        app.worldgen.panel.mud_texture_override = app.project_state.worldgen_mud_texture.clone();
        app.worldgen.panel.mud_footstep_sound = app
            .project_state
            .worldgen_mud_footstep
            .clone()
            .unwrap_or_else(|| rai_engine_core::footsteps::DEFAULT_MUD_FOOTSTEP.to_string());
        let entries: [Vec<worldgen::BiomeScatterEntry>; 4] =
            if let Some(saved) = &app.project_state.worldgen_biome_scatter {
                std::array::from_fn(|i| {
                    saved[i]
                        .iter()
                        .map(|entry| worldgen::BiomeScatterEntry {
                            id: format!("wg-biome-{i}-{}", entry.model_id),
                            model_id: entry.model_id.clone(),
                            rules: worldgen::ScatterRules {
                                max_instances: entry.max_instances,
                                density: entry.density,
                                min_distance: entry.min_distance,
                                altitude_min: entry.altitude_min,
                                altitude_max: entry.altitude_max,
                                max_slope_deg: entry.max_slope_deg,
                                scale_min: entry.scale_min,
                                scale_max: entry.scale_max,
                                random_rotation: entry.random_rotation,
                                cluster_enabled: entry.cluster_enabled,
                                cluster_size: entry.cluster_size,
                                blend_ground: entry.blend_ground,
                                blend_height: entry.blend_height,
                                collision: entry.collision,
                            },
                            customized: entry.customized,
                        })
                        .collect()
                })
            } else {
                worldgen::default_biome_scatter_entries_at_size(app.worldgen.panel.size)
            };
        let mut entries =
            worldgen::normalize_biome_scatter_entries(&entries, &app.worldgen.panel.biomes);
        // Saved projects with an empty list for a biome get its defaults.
        worldgen::seed_empty_biome_scatter_entries_at_size(
            &mut entries,
            app.worldgen.panel.size,
        );
        app.worldgen.panel.biome_scatter_entries = entries;
        app.worldgen.biome_textures_synced = true;
        if app.cli.context.is_3d() {
            let sounds = app.worldgen.panel.biome_footstep_sounds.clone();
            app.send_engine(json!({ "cmd": "set_biome_footsteps", "sounds": sounds }));
            let sound = app.worldgen.panel.mud_footstep_sound.clone();
            app.send_engine(json!({ "cmd": "set_mud_footstep", "sound": sound }));
            send_surface_textures(app);
        }
    }
    if app.worldgen.library_path.is_none() {
        app.worldgen.library_path = crate::editor::plugin_runtime::worldgen_library_path();
    }
    let locale = app.cli.locale;

    // Controles más grandes: `DragValue` y `Slider` toman su altura de
    // `interact_size.y`, y el grosor del rail de `slider_rail_height`.
    ui.spacing_mut().interact_size.y = 26.0;
    ui.spacing_mut().slider_rail_height = 6.0;

    let mut layout_width = 0.0;
    let mut natural_width = 0.0;
    let mut content_size = egui::Vec2::ZERO;
    egui::Frame::new()
        .fill(theme::PANEL_BG)
        .inner_margin(egui::Margin::same(WINDOW_MARGIN))
        .show(ui, |ui| {
            // Both axes: scrolls only when the screen cannot hold the content.
            let scroll = egui::ScrollArea::both()
                .id_salt("worldgen_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let gap = ui.spacing().item_spacing.x;
                    natural_width = terrain_min_width(ui, locale) + gap + SCATTER_PANEL_WIDTH;
                    layout_width = natural_width.max(ui.available_width());
                    ui.set_width(layout_width);
                    if app.worldgen.library_path.is_none() {
                        egui::Frame::new()
                            .fill(DANGER_BG)
                            .corner_radius(4)
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.label(RichText::new(t(locale, "Install the World Generator plugin first")).size(12.0).color(DANGER_TEXT));
                            });
                        ui.add_space(8.0);
                    }

                    // Los dos paneles van en la misma fila, como en el diseño
                    // original: terreno a la izquierda, blueprints a la derecha.
                    widgets::top_row(ui, |ui| {
                        let terrain_width = layout_width - gap - SCATTER_PANEL_WIDTH;
                        ui.allocate_ui_with_layout(
                            egui::vec2(terrain_width, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| terrain_configuration(ui, app),
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(SCATTER_PANEL_WIDTH, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| distribute_blueprints(ui, app),
                        );
                    });

                    if let Some(generation) = app.worldgen.generation {
                        ui.add_space(6.0);
                        generation_progress(ui, locale, generation);
                    }

                    ui.add_space(10.0);
                    widgets::top_row(ui, |ui| {
                        let label = if app.worldgen.distributing {
                            t(locale, "Distributing blueprints.")
                        } else if let Some(generation) = app.worldgen.generation {
                            match generation.phase {
                                worldgen::GenerationPhase::Scan => {
                                    if generation.total > 0 {
                                        format!("{} {}/{}", t(locale, "Scanning columns."), generation.completed, generation.total)
                                    } else {
                                        t(locale, "Scanning columns.")
                                    }
                                }
                                worldgen::GenerationPhase::Mesh => format!(
                                    "{} {}/{}", t(locale, "Generating world."), generation.completed, generation.total),
                            }
                        } else {
                            t(locale, "Generate world and distribute blueprints")
                        };
                        let busy = app.worldgen.inputs_locked();
                        // Botón principal flexible + Stop/Clear fijos.
                        let side_width = 90.0;
                        let gap = ui.spacing().item_spacing.x;
                        let generate_width =
                            (ui.available_width() - side_width * 2.0 - gap * 2.0 - 12.0).max(160.0);
                        if bootstrap_button(ui, icons::PLAY, &label, Btn::Primary, generate_width, !busy, busy)
                        {
                            match app.worldgen.library_path.clone() {
                                None => app.worldgen.show_toast(
                                    worldgen::WorldGenToastKind::Error,
                                    t(locale, "Install the World Generator plugin first"),
                                ),
                                Some(path) => {
                                    app.worldgen.finish_handled = false;
                                    app.worldgen.clear_distribution();
                                    app.worldgen.toast = None;
                                    app.worldgen.generation = Some(worldgen::Generation {
                                        completed: 0, total: 0, phase: worldgen::GenerationPhase::Scan,
                                    });
                                    app.send_engine(json!({ "cmd": "world_gen_set_library_path", "path": path }));
                                    let config = app.worldgen.panel.config_json();
                                    app.send_engine(json!({ "cmd": "world_gen_set_config", "config_json": config }));
                                    app.send_engine(json!({
                                        "cmd": "world_gen_start",
                                        "replace_world": app.worldgen.panel.replace_world,
                                    }));
                                    app.worldgen.preload_scatter_models(&app.assets.models);
                                }
                            }
                        }
                        if bootstrap_button(ui, icons::STOP, &t(locale, "Stop"),
                            Btn::OutlineSecondary, side_width, busy, false)
                        {
                            app.worldgen.finish_handled = true;
                            app.worldgen.clear_distribution();
                            app.worldgen.generation = None;
                            app.worldgen.show_toast(
                                worldgen::WorldGenToastKind::Info,
                                t(locale, "Generation cancelled"),
                            );
                            app.send_engine(json!({ "cmd": "world_gen_stop" }));
                        }
                        if bootstrap_button(ui, icons::TRASH, &t(locale, "Clear"),
                            Btn::OutlineDanger, side_width,
                            app.worldgen.world_generated && !busy, false)
                        {
                            app.worldgen.world_generated = false;
                            app.worldgen.show_toast(
                                worldgen::WorldGenToastKind::Info,
                                t(locale, "World cleared"),
                            );
                            app.send_engine(json!({ "cmd": "world_gen_reset" }));
                        }
                    });
                });
            content_size = scroll.content_size;
        });

    let toast_expired = if let Some(toast) = app.worldgen.toast.as_mut() {
        let kind = match toast.kind {
            worldgen::WorldGenToastKind::Success => widgets::ToastKind::Success,
            worldgen::WorldGenToastKind::Error => widgets::ToastKind::Error,
            worldgen::WorldGenToastKind::Info => widgets::ToastKind::Info,
        };
        let message = localize_toast(locale, &toast.message);
        !widgets::floating_toast(ui, kind, &message, &mut toast.start_time)
    } else {
        false
    };
    if toast_expired {
        app.worldgen.toast = None;
    }

    worldgen::flush_commands(app);

    let margins = f32::from(WINDOW_MARGIN) * 2.0;
    let scroll_bar = ui.spacing().scroll.allocated_width();
    WorldGenWindowSize {
        window: egui::vec2(
            natural_width + margins + scroll_bar,
            content_size.y + margins,
        ),
        layout_width,
        content_width: content_size.x,
    }
}

#[cfg(test)]
mod tests;
