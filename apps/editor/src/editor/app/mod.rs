//! Estado raíz de la aplicación egui.

pub use self::build::{BuildEvent, BuildPlatform, PendingBuild};
pub use self::events::{ControlSummary, DebugMetrics, PlayView, SelectedEntity};
pub use self::logs::LogEntry;
#[cfg(test)]
pub use self::logs::format_log_entries;
pub use self::save::PendingSave;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use winit::event_loop::EventLoopProxy;

use crate::editor::assets::AssetLists;
use crate::editor::cli::Cli;
use crate::editor::project_state::ProjectState;
use crate::editor::save::SaveSuccess;
use crate::editor::scenes::SceneList;
use crate::editor::socket_config::SocketConfigState;
use crate::editor::ui::sidebar_left::SidebarLeftState;
use crate::editor::ui::sidebar_right::SidebarRightState;
use crate::editor::ui_screens::{UiScreenEntry, UiScreenLists};
use crate::editor::user_event::UserEvent;
use crate::editor::world::WorldSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorStatus {
    Starting,
    Ready,
    Error,
}

/// Acción elegida en la modal nativa de salida; el host la aplica en el frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExitAction {
    Save,
    Discard,
    Cancel,
}

/// Máximo de líneas visibles en la consola (la vista filtrada).
pub const MAX_LOG_ENTRIES: usize = 1000;

/// Máximo de líneas retenidas en el historial completo en segundo plano.
pub const MAX_LOG_HISTORY: usize = 10_000;

