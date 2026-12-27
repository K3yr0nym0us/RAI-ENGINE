use std::time::Instant;

use glam::Vec3 as GlamVec3;
use rai_engine_core::i18n::LocaleId;

use crate::engine2d::config_2d::ActiveTool;
use crate::engine2d::ecs::Transform;
use crate::engine2d::gizmo;
use crate::engine2d::ipc::{
    EngineCommand, EngineCommand2dOnly, EngineCommandCommon, EngineEvent, send_event,
};

use super::super::State;

impl State {
    pub(super) fn handle_scene_command(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Common(EngineCommandCommon::SetScene { scene, save_path }) => {
                match scene.as_str() {
                    "2D" => {
                        self.setup_2d_platformer();
                        if let Some(path) = save_path.filter(|p| !p.trim().is_empty()) {
                            self.load_proyect_from_save_path(&path);
                        } else {
                            // Proyecto nuevo: plantilla 2D embebida en el binario.
                            match crate::engine2d::bundled_demo::ensure_bundled_demo_2d_extract_dir(
                            ) {
                                Ok(dir) => {
                                    self.load_proyect_from_save_path(&dir.to_string_lossy());
                                    self.seed_default_player_ui();
                                }
                                Err(err) => {
                                    log::warn!(
                                        "[demo_2d] plantilla no disponible ({err}); fallback vacío"
                                    );
                                    self.emit_default_2d_boot_loaded();
                                }
                            }
                        }
                    }
                    "scratch" => {
                        self.setup_scratch();
                        self.editor_scenes_init_from_boot("Scratch");
                    }
                    _ => log::info!("SetScene: escena '{}' no reconocida", scene),
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetDefaultSceneName { id }) => {
                let name = rai_engine_core::editor_defaults::default_scene_name(id);
                send_event(&EngineEvent::DefaultSceneNameReady { id, name });
            }
            EngineCommand::Only2d(EngineCommand2dOnly::CreateEditorScene { name }) => {
                self.handle_create_editor_scene(&name);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::SwitchEditorScene { scene_id }) => {
                self.handle_switch_editor_scene(scene_id);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::DeleteEditorScene { scene_id }) => {
                self.handle_delete_editor_scene(scene_id);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::NotifyProjectSaved { extract_dir }) => {
                self.handle_notify_project_saved(&extract_dir);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::ClearEditorUndoRedo) => {
                self.clear_editor_undo_redo();
            }
            EngineCommand::Common(EngineCommandCommon::SetWorldSize { width, height, .. }) => {
                self.grid_config.world_width = width.max(1.0);
                self.grid_config.world_height = height.max(1.0);
                self.rebuild_grid();
                // Redimensionar el fondo si existe
                if let Some(bg_id) = self.background_entity
                    && let Some(t) = self.world.get_mut::<Transform>(bg_id)
                {
                    t.scale = GlamVec3::new(
                        self.grid_config.world_width,
                        self.grid_config.world_height,
                        1.0,
                    );
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetGravity { gravity }) => {
                // Contrato legacy actual: el IPC acepta un valor "gravedad" y el
                // runtime lo normaliza siempre hacia abajo para preservar semantica.
                // Revisarlo cambiaria comportamiento de proyectos existentes.
                self.physics_2d.set_gravity(-gravity.abs());
                if !self.suppress_scene_setup_logs {
                    log::info!("[physics] Gravedad actualizada: -{:.2}", gravity.abs());
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetGridVisible { visible }) => {
                self.grid_config.visible = visible;
                self.rebuild_grid();
            }
            EngineCommand::Common(EngineCommandCommon::SetGridCellSize { size }) => {
                self.grid_config.cell_size = size.clamp(0.05, 100.0);
                self.rebuild_grid();
            }
            EngineCommand::Common(EngineCommandCommon::SetTargetFps { fps }) => {
                self.target_fps = if fps == 0 { 0 } else { fps.clamp(1, 1000) };
                if !self.suppress_scene_setup_logs {
                    if self.target_fps == 0 {
                        log::info!("[render] Límite de FPS actualizado: sin límite");
                    } else {
                        log::info!("[render] Límite de FPS actualizado: {}", self.target_fps);
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetPreviewPlaying { playing }) => {
                if self.preview_playing == playing {
                    return None;
                }

                if playing && self.player_ui_edit_active {
                    self.apply_player_ui_edit_mode(false, None, None);
                }
                if !playing && self.ui_menu_open() {
                    self.close_ui_menu();
                }

                self.preview_playing = playing;
                if playing {
                    self.script_hud.begin_play(
                        &self.player_ui_buttons,
                        &self.player_ui_text_boxes,
                        &self.player_ui_images,
                    );
                } else {
                    self.script_hud.end_play(
                        &mut self.player_ui_buttons,
                        &mut self.player_ui_text_boxes,
                        &mut self.player_ui_images,
                    );
                    self.restore_ui_selection();
                }
                self.script_engine.reset_game_state();
                self.reset_player_life();
                if !playing {
                    // Un menú abierto nunca sobrevive al fin de play.
                    self.player_ui_active_menu_screen_id = None;
                    self.player_ui_menu_focused_key = None;
                    self.player_ui_menu_pressed_key = None;
                    self.script_engine.clear_ui_script();
                    self.script_engine.sync_ui_menu_readback(false);
                }
                self.apply_player_ui_play_hud(playing);

                if playing {
                    self.set_snap_hint_visible(false);
                    self.clear_active_projectiles();
                    self.active_tool = ActiveTool::None;
                    self.tool_overlay_buffer = gizmo::build_from_vertices(&[]);
                    if self.pivot_edit_mode.is_some() {
                        self.cancel_pivot_edit_mode();
                    }
                    if self.logical_area_mode.is_some() {
                        self.cancel_logical_area_mode();
                    }

                    if self.selected_entity.take().is_some() || !self.selected_entities.is_empty() {
                        self.selected_entities.clear();
                        send_event(&EngineEvent::EntityDeselected);
                    }
                    if self.hovered_entity.take().is_some() {
                        send_event(&EngineEvent::EntityUnhovered);
                    }
                    self.hovered_gizmo_axis = None;
                    self.active_gizmo_axis = None;

                    // Forzar un paso de física inicial antes de arrancar
                    // las animaciones default. Esto sincroniza contactos/grounded
                    // después de restaurar transformaciones del editor.
                    self.physics_2d.step(1.0 / 60.0, &mut self.world);

                    // Al entrar en modo juego, reproducir la animación predeterminada
                    // de cada entidad que tenga animaciones registradas.
                    // Limpiar caché de scripts compilados para que ediciones en el editor surtan efecto.
                    self.script_engine.clear_control_script_cache();
                    self.run_scene_script_on_play_start();
                    let entities_with_anims: Vec<u32> = self.animations.keys().copied().collect();
                    let default_count = self.default_animation_by_entity.len();
                    log::info!(
                        "[SetPreviewPlaying] entidades con animaciones: {}, con default: {}",
                        entities_with_anims.len(),
                        default_count
                    );
                    for entity_id in entities_with_anims {
                        let default_name =
                            self.default_animation_by_entity.get(&entity_id).cloned();
                        if let Some(name) = default_name {
                            log::info!(
                                "[SetPreviewPlaying] iniciando animación '{}' para entidad {}",
                                name,
                                entity_id
                            );
                            self.handle_command(EngineCommand::Common(
                                EngineCommandCommon::PlayAnimation {
                                    id: entity_id,
                                    name,
                                    loop_: true,
                                },
                            ));
                        }
                    }
                } else {
                    self.clear_active_projectiles();
                    self.script_engine.reset_scene_play_state();
                    // Al volver al modo editor, detener todas las animaciones activas
                    // y mostrar el primer frame de la animación correspondiente.
                    let active: Vec<(u32, String)> = self
                        .active_animations
                        .iter()
                        .map(|(&id, a)| (id, a.animation_name.clone()))
                        .collect();
                    self.active_animations.clear();
                    for (entity_id, anim_name) in active {
                        self.script_engine.detach_animation_scripts(entity_id);
                        self.show_first_frame_of_animation(entity_id, &anim_name);
                    }
                    self.stop_audio_internal();
                }

                self.execution_overlaps.clear();
                self.blocked_on_keep_horizontal.clear();
                self.pending_slides.clear();

                log::info!(
                    "[preview] modo {}",
                    if playing { "juego" } else { "editor" }
                );
                send_event(&EngineEvent::PreviewPlayingChanged { playing });
            }
            EngineCommand::Common(EngineCommandCommon::SetCtrlHeld { held }) => {
                self.ctrl_held = held;
            }
            EngineCommand::Only2d(EngineCommand2dOnly::SetCamera2d { x, y, half_h }) => {
                if let Some(cam2d) = &mut self.camera_2d {
                    cam2d.x = x;
                    cam2d.y = y;
                    cam2d.half_h = half_h.clamp(1.0, 50.0);
                }
            }
            EngineCommand::Only2d(EngineCommand2dOnly::LoadBackground { path }) => {
                self.background_path = Some(path.clone());
                self.load_background(&path);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::ClearBackground) => {
                self.background_path = None;
                self.clear_background();
            }
            EngineCommand::Common(EngineCommandCommon::SetLanguage { language }) => {
                log::info!("Idioma configurado: '{}'", language);
                match LocaleId::parse(&language) {
                    Ok(language) => {
                        self.set_active_language(language);
                    }
                    Err(error) => send_event(&EngineEvent::Error {
                        message: format!("Idioma inválido {language:?}: {error}"),
                    }),
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetFormattingLocale { locale }) => {
                log::info!("[IPC] SetFormattingLocale: {}", locale);
                match LocaleId::parse(&locale) {
                    Ok(locale) => {
                        self.set_formatting_locale(locale);
                    }
                    Err(error) => send_event(&EngineEvent::Error {
                        message: format!("Locale de formato inválido {locale:?}: {error}"),
                    }),
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetAutosave { enabled }) => {
                self.autosave_enabled = enabled;
                self.autosave_last_tick = Instant::now();
                log::info!(
                    "[autosave] {}",
                    if enabled { "activado" } else { "desactivado" }
                );
            }
            EngineCommand::Common(EngineCommandCommon::ExportSaveSnapshot) => {
                self.export_save_snapshot();
            }
            EngineCommand::Common(EngineCommandCommon::SetDebugMode { show }) => {
                self.debug_mode = show;
                self.physics_2d.set_debug_mode(show);
            }
            EngineCommand::Only2d(EngineCommand2dOnly::SetVsync { enabled }) => {
                self.set_vsync(enabled);
            }
            EngineCommand::Common(EngineCommandCommon::ReloadAsset { path }) => {
                log::info!("[IPC] ReloadAsset: {}", path);
                // Buscar UV rect pre-asignado en el atlas (sin re-empacar, sin cambiar ECS).
                if let Some(&uv_rect) = self.static_tex_cache.get(&path) {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            use image::ImageReader;
                            match ImageReader::new(std::io::Cursor::new(&bytes))
                                .with_guessed_format()
                                .map_err(|e| e.to_string())
                                .and_then(|r| r.decode().map_err(|e| e.to_string()))
                            {
                                Ok(img) => {
                                    let rgba = img.to_rgba8();
                                    self.atlas.update(rgba.as_raw(), uv_rect);
                                    log::info!(
                                        "[hot-reload] Textura actualizada en atlas: {}",
                                        path
                                    );
                                }
                                Err(e) => log::warn!(
                                    "[hot-reload] Error decodificando PNG '{}': {}",
                                    path,
                                    e
                                ),
                            }
                        }
                        Err(e) => {
                            log::warn!("[hot-reload] Error leyendo archivo '{}': {}", path, e)
                        }
                    }
                } else if self.background_path.as_deref() == Some(path.as_str()) {
                    // El fondo usa GpuTexture propia, no el atlas — recargarlo completo.
                    self.load_background(&path);
                    log::info!("[hot-reload] Fondo recargado: {}", path);
                } else {
                    log::warn!(
                        "[hot-reload] Path no encontrado en static_tex_cache ni como fondo: {}",
                        path
                    );
                }
            }
            EngineCommand::Only2d(EngineCommand2dOnly::ImportScene(payload)) => {
                self.import_scene(payload);
            }
            other => return Some(other),
        }
        None
    }
}
