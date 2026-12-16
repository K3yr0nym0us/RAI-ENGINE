//! Barra lateral izquierda: escenas funcionales, cámara y secciones visuales.

use egui::{Color32, RichText};
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::{ControlSummary, EditorApp, EditorStatus, PlayView};
use crate::editor::assets::{AssetKind, AssetLists};
use crate::editor::cli::Locale;
use crate::editor::context::{GameStyle, ProjectContext};
use crate::editor::control_bindings::{self, ControlDeviceMode};
use crate::editor::scenes::SceneList;
use crate::editor::world::Camera2d;

use super::number_draft::NumberDraft;
use super::{accordion, widgets};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Scenes,
    Camera,
    Resources,
    UserInterface,
    Tools,
    Controls,
}

impl Section {
    fn id(self) -> &'static str {
        match self {
            Self::Scenes => "scenes",
            Self::Camera => "camera",
            Self::Resources => "resources",
            Self::UserInterface => "ui",
            Self::Tools => "tools",
            Self::Controls => "controls",
        }
    }

    /// Maps a documented assistant panel key (`OPEN_ACCORDION:<key>`).
    fn from_key(key: &str) -> Option<Self> {
        match key {
            "scenes" => Some(Self::Scenes),
            "camera" => Some(Self::Camera),
            "resources" => Some(Self::Resources),
            "ui" => Some(Self::UserInterface),
            "herramientas" | "tools" => Some(Self::Tools),
            "controles" | "controls" => Some(Self::Controls),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct SidebarLeftState {
    open_section: Option<Section>,
    open_sub: Option<&'static str>,
    cam_x: NumberDraft,
    cam_y: NumberDraft,
    cam_zoom: NumberDraft,
    cam3_x: NumberDraft,
    cam3_y: NumberDraft,
    cam3_z: NumberDraft,
    cam3_yaw: NumberDraft,
    cam3_fov: NumberDraft,
    cam3_frustum: NumberDraft,
    cam3_clip: NumberDraft,
    cam_filter_pixel_scale: NumberDraft,
    cam_filter_vhs_intensity: NumberDraft,
    cam_filter_blur_radius: NumberDraft,
    cam_filter_border_thickness: NumberDraft,
    pub(crate) active_tool: Option<&'static str>,
    pub(crate) active_ui_screen: Option<String>,
    /// Globalización pendiente: la modal nativa confirma antes de enviar el comando.
    pub(crate) globalize_model: Option<GlobalizeModelDraft>,
    /// Modal nativa «Cargar desde otra escena» abierta (lista de recursos ajenos).
    pub(crate) load_from_scene_open: bool,
    /// Categoría de la pestaña que abrió «Cargar desde otra escena»: la modal
    /// lista solo modelos de esa categoría (`None` = sin filtro).
    pub(crate) load_from_scene_category: Option<String>,
    /// Cambio de escena pendiente de confirmar en la modal nativa.
    pub(crate) pending_scene_switch: Option<SceneSwitchDraft>,
    /// «Limpiar escena» pendiente de confirmar en la modal nativa.
    pub(crate) pending_clear_scene: bool,
    /// Recurso pendiente de borrar; la modal nativa pide confirmación.
    pub(crate) pending_remove_asset: Option<RemoveAssetDraft>,
    /// Detalle ligero de la fuente seleccionada en Recursos → Fuentes.
    pub(crate) font_details: Option<crate::editor::assets::AssetEntry>,
    /// Familia egui registrada para la muestra; se conserva entre frames.
    pub(crate) font_preview: Option<FontPreviewCache>,
    /// Escena pendiente de borrar; la modal nativa confirma (o avisa si es la única).
    pub(crate) pending_delete_scene: Option<DeleteSceneDraft>,
    /// Creación de escena pendiente; la ventana nativa pide el nombre.
    pub(crate) pending_create_scene: Option<CreateSceneDraft>,
    /// Pantalla UI pendiente de borrar; la ventana nativa pide confirmación.
    pub(crate) pending_delete_ui_screen: Option<DeleteUiScreenDraft>,
    /// Creación de pantalla UI pendiente; la ventana nativa pide el nombre.
    pub(crate) pending_create_ui_screen: Option<CreateUiScreenDraft>,
    /// Renombrado de menú UI pendiente; la ventana nativa pide el nombre.
    pub(crate) pending_rename_ui_screen: Option<RenameUiScreenDraft>,
    /// Script Rhai de una pantalla UI Menu en edición.
    pub(crate) ui_screen_script: Option<UiScreenScriptDraft>,
    /// Borrador que edita la ventana nativa de definición de tooltip (se abre
    /// desde la vista Tooltips de las propiedades de la entidad).
    pub(crate) tooltip_draft: interaction_tooltips::TooltipDraft,
    /// Abre la ventana nativa coexistente con el formulario del tooltip.
    pub(crate) tooltip_modal_open: bool,
    /// Editor nativo del script asignado al tooltip (nombre, fuente).
    pub(crate) tooltip_script_editor: Option<(String, String)>,
    /// Confirmación de quitar el script/nodo del tooltip.
    pub(crate) pending_remove_tooltip_script: bool,
    /// Selector de blueprints abierto en su ventana nativa.
    pub(crate) quick_build_open: bool,
    /// Selector de forma de terraformación abierto en su ventana nativa.
    pub(crate) terraform_picker_open: bool,
    /// Pestaña activa del selector de blueprints (persiste entre frames).
    pub(crate) quick_build_tab: usize,
    /// Biblioteca de modelos abierta en su ventana nativa.
    pub(crate) model_library_open: bool,
    /// Pestaña activa de la biblioteca de modelos (persiste entre frames).
    pub(crate) model_library_tab: usize,
    /// Ventana nativa «Crear entidad» abierta (rejilla de tarjetas; al elegir
    /// un recurso crea la entidad y se cierra).
    pub(crate) create_entity_open: bool,
    /// Pestaña activa de «Crear entidad» (índice del catálogo, persiste).
    pub(crate) create_entity_tab: usize,
    /// Borrado de blueprint pendiente de confirmar en la ventana nativa.
    pub(crate) quick_build_delete: Option<QuickBuildDeleteDraft>,
    /// Script de escena abierto en su ventana nativa (id de escena).
    pub(crate) scene_script_open: Option<u64>,
    /// Código del editor; `None` hasta que llega el `project_state` con el script.
    pub(crate) scene_script_source: Option<String>,
}

/// Carga de la fuente de la muestra, identificada por su ruta y familia egui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FontPreviewCache {
    pub path: String,
    pub family: Option<String>,
    pub error: Option<String>,
}

/// Pantalla UI que el usuario quiere borrar (HUD o menú).
pub(crate) struct DeleteUiScreenDraft {
    pub scope: String,
    pub id: String,
    pub name: String,
}

/// Nombre inicial para la pantalla UI nueva (HUD o menú).
pub(crate) struct CreateUiScreenDraft {
    pub scope: String,
    pub name: String,
    pub default_name: String,
}

/// Menú UI que se va a renombrar en la ventana nativa.
pub(crate) struct RenameUiScreenDraft {
    pub id: String,
    pub name: String,
}

/// Script Rhai controlador de una pantalla UI Menu.
pub(crate) struct UiScreenScriptDraft {
    pub scope: String,
    pub id: String,
    pub name: String,
    pub source: String,
    pub open_key: String,
    /// `Some(id)` cuando el script es de un botón concreto.
    pub element_id: Option<u32>,
    /// Tipo del elemento con script (`"button"`/`"life_bar"`); `None` = pantalla.
    pub element_kind: Option<String>,
}

/// Blueprint a borrar ( datos sin serializar ) y nº de entidades vinculadas.
pub(crate) struct QuickBuildDeleteDraft {
    pub blueprint: serde_json::Value,
    pub linked_count: usize,
}

/// Nombre inicial para la escena nueva; la ventana nativa lo deja editar.
pub(crate) struct CreateSceneDraft {
    pub name: String,
    pub default_name: String,
}

/// Escena que el usuario quiere borrar. `blocked` indica que es la única del
/// proyecto: la ventana nativa muestra el aviso en vez de la confirmación.
pub(crate) struct DeleteSceneDraft {
    pub id: u64,
    pub name: String,
    pub blocked: bool,
}

/// Recurso que el usuario quiere borrar; la modal nativa confirma antes de
/// enviar el comando `remove_*` al motor.
pub(crate) struct RemoveAssetDraft {
    pub kind: AssetKind,
    pub path: String,
    pub name: String,
}

/// Escena destino del cambio pendiente; la modal nativa confirma antes de cargar.
pub(crate) struct SceneSwitchDraft {
    pub id: u64,
    pub name: String,
}

/// Modelo que el usuario quiere convertir en global; la modal nativa explica
/// que pasará a estar disponible en todas las escenas.
pub(crate) struct GlobalizeModelDraft {
    pub path: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntityKind {
    Character,
    Environment,
    Object,
    Weapon,
    Projectile,
    Animal,
    Creature,
}

/// Acción pendiente de aplicar al motor tras dibujar la UI.
enum LeftAction {
    OpenCreateScene,
    OpenDeleteScene(u64),
    SwitchScene(u64),
    SetCamera2d {
        x: f32,
        y: f32,
        half_h: f32,
    },
    SetPlayCameraAxis {
        axis: u8,
        value: f32,
    },
    SetPlayCameraYaw(f32),
    SetPlayCameraFov(f32),
    SetPlayCameraFrustum(f32),
    SetPlayCameraClipRadius(f32),
    /// Filtros de cámara completos (sub-acordeón «Filters» de Cámara).
    SetCameraFilters(rai_engine_core::camera_filters::CameraFilters),
    OpenSockets,
    /// Abre la ventana nativa de selección de forma de terraformación.
    OpenTerraformPicker,
    /// Abre el catálogo de plugins en su ventana nativa.
    OpenPlugins,
    OpenLegacyWindow(&'static str),
    /// Abre la ventana nativa de bindings para `keyboard_mouse` o `gamepad`.
    OpenControlBindings(&'static str),
    /// Crea una pantalla HUD/menú en la ventana nativa.
    CreateUiScreen(&'static str),
    /// Añade el cinturón editable a la pantalla HUD activa; si no hay ninguna
    /// activa, crea antes una pantalla «Belt» y la deja activa.
    CreateBeltHud,
    /// Crea una pantalla de menú nueva «Inventory» con la plantilla de
    /// inventario (panel + rejilla 5×4) y `open_key` TAB, como el alta
    /// por defecto del motor.
    CreateInventoryHud,
    /// Borra el cinturón entero de la pantalla listada (acordeón «Belt»,
    /// botón eliminar): todas las casillas `belt_*` y sus textos-número
    /// asociados, un comando de borrado por elemento.
    RemoveBelt,
    /// Abre la mini-modal de la primera casilla del cinturón (acordeón
    /// «Belt», botón editar): como [`Self::EditLifeBar`], entra en edición
    /// HUD si hace falta y fija `mini_element` para ese botón (la primera
    /// casilla se resuelve en la acción, sin id en la fila).
    EditBelt,
    /// Activa/desactiva el grupo Belt entero (acordeón «Belt», check):
    /// casillas y textos-número en una sola pasada por props.
    SetBeltActive(bool),
    /// Habilita/deshabilita una pantalla de menú «Inventory» (acordeón
    /// «Inventory», check): deshabilitada no abre por su tecla en play.
    SetInventoryEnabled {
        id: String,
        enabled: bool,
    },
    /// Crea una barra de vida por defecto en la pantalla Player UI activa;
    /// si no hay ninguna, crea antes una «HUD» activa (como el cinturón).
    CreateLifeBar,
    /// Borra una barra de vida de la pantalla en edición.
    RemoveLifeBar(u32),
    /// Abre la mini-modal de configuración de una barra de vida (acordeón
    /// «Life», botón editar): entra en edición HUD de su pantalla si hace
    /// falta y fija `mini_element`, igual que el clic derecho en el viewport.
    EditLifeBar(u32),
    /// Abre el editor HUD o renombra un menú en la ventana nativa.
    OpenUiEditor {
        scope: &'static str,
        screen_id: String,
    },
    /// Abre el editor Rhai de una pantalla UI Menu.
    OpenUiScreenScript {
        scope: &'static str,
        screen_id: String,
    },
    /// Elimina una pantalla HUD/menú (con confirmación en la ventana nativa).
    DeleteUiScreen {
        scope: &'static str,
        id: String,
        name: String,
    },
    /// Activa/desactiva la pantalla HUD que se muestra en play.
    SetActiveUiScreen(Option<String>),
    ImportAsset(AssetKind),
    /// Resources → modelos: abre la biblioteca de modelos en su ventana nativa.
    OpenModelLibrary,
    /// Sidebar → «Crear entidad»: abre su ventana nativa de tarjetas.
    OpenCreateEntity,
    /// Resources → modelos: convierte el modelo de la escena activa en global.
    GlobalizeModel {
        path: String,
        name: String,
    },
    /// Escenas → «Limpiar escena» (modal nativa de confirmación).
    ClearScene,
    OpenRemoveAsset {
        kind: AssetKind,
        path: String,
        name: String,
    },
    /// Abre el detalle de una fuente sin iniciar otro flujo de importación.
    OpenFontDetails(crate::editor::assets::AssetEntry),
    SetActiveTool(&'static str),
    /// Abre o desactiva la construcción rápida por blueprint.
    QuickBuild {
        active: bool,
    },
}

impl SidebarLeftState {
    /// Opens the accordion requested by the assistant command catalog.
    /// Returns `false` when the key is not part of the documented catalog.
    pub(crate) fn open_section_key(&mut self, key: &str) -> bool {
        // «Crear entidad» ya no es un acordeón: su clave abre la ventana
        // nativa de tarjetas, como el botón del sidebar.
        if key == "entities" {
            self.create_entity_open = true;
            return true;
        }
        let Some(section) = Section::from_key(key) else {
            return false;
        };
        self.open_section = Some(section);
        self.open_sub = None;
        true
    }

    fn toggle_section(&mut self, section: Section) {
        if self.open_section == Some(section) {
            self.open_section = None;
        } else {
            self.open_section = Some(section);
            self.open_sub = None;
        }
    }

    #[cfg(test)]
    fn toggle_sub(&mut self, id: &'static str) {
        self.open_sub = if self.open_sub == Some(id) {
            None
        } else {
            Some(id)
        };
    }
}

mod camera;
mod controls;
pub(crate) mod entities;
mod interaction_tooltips;
mod interface;
mod resources;
mod scenes;
mod tools;
use self::camera::*;
use self::controls::*;
use self::interface::*;
use self::resources::*;
use self::scenes::*;
use self::tools::*;
pub(crate) use interaction_tooltips::{
    DEMO_TOOLTIP_IDS, TooltipDraft, demo_tooltips, is_demo_tooltip, sync_command,
};

pub fn show(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let context = app.cli.context;
    let scenes = app.scenes.clone();
    let camera = app.world.camera2d;
    let play_view = app.play_view;
    let enabled = app.status == EditorStatus::Ready;
    let assets = app.assets.clone();
    // Espejo de entidades para bloquear el borrado de assets en uso.
    let entity_refs = crate::editor::assets::collect_entity_asset_refs(
        &app.project_state,
        app.selected_entity.as_ref(),
    );
    let ui_screens = app.ui_screens.clone();
    let hud_elements = app.hud_elements.clone();
    let hud_elements_by_screen = app.hud_elements_by_screen.clone();
    let quick_build_active = app.quick_build_active.clone();
    let controls = app.player_controls.clone();
    let mut actions = Vec::new();

    let mut next_locale = None;
    egui::Panel::bottom("editor_left_sidebar_footer")
        // Una sola fila de botón común (30 px) + márgenes verticales del frame (8+8).
        .exact_size(widgets::SMALL_ICON_BUTTON_SIZE + 16.0)
        .show_separator_line(true)
        .frame(
            egui::Frame::new()
                .fill(crate::editor::theme::SIDEBAR_BG)
                .inner_margin(egui::Margin::symmetric(4, 8)),
        )
        .show(ui, |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                next_locale = footer(ui, locale, &mut actions);
            });
        });
    if let Some(next) = next_locale {
        app.cli.locale = next;
        app.project_state.i18n.default_language =
            next.as_str().parse().expect("editor locale must be valid");
        crate::editor::cli::save_locale(next);
        crate::editor::theme::set_font_language(ui.ctx(), next);
        app.send_engine(json!({
            "cmd": "set_language",
            "language": next.as_str(),
        }));
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(4, 8))
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(crate::editor::i18n::tr(locale, "PROJECT CONTENT"))
                                .size(14.0)
                                .strong()
                                .color(crate::editor::theme::TEXT_MUTED),
                        );
                    });
                    ui.add_space(6.0);

                    let state = &mut app.left_sidebar;

                    section(
                        ui,
                        state,
                        Section::Scenes,
                        icons::STACK,
                        crate::editor::i18n::tr(locale, "Scenes"),
                        enabled,
                        |ui, state| scenes_body(ui, state, &scenes, context, locale, &mut actions),
                    );
                    section(
                        ui,
                        state,
                        Section::Camera,
                        icons::VIDEO_CAMERA,
                        crate::editor::i18n::tr(locale, "Camera"),
                        enabled,
                        |ui, state| {
                            camera_body(
                                ui,
                                state,
                                context,
                                camera,
                                play_view,
                                enabled,
                                locale,
                                &mut actions,
                            )
                        },
                    );
                    section(
                        ui,
                        state,
                        Section::Resources,
                        icons::PACKAGE,
                        crate::editor::i18n::tr(locale, "Resources"),
                        enabled,
                        |ui, state| {
                            resources_body(
                                ui,
                                state,
                                &assets,
                                &entity_refs,
                                context,
                                locale,
                                scenes.active_scene_id,
                                &mut actions,
                            )
                        },
                    );
                    section(
                        ui,
                        state,
                        Section::UserInterface,
                        icons::BROWSER,
                        crate::editor::i18n::tr(locale, "User interface"),
                        enabled,
                        |ui, state| {
                            ui_body(
                                ui,
                                state,
                                &ui_screens,
                                locale,
                                &mut actions,
                                &hud_elements,
                                &hud_elements_by_screen,
                            )
                        },
                    );
                    section(
                        ui,
                        state,
                        Section::Tools,
                        icons::WRENCH,
                        crate::editor::i18n::tr(locale, "Tools"),
                        enabled,
                        |ui, state| {
                            tools_body(
                                ui,
                                state,
                                context.is_3d(),
                                enabled,
                                locale,
                                quick_build_active.as_deref(),
                                &mut actions,
                            )
                        },
                    );
                    section(
                        ui,
                        state,
                        Section::Controls,
                        icons::GAME_CONTROLLER,
                        crate::editor::i18n::tr(locale, "Controls"),
                        enabled,
                        |ui, _state| controls_body(ui, locale, controls.as_ref(), &mut actions),
                    );
                });
        });

    for action in actions {
        apply_action(app, action);
    }
}