pub struct EditorApp {
    pub cli: Cli,
    pub status: EditorStatus,
    pub preview_playing: bool,
    /// Aviso textual de snap durante el arrastre del gizmo 2D.
    pub snap_hint_visible: bool,
    pub debug_mode: bool,
    pub saving: bool,
    pub has_saved_once: bool,
    pub auto_save_enabled: bool,
    pub save_path: Option<PathBuf>,
    pub extract_dir: Option<PathBuf>,
    pub save_error: Option<String>,
    /// Vista filtrada que pinta la consola.
    pub log: Vec<LogEntry>,
    /// Historial completo en segundo plano; los checks solo filtran `log`.
    pub log_history: Vec<LogEntry>,
    /// Escenarios ya registrados en la carga actual (evita líneas repetidas).
    pub logged_scenarios: std::collections::HashSet<String>,
    /// Carga de escena/proyecto en curso: los elementos del mundo se resumen.
    pub scene_loading: bool,
    /// Capas de log activas (consola inferior + stderr del motor).
    pub log_layers: rai_engine_core::logging::LogLayers,
    /// Nivel del selector de la consola; `Debug` revela también `Runtime`/teclas.
    pub log_verbosity: rai_engine_core::logging::LogVerbosity,
    /// Borrador de la consola Rhai de la barra inferior.
    pub rhai_console_input: String,
    /// Historial de snippets enviados desde la consola Rhai (↑/↓).
    pub rhai_console_history: Vec<String>,
    /// Posición durante la navegación del historial (`None` = borrador).
    pub rhai_console_history_index: Option<usize>,
    /// Borrador guardado al empezar a navegar el historial.
    pub rhai_console_draft: Option<String>,
    /// ¿El campo de la consola tenía foco el frame anterior? Permite
    /// interceptar ↑/↓ antes de que el `TextEdit` los procese.
    pub rhai_console_focused: bool,
    /// Catálogo de autocompletado de la consola (core, derivado de los
    /// preámbulos del perfil activo); vacío = aún no cargado.
    pub rhai_console_candidates: Vec<rai_engine_core::scripting::ConsoleCompletionCandidate>,
    /// Id del `TextEdit` de la consola en el último frame (cursor/ghost).
    pub rhai_console_field_id: Option<egui::Id>,
    /// Elemento resaltado de la lista de sugerencias, si la hay.
    pub rhai_console_completion_index: Option<usize>,
    /// ¿El usuario navegó/hoveró la lista en esta apertura? (Enter acepta
    /// solo con selección activa; ver `bottom_bar`.)
    pub rhai_console_completion_active: bool,
    /// Token para el que se fijaron índice/activo (se resetean al cambiar).
    pub rhai_console_completion_token: String,
    /// Token suprimido con Esc: sin ghost/lista hasta que el token cambie.
    pub rhai_console_completion_suppressed: Option<String>,
    /// Validación de Vulkan aplicada en esta sesión. El check «Vulkan» guarda la
    /// preferencia para el próximo arranque; no puede cambiarla en caliente.
    pub vulkan_validation_active: bool,
    /// Modal informativa: el cambio de validación necesita reiniciar el motor.
    pub vulkan_restart_notice: bool,
    pub metrics: Option<DebugMetrics>,
    /// Muestra el overlay de métricas dentro del viewport del motor.
    pub show_metrics: bool,
    /// Posición instantánea de la cámara activa, leída del motor cada frame
    /// por el host junto a las métricas; alimenta la píldora «CAM …» del
    /// viewport. En 2D solo x/y son significativos (z = 0.0).
    pub camera_position: Option<[f32; 3]>,
    /// Shows the puffin profiling panel (only built with the `profiling` feature).
    #[cfg(feature = "profiling")]
    pub show_profiling: bool,
    pub world: WorldSettings,
    pub world_sync_pending: bool,
    pub scenes: SceneList,
    /// Estado del editor de sockets (ventana nativa).
    pub socket_config: SocketConfigState,
    /// Estado de la ventana nativa de propiedades de entidad.
    pub entity_properties: crate::editor::entity_properties::EntityPropertiesState,
    /// Pending `remove_retarget_source` requests waiting for the engine result.
    pub pending_retarget_removals: Vec<crate::editor::retarget::PendingRetargetRemoval>,
    /// `entity_meta` archived on `entity_removed`, restored if the engine emits
    /// `entity_restored` (undo/redo of an entity deletion).
    pub removed_entity_meta: std::collections::HashMap<u64, Value>,
    /// Estado de la ventana nativa de configuración de controles.
    pub control_bindings: crate::editor::control_bindings::ControlBindingsState,
    /// Estado de la ventana nativa del generador de mundo.
    pub worldgen: crate::editor::worldgen::WorldGenState,
    /// Estado de la ventana nativa del catálogo de plugins.
    pub plugins_modal: crate::editor::plugins::PluginsModalState,
    /// Estado de la ventana nativa del plugin Texture Upscale (lista de
    /// modelos, cola de trabajos en segundo plano y revisión).
    pub texture_upscale: crate::editor::texture_upscale::TextureUpscaleState,
    pub plugin_ui_modal: crate::editor::plugin_ui_modal::PluginUiModalState,
    /// Chat flotante de RAI-AGENT (estado, backend y comandos pendientes).
    pub assistant: crate::editor::assistant::AssistantState,
    /// Estado de la ventana nativa del editor de HUD.
    pub hud_editor: crate::editor::hud_editor::HudEditorState,
    /// Elementos del HUD que envía el motor (última emisión).
    pub hud_elements: crate::editor::hud_editor::HudElements,
    /// Última lista del motor por pantalla (`(scope, screen_id)`): los
    /// subs «Belt»/«Life» leen de aquí la de la pantalla Player activa,
    /// para que editar otra pantalla (p. ej. un menú) no los vacíe.
    pub hud_elements_by_screen: crate::editor::hud_editor::HudElementsByScreen,
    /// Alto real del contenido de la ventana de definición de tooltip
    /// (recto del Frame en su `show_in_window`; sistema dinámico).
    pub tooltip_content_height: f32,
    pub assets: AssetLists,
    pub ui_screens: UiScreenLists,
    /// Último estado de proyecto del editor (blueprints, entidades, etc.).
    pub project_state: ProjectState,
    /// Scripts Rhai de escena editados en la ventana nativa (id de escena → código).
    pub scene_scripts: std::collections::BTreeMap<u64, String>,
    /// Estado de la ventana nativa del editor visual de lógica (nodos).
    pub visual_script: crate::editor::visual_script::VisualScriptState,
    /// Blueprint activo de construcción rápida.
    pub quick_build_active: Option<String>,
    pub player_controls: Option<ControlSummary>,
    /// Fondo 2D activo (ruta del asset), sincronizado con el motor.
    pub background_path: Option<String>,
    /// Comandos de propagación de herencia pendientes de enviar al motor
    /// (se despachan sin volver a registrarse como overrides).
    pub blueprint_sync_commands: Vec<serde_json::Value>,
    pub selected_entity: Option<SelectedEntity>,
    pub play_view: Option<PlayView>,
    /// Id de una entidad cuyo modal de propiedades se abrirá al seleccionarse.
    pub pending_properties: Option<u64>,
    /// Confirmación de salida nativa abierta.
    pub(crate) exit_confirm_open: bool,
    /// Acción de salida pendiente de aplicar por el host.
    pub(crate) pending_exit_action: Option<ExitAction>,
    pub request_seq: u64,
    pub pending_save: Option<PendingSave>,
    /// Build de juego confirmado, esperando el empaquetado intermedio.
    pub pending_build: Option<PendingBuild>,
    /// Job de cook+instalador corriendo en segundo plano.
    pub build_running: bool,
    /// Canal de salida del job de build (se drena cada frame).
    pub build_events: Option<std::sync::mpsc::Receiver<BuildEvent>>,
    /// Selector de plataforma del build abierto.
    pub build_modal_open: bool,
    pub build_platform: BuildPlatform,
    /// Borrador de la carpeta de salida del instalador (campo de la modal).
    pub build_out_draft: String,
    /// Proxy del event loop para el timeout de guardado.
    pub proxy: Option<EventLoopProxy<UserEvent>>,
    pub left_sidebar: SidebarLeftState,
    pub right_sidebar: SidebarRightState,
    /// Importación de modelos con varias variantes internas.
    pub model_split: crate::editor::model_split::ModelSplitState,
    /// Miniaturas de los modelos de la biblioteca (cache por `model_id`).
    pub model_thumbnails: crate::editor::model_thumbnails::ModelThumbnailCache,
    /// Rectángulo central (en puntos) donde el motor dibuja la escena.
    pub viewport_rect: Option<egui::Rect>,
    /// Canal de comandos hacia el motor in-process (se drena en cada frame).
    pub pending_engine: std::cell::RefCell<Vec<Value>>,
    /// El motor del proyecto se está construyendo; el viewport muestra un placeholder.
    pub engine_loading: bool,
    /// Error de arranque del motor, mostrado en el viewport.
    pub engine_error: Option<String>,
    /// Texto flotante sobre el viewport mientras una herramienta de colocación
    /// está activa (Crear entidad / Construcción rápida).
    pub placement_hint: Option<String>,
    /// FPS máximo detectado entre los monitores disponibles. Se usa para filtrar
    /// el selector de FPS y para acotar «Sin límite» al refresco real.
    pub monitor_max_fps: u32,
}

mod build;
mod events;
mod logs;
mod save;

