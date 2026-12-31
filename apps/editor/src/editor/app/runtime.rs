use super::*;

impl EditorApp {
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
        let _preamble = crate::editor::host::frame_timing::span(
            crate::editor::host::frame_timing::Stage::UiPreamble,
        );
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
        self.poll_android_preflight();
        drop(_preamble);
        crate::editor::ui::show(ui, self);
    }

    pub fn text(&self) -> crate::editor::i18n::Text {
        crate::editor::i18n::text(self.cli.locale)
    }

    pub fn send_engine(&self, command: Value) {
        // El host drena la cola hacia el motor in-process en el siguiente frame.
        self.pending_engine.borrow_mut().push(command);
    }

    /// Active scene id used for coordination versions and lease scoping.
    pub(crate) fn active_scene_id(&self) -> u64 {
        if self.scenes.active_scene_id != 0 {
            self.scenes.active_scene_id
        } else {
            self.project_state.active_scene_id.unwrap_or(0)
        }
    }

    /// Bumps coordination versions for the entity changes of a dispatched
    /// engine command. Human edits call this too: they are never gated.
    pub(crate) fn note_engine_command(&mut self, command: &Value, alive_before: &[u32]) {
        let scene_id = self.active_scene_id();
        let alive: Vec<u64> = alive_before.iter().map(|&id| u64::from(id)).collect();
        self.coordination.record_command(
            scene_id,
            command,
            &alive,
            rai_engine_core::platform::now_unix_ms(),
        );
    }

    /// Sends the project item catalog (stable id + display name) to the engine.
    pub fn sync_item_catalog(&self) {
        let items: Vec<_> = self
            .project_state
            .items
            .iter()
            .filter_map(|item| {
                let id = item.get("id").and_then(Value::as_str)?.trim();
                if id.is_empty() {
                    return None;
                }
                let name = item.get("name").and_then(Value::as_str).unwrap_or(id);
                Some(json!({ "id": id, "name": name }))
            })
            .collect();
        self.send_engine(json!({ "cmd": "set_item_catalog", "items": items }));
    }

    /// Sincroniza el catálogo de pantallas del jugador con el motor. El editor
    /// nativo es la fuente de verdad.
    pub fn sync_player_ui_screens(&self) {
        let screens = crate::editor::ui_scope::infos(&self.ui_screens.player);
        self.send_engine(json!({ "cmd": "sync_player_ui_screens", "screens": screens }));
    }

    /// Sincroniza el catálogo de menús (nombre, script y tecla de apertura).
    pub fn sync_ui_menus(&self) {
        let screens = crate::editor::ui_scope::infos(&self.ui_screens.menu);
        self.send_engine(json!({ "cmd": "sync_ui_menus", "screens": screens }));
    }

    /// Sincroniza el cat�logo de cinturones (`belt`) o barras de vida (`life`).
    pub fn sync_ui_overlays(&self, kind: &str) {
        let screens = crate::editor::ui_scope::infos(self.ui_screens.list(kind));
        self.send_engine(json!({ "cmd": "sync_ui_overlays", "kind": kind, "screens": screens }));
    }

    /// Elementos activos de cada escena.
    pub fn sync_ui_selection(&self) {
        self.send_engine(json!({
            "cmd": "sync_ui_selection",
            "scenes": self.ui_screens.selections,
        }));
    }

    /// Sincroniza las pantallas de un tipo.
    pub fn sync_ui_kind(&self, kind: &str) {
        match kind {
            "player" => self.sync_player_ui_screens(),
            "menu" => self.sync_ui_menus(),
            _ => self.sync_ui_overlays(kind),
        }
    }
}
