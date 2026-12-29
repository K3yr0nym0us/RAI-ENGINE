use egui::RichText;
use egui_phosphor::regular as icons;
use rai_engine_core::built_in_sounds::BuiltInSound;
use rai_plugin_api::worldgen_limits::WorldFeature;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetEntry;
use crate::editor::i18n::tr;
use crate::editor::theme;
use crate::editor::worldgen;

use super::super::widgets;
use super::common::{SIDE_PANEL_MIN_HEIGHT, count_slider, fieldset, slider, t};
use super::textures::{
    BiomeTextureAction, MUD_SLOT, biome_texture_name, biome_texture_preview,
    set_biome_texture_override,
};

/// Width the panel was designed for.
const TERRAIN_MIN_WIDTH: f32 = 760.0;
/// Margin and stroke of its fieldset frame, both sides.
const FIELDSET_INSET: f32 = 18.0;
const BIOME_NAME_SIZE: f32 = 14.0;
const SWITCH_WIDTH: f32 = 44.0;
const SWITCH_HEIGHT: f32 = 24.0;
/// Share slider plus its percentage.
const MIN_SHARE_ROW_WIDTH: f32 = 120.0;
/// Footstep sound combo plus its play button.
const MIN_FOOTSTEP_ROW_WIDTH: f32 = 150.0;
/// Narrowest biome column: texture preview and its controls.
const MIN_BIOME_COLUMN_WIDTH: f32 = 160.0;
/// Width of the snow and mud cards: footstep sound and its play button. Longer
/// translated names widen them.
const SURFACE_WIDTH: f32 = 130.0;
/// Extra horizontal gap between the two terrain toggle groups.
const SWITCH_GROUP_GAP: f32 = 16.0;
/// Room for the share percentage and the gap before it.
const SHARE_FIGURE_WIDTH: f32 = 42.0;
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

/// Width of each of the two surface cards.
fn surface_width(ui: &egui::Ui, locale: crate::editor::cli::Locale) -> f32 {
    [worldgen::SNOW_BIOME, MUD_SLOT]
        .into_iter()
        .map(|slot| {
            ui.painter()
                .layout_no_wrap(
                    biome_texture_name(slot, locale),
                    egui::FontId::proportional(BIOME_NAME_SIZE),
                    theme::TEXT,
                )
                .size()
                .x
        })
        .fold(SURFACE_WIDTH, f32::max)
}

/// Narrowest width at which the panel holds its content with the current
/// translations: the three biome columns and the two surface cards in a row.
pub(super) fn terrain_min_width(ui: &egui::Ui, locale: crate::editor::cli::Locale) -> f32 {
    let gap = ui.spacing().item_spacing.x;
    let name_width = |index| {
        ui.painter()
            .layout_no_wrap(
                biome_texture_name(index, locale),
                egui::FontId::proportional(BIOME_NAME_SIZE),
                theme::TEXT,
            )
            .size()
            .x
    };
    let name = worldgen::GROUND_BIOMES
        .into_iter()
        .map(name_width)
        .fold(0.0, f32::max);
    let column = (SWITCH_WIDTH + gap + name)
        .max(MIN_SHARE_ROW_WIDTH)
        .max(MIN_FOOTSTEP_ROW_WIDTH)
        .max(MIN_BIOME_COLUMN_WIDTH);
    let surface = surface_width(ui, locale);
    (column * 3.0 + surface * 2.0 + gap * 4.0 + FIELDSET_INSET).max(TERRAIN_MIN_WIDTH)
}

enum BiomeSoundAction {
    Changed,
    MudChanged,
    Preview(String),
}

fn footstep_sound_options(
    locale: crate::editor::cli::Locale,
    sounds: &[AssetEntry],
) -> Vec<(String, String)> {
    let built_in = tr(locale, "Built-in");
    let mut options = vec![(String::new(), tr(locale, "No sound").to_string())];
    for sound in BuiltInSound::ALL {
        if sound.id().starts_with("footstep_") {
            options.push((
                sound.id().to_string(),
                format!("{} ({built_in})", tr(locale, sound.name_key())),
            ));
        }
    }
    options.extend(
        sounds
            .iter()
            .filter_map(|sound| Some((sound.id.clone()?, sound.name.clone()))),
    );
    options
}

fn preview_footstep_sound(app: &mut EditorApp, sound: &str) {
    if sound.is_empty() {
        return;
    }
    if BuiltInSound::from_id(sound).is_some() {
        app.send_engine(json!({ "cmd": "preview_builtin_sound", "sound": sound }));
        return;
    }
    if let Some(path) = app
        .assets
        .sounds
        .iter()
        .find(|entry| entry.id.as_deref() == Some(sound))
        .map(|entry| entry.path.clone())
    {
        app.send_engine(json!({ "cmd": "play_audio", "path": path, "loop_": false }));
    }
}

