use super::*;

impl EditorWindow {
    /// El editor de emisores es una modal egui dentro de la ventana principal;
    /// aqu├¡ solo se sincroniza el tool de colocaci├│n del ghost en el viewport.
    pub(super) fn sync_particle_window(&mut self, _event_loop: &ActiveEventLoop) {
        // El ghost aparece SOLO despu├®s de cerrar la modal, cuando el borrador
        // confirmado espera la posici├│n en el mundo.
        let wants_ghost = self.app.right_sidebar.particles.pending_placement.is_some();
        if wants_ghost != self.particle_placement_active && self.app.cli.context.is_3d() {
            if wants_ghost {
                crate::editor::ui::cut_modal::deactivate_cut_tool(&mut self.app);
            }
            let tool = if wants_ghost {
                "place_particle_emitter"
            } else {
                ""
            };
            self.app.send_engine(serde_json::json!({
                "cmd": "set_active_tool",
                "tool": tool,
            }));
            self.app.placement_hint = if wants_ghost {
                Some(
                    crate::editor::i18n::tr(
                        self.app.cli.locale,
                        "Move the cursor and click in the world to place the emitter",
                    )
                    .to_string(),
                )
            } else {
                None
            };
            self.particle_placement_active = wants_ghost;
        }
    }

    /// Mantiene abierta la ventana aparte del selector ┬½Reemplazar modelo┬╗.
    /// Se crea despu├®s del inspector (ambas `AlwaysOnTop`), de modo que queda
    /// por encima sin ocultar la ventana de propiedades.
    pub(super) fn sync_model_picker_window(&mut self, event_loop: &ActiveEventLoop) {
        let wants = self.app.entity_properties.model_picker.is_some();
        if wants == self.model_picker_window.is_some() {
            return;
        }
        if !wants {
            self.model_picker_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = tr(locale, "Replace model").to_string();
        // Centrado sobre el inspector (si est├í abierto) o sobre el editor.
        let parent = self
            .modal_window
            .as_ref()
            .map(|modal| modal.window())
            .unwrap_or(self.window.as_ref());
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            parent,
            app_window_icon(),
            NativeModal::ModelPicker,
            title,
        ) {
            Ok(window) => self.model_picker_window = Some(window),
            Err(error) => {
                log::error!("[editor] ventana de selector de modelos: {error}");
                self.app.entity_properties.model_picker = None;
                // No se pudo abrir: restaura el inspector como en una cancelaci├│n.
                if self.app.entity_properties.reopen_after_model_picker {
                    self.app.entity_properties.reopen_after_model_picker = false;
                    self.app.entity_properties.open = true;
                }
            }
        }
    }

