use egui::RichText;
use egui_phosphor::regular as icons;
use rai_plugin_api::worldgen_limits::WorldFeature;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::theme;
use crate::editor::worldgen;

use super::super::widgets;
use super::common::{SIDE_PANEL_MIN_HEIGHT, count_slider, fieldset, slider, t};
use super::textures::{
    BiomeTextureAction, MUD_SLOT, biome_texture_card, biome_texture_name, change_biome_texture,
    set_biome_texture_override,
};

/// Width the panel was designed for.
const TERRAIN_MIN_WIDTH: f32 = 760.0;
/// Margin and stroke of its fieldset frame, both sides.
const FIELDSET_INSET: f32 = 18.0;
/// Small switch laid over a biome card.
const SWITCH_WIDTH: f32 = 30.0;
const SWITCH_HEIGHT: f32 = 16.0;
/// Narrowest share slider that can still be dragged.
const MIN_SHARE_SLIDER_WIDTH: f32 = 60.0;
/// Narrowest biome column.
const MIN_BIOME_COLUMN_WIDTH: f32 = 160.0;
/// Narrowest snow and mud card. Longer translated names widen them.
const SURFACE_WIDTH: f32 = 130.0;
/// Extra horizontal gap between the two terrain toggle groups.
const SWITCH_GROUP_GAP: f32 = 16.0;
/// Biome index of the desert.
const DESERT: usize = 3;
/// Temp memory key of [`TopBoxes`].
pub(super) const TOP_BOXES_ID: &str = "worldgen_top_boxes";
/// Temp memory key of the width the top row leaves unused.
pub(super) const TOP_ROW_UNUSED_ID: &str = "worldgen_top_row_unused";

/// Heights of the two boxes of the top row.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct TopBoxes {
    pub left: f32,
    pub right: f32,
    /// Height of the right box without the space between its rows.
    pub right_natural: f32,
}

/// Width of the text of a card name.
fn name_width(ui: &egui::Ui, locale: crate::editor::cli::Locale, slot: usize) -> f32 {
    ui.painter()
        .layout_no_wrap(
            biome_texture_name(slot, locale),
            egui::FontId::proportional(widgets::OVERLAY_LABEL_SIZE),
            theme::TEXT,
        )
        .size()
        .x
}

/// Width of each of the two surface cards: name and change button.
fn surface_width(ui: &egui::Ui, locale: crate::editor::cli::Locale) -> f32 {
    let extra = ui.spacing().item_spacing.x
        + widgets::OVERLAY_BUTTON_SIZE
        + widgets::IMAGE_CARD_PADDING.x * 2.0;
    [worldgen::SNOW_BIOME, MUD_SLOT]
        .into_iter()
        .map(|slot| name_width(ui, locale, slot) + extra)
        .fold(SURFACE_WIDTH, f32::max)
}

/// Narrowest width at which the panel holds its content with the current
/// translations: the three biome cards and the two surface cards in a row.
pub(super) fn terrain_min_width(ui: &egui::Ui, locale: crate::editor::cli::Locale) -> f32 {
    let gap = ui.spacing().item_spacing.x;
    let padding = widgets::IMAGE_CARD_PADDING.x * 2.0;
    let name = worldgen::GROUND_BIOMES
        .into_iter()
        .map(|slot| name_width(ui, locale, slot))
        .fold(0.0, f32::max);
    // Switch, name and change button.
    let top_row = SWITCH_WIDTH + name + widgets::OVERLAY_BUTTON_SIZE + gap * 2.0 + padding;
    // Slider, percentage and config button.
    let bottom_row = MIN_SHARE_SLIDER_WIDTH
        + widgets::OVERLAY_FIGURE_WIDTH
        + widgets::OVERLAY_BUTTON_SIZE
        + gap * 2.0
        + padding;
    let column = top_row.max(bottom_row).max(MIN_BIOME_COLUMN_WIDTH);
    let surface = surface_width(ui, locale);
    (column * 3.0 + surface * 2.0 + gap * 4.0 + FIELDSET_INSET).max(TERRAIN_MIN_WIDTH)
}

