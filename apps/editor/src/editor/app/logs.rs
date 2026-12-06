use super::*;

use rai_engine_core::logging::LogLayer;

/// Entrada de la consola inferior (espejo de `LogEntry` en React).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub text: String,
    pub is_error: bool,
}

/// Errores que deben verse siempre, aunque su capa esté apagada.
fn is_engine_error_event(name: &str) -> bool {
    matches!(
        name,
        "error" | "world_gen_error" | "model_asset_load_failed" | "asset_load_failed"
    )
}

/// Capa a la que pertenece un evento del motor (consola inferior).
fn engine_event_layer(name: &str) -> LogLayer {
    // Assets/lists primero: son los eventos más ruidosos y van apagados por defecto.
    if name.ends_with("_loaded")
        || name.ends_with("_list")
        || name.starts_with("model_asset_")
        || name.starts_with("atlas_")
        || name == "asset_load_failed"
    {
        return LogLayer::Assets;
    }
    match name {
        "ready" | "stopped" | "error" | "pong" => LogLayer::Engine,
        "load_progress" => LogLayer::Loading,
        // La primera vista del jugador se registra como paso de carga.
        "play_character_view_changed" => LogLayer::Loading,
        "world_gen_progress" | "world_gen_chunk_ready" => LogLayer::Plugins,
        "editor_scenes_updated"
        | "editor_scene_created"
        | "editor_scene_switched"
        | "editor_scene_switch_blocked"
        | "entities_merged"
        | "entities_attachments_restored"
        | "collider_created"
        | "execution_area_created" => LogLayer::Editor,
        "trigger_entered" | "trigger_exited" | "physics_changed" => LogLayer::Physics,
        n if n.starts_with("world_gen_") || n.starts_with("plugin") => LogLayer::Plugins,
        n if n.starts_with("physics_") || n.starts_with("projectile_") => LogLayer::Physics,
        // Ajustes de render y eventos internos: ruido de depuración.
        n if n.ends_with("_changed")
            || n.ends_with("_effective")
            || n.ends_with("_updated")
            || n.starts_with("default_scene_name")
            || n.starts_with("quick_build_")
            || n == "editor_scenes_list"
            || n == "entity_properties_open" =>
        {
            LogLayer::Runtime
        }
        n if n.starts_with("camera_2d")
            || n.starts_with("scenario_")
            || n.starts_with("drawing_")
            || n.starts_with("sprite_")
            || n.starts_with("sound_")
            || n.starts_with("font_")
            || n.starts_with("background_") =>
        {
            LogLayer::World2d
        }
        n if n.starts_with("model_")
            || n.starts_with("mesh_")
            || n.starts_with("light")
            || n.starts_with("sun")
            || n.starts_with("reflection")
            || n.starts_with("ssr_")
            || n.starts_with("shadow_")
            || n.starts_with("msaa_")
            || n.starts_with("ssaa_")
            || n.starts_with("taa_")
            || n.starts_with("graphics_")
            || n.starts_with("texture_")
            || n.starts_with("world_")
            || n.starts_with("sky_") =>
        {
            LogLayer::World3d
        }
        _ => LogLayer::Runtime,
    }
}

