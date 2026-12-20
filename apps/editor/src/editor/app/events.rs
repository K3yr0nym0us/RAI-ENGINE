use super::*;
use rai_engine_core::i18n::LocaleId;

/// Entidad seleccionada en el viewport 3D (la mantiene el motor).
#[derive(Debug, Clone, PartialEq)]
pub struct SelectedEntity {
    pub id: u64,
    pub name: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub physics_enabled: bool,
    pub physics_type: String,
    /// Categoría real de la entidad en el motor (la usa la conversión a
    /// blueprint para respetar su pestaña original).
    pub entity_category: Option<String>,
    /// Tipo de entidad en el motor (`character`, `scenario`, `model`, …).
    pub entity_kind: Option<String>,
    /// Ruta del modelo de la entidad (la conversión a blueprint la necesita
    /// cuando todavía no hay meta guardado).
    pub model_path: Option<String>,
    /// Blueprint del que nace la entidad (instancias de construcción rápida).
    pub blueprint_id: Option<String>,
    /// Tooltip con nombre asignado a la entidad (para el select de propiedades).
    pub tooltip_id: Option<String>,
    /// Si la entidad está marcada como interactuable en el motor.
    pub interactable_enabled: bool,
}

impl SelectedEntity {
    fn from_event(event: &Value) -> Option<Self> {
        Some(Self {
            id: event.get("id")?.as_u64()?,
            name: event
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            position: array3(event.get("position")?)?,
            rotation: array4(event.get("rotation")?)?,
            scale: array3(event.get("scale")?)?,
            physics_enabled: event
                .get("physics_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            physics_type: event
                .get("physics_type")
                .and_then(Value::as_str)
                .unwrap_or("static")
                .to_string(),
            entity_category: event
                .get("entity_category")
                .and_then(Value::as_str)
                .map(str::to_string),
            entity_kind: event
                .get("entity_kind")
                .and_then(Value::as_str)
                .map(str::to_string),
            model_path: event
                .get("model_path")
                .and_then(Value::as_str)
                .map(str::to_string),
            blueprint_id: event
                .get("blueprint_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            tooltip_id: event
                .get("tooltip_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            interactable_enabled: event
                .get("interactable_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

/// Vista del jugador/cámara 3D confirmada por el motor (`play_character_view_changed`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayView {
    pub player_id: Option<u64>,
    pub eye: [f32; 3],
    pub yaw: f32,
    pub fov_y: f32,
    pub frustum_distance: f32,
    pub camera_clip_radius: f32,
    pub camera_filters: rai_engine_core::camera_filters::CameraFilters,
}

impl PlayView {
    fn from_event(event: &Value) -> Option<Self> {
        let eye = array3(event.get("camera_eye_position")?)?;
        let player_id = event.get("player_id").and_then(Value::as_u64);
        Some(Self {
            player_id,
            eye,
            yaw: event
                .get("fps_camera_yaw")
                .and_then(Value::as_f64)
                .unwrap_or_default() as f32,
            fov_y: event
                .get("fov_y")
                .and_then(Value::as_f64)
                .unwrap_or_default() as f32,
            frustum_distance: event
                .get("frustum_distance")
                .and_then(Value::as_f64)
                .unwrap_or_default() as f32,
            camera_clip_radius: event
                .get("camera_clip_radius")
                .and_then(Value::as_f64)
                .unwrap_or(rai_engine_3d::PLAY_CHARACTER_CAMERA_CLIP_RADIUS as f64)
                as f32,
            camera_filters: event
                .get("camera_filters")
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .unwrap_or_default(),
        })
    }
}

/// Métricas de rendimiento que emite el motor (`debug_metrics`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DebugMetrics {
    pub fps: f32,
    pub frame_time_ms: f32,
    pub draw_calls: u64,
    pub physics_bodies: u64,
    pub cpu_percent: Option<f32>,
    pub gpu_percent: Option<f32>,
    /// B9 — contadores del agua celular 3D (0 sin agua activa; solo 3D).
    pub water_cells: u64,
    pub water_steps: u64,
    pub water_mesh_vertices: u64,
    pub water_mesh_indices: u64,
}

impl DebugMetrics {
    pub fn from_event(event: &Value) -> Self {
        Self {
            fps: number_field(event, "fps").unwrap_or(0.0) as f32,
            frame_time_ms: number_field(event, "frame_time_ms").unwrap_or(0.0) as f32,
            draw_calls: event.get("draw_calls").and_then(Value::as_u64).unwrap_or(0),
            physics_bodies: event
                .get("physics_bodies")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            cpu_percent: event
                .get("cpu_percent")
                .and_then(Value::as_f64)
                .map(|value| value as f32),
            gpu_percent: event
                .get("gpu_percent")
                .and_then(Value::as_f64)
                .map(|value| value as f32),
            // El agua llega por `live_frame_metrics` cada frame; el evento 1 Hz
            // no la emite, así que sin claves se queda a 0 (sin fila en el overlay).
            water_cells: event
                .get("water_cells")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            water_steps: event
                .get("water_steps")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            water_mesh_vertices: event
                .get("water_mesh_vertices")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            water_mesh_indices: event
                .get("water_mesh_indices")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        }
    }
}

/// Resumen de los bindings de control del jugador (lectura).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlSummary {
    pub player_name: Option<String>,
    pub keyboard: Vec<String>,
    pub gamepad: Vec<String>,
}

fn array3(value: &Value) -> Option<[f32; 3]> {
    let array = value.as_array()?;
    Some([
        array.first()?.as_f64()? as f32,
        array.get(1)?.as_f64()? as f32,
        array.get(2)?.as_f64()? as f32,
    ])
}

fn array4(value: &Value) -> Option<[f32; 4]> {
    let array = value.as_array()?;
    Some([
        array.first()?.as_f64()? as f32,
        array.get(1)?.as_f64()? as f32,
        array.get(2)?.as_f64()? as f32,
        array.get(3)?.as_f64()? as f32,
    ])
}

fn number_field(event: &Value, key: &str) -> Option<f64> {
    event.get(key).and_then(Value::as_f64)
}

fn control_summary(player: &Value, is_3d: bool) -> Option<ControlSummary> {
    let bindings = player
        .get("controls")
        .or_else(|| player.get("control_bindings"));
    let keys = |key: &str| {
        bindings
            .and_then(|bindings| bindings.get(key))
            .and_then(Value::as_object)
            .map(|map| map.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
    };
    // Same source of truth as the runtime: with no scripted bindings saved,
    // the 3D play controller applies its built-in hardware defaults, so the
    // accordion lists those effective keys instead of the empty saved
    // bindings. Any custom scripted binding wins wholesale. 2D has no
    // engine defaults and always lists only the saved bindings.
    let scripted =
        bindings.is_some_and(crate::editor::control_bindings::value_has_scripted_bindings);
    let keyboard = if is_3d && !scripted {
        rai_engine_core::editor_defaults::controls::DEFAULT_PLAY_CHARACTER_KEYBOARD_KEYS
            .iter()
            .map(|key| key.to_string())
            .collect()
    } else {
        keys("keyboard_mouse")
    };
    Some(ControlSummary {
        player_name: player
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string),
        keyboard,
        gamepad: keys("gamepad"),
    })
}

/// Tipo de elemento HUD desde el `element_kind` de los eventos del motor
/// (clic derecho y cambio de selección comparten el mismo vocabulario).
fn hud_element_kind(kind: Option<&str>) -> Option<crate::editor::hud_editor::HudElementKind> {
    match kind {
        Some("text") => Some(crate::editor::hud_editor::HudElementKind::Text),
        Some("button") => Some(crate::editor::hud_editor::HudElementKind::Button),
        Some("image") => Some(crate::editor::hud_editor::HudElementKind::Image),
        Some("object") => Some(crate::editor::hud_editor::HudElementKind::Object),
        Some("text_input") => Some(crate::editor::hud_editor::HudElementKind::TextInput),
        Some("range") => Some(crate::editor::hud_editor::HudElementKind::Range),
        Some("select") => Some(crate::editor::hud_editor::HudElementKind::Select),
        Some("radio") => Some(crate::editor::hud_editor::HudElementKind::Radio),
        Some("life_bar") => Some(crate::editor::hud_editor::HudElementKind::LifeBar),
        _ => None,
    }
}

/// Texto del hint flotante sobre el viewport mientras se coloca una entidad.
fn placement_hint_text(locale: crate::editor::cli::Locale) -> &'static str {
    crate::editor::i18n::tr(
        locale,
        "Move the cursor over the world and click to place the entity",
    )
}

/// Pantalla HUD activa a poblar en la caché al cargar el proyecto, si
/// procede: sin play en curso y sin una edición HUD ya abierta (en ese
/// caso `begin_edit` ya pidió la lista y el probe la cerraría).
fn hud_probe_screen_id(
    ui_screens: &crate::editor::ui_screens::UiScreenLists,
    hud_editor: &crate::editor::hud_editor::HudEditorState,
    preview_playing: bool,
) -> Option<String> {
    if preview_playing || hud_editor.engine_edit_active {
        return None;
    }
    ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .map(|screen| screen.id.clone())
}

impl EditorApp {
    /// Pobla la caché de elementos HUD (slot de la pantalla activa en
    /// `hud_elements_by_screen`, la que leen los subs «Life»/«Belt»)
    /// sin dejar la edición abierta: reusa el comando
    /// que emite la lista en `begin_edit` (`set_player_ui_edit_mode`),
    /// entrando y saliendo en la misma cola. No toca el estado del editor
    /// HUD (`open`, borradores…): eso sigue siendo solo de `begin_edit`.
    pub(crate) fn request_active_hud_elements_list(&mut self) {
        let Some(screen_id) =
            hud_probe_screen_id(&self.ui_screens, &self.hud_editor, self.preview_playing)
        else {
            return;
        };
        self.send_engine(json!({
            "cmd": "set_player_ui_edit_mode",
            "active": true,
            "scope": "player",
            "screen_id": screen_id,
        }));
        self.send_engine(json!({
            "cmd": "set_player_ui_edit_mode",
            "active": false,
        }));
    }

    /// Actualiza el estado de la barra superior a partir de un evento del motor.
    pub fn handle_engine_event(&mut self, event: &Value) {
        let Some(name) = event.get("event").and_then(Value::as_str) else {
            return;
        };

        self.world.apply_event(event);
        self.scenes.apply_event(event);
        self.assets.apply_event(event);
        self.socket_config.apply_event(event);
        if name.starts_with("world_gen_") {
            self.worldgen.apply_event(name, event);
        }
        if name.starts_with("world_gen_")
            || name.starts_with("model_asset_")
            || name == "models_list"
        {
            self.worldgen.sync_pending_models(&self.assets.models);
            crate::editor::worldgen::flush_commands(self);
        }
        if name == "player_ui_text_boxes_list" {
            let elements = crate::editor::hud_editor::HudElements::from_event(event);
            // Además de la última emisión (pantalla en edición), la lista
            // queda en el slot de SU pantalla: editar un menú ya no
            // expulsa la de la Player activa que leen «Belt»/«Life».
            crate::editor::hud_editor::store_hud_elements(
                &mut self.hud_elements_by_screen,
                &elements,
            );
            self.hud_elements = elements;
        }

        match name {
            "ready" => {
                self.status = EditorStatus::Ready;
                self.preview_playing = false;
                self.snap_hint_visible = false;
                self.sync_ui_menus();
            }
            "error" => {
                self.status = EditorStatus::Error;
            }
            "model_split_analysis" => {
                self.handle_model_split_analysis(event);
            }
            "locale_changed" => {
                let Some(raw_language) = event.get("activeLanguage").and_then(Value::as_str) else {
                    return;
                };
                let Ok(language) = LocaleId::parse(raw_language) else {
                    return;
                };
                self.project_state.i18n.default_language = language.clone();

                // Solo se cambia la interfaz cuando existe un catálogo de UI para
                // ese idioma; el resto se conserva en el proyecto sin falsear la UI.
                if let Some(editor_locale) = crate::editor::cli::Locale::from_locale_id(&language)
                    && editor_locale != self.cli.locale
                {
                    self.cli.locale = editor_locale;
                    crate::editor::cli::save_locale(editor_locale);
                }
            }
            "stopped" => {
                self.status = EditorStatus::Starting;
                self.preview_playing = false;
                // Reset global: el motor sale de la edición HUD (el espejo cae).
                self.hud_editor.engine_edit_active = false;
                self.snap_hint_visible = false;
                self.left_sidebar.active_tool = None;
                self.placement_hint = None;
                self.selected_entity = None;
                self.play_view = None;
                self.pending_properties = None;
                self.entity_properties.open = false;
                self.entity_properties.confirm = None;
                self.entity_properties.convert_blueprint = None;
                self.entity_properties.model_picker = None;
                self.entity_properties.reopen_after_model_picker = false;
                self.reset_retarget_transients();
            }
            "entity_selected" => {
                self.selected_entity = SelectedEntity::from_event(event);
                if self.selected_entity.is_some() {
                    self.entity_properties.particle_draft = None;
                }
                if let Some(entity) = self.selected_entity.as_ref()
                    && self.pending_properties == Some(entity.id)
                {
                    self.pending_properties = None;
                    self.entity_properties.open = true;
                    send_animation_play_state_query(self, entity.id);
                }
                crate::editor::blueprint_inheritance::on_entity_selected(self);
            }
            "entity_created" => {
                let Some(id) = event.get("id").and_then(Value::as_u64) else {
                    return;
                };
                if let Some(blueprint_id) = event.get("blueprint_id").and_then(Value::as_str) {
                    crate::editor::blueprint_inheritance::ensure_instance_meta(
                        self,
                        id,
                        blueprint_id,
                    );
                }
                // Refresca el espejo de entidades del snapshot ya existente:
                // la entidad nueva puede bloquear el borrado de su asset.
                self.request_world_sync();
            }
            "entity_removed" => {
                if let Some(id) = event.get("id").and_then(Value::as_u64) {
                    self.remove_entity_editor_state(id);
                }
                // Al borrar la entidad, su asset vuelve a ser borrable en
                // cuanto el snapshot refresca el espejo.
                self.request_world_sync();
            }
            "entity_restored" => {
                let Some(target_id) = event.get("target_id").and_then(Value::as_u64) else {
                    return;
                };
                let mut meta = self
                    .removed_entity_meta
                    .remove(&target_id)
                    .unwrap_or_else(|| json!({}));
                let source = event
                    .get("retarget_source_model_id")
                    .and_then(Value::as_str);
                let clip = event.get("retarget_clip").and_then(Value::as_str);
                let clips = crate::editor::retarget::entries_from_event(event);
                let wide = event
                    .get("retarget_model_wide_source_model_id")
                    .and_then(Value::as_str);
                let had_archived_meta = !meta.as_object().is_some_and(|obj| obj.is_empty());
                let has_retarget = crate::editor::retarget::restore_saved_state(
                    &mut meta, source, clip, &clips, wide,
                );
                if had_archived_meta || has_retarget {
                    self.project_state
                        .entity_meta
                        .insert(target_id.to_string(), meta);
                }
                self.request_world_sync();
            }
            "entity_properties_open" => {
                let id = event.get("id").and_then(Value::as_u64);
                match (id, self.selected_entity.as_ref()) {
                    (Some(id), Some(entity)) if entity.id == id => {
                        self.pending_properties = None;
                        self.entity_properties.open = true;
                        send_animation_play_state_query(self, id);
                    }
                    (Some(id), _) => self.pending_properties = Some(id),
                    _ => {}
                }
            }
            "entity_deselected" => {
                self.selected_entity = None;
                self.pending_properties = None;
                // Sin entidad enfocada el inspector no tiene nada que mostrar:
                // se cierra igual que con la X. El editor de partículas no
                // depende de la selección, así que se conserva.
                if self.entity_properties.particle_draft.is_none() {
                    self.entity_properties.open = false;
                    self.entity_properties.confirm = None;
                    self.entity_properties.convert_blueprint = None;
                    self.entity_properties.animation_send = None;
                    self.entity_properties.model_picker = None;
                    self.entity_properties.reopen_after_model_picker = false;
                }
            }
            // Tras un reemplazo el meta sigue con la ruta anterior: actualizarla
            // aquí para que el selector sepa cuál es el modelo actual.
            "entity_model_replaced" => {
                let Some(id) = event.get("id").and_then(Value::as_u64) else {
                    return;
                };
                let Some(path) = event.get("path").and_then(Value::as_str) else {
                    return;
                };
                let key = id.to_string();
                if let Some(meta) = self.project_state.entity_meta.get_mut(&key) {
                    meta["visualModelPath"] = json!(path);
                    let is_marker = meta
                        .get("path")
                        .and_then(Value::as_str)
                        .is_some_and(|p| p.starts_with('['));
                    if !is_marker {
                        meta["path"] = json!(path);
                    }
                } else {
                    self.project_state.entity_meta.insert(
                        key,
                        json!({
                            "kind": "model",
                            "path": path,
                            "visualModelPath": path,
                        }),
                    );
                }
            }
            // El motor enlazó un modelo skinned:refleja sus clips en el meta de
            // la entidad para que la modal de propiedades detecte las
            // animaciones incrustadas (p. ej. tras reemplazar el del jugador).
            "model_clips_ready" => {
                let Some(id) = event.get("id").and_then(Value::as_u64) else {
                    return;
                };
                let Some(path) = event
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                else {
                    return;
                };
                let clips = event
                    .get("clips")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();

                let key = id.to_string();
                let prev = self.project_state.entity_meta.get(&key).cloned();
                let saved_retarget = prev
                    .as_ref()
                    .map(crate::editor::retarget::entries)
                    .unwrap_or_default();
                if clips.is_empty() && saved_retarget.is_empty() {
                    return;
                }
                let path_changed = prev
                    .as_ref()
                    .and_then(|meta| meta.get("visualModelPath").and_then(Value::as_str))
                    .is_none_or(|old| old != path);
                let had_embedded = prev
                    .as_ref()
                    .and_then(|meta| meta.get("animations").and_then(Value::as_array))
                    .is_some_and(|list| {
                        list.iter().any(|a| {
                            a.get("embedded_in_model")
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                        })
                    });
                let prev_default = if path_changed || !had_embedded {
                    None
                } else {
                    prev.as_ref()
                        .and_then(|meta| meta.get("animations").and_then(Value::as_array))
                        .and_then(|list| {
                            list.iter().find(|a| {
                                a.get("is_default")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false)
                            })
                        })
                        .and_then(|a| a.get("name").and_then(Value::as_str).map(str::to_string))
                };
                // Igual que el default: el flag de root motion es configuración
                // del editor y sobrevive al re-bind del modelo por nombre de clip.
                let prev_root_motion: Vec<(String, bool)> = if path_changed || !had_embedded {
                    Vec::new()
                } else {
                    prev.as_ref()
                        .and_then(|meta| meta.get("animations").and_then(Value::as_array))
                        .map(|list| {
                            list.iter()
                                // Synthetic pending retarget rows did not carry a
                                // user root-motion choice: let the engine flag win
                                // once the clip resolves.
                                .filter(|a| {
                                    a.get("retarget_pending").and_then(Value::as_bool)
                                        != Some(true)
                                })
                                .filter_map(|a| {
                                    let name = a.get("name")?.as_str()?.to_string();
                                    let enabled = a
                                        .get("root_motion")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false);
                                    Some((name, enabled))
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                };

                let mut animations: Vec<Value> = clips
                    .iter()
                    .map(|clip| {
                        let name = clip
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let fps = clip
                            .get("fps")
                            .and_then(Value::as_f64)
                            .unwrap_or(30.0)
                            .max(1.0)
                            .round() as u32;
                        json!({
                            "name": name,
                            "fps": fps,
                            "loop": true,
                            "embedded_in_model": true,
                            "logical_w": 1,
                            "logical_h": 1,
                            "frames": [],
                            "is_default": prev_default.as_deref() == Some(name.as_str()),
                            "root_motion": prev_root_motion
                                .iter()
                                .find(|(prev_name, _)| prev_name == &name)
                                .map(|(_, enabled)| *enabled)
                                // Clip nuevo en esta entidad (p. ej. solo-en-origen
                                // importado por retarget): manda el flag que el
                                // motor trae en el evento de clips.
                                .unwrap_or_else(|| {
                                    clip.get("root_motion")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false)
                                }),
                        })
                    })
                    .collect();
                // Si el motor aún no resolvió la fuente retargeteada, su
                // lista puede no incluir los clips enviados; conservar las
                // filas guardadas en meta en estado degradado hasta que el
                // motor caliente la fuente y reemita `model_clips_ready`.
                for entry in &saved_retarget {
                    if animations
                        .iter()
                        .any(|a| a.get("name").and_then(Value::as_str) == Some(entry.clip.as_str()))
                    {
                        continue;
                    }
                    let root_motion = prev_root_motion
                        .iter()
                        .find(|(prev_name, _)| prev_name == &entry.clip)
                        .map(|(_, enabled)| *enabled)
                        .unwrap_or(false);
                    animations.push(json!({
                        "name": entry.clip,
                        "fps": 30,
                        "loop": true,
                        "embedded_in_model": true,
                        "logical_w": 1,
                        "logical_h": 1,
                        "frames": [],
                        "is_default": false,
                        "root_motion": root_motion,
                        "retarget_pending": true,
                    }));
                }
                // El default automático solo se elige entre clips resueltos.
                if !clips.is_empty()
                    && !animations.iter().any(|a| {
                        a.get("is_default")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                    })
                    && let Some(first) = animations
                        .iter_mut()
                        .find(|a| a.get("retarget_pending").and_then(Value::as_bool) != Some(true))
                {
                    first["is_default"] = json!(true);
                }
                let default_clip = animations
                    .iter()
                    .find(|a| {
                        a.get("is_default")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                            && a.get("retarget_pending").and_then(Value::as_bool) != Some(true)
                    })
                    .and_then(|a| a.get("name").and_then(Value::as_str).map(str::to_string));

                let mut meta = prev.unwrap_or_else(|| {
                    json!({
                        "kind": "model",
                        "path": path,
                        "name": format!("Entity {id}"),
                        "physicsEnabled": true,
                        "physicsType": "static",
                    })
                });
                meta["animations"] = json!(animations);
                meta["visualModelPath"] = json!(path);
                meta["skinnedModelBound"] = json!(true);
                self.project_state.entity_meta.insert(key, meta);

                if let Some(name) = default_clip {
                    self.send_engine(json!({
                        "cmd": "set_default_animation", "id": id, "name": name,
                    }));
                }
                // El motor limpia el mapa al reenlazar el modelo: reenviamos los
                // flags que sobrevivieron por nombre.
                for (name, enabled) in prev_root_motion.into_iter().filter(|(_, enabled)| *enabled)
                {
                    self.send_engine(json!({
                        "cmd": "set_animation_root_motion",
                        "id": id,
                        "name": name,
                        "enabled": enabled,
                    }));
                }
            }
            "animation_retarget_result" => {
                let target_id = event.get("target_id").and_then(Value::as_u64);
                let source_model_id = event
                    .get("source_model_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let clip_name = event
                    .get("clip_name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let success = event
                    .get("success")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let reason = event
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let pending_removal = self
                    .pending_retarget_removals
                    .iter()
                    .position(|pending| pending.matches_event(target_id, clip_name))
                    .map(|position| self.pending_retarget_removals.remove(position));
                if let Some(pending) = pending_removal {
                    if success {
                        if let Some(target_id) = target_id {
                            let key = target_id.to_string();
                            let target_label = self
                                .project_state
                                .entity_meta_for(target_id)
                                .and_then(|meta| meta.get("name").and_then(Value::as_str))
                                .map(str::to_string)
                                .unwrap_or_else(|| format!("Entity {target_id}"));
                            if let Some(meta) = self.project_state.entity_meta.get_mut(&key) {
                                crate::editor::retarget::remove_send(
                                    meta,
                                    pending.clip_name.as_deref(),
                                );
                            }
                            let removed =
                                pending.clip_name.clone().unwrap_or_else(|| "*".to_string());
                            self.push_log(
                                format!("[Animación] «{removed}» retirada de «{target_label}»"),
                                false,
                            );
                        }
                        self.request_world_sync();
                    } else {
                        self.push_log(
                            format!(
                                "[Animación] No se pudo retirar la animación transferida ({reason})"
                            ),
                            true,
                        );
                    }
                } else {
                    let draft_matches =
                        self.entity_properties
                            .animation_send
                            .as_ref()
                            .is_some_and(|draft| {
                                animation_send_draft_matches(
                                    draft,
                                    target_id,
                                    source_model_id,
                                    clip_name,
                                    &self.assets.models,
                                )
                            });
                    let draft_target_label = self
                        .entity_properties
                        .animation_send
                        .as_ref()
                        .and_then(|draft| {
                            match &draft.phase {
                            crate::editor::entity_properties::AnimationSendPhase::Confirm {
                                target,
                            }
                            | crate::editor::entity_properties::AnimationSendPhase::AwaitingResult {
                                target,
                            } => Some(target.entity_name.clone()),
                            _ => None,
                        }
                        });
                    if success {
                        // Persistencia editor-side: la clave durable queda en
                        // el meta del destino y viaja al manifest al guardar.
                        if let Some(target_id) = target_id {
                            let target_label = draft_target_label
                                .clone()
                                .or_else(|| {
                                    self.project_state
                                        .entity_meta_for(target_id)
                                        .and_then(|meta| meta.get("name").and_then(Value::as_str))
                                        .map(str::to_string)
                                })
                                .unwrap_or_else(|| format!("Entity {target_id}"));
                            let meta = self
                                .project_state
                                .entity_meta
                                .entry(target_id.to_string())
                                .or_insert_with(|| json!({}));
                            let clip_label = if clip_name.is_empty() {
                                self.entity_properties
                                    .animation_send
                                    .as_ref()
                                    .map(|draft| draft.clip_name.clone())
                                    .unwrap_or_default()
                            } else {
                                clip_name.to_string()
                            };
                            crate::editor::retarget::record_send(
                                meta,
                                source_model_id,
                                &clip_label,
                            );
                            self.push_log(
                                format!(
                                    "[Animación] «{clip_label}» enviada a «{target_label}» (retarget humanoid)"
                                ),
                                false,
                            );
                        }
                        if draft_matches {
                            self.entity_properties.animation_send = None;
                            self.entity_properties.open = true;
                        }
                    } else if draft_matches {
                        if let Some(draft) = self.entity_properties.animation_send.as_mut() {
                            draft.phase =
                                crate::editor::entity_properties::AnimationSendPhase::Error {
                                    reason_code: reason,
                                };
                        }
                    } else {
                        self.push_log(
                            format!("[Animación] No se pudo enviar la animación ({reason})"),
                            true,
                        );
                    }
                }
            }
            "animation_finished" => {
                // Solo limpia si la animación que terminó es la de esta
                // entidad (sin id en el evento se conserva el limpiado legacy).
                let props_id = self
                    .entity_properties
                    .entity()
                    .map(|e| e.id)
                    .or_else(|| self.selected_entity.as_ref().map(|e| e.id));
                let event_id = event.get("entity_id").and_then(Value::as_u64);
                if event_id.is_none() || event_id == props_id {
                    self.entity_properties.playing_animation_name = None;
                }
            }
            "entity_animation_play_state" => {
                let Some(event_entity) = event.get("entity_id").and_then(Value::as_u64) else {
                    return;
                };
                let playing = event
                    .get("playing")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let name = event.get("name").and_then(Value::as_str);
                let props_entity = self
                    .entity_properties
                    .entity()
                    .map(|e| e.id)
                    .or_else(|| self.selected_entity.as_ref().map(|e| e.id));
                if let Some(assigned) =
                    play_state_assignment(event_entity, props_entity, playing, name)
                {
                    self.entity_properties.playing_animation_name = assigned;
                }
            }
            "play_character_view_changed" => {
                self.play_view = PlayView::from_event(event);
            }
            "background_loaded" => {
                self.background_path = event
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
            "project_loaded_3d" => {
                if let Some(world) = event.get("world") {
                    self.world.apply_loaded_world(world);
                }
                self.sync_ui_menus();
                // Carga de proyecto: el motor resetea la escena y sale de
                // la edición HUD; el espejo cae con el resto del estado.
                self.hud_editor.engine_edit_active = false;
                self.selected_entity = None;
                self.play_view = None;
                self.pending_properties = None;
                self.reset_retarget_transients();
            }
            "editor_scene_switched" | "project_loaded_2d" | "project_load_3d_complete" => {
                // Cambio de escena/carga: fuera de la edición HUD del motor.
                self.hud_editor.engine_edit_active = false;
                self.selected_entity = None;
                self.play_view = None;
                self.pending_properties = None;
                self.entity_properties.animation_send = None;
                self.reset_retarget_transients();
            }
            "preview_playing_changed" => {
                let playing = event
                    .get("playing")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if self.preview_playing && !playing {
                    self.log_validation_summary();
                }
                if playing {
                    // Al entrar en play el motor sale de la edición HUD
                    // (`SetPreviewPlaying` apaga `player_ui_edit_active`):
                    // el espejo cae para que al volver mande la navegación.
                    self.hud_editor.engine_edit_active = false;
                }
                self.preview_playing = playing;
            }
            "snap_hint_changed" => {
                self.snap_hint_visible = event
                    .get("visible")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            }
            "debug_metrics" => {
                self.metrics = Some(DebugMetrics::from_event(event));
            }
            "tool_cancelled" | "collider_created" | "execution_area_created" => {
                self.left_sidebar.active_tool = None;
                self.placement_hint = None;
            }
            "player_ui_element_right_clicked" => {
                // Clic derecho sobre un elemento HUD en edición: abre su
                // mini-modal (la misma del flujo de alta). Sin cambiar la
                // selección del motor; si ya había otra mini, cambia a esta.
                let kind = hud_element_kind(event.get("element_kind").and_then(Value::as_str));
                if let (Some(kind), Some(id)) = (
                    kind,
                    event.get("id").and_then(Value::as_u64).map(|v| v as u32),
                ) {
                    // La mini convive con la grande abierta: no se cierra
                    // ninguna de las dos; la mini cambia a este elemento.
                    self.hud_editor.mini_element = Some((kind, id));
                    self.hud_editor.open_cards.insert((kind, id));
                }
            }
            "player_ui_element_selected" => {
                // Clic izquierdo: la selección única del motor cambió a otro
                // elemento. La mini se ABRE solo con clic derecho (o alta),
                // pero si ya está abierta su contenido sigue al elemento con
                // foco: cambia el objetivo sin cerrar/reabrir la ventana y
                // sin tocar la grande (un cambio de foco nunca la cierra).
                // Sin mini abierta este evento no abre nada. Deseleccionar
                // (clic en vacío) no emite evento: la mini conserva el
                // último elemento, igual que un clic derecho en vacío.
                if self.hud_editor.mini_element.is_some() {
                    let kind = hud_element_kind(event.get("element_kind").and_then(Value::as_str));
                    if let (Some(kind), Some(id)) = (
                        kind,
                        event.get("id").and_then(Value::as_u64).map(|v| v as u32),
                    ) {
                        self.hud_editor.mini_element = Some((kind, id));
                        self.hud_editor.open_cards.insert((kind, id));
                    }
                }
            }
            "player_ui_object_added" | "player_ui_object_draw_ended" => {
                // Dibujo de objeto HUD terminado (cerrado o cancelado con
                // Esc/toggle): el hint contextual vuelve a navegación.
                self.hud_editor.object_draw_active = false;
                self.placement_hint = None;
            }
            "quick_build_ghost_ready" => {
                self.placement_hint = Some(placement_hint_text(self.cli.locale).to_string());
            }
            "particle_emitter_placed" => {
                let number =
                    |key: &str| event.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let position = [number("x"), number("y"), number("z")];
                let ground_y = number("ground_y");
                let Some(mut draft) = self.right_sidebar.particles.pending_placement.take() else {
                    return;
                };
                draft.set_position(position);
                draft.set_ground_y(ground_y);
                // El click del ghost CREA el elemento (comando al motor + fila
                // del sidebar) y DESPUÉS abre su modal de propiedades, donde
                // «Aplicar» hace upsert sin cerrar la ventana.
                let command = self.right_sidebar.particles.emitter_command(&draft);
                self.send_engine(command);
                let emitters = &mut self.right_sidebar.particles.emitters;
                match emitters.iter_mut().find(|existing| existing.id == draft.id) {
                    Some(existing) => *existing = draft.clone(),
                    None => emitters.push(draft.clone()),
                }
                self.right_sidebar.particles.awaiting_config = false;
                draft.pin_inapplicable_fields();
                self.right_sidebar.particles.modal = Some(draft);
                self.right_sidebar.particles.modal_is_new = false;
                self.right_sidebar.particles.modal_configure = true;
                self.push_log(
                    format!(
                        "[Partículas] Elemento colocado en ({:.2}, {:.2}, {:.2}). Ajusta sus propiedades y pulsa Aplicar",
                        position[0], position[1], position[2]
                    ),
                    false,
                );
            }
            "emitter_picked" => {
                // Click sobre un emisor en el viewport: abrir el inspector de
                // propiedades de siempre con su pestaña exclusiva de partículas.
                let Some(id) = event.get("id").and_then(Value::as_u64) else {
                    return;
                };
                let Some(row) = self
                    .right_sidebar
                    .particles
                    .emitters
                    .iter()
                    .find(|existing| existing.id == id)
                    .cloned()
                else {
                    return;
                };
                let props = &mut self.entity_properties;
                props.name_draft = format!("Particle {id}");
                props.entity = None;
                props.multi_ids.clear();
                props.is_from_blueprint = false;
                props.is_collider = false;
                props.is_execution_area = false;
                props.is_player = false;
                props.is_projectile = false;
                props.particle_draft = Some(row);
                props.active_tab = crate::editor::entity_properties::PropTab::Particles;
                props.open = true;
                self.push_log(
                    "[Partículas] Propiedades del emisor abiertas".to_string(),
                    false,
                );
            }
            "player_ui_active_screen_changed" => {
                let screen_id = event
                    .get("screen_id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                // El motor confirma el cambio de pantalla activa (acción
                // del editor o script Rhai): el catálogo del editor la
                // espeja y la caché de elementos se repide para la nueva
                // activa, o los subs «Life»/«Belt» quedan listando la
                // pantalla anterior (mismatch permanente).
                for screen in &mut self.ui_screens.player {
                    screen.active = screen_id.as_deref() == Some(screen.id.as_str());
                }
                self.left_sidebar.active_ui_screen = screen_id;
                self.request_active_hud_elements_list();
            }
            _ => {}
        }

        // Al cargar el proyecto (arranque de plantilla o `.save` ya
        // cargado, con sus defaults garantizados por el motor) o al
        // cambiar de escena, los subs «Life»/«Belt» deben listar la
        // pantalla activa sin editarla. Tras el match: sus brazos apagan
        // el espejo de edición HUD, y el probe debe verlo ya apagado.
        if matches!(
            name,
            "ready"
                | "project_loaded_3d"
                | "project_loaded_2d"
                | "project_load_3d_complete"
                | "editor_scene_switched"
        ) {
            self.request_active_hud_elements_list();
        }
    }

    /// Pide al motor un snapshot para sincronizar los ajustes de mundo.
    pub fn request_world_sync(&mut self) {
        if self.status != EditorStatus::Ready || self.world_sync_pending || self.saving {
            return;
        }
        self.world_sync_pending = true;
        self.send_engine(serde_json::json!({ "cmd": "export_save_snapshot" }));
    }

    /// Pide al motor las listas de recursos del proyecto.
    pub fn request_asset_sync(&mut self) {
        if self.status != EditorStatus::Ready {
            return;
        }
        for command in AssetLists::request_commands(self.cli.context.is_3d()) {
            self.send_engine(command);
        }
    }

    /// Aplica `scene.world` de un `save_snapshot_ready`.
    pub fn apply_world_snapshot(&mut self, scene: &Value) {
        self.world.apply_snapshot(scene);
        // Partículas (F5): el dropdown del sidebar se sincroniza con el estado real
        // del motor (clima + emisores de escena).
        if let Some(particles) = scene.get("world").and_then(|world| world.get("particles")) {
            self.right_sidebar.particles.apply_snapshot(particles);
        }
        self.background_path = scene
            .get("background_path")
            .and_then(Value::as_str)
            .map(str::to_string);
        let is_3d = self.cli.context.is_3d();
        self.player_controls = scene
            .get("player")
            .filter(|player| player.is_object())
            .and_then(|player| control_summary(player, is_3d));
        // Espeja las entidades del snapshot en la escena activa del estado
        // del proyecto: es la fuente que bloquea borrar assets en uso.
        let active_scene_id = if self.scenes.active_scene_id != 0 {
            Some(self.scenes.active_scene_id)
        } else {
            self.project_state.active_scene_id
        };
        if let Some(active_id) = active_scene_id {
            let entities = scene.get("entities").and_then(Value::as_array).cloned();
            let player = scene
                .get("player")
                .filter(|player| !player.is_null())
                .cloned();
            if entities.is_some() || player.is_some() {
                let known = self
                    .project_state
                    .scenes
                    .iter()
                    .any(|tab| tab.get("id").and_then(Value::as_u64) == Some(active_id));
                if !known {
                    self.project_state
                        .scenes
                        .push(json!({ "id": active_id, "name": format!("Scene-{active_id:02}") }));
                }
                if let Some(tab) = self
                    .project_state
                    .scenes
                    .iter_mut()
                    .find(|tab| tab.get("id").and_then(Value::as_u64) == Some(active_id))
                {
                    if let (Some(entities), Some(obj)) = (entities, tab.as_object_mut()) {
                        obj.insert("entities".into(), Value::Array(entities));
                    }
                    if let (Some(player), Some(obj)) = (player, tab.as_object_mut()) {
                        obj.insert("player".into(), player);
                    }
                }
            }
        }
        self.prune_orphan_entity_meta();
        self.world_sync_pending = false;
        log::info!(
            "[editor] mundo sincronizado (gravedad {:.2}, radio {:.1}, rejilla {}, tier sombras {:?})",
            self.world.gravity,
            self.world.world_radius,
            self.world.grid_visible,
            self.world.shadow_tier
        );
    }

    /// Drops editor metadata for an entity removed from the engine so a
    /// reused `EntityId` never inherits retarget/scripts/animations from the
    /// deleted entity.
    pub(crate) fn remove_entity_editor_state(&mut self, id: u64) {
        let key = id.to_string();
        if let Some(meta) = self.project_state.entity_meta.remove(&key) {
            self.removed_entity_meta.insert(id, meta);
        }
        self.pending_retarget_removals
            .retain(|pending| pending.target_id != id);
        if self
            .selected_entity
            .as_ref()
            .is_some_and(|entity| entity.id == id)
        {
            self.selected_entity = None;
            self.pending_properties = None;
        }
        if self
            .entity_properties
            .entity()
            .is_some_and(|entity| entity.id == id)
        {
            self.entity_properties.entity = None;
            self.entity_properties.confirm = None;
            self.entity_properties.animation_send = None;
            self.entity_properties.convert_blueprint = None;
            self.entity_properties.model_picker = None;
            self.entity_properties.open = false;
        }
        if self
            .entity_properties
            .convert_blueprint
            .as_ref()
            .is_some_and(|draft| draft.entity_id == id)
        {
            self.entity_properties.convert_blueprint = None;
        }
        let send_references_entity = self.entity_properties.animation_send.as_ref().is_some_and(
            |draft| {
                draft.source_entity_id == id
                    || matches!(
                        &draft.phase,
                        crate::editor::entity_properties::AnimationSendPhase::Confirm {
                            target
                        }
                            | crate::editor::entity_properties::AnimationSendPhase::AwaitingResult {
                                target
                            } if target.entity_id == id
                    )
            },
        );
        if send_references_entity {
            self.entity_properties.animation_send = None;
            self.entity_properties.open = true;
        }
    }

    /// Clears transient retarget UI state when the engine resets the scene
    /// (project load / scene switch / stop).
    pub(crate) fn reset_retarget_transients(&mut self) {
        self.pending_retarget_removals.clear();
        self.removed_entity_meta.clear();
        self.entity_properties.animation_send = None;
        self.entity_properties.convert_blueprint = None;
        self.entity_properties.model_picker = None;
        self.entity_properties.reopen_after_model_picker = false;
        self.entity_properties.confirm = None;
    }

    /// Removes `entity_meta` entries whose entity is not present in any known
    /// scene tab after a world snapshot (stale ids from deleted entities or
    /// previous scenes).
    fn prune_orphan_entity_meta(&mut self) {
        if self.project_state.scenes.is_empty() {
            return;
        }
        let mut known: std::collections::HashSet<u64> = std::collections::HashSet::new();
        for scene in &self.project_state.scenes {
            if let Some(entities) = scene.get("entities").and_then(Value::as_array) {
                for entity in entities {
                    if let Some(id) = entity.get("id").and_then(Value::as_u64) {
                        known.insert(id);
                    }
                }
            }
            if let Some(player) = scene.get("player") {
                match player {
                    Value::Array(list) => {
                        for entity in list {
                            if let Some(id) = entity.get("id").and_then(Value::as_u64) {
                                known.insert(id);
                            }
                        }
                    }
                    Value::Object(_) => {
                        if let Some(id) = player.get("id").and_then(Value::as_u64) {
                            known.insert(id);
                        }
                    }
                    _ => {}
                }
            }
        }
        if known.is_empty() {
            return;
        }
        self.project_state
            .entity_meta
            .retain(|key, _| key.parse::<u64>().is_ok_and(|id| known.contains(&id)));
    }

    /// Aplica un comando de React para no desincronizar la barra derecha.
    pub fn apply_engine_command(&mut self, command: &Value) {
        self.world.apply_command(command);
    }
}

/// Pide al motor el estado real de reproducción de una entidad (su respuesta
/// llega como evento `entity_animation_play_state`).
fn send_animation_play_state_query(app: &EditorApp, entity_id: u64) {
    app.send_engine(json!({
        "cmd": "query_entity_animation_play_state",
        "entity_id": entity_id,
    }));
}

/// `true` when an `animation_retarget_result` belongs to the currently open
/// send draft. Matching target, clip AND source prevents a late result from a
/// previous send from closing or failing a newer draft.
pub(crate) fn animation_send_draft_matches(
    draft: &crate::editor::entity_properties::AnimationSendDraft,
    target_id: Option<u64>,
    source_model_id: &str,
    clip_name: &str,
    models: &[crate::editor::assets::AssetEntry],
) -> bool {
    use crate::editor::entity_properties::AnimationSendPhase;
    let Some(target_id) = target_id else {
        return false;
    };
    let draft_target = match &draft.phase {
        AnimationSendPhase::Confirm { target } | AnimationSendPhase::AwaitingResult { target } => {
            Some(target.entity_id)
        }
        _ => None,
    };
    if draft_target != Some(target_id) {
        return false;
    }
    let draft_clip = draft.clip_name.trim();
    let event_clip = clip_name.trim();
    if !draft_clip.is_empty() && event_clip != draft_clip {
        return false;
    }
    let draft_source = draft.source_model_id.trim();
    draft_source.is_empty()
        || source_model_id.trim().is_empty()
        || crate::editor::retarget::same_model_reference(models, draft_source, source_model_id)
}

/// Asignación de `playing_animation_name` desde un evento de estado del
/// motor: `Some(valor)` solo si el evento es de la entidad del inspector
/// (`None` = no tocar el estado, p. ej. otra entidad).
fn play_state_assignment(
    event_entity_id: u64,
    props_entity_id: Option<u64>,
    playing: bool,
    name: Option<&str>,
) -> Option<Option<String>> {
    if props_entity_id != Some(event_entity_id) {
        return None;
    }
    Some(if playing {
        name.filter(|n| !n.is_empty()).map(str::to_string)
    } else {
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::ui::sidebar_right::particles::EmitterRow;

    #[test]
    fn play_state_assignment_only_applies_to_the_props_entity() {
        // Misma entidad reproduciendo: STOP visible con ese nombre.
        assert_eq!(
            play_state_assignment(7, Some(7), true, Some("Walk")),
            Some(Some("Walk".to_string()))
        );
        // Misma entidad parada: sin stop.
        assert_eq!(play_state_assignment(7, Some(7), false, None), Some(None));
        // Otra entidad: no tocar (su preview no hereda este inspector).
        assert_eq!(play_state_assignment(9, Some(7), true, Some("Run")), None);
        // Sin entidad en el inspector: no tocar.
        assert_eq!(play_state_assignment(7, None, true, Some("Walk")), None);
        // Nombre vacío en reproducción: sin stop fantasma.
        assert_eq!(
            play_state_assignment(7, Some(7), true, Some("")),
            Some(None)
        );
    }

    #[test]
    fn locale_changed_updates_project_language_without_inventing_editor_translations() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());

        app.handle_engine_event(&json!({
            "event": "locale_changed",
            "activeLanguage": "es-MX",
            "formattingLocale": "es-MX",
            "epoch": 1,
        }));
        assert_eq!(app.project_state.i18n.default_language.to_string(), "es-MX");
        assert_eq!(app.cli.locale, crate::editor::cli::Locale::parse("es"));

        app.handle_engine_event(&json!({
            "event": "locale_changed",
            "activeLanguage": "ar",
            "formattingLocale": "ar-EG",
            "epoch": 2,
        }));
        assert_eq!(app.project_state.i18n.default_language.to_string(), "ar");
        assert_eq!(app.cli.locale, crate::editor::cli::Locale::parse("es"));

        app.handle_engine_event(&json!({
            "event": "locale_changed",
            "activeLanguage": "en-US",
            "formattingLocale": "en-US",
            "epoch": 3,
        }));
        assert_eq!(app.project_state.i18n.default_language.to_string(), "en-US");
        assert_eq!(app.cli.locale, crate::editor::cli::Locale::parse("en"));
    }

    #[test]
    fn right_click_on_hud_element_opens_its_mini_modal() {
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.open = true;

        app.handle_engine_event(&json!({
            "event": "player_ui_element_right_clicked",
            "element_kind": "button",
            "id": 7,
        }));

        assert_eq!(
            app.hud_editor.mini_element,
            Some((crate::editor::hud_editor::HudElementKind::Button, 7))
        );
        assert!(
            app.hud_editor
                .open_cards
                .contains(&(crate::editor::hud_editor::HudElementKind::Button, 7))
        );
        // Con la modal grande abierta, la mini abre conviviendo: la grande
        // NO se cierra (slots independientes).
        assert!(app.hud_editor.open);

        // Otro elemento: la mini cambia a ese.
        app.handle_engine_event(&json!({
            "event": "player_ui_element_right_clicked",
            "element_kind": "range",
            "id": 3,
        }));
        assert_eq!(
            app.hud_editor.mini_element,
            Some((crate::editor::hud_editor::HudElementKind::Range, 3))
        );

        // Barra de vida: abre su mini-modal como el resto de tipos.
        app.handle_engine_event(&json!({
            "event": "player_ui_element_right_clicked",
            "element_kind": "life_bar",
            "id": 4,
        }));
        assert_eq!(
            app.hud_editor.mini_element,
            Some((crate::editor::hud_editor::HudElementKind::LifeBar, 4))
        );

        // Tipo desconocido: sin cambios.
        app.handle_engine_event(&json!({
            "event": "player_ui_element_right_clicked",
            "element_kind": "nope",
            "id": 1,
        }));
        assert_eq!(
            app.hud_editor.mini_element,
            Some((crate::editor::hud_editor::HudElementKind::LifeBar, 4))
        );
    }

    #[test]
    fn left_click_selection_only_retargets_an_open_mini_modal() {
        let mut app = EditorApp::new(Cli::default());
        app.hud_editor.open = true;

        // Sin mini abierta: el foco por clic izquierdo NO la abre (la
        // apertura sigue siendo el clic derecho) y la grande no se toca.
        app.handle_engine_event(&json!({
            "event": "player_ui_element_selected",
            "element_kind": "button",
            "id": 7,
        }));
        assert_eq!(app.hud_editor.mini_element, None);
        assert!(app.hud_editor.open);

        // Mini abierta por clic derecho: el clic izquierdo en otro elemento
        // cambia su contenido en vivo, sin cerrar ni reabrir la grande.
        app.hud_editor.mini_element = Some((crate::editor::hud_editor::HudElementKind::Button, 7));
        app.handle_engine_event(&json!({
            "event": "player_ui_element_selected",
            "element_kind": "range",
            "id": 3,
        }));
        assert_eq!(
            app.hud_editor.mini_element,
            Some((crate::editor::hud_editor::HudElementKind::Range, 3))
        );
        assert!(app.hud_editor.open);

        // Tipo desconocido: sin cambios.
        app.handle_engine_event(&json!({
            "event": "player_ui_element_selected",
            "element_kind": "nope",
            "id": 1,
        }));
        assert_eq!(
            app.hud_editor.mini_element,
            Some((crate::editor::hud_editor::HudElementKind::Range, 3))
        );
    }

    #[test]
    fn project_load_probes_hud_list_without_entering_edit() {
        let mut app = EditorApp::new(Cli::default());
        let active_id = app
            .ui_screens
            .player
            .iter()
            .find(|screen| screen.active)
            .expect("la app siembra una pantalla HUD activa")
            .id
            .clone();

        app.handle_engine_event(&json!({ "event": "project_loaded_2d" }));

        // Probe: entrar/salir del modo edición en la misma cola, sin
        // abrir el editor HUD ni marcar su espejo.
        let pending = app.pending_engine.borrow();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0]["cmd"], "set_player_ui_edit_mode");
        assert_eq!(pending[0]["active"], true);
        assert_eq!(pending[0]["scope"], "player");
        assert_eq!(pending[0]["screen_id"], active_id);
        assert_eq!(pending[1]["cmd"], "set_player_ui_edit_mode");
        assert_eq!(pending[1]["active"], false);
        drop(pending);
        assert!(!app.hud_editor.open);
        assert!(!app.hud_editor.engine_edit_active);

        // La respuesta del motor (defaults de LifeBar + cinturón) pobla la
        // caché que leen los subs, sin edición activa del editor.
        app.handle_engine_event(&json!({
            "event": "player_ui_text_boxes_list",
            "scope": "player",
            "screen_id": active_id,
            "buttons": [{
                "id": 20,
                "key": "belt_1",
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
            }],
            "life_bars": [{
                "id": 12,
                "key": "life_bar",
                "fill_color": [0.2, 0.8, 0.2, 1.0],
                "round": 4.0,
                "background_color": [0.1, 0.1, 0.1, 0.9],
                "transparency_background": 1.0,
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "transparency_text": 1.0,
                "border_color": [0.5, 0.5, 0.5, 1.0],
                "border_weight": 1.0,
                "font_size": 20.0,
                "max_health": 100.0,
                "current_health": 100.0,
                "transparency_fill": 1.0,
                "z_index": 0,
                "locked": false
            }],
        }));
        assert_eq!(app.hud_elements.scope, "player");
        assert_eq!(app.hud_elements.screen_id, active_id);
        assert!(
            app.hud_elements
                .items
                .iter()
                .any(|e| e.kind == crate::editor::hud_editor::HudElementKind::LifeBar)
        );
        assert!(app.hud_elements.items.iter().any(|e| e.kind
            == crate::editor::hud_editor::HudElementKind::Button
            && e.key == "belt_1"));
        assert!(!app.hud_editor.open);
    }

    #[test]
    fn hud_probe_skips_while_editing_playing_or_without_active_screen() {
        let mut app = EditorApp::new(Cli::default());

        // Edición HUD en curso: el probe la cerraría; manda `begin_edit`.
        // (`ready` sí encola su `sync_ui_menus`, pero ningún probe.)
        app.hud_editor.engine_edit_active = true;
        app.handle_engine_event(&json!({ "event": "ready" }));
        assert!(
            app.pending_engine
                .borrow()
                .iter()
                .all(|cmd| cmd["cmd"] != "set_player_ui_edit_mode")
        );
        app.pending_engine.borrow_mut().clear();
        app.hud_editor.engine_edit_active = false;

        // En play tampoco se pide la lista de edición.
        app.preview_playing = true;
        app.handle_engine_event(&json!({ "event": "project_loaded_2d" }));
        assert!(app.pending_engine.borrow().is_empty());
        app.preview_playing = false;

        // Sin pantalla HUD activa no hay lista que poblar.
        for screen in &mut app.ui_screens.player {
            screen.active = false;
        }
        app.handle_engine_event(&json!({ "event": "project_loaded_2d" }));
        assert!(app.pending_engine.borrow().is_empty());
    }

    #[test]
    fn project_load_probes_after_the_edit_mirror_resets() {
        let mut app = EditorApp::new(Cli::default());
        let active_id = app
            .ui_screens
            .player
            .iter()
            .find(|screen| screen.active)
            .expect("la app siembra una pantalla HUD activa")
            .id
            .clone();

        // Editando HUD al llegar la carga: el brazo apaga el espejo y el
        // probe posterior al match sí pide la lista de la activa.
        app.hud_editor.engine_edit_active = true;
        app.handle_engine_event(&json!({ "event": "project_loaded_3d" }));

        assert!(!app.hud_editor.engine_edit_active);
        let pending = app.pending_engine.borrow();
        assert!(
            pending.iter().any(|cmd| {
                cmd["cmd"] == "set_player_ui_edit_mode"
                    && cmd["active"] == true
                    && cmd["screen_id"] == active_id
            }),
            "pending: {pending:?}"
        );
    }

    #[test]
    fn active_screen_changed_reprobes_the_new_active_screen() {
        let mut app = EditorApp::new(Cli::default());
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

        app.handle_engine_event(&json!({
            "event": "player_ui_active_screen_changed",
            "screen_id": "hud-2",
        }));

        // Catálogo espejado y probe entrar/salir para la nueva activa:
        // sin él, la caché sigue con la pantalla anterior y los subs
        // «Life»/«Belt» dejan de listar.
        assert!(
            app.ui_screens
                .player
                .iter()
                .find(|screen| screen.id == "hud-2")
                .expect("pantalla 2")
                .active
        );
        let pending = app.pending_engine.borrow();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0]["cmd"], "set_player_ui_edit_mode");
        assert_eq!(pending[0]["active"], true);
        assert_eq!(pending[0]["screen_id"], "hud-2");
        assert_eq!(pending[1]["active"], false);
    }

    #[test]
    fn menu_list_emission_keeps_active_player_belt_and_life_cached() {
        let mut app = EditorApp::new(Cli::default());
        let active_id = app
            .ui_screens
            .player
            .iter()
            .find(|screen| screen.active)
            .expect("la app siembra una pantalla HUD activa")
            .id
            .clone();
        let menu_list = |app: &mut EditorApp| {
            app.handle_engine_event(&json!({
                "event": "player_ui_text_boxes_list",
                "scope": "menu",
                "screen_id": "menu-main",
                "buttons": [{
                    "id": 30,
                    "key": "menu_btn",
                    "text": {"kind": "literal", "value": "Menu"},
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
                }],
            }));
        };

        // Solo lista de menú: la activa aún no tiene slot (caption honesto).
        menu_list(&mut app);
        assert_eq!(app.hud_elements.scope, "menu");
        assert!(crate::editor::hud_editor::active_player_hud_elements(&app).is_none());

        // Lista de la Player activa con cinturón + barra de vida.
        app.handle_engine_event(&json!({
            "event": "player_ui_text_boxes_list",
            "scope": "player",
            "screen_id": active_id,
            "buttons": [{
                "id": 20,
                "key": "belt_1",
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
            }],
            "life_bars": [{
                "id": 12,
                "key": "life_bar",
                "fill_color": [0.2, 0.8, 0.2, 1.0],
                "round": 4.0,
                "background_color": [0.1, 0.1, 0.1, 0.9],
                "transparency_background": 1.0,
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "transparency_text": 1.0,
                "border_color": [0.5, 0.5, 0.5, 1.0],
                "border_weight": 1.0,
                "font_size": 20.0,
                "max_health": 100.0,
                "current_health": 100.0,
                "transparency_fill": 1.0,
                "z_index": 0,
                "locked": false
            }],
        }));

        // Editar el menú emite SU lista y sobrescribe la última emisión…
        menu_list(&mut app);
        assert_eq!(app.hud_elements.scope, "menu");
        assert_eq!(app.hud_elements.screen_id, "menu-main");

        // …pero el slot de la Player activa sigue listando cinturón y vida.
        let resolved = crate::editor::hud_editor::active_player_hud_elements(&app)
            .expect("el menú en edición no expulsa la lista de la activa");
        assert_eq!(resolved.screen_id, active_id);
        assert!(resolved.items.iter().any(|e| e.kind
            == crate::editor::hud_editor::HudElementKind::Button
            && e.key == "belt_1"));
        assert!(resolved.items.iter().any(|e| {
            e.kind == crate::editor::hud_editor::HudElementKind::LifeBar && e.id == 12
        }));
    }

    #[test]
    fn active_screen_switch_resolves_the_new_screens_cached_list() {
        let mut app = EditorApp::new(Cli::default());
        let first_id = app
            .ui_screens
            .player
            .iter()
            .find(|screen| screen.active)
            .expect("la app siembra una pantalla HUD activa")
            .id
            .clone();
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
        let life_list = |app: &mut EditorApp, screen_id: &str, id: u32| {
            app.handle_engine_event(&json!({
                "event": "player_ui_text_boxes_list",
                "scope": "player",
                "screen_id": screen_id,
                "life_bars": [{
                    "id": id,
                    "key": "life_bar",
                    "fill_color": [0.2, 0.8, 0.2, 1.0],
                    "round": 4.0,
                    "background_color": [0.1, 0.1, 0.1, 0.9],
                    "transparency_background": 1.0,
                    "text_color": [1.0, 1.0, 1.0, 1.0],
                    "transparency_text": 1.0,
                    "border_color": [0.5, 0.5, 0.5, 1.0],
                    "border_weight": 1.0,
                    "font_size": 20.0,
                    "max_health": 100.0,
                    "current_health": 100.0,
                    "transparency_fill": 1.0,
                    "z_index": 0,
                    "locked": false
                }],
            }));
        };
        life_list(&mut app, &first_id, 12);
        life_list(&mut app, "hud-2", 99);

        // Con hud-2 aún inactiva, la resolución sigue siendo la primera.
        let resolved = crate::editor::hud_editor::active_player_hud_elements(&app)
            .expect("lista de la primera pantalla activa");
        assert_eq!(resolved.screen_id, first_id);

        // El motor confirma el cambio de activa: resuelve la SEGUNDA
        // pantalla desde su slot (antes de que llegue el probe).
        app.handle_engine_event(&json!({
            "event": "player_ui_active_screen_changed",
            "screen_id": "hud-2",
        }));
        let resolved = crate::editor::hud_editor::active_player_hud_elements(&app)
            .expect("lista cacheada de la nueva activa");
        assert_eq!(resolved.screen_id, "hud-2");
        assert!(resolved.items.iter().any(|e| {
            e.kind == crate::editor::hud_editor::HudElementKind::LifeBar && e.id == 99
        }));
        assert!(!resolved.items.iter().any(|e| {
            e.kind == crate::editor::hud_editor::HudElementKind::LifeBar && e.id == 12
        }));

        // Volver a la primera restaura SU slot, sin emisión nueva.
        app.handle_engine_event(&json!({
            "event": "player_ui_active_screen_changed",
            "screen_id": first_id,
        }));
        let resolved = crate::editor::hud_editor::active_player_hud_elements(&app)
            .expect("slot de la primera pantalla conservado");
        assert_eq!(resolved.screen_id, first_id);
        assert!(resolved.items.iter().any(|e| {
            e.kind == crate::editor::hud_editor::HudElementKind::LifeBar && e.id == 12
        }));
    }

    #[test]
    fn placement_hint_follows_the_ghost_lifecycle() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        assert!(app.placement_hint.is_none());

        app.handle_engine_event(&json!({
            "event": "quick_build_ghost_ready",
            "path": "model_hero",
            "name": "Hero",
        }));
        assert!(app.placement_hint.is_some());

        app.handle_engine_event(&json!({ "event": "tool_cancelled" }));
        assert!(app.placement_hint.is_none());
    }

    #[test]
    fn debug_metrics_parse_water_counters_when_present_and_default_to_zero() {
        let metrics = DebugMetrics::from_event(&json!({
            "event": "debug_metrics",
            "fps": 60.0,
            "frame_time_ms": 16.6,
            "draw_calls": 7,
            "physics_bodies": 2,
            "cpu_percent": 1.0,
            "water_cells": 12,
            "water_steps": 34,
            "water_mesh_vertices": 56,
            "water_mesh_indices": 78,
        }));
        assert_eq!(metrics.water_cells, 12);
        assert_eq!(metrics.water_steps, 34);
        assert_eq!(metrics.water_mesh_vertices, 56);
        assert_eq!(metrics.water_mesh_indices, 78);

        // Sin agua (2D o sin sistema): todo a cero, el overlay no pinta la fila.
        let dry = DebugMetrics::from_event(&json!({
            "event": "debug_metrics",
            "fps": 60.0,
            "frame_time_ms": 16.6,
            "draw_calls": 7,
            "physics_bodies": 2,
            "cpu_percent": 1.0,
        }));
        assert_eq!(dry.water_cells, 0);
        assert_eq!(dry.water_steps, 0);
        assert_eq!(dry.water_mesh_vertices, 0);
        assert_eq!(dry.water_mesh_indices, 0);
    }

    #[test]
    fn placed_after_select_only_creates_the_element_then_opens_properties() {
        // Flujo corregido (alta nueva en 3D): el click del ghost CREA el elemento
        // (comando + fila) y DESPUÉS abre la modal de propiedades.
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.right_sidebar.particles.pending_placement = Some(EmitterRow::new_draft("fire"));
        app.right_sidebar.particles.awaiting_config = true;

        app.handle_engine_event(&json!({
            "event": "particle_emitter_placed",
            "x": 1.0,
            "y": 0.5,
            "z": 2.0,
            "ground_y": 1.25,
        }));

        assert!(app.right_sidebar.particles.pending_placement.is_none());
        assert!(!app.right_sidebar.particles.awaiting_config);
        let modal = app
            .right_sidebar
            .particles
            .modal
            .as_ref()
            .expect("la modal de configuración debe abrirse");
        assert!(!app.right_sidebar.particles.modal_is_new);
        assert!(app.right_sidebar.particles.modal_configure);
        // La posición del ghost ya está en el borrador.
        assert_eq!(modal.position[0].parsed(), Some(1.0));
        assert_eq!(modal.position[1].parsed(), Some(0.5));
        assert_eq!(modal.position[2].parsed(), Some(2.0));
        // El suelo lo detectó el ghost: viaja en el borrador y en el comando.
        assert_eq!(modal.ground_y.parsed(), Some(1.25));
        assert_eq!(
            app.pending_engine.borrow()[0]["ground_y"].as_f64(),
            Some(1.25)
        );
        // El elemento ya existe en el motor y en la lista; la modal es solo
        // para ajustar sus propiedades con «Aplicar».
        assert_eq!(app.right_sidebar.particles.emitters.len(), 1);
        assert_eq!(app.pending_engine.borrow().len(), 1);
    }

    #[test]
    fn placed_without_awaiting_config_creates_the_emitter_immediately() {
        // Re-colocación de un emisor existente (edición en 3D): conserva el
        // comportamiento directo — aplica al motor y actualiza la fila.
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        let mut draft = EmitterRow::new_draft("smoke");
        draft.id = 7;
        app.right_sidebar.particles.pending_placement = Some(draft);
        app.right_sidebar.particles.awaiting_config = false;

        app.handle_engine_event(&json!({
            "event": "particle_emitter_placed",
            "x": -1.0,
            "y": 0.2,
            "z": 3.0,
        }));

        // Igual que en el alta nueva: colocar crea y abre las propiedades.
        assert!(app.right_sidebar.particles.modal.is_some());
        assert_eq!(app.right_sidebar.particles.emitters.len(), 1);
        assert_eq!(app.right_sidebar.particles.emitters[0].id, 7);
        assert_eq!(
            app.right_sidebar.particles.emitters[0].position[0].parsed(),
            Some(-1.0)
        );
        assert_eq!(app.pending_engine.borrow().len(), 1);
    }

    #[test]
    fn emitter_picked_opens_the_emitter_properties() {
        // Click sobre un emisor en el viewport: abre sus propiedades sin
        // buscarlo en la lista; un id desconocido no abre nada.
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        let mut row = EmitterRow::new_draft("water");
        row.id = 42;
        app.right_sidebar.particles.emitters.push(row.clone());

        app.handle_engine_event(&json!({ "event": "emitter_picked", "id": 42 }));
        let draft = app
            .entity_properties
            .particle_draft
            .as_ref()
            .expect("el inspector debe abrirse con el emisor picado");
        assert_eq!(draft.id, 42);
        assert!(app.entity_properties.open);
        assert_eq!(
            app.entity_properties.active_tab,
            crate::editor::entity_properties::PropTab::Particles
        );

        app.entity_properties.particle_draft = None;
        app.handle_engine_event(&json!({ "event": "emitter_picked", "id": 999 }));
        assert!(app.entity_properties.particle_draft.is_none());
    }

    fn send_draft(
        source_model_id: &str,
        clip_name: &str,
    ) -> crate::editor::entity_properties::AnimationSendDraft {
        use crate::editor::entity_properties::{
            AnimationSendDraft, AnimationSendPhase, AnimationSendTarget,
        };
        AnimationSendDraft {
            source_entity_id: 1,
            source_model_id: source_model_id.to_string(),
            clip_name: clip_name.to_string(),
            clip_root_motion: false,
            phase: AnimationSendPhase::AwaitingResult {
                target: AnimationSendTarget {
                    entity_id: 7,
                    entity_name: "Dest".to_string(),
                    model_name: "DestModel".to_string(),
                    model_id: Some("model_dest".to_string()),
                },
            },
        }
    }

    #[test]
    fn entity_restored_after_undo_recovers_meta_and_retarget_state() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        let mut meta = json!({
            "name": "Target",
            "scripts": [{ "path": "run.rhai" }],
            "retarget_source_model_id": "model_hero",
            "retarget_clip": "wave",
            "retarget_clips": [
                { "clip": "wave", "source_model_id": "model_hero" }
            ],
        });
        crate::editor::retarget::record_send(&mut meta, "model_other", "jump");
        app.project_state.entity_meta.insert("42".to_string(), meta);

        // Delete clears entity_meta (reused ids never inherit retarget)...
        app.handle_engine_event(&json!({
            "event": "entity_removed",
            "id": 42,
            "kind": "model"
        }));
        assert!(app.project_state.entity_meta_for(42).is_none());

        // ...and undo restores the archived meta + the engine retarget state.
        app.handle_engine_event(&json!({
            "event": "entity_restored",
            "target_id": 42,
            "retarget_source_model_id": "model_other",
            "retarget_clip": "jump",
            "retarget_clips": [
                { "clip": "wave", "source_model_id": "model_hero" },
                { "clip": "jump", "source_model_id": "model_other" }
            ]
        }));
        let restored = app
            .project_state
            .entity_meta_for(42)
            .expect("meta restaurada");
        assert_eq!(restored["name"], json!("Target"));
        assert_eq!(restored["scripts"][0]["path"], json!("run.rhai"));
        assert_eq!(restored["retarget_source_model_id"], json!("model_other"));
        assert_eq!(restored["retarget_clip"], json!("jump"));
        assert_eq!(
            crate::editor::retarget::entries(restored)
                .iter()
                .map(|entry| (entry.clip.as_str(), entry.source_model_id.as_str()))
                .collect::<Vec<_>>(),
            vec![("wave", "model_hero"), ("jump", "model_other")]
        );
    }

    #[test]
    fn entity_removed_drops_meta_and_retarget_state() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.project_state.entity_meta.insert(
            "42".to_string(),
            json!({ "name": "Target", "retarget_clips": [] }),
        );
        app.selected_entity = Some(SelectedEntity {
            id: 42,
            name: "Target".to_string(),
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            physics_enabled: true,
            physics_type: "dynamic".to_string(),
            entity_category: None,
            entity_kind: None,
            model_path: None,
            blueprint_id: None,
            tooltip_id: None,
            interactable_enabled: false,
        });
        app.entity_properties.animation_send = Some(send_draft("model_hero", "wave"));
        app.pending_retarget_removals
            .push(crate::editor::retarget::PendingRetargetRemoval {
                target_id: 42,
                clip_name: Some("wave".to_string()),
            });

        app.handle_engine_event(&json!({
            "event": "entity_removed",
            "id": 42,
            "kind": "character"
        }));

        assert!(app.project_state.entity_meta_for(42).is_none());
        assert!(app.pending_retarget_removals.is_empty());
        assert!(app.selected_entity.is_none());
    }

    #[test]
    fn animation_retarget_result_matches_target_clip_and_source() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.entity_properties.animation_send = Some(send_draft("model_hero", "wave"));

        // Late failure for another source/clip must not fail the open draft.
        app.handle_engine_event(&json!({
            "event": "animation_retarget_result",
            "target_id": 7,
            "source_model_id": "model_other",
            "clip_name": "wave",
            "success": false,
            "reason": "incompatible_rigs"
        }));
        app.handle_engine_event(&json!({
            "event": "animation_retarget_result",
            "target_id": 7,
            "source_model_id": "model_hero",
            "clip_name": "jump",
            "success": false,
            "reason": "incompatible_rigs"
        }));
        let draft = app
            .entity_properties
            .animation_send
            .as_ref()
            .expect("el borrador sigue abierto");
        assert!(matches!(
            draft.phase,
            crate::editor::entity_properties::AnimationSendPhase::AwaitingResult { .. }
        ));

        // Matching result persists the send and closes the draft.
        app.handle_engine_event(&json!({
            "event": "animation_retarget_result",
            "target_id": 7,
            "source_model_id": "model_hero",
            "clip_name": "wave",
            "success": true
        }));
        assert!(app.entity_properties.animation_send.is_none());
        let meta = app
            .project_state
            .entity_meta_for(7)
            .expect("meta del destino");
        assert_eq!(meta["retarget_clip"], json!("wave"));
        assert_eq!(meta["retarget_source_model_id"], json!("model_hero"));
    }

    #[test]
    fn retarget_removal_result_removes_meta_instead_of_recording_send() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        let mut meta = json!({ "name": "Target" });
        crate::editor::retarget::record_send(&mut meta, "model_hero", "wave");
        app.project_state.entity_meta.insert("7".to_string(), meta);
        app.pending_retarget_removals
            .push(crate::editor::retarget::PendingRetargetRemoval {
                target_id: 7,
                clip_name: Some("wave".to_string()),
            });

        app.handle_engine_event(&json!({
            "event": "animation_retarget_result",
            "target_id": 7,
            "source_model_id": "model_hero",
            "clip_name": "wave",
            "success": true
        }));

        let meta = app.project_state.entity_meta_for(7).expect("meta");
        assert!(meta["retarget_source_model_id"].is_null());
        assert!(meta["retarget_clip"].is_null());
        assert_eq!(meta["retarget_clips"], json!([]));
        assert!(app.pending_retarget_removals.is_empty());
    }

