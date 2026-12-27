use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetKind;
use crate::editor::control_bindings::{self, ControlDeviceMode};
use crate::editor::script_editors::{self, ScriptKind};
use crate::editor::ui_scope::{UiScopeDraft, UiTarget};
use crate::editor::world::Camera2d;

use super::helpers::{belt_first_slot_id, belt_removal_ids, unique_ui_screen_name};
use super::state::{
    CreateSceneDraft, CreateUiScreenDraft, DeleteSceneDraft, DeleteUiScreenDraft, EntityKind,
    GlobalizeModelDraft, RemoveAssetDraft, SceneSwitchDraft, UiScreenScriptDraft,
};

pub(crate) enum LeftAction {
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
    /// Opens the native object sculpt window.
    OpenSculptPicker,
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
    SetGameLanguage(String),
    SetInventoryEnabled {
        id: String,
        enabled: bool,
    },
    /// Crea una barra de vida por defecto en la pantalla Player UI activa;
    /// si no hay ninguna, crea antes una «HUD» activa (como el cinturón).
    CreateLifeBar,
    /// Sets the global maximum life (no life bar needed).
    SetPlayerMaxLife(f32),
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
    /// Shares a row with every scene, or keeps it in the current one (confirmed).
    SetUiScope {
        target: UiTarget,
        name: String,
        global: bool,
    },
    DuplicateUiScreen(String),
    DuplicateLifeBar(u32),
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
    /// Opens the figures picker window (no figure selected until the user clicks one).
    OpenShapesTool,
}

pub(crate) fn apply_action(app: &mut EditorApp, action: LeftAction) {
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
                app.scenes.switch_blocked_target = Some(id);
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
            app.send_engine(json!({ "cmd": "set_camera2d", "x": x, "y": y, "half_h": half_h }));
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
            app.left_sidebar.sculpt.picker_open = false;
            app.left_sidebar.terraform_picker_open = true;
        }
        LeftAction::OpenSculptPicker => {
            app.left_sidebar.terraform_picker_open = false;
            app.left_sidebar.sculpt.picker_open = true;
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
                if script_editors::is_dirty(app, ScriptKind::Scene) {
                    script_editors::request_close(app, ScriptKind::Scene);
                    return;
                }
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
            let (screen_id, screen_name) =
                match app.shown_ui_screens().player.iter().find(|s| s.active) {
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
                                scene_id: app.ui_scene(),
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
                    scene_id: app.ui_scene(),
                });
            app.sync_ui_menus();
            crate::editor::hud_editor::begin_edit(app, "menu", &id);
            app.send_engine(json!({ "cmd": "add_player_ui_template", "template": "inventory" }));
            app.push_log(
                format!("[Interfaz de usuario] Inventario añadido a la pantalla «{name}»"),
                false,
            );
        }
        LeftAction::SetPlayerMaxLife(max_health) => {
            app.player_max_life = max_health;
            app.send_engine(json!({ "cmd": "set_player_max_life", "max_health": max_health }));
        }
        LeftAction::CreateLifeBar => {
            // Como el cinturón: la barra va a la pantalla Player UI activa
            // si la hay; si no hay ninguna, se crea «HUD» y queda activa.
            let (screen_id, screen_name) =
                match app.shown_ui_screens().player.iter().find(|s| s.active) {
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
                                scene_id: app.ui_scene(),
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
        LeftAction::SetGameLanguage(language) => {
            let command = json!({ "cmd": "set_language", "language": language });
            app.apply_engine_command(&command);
            app.send_engine(command);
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
            if script_editors::is_dirty(app, ScriptKind::UiScreen) {
                script_editors::request_close(app, ScriptKind::UiScreen);
            } else if let Some(screen) = screens.iter().find(|screen| screen.id == screen_id) {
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
            app.set_active_hud(screen_id.as_deref());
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
        LeftAction::SetUiScope {
            target,
            name,
            global,
        } => {
            app.left_sidebar.ui_scope = Some(UiScopeDraft {
                target,
                name,
                global,
            });
        }
        LeftAction::DuplicateUiScreen(id) => {
            crate::editor::ui_scope::duplicate_screen(app, &id);
        }
        LeftAction::DuplicateLifeBar(id) => {
            crate::editor::ui_scope::duplicate_life_bar(app, id);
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
            if tool != "place_box_shape" {
                // Another tool takes over: the figure picker has nothing to place.
                app.left_sidebar.shapes_window_open = false;
                app.left_sidebar.figure_placing = false;
                app.left_sidebar.box_shape_tool.shape = None;
            }
            if tool == "place_box_shape" {
                let Some(shape) = app.left_sidebar.box_shape_tool.shape.clone() else {
                    app.left_sidebar.active_tool = None;
                    app.send_engine(json!({ "cmd": "set_active_tool", "tool": "" }));
                    return;
                };
                let cfg = &app.left_sidebar.box_shape_tool;
                let tex = if cfg.texture_path.trim().is_empty() {
                    None
                } else {
                    Some(cfg.texture_path.clone())
                };
                app.send_engine(json!({
                    "cmd": "set_active_tool",
                    "tool": tool,
                    "preview_name": cfg.name,
                    "box_shape": shape,
                    "box_width": cfg.width.max(0.05),
                    "box_height": cfg.height.max(0.05),
                    "box_depth": cfg.depth.max(0.05),
                    "box_color": [cfg.color_r.clamp(0.0,1.0), cfg.color_g.clamp(0.0,1.0), cfg.color_b.clamp(0.0,1.0), 1.0],
                    "box_texture_path": tex,
                    "box_texture_repeat": [cfg.repeat_u.max(0.01), cfg.repeat_v.max(0.01)],
                    "box_steps": cfg.steps.clamp(1,64),
                    "box_collision": cfg.collision,
                    "box_snap": cfg.snap,
                    // One figure per pick: the picker comes back afterwards.
                    "preview_place_once": true,
                    "box_yaw_deg": cfg.rotation_deg[1],
                    "box_rotation_deg": cfg.rotation_deg
                }));
            } else {
                app.send_engine(json!({ "cmd": "set_active_tool", "tool": tool }));
            }
        }
        LeftAction::OpenShapesTool => {
            // Open the picker window with NO figure selected and no placement.
            app.left_sidebar.shapes_window_open = true;
            app.left_sidebar.figure_placing = false;
            app.left_sidebar.box_shape_tool.shape = None;
            app.left_sidebar.active_tool = None;
            app.placement_hint = None;
            app.send_engine(json!({ "cmd": "set_active_tool", "tool": "" }));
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

pub(super) fn import_asset(app: &mut EditorApp, kind: AssetKind) {
    let filter_name = match kind {
        AssetKind::Model => "3D model",
        AssetKind::Sprite | AssetKind::HudImage | AssetKind::Background => "Image",
        AssetKind::Sound => "Audio",
        AssetKind::Font => "Font",
    };
    let filter_name = crate::editor::i18n::tr(app.cli.locale, filter_name);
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
pub(super) fn begin_entity_placement_command(kind: EntityKind, asset: String) -> serde_json::Value {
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