fn scene_list(scenes: &[Value]) -> String {
    if scenes.is_empty() {
        return "(vacía)".to_string();
    }
    scenes
        .iter()
        .filter_map(|scene| scene.get("name").and_then(Value::as_str))
        .map(|name| format!("«{name}»"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Texto del resumen de validación; `None` si no hubo mensajes.
pub(super) fn validation_summary(stats: rai_engine_vulkan::gpu::ValidationStats) -> Option<String> {
    (stats.errors > 0 || stats.warnings > 0).then(|| {
        format!(
            "[Vulkan] Validación en el play: {} aviso(s), {} error(es)",
            stats.warnings, stats.errors
        )
    })
}

fn event_name(event: &Value) -> Option<&str> {
    event
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
}

fn scene_name(scenes: &[Value], id: u64) -> String {
    scenes
        .iter()
        .find(|scene| scene.get("id").and_then(Value::as_u64) == Some(id))
        .and_then(|scene| scene.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| format!("#{id}"))
}

/// Texto plano de la consola (una línea por entrada, errores prefijados).
pub fn format_log_entries(entries: &[LogEntry]) -> String {
    let mut out = String::new();
    for entry in entries {
        if entry.is_error {
            out.push_str("[ERROR] ");
        }
        out.push_str(&entry.text);
        out.push('\n');
    }
    out
}

impl EditorApp {
    /// Texto plano de la consola (una línea por entrada, errores prefijados).
    /// Lo usa la UI y el atajo global de copia, que debe funcionar aunque el
    /// motor tenga el cursor capturado en play.
    pub fn log_as_text(&self) -> String {
        format_log_entries(&self.log)
    }

    /// Capa activa para los eventos de la consola: `Runtime` (el antiguo check
    /// «Debug») depende del nivel del selector; `Assets` no tiene check y se
    /// registra siempre; el resto usa la máscara de capas.
    fn log_layer_active(&self, layer: LogLayer) -> bool {
        if layer == LogLayer::Runtime {
            self.log_verbosity.max_level() >= log::Level::Debug
        } else if layer == LogLayer::Assets {
            true
        } else {
            self.log_layers.contains(layer)
        }
    }

    /// Vuelca el resumen de la validación de Vulkan del play y reinicia contadores.
    pub(crate) fn log_validation_summary(&mut self) {
        let stats = rai_engine_vulkan::gpu::validation_stats();
        if let Some(line) = validation_summary(stats) {
            self.push_log(line, stats.errors > 0);
        }
        rai_engine_vulkan::gpu::reset_validation_stats();
    }

    /// Añade una línea a la consola inferior (máx. 200, como React).
    pub fn push_log(&mut self, text: impl Into<String>, is_error: bool) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        self.log.push(LogEntry { text, is_error });
        if self.log.len() > MAX_LOG_ENTRIES {
            let excess = self.log.len() - MAX_LOG_ENTRIES;
            self.log.drain(0..excess);
        }
    }

    /// Traduce un evento del motor a una línea legible de la consola.
    pub fn log_engine_event(&mut self, event: &Value) {
        let Some(name) = event.get("event").and_then(Value::as_str) else {
            return;
        };
        if name.is_empty() {
            return;
        }
        // Hover, métricas y ticks: saturaban la consola al arrastrar un gizmo
        // (sobre todo con `RAI_LOG_LAYERS=all` / capa Runtime).
        if matches!(
            name,
            "debug_metrics"
                | "entity_hovered"
                | "entity_unhovered"
                | "autosave_tick"
                | "player_ui_text_boxes_list"
                // Catálogo de clips del modelo: se refleja en el meta de la
                // entidad, pero como log es un volcado JSON enorme e inútil.
                | "model_clips_ready"
        ) {
            return;
        }
        // Los errores se muestran siempre; el resto depende de su capa.
        if !is_engine_error_event(name) && !self.log_layer_active(engine_event_layer(name)) {
            return;
        }

        match name {
            "ready" => {
                let gravity = event.get("gravity").and_then(Value::as_f64).unwrap_or(0.0);
                self.push_log(format!("[Motor] listo (gravedad {gravity:.2})"), false);
            }
            "stopped" => self.push_log("[Motor] detenido", false),
            "entity_selected" => {
                let id = event.get("id").and_then(Value::as_u64);
                if self.selected_entity.as_ref().map(|entity| entity.id) == id {
                    return;
                }
                let label = event
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .unwrap_or("entidad");
                self.push_log(format!("[Selección] {label}"), false);
            }
            "entity_deselected" => {
                if self.selected_entity.is_none() {
                    return;
                }
                self.push_log("[Selección] ninguna", false);
            }
            "error" => {
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error del motor");
                self.push_log(format!("[Error] {message}"), true);
            }
            "load_progress" => {
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if message.is_empty() {
                    return;
                }
                let timing = match (
                    event.get("step_ms").and_then(Value::as_u64),
                    event.get("total_ms").and_then(Value::as_u64),
                ) {
                    (Some(step), Some(total)) => format!(" (+{step} ms, total {total} ms)"),
                    _ => String::new(),
                };
                self.push_log(format!("[Carga] {message}{timing}"), false);
            }
            "world_gen_error" => {
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error del generador");
                self.push_log(format!("[Worldgen] {message}"), true);
            }
            "world_gen_completed" => {
                let chunks = event.get("chunks").and_then(Value::as_u64).unwrap_or(0);
                self.push_log(
                    format!("[Worldgen] generación completa ({chunks} chunks)"),
                    false,
                );
            }
            "world_gen_status" => {
                let state = event.get("state").and_then(Value::as_str).unwrap_or("");
                if !state.is_empty() {
                    self.push_log(format!("[Worldgen] estado: {state}"), false);
                }
            }
            "world_gen_scatter_done" => {
                let blueprint = event
                    .get("blueprint_id")
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                let count = event.get("count").and_then(Value::as_u64).unwrap_or(0);
                self.push_log(
                    format!("[Worldgen] scatter «{blueprint}»: {count} instancia(s)"),
                    false,
                );
            }
            "entities_merged" => {
                let parent = event.get("parent_id").and_then(Value::as_u64).unwrap_or(0);
                let count = event
                    .get("child_ids")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                self.push_log(
                    format!("[Fusión] {count} entidad(es) vinculadas al padre {parent}"),
                    false,
                );
            }
            "entities_attachments_restored" => {
                let count = event.get("count").and_then(Value::as_u64).unwrap_or(0);
                if count > 0 {
                    self.push_log(
                        format!("[Fusión] {count} vínculo(s) restaurados al cargar escena"),
                        false,
                    );
                }
            }
            "play_character_view_changed" => {
                // La primera vista del jugador confirma que la cámara play existe;
                // los cambios posteriores de gizmo/panel no se registran.
                if self.play_view.is_none()
                    && event.get("player_id").and_then(Value::as_u64).is_some()
                {
                    self.push_log("[Carga] Cámara del player cargada", false);
                }
            }
            "trigger_entered" => {
                let trigger = event.get("trigger_id").and_then(Value::as_u64).unwrap_or(0);
                let actor = event.get("actor_id").and_then(Value::as_u64).unwrap_or(0);
                self.push_log(
                    format!("[Trigger] entidad {actor} entró en {trigger}"),
                    false,
                );
            }
            "physics_changed" => {
                let id = event.get("entity_id").and_then(Value::as_u64).unwrap_or(0);
                let enabled = event
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let body_type = event.get("body_type").and_then(Value::as_str).unwrap_or("");
                let state = if enabled { "activada" } else { "desactivada" };
                let body = if enabled && !body_type.is_empty() {
                    format!("[Física] Física {state} en la entidad {id} ({body_type})")
                } else {
                    format!("[Física] Física {state} en la entidad {id}")
                };
                self.push_log(body, false);
            }
            // La entidad de cámara se anuncia como `character_loaded`; el Player
            // y los personajes 2D ya se reflejan con otros eventos.
            "character_loaded" => {
                if event.get("path").and_then(Value::as_str) == Some("[EditorCamera]") {
                    self.push_log("[Carga] Cámara del editor cargada", false);
                }
            }
            "collider_created" => self.push_log("[Editor] colisionador creado", false),
            "execution_area_created" => {
                self.push_log("[Editor] área de ejecución creada", false);
            }
            "editor_scenes_updated" => {
                let reason = event
                    .get("update_reason")
                    .and_then(Value::as_str)
                    .unwrap_or("sync");
                let scenes = event
                    .get("scenes")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let active_id = event.get("active_scene_id").and_then(Value::as_u64);
                let active_name = active_id
                    .map(|id| scene_name(scenes, id))
                    .unwrap_or_else(|| "?".to_string());
                let list = scene_list(scenes);
                let count = scenes.len();
                // La lista solo aporta cuando hay varias escenas; con una sola
                // repetía el nombre de la escena activa.
                let suffix = if count == 1 {
                    String::new()
                } else {
                    format!(" ({count} escena/s: {list})")
                };
                let line = match reason {
                    "boot" => Some(format!(
                        "[Escenas] Registro inicializado — activa «{active_name}»{suffix}"
                    )),
                    "project_saved" => Some(format!(
                        "[Escenas] Registro alineado tras guardar — activa «{active_name}»{suffix}"
                    )),
                    "project_loaded" => Some(format!(
                        "[Escenas] Registro cargado — activa «{active_name}»{suffix}"
                    )),
                    "scene_deleted" => Some(format!(
                        "[Escenas] Escena eliminada — activa «{active_name}»{suffix}"
                    )),
                    _ => None,
                };
                if let Some(line) = line {
                    self.push_log(line, false);
                }
            }
            "editor_scene_created" => {
                let id = event.get("id").and_then(Value::as_u64).unwrap_or(0);
                let name = event.get("name").and_then(Value::as_str).unwrap_or("");
                let list = scene_list(
                    event
                        .get("scenes")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                );
                self.push_log(
                    format!("[Escenas] Creada «{name}» (id={id}); lista: {list}"),
                    false,
                );
            }
            "editor_scene_switched" => {
                let active_id = event
                    .get("active_scene_id")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let scenes = event
                    .get("scenes")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let active_name = scene_name(scenes, active_id);
                self.push_log(
                    format!("[Escenas] Escena activa {active_name} (id={active_id})"),
                    false,
                );
            }
            "editor_scene_switch_blocked" => {
                let reason = event
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let active = event
                    .get("active_scene_id")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let target = event
                    .get("target_scene_id")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let reason_label = if reason == "unsaved_changes" {
                    "guarda el proyecto antes de cambiar de escena"
                } else {
                    reason
                };
                self.push_log(
                    format!("[Escenas] Cambio bloqueado ({active} → {target}): {reason_label}"),
                    false,
                );
            }
            // Listas internas y análisis de variantes: la UI ya las consume y
            // volcar su JSON duplicaba en la consola lo mismo que muestran la
            // barra lateral y la modal de importación.
            "models_list"
            | "sprites_list"
            | "sounds_list"
            | "fonts_list"
            | "hud_images_list"
            | "backgrounds_list"
            | "model_split_analysis"
            | "model_asset_importing"
            | "model_asset_imported" => {}
            "model_asset_preload_started" => {
                let name = event_name(event).unwrap_or("modelo");
                self.push_log(format!("[Recursos] Precargando «{name}»…"), false);
            }
            "model_asset_loaded"
            | "sprite_loaded"
            | "sound_loaded"
            | "font_loaded"
            | "hud_image_loaded"
            | "background_asset_loaded" => {
                let name = event_name(event).unwrap_or("recurso");
                self.push_log(format!("[Recursos] «{name}» cargado"), false);
            }
            "atlas_exhausted" => {
                let size = event.get("atlas_size").and_then(Value::as_u64).unwrap_or(0);
                let width = event.get("width").and_then(Value::as_u64).unwrap_or(0);
                let height = event.get("height").and_then(Value::as_u64).unwrap_or(0);
                self.push_log(
                    format!(
                        "[Recursos] Atlas de sprites lleno: {width}×{height} no cabe en {size} px"
                    ),
                    true,
                );
            }
            "model_asset_removed" => {
                if let Some(path) = event.get("path").and_then(Value::as_str) {
                    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
                    self.push_log(format!("[Recursos] Modelo eliminado: {name}"), false);
                }
            }
            "model_asset_load_failed" => {
                let name = event_name(event).unwrap_or_else(|| {
                    event
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("modelo")
                });
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error de carga");
                self.push_log(
                    format!("[Recursos] No se pudo cargar «{name}»: {message}"),
                    true,
                );
            }
            "asset_load_failed" => {
                let kind = event
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("recurso");
                let name = event_name(event).unwrap_or("?");
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error de carga");
                self.push_log(
                    format!("[Recursos] No se pudo cargar {kind} «{name}»: {message}"),
                    true,
                );
            }
            // Cambios de configuración del proyectil: sincronización interna de
            // la UI, no un evento físico que merezca una línea.
            "projectile_config_changed" => {}
            "projectile_hit" => {
                let projectile = event
                    .get("projectile_id")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let bounced = event
                    .get("bounced")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let outcome = if bounced { "rebotó" } else { "impactó" };
                let body = match event.get("hit_entity_id").and_then(Value::as_u64) {
                    Some(target) => {
                        format!("[Física] Proyectil {projectile} {outcome} en la entidad {target}")
                    }
                    None => format!("[Física] Proyectil {projectile} {outcome} en el entorno"),
                };
                self.push_log(body, false);
            }
            _ => {
                let json = event.to_string();
                let preview = if json.chars().count() > 240 {
                    format!("{}…", json.chars().take(240).collect::<String>())
                } else {
                    json
                };
                self.push_log(format!("[{name}] {preview}"), false);
            }
        }
    }
}