fn section(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    section: Section,
    icon: &str,
    title: &str,
    enabled: bool,
    body: impl FnOnce(&mut egui::Ui, &mut SidebarLeftState),
) {
    let is_open = state.open_section == Some(section);
    let response = accordion::item(
        ui,
        egui::Id::new(("editor_acc_section", section.id())),
        0,
        is_open,
        |ui, openness| accordion::header(ui, icon, title, is_open, openness, 0),
        |ui| {
            ui.add_enabled_ui(enabled, |ui| body(ui, state));
        },
    );

    if response.clicked() {
        state.toggle_section(section);
    }

    ui.add_space(2.0);
}

fn sub(
    ui: &mut egui::Ui,
    state: &mut SidebarLeftState,
    id: &'static str,
    icon: &str,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    sub_at(ui, &mut state.open_sub, id, icon, title, body);
}

fn sub_at(
    ui: &mut egui::Ui,
    open: &mut Option<&'static str>,
    id: &'static str,
    icon: &str,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    let is_open = *open == Some(id);
    let response = accordion::item(
        ui,
        egui::Id::new(("editor_acc_sub", id)),
        1,
        is_open,
        |ui, openness| accordion::header(ui, icon, title, is_open, openness, 1),
        body,
    );

    if response.clicked() {
        *open = if is_open { None } else { Some(id) };
    }

    ui.add_space(2.0);
}

