use super::*;

/// Guardado en curso: esperando el estado de la UI y/o el snapshot del motor.
pub struct PendingSave {
    pub id: u64,
    pub save_path: PathBuf,
    pub state: Option<ProjectState>,
    pub silent: bool,
    /// El hilo de escritura ya arrancó (el timeout deja de aplicar).
    pub writing: bool,
    /// Guardado intermedio para un build de juego: no se adopta como
    /// `save_path` del proyecto ni se notifica al motor al terminar.
    pub build_target: bool,
}

fn pick_save_path(filter: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(filter, &["raisave"])
        .set_file_name("RAI-Project.raisave")
        .save_file()
}

/// Saving always writes a `.raisave` container: a project opened from a
/// legacy ZIP `.save` switches its target to the same stem with the
/// `.raisave` extension on the first save, instead of writing RAIS bytes
/// into a `*.save` file.
fn raisave_target_path(path: PathBuf) -> PathBuf {
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("save"))
    {
        path.with_extension("raisave")
    } else {
        path
    }
}

impl EditorApp {
    pub fn can_save(&self) -> bool {
        // During play the engine holds the running game, not the level.
        self.status == EditorStatus::Ready && !self.saving && !self.preview_playing
    }

    /// Inicia un guardado (con diálogo o silencioso para autosave).
    /// Devuelve el id de petición para poder armar el timeout.
    pub fn begin_save(&mut self, silent: bool) -> Option<u64> {
        if !self.can_save() {
            return None;
        }

        let save_path = raisave_target_path(match self.save_path.clone() {
            Some(path) => path,
            None if silent => return None,
            None => pick_save_path(crate::editor::i18n::tr(self.cli.locale, "RAI Project"))?,
        });

        self.begin_save_inner(save_path, silent, false)
    }

    /// Guarda en una ruta explícita (MCP/editor action). La ruta se normaliza a .raisave.
    pub fn begin_save_as(&mut self, save_path: PathBuf) -> Option<u64> {
        if !self.can_save() {
            return None;
        }
        let save_path = raisave_target_path(save_path);
        self.begin_save_inner(save_path, false, false)
    }

    /// Guardado silencioso a una ruta explícita sin diálogo (p. ej. el
    /// `.raisave` temporal intermedio de un build de juego).
    pub fn begin_save_to(&mut self, save_path: PathBuf, build_target: bool) -> Option<u64> {
        if !self.can_save() {
            return None;
        }
        self.begin_save_inner(save_path, true, build_target)
    }

