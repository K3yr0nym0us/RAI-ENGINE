use super::*;
use crate::editor::script_editors::{self, ScriptKind};

impl EditorApplication {
    /// Cierra la ventana modal externa cancelando la acción en curso.
    pub(super) fn cancel_modal_window(&mut self) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let kind = editor.modal_window.as_ref().map(ModalWindow::kind);
        if kind == Some(NativeModal::ExitConfirm) && editor.app.saving {
            return;
        }
        // Unsaved script text keeps its window until the question is answered.
        let script = match kind {
            Some(NativeModal::SceneScript) => Some(ScriptKind::Scene),
            Some(NativeModal::UiScreenScript) => Some(ScriptKind::UiScreen),
            _ => None,
        };
        if let Some(script) = script {
            if script_editors::request_close(&mut editor.app, script) {
                editor.modal_window = None;
            }
            return;
        }
        editor.modal_window = None;
        match kind {
            Some(NativeModal::ExitConfirm) => {
                self.apply_exit_action(ExitAction::Cancel);
            }
            Some(NativeModal::RemoveAsset) => {
                editor.app.left_sidebar.pending_remove_asset = None;
            }
            Some(NativeModal::DeleteScene) => {
                editor.app.left_sidebar.pending_delete_scene = None;
            }
            Some(NativeModal::CreateScene) => {
                editor.app.left_sidebar.pending_create_scene = None;
            }
            Some(NativeModal::DeleteUiScreen) => {
                editor.app.left_sidebar.pending_delete_ui_screen = None;
            }
            Some(NativeModal::CreateUiScreen) => {
                editor.app.left_sidebar.pending_create_ui_screen = None;
            }
            Some(NativeModal::RenameUiScreen) => {
                editor.app.left_sidebar.pending_rename_ui_screen = None;
            }
            Some(NativeModal::ControlBindings) => {
                editor.app.control_bindings.open = false;
                editor.app.control_bindings.editor = None;
            }
            Some(NativeModal::WorldGen) => {
                editor.app.worldgen.open = false;
            }
            Some(NativeModal::WorldGenBiomeTexturePreview) => {
                editor.app.worldgen.biome_texture_preview = None;
            }
            Some(NativeModal::ShapeTool) => {
                crate::editor::ui::shape_tool_modal::close_shapes_window(&mut editor.app);
            }
            Some(NativeModal::PluginUi) => {
                editor.app.plugin_ui_modal.close();
            }
            Some(NativeModal::Plugins) => {
                editor.app.plugins_modal.open = false;
            }
            Some(NativeModal::BuildGame) => {
                editor.app.build_modal_open = false;
            }
            Some(NativeModal::TextureUpscale) => {
                // Closing the plugin window never cancels background jobs.
                editor.app.texture_upscale.open = false;
            }
            Some(NativeModal::TextureUpscaleReview) => {
                // Closing the review defers the decision: the finished
                // texture stays pending in the main plugin window.
                editor.app.texture_upscale.review_open = false;
                editor.app.texture_upscale.clear_review_textures();
            }
            Some(NativeModal::TextureUpscaleProgress) => {
                editor.app.texture_upscale.progress_open = false;
            }
            Some(NativeModal::HudEditor) => {
                // Cancelar la grande solo la oculta (salida solo por ESC).
                crate::editor::hud_editor::close_window(&mut editor.app);
            }
            Some(NativeModal::QuickBuild) => {
                editor.app.left_sidebar.quick_build_open = false;
            }
            Some(NativeModal::ModelLibrary) => {
                editor.app.left_sidebar.model_library_open = false;
            }
            Some(NativeModal::TextureLibrary) => {
                editor.app.texture_library.open = false;
                editor.app.texture_library.clear_textures();
            }
            Some(NativeModal::CreateEntity) => {
                editor.app.left_sidebar.create_entity_open = false;
            }
            Some(NativeModal::ModelSplit) => {
                editor.app.cancel_model_split();
            }
            Some(NativeModal::EntityProperties) => {
                editor.app.entity_properties.open = false;
                editor.app.entity_properties.confirm = None;
                editor.app.entity_properties.convert_blueprint = None;
                // Cerrar el inspector también cierra su selector (ventana aparte).
                editor.app.entity_properties.model_picker = None;
                editor.app.entity_properties.reopen_after_model_picker = false;
            }
            Some(NativeModal::ModelPicker) => {
                editor.app.entity_properties.model_picker = None;
            }
            Some(NativeModal::TerraformShape) => {
                editor.app.left_sidebar.terraform_picker_open = false;
            }
            Some(NativeModal::ObjectSculpt) => {
                editor.app.left_sidebar.sculpt.picker_open = false;
            }
            Some(NativeModal::CutTool) => {
                editor.app.left_sidebar.cut.picker_open = false;
            }
            Some(NativeModal::ConvertToBlueprint) => {
                // Cerrar con la X equivale a cancelar: vuelve al inspector si
                // la conversión se abrió desde él.
                let from_inspector = editor
                    .app
                    .entity_properties
                    .convert_blueprint
                    .as_ref()
                    .is_some_and(|draft| draft.from_inspector);
                editor.app.entity_properties.convert_blueprint = None;
                if from_inspector {
                    editor.app.entity_properties.open = true;
                }
            }
            Some(NativeModal::AnimationSend) => {
                // Cerrar con la X equivale a cancelar: vuelve al inspector
                // sin cambios (un resultado tardío del motor, si llegó,
                // ya quedó registrado al procesar el evento).
                editor.app.entity_properties.animation_send = None;
                editor.app.entity_properties.open = true;
            }
            Some(NativeModal::TooltipScriptEditor) => {
                editor.app.left_sidebar.tooltip_script_editor = None;
            }
            Some(NativeModal::InteractionTooltip) => {
                // Vive en el slot coexistente; este brazo es defensivo.
                editor.app.left_sidebar.tooltip_modal_open = false;
                editor.app.left_sidebar.tooltip_draft = Default::default();
            }
            Some(NativeModal::RemoveTooltipScript) => {
                editor.app.left_sidebar.pending_remove_tooltip_script = false;
            }
            Some(NativeModal::SocketConfig) => {
                // La X cierra la ventana: desactivar también el modo pick del viewport.
                editor.app.socket_config.open = false;
                editor.app.socket_config.bone_pick_active = false;
                editor.app.send_engine(json!({
                    "cmd": "set_socket_bone_pick_mode",
                    "entity_id": editor.app.socket_config.target_id.unwrap_or(0),
                    "active": false,
                }));
            }
            // Handled above: they may have to ask first.
            Some(NativeModal::SceneScript | NativeModal::UiScreenScript) => {}
            Some(NativeModal::SceneVisualScript) => {
                editor.app.visual_script.open = false;
                editor.app.visual_script.loaded = false;
            }
            Some(NativeModal::Profiler) => {
                #[cfg(feature = "profiling")]
                {
                    editor.app.show_profiling = false;
                }
            }
            // Slot coexistente: nunca es la modal principal.
            Some(NativeModal::ElementConfig) => {
                editor.app.hud_editor.mini_element = None;
            }
            // Auxiliary slot: never the main modal.
            Some(NativeModal::AssistantSettings) => {
                crate::editor::ui::assistant_chat::close_settings(&mut editor.app);
            }
            // Dialog slot kinds never reach the main one.
            Some(NativeModal::Confirm(_) | NativeModal::Form(_)) | None => {}
        }
    }

    /// Eventos de la ventana del selector de modelos: la X equivale a Cancelar.
    pub(super) fn handle_model_picker_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                editor.app.entity_properties.model_picker = None;
                editor.model_picker_window = None;
                // Cancelar: vuelve el inspector del que se abrió el selector.
                if editor.app.entity_properties.reopen_after_model_picker {
                    editor.app.entity_properties.reopen_after_model_picker = false;
                    editor.app.entity_properties.open = true;
                }
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.model_picker_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana selector modelos: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana selector modelos: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana selector modelos: {error}");
                }
            }
            _ => {}
        }
    }

    /// Eventos de la modal de progreso de texturas: la X solo la oculta;
    /// el pack sigue en segundo plano (cancelar es el botón de la modal).
    pub(super) fn handle_texture_progress_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                editor.app.texture_upscale.progress_open = false;
                editor.texture_progress_window = None;
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.texture_progress_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana progreso texturas: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana progreso texturas: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana progreso texturas: {error}");
                }
            }
            _ => {}
        }
    }

    /// Eventos de la ventana del editor de tooltip (slot coexistente): la X
    /// cancela solo el paso actual de la cadena (definición/script/grafo) y
    /// el siguiente sync restaura el anterior con el borrador intacto; la
    /// ventana de entidad nunca se toca.
    pub(super) fn handle_tooltip_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                let kind = editor.tooltip_window.as_ref().map(ModalWindow::kind);
                if kind == Some(NativeModal::TooltipScriptEditor) {
                    if script_editors::request_close(&mut editor.app, ScriptKind::Tooltip) {
                        editor.tooltip_window = None;
                    }
                    return;
                }
                editor.tooltip_window = None;
                match kind {
                    Some(NativeModal::InteractionTooltip) => {
                        editor.app.left_sidebar.tooltip_modal_open = false;
                        editor.app.left_sidebar.tooltip_draft = Default::default();
                    }
                    Some(NativeModal::RemoveTooltipScript) => {
                        editor.app.left_sidebar.pending_remove_tooltip_script = false;
                    }
                    Some(NativeModal::SceneVisualScript) => {
                        editor.app.visual_script.open = false;
                        editor.app.visual_script.loaded = false;
                    }
                    _ => {}
                }
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.tooltip_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana tooltip: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana tooltip: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana tooltip: {error}");
                }
            }
            _ => {}
        }

        // Esc on its confirmation is the same as closing the window.
        let escaped = editor
            .tooltip_window
            .as_mut()
            .is_some_and(|window| window.take_choice().is_some());
        if escaped {
            self.handle_tooltip_window_event(WindowEvent::CloseRequested);
        }
    }

    /// Eventos de la ventana del selector de forma de terraformación:
    /// la X equivale a Cancelar (no activa la herramienta).
    /// Figure picker window events: the X closes the window and ends placement.
    pub(super) fn handle_shapes_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                crate::editor::ui::shape_tool_modal::close_shapes_window(&mut editor.app);
                editor.shapes_window = None;
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.shapes_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana figuras: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana figuras: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let previous = editor.app.left_sidebar.box_shape_tool.shape.clone();
                let rendered = window.render(&mut editor.app);
                // Picking a figure hands the keyboard back to the editor so
                // Q/E reach the viewport without an extra (placing) click.
                if editor.app.left_sidebar.box_shape_tool.shape != previous
                    && editor.app.left_sidebar.shapes_window_open
                {
                    editor.window.focus_window();
                    editor.clear_editor_keyboard_focus();
                }
                if let Err(error) = rendered {
                    log::error!("[editor] ventana figuras: {error}");
                }
            }
            _ => {}
        }
    }
    pub(super) fn handle_terraform_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                if editor.terraform_window.as_ref().map(ModalWindow::kind)
                    == Some(NativeModal::CutTool)
                {
                    crate::editor::ui::cut_modal::deactivate_cut_tool(&mut editor.app);
                }
                editor.app.left_sidebar.terraform_picker_open = false;
                editor.app.left_sidebar.sculpt.picker_open = false;
                editor.app.left_sidebar.cut.picker_open = false;
                editor.terraform_window = None;
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let kind = editor.terraform_window.as_ref().map(ModalWindow::kind);
        let Some(window) = editor.terraform_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana terraformación: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana terraformación: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let was_cut_active = editor.app.left_sidebar.cut.active;
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana terraformación: {error}");
                }
                // Picking a cut shape hands the keyboard to the viewport so
                // Q/E, +/-, wheel and left click work without another click.
                if kind == Some(NativeModal::CutTool)
                    && !was_cut_active
                    && editor.app.left_sidebar.cut.active
                {
                    editor.window.focus_window();
                    editor.clear_editor_keyboard_focus();
                }
            }
            _ => {}
        }
    }

    /// Eventos de la ventana nativa de config de elemento HUD: la X cierra
    /// SOLO la mini (limpia `mini_element`); el motor sigue en edición HUD
    /// (salida solo por ESC).
    pub(super) fn handle_element_config_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                editor.element_config_window = None;
                editor.app.hud_editor.mini_element = None;
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.element_config_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana config elemento HUD: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana config elemento HUD: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana config elemento HUD: {error}");
                }
            }
            _ => {}
        }
    }

    /// Assistant settings window events: X and Esc close it.
    pub(super) fn handle_assistant_window_event(&mut self, event: WindowEvent) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        if matches!(event, WindowEvent::CloseRequested) {
            crate::editor::ui::assistant_chat::close_settings(&mut editor.app);
            editor.assistant_window = None;
            return;
        }
        let Some(window) = editor.assistant_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana ajustes del asistente: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana ajustes del asistente: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana ajustes del asistente: {error}");
                }
                if window.take_choice().is_some() {
                    crate::editor::ui::assistant_chat::close_settings(&mut editor.app);
                    editor.assistant_window = None;
                }
            }
            _ => {}
        }
    }

    /// Eventos de la ventana del profiler: la X apaga el toggle (y con él la
    /// captura de scopes, vía `set_scopes_on(app.show_profiling)`).
    #[cfg(feature = "profiling")]
    pub(super) fn handle_profiler_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            if let Some(editor) = self.editor.as_mut() {
                editor.app.show_profiling = false;
                editor.profiler_window = None;
            }
            return;
        }

        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.profiler_window.as_mut() else {
            return;
        };
        let response = window.on_window_event(&event);
        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let is_input = matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        );
        if (response.repaint || is_input) && !is_redraw {
            window.request_redraw();
        }
        if response.consumed && !is_redraw {
            return;
        }
        match event {
            WindowEvent::Occluded(occluded) => {
                window.set_occluded(occluded);
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana del profiler: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Err(error) = window.resize(size) {
                    log::error!("[editor] ventana del profiler: {error}");
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = window.render(&mut editor.app) {
                    log::error!("[editor] ventana del profiler: {error}");
                }
            }
            _ => {}
        }
    }

    /// Eventos de la ventana modal externa: la X equivale a Cancelar.
    pub(super) fn handle_modal_window_event(&mut self, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            self.cancel_modal_window();
            return;
        }
        let mut escaped = false;

        let Some(editor) = self.editor.as_mut() else {
            return;
        };

        {
            let Some(modal) = editor.modal_window.as_mut() else {
                return;
            };
            let response = modal.on_window_event(&event);
            let is_redraw = matches!(event, WindowEvent::RedrawRequested);
            // egui_winit no marca `repaint` en un `MouseInput` de pulsación: solo
            // lo hace al mover el cursor. Sin este redraw, un clic (p. ej. abrir un
            // ComboBox) queda en la cola de input hasta que el usuario mueve el
            // ratón. Igual para teclado y rueda.
            let is_input = matches!(
                event,
                WindowEvent::MouseInput { .. }
                    | WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::KeyboardInput { .. }
            );
            if (response.repaint || is_input) && !is_redraw {
                modal.request_redraw();
            }
            if response.consumed && !is_redraw {
                return;
            }

            match event {
                WindowEvent::Occluded(occluded) => {
                    modal.set_occluded(occluded);
                    if !occluded {
                        modal.request_redraw();
                    }
                }
                WindowEvent::Resized(size) => {
                    if let Err(error) = modal.resize(size) {
                        log::error!("[editor] ventana modal: {error}");
                    }
                    modal.request_redraw();
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    let size = modal.inner_size();
                    if let Err(error) = modal.resize(size) {
                        log::error!("[editor] ventana modal: {error}");
                    }
                    modal.request_redraw();
                }
                WindowEvent::RedrawRequested => {
                    if let Err(error) = modal.render(&mut editor.app) {
                        log::error!("[editor] ventana modal: {error}");
                    }
                    escaped = modal.take_choice().is_some();
                }
                _ => {}
            }
        }
        if escaped {
            self.cancel_modal_window();
        }
    }
}