    /// Mantiene abierta la modal peque├▒a de progreso del pack de texturas
    /// (slot auxiliar: coexiste con la ventana principal del plugin y no
    /// pisa la cadena principal donde vive la revisi├│n al terminar).
    pub(super) fn sync_texture_progress_window(&mut self, event_loop: &ActiveEventLoop) {
        let wants = self.app.texture_upscale.progress_open;
        if wants == self.texture_progress_window.is_some() {
            // El idioma puede cambiar con la ventana abierta: refresca el t├¡tulo.
            if let Some(window) = self.texture_progress_window.as_mut()
                && window.locale() != self.app.cli.locale
            {
                let title = Self::modal_title(NativeModal::TextureUpscaleProgress, &self.app);
                window.set_locale(self.app.cli.locale, title);
            }
            return;
        }
        if !wants {
            self.texture_progress_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = Self::modal_title(NativeModal::TextureUpscaleProgress, &self.app);
        let parent = self
            .modal_window
            .as_ref()
            .map(|modal| modal.window())
            .unwrap_or(self.window.as_ref());
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            parent,
            app_window_icon(),
            NativeModal::TextureUpscaleProgress,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(locale, title);
                self.texture_progress_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana de progreso de texturas: {error}");
                self.app.texture_upscale.progress_open = false;
            }
        }
    }

    /// RAI-AGENT settings window (auxiliary, coexists). The gear asks to
    /// focus it when it is already open.
    pub(super) fn sync_assistant_window(&mut self, event_loop: &ActiveEventLoop) {
        let wants = self.app.assistant.settings_open;
        let focus = std::mem::take(&mut self.app.assistant.settings_focus_requested);
        if !wants {
            self.assistant_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        if let Some(window) = self.assistant_window.as_mut() {
            if window.locale() != locale {
                let title = Self::modal_title(NativeModal::AssistantSettings, &self.app);
                window.set_locale(locale, title);
            }
            if focus {
                window.focus();
            }
            return;
        }
        let title = Self::modal_title(NativeModal::AssistantSettings, &self.app);
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            self.window.as_ref(),
            app_window_icon(),
            NativeModal::AssistantSettings,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(locale, title);
                self.assistant_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana de ajustes del asistente: {error}");
                crate::editor::ui::assistant_chat::close_settings(&mut self.app);
            }
        }
    }

    /// Figure picker window: native auxiliary (coexists). Opens at the top-left
    /// corner of the editor window.
    pub(super) fn sync_shapes_window(&mut self, event_loop: &ActiveEventLoop) {
        let wants =
            self.app.left_sidebar.shapes_window_open && !self.app.left_sidebar.figure_placing;
        if wants == self.shapes_window.is_some() {
            if let Some(window) = self.shapes_window.as_mut()
                && window.locale() != self.app.cli.locale
            {
                let title = tr(self.app.cli.locale, "Figures").to_string();
                window.set_locale(self.app.cli.locale, title);
            }
            return;
        }
        if !wants {
            self.shapes_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = tr(locale, "Figures").to_string();
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            self.window.as_ref(),
            app_window_icon(),
            NativeModal::ShapeTool,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(locale, title);
                self.shapes_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana de figuras: {error}");
                self.app.left_sidebar.shapes_window_open = false;
            }
        }
    }
    /// Mantiene abierta la ventana nativa del selector de forma de
    /// terraformaci├│n (auxiliar y coexistente, como el selector de modelos).
    pub(super) fn sync_terraform_window(&mut self, event_loop: &ActiveEventLoop) {
        // The object sculpt picker shares this auxiliary window slot.
        let wants = if self.app.left_sidebar.terraform_picker_open {
            Some(NativeModal::TerraformShape)
        } else if self.app.left_sidebar.sculpt.picker_open {
            Some(NativeModal::ObjectSculpt)
        } else if self.app.left_sidebar.cut.picker_open {
            Some(NativeModal::CutTool)
        } else {
            None
        };
        if self.terraform_window.as_ref().map(ModalWindow::kind) == wants {
            return;
        }
        self.terraform_window = None;
        let Some(kind) = wants else {
            return;
        };
        let locale = self.app.cli.locale;
        let title = match kind {
            NativeModal::ObjectSculpt => tr(locale, "Object sculpt tool"),
            NativeModal::CutTool => tr(locale, "Cut tool"),
            _ => tr(locale, "Terraforming tool"),
        }
        .to_string();
        let parent = self.window.as_ref();
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            parent,
            app_window_icon(),
            kind,
            title,
        ) {
            Ok(window) => self.terraform_window = Some(window),
            Err(error) => {
                log::error!("[editor] ventana de forma de terraformaci├│n: {error}");
                self.app.left_sidebar.terraform_picker_open = false;
                self.app.left_sidebar.sculpt.picker_open = false;
                self.app.left_sidebar.cut.picker_open = false;
            }
        }
    }

    /// Mantiene abierta la ventana nativa del panel de profiling de puffin.
    /// Es auxiliar y coexistente (como el selector de modelos): no entra en la
    /// cadena exclusiva de `modal_window`. Apagar el toggle la destruye; la X
    /// apaga el toggle (`handle_profiler_window_event`).
    #[cfg(feature = "profiling")]
    pub(super) fn sync_profiler_window(&mut self, event_loop: &ActiveEventLoop) {
        let wants = self.app.show_profiling;
        if wants == self.profiler_window.is_some() {
            // El idioma puede cambiar con la ventana abierta: refresca el t├¡tulo.
            if let Some(window) = self.profiler_window.as_mut()
                && window.locale() != self.app.cli.locale
            {
                let title = Self::modal_title(NativeModal::Profiler, &self.app);
                window.set_locale(self.app.cli.locale, title);
            }
            return;
        }
        if !wants {
            self.profiler_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = Self::modal_title(NativeModal::Profiler, &self.app);
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            self.window.as_ref(),
            app_window_icon(),
            NativeModal::Profiler,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(locale, title);
                self.profiler_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana del profiler: {error}");
                self.app.show_profiling = false;
            }
        }
    }

    /// Mantiene abierta la ventana nativa de config del elemento HUD en
    /// miniatura. Es otro slot coexistente (como el selector/profiler): vive
    /// mientras `mini_element.is_some()` y sin play, TAMBI├ëN con la modal
    /// grande abierta; cambiar de elemento cambia t├¡tulo/contenido sin
    /// duplicar ventanas. La posici├│n inicial es la esquina superior
    /// izquierda del viewport (pantalla f├¡sica: origen de la ventana padre
    /// + rect del CentralPanel ├ù escala), calculada solo al crearla.
    pub(super) fn sync_element_config_window(&mut self, event_loop: &ActiveEventLoop) {
        // La resoluci├│n del alta vive AQU├ì (por frame), no dentro de la
        // ventana: si viviera en su contenido, la ventana nunca se crear├¡a
        // porque `wants` exige `mini_element` ya fijado.
        crate::editor::hud_editor::resolve_creation(&mut self.app);
        let wants = self.app.hud_editor.mini_element.is_some() && !self.app.preview_playing;
        if wants {
            if let Some(window) = self.element_config_window.as_mut() {
                let title = Self::modal_title(NativeModal::ElementConfig, &self.app);
                if window.locale() != self.app.cli.locale || window.title_needs_refresh(&title) {
                    window.set_locale(self.app.cli.locale, title);
                }
                return;
            }
        } else {
            self.element_config_window = None;
            return;
        }
        let locale = self.app.cli.locale;
        let title = Self::modal_title(NativeModal::ElementConfig, &self.app);
        let position = self.element_config_initial_position();
        match ModalWindow::open_at(
            event_loop,
            self.gpu.shared_gpu(),
            self.window.as_ref(),
            app_window_icon(),
            NativeModal::ElementConfig,
            title.clone(),
            position,
        ) {
            Ok(mut window) => {
                window.set_locale(locale, title);
                self.element_config_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana de config de elemento HUD: {error}");
                self.app.hud_editor.mini_element = None;
            }
        }
    }

    /// Esquina superior izquierda del viewport en p├¡xeles de pantalla:
    /// posici├│n exterior de la ventana padre + `central_rect` (puntos
    /// egui relativos al interior) ├ù escala, m├ís 12 px l├│gicos de margen.
    pub(super) fn element_config_initial_position(
        &self,
    ) -> Option<winit::dpi::PhysicalPosition<i32>> {
        let parent = self.window.inner_position().ok()?;
        let viewport = self.app.central_rect?;
        let scale = self.window.scale_factor();
        let margin = 12.0 * scale;
        Some(winit::dpi::PhysicalPosition::new(
            parent.x + (viewport.min.x as f64 * scale + margin) as i32,
            parent.y + (viewport.min.y as f64 * scale + margin) as i32,
        ))
    }

    /// T├¡tulo de una modal, calculado desde el app para poder refrescarlo
    /// tambi├®n cuando cambia el idioma con la ventana ya abierta.
    pub(super) fn modal_title(kind: NativeModal, app: &EditorApp) -> String {
        let locale = app.cli.locale;
        match kind {
            NativeModal::RemoveAsset => tr(locale, "Delete asset").to_string(),
            NativeModal::ExitConfirm => tr(locale, "Exit RAI-ENGINE").to_string(),
            NativeModal::DeleteScene => {
                let draft = app
                    .left_sidebar
                    .pending_delete_scene
                    .as_ref()
                    .map(|draft| (draft.name.as_str(), draft.blocked));
                match draft {
                    Some((name, true)) => format!("{} {name}", tr(locale, "Cannot delete")),
                    Some((name, false)) => {
                        format!("{} {name}", tr(locale, "Delete"))
                    }
                    None => tr(locale, "Delete scene").to_string(),
                }
            }
            NativeModal::CreateScene => tr(locale, "Create new scene").to_string(),
            NativeModal::DeleteUiScreen => tr(locale, "Confirm deletion").to_string(),
            NativeModal::CreateUiScreen => tr(locale, "New UI screen").to_string(),
            NativeModal::RenameUiScreen => tr(locale, "Rename UI menu").to_string(),
            NativeModal::ControlBindings => {
                if app.control_bindings.mode
                    == crate::editor::control_bindings::ControlDeviceMode::Gamepad
                {
                    tr(locale, "Controls: Gamepads").to_string()
                } else {
                    tr(locale, "Controls: Keyboard + Mouse").to_string()
                }
            }
            NativeModal::WorldGen => tr(locale, "World Generator").to_string(),
            NativeModal::WorldGenBiomeTexturePreview => {
                let name = app
                    .worldgen
                    .biome_texture_preview
                    .map(|index| {
                        crate::editor::ui::worldgen_modal::biome_texture_name_for_host(
                            index, locale,
                        )
                    })
                    .unwrap_or_else(|| tr(locale, "Texture preview").to_string());
                format!("{}: {name}", tr(locale, "Texture preview"))
            }
            NativeModal::Plugins => tr(locale, "Plugins").to_string(),
            NativeModal::BuildGame => tr(locale, "Build game").to_string(),
            NativeModal::TextureUpscale => tr(locale, "Texture Upscale").to_string(),
            NativeModal::TextureUpscaleReview => tr(locale, "Texture finished").to_string(),
            NativeModal::TextureUpscaleProgress => {
                tr(locale, "Texture improvement progress").to_string()
            }
            NativeModal::HudEditor => {
                let name = app.hud_editor.name_draft.clone();
                let title = if app.hud_editor.scope == "menu" {
                    tr(locale, "Edit UI")
                } else {
                    tr(locale, "Edit HUD")
                };
                format!("{title}: {name}")
            }
            NativeModal::QuickBuild => tr(locale, "Construction").to_string(),
            NativeModal::ModelLibrary => tr(locale, "Models").to_string(),
            NativeModal::CreateEntity => tr(locale, "Create entity").to_string(),
            NativeModal::TextureLibrary => tr(locale, "Textures").to_string(),
            NativeModal::ModelSplit => tr(locale, "Import model variants").to_string(),
            NativeModal::EntityProperties => tr(locale, "Entity properties").to_string(),
            NativeModal::ModelPicker => tr(locale, "Replace model").to_string(),
            NativeModal::TerraformShape => tr(locale, "Terraforming tool").to_string(),
            NativeModal::ObjectSculpt => tr(locale, "Object sculpt tool").to_string(),
            NativeModal::CutTool => tr(locale, "Cut tool").to_string(),
            NativeModal::ShapeTool => tr(locale, "Figures").to_string(),
            NativeModal::PluginUi => {
                if !app.plugin_ui_modal.title.is_empty() {
                    app.plugin_ui_modal.title.clone()
                } else if !app.plugin_ui_modal.plugin_name.is_empty() {
                    app.plugin_ui_modal.plugin_name.clone()
                } else {
                    app.plugin_ui_modal.plugin_id.clone()
                }
            }
            NativeModal::Profiler => tr(locale, "Profiler").to_string(),
            NativeModal::AssistantSettings => tr(locale, "Assistant settings").to_string(),
            NativeModal::Confirm(_) | NativeModal::Form(_) => {
                crate::editor::ui::dialogs::title(app, kind)
            }
            NativeModal::ElementConfig => {
                match app.hud_editor.mini_element.and_then(|(kind, id)| {
                    app.hud_elements
                        .items
                        .iter()
                        .find(|e| e.kind == kind && e.id == id)
                }) {
                    Some(element) => {
                        let label = crate::editor::ui::hud_editor_modal::element_mini_title(
                            element, locale,
                        );
                        format!("{}: {}", tr(locale, "Edit HUD"), label)
                    }
                    None => tr(locale, "Edit HUD").to_string(),
                }
            }
            NativeModal::ConvertToBlueprint => tr(locale, "Convert to Blueprint").to_string(),
            NativeModal::AnimationSend => tr(locale, "Send to another character").to_string(),
            NativeModal::InteractionTooltip => tr(locale, "Interaction tooltip").to_string(),
            NativeModal::TooltipScriptEditor => tr(locale, "Edit tooltip script").to_string(),
            NativeModal::RemoveTooltipScript => tr(locale, "Remove script").to_string(),
            NativeModal::SocketConfig => tr(locale, "Socket configuration").to_string(),
            NativeModal::SceneScript => {
                let scene_id = app
                    .left_sidebar
                    .scene_script_open
                    .unwrap_or(app.scenes.active_scene_id);
                format!(
                    "{}: {}",
                    tr(locale, "Scene script"),
                    app.scenes.name_for(scene_id)
                )
            }
            NativeModal::UiScreenScript => {
                let name = app
                    .left_sidebar
                    .ui_screen_script
                    .as_ref()
                    .map(|draft| draft.name.as_str())
                    .unwrap_or("");
                format!("{}: {name}", tr(locale, "UI script"))
            }
            NativeModal::SceneVisualScript => {
                if app.visual_script.context == crate::editor::visual_script::GraphContext::Entity {
                    format!(
                        "{}: {}",
                        tr(locale, "Entity logic"),
                        app.visual_script.entity_name
                    )
                } else {
                    format!(
                        "{}: {}",
                        tr(locale, "Scene logic"),
                        app.visual_script.scene_name
                    )
                }
            }
        }
    }

    /// Mantiene abierta la ventana del editor de tooltip, coexistente con el
    /// inspector de entidad (slot propio, como el selector de modelos): la
    /// cadena definici├│n ÔåÆ script ÔåÆ grafo vive aqu├¡ y nunca sustituye a la
    /// ventana principal, as├¡ que la de entidad no se cierra ni se recrea.
    pub(super) fn sync_tooltip_window(&mut self, event_loop: &ActiveEventLoop) {
        let wanted = tooltip_slot_kind(
            self.app.left_sidebar.tooltip_modal_open,
            self.app.left_sidebar.tooltip_script_editor.is_some(),
            self.app.left_sidebar.pending_remove_tooltip_script,
            self.app.visual_script.open,
        );
        if wanted == self.tooltip_window.as_ref().map(ModalWindow::kind) {
            if let (Some(kind), Some(modal)) = (wanted, self.tooltip_window.as_mut())
                && modal.locale() != self.app.cli.locale
            {
                let title = Self::modal_title(kind, &self.app);
                modal.set_locale(self.app.cli.locale, title);
            }
            return;
        }
        self.tooltip_window = None;
        let Some(kind) = wanted else {
            return;
        };
        let title = Self::modal_title(kind, &self.app);
        // Padre = ventana del editor, NO el inspector: `parent_outer` alimenta
        // los topes del 90 % de `fit_to_content`, y la ventana de entidad en
        // vistas cortas (Tooltips) es baja ÔÇö con ella de padre, el editor de
        // tooltip quedaba topado a ~340 px y el formulario, cortado.
        let parent = self.window.as_ref();
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            parent,
            app_window_icon(),
            kind,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(self.app.cli.locale, title);
                self.tooltip_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana de tooltip: {error}");
                match kind {
                    NativeModal::InteractionTooltip => {
                        self.app.left_sidebar.tooltip_modal_open = false;
                        self.app.left_sidebar.tooltip_draft = Default::default();
                    }
                    NativeModal::TooltipScriptEditor => {
                        self.app.left_sidebar.tooltip_script_editor = None;
                    }
                    NativeModal::RemoveTooltipScript => {
                        self.app.left_sidebar.pending_remove_tooltip_script = false;
                    }
                    NativeModal::SceneVisualScript => {
                        self.app.visual_script.open = false;
                    }
                    _ => {}
                }
            }
        }
    }

    /// Abre/cierra la ventana modal externa seg├║n el estado pedido por las modales.
    pub(super) fn sync_modal_window(&mut self, event_loop: &ActiveEventLoop) {
        let wanted = if self.app.exit_confirm_open {
            Some(NativeModal::ExitConfirm)
        } else if self.app.left_sidebar.pending_remove_asset.is_some() {
            Some(NativeModal::RemoveAsset)
        } else if self.app.left_sidebar.pending_delete_scene.is_some() {
            Some(NativeModal::DeleteScene)
        } else if self.app.left_sidebar.pending_create_scene.is_some() {
            Some(NativeModal::CreateScene)
        } else if self.app.left_sidebar.pending_delete_ui_screen.is_some() {
            Some(NativeModal::DeleteUiScreen)
        } else if self.app.left_sidebar.pending_create_ui_screen.is_some() {
            Some(NativeModal::CreateUiScreen)
        } else if self.app.left_sidebar.pending_rename_ui_screen.is_some() {
            Some(NativeModal::RenameUiScreen)
        } else if self.app.control_bindings.open {
            Some(NativeModal::ControlBindings)
        } else if self.app.texture_upscale.review_open {
            // Independent review of a finished job: it interrupts the main
            // plugin window (which stays open underneath in app state).
            Some(NativeModal::TextureUpscaleReview)
        } else if self.app.worldgen.biome_texture_preview.is_some() {
            Some(NativeModal::WorldGenBiomeTexturePreview)
        } else if self.app.worldgen.open {
            Some(NativeModal::WorldGen)
        } else if self.app.plugin_ui_modal.open {
            Some(NativeModal::PluginUi)
        } else if self.app.plugins_modal.open {
            Some(NativeModal::Plugins)
        } else if self.app.build_modal_open {
            Some(NativeModal::BuildGame)
        } else if self.app.texture_upscale.open {
            Some(NativeModal::TextureUpscale)
        } else if self.app.hud_editor.open {
            Some(NativeModal::HudEditor)
        } else if self.app.left_sidebar.quick_build_open {
            Some(NativeModal::QuickBuild)
        } else if self.app.model_split.open {
            Some(NativeModal::ModelSplit)
        } else if self.app.left_sidebar.model_library_open {
            // Lower priority than the split modal: importing a multi-variant
            // file opens it over the library, which comes back when it closes.
            Some(NativeModal::ModelLibrary)
        } else if self.app.texture_library.open {
            Some(NativeModal::TextureLibrary)
        } else if self.app.left_sidebar.create_entity_open {
            Some(NativeModal::CreateEntity)
        } else if self.app.entity_properties.animation_send.is_some() {
            Some(NativeModal::AnimationSend)
        } else if self.app.entity_properties.convert_blueprint.is_some() {
            Some(NativeModal::ConvertToBlueprint)
        } else if self.app.entity_properties.open {
            Some(NativeModal::EntityProperties)
        } else if self.app.socket_config.open {
            Some(NativeModal::SocketConfig)
        } else if self.app.left_sidebar.ui_screen_script.is_some() {
            Some(NativeModal::UiScreenScript)
        } else if self.app.left_sidebar.scene_script_open.is_some() {
            Some(NativeModal::SceneScript)
        } else if self.app.visual_script.open && !self.app.left_sidebar.tooltip_modal_open {
            // Con el editor de tooltip abierto, su grafo vive en el slot
            // coexistente; aqu├¡ solo el grafo de entidad/programaci├│n.
            Some(NativeModal::SceneVisualScript)
        } else {
            None
        };
        if wanted == self.modal_window.as_ref().map(ModalWindow::kind) {
            // El idioma puede cambiar desde el sidebar con la modal abierta:
            // refresca el t├¡tulo (se calcul├│ al crear la ventana) y repinta.
            if let (Some(kind), Some(modal)) = (wanted, self.modal_window.as_mut())
                && modal.locale() != self.app.cli.locale
            {
                let title = Self::modal_title(kind, &self.app);
                modal.set_locale(self.app.cli.locale, title);
            }
            return;
        }
        // La biblioteca de modelos (y ┬½Crear entidad┬╗, que comparte su cach├®)
        // sube sus miniaturas al contexto egui de esta ventana: al cerrarla
        // (o sustituirla por otra modal) los handles dejan de ser v├ílidos y se
        // sueltan antes de destruir el contexto.
        if matches!(
            self.modal_window.as_ref().map(ModalWindow::kind),
            Some(NativeModal::ModelLibrary)
                | Some(NativeModal::CreateEntity)
                | Some(NativeModal::AnimationSend)
        ) {
            self.app.model_thumbnails.clear_textures();
        }
        if matches!(
            self.modal_window.as_ref().map(ModalWindow::kind),
            Some(NativeModal::TextureUpscaleReview)
        ) {
            self.app.texture_upscale.clear_review_textures();
        }
        self.modal_window = None;
        let Some(kind) = wanted else {
            return;
        };
        let title = Self::modal_title(kind, &self.app);
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            self.window.as_ref(),
            app_window_icon(),
            kind,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(self.app.cli.locale, title);
                self.modal_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana modal: {error}");
                // Evita reintentar indefinidamente: la acci├│n se cancela.
                match kind {
                    NativeModal::ExitConfirm => {
                        self.app.exit_confirm_open = false;
                        self.app.pending_exit_action = Some(ExitAction::Cancel);
                    }
                    NativeModal::RemoveAsset => {
                        self.app.left_sidebar.pending_remove_asset = None;
                    }
                    NativeModal::DeleteScene => {
                        self.app.left_sidebar.pending_delete_scene = None;
                    }
                    NativeModal::CreateScene => {
                        self.app.left_sidebar.pending_create_scene = None;
                    }
                    NativeModal::DeleteUiScreen => {
                        self.app.left_sidebar.pending_delete_ui_screen = None;
                    }
                    NativeModal::CreateUiScreen => {
                        self.app.left_sidebar.pending_create_ui_screen = None;
                    }
                    NativeModal::RenameUiScreen => {
                        self.app.left_sidebar.pending_rename_ui_screen = None;
                    }
                    NativeModal::ControlBindings => {
                        self.app.control_bindings.open = false;
                        self.app.control_bindings.editor = None;
                    }
                    NativeModal::WorldGen => {
                        self.app.worldgen.open = false;
                    }
                    NativeModal::WorldGenBiomeTexturePreview => {
                        self.app.worldgen.biome_texture_preview = None;
                    }
                    NativeModal::PluginUi => {
                        self.app.plugin_ui_modal.close();
                    }
                    NativeModal::Plugins => {
                        self.app.plugins_modal.open = false;
                    }
                    NativeModal::BuildGame => {
                        self.app.build_modal_open = false;
                    }
                    NativeModal::TextureUpscale => {
                        self.app.texture_upscale.open = false;
                    }
                    NativeModal::TextureUpscaleReview => {
                        self.app.texture_upscale.review_open = false;
                        self.app.texture_upscale.clear_review_textures();
                    }
                    NativeModal::TextureUpscaleProgress => {
                        self.app.texture_upscale.progress_open = false;
                    }
                    NativeModal::HudEditor => {
                        // La X de la grande solo la oculta: la edici├│n HUD
                        // contin├║a (salida solo por ESC).
                        crate::editor::hud_editor::close_window(&mut self.app);
                    }
                    NativeModal::QuickBuild => {
                        self.app.left_sidebar.quick_build_open = false;
                    }
                    NativeModal::ModelLibrary => {
                        self.app.left_sidebar.model_library_open = false;
                    }
                    NativeModal::TextureLibrary => {
                        self.app.texture_library.open = false;
                        self.app.texture_library.clear_textures();
                    }
                    NativeModal::CreateEntity => {
                        self.app.left_sidebar.create_entity_open = false;
                        self.app.model_thumbnails.clear_textures();
                    }
                    NativeModal::ModelSplit => {
                        self.app.cancel_model_split();
                    }
                    NativeModal::EntityProperties => {
                        self.app.entity_properties.open = false;
                        self.app.entity_properties.model_picker = None;
                        self.app.entity_properties.reopen_after_model_picker = false;
                    }
                    NativeModal::ShapeTool => {
                        crate::editor::ui::shape_tool_modal::close_shapes_window(&mut self.app);
                    }
                    NativeModal::ModelPicker => {
                        self.app.entity_properties.model_picker = None;
                    }
                    NativeModal::TerraformShape => {
                        self.app.left_sidebar.terraform_picker_open = false;
                    }
                    NativeModal::ObjectSculpt => {
                        self.app.left_sidebar.sculpt.picker_open = false;
                    }
                    NativeModal::CutTool => {
                        self.app.left_sidebar.cut.picker_open = false;
                    }
                    NativeModal::ConvertToBlueprint => {
                        let from_inspector = self
                            .app
                            .entity_properties
                            .convert_blueprint
                            .as_ref()
                            .is_some_and(|draft| draft.from_inspector);
                        self.app.entity_properties.convert_blueprint = None;
                        if from_inspector {
                            self.app.entity_properties.open = true;
                        }
                    }
                    NativeModal::AnimationSend => {
                        // No se pudo abrir: el env├¡o se cancela y se vuelve
                        // al inspector sin cambios.
                        self.app.entity_properties.animation_send = None;
                        self.app.entity_properties.open = true;
                    }
                    NativeModal::TooltipScriptEditor => {
                        self.app.left_sidebar.tooltip_script_editor = None;
                    }
                    NativeModal::RemoveTooltipScript => {
                        self.app.left_sidebar.pending_remove_tooltip_script = false;
                    }
                    NativeModal::InteractionTooltip => {
                        // Vive en el slot coexistente; este brazo es defensivo.
                        self.app.left_sidebar.tooltip_modal_open = false;
                        self.app.left_sidebar.tooltip_draft = Default::default();
                    }
                    NativeModal::SocketConfig => {
                        self.app.socket_config.open = false;
                    }
                    NativeModal::SceneScript => {
                        self.app.left_sidebar.scene_script_open = None;
                        self.app.left_sidebar.scene_script_source = None;
                    }
                    NativeModal::UiScreenScript => {
                        if let Some(draft) = self.app.left_sidebar.ui_screen_script.take()
                            && draft.element_id.is_some()
                        {
                            crate::editor::hud_editor::begin_edit(
                                &mut self.app,
                                &draft.scope,
                                &draft.id,
                            );
                        }
                    }
                    NativeModal::SceneVisualScript => {
                        self.app.visual_script.open = false;
                        self.app.visual_script.loaded = false;
                    }
                    NativeModal::Profiler => {
                        #[cfg(feature = "profiling")]
                        {
                            self.app.show_profiling = false;
                        }
                    }
                    // Slot coexistente: nunca entra en la cadena principal;
                    // si llegara, equivale a cerrar la mini sin m├ís.
                    NativeModal::ElementConfig => {
                        self.app.hud_editor.mini_element = None;
                    }
                    NativeModal::AssistantSettings => {
                        crate::editor::ui::assistant_chat::close_settings(&mut self.app);
                    }
                    NativeModal::Confirm(_) | NativeModal::Form(_) => {}
                }
            }
        }
    }
}