/// Nombre de pantalla único para una plantilla: `base` o `base 2`, `base 3`…
fn unique_ui_screen_name(
    screens: &[crate::editor::ui_screens::UiScreenEntry],
    base: &str,
) -> String {
    if !screens.iter().any(|screen| screen.name == base) {
        return base.to_string();
    }
    let mut suffix = 2;
    loop {
        let name = format!("{base} {suffix}");
        if !screens.iter().any(|screen| screen.name == name) {
            return name;
        }
        suffix += 1;
    }
}

/// Número de casilla de una clave `belt_N` de plantilla (`1..=9`).
fn belt_slot_number(key: &str) -> Option<u32> {
    let max = rai_engine_core::player_ui::BELT_SLOT_COUNT as u32;
    key.strip_prefix("belt_")
        .and_then(|suffix| suffix.parse::<u32>().ok())
        .filter(|number| (1..=max).contains(number))
}

/// Casillas del cinturón presentes en la lista, por número ascendente:
/// `(número, id del botón)`.
fn belt_slots(items: &[crate::editor::hud_editor::HudElement]) -> Vec<(u32, u32)> {
    let mut slots: Vec<(u32, u32)> = items
        .iter()
        .filter(|element| element.kind == crate::editor::hud_editor::HudElementKind::Button)
        .filter_map(|element| belt_slot_number(&element.key).map(|n| (n, element.id)))
        .collect();
    slots.sort_by_key(|(number, _)| *number);
    slots
}