/// Opens the texture choice of a card.
fn change_button(ui: &mut egui::Ui, locale: crate::editor::cli::Locale) -> bool {
    widgets::overlay_icon_button(ui, icons::ARROWS_CLOCKWISE, tr(locale, "Change texture"))
}

/// Opens the sound window of a card.
fn config_button(ui: &mut egui::Ui, locale: crate::editor::cli::Locale) -> bool {
    widgets::overlay_icon_button(ui, icons::GEAR, tr(locale, "Configure sound"))
}

pub(super) fn terrain_configuration(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let mut texture_actions: Vec<BiomeTextureAction> = Vec::new();
    let mut sound_slot = None;
    {
        let panel = &mut app.worldgen.panel;

        fieldset(
            ui,
            &t(locale, "Terrain configuration"),
            true,
            SIDE_PANEL_MIN_HEIGHT,
            |ui| {
                // Los dos cuadros acaban a la misma altura: se iguala con la
                // altura natural del derecho medida en el frame anterior.
                let heights_id = egui::Id::new(TOP_BOXES_ID);
                let previous = ui
                    .data(|data| data.get_temp::<TopBoxes>(heights_id))
                    .unwrap_or_default();
                let mut boxes = previous;
                let top = widgets::top_row(ui, |ui| {
                    // `col-6` cada uno: 50 % del ancho del panel, con el gap
                    // descontado para que no quede hueco a la derecha.
                    let gap = ui.spacing().item_spacing.x;
                    let half = (ui.available_width() - gap) / 2.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(half, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(half);
                            fieldset(ui, &t(locale, "Size settings"), false, 0.0, |ui| {
                                ui.label(
                                    RichText::new(t(locale, "Seed"))
                                        .size(11.0)
                                        .color(theme::TEXT_MUTED),
                                );
                                widgets::top_row(ui, |ui| {
                                    ui.add_sized(
                                        egui::vec2(112.0, 24.0),
                                        egui::DragValue::new(&mut panel.seed)
                                            .range(0..=u32::MAX)
                                            .speed(1.0),
                                    );
                                    if ui
                                        .button(icons::ARROWS_CLOCKWISE)
                                        .on_hover_text(t(locale, "New random seed"))
                                        .clicked()
                                    {
                                        let mut bytes = [0u8; 4];
                                        if getrandom::fill(&mut bytes).is_ok() {
                                            panel.seed = u32::from_le_bytes(bytes);
                                        }
                                    }
                                });
                                let mut size = panel.size as f32;
                                slider(
                                    ui,
                                    &t(locale, "World size (m)"),
                                    &mut size,
                                    worldgen::SIZE_MIN as f32,
                                    worldgen::SIZE_MAX as f32,
                                    8.0,
                                    " m",
                                );
                                let new_size = size.round() as u32;
                                if new_size != panel.size {
                                    let current = std::mem::take(panel);
                                    *panel = current.clamp_to_size(new_size);
                                }
                                let mut voxel = panel.voxel_size;
                                slider(
                                    ui,
                                    &t(locale, "Voxel size (m)"),
                                    &mut voxel,
                                    0.25,
                                    4.0,
                                    0.25,
                                    " m",
                                );
                                panel.voxel_size = voxel;
                                // Un `add_space` final no agrandaría el marco.
                                ui.expand_to_include_y(
                                    ui.min_rect().top() + previous.right_natural,
                                );
                                boxes.left = ui.min_rect().height();
                            });
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(half, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(half);
                            fieldset(ui, &t(locale, "Terrain elements"), false, 0.0, |ui| {
                                let size = panel.size;
                                let cap = |feature| worldgen::feature_cap(feature, size);
                                let fields: [(&str, &str, &mut u32, u32); 6] = [
                                    (
                                        icons::MOUNTAINS,
                                        &t(locale, "Mountains"),
                                        &mut panel.mountains,
                                        cap(WorldFeature::Mountains),
                                    ),
                                    (
                                        icons::TREE_EVERGREEN,
                                        &t(locale, "Hills"),
                                        &mut panel.hills,
                                        cap(WorldFeature::Hills),
                                    ),
                                    (
                                        icons::SUN_HORIZON,
                                        &t(locale, "Plains"),
                                        &mut panel.plains,
                                        cap(WorldFeature::Plains),
                                    ),
                                    (
                                        icons::DROP_SIMPLE,
                                        &t(locale, "Lakes"),
                                        &mut panel.lakes,
                                        cap(WorldFeature::Lakes),
                                    ),
                                    (
                                        icons::WAVES,
                                        &t(locale, "Rivers"),
                                        &mut panel.rivers,
                                        cap(WorldFeature::Rivers),
                                    ),
                                    (
                                        icons::FALLOUT_SHELTER,
                                        &t(locale, "Caves"),
                                        &mut panel.caves,
                                        cap(WorldFeature::Caves),
                                    ),
                                ];
                                let mut iter = fields.into_iter();
                                let spacer = if previous.right_natural > 0.0 {
                                    (boxes.left - previous.right_natural).max(0.0)
                                } else {
                                    0.0
                                };
                                for row in 0..2 {
                                    if row == 1 {
                                        ui.add_space(spacer);
                                    }
                                    widgets::top_row(ui, |ui| {
                                        // Calcular la columna una sola vez y
                                        // descontar el espaciado entre columnas:
                                        // si no, 3 columnas ocupan más que el
                                        // ancho disponible y se corta el lado.
                                        let gap = ui.spacing().item_spacing.x;
                                        let col = (ui.available_width() - gap * 2.0) / 3.0;
                                        for _col in 0..3 {
                                            if let Some((icon, label, value, max)) = iter.next() {
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(col, 0.0),
                                                    egui::Layout::top_down(egui::Align::Min),
                                                    |ui| {
                                                        ui.set_width(col);
                                                        count_slider(
                                                            ui, locale, icon, label, value, max,
                                                        )
                                                    },
                                                );
                                            }
                                        }
                                    });
                                }
                                boxes.right = ui.min_rect().height();
                                boxes.right_natural = boxes.right - spacer;
                            });
                        },
                    );
                });
                let top_right = top.response.rect.right();
                ui.data_mut(|data| data.insert_temp(heights_id, boxes));
                if (boxes.right_natural - previous.right_natural).abs() > 0.5 {
                    ui.ctx().request_repaint();
                }

                let radius = worldgen::size_to_radius(panel.size);
                let biome_slots = worldgen::max_biome_slots(radius);
                ui.add_space(10.0);
                ui.label(
                    RichText::new(t(locale, "Biomes"))
                        .size(17.5)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.label(
                    RichText::new(
                        t(locale, "This size fits up to {n} biomes")
                            .replace("{n}", &biome_slots.to_string()),
                    )
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
                );
                ui.add_space(6.0);
                let enabled_count = worldgen::GROUND_BIOMES
                    .iter()
                    .filter(|index| panel.biomes[**index])
                    .count();
                let names = [
                    t(locale, "Grassland"),
                    t(locale, "Forest"),
                    t(locale, "Snow"),
                    t(locale, "Desert"),
                ];
                let mut biomes = panel.biomes;
                let mut shares = panel.biome_shares;
                let mut enabled_biome = None;
                widgets::top_row(ui, |ui| {
                    let gap = ui.spacing().item_spacing.x;
                    let surface = surface_width(ui, locale);
                    let column = (ui.available_width() - gap * 4.0 - surface * 2.0) / 3.0;
                    for index in worldgen::GROUND_BIOMES {
                        ui.allocate_ui_with_layout(
                            egui::vec2(column, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                let texture_missing = matches!(
                                    panel.biome_texture_overrides.get(index),
                                    Some(Some(path)) if path.is_empty()
                                );
                                if texture_missing && biomes[index] {
                                    biomes[index] = false;
                                    shares = worldgen::normalize_biome_shares(&shares, &biomes);
                                } else if texture_missing {
                                    biomes[index] = false;
                                }
                                let at_cap = !biomes[index] && enabled_count >= biome_slots;
                                // Solo los controles deshabilitados llevan tooltip,
                                // explicando el motivo.
                                let switch_hint = if texture_missing {
                                    tr(locale, "Assign or restore a texture to enable this biome")
                                        .to_owned()
                                } else if at_cap {
                                    t(locale, "Biome limit reached for this world size")
                                } else {
                                    String::new()
                                };
                                let share_locked = !biomes[index] || enabled_count <= 1;
                                let slider_hint = if share_locked {
                                    if !biomes[index] {
                                        t(locale, "Enable the biome to adjust its share")
                                    } else {
                                        t(locale, "With only one biome enabled the share is fixed")
                                    }
                                } else {
                                    String::new()
                                };

                                let (areas, action) =
                                    biome_texture_card(ui, &*panel, index, locale, !biomes[index]);
                                texture_actions.extend(action);
                                widgets::image_card_row(
                                    ui,
                                    areas.top,
                                    |ui| {
                                        if change_button(ui, locale) {
                                            texture_actions.push(BiomeTextureAction::Change(index));
                                        }
                                    },
                                    |ui| {
                                        ui.add_enabled_ui(!at_cap && !texture_missing, |ui| {
                                            if widgets::switch_value_sized(
                                                ui,
                                                &mut biomes[index],
                                                SWITCH_WIDTH,
                                                SWITCH_HEIGHT,
                                                &switch_hint,
                                            ) {
                                                shares = worldgen::toggle_biome_share(
                                                    &shares, &biomes, index,
                                                );
                                                if biomes[index] {
                                                    enabled_biome = Some(index);
                                                }
                                            }
                                        });
                                        widgets::overlay_label(ui, &names[index], biomes[index]);
                                    },
                                );
                                let figure = format!("{}%", shares[index]);
                                widgets::image_card_row(
                                    ui,
                                    areas.bottom,
                                    |ui| {
                                        if config_button(ui, locale) {
                                            sound_slot = Some(index);
                                        }
                                        widgets::overlay_figure(ui, &figure);
                                    },
                                    |ui| {
                                        let slider = ui.add_enabled_ui(!share_locked, |ui| {
                                            let mut share = shares[index] as f32;
                                            if widgets::range_slider_no_tooltip(
                                                ui,
                                                &mut share,
                                                0.0,
                                                100.0,
                                                1.0,
                                                theme::CONTROL_BLUE,
                                            ) {
                                                // El desierto se detiene en el
                                                // tope que deja el agua.
                                                let mut value = share.round() as u32;
                                                if index == DESERT {
                                                    value = value.min(panel.desert_cap());
                                                }
                                                if value != shares[index] {
                                                    shares = worldgen::rebalance_biome_shares(
                                                        &shares, &biomes, index, value,
                                                    );
                                                }
                                            }
                                        });
                                        if !slider_hint.is_empty() {
                                            let _ = ui
                                                .interact(
                                                    slider.response.rect,
                                                    ui.id().with(("biome_share_hint", index)),
                                                    egui::Sense::hover(),
                                                )
                                                .on_hover_text(slider_hint);
                                        }
                                    },
                                );
                                // Al final de la columna: no desalinea las filas.
                                if index == DESERT && biomes[DESERT] {
                                    let cap = panel.desert_cap();
                                    if cap < worldgen::DESERT_SHARE_MAX && shares[DESERT] >= cap {
                                        widgets::hint(
                                            ui,
                                            tr(locale, "Limited by rivers and lakes"),
                                        );
                                    }
                                }
                            },
                        );
                    }
                    // Nieve y lodo: solo textura y sonido, sin porcentaje.
                    for slot in [worldgen::SNOW_BIOME, MUD_SLOT] {
                        ui.allocate_ui_with_layout(
                            egui::vec2(surface, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                let (areas, action) =
                                    biome_texture_card(ui, &*panel, slot, locale, false);
                                texture_actions.extend(action);
                                widgets::image_card_row(
                                    ui,
                                    areas.top,
                                    |ui| {
                                        if change_button(ui, locale) {
                                            texture_actions.push(BiomeTextureAction::Change(slot));
                                        }
                                    },
                                    |ui| {
                                        let name = biome_texture_name(slot, locale);
                                        widgets::overlay_label(ui, &name, true);
                                    },
                                );
                                widgets::image_card_row(
                                    ui,
                                    areas.bottom,
                                    |ui| {
                                        if config_button(ui, locale) {
                                            sound_slot = Some(slot);
                                        }
                                    },
                                    |_| {},
                                );
                            },
                        );
                    }
                });
                // Más agua, menos desierto: el sobrante pasa a los demás.
                // Sin otro bioma y con la pradera sin textura no hay a quién darlo.
                let grass_missing = matches!(
                    &panel.biome_texture_overrides[0],
                    Some(path) if path.is_empty()
                );
                if !grass_missing || biomes[..worldgen::SNOW_BIOME].contains(&true) {
                    worldgen::limit_desert_share(&mut shares, &mut biomes, panel.desert_cap());
                }
                panel.biomes = biomes;
                panel.biome_shares = shares;
                let mut entries = worldgen::normalize_biome_scatter_entries(
                    &panel.biome_scatter_entries,
                    &panel.biomes,
                );
                // Enabling a biome whose list is empty seeds its default models.
                if let Some(biome) = enabled_biome
                    && entries[biome].is_empty()
                {
                    entries[biome] = worldgen::default_biome_scatter_entries_for_biome_at_size(
                        biome, panel.size,
                    );
                }
                panel.biome_scatter_entries = entries;
                ui.label(
                    RichText::new(
                        t(
                            locale,
                            "Enabled biomes always add up to 100% of the ground, at least {n}% each",
                        )
                        .replace("{n}", &worldgen::MIN_BIOME_SHARE.to_string()),
                    )
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
                );

                // Casilla dentro del bloque de biomas, separada por una línea
                // horizontal.
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                super::shape::shape_options(ui, panel, locale);
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let item_gap = ui.spacing().item_spacing.x;
                    ui.spacing_mut().item_spacing.x = SWITCH_GROUP_GAP;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = item_gap;
                        widgets::switch_value(ui, &mut panel.replace_world, "");
                        ui.label(
                            RichText::new(t(locale, "Replace current world"))
                                .size(12.0)
                                .color(theme::TEXT),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = item_gap;
                        widgets::switch_value(ui, &mut panel.fill_water, "");
                        ui.label(
                            RichText::new(t(locale, "Fill lakes and rivers with water"))
                                .size(12.0)
                                .color(theme::TEXT),
                        );
                    });
                });
                // Lo que el cuadro derecho deja sin usar hasta el borde del panel.
                let unused = ui.min_rect().right() - top_right;
                ui.data_mut(|data| data.insert_temp(egui::Id::new(TOP_ROW_UNUSED_ID), unused));
            },
        );
    }
    for action in texture_actions {
        match action {
            BiomeTextureAction::Preview(index) => app.worldgen.biome_texture_preview = Some(index),
            BiomeTextureAction::Change(index) => change_biome_texture(app, index),
            BiomeTextureAction::Upload(index, path) => {
                set_biome_texture_override(app, index, Some(path.to_string_lossy().into_owned()));
            }
        }
    }
    if sound_slot.is_some() {
        app.worldgen.footstep_editor = sound_slot;
    }
}