    fn begin_save_inner(
        &mut self,
        save_path: PathBuf,
        silent: bool,
        build_target: bool,
    ) -> Option<u64> {
        self.request_seq = self.request_seq.wrapping_add(1);
        let id = self.request_seq;
        self.saving = true;
        self.save_error = None;
        if !build_target {
            self.push_log(
                if silent {
                    "[Autoguardado] guardando…".to_string()
                } else {
                    format!("[Guardar] guardando en {}", save_path.display())
                },
                false,
            );
        }
        // El editor posee el estado del proyecto (cargado del manifest o
        // actualizado por sus propias ventanas).
        // Sincroniza overrides de biomas: si el panel fue hidratado/editado en esta sesión,
        // el panel es la fuente de verdad; si no, conserva lo cargado del proyecto.
        if self.worldgen.biome_textures_synced {
            self.project_state.worldgen_biome_textures =
                self.worldgen.panel.biome_texture_overrides.clone();
            self.project_state.worldgen_biome_scatter = Some(
                self.worldgen
                    .panel
                    .biome_scatter_entries
                    .iter()
                    .map(|entries| {
                        entries
                            .iter()
                            .map(
                                |entry| crate::editor::project_state::WorldgenScatterEntryConfig {
                                    model_id: entry.model_id.clone(),
                                    max_instances: entry.rules.max_instances,
                                    density: entry.rules.density,
                                    min_distance: entry.rules.min_distance,
                                    altitude_min: entry.rules.altitude_min,
                                    altitude_max: entry.rules.altitude_max,
                                    max_slope_deg: entry.rules.max_slope_deg,
                                    scale_min: entry.rules.scale_min,
                                    scale_max: entry.rules.scale_max,
                                    random_rotation: entry.rules.random_rotation,
                                    cluster_enabled: entry.rules.cluster_enabled,
                                    cluster_size: entry.rules.cluster_size,
                                },
                            )
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap_or_else(|_| std::array::from_fn(|_| Vec::new())),
            );
        }
        let state = self.project_state.clone();
        self.pending_save = Some(PendingSave {
            id,
            save_path,
            state: Some(state),
            silent,
            writing: false,
            build_target,
        });
        self.send_engine(json!({ "cmd": "export_save_snapshot" }));
        self.spawn_save_timeout(id);
        Some(id)
    }

    /// Extrae el estado pendiente cuando llega el snapshot del motor.
    pub fn take_pending_save(&mut self) -> Option<(PathBuf, ProjectState)> {
        let pending = self.pending_save.as_mut()?;
        let state = pending.state.clone()?;
        pending.writing = true;
        let save_path = pending.save_path.clone();
        Some((save_path, state))
    }

    /// Finaliza el guardado en curso con el resultado del hilo de escritura.
    pub fn complete_save(&mut self, result: Result<SaveSuccess, String>) {
        let Some(pending) = self.pending_save.take() else {
            return;
        };
        self.saving = false;

        match result {
            Ok(success) if pending.build_target => {
                // Empaquetado intermedio del build: no se adopta como ruta
                // del proyecto; el job de cook toma el temporal desde aquí.
                self.push_log(
                    format!("[Build] proyecto empaquetado ({} KB)", success.bytes / 1024),
                    false,
                );
                if let Some(build) = self.pending_build.take() {
                    self.start_build_job(success.save_path.clone(), build);
                }
            }
            Ok(success) => {
                self.save_path = Some(success.save_path.clone());
                self.has_saved_once = true;
                self.save_error = None;
                let prefix = if pending.silent {
                    "[Autoguardado]"
                } else {
                    "[Guardar]"
                };
                self.push_log(
                    format!(
                        "{prefix} {} ({} KB)",
                        success.file_name(),
                        success.bytes / 1024
                    ),
                    false,
                );
                self.notify_engine_project_saved();
            }
            Err(message) => {
                if pending.build_target {
                    self.pending_build = None;
                    self.push_log(format!("[Build] error al empaquetar: {message}"), true);
                } else {
                    self.save_error = Some(message.clone());
                    self.push_log(format!("[Guardar] error: {message}"), true);
                }
            }
        }
    }

    /// Falla un guardado que excedió el tiempo de espera.
    pub fn timeout_save(&mut self, id: u64) {
        let Some(pending) = self.pending_save.as_ref() else {
            return;
        };
        if pending.id != id {
            return;
        }
        if pending.writing {
            return;
        }
        // The engine holds the snapshot until every entity of the scene exists.
        if self.scene_stream.is_some() {
            self.spawn_save_timeout(id);
            return;
        }
        let was_build = pending.build_target;
        self.pending_save = None;
        if was_build {
            self.pending_build = None;
        }
        self.saving = false;
        let message = self.text().save_timeout.to_string();
        self.save_error = Some(message.clone());
        self.push_log(message.clone(), true);
    }

    /// Lanza un hilo que dispara el timeout si el guardado no arranca.
    fn spawn_save_timeout(&self, id: u64) {
        let Some(proxy) = self.proxy.clone() else {
            return;
        };
        std::thread::Builder::new()
            .name("save-timeout".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_secs(20));
                let _ = proxy.send_event(UserEvent::SaveTimeout(id));
            })
            .ok();
    }

    /// Autosave disparado por el motor (`autosave_tick`).
    pub fn on_autosave_tick(&mut self) -> Option<u64> {
        if !self.auto_save_enabled || !self.has_saved_once || self.saving {
            return None;
        }
        self.begin_save(true)
    }

    pub fn toggle_auto_save(&mut self) {
        if !self.has_saved_once {
            return;
        }
        self.auto_save_enabled = !self.auto_save_enabled;
        self.send_engine(serde_json::json!({
            "cmd": "set_autosave",
            "enabled": self.auto_save_enabled
        }));
    }

    pub fn project_type_string(&self, state: &ProjectState) -> String {
        state
            .project_type
            .clone()
            .unwrap_or_else(|| self.cli.context.project_type.as_str().to_string())
    }

    pub fn game_style_string(&self, state: &ProjectState) -> String {
        state
            .game_style
            .clone()
            .unwrap_or_else(|| self.cli.context.game_style.as_str().to_string())
    }

    fn notify_engine_project_saved(&self) {
        let Some(extract_dir) = self.extract_dir.as_ref() else {
            return;
        };
        // Solo si el motor ya está montando un proyecto extraído con manifiesto.
        if !extract_dir.join("manifest.json").is_file() {
            return;
        }
        self.send_engine(serde_json::json!({
            "cmd": "notify_project_saved",
            "extract_dir": extract_dir.to_string_lossy(),
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::raisave_target_path;
    use std::path::PathBuf;

    #[test]
    fn legacy_save_extension_switches_to_raisave() {
        assert_eq!(
            raisave_target_path(PathBuf::from("game.save")),
            PathBuf::from("game.raisave")
        );
        assert_eq!(
            raisave_target_path(PathBuf::from("C:/projects/game.SAVE")),
            PathBuf::from("C:/projects/game.raisave")
        );
        assert_eq!(
            raisave_target_path(PathBuf::from("game.raisave")),
            PathBuf::from("game.raisave")
        );
        assert_eq!(
            raisave_target_path(PathBuf::from("game")),
            PathBuf::from("game")
        );
    }
}