/// Id de la primera casilla del cinturón (la menor `belt_N` presente).
fn belt_first_slot_id(items: &[crate::editor::hud_editor::HudElement]) -> Option<u32> {
    belt_slots(items).first().map(|(_, id)| *id)
}

/// Elementos del cinturón a borrar, por casilla ascendente: el botón y su
/// texto-número asociado. La plantilla (`belt_hud_elements`) asigna ids
/// entrelazados —botón `belt_N` y su texto `N` en el id siguiente— y el
/// guardado conserva esos ids, así que el texto asociado es el `Text` con
/// `id == botón + 1` cuyo literal es `N` (un texto «1» ajeno no se toca).
fn belt_removal_ids(
    items: &[crate::editor::hud_editor::HudElement],
) -> Vec<(crate::editor::hud_editor::HudElementKind, u32)> {
    use crate::editor::hud_editor::HudElementKind;
    let mut removals = Vec::new();
    for (number, button_id) in belt_slots(items) {
        removals.push((HudElementKind::Button, button_id));
        if let Some(text) = items.iter().find(|element| {
            element.kind == HudElementKind::Text
                && element.id == button_id.saturating_add(1)
                && element.label == number.to_string()
        }) {
            removals.push((HudElementKind::Text, text.id));
        }
    }
    removals
}

/// Estado derivado del grupo Belt (sin struct persistido): activado cuando
/// TODAS las casillas `belt_*` están visibles y sus textos-número asociados
/// tienen alfa > 0. Mixto ⇒ apagado.
fn belt_group_active(items: &[crate::editor::hud_editor::HudElement]) -> bool {
    use crate::editor::hud_editor::HudElementKind;
    let slots = belt_slots(items);
    if slots.is_empty() {
        return false;
    }
    slots.iter().all(|(number, button_id)| {
        let button_visible = items
            .iter()
            .find(|e| e.kind == HudElementKind::Button && e.id == *button_id)
            .map(|e| e.visible)
            .unwrap_or(false);
        let text_visible = items
            .iter()
            .find(|e| {
                e.kind == HudElementKind::Text
                    && e.id == button_id.saturating_add(1)
                    && e.label == number.to_string()
            })
            .map(|e| e.text_color.map(|c| c[3] > 0.0).unwrap_or(true))
            .unwrap_or(true);
        button_visible && text_visible
    })
}

