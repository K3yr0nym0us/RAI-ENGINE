use super::*;

pub struct EditorApp {
    pub(crate) texture_library: crate::editor::ui::texture_library_modal::TextureLibraryState,
    pub cli: Cli,
    pub status: EditorStatus,
    pub preview_playing: bool,
    /// The engine can put the scene back as it was before playing.
    pub(crate) play_reset_available: bool,
    pub(crate) play_reset_confirm: bool,
    /// Aviso textual de snap durante el arrastre del gizmo 2D.
    pub snap_hint_visible: bool,
    /// (instantiated, total) while the engine streams in distant models.
    pub scene_stream: Option<(u64, u64)>,
    /// Authored maximum of the global player life, reported by the engine.
    pub player_max_life: f32,
    /// Terrain footstep settings (saved in the project, applied live).
    pub footstep_settings: rai_engine_core::footsteps::FootstepSettings,
    pub debug_mode: bool,
    pub saving: bool,
    pub has_saved_once: bool,
    /// Last successful normal save, cleared on any new save attempt.
    pub(crate) recent_save: Option<RecentSave>,
    pub auto_save_enabled: bool,
    pub project_dir: Option<PathBuf>,
    /// Ventana que pide el nombre antes del primer guardado.
    pub(crate) project_name: Option<super::project_name::ProjectNameDraft>,
    pub(crate) git: crate::editor::git::GitPanel,
    pub extract_dir: Option<PathBuf>,
    pub save_error: Option<String>,
    /// Vista filtrada que pinta la consola.
    pub log: Vec<LogEntry>,
    /// Cached plain text of `log` for the console widget; rebuilds only when
    /// the visible log changes.
    pub(crate) log_text_cache: String,
    pub(crate) log_text_dirty: bool,
    /// Bumped whenever the cached log text is rebuilt; keys the cached log
    /// galley so the console does not re-layout unchanged lines every frame.
    pub(crate) log_layout_generation: u64,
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
    /// 3D piece animation timeline panel state.
    pub timeline: crate::editor::piece_animation::TimelineState,
    /// Pending `remove_retarget_source` requests waiting for the engine result.
    pub pending_retarget_removals: Vec<crate::editor::retarget::PendingRetargetRemoval>,
    /// `entity_meta` archived on `entity_removed`, restored if the engine emits
    /// `entity_restored` (undo/redo of an entity deletion).
    pub removed_entity_meta: std::collections::HashMap<u64, Value>,
    /// Right-click menu of the viewport and its clipboard metadata.
    pub viewport_menu: crate::editor::ui::viewport_menu::ViewportMenuState,
    /// Estado de la ventana nativa de configuración de controles.
    pub control_bindings: crate::editor::control_bindings::ControlBindingsState,
    /// Estado de la ventana nativa del generador de mundo.
    pub worldgen: crate::editor::worldgen::WorldGenState,
    /// Water limit reached: message and when its toast started.
    pub water_notice: Option<(String, Option<f64>)>,
    /// Last `.glb` export result shown as a floating toast.
    pub glb_export_notice: Option<crate::editor::glb_export::ExportNotice>,
    /// Background action progress shown as toasts in the right sidebar.
    pub background_tasks: crate::editor::background_tasks::BackgroundTaskStore,
    /// Right sidebar panel rect (points) from the last frame, for toast placement.
    pub(crate) right_sidebar_rect: Option<egui::Rect>,
    /// Footer bar rect of the right sidebar (holds the Build game button).
    pub(crate) right_sidebar_footer_rect: Option<egui::Rect>,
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
    /// Alto real del contenido de la ventana de definición de tooltip
    /// (recto del Frame en su `show_in_window`; sistema dinámico).
    pub tooltip_content_height: f32,
    pub assets: AssetLists,
    pub ui_screens: UiScreenLists,
    /// Último estado de proyecto del editor (blueprints, entidades, etc.).
    pub project_state: SharedProjectState,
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
    pub(crate) script_guard: crate::editor::script_editors::ScriptGuard,
    /// Exit as soon as the running save succeeds.
    pub(crate) exit_after_save: bool,
    /// Why the exit confirmation could not save and leave.
    pub(crate) exit_blocked_reason: Option<String>,
    pub request_seq: u64,
    pub pending_save: Option<PendingSave>,
    /// Project-state mirror of a save snapshot applied once the writer owns
    /// its copy of the state, keeping the save event cheap.
    pub(crate) deferred_world_mirror: Option<SaveSnapshotMirror>,
    /// Save again once the running one ends.
    pub(crate) save_queued: bool,
    /// An MCP `save_project` waiting for play mode or a running save to end.
    pub(crate) agent_save_queued: bool,
    /// Explicit folder of that queued save (first save or save-as).
    pub(crate) agent_save_dir: Option<PathBuf>,
    /// Session folders to remove once the running save ends.
    pub(crate) pending_discards: Vec<PathBuf>,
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
    /// Preflight de Android (comprobación en hilo aparte vía script CheckOnly).
    pub build_android_preflight: crate::editor::app::build::AndroidPreflightStatus,
    /// Canal del resultado del preflight de Android.
    pub build_android_preflight_rx:
        Option<std::sync::mpsc::Receiver<crate::editor::app::build::AndroidPreflightStatus>>,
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
    /// Whole central panel; editor overlays are laid out on it, since the
    /// viewport is narrower than it in a phone preview.
    pub central_rect: Option<egui::Rect>,
    /// Screen the viewport previews. Editor session only, never saved.
    pub screen_preview: crate::editor::screen_preview::ScreenPreview,
    /// Canal de comandos hacia el motor in-process (se drena en cada frame).
    pub pending_engine: std::cell::RefCell<Vec<Value>>,
    /// MCP write coordination: leases, resources and per-entity versions.
    pub coordination: crate::editor::mcp::coordination::Coordination,
    /// El motor del proyecto se está construyendo; el viewport muestra un placeholder.
    pub engine_loading: bool,
    /// Logo of the loading indicator, kept only while the engine loads.
    pub loading_logo: Option<egui::TextureHandle>,
    /// Error de arranque del motor, mostrado en el viewport.
    pub engine_error: Option<String>,
    /// Texto flotante sobre el viewport mientras una herramienta de colocación
    /// está activa (Crear entidad / Construcción rápida).
    pub placement_hint: Option<String>,
    /// FPS máximo detectado entre los monitores disponibles. Se usa para filtrar
    /// el selector de FPS y para acotar «Sin límite» al refresco real.
    pub monitor_max_fps: u32,
}

