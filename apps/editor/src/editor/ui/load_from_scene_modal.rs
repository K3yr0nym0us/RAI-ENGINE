//! Modal nativa (egui) «Cargar desde otra escena».
//!
//! Lista SOLO los modelos que pertenecen a otras escenas. Al elegir uno se abre
//! la confirmación de globalización (`globalize_model_modal`): el recurso deja
//! de duplicarse por escena y pasa a la biblioteca global, disponible en todas.

use egui::RichText;
use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetEntry;
use crate::editor::i18n::tr;
use crate::editor::theme;
use crate::editor::ui::model_library_modal::ModelCategory;
use crate::editor::ui::sidebar_left::GlobalizeModelDraft;

use super::widgets;

/// Models offered by «Load from another scene», grouped by owning scene.
#[derive(Default)]
struct SceneModelList<'a> {
    groups: Vec<(u32, Vec<(&'a str, &'a str)>)>,
    /// Scene-scoped models in the active scene (never listed here).
    active_scene_models: usize,
    /// Scene-scoped models in other scenes, before the category filter.
    foreign_models: usize,
    /// Foreign models of the category that opened the modal.
    foreign_in_category: usize,
}

/// Collects the other-scene models offered by the modal. `category` scopes the
/// list to the tab that opened it; unusable models stay out of the list but
/// still count for the empty-state message.
fn scene_model_list<'a>(
    models: &'a [AssetEntry],
    active_scene_id: u64,
    category: Option<ModelCategory>,
) -> SceneModelList<'a> {
    let mut list = SceneModelList::default();
    for model in models {
        let Some(scene_id) = model.scene_id else {
            continue;
        };
        if u64::from(scene_id) == active_scene_id {
            list.active_scene_models += 1;
            continue;
        }
        list.foreign_models += 1;
        if category.is_some_and(|category| ModelCategory::of(model) != category) {
            continue;
        }
        list.foreign_in_category += 1;
        // Solo modelos usables: mismo criterio que el resto del editor
        // (`baking_tiers` ya sirve aunque queden tiers superiores por hornear).
        if !model.is_selectable() {
            continue;
        }
        let Some(model_id) = model.model_id.as_deref() else {
            continue;
        };
        let entry = (model.name.as_str(), model_id);
        match list.groups.iter_mut().find(|(id, _)| *id == scene_id) {
            Some((_, models)) => models.push(entry),
            None => list.groups.push((scene_id, vec![entry])),
        }
    }
    list.groups.sort_by_key(|(scene_id, _)| *scene_id);
    list
}

/// Message shown when there is nothing to pick, distinguishing an empty
/// project from a category with no models in the other scenes.
fn empty_message(
    list: &SceneModelList<'_>,
    category: Option<ModelCategory>,
    locale: crate::editor::cli::Locale,
) -> Option<&'static str> {
    if !list.groups.is_empty() {
        return None;
    }
    Some(if list.foreign_models == 0 {
        if list.active_scene_models > 0 {
            tr(locale, "Only the current scene has per-scene models.")
        } else {
            tr(
                locale,
                "No per-scene resources found yet. Save the project to write scene resources into the .save.",
            )
        }
    } else if category.is_some() && list.foreign_in_category == 0 {
        tr(locale, "No models in this category in other scenes.")
    } else {
        tr(locale, "No usable models in other scenes.")
    })
}