impl EditorApp {
    pub fn new(cli: Cli) -> Self {
        let mut project_state = cli
            .extract_dir
            .as_deref()
            .map(Path::new)
            .and_then(ProjectState::from_manifest_dir)
            .unwrap_or_default();
        // Plantilla 3D nueva: los tooltips de la fila demo ya están creados y
        // se pueden editar/borrar desde el accordion del SidebarLeft.
        // El launcher no pasa `--extract-dir` (sesión nueva), así que el
        // criterio de proyecto nuevo es que no haya `--save-path`.
        if cli.context.is_3d()
            && cli.save_path.is_none()
            && project_state.interaction_tooltips.is_empty()
        {
            project_state.interaction_tooltips = crate::editor::ui::sidebar_left::demo_tooltips();
        }
        let mut ui_screens = UiScreenLists::from_state(&project_state);
        // Plantilla nueva (2D o 3D): el motor ya crea un HUD por defecto al
        // arrancar, así que el catálogo del sidebar debe reflejarlo para poder
        // editarlo o borrarlo.
        if cli.save_path.is_none() && ui_screens.player.is_empty() {
            let (id, name) = if cli.context.is_3d() {
                (
                    rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_PLAYER_UI_SCREEN_ID,
                    rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_PLAYER_UI_SCREEN_NAME,
                )
            } else {
                (
                    rai_engine_core::editor_defaults::player_ui::DEFAULT_2D_PLAYER_UI_SCREEN_ID,
                    rai_engine_core::editor_defaults::player_ui::DEFAULT_2D_PLAYER_UI_SCREEN_NAME,
                )
            };
            ui_screens.player.push(UiScreenEntry {
                id: id.to_string(),
                name: name.to_string(),
                active: true,
                enabled: true,
                script_rhai: String::new(),
                open_key: String::new(),
            });
        }
        // Plantilla 3D nueva: el motor siembra el menú de configuración de
        // ejemplo; el catálogo del sidebar debe listarlo para poder editarlo.
        if cli.context.is_3d() && cli.save_path.is_none() && ui_screens.menu.is_empty() {
            ui_screens.menu.push(UiScreenEntry {
                id: rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID
                    .to_string(),
                name: rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_NAME
                    .to_string(),
                active: false,
                enabled: true,
                script_rhai: crate::editor::ui_screens::DEMO_SETTINGS_MENU_SCRIPT.to_string(),
                open_key: "ESC".to_string(),
            });
        }
        // Pantalla de inventario por defecto (2D y 3D): el motor la garantiza
        // en cada carga igual que el crosshair; el catálogo del sidebar debe
        // reflejarla siempre que falte (proyecto nuevo o existente sin ella;
        // si el usuario la borra y guarda, vuelve a aparecer al recargar).
        let has_inventory_screen = ui_screens.menu.iter().any(|screen| {
            screen.id
                == rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID
                || rai_engine_core::editor_defaults::player_ui::is_inventory_screen_name(
                    &screen.name,
                )
        });
        if !has_inventory_screen {
            ui_screens.menu.push(UiScreenEntry {
                id: rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID
                    .to_string(),
                name:
                    rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_NAME
                        .to_string(),
                active: false,
                enabled: true,
                script_rhai: String::new(),
                open_key: rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_OPEN_KEY
                    .to_string(),
            });
        }
        let scene_scripts: std::collections::BTreeMap<u64, String> = project_state
            .scenes
            .iter()
            .filter_map(|scene| {
                let id = scene.get("id")?.as_u64()?;
                let source = scene.get("sceneScriptRhai")?.as_str()?;
                Some((id, source.to_string()))
            })
            .collect();
        let vulkan_validation = crate::editor::vulkan_debug::effective();
        let mut log_layers = rai_engine_core::logging::layers();
        // El check «Vulkan» representa la validación; si `RAI_LOG_LAYERS` fija las
        // capas explícitamente, se respeta esa elección y no se pisa el bit.
        if std::env::var("RAI_LOG_LAYERS").is_err() {
            log_layers.set(
                rai_engine_core::logging::LogLayer::Vulkan,
                vulkan_validation,
            );
            rai_engine_core::logging::set_layers(log_layers);
        }
        Self {
            save_path: cli.save_path.as_deref().map(PathBuf::from),
            extract_dir: cli.extract_dir.as_deref().map(PathBuf::from),
            has_saved_once: cli.save_path.is_some(),
            cli,
            status: EditorStatus::Starting,
            preview_playing: false,
            snap_hint_visible: false,
            debug_mode: false,
            saving: false,
            auto_save_enabled: false,
            save_error: None,
            log: Vec::new(),
            log_history: Vec::new(),
            logged_scenarios: std::collections::HashSet::new(),
            scene_loading: false,
            log_layers,
            log_verbosity: rai_engine_core::logging::verbosity(),
            rhai_console_input: String::new(),
            rhai_console_history: Vec::new(),
            rhai_console_history_index: None,
            rhai_console_draft: None,
            rhai_console_focused: false,
            rhai_console_candidates: Vec::new(),
            rhai_console_field_id: None,
            rhai_console_completion_index: None,
            rhai_console_completion_active: false,
            rhai_console_completion_token: String::new(),
            rhai_console_completion_suppressed: None,
            vulkan_validation_active: vulkan_validation,
            vulkan_restart_notice: false,
            metrics: None,
            show_metrics: true,
            camera_position: None,
            #[cfg(feature = "profiling")]
            show_profiling: false,
            world: WorldSettings::default(),
            world_sync_pending: false,
            scenes: SceneList::default(),
            socket_config: SocketConfigState::default(),
            entity_properties: crate::editor::entity_properties::EntityPropertiesState::default(),
            pending_retarget_removals: Vec::new(),
            removed_entity_meta: std::collections::HashMap::new(),
            control_bindings: crate::editor::control_bindings::ControlBindingsState::default(),
            worldgen: crate::editor::worldgen::WorldGenState::default(),
            plugins_modal: crate::editor::plugins::PluginsModalState::default(),
            texture_upscale: crate::editor::texture_upscale::TextureUpscaleState::default(),
            plugin_ui_modal: crate::editor::plugin_ui_modal::PluginUiModalState::default(),
            assistant: crate::editor::assistant::AssistantState::default(),
            hud_editor: crate::editor::hud_editor::HudEditorState::default(),
            hud_elements: crate::editor::hud_editor::HudElements::default(),
            hud_elements_by_screen: std::collections::HashMap::default(),
            tooltip_content_height: 0.0,
            assets: AssetLists::default(),
            ui_screens,
            project_state,
            scene_scripts,
            visual_script: crate::editor::visual_script::VisualScriptState::default(),
            quick_build_active: None,
            player_controls: None,
            background_path: None,
            selected_entity: None,
            blueprint_sync_commands: Vec::new(),
            play_view: None,
            pending_properties: None,
            exit_confirm_open: false,
            pending_exit_action: None,
            request_seq: 0,
            pending_save: None,
            pending_build: None,
            build_running: false,
            build_events: None,
            build_modal_open: false,
            build_platform: BuildPlatform::host_default(),
            build_out_draft: String::new(),
            proxy: None,
            left_sidebar: SidebarLeftState::default(),
            right_sidebar: SidebarRightState::default(),
            model_split: crate::editor::model_split::ModelSplitState::default(),
            model_thumbnails: crate::editor::model_thumbnails::ModelThumbnailCache::default(),
            viewport_rect: None,
            pending_engine: std::cell::RefCell::new(Vec::new()),
            engine_loading: false,
            engine_error: None,
            placement_hint: None,
            monitor_max_fps: 60,
        }
    }