fn seed_default_overlays(screens: &mut UiScreenLists) {
    use rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID;
    use rai_engine_core::player_ui::scope::{DEFAULT_BELT_ID, DEFAULT_LIFE_ID, UiSlot, activate};

    for (kind, id, name) in [
        ("belt", DEFAULT_BELT_ID, "Belt"),
        ("life", DEFAULT_LIFE_ID, "Life bar"),
    ] {
        screens.list_mut(kind).push(UiScreenEntry {
            id: id.to_string(),
            name: name.to_string(),
            ..UiScreenEntry::default()
        });
    }
    let hud = screens.player.first().map(|screen| screen.id.clone());
    for (slot, id) in [
        (UiSlot::Hud, hud.as_deref()),
        (UiSlot::Inventory, Some(DEFAULT_INVENTORY_MENU_SCREEN_ID)),
        (UiSlot::Belt, Some(DEFAULT_BELT_ID)),
        (UiSlot::Life, Some(DEFAULT_LIFE_ID)),
    ] {
        activate(&mut screens.selections, 1, slot, id);
    }
}

impl EditorApp {
    pub fn new(cli: Cli) -> Self {
        let loaded_state = cli
            .extract_dir
            .as_deref()
            .map(Path::new)
            .and_then(ProjectState::from_manifest_dir);
        let has_manifest = loaded_state.is_some();
        let mut project_state = loaded_state.unwrap_or_default();
        // Template content is seeded only when the project is created; a saved
        // project lists exactly what it has. El launcher no pasa
        // `--extract-dir`, así que proyecto nuevo = sin `--project` ni manifest.
        let new_project = cli.project_dir.is_none() && !has_manifest;
        if new_project {
            project_state.interaction_tooltips = crate::editor::ui::sidebar_left::demo_tooltips();
            if cli.context.is_3d() {
                project_state.items = rai_engine_core::editor_defaults::items::DEMO_ITEMS
                    .iter()
                    .map(|(id, name)| json!({ "id": id, "name": name }))
                    .collect();
            }
        }
        // A new project starts in the editor's language; saved ones keep theirs.
        if new_project && let Ok(language) = cli.locale.as_str().parse() {
            project_state.i18n.default_language = language;
        }
        let mut ui_screens = UiScreenLists::from_state(&project_state);
        // Plantilla nueva (2D o 3D): el motor ya crea un HUD por defecto al
        // arrancar, así que el catálogo del sidebar debe reflejarlo para poder
        // editarlo o borrarlo.
        if new_project {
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
                script_rhai: String::new(),
                open_key: String::new(),
                open_sound: String::new(),
                back_sound: String::new(),
                scene_id: None,
            });
        }
        // Plantilla nueva: el motor siembra el menú de configuración de
        // ejemplo; el catálogo del sidebar debe listarlo para poder editarlo.
        if new_project {
            ui_screens.menu.push(UiScreenEntry {
                id: rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID
                    .to_string(),
                name: rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_NAME
                    .to_string(),
                script_rhai: crate::editor::ui_screens::DEMO_SETTINGS_MENU_SCRIPT.to_string(),
                open_key: "ESC".to_string(),
                open_sound: String::new(),
                back_sound: String::new(),
                scene_id: None,
            });
        }
        if new_project {
            ui_screens.menu.push(UiScreenEntry {
                id: rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID
                    .to_string(),
                name:
                    rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_NAME
                        .to_string(),
                script_rhai:
                    rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCRIPT
                        .to_string(),
                open_key: rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_OPEN_KEY
                    .to_string(),
                open_sound: String::new(),
                back_sound: String::new(),
                scene_id: None,
            });
        }
        // New template: the engine seeds a belt and a life bar with their
        // content, all four active in the first scene.
        if new_project {
            seed_default_overlays(&mut ui_screens);
        }
        let mut scene_scripts: std::collections::BTreeMap<u64, String> = project_state
            .scenes
            .iter()
            .filter_map(|scene| {
                let id = scene.get("id")?.as_u64()?;
                let source = scene.get("sceneScriptRhai")?.as_str()?;
                Some((id, source.to_string()))
            })
            .collect();
        // A new 3D project starts with the editable scene script saved in its
        // first scene, like any other authored scene script.
        if new_project && cli.context.is_3d() && scene_scripts.is_empty() {
            scene_scripts.insert(
                1,
                crate::editor::ui::scene_script_modal::default_script(cli.locale, true).to_string(),
            );
        }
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
            project_dir: cli.project_dir.as_deref().map(PathBuf::from),
            extract_dir: cli.extract_dir.as_deref().map(PathBuf::from),
            has_saved_once: cli.project_dir.is_some(),
            cli,
            status: EditorStatus::Starting,
            preview_playing: false,
            play_reset_available: false,
            play_reset_confirm: false,
            snap_hint_visible: false,
            scene_stream: None,
            player_max_life: rai_engine_core::player_ui::config::DEFAULT_LIFE_MAX_HEALTH,
            footstep_settings: project_state.footsteps.clone(),
            debug_mode: false,
            saving: false,
            recent_save: None,
            auto_save_enabled: false,
            save_error: None,
            log: Vec::new(),
            log_text_cache: String::new(),
            log_text_dirty: true,
            log_layout_generation: 0,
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
            timeline: crate::editor::piece_animation::TimelineState::default(),
            pending_retarget_removals: Vec::new(),
            removed_entity_meta: std::collections::HashMap::new(),
            viewport_menu: Default::default(),
            control_bindings: crate::editor::control_bindings::ControlBindingsState::default(),
            worldgen: crate::editor::worldgen::WorldGenState::default(),
            water_notice: None,
            glb_export_notice: None,
            background_tasks: Default::default(),
            right_sidebar_rect: None,
            right_sidebar_footer_rect: None,
            plugins_modal: crate::editor::plugins::PluginsModalState::default(),
            texture_upscale: crate::editor::texture_upscale::TextureUpscaleState::default(),
            plugin_ui_modal: crate::editor::plugin_ui_modal::PluginUiModalState::default(),
            assistant: crate::editor::assistant::AssistantState::default(),
            hud_editor: crate::editor::hud_editor::HudEditorState::default(),
            hud_elements: crate::editor::hud_editor::HudElements::default(),
            tooltip_content_height: 0.0,
            assets: AssetLists::default(),
            ui_screens,
            project_state: project_state.into(),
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
            script_guard: Default::default(),
            exit_after_save: false,
            project_name: None,
            git: Default::default(),
            exit_blocked_reason: None,
            request_seq: 0,
            pending_save: None,
            deferred_world_mirror: None,
            save_queued: false,
            agent_save_queued: false,
            agent_save_dir: None,
            pending_discards: Vec::new(),
            pending_build: None,
            build_running: false,
            build_events: None,
            build_modal_open: false,
            build_platform: BuildPlatform::host_default(),
            build_out_draft: String::new(),
            build_android_preflight: crate::editor::app::build::AndroidPreflightStatus::default(),
            build_android_preflight_rx: None,
            proxy: None,
            left_sidebar: SidebarLeftState::default(),
            right_sidebar: SidebarRightState::default(),
            model_split: crate::editor::model_split::ModelSplitState::default(),
            model_thumbnails: crate::editor::model_thumbnails::ModelThumbnailCache::default(),
            texture_library: Default::default(),
            viewport_rect: None,
            central_rect: None,
            screen_preview: Default::default(),
            pending_engine: std::cell::RefCell::new(Vec::new()),
            coordination: crate::editor::mcp::coordination::Coordination::new(),
            engine_loading: false,
            loading_logo: None,
            engine_error: None,
            placement_hint: None,
            monitor_max_fps: 60,
        }
    }
}