fn apply_action(app: &mut EditorApp, action: LeftAction) {
    match action {
        LeftAction::OpenCreateScene => {
            // La ventana nativa pide el nombre; el motor asigna el id al crear.
            let next_id = app
                .scenes
                .scenes
                .iter()
                .map(|scene| scene.id)
                .max()
                .unwrap_or(0)
                + 1;
            let default_name = rai_engine_core::editor_defaults::default_scene_name(
                u32::try_from(next_id).unwrap_or(1),
            );
            app.left_sidebar.pending_create_scene = Some(CreateSceneDraft {
                name: default_name.clone(),
                default_name,
            });
        }
        LeftAction::OpenDeleteScene(id) => {
            // La ventana nativa confirma el borrado (o avisa si es la única escena).
            let name = app.scenes.name_for(id);
            let blocked = !app.scenes.can_delete();
            app.left_sidebar.pending_delete_scene = Some(DeleteSceneDraft { id, name, blocked });
        }
        LeftAction::SwitchScene(id) => {
            if app.scenes.active_is_dirty() {
                // Cambios sin guardar: aviso de error (guardar/cancelar) sin
                // pasar por la confirmación de cambio.
                app.scenes.switch_blocked_notice = true;
            } else {
                // La modal confirma antes de cargar la escena.
                app.left_sidebar.pending_scene_switch = Some(SceneSwitchDraft {
                    id,
                    name: app.scenes.name_for(id),
                });
            }
        }
        LeftAction::SetCamera2d { x, y, half_h } => {
            app.world.camera2d = Some(Camera2d { x, y, half_h });
            app.send_engine(json!({ "cmd": "set_camera_2d", "x": x, "y": y, "half_h": half_h }));
        }
        LeftAction::SetPlayCameraAxis { axis, value } => {
            app.send_engine(json!({
                "cmd": "set_play_character_view",
                "camera_only": true,
                "position_axis": { "axis": axis, "value": value },
            }));
        }
        LeftAction::SetPlayCameraYaw(yaw) => {
            app.send_engine(json!({
                "cmd": "set_play_character_view",
                "camera_only": true,
                "yaw": yaw,
            }));
        }
        LeftAction::SetPlayCameraFov(fov) => {
            app.send_engine(json!({
                "cmd": "set_play_character_view",
                "camera_only": true,
                "fov_y": fov,
            }));
        }
        LeftAction::SetPlayCameraFrustum(distance) => {
            app.send_engine(json!({
                "cmd": "set_play_character_view",
                "camera_only": true,
                "frustum_distance": distance,
            }));
        }
        LeftAction::SetPlayCameraClipRadius(radius) => {
            app.send_engine(json!({
                "cmd": "set_play_character_view",
                "camera_only": true,
                "camera_clip_radius": radius,
            }));
        }
        LeftAction::SetCameraFilters(filters) => {
            app.send_engine(json!({
                "cmd": "set_play_character_view",
                "camera_only": true,
                "camera_filters": serde_json::to_value(filters.sanitized())
                    .unwrap_or(serde_json::Value::Null),
            }));
        }
        LeftAction::OpenPlugins => {
            app.plugins_modal.open = true;
            crate::editor::plugins::request_snapshot(app);
            app.push_log("[Plugins] Abriendo catálogo…", false);
        }
        LeftAction::OpenSockets => {
            // La ventana nativa de sockets toma la entidad seleccionada del viewport.
            let target = app.selected_entity.clone();
            app.socket_config.open = true;
            app.socket_config.target_id = target.as_ref().map(|entity| entity.id);
            app.socket_config.target_name = target.map(|entity| entity.name).unwrap_or_default();
            if let Some(id) = app.socket_config.target_id {
                app.send_engine(json!({ "cmd": "list_entity_sockets", "entity_id": id }));
                app.send_engine(json!({ "cmd": "list_entity_bones", "entity_id": id }));
            }
        }
        LeftAction::OpenTerraformPicker => {
            // La ventana nativa elige la forma; al elegirla activa la herramienta.
            app.left_sidebar.terraform_picker_open = true;
        }
        LeftAction::OpenLegacyWindow(kind) => {
            let scene_id = app.scenes.active_scene_id;
            if kind == "scene_visual_script" {
                // El editor de nodos lee el grafo del estado nativo del proyecto.
                app.visual_script.context = crate::editor::visual_script::GraphContext::Scene;
                app.visual_script.scene_id = Some(scene_id);
                app.visual_script.scene_name = app.scenes.name_for(scene_id);
                app.visual_script.entity_id = None;
                app.visual_script.error = None;
                app.visual_script.selected = None;
                app.visual_script.loaded = false;
                app.visual_script.open = true;
                return;
            }
            if kind == "scene_script" {
                // El script se lee del estado nativo del proyecto.
                app.left_sidebar.scene_script_open = Some(scene_id);
                app.left_sidebar.scene_script_source = None;
                return;
            }
            // Todos los `kind` conocidos se abren nativamente arriba.
            app.push_log(
                format!("[Editor] Ventana desconocida «{kind}» (escena {scene_id})"),
                true,
            );
        }
        LeftAction::OpenControlBindings(mode) => {
            // Los bindings se leen del `entity_meta` nativo del editor.
            // El personaje efectivo se elige igual que en React (jugador primero).
            app.control_bindings.mode = ControlDeviceMode::parse(mode);
            control_bindings::ensure_character(app);
            app.control_bindings.editor = None;
            app.control_bindings.open = true;
            app.push_log(
                format!("[Controles] Abriendo configuración ({mode})…"),
                false,
            );
        }
        LeftAction::CreateUiScreen(scope) => {
            let list = if scope == "menu" {
                &app.ui_screens.menu
            } else {
                &app.ui_screens.player
            };
            let default_name = format!(
                "{} {}",
                if scope == "menu" { "UI Menu" } else { "HUD" },
                list.len() + 1
            );
            app.left_sidebar.pending_create_ui_screen = Some(CreateUiScreenDraft {
                scope: scope.to_string(),
                name: default_name.clone(),
                default_name,
            });
        }
        LeftAction::CreateBeltHud => {
            // Solo una pantalla Player UI puede estar activa en play: el
            // cinturón va a la activa si la hay (sin tocarla); si no hay
            // ninguna, se crea «Belt» y queda activa.
            let (screen_id, screen_name) = match app.ui_screens.player.iter().find(|s| s.active) {
                Some(screen) => (screen.id.clone(), screen.name.clone()),
                None => {
                    let id = app.ui_screens.next_id();
                    let name = unique_ui_screen_name(&app.ui_screens.player, "Belt");
                    app.ui_screens
                        .player
                        .push(crate::editor::ui_screens::UiScreenEntry {
                            id: id.clone(),
                            name: name.clone(),
                            active: true,
                            enabled: true,
                            script_rhai: String::new(),
                            open_key: String::new(),
                        });
                    app.sync_player_ui_screens();
                    (id, name)
                }
            };
            crate::editor::hud_editor::begin_edit(app, "player", &screen_id);
            app.send_engine(json!({ "cmd": "add_player_ui_template", "template": "belt" }));
            app.push_log(
                format!("[Interfaz de usuario] Cinturón añadido a la pantalla «{screen_name}»"),
                false,
            );
        }
        LeftAction::CreateInventoryHud => {
            // Como el alta normal de menú (sin nombre a elegir) pero con
            // `open_key` TAB, igual que la pantalla por defecto: en play
            // se abre y cierra con TAB (la normalización conserva TAB
            // solo en pantallas `Inventory*`).
            let id = app.ui_screens.next_id();
            let name = unique_ui_screen_name(&app.ui_screens.menu, "Inventory");
            app.ui_screens
                .menu
                .push(crate::editor::ui_screens::UiScreenEntry {
                    id: id.clone(),
                    name: name.clone(),
                    active: false,
                    enabled: true,
                    script_rhai: String::new(),
                    open_key: "TAB".to_string(),
                });
            app.sync_ui_menus();
            crate::editor::hud_editor::begin_edit(app, "menu", &id);
            app.send_engine(json!({ "cmd": "add_player_ui_template", "template": "inventory" }));
            app.push_log(
                format!("[Interfaz de usuario] Inventario añadido a la pantalla «{name}»"),
                false,
            );
        }
        LeftAction::CreateLifeBar => {
            // Como el cinturón: la barra va a la pantalla Player UI activa
            // si la hay; si no hay ninguna, se crea «HUD» y queda activa.
            let (screen_id, screen_name) = match app.ui_screens.player.iter().find(|s| s.active) {
                Some(screen) => (screen.id.clone(), screen.name.clone()),
                None => {
                    let id = app.ui_screens.next_id();
                    let name = unique_ui_screen_name(&app.ui_screens.player, "HUD");
                    app.ui_screens
                        .player
                        .push(crate::editor::ui_screens::UiScreenEntry {
                            id: id.clone(),
                            name: name.clone(),
                            active: true,
                            enabled: true,
                            script_rhai: String::new(),
                            open_key: String::new(),
                        });
                    app.sync_player_ui_screens();
                    (id, name)
                }
            };
            crate::editor::hud_editor::begin_edit(app, "player", &screen_id);
            // Techo de id para que la mini-modal se abra solo con la barra
            // recién creada (mismo flujo que el alta desde la modal HUD).
            // La lista cacheada de la activa (no la última emisión, que
            // puede ser de un menú en edición): techo correcto en ambos casos.
            let ceiling = crate::editor::hud_editor::active_player_hud_elements(app)
                .filter(|elements| elements.screen_id == screen_id)
                .and_then(|elements| {
                    elements
                        .items
                        .iter()
                        .filter(|e| e.kind == crate::editor::hud_editor::HudElementKind::LifeBar)
                        .map(|e| e.id)
                        .max()
                });
            app.hud_editor.pending_creation =
                Some((crate::editor::hud_editor::HudElementKind::LifeBar, ceiling));
            app.send_engine(json!({ "cmd": "add_player_ui_life_bar" }));
            app.push_log(
                format!(
                    "[Interfaz de usuario] Barra de vida añadida a la pantalla «{screen_name}»"
                ),
                false,
            );
        }
        LeftAction::RemoveLifeBar(id) => {
            // El motor solo borra dentro de la pantalla en edición: si la
            // fila listada es la de la activa pero se está editando otra
            // (menú), se entra primero en la suya (como `EditLifeBar`).
            let listed = crate::editor::hud_editor::active_player_hud_elements(app).cloned();
            if let Some(elements) = &listed
                && (!app.hud_editor.open || app.hud_editor.screen_id != elements.screen_id)
            {
                let screen_id = elements.screen_id.clone();
                crate::editor::hud_editor::begin_edit(app, "player", &screen_id);
            }
            app.send_engine(json!({ "cmd": "remove_player_ui_life_bar", "id": id }));
        }
        LeftAction::EditLifeBar(id) => {
            // Misma apertura por elemento que el clic derecho en el viewport
            // (`mini_element` + tarjeta abierta), entrando antes en edición
            // HUD de la pantalla listada si no se está editando esa. No hay
            // comando de selección al motor para ningún tipo HUD: pulsar la
            // barra en el viewport la selecciona (y muestra su gizmo).
            // La pantalla listada es la Player activa CACHEADA: con un
            // menú en edición la última emisión es suya, no la de la barra.
            let listed = crate::editor::hud_editor::active_player_hud_elements(app).cloned();
            if let Some(elements) = &listed
                && (!app.hud_editor.open || app.hud_editor.screen_id != elements.screen_id)
            {
                let screen_id = elements.screen_id.clone();
                crate::editor::hud_editor::begin_edit(app, "player", &screen_id);
            }
            let kind = crate::editor::hud_editor::HudElementKind::LifeBar;
            app.hud_editor.mini_element = Some((kind, id));
            app.hud_editor.open_cards.insert((kind, id));
        }
        LeftAction::RemoveBelt => {
            // El motor solo borra dentro del contexto de edición
            // (`player_ui_screen_key`): sin edición abierta en la pantalla
            // listada se entra primero (como en `EditBelt`). La pantalla
            // listada es la Player activa cacheada, no la última emisión
            // (que puede ser de un menú en edición).
            let listed = crate::editor::hud_editor::active_player_hud_elements(app).cloned();
            if let Some(elements) = &listed
                && (!app.hud_editor.open || app.hud_editor.screen_id != elements.screen_id)
            {
                let screen_id = elements.screen_id.clone();
                crate::editor::hud_editor::begin_edit(app, "player", &screen_id);
            }
            // Un comando por elemento (casillas y textos-número); cada
            // borrado apila SU snapshot de undo en el motor: deshacer el
            // cinturón entero son tantos Ctrl+Z como elementos borrados
            // (sin snapshot único de lote en el contrato actual).
            let removals = listed
                .as_ref()
                .map(|elements| belt_removal_ids(&elements.items))
                .unwrap_or_default();
            for (kind, id) in removals {
                if kind == crate::editor::hud_editor::HudElementKind::Button {
                    app.send_engine(json!({ "cmd": "remove_player_ui_button", "id": id }));
                } else {
                    app.send_engine(json!({ "cmd": "remove_player_ui_text_box", "id": id }));
                }
                // Borrado el elemento, su mini ya no puede seguir abierta.
                if app.hud_editor.mini_element == Some((kind, id)) {
                    app.hud_editor.mini_element = None;
                }
                app.hud_editor.open_cards.remove(&(kind, id));
            }
        }
        LeftAction::EditBelt => {
            // Como `EditLifeBar` pero para el cinturón como grupo: entra
            // en edición HUD de la pantalla listada si hace falta y abre
            // la mini-modal de su primera casilla `belt_*` (de la lista
            // cacheada de la activa, no de la última emisión).
            let listed = crate::editor::hud_editor::active_player_hud_elements(app).cloned();
            if let Some(elements) = &listed
                && (!app.hud_editor.open || app.hud_editor.screen_id != elements.screen_id)
            {
                let screen_id = elements.screen_id.clone();
                crate::editor::hud_editor::begin_edit(app, "player", &screen_id);
            }
            if let Some(id) = listed
                .as_ref()
                .and_then(|elements| belt_first_slot_id(&elements.items))
            {
                let kind = crate::editor::hud_editor::HudElementKind::Button;
                app.hud_editor.mini_element = Some((kind, id));
                app.hud_editor.open_cards.insert((kind, id));
            }
        }
        LeftAction::SetBeltActive(active) => {
            // Como el borrado del grupo: el motor solo aplica props dentro
            // del contexto de edición; se entra primero si hace falta. Cada
            // elemento apila su snapshot de undo en el motor (sin lote único
            // en el contrato actual, igual que `RemoveBelt`).
            let listed = crate::editor::hud_editor::active_player_hud_elements(app).cloned();
            if let Some(elements) = &listed
                && (!app.hud_editor.open || app.hud_editor.screen_id != elements.screen_id)
            {
                let screen_id = elements.screen_id.clone();
                crate::editor::hud_editor::begin_edit(app, "player", &screen_id);
            }
            let items = listed
                .as_ref()
                .map(|elements| belt_removal_ids(&elements.items))
                .unwrap_or_default();
            for (kind, id) in items {
                let Some(element) = listed.as_ref().and_then(|elements| {
                    elements
                        .items
                        .iter()
                        .find(|e| e.kind == kind && e.id == id)
                        .cloned()
                }) else {
                    continue;
                };
                if kind == crate::editor::hud_editor::HudElementKind::Button {
                    crate::editor::hud_editor::set_props(
                        app,
                        &element,
                        json!({ "visible": active }),
                    );
                } else {
                    let mut color = element.text_color.unwrap_or([1.0, 1.0, 1.0, 1.0]);
                    color[3] = if active { 1.0 } else { 0.0 };
                    crate::editor::hud_editor::set_props(
                        app,
                        &element,
                        json!({ "text_color": color }),
                    );
                }
            }
        }
        LeftAction::SetInventoryEnabled { id, enabled } => {
            for screen in &mut app.ui_screens.menu {
                if screen.id == id {
                    screen.enabled = enabled;
                }
            }
            app.sync_ui_menus();
        }
        LeftAction::OpenUiEditor { scope, screen_id } => {
            // Editor nativo compartido por HUD y menús: el motor usa el scope
            // para editar la clave `scope:screen_id` correcta.
            crate::editor::hud_editor::begin_edit(app, scope, &screen_id);
        }
        LeftAction::OpenUiScreenScript { scope, screen_id } => {
            let screens = if scope == "menu" {
                &app.ui_screens.menu
            } else {
                &app.ui_screens.player
            };
            if let Some(screen) = screens.iter().find(|screen| screen.id == screen_id) {
                app.hud_editor.open = false;
                app.left_sidebar.ui_screen_script = Some(UiScreenScriptDraft {
                    scope: scope.to_string(),
                    id: screen.id.clone(),
                    name: screen.name.clone(),
                    source: screen.script_rhai.clone(),
                    open_key: screen.open_key.clone(),
                    element_id: None,
                    element_kind: None,
                });
            }
        }
        LeftAction::DeleteUiScreen { scope, id, name } => {
            // La ventana nativa confirma y sincroniza el catálogo con el motor.
            app.left_sidebar.pending_delete_ui_screen = Some(DeleteUiScreenDraft {
                scope: scope.to_string(),
                id,
                name,
            });
        }
        LeftAction::SetActiveUiScreen(screen_id) => {
            // 100% nativo: el editor es la fuente de verdad del catálogo.
            for screen in &mut app.ui_screens.player {
                screen.active = screen_id.as_deref() == Some(screen.id.as_str());
            }
            app.left_sidebar.active_ui_screen = screen_id.clone();
            app.sync_player_ui_screens();
            app.send_engine(json!({
                "cmd": "set_active_player_ui_screen",
                "screen_id": screen_id,
            }));
            // La caché guardaba la pantalla activa anterior: sin repedir
            // su lista, los subs «Life»/«Belt» dejan de listar (mismatch).
            app.request_active_hud_elements_list();
        }
        LeftAction::ImportAsset(kind) => import_asset(app, kind),
        LeftAction::OpenCreateEntity => {
            app.left_sidebar.create_entity_open = true;
        }
        LeftAction::OpenModelLibrary => {
            app.left_sidebar.model_library_open = true;
            // Refresca el espejo de entidades (snapshot existente del motor)
            // para que el bloqueo por uso de la biblioteca sea actual.
            app.request_world_sync();
        }
        LeftAction::GlobalizeModel { path, name } => {
            // La modal nativa pide confirmación antes de enviar el comando.
            app.left_sidebar.globalize_model = Some(GlobalizeModelDraft { path, name });
        }
        LeftAction::ClearScene => {
            // La modal nativa pide confirmación antes de vaciar los DEMO.
            app.left_sidebar.pending_clear_scene = true;
        }
        LeftAction::OpenRemoveAsset { kind, path, name } => {
            // La modal nativa confirma antes de enviar el comando de borrado.
            app.left_sidebar.pending_remove_asset = Some(RemoveAssetDraft { kind, path, name });
        }
        LeftAction::OpenFontDetails(asset) => {
            // La caché se conserva para que `ensure_font_preview` pueda dar de
            // baja la familia anterior si se cambia de fuente sin cerrar la modal.
            app.left_sidebar.font_details = Some(asset);
        }
        LeftAction::SetActiveTool(tool) => {
            app.left_sidebar.active_tool = if tool.is_empty() { None } else { Some(tool) };
            // Cambiar de herramienta despawna el ghost en silencio en el motor
            // (sin `ToolCancelled` en la rama no vacía): el hint no debe sobrevivir.
            app.placement_hint = None;
            app.send_engine(json!({ "cmd": "set_active_tool", "tool": tool }));
        }
        LeftAction::QuickBuild { active } => {
            if active {
                // Desactivar: se apaga el ghost directamente en el motor.
                app.quick_build_active = None;
                app.placement_hint = None;
                app.send_engine(json!({ "cmd": "set_active_tool", "tool": "" }));
                app.push_log("[Quick build] Desactivando…", false);
            } else {
                // Los blueprints ya están en el estado nativo del editor.
                app.left_sidebar.quick_build_open = true;
                app.push_log("[Quick build] Abriendo blueprints…", false);
            }
        }
    }
}