/// Footstep caption, sound selector and play button of a column. Returns the
/// newly chosen sound.
fn footstep_row(
    ui: &mut egui::Ui,
    locale: crate::editor::cli::Locale,
    index: usize,
    current: &str,
    base_options: &[(String, String)],
    actions: &mut Vec<BiomeSoundAction>,
) -> Option<String> {
    let mut options = base_options.to_vec();
    if !current.is_empty() && !options.iter().any(|(value, _)| value == current) {
        options.push((current.to_owned(), current.to_owned()));
    }
    widgets::caption(ui, tr(locale, "Footsteps"));
    let mut selected = Some(current.to_owned());
    let changed = widgets::top_row(ui, |ui| {
        let width =
            (ui.available_width() - widgets::SMALL_ICON_BUTTON_SIZE - ui.spacing().item_spacing.x)
                .max(80.0);
        // El combo trunca contra el ancho libre, no contra el suyo: se le da
        // solo el suyo.
        let changed = ui
            .allocate_ui_with_layout(
                egui::vec2(width, widgets::SMALL_ICON_BUTTON_SIZE),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_max_width(width);
                    widgets::combo_string_truncated(
                        ui,
                        &format!("worldgen_biome_footstep_{index}"),
                        width,
                        &options,
                        &mut selected,
                    )
                },
            )
            .inner;
        if widgets::small_icon_button_click(ui, icons::PLAY, tr(locale, "Play sound")) {
            actions.push(BiomeSoundAction::Preview(current.to_owned()));
        }
        changed
    })
    .inner;
    selected.filter(|value| changed && value != current)
}

pub(super) fn terrain_configuration(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let base_sound_options = footstep_sound_options(locale, &app.assets.sounds);
    let mut texture_actions: Vec<BiomeTextureAction> = Vec::new();
    let mut sound_actions: Vec<BiomeSoundAction> = Vec::new();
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

                                if let Some(action) =
                                    biome_texture_preview(ui, &*panel, index, locale)
                                {
                                    texture_actions.push(action);
                                }
                                ui.add_enabled_ui(!at_cap && !texture_missing, |ui| {
                                    widgets::top_row(ui, |ui| {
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
                                        ui.label(
                                            RichText::new(&names[index])
                                                .size(BIOME_NAME_SIZE)
                                                .color(theme::TEXT),
                                        );
                                    });
                                });

                                let share_row = widgets::top_row(ui, |ui| {
                                    let slider_width =
                                        (ui.available_width() - SHARE_FIGURE_WIDTH).max(20.0);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(slider_width, 0.0),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.add_enabled_ui(!share_locked, |ui| {
                                                let mut share = shares[index] as f32;
                                                if widgets::range_slider_no_tooltip(
                                                    ui,
                                                    &mut share,
                                                    0.0,
                                                    100.0,
                                                    1.0,
                                                    theme::CONTROL_BLUE,
                                                ) {
                                                    // El desierto se detiene en
                                                    // el tope que deja el agua.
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
                                        },
                                    );
                                    ui.label(
                                        RichText::new(format!("{}%", shares[index]))
                                            .size(11.0)
                                            .color(theme::TEXT_MUTED),
                                    );
                                });
                                if !slider_hint.is_empty() {
                                    let _ = share_row.response.on_hover_text(slider_hint);
                                }

                                let current = panel.biome_footstep_sounds[index].clone();
                                if let Some(value) = footstep_row(
                                    ui,
                                    locale,
                                    index,
                                    &current,
                                    &base_sound_options,
                                    &mut sound_actions,
                                ) {
                                    panel.biome_footstep_sounds[index] = value;
                                    sound_actions.push(BiomeSoundAction::Changed);
                                }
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
                                ui.spacing_mut().item_spacing.y = 4.0;
                                if let Some(action) =
                                    biome_texture_preview(ui, &*panel, slot, locale)
                                {
                                    texture_actions.push(action);
                                }
                                ui.label(
                                    RichText::new(biome_texture_name(slot, locale))
                                        .size(BIOME_NAME_SIZE)
                                        .color(theme::TEXT),
                                );
                                let mud = slot == MUD_SLOT;
                                let current = if mud {
                                    panel.mud_footstep_sound.clone()
                                } else {
                                    panel.biome_footstep_sounds[slot].clone()
                                };
                                if let Some(value) = footstep_row(
                                    ui,
                                    locale,
                                    slot,
                                    &current,
                                    &base_sound_options,
                                    &mut sound_actions,
                                ) {
                                    if mud {
                                        panel.mud_footstep_sound = value;
                                        sound_actions.push(BiomeSoundAction::MudChanged);
                                    } else {
                                        panel.biome_footstep_sounds[slot] = value;
                                        sound_actions.push(BiomeSoundAction::Changed);
                                    }
                                }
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
                    entries[biome] =
                        worldgen::default_biome_scatter_entries_for_biome_at_size(biome, panel.size);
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
            BiomeTextureAction::RemoveConfirm(index) => {
                app.worldgen.biome_texture_remove_confirm = Some(index);
            }
            BiomeTextureAction::RestoreDefault(index) => {
                set_biome_texture_override(app, index, None);
            }
            BiomeTextureAction::Upload(index, path) => {
                set_biome_texture_override(app, index, Some(path.to_string_lossy().into_owned()));
            }
        }
    }
    for action in sound_actions {
        match action {
            BiomeSoundAction::Changed => {
                let sounds = app.worldgen.panel.biome_footstep_sounds.clone();
                app.project_state.worldgen_biome_footsteps = Some(sounds.clone());
                app.worldgen.biome_textures_synced = true;
                if app.cli.context.is_3d() {
                    app.send_engine(json!({ "cmd": "set_biome_footsteps", "sounds": sounds }));
                }
            }
            BiomeSoundAction::MudChanged => {
                let sound = app.worldgen.panel.mud_footstep_sound.clone();
                app.project_state.worldgen_mud_footstep = Some(sound.clone());
                app.worldgen.biome_textures_synced = true;
                if app.cli.context.is_3d() {
                    app.send_engine(json!({ "cmd": "set_mud_footstep", "sound": sound }));
                }
            }
            BiomeSoundAction::Preview(sound) => preview_footstep_sound(app, &sound),
        }
    }
}