    /// Guarda el check «Vulkan» para la capa de validación del próximo arranque.
    ///
    /// La capa se elige al crear la `VkInstance`, así que no puede cambiar en
    /// caliente; el aviso de la consola pide reiniciar cuando hace falta.
    pub fn set_vulkan_validation(&mut self, enabled: bool) {
        if let Err(error) = crate::editor::vulkan_debug::persist(enabled) {
            self.push_log(
                format!("[Editor] no se pudo guardar la validación de Vulkan: {error}"),
                true,
            );
            return;
        }
        if enabled != self.vulkan_validation_active {
            self.vulkan_restart_notice = true;
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        // Texture-upscale jobs finish in the background even with their
        // window closed: drain completions every frame so the independent
        // review window can open on its own.
        self.texture_upscale.poll();
        // Pack failures are reported here (not from the native windows,
        // which also poll the shared state): this drain runs every frame,
        // so a failure queued by a window poll is logged exactly once.
        let console_errors = self.texture_upscale.take_pending_console_errors();
        for message in console_errors {
            self.push_log(
                format!("[Texturas] Error en mejora de texturas: {message}"),
                true,
            );
        }
        // Background accepts finished on the worker: send each queued
        // reimport of its anchored enhanced copy (and its log line, plus
        // any accept failure) exactly once. The review window may be
        // closed by now; `poll` above already queued the outcomes.
        for (path, name, category) in self.texture_upscale.take_pending_reimports() {
            self.send_engine(json!({
                "cmd": "load_model_asset",
                "path": path,
                "name": name,
                "category": category,
            }));
            self.push_log(
                "[Texturas] Pack aceptado: modelo reimportado para rehornear sus tiers".to_string(),
                false,
            );
        }
        for error in self.texture_upscale.take_pending_accept_errors() {
            self.push_log(
                format!("[Texturas] No se pudo aceptar el pack: {error}"),
                true,
            );
        }
        self.poll_build_events();
        crate::editor::ui::show(ui, self);
    }

    pub fn text(&self) -> crate::editor::i18n::Text {
        crate::editor::i18n::text(self.cli.locale)
    }

    pub fn send_engine(&self, command: Value) {
        // El host drena la cola hacia el motor in-process en el siguiente frame.
        self.pending_engine.borrow_mut().push(command);
    }

    /// Sincroniza el catálogo de pantallas del jugador con el motor. El editor
    /// nativo es la fuente de verdad.
    pub fn sync_player_ui_screens(&self) {
        let screens: Vec<Value> = self
            .ui_screens
            .player
            .iter()
            .map(|screen| {
                json!({
                    "id": screen.id,
                    "name": screen.name,
                    "active": screen.active,
                })
            })
            .collect();
        self.send_engine(json!({ "cmd": "sync_player_ui_screens", "screens": screens }));
    }

    /// Sincroniza el catálogo de menús (nombre, script y tecla de apertura).
    pub fn sync_ui_menus(&self) {
        let screens: Vec<Value> = self
            .ui_screens
            .menu
            .iter()
            .map(|screen| {
                json!({
                    "id": screen.id,
                    "name": screen.name,
                    "active": screen.active,
                    "enabled": screen.enabled,
                    "script_rhai": screen.script_rhai,
                    "open_key": screen.open_key,
                })
            })
            .collect();
        self.send_engine(json!({ "cmd": "sync_ui_menus", "screens": screens }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_app() -> EditorApp {
        EditorApp::new(Cli::default())
    }

    #[test]
    fn new_3d_project_seeds_demo_tooltips_even_with_session_extract_dir() {
        let cli = Cli {
            extract_dir: Some("C:/does-not-exist/rai-session".to_string()),
            ..Default::default()
        };
        let app = EditorApp::new(cli);
        let ids: Vec<_> = app
            .project_state
            .interaction_tooltips
            .iter()
            .filter_map(|tooltip| tooltip.get("id").and_then(serde_json::Value::as_str))
            .collect();
        assert_eq!(
            ids,
            [
                "demo_move",
                "demo_vanish",
                "demo_drop",
                "demo_hold",
                "demo_anim"
            ]
        );
    }

    #[test]
    fn new_3d_project_seeds_default_crosshair_hud_screen() {
        let app = test_app();
        assert_eq!(app.ui_screens.player.len(), 1);
        assert_eq!(
            app.ui_screens.player[0].id,
            rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_PLAYER_UI_SCREEN_ID
        );
        assert_eq!(
            app.ui_screens.player[0].name,
            rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_PLAYER_UI_SCREEN_NAME
        );
        assert!(app.ui_screens.player[0].active);
    }

    #[test]
    fn new_3d_project_seeds_settings_menu_screen() {
        let app = test_app();
        assert_eq!(app.ui_screens.menu.len(), 2);
        assert_eq!(
            app.ui_screens.menu[0].id,
            rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID
        );
        assert_eq!(
            app.ui_screens.menu[0].name,
            rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_NAME
        );
        assert!(!app.ui_screens.menu[0].active);
        assert_eq!(app.ui_screens.menu[0].open_key, "ESC");
        assert!(!app.ui_screens.menu[0].script_rhai.is_empty());
        assert!(app.ui_screens.menu[0].script_rhai.contains("on_ui_click"));
        // La pantalla de inventario por defecto se siembra tras la demo.
        assert_eq!(
            app.ui_screens.menu[1].id,
            rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID
        );
        assert_eq!(
            app.ui_screens.menu[1].name,
            rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_NAME
        );
        assert!(!app.ui_screens.menu[1].active);
        assert_eq!(app.ui_screens.menu[1].open_key, "TAB");
        assert!(app.ui_screens.menu[1].script_rhai.is_empty());
    }

    #[test]
    fn new_2d_project_seeds_default_hud_screen() {
        let app = EditorApp::new(Cli::parse_from([
            "rai_engine_editor",
            "--project-type",
            "2D",
        ]));
        assert_eq!(app.ui_screens.player.len(), 1);
        assert_eq!(
            app.ui_screens.player[0].id,
            rai_engine_core::editor_defaults::player_ui::DEFAULT_2D_PLAYER_UI_SCREEN_ID
        );
        assert!(app.ui_screens.player[0].active);
        // Sin menú demo en 2D, pero con la pantalla de inventario por defecto.
        assert_eq!(app.ui_screens.menu.len(), 1);
        assert_eq!(
            app.ui_screens.menu[0].id,
            rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID
        );
        assert_eq!(app.ui_screens.menu[0].open_key, "TAB");
    }

    #[test]
    fn log_keeps_only_the_last_entries() {
        let mut app = test_app();
        for index in 0..(MAX_LOG_ENTRIES + 20) {
            app.push_log(format!("line {index}"), false);
        }
        assert_eq!(app.log.len(), MAX_LOG_ENTRIES);
        let expected = format!("line {}", MAX_LOG_ENTRIES + 19);
        assert_eq!(
            app.log.last().map(|entry| entry.text.as_str()),
            Some(expected.as_str())
        );
    }

    #[test]
    fn disabled_layers_stay_in_history_and_come_back_when_checked() {
        let mut app = test_app();
        // Física arranca apagada.
        app.log_engine_event(&json!({
            "event": "physics_changed",
            "entity_id": 7,
            "enabled": true
        }));
        assert!(app.log.is_empty());
        assert_eq!(app.log_history.len(), 1);
        assert_eq!(
            app.log_history[0].layer,
            rai_engine_core::logging::LogLayer::Physics
        );

        app.log_layers
            .set(rai_engine_core::logging::LogLayer::Physics, true);
        app.rebuild_log_view();
        assert_eq!(app.log.len(), 1);
        assert!(app.log[0].text.contains("Física activada"));

        app.log_layers
            .set(rai_engine_core::logging::LogLayer::Physics, false);
        app.rebuild_log_view();
        assert!(app.log.is_empty());
        // Filtrar no borra el historial.
        assert_eq!(app.log_history.len(), 1);
    }

    #[test]
    fn verbosity_rebuilds_from_history_and_errors_ignore_filters() {
        let mut app = test_app();
        app.push_log_line(
            "[Teclas] tecla 32",
            log::Level::Debug,
            rai_engine_core::logging::LogLayer::PlayKeys,
        );
        assert!(app.log.is_empty());
        assert_eq!(app.log_history.len(), 1);

        app.log_verbosity = rai_engine_core::logging::LogVerbosity::Debug;
        app.rebuild_log_view();
        assert_eq!(app.log.len(), 1);

        app.log_layers
            .set(rai_engine_core::logging::LogLayer::Engine, false);
        app.push_log_line(
            "[Motor] fallo crítico",
            log::Level::Error,
            rai_engine_core::logging::LogLayer::Engine,
        );
        // El error se muestra aunque su capa esté apagada.
        assert_eq!(app.log.len(), 2);
        assert!(app.log[1].is_error);
    }

    #[test]
    fn editor_logs_infer_their_layer_from_the_tag() {
        let mut app = test_app();
        app.push_log("[Recursos] «hero» cargado", false);
        assert_eq!(
            app.log_history[0].layer,
            rai_engine_core::logging::LogLayer::Assets
        );
        app.push_log("[Física] activada", false);
        assert_eq!(
            app.log_history[1].layer,
            rai_engine_core::logging::LogLayer::Physics
        );
    }

    #[test]
    fn noisy_events_are_ignored() {
        let mut app = test_app();
        app.log_engine_event(&json!({ "event": "debug_metrics", "fps": 60 }));
        app.log_engine_event(&json!({ "event": "autosave_tick" }));
        app.log_engine_event(&json!({ "event": "player_ui_text_boxes_list" }));
        assert!(app.log.is_empty());
    }

    #[test]
    fn scene_switch_blocked_asks_for_save_without_logging() {
        let mut app = test_app();
        let blocked = json!({
            "event": "editor_scene_switch_blocked",
            "active_scene_id": 1,
            "target_scene_id": 2,
            "reason": "unsaved_changes"
        });
        app.log_engine_event(&blocked);
        app.handle_engine_event(&blocked);
        assert!(app.scenes.switch_blocked_notice);
        assert!(app.log.is_empty());
        assert!(app.log_history.is_empty());
    }

    #[test]
    fn high_frequency_events_stay_silent_with_debug_level() {
        let mut app = test_app();
        app.log_verbosity = rai_engine_core::logging::LogVerbosity::Debug;
        app.log_engine_event(&json!({ "event": "debug_metrics", "fps": 60 }));
        app.log_engine_event(&json!({ "event": "entity_hovered", "id": 1 }));
        app.log_engine_event(&json!({ "event": "autosave_tick" }));
        app.log_engine_event(&json!({
            "event": "model_clips_ready",
            "id": 1,
            "path": "model",
            "clips": [{ "name": "Walk", "duration_s": 1.0, "fps": 30.0 }]
        }));
        assert!(app.log.is_empty());
    }

    #[test]
    fn entity_selected_logs_once_until_the_id_changes() {
        let mut app = test_app();
        app.log_verbosity = rai_engine_core::logging::LogVerbosity::Debug;
        let selected = json!({
            "event": "entity_selected",
            "id": 12,
            "name": "RefProbe_01",
            "position": [1.0, 2.0, 3.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [40.0, 40.0, 40.0],
            "physics_enabled": false,
            "physics_type": ""
        });
        app.log_engine_event(&selected);
        app.handle_engine_event(&selected);
        app.log_engine_event(&selected);
        assert_eq!(app.log.len(), 1);
        assert_eq!(app.log[0].text, "[Selección] RefProbe_01");
    }

    #[test]
    fn load_2d_events_are_summarized_without_paths_and_duplicates() {
        let mut app = test_app();
        app.log_engine_event(&json!({
            "event": "background_loaded",
            "path": "C:/tmp/background.png"
        }));
        for id in [1, 2, 3] {
            app.log_engine_event(&json!({
                "event": "scenario_loaded",
                "id": id,
                "name": "Escenario_03",
                "path": "C:/tmp/primer_plano.png",
                "img_width": 1400,
                "img_height": 110
            }));
        }
        app.log_engine_event(&json!({
            "event": "scenario_loaded",
            "id": 4,
            "name": "Escenario_02",
            "path": "C:/tmp/pack.png",
            "img_width": 1774,
            "img_height": 887
        }));
        app.log_engine_event(&json!({
            "event": "projectile_loaded",
            "id": 5,
            "path": "C:/tmp/projectile.png"
        }));
        assert_eq!(app.log.len(), 4);
        assert_eq!(app.log[0].text, "[Recursos] Fondo cargado");
        assert_eq!(app.log[1].text, "[2D] Escenario cargado «Escenario_03»");
        assert_eq!(app.log[2].text, "[2D] Escenario cargado «Escenario_02»");
        assert_eq!(app.log[3].text, "[2D] Proyectil cargado");
        assert!(!app.log.iter().any(|entry| entry.text.contains("C:/tmp")));

        // Una nueva carga vuelve a registrar los escenarios.
        app.log_engine_event(&json!({ "event": "project_loaded_2d" }));
        app.log_engine_event(&json!({
            "event": "scenario_loaded",
            "id": 6,
            "name": "Escenario_03",
            "path": "C:/tmp/primer_plano.png",
            "img_width": 1400,
            "img_height": 110
        }));
        assert_eq!(
            app.log.last().map(|entry| entry.text.as_str()),
            Some("[2D] Escenario cargado «Escenario_03»")
        );
    }

    #[test]
    fn world_elements_are_summarized_during_scene_load() {
        let mut app = test_app();
        app.log_engine_event(&json!({
            "event": "load_progress",
            "message": "Abriendo escena «Escena 1» (24 entidades)…"
        }));
        assert!(app.scene_loading);

        app.log_engine_event(&json!({
            "event": "sprite_loaded",
            "name": "AtaqueEspada",
            "path": "C:/tmp/attack.png"
        }));
        app.log_engine_event(&json!({
            "event": "scenario_loaded",
            "id": 1,
            "name": "Escenario_03",
            "path": "C:/tmp/scenario.png",
            "img_width": 10,
            "img_height": 10
        }));
        app.log_engine_event(&json!({ "event": "collider_created", "id": 2 }));
        app.log_engine_event(&json!({
            "event": "load_progress",
            "message": "Cargando elementos de demostración"
        }));

        // Solo el progreso de carga y el resumen; ni assets ni entidades.
        assert_eq!(app.log.len(), 2);
        assert_eq!(
            app.log[1].text,
            "[Carga] Cargando elementos de demostración"
        );

        app.log_engine_event(&json!({
            "event": "load_progress",
            "message": "Carga terminada — escena «Escena 1» (24 entidades)"
        }));
        assert!(!app.scene_loading);

        // Fuera de la carga, un asset manual vuelve a registrarse.
        app.log_engine_event(&json!({
            "event": "sprite_loaded",
            "name": "Manual",
            "path": "C:/tmp/manual.png"
        }));
        assert_eq!(
            app.log.last().map(|entry| entry.text.as_str()),
            Some("[Recursos] «Manual» cargado")
        );
    }

    #[test]
    fn errors_are_always_logged_even_with_engine_layer_off() {
        let mut app = test_app();
        app.log_layers
            .set(rai_engine_core::logging::LogLayer::Engine, false);
        app.log_engine_event(&json!({ "event": "error", "message": "boom" }));
        assert_eq!(app.log.len(), 1);
        assert!(app.log[0].is_error);
    }

    #[test]
    fn asset_events_are_logged_without_the_assets_layer() {
        let mut app = test_app();
        app.log_engine_event(&json!({
            "event": "sprite_loaded",
            "name": "hero",
            "path": "hero.png"
        }));
        assert_eq!(app.log.len(), 1);
        assert_eq!(app.log[0].text, "[Recursos] «hero» cargado");
    }

    #[test]
    fn errors_and_loading_are_formatted() {
        let mut app = test_app();
        app.log_engine_event(&json!({ "event": "error", "message": "boom" }));
        assert!(app.log[0].is_error);
        assert!(app.log[0].text.contains("boom"));

        // Carga arranca apagada por defecto: la activamos para probar el formato.
        app.log_layers
            .set(rai_engine_core::logging::LogLayer::Loading, true);
        app.log_engine_event(&json!({
            "event": "load_progress",
            "message": "cargando",
            "step_ms": 10,
            "total_ms": 50
        }));
        assert_eq!(app.log[1].text, "[Carga] cargando");
        assert!(!app.log[1].is_error);
    }

    #[test]
    fn ready_reports_gravity() {
        let mut app = test_app();
        app.log_engine_event(&json!({ "event": "ready", "gravity": 9.81 }));
        assert_eq!(app.log[0].text, "[Motor] listo (gravedad 9.81)");
    }

    #[test]
    fn scene_boot_is_formatted_instead_of_dumped_as_json() {
        let mut app = test_app();
        app.log_engine_event(&json!({
            "event": "editor_scenes_updated",
            "active_scene_id": 1,
            "scenes": [{ "id": 1, "name": "Scene-01" }],
            "update_reason": "boot"
        }));
        assert_eq!(
            app.log[0].text,
            "[Escenas] Registro inicializado — activa «Scene-01»"
        );
    }

    #[test]
    fn scene_boot_lists_the_scenes_only_when_there_are_several() {
        let mut app = test_app();
        app.log_engine_event(&json!({
            "event": "editor_scenes_updated",
            "active_scene_id": 2,
            "scenes": [
                { "id": 1, "name": "Scene-01" },
                { "id": 2, "name": "Scene-02" }
            ],
            "update_reason": "boot"
        }));
        assert_eq!(
            app.log[0].text,
            "[Escenas] Registro inicializado — activa «Scene-02» (2 escena/s: «Scene-01», «Scene-02»)"
        );
    }

    #[test]
    fn model_asset_events_are_summarized_instead_of_dumped_as_json() {
        let mut app = test_app();
        app.log_engine_event(&json!({ "event": "models_list", "models": [] }));
        app.log_engine_event(&json!({ "event": "model_split_analysis", "parts": [] }));
        app.log_engine_event(&json!({
            "event": "model_asset_importing",
            "name": "male_base_mesh"
        }));
        assert!(app.log.is_empty());

        app.log_engine_event(&json!({
            "event": "model_asset_loaded",
            "name": "male_base_mesh",
            "path": "model_male_base_mesh_affd02"
        }));
        assert_eq!(app.log[0].text, "[Recursos] «male_base_mesh» cargado");

        app.log_engine_event(&json!({
            "event": "model_asset_load_failed",
            "path": "model_x",
            "message": "modelo vacío"
        }));
        assert_eq!(
            app.log[1].text,
            "[Recursos] No se pudo cargar «model_x»: modelo vacío"
        );
        assert!(app.log[1].is_error);
    }

    #[test]
    fn projectile_hits_are_logged_without_config_json() {
        let mut app = test_app();
        app.log_layers
            .set(rai_engine_core::logging::LogLayer::Physics, true);
        app.log_engine_event(&json!({
            "event": "projectile_config_changed",
            "id": 1
        }));
        assert!(app.log.is_empty());

        app.log_engine_event(&json!({
            "event": "projectile_hit",
            "projectile_id": 7,
            "hit_entity_id": 42,
            "position": [0.0, 0.5, 1.0],
            "bounced": false
        }));
        assert_eq!(
            app.log[0].text,
            "[Física] Proyectil 7 impactó en la entidad 42"
        );

        app.log_engine_event(&json!({
            "event": "projectile_hit",
            "projectile_id": 8,
            "position": [0.0, 0.0, 0.0],
            "bounced": true
        }));
        assert_eq!(app.log[1].text, "[Física] Proyectil 8 rebotó en el entorno");
    }

    #[test]
    fn physics_toggle_is_logged_with_entity_and_body() {
        let mut app = test_app();
        app.log_layers
            .set(rai_engine_core::logging::LogLayer::Physics, true);
        app.log_engine_event(&json!({
            "event": "physics_changed",
            "entity_id": 12,
            "enabled": true,
            "body_type": "dynamic"
        }));
        assert_eq!(
            app.log[0].text,
            "[Física] Física activada en la entidad 12 (dynamic)"
        );

        app.log_engine_event(&json!({
            "event": "physics_changed",
            "entity_id": 12,
            "enabled": false,
            "body_type": ""
        }));
        assert_eq!(
            app.log[1].text,
            "[Física] Física desactivada en la entidad 12"
        );
    }

    #[test]
    fn failed_asset_loads_are_reported_as_recursos_errors() {
        let mut app = test_app();
        app.log_engine_event(&json!({
            "event": "asset_load_failed",
            "kind": "sprite",
            "name": "hero",
            "path": "hero.png",
            "message": "PNG corrupto"
        }));
        assert_eq!(
            app.log[0].text,
            "[Recursos] No se pudo cargar sprite «hero»: PNG corrupto"
        );
        assert!(app.log[0].is_error);
    }

    #[test]
    fn validation_summary_only_reports_messages() {
        assert!(
            super::logs::validation_summary(rai_engine_vulkan::gpu::ValidationStats::default())
                .is_none()
        );
        let stats = rai_engine_vulkan::gpu::ValidationStats {
            warnings: 2,
            errors: 1,
        };
        assert_eq!(
            super::logs::validation_summary(stats).unwrap(),
            "[Vulkan] Validación en el play: 2 aviso(s), 1 error(es)"
        );
    }

    #[test]
    fn character_loaded_logs_only_the_editor_camera() {
        let mut app = test_app();
        app.log_engine_event(&json!({
            "event": "character_loaded",
            "id": 1,
            "path": "[Player]"
        }));
        assert!(app.log.is_empty());

        app.log_engine_event(&json!({
            "event": "character_loaded",
            "id": 2,
            "path": "[EditorCamera]"
        }));
        assert_eq!(app.log[0].text, "[Carga] Cámara del editor cargada");
    }

    #[test]
    fn play_character_view_logs_the_camera_once() {
        let mut app = test_app();
        let view = json!({
            "event": "play_character_view_changed",
            "player_id": 5,
            "camera_eye_position": [0.0, 1.6, 0.0],
            "fps_camera_yaw": 0.0,
            "fov_y": 1.0,
            "frustum_distance": 5.0,
            "camera_clip_radius": 0.2
        });
        app.log_engine_event(&view);
        app.handle_engine_event(&view);
        app.log_engine_event(&view);
        assert_eq!(app.log.len(), 1);
        assert_eq!(app.log[0].text, "[Carga] Cámara del player cargada");
    }

    #[test]
    fn undo_scene_sync_stays_silent() {
        let mut app = test_app();
        app.log_engine_event(&json!({
            "event": "editor_scenes_updated",
            "active_scene_id": 1,
            "scenes": [{ "id": 1, "name": "Scene-01" }],
            "update_reason": "undo_state"
        }));
        assert!(app.log.is_empty());
    }

    #[test]
    fn metrics_event_updates_panel_state() {
        let mut app = test_app();
        app.handle_engine_event(&json!({
            "event": "debug_metrics",
            "fps": 59.94,
            "frame_time_ms": 16.7,
            "draw_calls": 12,
            "physics_bodies": 3,
            "cpu_percent": 12.5,
            "gpu_percent": 3.2
        }));
        let metrics = app.metrics.expect("metrics actualizadas");
        assert!((metrics.fps - 59.94).abs() < 1e-3);
        assert_eq!(metrics.draw_calls, 12);
        assert_eq!(metrics.physics_bodies, 3);
        assert_eq!(metrics.cpu_percent, Some(12.5));
        assert_eq!(metrics.gpu_percent, Some(3.2));
    }

    #[test]
    fn metrics_without_gpu_stay_pending() {
        let metrics = DebugMetrics::from_event(&json!({
            "event": "debug_metrics",
            "fps": 30.0,
            "frame_time_ms": 33.3,
            "draw_calls": 1,
            "physics_bodies": 0,
            "cpu_percent": 0.0
        }));
        assert_eq!(metrics.gpu_percent, None);
        assert_eq!(metrics.cpu_percent, Some(0.0));
    }

    #[test]
    fn play_view_event_updates_camera_state() {
        let mut app = test_app();
        app.handle_engine_event(&json!({
            "event": "play_character_view_changed",
            "player_id": 7,
            "camera_eye_position": [1.5, 2.0, -3.0],
            "fps_camera_yaw": 0.5,
            "fov_y": 1.2,
            "frustum_distance": 12.0
        }));
        let view = app.play_view.expect("vista del jugador");
        assert_eq!(view.player_id, Some(7));
        assert_eq!(view.eye, [1.5, 2.0, -3.0]);
        assert!((view.yaw - 0.5).abs() < 1e-6);
        assert!((view.fov_y - 1.2).abs() < 1e-6);
        assert!((view.frustum_distance - 12.0).abs() < 1e-6);
    }

    #[test]
    fn entity_selection_tracks_engine_events() {
        let mut app = test_app();
        app.handle_engine_event(&json!({
            "event": "entity_selected",
            "id": 12,
            "name": "Player",
            "position": [1.0, 2.0, 3.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0],
            "physics_enabled": true,
            "physics_type": "dynamic"
        }));
        let entity = app.selected_entity.as_ref().expect("entidad seleccionada");
        assert_eq!(entity.id, 12);
        assert_eq!(entity.name, "Player");
        assert_eq!(entity.position, [1.0, 2.0, 3.0]);
        assert!(entity.physics_enabled);

        app.handle_engine_event(&json!({ "event": "entity_deselected" }));
        assert_eq!(app.selected_entity, None);
    }

    #[test]
    fn losing_entity_selection_closes_the_properties_modal() {
        let mut app = test_app();
        app.entity_properties.open = true;
        app.entity_properties.confirm = Some(crate::editor::entity_properties::ConfirmDialog {
            title: String::new(),
            message: String::new(),
            confirm_label: String::new(),
            action: crate::editor::entity_properties::ConfirmAction::RemoveEntity(1),
        });

        app.handle_engine_event(&json!({ "event": "entity_deselected" }));

        assert!(!app.entity_properties.open);
        assert!(app.entity_properties.confirm.is_none());
    }

    #[test]
    fn stopping_the_engine_closes_the_properties_modal() {
        let mut app = test_app();
        app.entity_properties.open = true;

        app.handle_engine_event(&json!({ "event": "stopped" }));

        assert!(!app.entity_properties.open);
    }
}