fn import_asset(app: &mut EditorApp, kind: AssetKind) {
    let filter_name = match kind {
        AssetKind::Model => "Modelo 3D",
        AssetKind::Sprite | AssetKind::HudImage | AssetKind::Background => "Imagen",
        AssetKind::Sound => "Audio",
        AssetKind::Font => "Fuente",
    };
    let Some(path) = rfd::FileDialog::new()
        .add_filter(filter_name, kind.extensions())
        .pick_file()
    else {
        return;
    };
    let path_text = path.to_string_lossy().to_string();
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("recurso")
        .to_string();

    if kind == AssetKind::Model {
        app.request_model_import(path_text, name, None);
        return;
    }
    app.send_engine(json!({
        "cmd": kind.load_command(),
        "path": path_text,
        "name": name,
    }));
    app.push_log(format!("[Recursos] Importando «{name}»…"), false);
}

/// Comando para iniciar la colocación con ghost de una entidad nueva.
/// Reutiliza el mismo mecanismo que Construcción rápida (`quick_build_place`),
/// pero en modo `preview_place_once`: el modelo sigue al cursor y se coloca
/// con un click, tras el cual la herramienta se desactiva.
fn begin_entity_placement_command(kind: EntityKind, asset: String) -> serde_json::Value {
    let (entity_kind, category) = match kind {
        EntityKind::Character => ("character", "character"),
        EntityKind::Environment => ("scenario", "environment"),
        EntityKind::Object => ("model", "object"),
        EntityKind::Weapon => ("model", "weapon"),
        EntityKind::Projectile => ("projectile", "projectile"),
        EntityKind::Animal => ("model", "animal"),
        EntityKind::Creature => ("model", "creature"),
    };
    json!({
        "cmd": "set_active_tool",
        "tool": "quick_build_place",
        "preview_path": asset,
        "preview_kind": "model",
        "preview_scale": [1.0, 1.0, 1.0],
        "preview_entity_category": category,
        "preview_spawn_kind": entity_kind,
        "preview_place_once": true,
    })
}