/// Dibuja la modal si está abierta. Debe llamarse después de los paneles.
pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    if !app.left_sidebar.load_from_scene_open {
        return;
    }
    let locale = app.cli.locale;
    let active_scene_id = app.scenes.active_scene_id;
    let category = app
        .left_sidebar
        .load_from_scene_category
        .as_deref()
        .and_then(ModelCategory::from_key);
    let mut close = false;
    let mut picked: Option<GlobalizeModelDraft> = None;

    // Modelos por escena que NO son la activa (ya están cargados) y están listos.
    let scenes = scene_model_list(&app.assets.models, active_scene_id, category);

    let modal = egui::Modal::new(egui::Id::new("editor_load_from_scene_modal"))
        .frame(
            egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                .fill(theme::SIDEBAR_BG)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(380.0);

            ui.label(
                RichText::new(tr(locale, "Load from another scene"))
                    .size(15.0)
                    .strong()
                    .color(theme::TEXT),
            );
            widgets::hint(
                ui,
                tr(
                    locale,
                    "Pick a model from another scene: it becomes global and usable in every scene.",
                ),
            );
            if let Some(category) = category {
                widgets::caption(ui, tr(locale, category.title()));
            }
            ui.add_space(10.0);

            if let Some(message) = empty_message(&scenes, category, locale) {
                widgets::note(ui, message);
            } else {
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (scene_id, models) in &scenes.groups {
                            let scene_name = app
                                .scenes
                                .scenes
                                .iter()
                                .find(|scene| scene.id == u64::from(*scene_id))
                                .map(|scene| scene.name.clone())
                                .unwrap_or_else(|| format!("Scene {scene_id}"));
                            ui.add_space(4.0);
                            widgets::caption(ui, &scene_name);
                            for (name, model_id) in models {
                                if ui
                                    .selectable_label(
                                        false,
                                        RichText::new(*name).size(13.0).color(theme::TEXT),
                                    )
                                    .clicked()
                                {
                                    picked = Some(GlobalizeModelDraft {
                                        path: (*model_id).to_string(),
                                        name: (*name).to_string(),
                                    });
                                }
                            }
                        }
                    });
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::modal_button(
                        ui,
                        icons::X,
                        tr(locale, "Close"),
                        widgets::ModalButtonStyle::Secondary,
                        100.0,
                        true,
                    ) {
                        close = true;
                    }
                });
            });
        });

    if modal.should_close() {
        close = true;
    }

    if let Some(draft) = picked {
        app.left_sidebar.load_from_scene_open = false;
        app.left_sidebar.load_from_scene_category = None;
        // Unificación con «Globalizar modelo»: misma confirmación y comando.
        app.left_sidebar.globalize_model = Some(draft);
    } else if close {
        app.left_sidebar.load_from_scene_open = false;
        app.left_sidebar.load_from_scene_category = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::cli::Locale;

    fn model(name: &str, category: Option<&str>, scene_id: Option<u32>, state: &str) -> AssetEntry {
        AssetEntry {
            name: name.to_string(),
            path: format!("model_{name}"),
            model_id: Some(format!("model_{name}")),
            asset: None,
            category: category.map(str::to_string),
            state: Some(state.to_string()),
            scene_id,
        }
    }

    #[test]
    fn category_scope_lists_only_other_scene_models_of_that_category() {
        let models = vec![
            model("hero", Some("character"), Some(2), "ready"),
            model("npc", Some("object"), Some(2), "ready"),
            model("own", Some("character"), Some(1), "ready"),
            model("global", Some("character"), None, "ready"),
        ];
        let list = scene_model_list(&models, 1, Some(ModelCategory::Character));
        assert_eq!(list.groups.len(), 1);
        assert_eq!(list.groups[0].1, vec![("hero", "model_hero")]);
        assert_eq!(list.foreign_models, 2);
        assert_eq!(list.foreign_in_category, 1);
        assert_eq!(list.active_scene_models, 1);
    }

    #[test]
    fn unusable_models_are_hidden_but_still_reported() {
        let models = vec![model("broken", Some("character"), Some(2), "failed")];
        let list = scene_model_list(&models, 1, Some(ModelCategory::Character));
        assert!(list.groups.is_empty());
        assert_eq!(list.foreign_in_category, 1);
        assert_eq!(
            empty_message(&list, Some(ModelCategory::Character), Locale::default()),
            Some(tr(Locale::default(), "No usable models in other scenes."))
        );
    }

    #[test]
    fn empty_messages_distinguish_category_from_project_state() {
        let locale = Locale::default();

        let only_active = vec![model("own", Some("character"), Some(1), "ready")];
        let list = scene_model_list(&only_active, 1, None);
        assert_eq!(
            empty_message(&list, None, locale),
            Some(tr(locale, "Only the current scene has per-scene models."))
        );

        let other_category = vec![model("tree", Some("environment"), Some(2), "ready")];
        let list = scene_model_list(&other_category, 1, Some(ModelCategory::Character));
        assert_eq!(
            empty_message(&list, Some(ModelCategory::Character), locale),
            Some(tr(locale, "No models in this category in other scenes."))
        );
    }

    #[test]
    fn without_category_every_other_scene_model_is_offered() {
        let models = vec![
            model("hero", Some("character"), Some(2), "ready"),
            model("tree", Some("environment"), Some(3), "ready"),
        ];
        let list = scene_model_list(&models, 1, None);
        assert_eq!(list.groups.len(), 2);
        assert_eq!(empty_message(&list, None, Locale::default()), None);
    }
}