    #[test]
    fn retarget_remove_all_result_with_empty_clip_clears_meta() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        let mut meta = json!({ "name": "Target" });
        crate::editor::retarget::record_send(&mut meta, "model_hero", "wave");
        crate::editor::retarget::record_send(&mut meta, "model_other", "jump");
        app.project_state.entity_meta.insert("7".to_string(), meta);
        app.pending_retarget_removals
            .push(crate::editor::retarget::PendingRetargetRemoval {
                target_id: 7,
                clip_name: None,
            });

        // Engine result for remove-all: success with clip_name "" and no reason.
        app.handle_engine_event(&json!({
            "event": "animation_retarget_result",
            "target_id": 7,
            "source_model_id": "model_hero",
            "clip_name": "",
            "success": true
        }));

        let meta = app.project_state.entity_meta_for(7).expect("meta");
        assert!(meta["retarget_source_model_id"].is_null());
        assert!(meta["retarget_clip"].is_null());
        assert_eq!(meta["retarget_clips"], json!([]));
        assert!(meta["retarget_model_wide_source_model_id"].is_null());
        assert!(app.pending_retarget_removals.is_empty());
    }

    #[test]
    fn model_clips_ready_merges_saved_retarget_rows_until_resolved() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.project_state.entity_meta.insert(
            "42".to_string(),
            json!({
                "visualModelPath": "model_target",
                "retarget_source_model_id": "model_hero",
                "retarget_clip": "Wave",
                "retarget_clips": [
                    { "clip": "Wave", "source_model_id": "model_hero" }
                ],
                "animations": [
                    { "name": "Idle", "fps": 30, "loop": true, "embedded_in_model": true, "frames": [] }
                ]
            }),
        );

        // The engine only emits the target's own clip while the source warms up.
        app.handle_engine_event(&json!({
            "event": "model_clips_ready",
            "id": 42,
            "path": "model_target",
            "clips": [{ "name": "Idle", "fps": 30.0 }]
        }));
        let meta = app.project_state.entity_meta_for(42).expect("meta");
        let animations = meta["animations"].as_array().expect("animaciones");
        assert_eq!(animations.len(), 2);
        let wave = animations
            .iter()
            .find(|a| a["name"] == json!("Wave"))
            .expect("fila retarget conservada");
        assert_eq!(wave["retarget_pending"], json!(true));
        assert_eq!(animations[0]["is_default"], json!(true));

        // Once resolved, the pending marker clears and no duplicate row appears.
        app.handle_engine_event(&json!({
            "event": "model_clips_ready",
            "id": 42,
            "path": "model_target",
            "clips": [
                { "name": "Idle", "fps": 30.0 },
                { "name": "Wave", "fps": 30.0, "root_motion": true }
            ]
        }));
        let meta = app.project_state.entity_meta_for(42).expect("meta");
        let animations = meta["animations"].as_array().expect("animaciones");
        assert_eq!(animations.len(), 2);
        let wave = animations
            .iter()
            .find(|a| a["name"] == json!("Wave"))
            .expect("fila resuelta");
        assert!(wave.get("retarget_pending").is_none());
        assert_eq!(wave["root_motion"], json!(true));
    }

    #[test]
    fn world_snapshot_prunes_orphan_entity_meta() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());
        app.project_state.scenes = vec![json!({
            "id": 1,
            "name": "Scene-01",
            "entities": [{ "id": 7 }],
            "player": null
        })];
        app.project_state.active_scene_id = Some(1);
        app.project_state
            .entity_meta
            .insert("7".to_string(), json!({ "name": "Keep" }));
        app.project_state
            .entity_meta
            .insert("99".to_string(), json!({ "name": "Stale" }));

        app.apply_world_snapshot(&json!({
            "entities": [{ "id": 7 }],
            "player": null
        }));

        assert!(app.project_state.entity_meta_for(7).is_some());
        assert!(app.project_state.entity_meta_for(99).is_none());
    }

    #[test]
    fn model_clips_ready_feeds_animations_into_entity_meta() {
        let mut app = EditorApp::new(crate::editor::cli::Cli::default());

        app.handle_engine_event(&json!({
            "event": "model_clips_ready",
            "id": 42,
            "path": "model_animated",
            "clips": [
                { "name": "Walk", "duration_s": 1.0, "fps": 30.0 },
                { "name": "Run", "duration_s": 0.8, "fps": 24.0 },
            ],
        }));

        let meta = app
            .project_state
            .entity_meta
            .get("42")
            .expect("el evento debe crear el meta de la entidad");
        let animations = meta["animations"].as_array().expect("clips mapeados");
        assert_eq!(animations.len(), 2);
        assert_eq!(animations[0]["name"], "Walk");
        assert_eq!(animations[0]["embedded_in_model"], true);
        assert_eq!(animations[0]["is_default"], true);
        assert_eq!(meta["visualModelPath"], "model_animated");
        assert_eq!(meta["skinnedModelBound"], true);
        assert_eq!(
            app.pending_engine.borrow().first().unwrap()["cmd"],
            "set_default_animation"
        );
    }

    #[test]
    fn control_summary_lists_3d_defaults_when_player_has_no_saved_bindings() {
        // Snapshot del player 3D por defecto: el motor no exporta `controls`
        // (ningún binding insertado), pero el runtime aplica W/S/A/D/SHIFT/
        // SPACE por hardware. El accordion debe listar esos defaults.
        let player = json!({ "name": "Player", "model": "[Player]" });
        let summary = control_summary(&player, true).expect("summary");
        assert_eq!(summary.keyboard, ["W", "S", "A", "D", "SHIFT", "SPACE"]);
        assert!(summary.gamepad.is_empty());

        // Bindings guardados con maps vacíos o fuentes vacías: el runtime
        // sigue en modo hardware, así que mandan los defaults efectivos.
        let player = json!({
            "name": "Player",
            "controls": {
                "keyboard_mouse": { "W": { "name": "fp_move", "source": "" } },
                "gamepad": {}
            }
        });
        let summary = control_summary(&player, true).expect("summary");
        assert_eq!(summary.keyboard, ["W", "S", "A", "D", "SHIFT", "SPACE"]);
    }

    #[test]
    fn control_summary_custom_bindings_win_and_2d_has_no_defaults() {
        let player = json!({
            "name": "Player",
            "controls": {
                "keyboard_mouse": {
                    "W": { "name": "walk", "source": "engine.fp_set_walk_speed(9.0);" }
                },
                "gamepad": { "A": { "name": "jump", "source": "engine.fp_jump();" } }
            }
        });
        let summary = control_summary(&player, true).expect("summary");
        assert_eq!(summary.keyboard, ["W"]);
        assert_eq!(summary.gamepad, ["A"]);

        // 2D no tiene defaults del motor: sin bindings guardados, vacío.
        let summary = control_summary(&json!({ "name": "Player" }), false).expect("summary");
        assert!(summary.keyboard.is_empty());
        assert!(summary.gamepad.is_empty());
    }
}