pub(crate) fn create_entity(app: &mut EditorApp, kind: EntityKind, asset: String) {
    if app.cli.context.is_3d() {
        app.send_engine(begin_entity_placement_command(kind, asset));
        // El motor emitirá `quick_build_ghost_ready`, pero mostramos el hint
        // ya mismo para que no haya que adivinar qué hacer en el viewport.
        app.placement_hint = Some(
            crate::editor::i18n::tr(
                app.cli.locale,
                "Move the cursor over the world and click to place the entity",
            )
            .to_string(),
        );
        return;
    }
    let command = match kind {
        EntityKind::Character => "load_character",
        EntityKind::Environment
        | EntityKind::Object
        | EntityKind::Weapon
        | EntityKind::Animal
        | EntityKind::Creature => "load_scenario",
        EntityKind::Projectile => "load_projectile",
    };
    app.send_engine(json!({ "cmd": command, "path": asset }));
    app.push_log(
        format!(
            "[Entidad] Creando {:?} desde el recurso seleccionado…",
            kind
        ),
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn footer(ui: &mut egui::Ui, locale: Locale, actions: &mut Vec<LeftAction>) -> Option<Locale> {
    // Una sola fila: Plugins ocupa el ancho restante y el combo conserva el
    // suyo (120 px); el hueco entre ambos es el `item_spacing` del tema.
    let language_width = 120.0;
    let gap = ui.spacing().item_spacing.x;
    let plugins_width = (ui.available_width() - language_width - gap).max(0.0);

    let mut next = None;
    ui.horizontal(|ui| {
        if widgets::wide_button_solid_bold_sized(
            ui,
            plugins_width,
            icons::PUZZLE_PIECE,
            crate::editor::i18n::tr(locale, "Plugins"),
            crate::editor::i18n::tr(locale, "Open the plugins catalog"),
            crate::editor::theme::ACCENT,
            Color32::WHITE,
        ) {
            actions.push(LeftAction::OpenPlugins);
        }

        next = widgets::language_combo(ui, language_width, locale);
    });

    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activating_a_screen_reprobes_its_hud_list() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.ui_screens
            .player
            .push(crate::editor::ui_screens::UiScreenEntry {
                id: "hud-2".to_string(),
                name: "HUD 2".to_string(),
                active: false,
                enabled: true,
                script_rhai: String::new(),
                open_key: String::new(),
            });

        apply_action(
            &mut app,
            LeftAction::SetActiveUiScreen(Some("hud-2".to_string())),
        );

        // Tras activar, la lista de la nueva pantalla se repide (probe):
        // sin él, la caché sigue con la anterior y «Life»/«Belt» no listan.
        let pending = app.pending_engine.borrow();
        assert!(
            pending.iter().any(|cmd| {
                cmd["cmd"] == "set_player_ui_edit_mode"
                    && cmd["active"] == true
                    && cmd["screen_id"] == "hud-2"
            }),
            "pending: {pending:?}"
        );
    }

    #[test]
    fn section_toggles_open_and_closed() {
        let mut state = SidebarLeftState::default();

        state.toggle_section(Section::Scenes);
        assert_eq!(state.open_section, Some(Section::Scenes));

        state.toggle_section(Section::Scenes);
        assert_eq!(state.open_section, None);
    }

    #[test]
    fn sub_accordion_toggles_open_and_closed() {
        let mut state = SidebarLeftState::default();

        state.toggle_sub("scenes_programming");
        assert_eq!(state.open_sub, Some("scenes_programming"));

        state.toggle_sub("scenes_programming");
        assert_eq!(state.open_sub, None);
    }

    #[test]
    fn switching_section_resets_open_sub() {
        let mut state = SidebarLeftState::default();

        state.toggle_section(Section::Scenes);
        state.toggle_sub("scenes_programming");
        state.toggle_section(Section::Camera);

        assert_eq!(state.open_section, Some(Section::Camera));
        assert_eq!(state.open_sub, None);
    }

    #[test]
    fn assistant_keys_open_the_documented_sections() {
        let mut state = SidebarLeftState::default();

        assert!(state.open_section_key("scenes"));
        assert_eq!(state.open_section, Some(Section::Scenes));

        assert!(state.open_section_key("herramientas"));
        assert_eq!(state.open_section, Some(Section::Tools));

        assert!(!state.open_section_key("shell"));
        assert_eq!(state.open_section, Some(Section::Tools));
    }

    #[test]
    fn assistant_entities_key_opens_the_create_entity_modal() {
        let mut state = SidebarLeftState::default();

        assert!(state.open_section_key("entities"));
        assert!(state.create_entity_open);
        assert_eq!(state.open_section, None);
    }

    #[test]
    fn create_entity_uses_one_shot_ghost_placement() {
        let cmd = begin_entity_placement_command(EntityKind::Character, "model_hero".into());

        assert_eq!(cmd["cmd"], "set_active_tool");
        assert_eq!(cmd["tool"], "quick_build_place");
        assert_eq!(cmd["preview_path"], "model_hero");
        assert_eq!(cmd["preview_kind"], "model");
        assert_eq!(cmd["preview_entity_category"], "character");
        assert_eq!(cmd["preview_spawn_kind"], "character");
        assert_eq!(cmd["preview_place_once"], true);
    }

    /// Lista HUD mínima de un cinturón de plantilla (ids entrelazados
    /// botón/texto, como `belt_hud_elements`) más señuelos: un texto «1»
    /// ajeno y un botón que no es casilla.
    fn belt_test_items() -> Vec<crate::editor::hud_editor::HudElement> {
        let mut buttons = Vec::new();
        let mut boxes = Vec::new();
        for number in (1..=rai_engine_core::player_ui::BELT_SLOT_COUNT).rev() {
            let button_id = 100 + 2 * (number as u32 - 1);
            buttons.push(json!({
                "id": button_id,
                "key": format!("belt_{number}"),
                "text": {"kind": "literal", "value": ""},
                "shape_type": "rect",
                "round": 4.0,
                "background_color": [0.1, 0.1, 0.1, 0.9],
                "transparency_background": 1.0,
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "transparency_text": 1.0,
                "font_size": 20.0,
                "padding_x": 8.0,
                "padding_y": 8.0,
                "border_color": [0.5, 0.5, 0.5, 1.0],
                "border_weight": 1.0,
                "z_index": 0,
                "locked": false
            }));
            boxes.push(json!({
                "id": button_id + 1,
                "font_path": "",
                "font_name": "",
                "text": {"kind": "literal", "value": number.to_string()},
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "font_size": 16.0,
                "z_index": 0,
                "locked": false
            }));
        }
        // Señuelos: texto «1» sin casilla adyacente y botón no-cinturón.
        boxes.push(json!({
            "id": 900,
            "font_path": "",
            "font_name": "",
            "text": {"kind": "literal", "value": "1"},
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "font_size": 16.0,
            "z_index": 0,
            "locked": false
        }));
        buttons.push(json!({
            "id": 901,
            "key": "slot_1",
            "text": {"kind": "literal", "value": ""},
            "shape_type": "rect",
            "round": 4.0,
            "background_color": [0.1, 0.1, 0.1, 0.9],
            "transparency_background": 1.0,
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "transparency_text": 1.0,
            "font_size": 20.0,
            "padding_x": 8.0,
            "padding_y": 8.0,
            "border_color": [0.5, 0.5, 0.5, 1.0],
            "border_weight": 1.0,
            "z_index": 0,
            "locked": false
        }));
        crate::editor::hud_editor::HudElements::from_event(&json!({
            "scope": "player",
            "screen_id": "hud-main",
            "boxes": boxes,
            "buttons": buttons,
        }))
        .items
    }

    #[test]
    fn belt_group_resolves_first_slot_and_all_removal_ids() {
        use crate::editor::hud_editor::HudElementKind;
        let items = belt_test_items();

        assert_eq!(belt_slot_number("belt_1"), Some(1));
        assert_eq!(belt_slot_number("belt_9"), Some(9));
        assert_eq!(belt_slot_number("belt_10"), None);
        assert_eq!(belt_slot_number("slot_1"), None);

        // Primera casilla por número, no por orden de lista (viene al revés).
        assert_eq!(belt_first_slot_id(&items), Some(100));

        // Botón + texto-número por casilla ascendente; sin señuelos.
        let mut expected = Vec::new();
        for number in 1..=rai_engine_core::player_ui::BELT_SLOT_COUNT as u32 {
            let button_id = 100 + 2 * (number - 1);
            expected.push((HudElementKind::Button, button_id));
            expected.push((HudElementKind::Text, button_id + 1));
        }
        assert_eq!(belt_removal_ids(&items), expected);
    }

    #[test]
    fn belt_group_is_absent_without_slots() {
        assert_eq!(belt_first_slot_id(&[]), None);
        assert!(belt_removal_ids(&[]).is_empty());
        assert!(!belt_group_active(&[]));
    }

    #[test]
    fn belt_group_active_derives_from_slots_and_number_texts() {
        use crate::editor::hud_editor::HudElementKind;
        let mut items = belt_test_items();
        // Recién parseado: casillas visibles (sin campo = visible) y numeros
        // con alfa 1 ⇒ grupo activado.
        assert!(belt_group_active(&items));

        // Una casilla oculta ⇒ mixto ⇒ apagado.
        {
            let slot = items
                .iter_mut()
                .find(|e| e.kind == HudElementKind::Button && e.key == "belt_3")
                .expect("belt_3");
            slot.visible = false;
        }
        assert!(!belt_group_active(&items));
        {
            let slot = items
                .iter_mut()
                .find(|e| e.kind == HudElementKind::Button && e.key == "belt_3")
                .expect("belt_3");
            slot.visible = true;
        }
        assert!(belt_group_active(&items));

        // Un texto-número con alfa 0 ⇒ apagado aunque las casillas estén.
        {
            let text = items
                .iter_mut()
                .find(|e| e.kind == HudElementKind::Text && e.id == 103)
                .expect("texto belt_2");
            if let Some(color) = &mut text.text_color {
                color[3] = 0.0;
            }
        }
        assert!(!belt_group_active(&items));
    }

    #[test]
    fn each_entity_kind_keeps_its_spawn_kind_and_category() {
        let cases = [
            (EntityKind::Character, "character", "character"),
            (EntityKind::Environment, "scenario", "environment"),
            (EntityKind::Object, "model", "object"),
            (EntityKind::Weapon, "model", "weapon"),
            (EntityKind::Projectile, "projectile", "projectile"),
            (EntityKind::Animal, "model", "animal"),
            (EntityKind::Creature, "model", "creature"),
        ];
        for (kind, spawn_kind, category) in cases {
            let cmd = begin_entity_placement_command(kind, "asset".into());
            assert_eq!(cmd["preview_spawn_kind"], spawn_kind);
            assert_eq!(cmd["preview_entity_category"], category);
        }
    }
}
