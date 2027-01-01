use super::*;

use rai_engine_core::logging::{LogLayer, LogLayers, LogVerbosity};

/// Entrada del historial de la consola inferior.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub text: String,
    pub is_error: bool,
    pub layer: LogLayer,
    pub level: log::Level,
}

/// Capa de una línea generada por el editor según su prefijo `[Etiqueta]`.
/// Mantiene el filtrado coherente con los eventos del motor sin tocar cada
/// llamada a `push_log`.
fn layer_for_text_tag(text: &str) -> LogLayer {
    let tag = text
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .map(|(tag, _)| tag)
        .unwrap_or("");
    match tag {
        "Motor" => LogLayer::Engine,
        "Carga" => LogLayer::Loading,
        "Física" | "Trigger" => LogLayer::Physics,
        "Worldgen" | "Plugins" => LogLayer::Plugins,
        "Recursos" => LogLayer::Assets,
        "Vulkan" => LogLayer::Vulkan,
        "3D" | "Reflejos" | "Sombras" | "MSAA" | "SSAA" | "Partículas" | "Agua" | "Rendimiento"
        | "Texturas" => LogLayer::World3d,
        "2D" | "Fondo" => LogLayer::World2d,
        _ => LogLayer::Editor,
    }
}

/// Recorta un buffer de logs conservando las entradas más recientes.
fn trim_entries(entries: &mut Vec<LogEntry>, max: usize) {
    if entries.len() > max {
        let excess = entries.len() - max;
        entries.drain(0..excess);
    }
}

/// Una entrada es visible si su capa está marcada y su nivel entra en el
/// selector. Los errores se muestran siempre.
fn entry_visible(entry: &LogEntry, layers: LogLayers, verbosity: LogVerbosity) -> bool {
    if entry.is_error {
        return true;
    }
    if entry.level > verbosity.max_level() {
        return false;
    }
    match entry.layer {
        // Sin check propio: dependen del nivel del selector.
        LogLayer::Runtime | LogLayer::PlayKeys => verbosity.max_level() >= log::Level::Debug,
        // Sin check y siempre visibles, como hasta ahora.
        LogLayer::Assets => true,
        _ => layers.contains(entry.layer),
    }
}

/// Capa a la que pertenece un evento del motor (consola inferior).
fn engine_event_layer(name: &str) -> LogLayer {
    // Assets/lists primero: son los eventos más ruidosos y van apagados por defecto.
    if (name.ends_with("_loaded") && name != "character_loaded")
        || name.ends_with("_list")
        || name.starts_with("model_asset_")
        || name.starts_with("atlas_")
        || name == "asset_load_failed"
    {
        return LogLayer::Assets;
    }
    match name {
        "ready" | "stopped" | "error" | "pong" => LogLayer::Engine,
        // Líneas de la consola Rhai del usuario: capa Editor, junto a su
        // propio eco `>` que registra el editor al enviar.
        "rhai_snippet_result" => LogLayer::Editor,
        "load_progress" => LogLayer::Loading,
        // La primera vista del jugador y la cámara del editor son pasos de carga.
        "play_character_view_changed" | "character_loaded" => LogLayer::Loading,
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

/// Eventos de carga de elementos del mundo. Durante una carga de escena se
/// resumen en una sola línea de progreso; fuera de ella se registran normal.
fn is_world_load_event(name: &str) -> bool {
    matches!(
        name,
        "sprite_loaded"
            | "sound_loaded"
            | "font_loaded"
            | "hud_image_loaded"
            | "background_asset_loaded"
            | "model_asset_loaded"
            | "background_loaded"
            | "scenario_loaded"
            | "projectile_loaded"
            | "collider_created"
            | "execution_area_created"
    )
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
    /// Cached plain text of the visible log: rebuilt only after the log view
    /// changed instead of formatting every frame.
    pub(crate) fn log_text_cached(&mut self) -> &str {
        self.refresh_log_text();
        &self.log_text_cache
    }

    /// Cached log text plus the generation that keys its layout cache.
    pub(crate) fn log_console_text(&mut self) -> (&str, u64) {
        self.refresh_log_text();
        (&self.log_text_cache, self.log_layout_generation)
    }

    fn refresh_log_text(&mut self) {
        if self.log_text_dirty {
            self.log_text_cache = format_log_entries(&self.log);
            self.log_text_dirty = false;
            self.log_layout_generation = self.log_layout_generation.wrapping_add(1);
        }
    }

    /// Vuelca el resumen de la validación de Vulkan del play y reinicia contadores.
    pub(crate) fn log_validation_summary(&mut self) {
        let stats = rai_engine_vulkan::gpu::validation_stats();
        if let Some(line) = validation_summary(stats) {
            let is_error = stats.errors > 0;
            let level = if is_error {
                log::Level::Error
            } else {
                log::Level::Info
            };
            self.push_entry(line, is_error, LogLayer::Vulkan, level);
        }
        rai_engine_vulkan::gpu::reset_validation_stats();
    }

    /// Añade una línea generada por el editor al historial y, si pasa el filtro,
    /// a la consola visible. La capa se deduce del prefijo `[Etiqueta]`.
    pub fn push_log(&mut self, text: impl Into<String>, is_error: bool) {
        let text = text.into();
        let layer = layer_for_text_tag(&text);
        let level = if is_error {
            log::Level::Error
        } else {
            log::Level::Info
        };
        self.push_entry(text, is_error, layer, level);
    }

    /// Añade una línea de `log::` con su capa y nivel reales.
    pub fn push_log_line(&mut self, text: impl Into<String>, level: log::Level, layer: LogLayer) {
        // Un error de carga no debe dejar la consola en modo resumen.
        if level == log::Level::Error {
            self.scene_loading = false;
        }
        let is_error = level == log::Level::Error;
        self.push_entry(text.into(), is_error, layer, level);
    }

    /// Registra la entrada en el historial completo y refresca la vista si
    /// cumple los filtros actuales.
    fn push_entry(&mut self, text: String, is_error: bool, layer: LogLayer, level: log::Level) {
        if text.trim().is_empty() {
            return;
        }
        let entry = LogEntry {
            text,
            is_error,
            layer,
            level,
        };
        if entry_visible(&entry, self.log_layers, self.log_verbosity) {
            self.log.push(entry.clone());
            trim_entries(&mut self.log, MAX_LOG_ENTRIES);
            self.log_text_dirty = true;
        }
        self.log_history.push(entry);
        trim_entries(&mut self.log_history, MAX_LOG_HISTORY);
    }

    /// Rehace la consola visible desde el historial completo aplicando los
    /// checks y el nivel actuales. Se llama al cambiar cualquier filtro.
    pub fn rebuild_log_view(&mut self) {
        let layers = self.log_layers;
        let verbosity = self.log_verbosity;
        self.log = self
            .log_history
            .iter()
            .filter(|entry| entry_visible(entry, layers, verbosity))
            .cloned()
            .collect();
        trim_entries(&mut self.log, MAX_LOG_ENTRIES);
        self.log_text_dirty = true;
    }

    /// Traduce un evento del motor a una línea legible y la guarda en el
    /// historial con su capa. El filtrado se aplica al pintar la consola, así
    /// que marcar un check puede recuperar líneas ya emitidas.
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
                | "scene_stream_progress"
                | "player_ui_text_boxes_list"
                | "cut_tool_changed"
                | "save_snapshot_ready"
                // Catálogo de clips del modelo: se refleja en el meta de la
                // entidad, pero como log es un volcado JSON enorme e inútil.
                | "model_clips_ready"
        ) {
            return;
        }
        // Durante la carga de una escena, los elementos del mundo se resumen en
        // «Cargando elementos de demostración»; solo el player loguea aparte.
        if self.scene_loading && is_world_load_event(name) {
            return;
        }

        let layer = engine_event_layer(name);
        let mut lines: Vec<(String, bool)> = Vec::new();

        match name {
            "ready" => {
                let gravity = event.get("gravity").and_then(Value::as_f64).unwrap_or(0.0);
                lines.push((format!("[Motor] listo (gravedad {gravity:.2})"), false));
            }
            "stopped" => lines.push(("[Motor] detenido".to_string(), false)),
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
                lines.push((format!("[Selección] {label}"), false));
            }
            "entity_deselected" => {
                if self.selected_entity.is_none() {
                    return;
                }
                lines.push(("[Selección] ninguna".to_string(), false));
            }
            "error" => {
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error del motor");
                lines.push((format!("[Error] {message}"), true));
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
                // La carga de escena resume los elementos del mundo en una línea.
                if message.starts_with("Abriendo escena")
                    || message.starts_with("Cargando plantilla")
                    || message.starts_with("Abriendo proyecto")
                {
                    self.scene_loading = true;
                } else if message.starts_with("Carga terminada")
                    || message.starts_with("Plantilla 2D lista")
                    || message.starts_with("Plantilla 3D lista")
                {
                    self.scene_loading = false;
                }
                lines.push((format!("[Carga] {message}"), false));
            }
            "world_gen_error" => {
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error del generador");
                lines.push((format!("[Worldgen] {message}"), true));
            }
            "world_gen_completed" => {
                let chunks = event.get("chunks").and_then(Value::as_u64).unwrap_or(0);
                lines.push((
                    format!("[Worldgen] generación completa ({chunks} chunks)"),
                    false,
                ));
            }
            "world_gen_status" => {
                let state = event.get("state").and_then(Value::as_str).unwrap_or("");
                if !state.is_empty() {
                    lines.push((format!("[Worldgen] estado: {state}"), false));
                }
            }
            "world_gen_scatter_done" => {
                let blueprint = event
                    .get("blueprint_id")
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                let count = event.get("count").and_then(Value::as_u64).unwrap_or(0);
                lines.push((
                    format!("[Worldgen] scatter «{blueprint}»: {count} instancia(s)"),
                    false,
                ));
            }
            "entities_merged" => {
                let parent = event.get("parent_id").and_then(Value::as_u64).unwrap_or(0);
                let count = event
                    .get("child_ids")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                lines.push((
                    format!("[Fusión] {count} entidad(es) fusionadas en la entidad {parent}"),
                    false,
                ));
            }
            "entities_attachments_restored" => {
                let count = event.get("count").and_then(Value::as_u64).unwrap_or(0);
                if count > 0 {
                    lines.push((
                        format!("[Fusión] {count} vínculo(s) restaurados al cargar escena"),
                        false,
                    ));
                }
            }
            "play_character_view_changed" => {
                // La primera vista del jugador confirma que la cámara play existe;
                // los cambios posteriores de gizmo/panel no se registran.
                if self.play_view.is_none()
                    && event.get("player_id").and_then(Value::as_u64).is_some()
                {
                    lines.push(("[Carga] Cámara del player cargada".to_string(), false));
                }
            }
            "trigger_entered" => {
                let trigger = event.get("trigger_id").and_then(Value::as_u64).unwrap_or(0);
                let actor = event.get("actor_id").and_then(Value::as_u64).unwrap_or(0);
                lines.push((
                    format!("[Trigger] entidad {actor} entró en {trigger}"),
                    false,
                ));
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
                lines.push((body, false));
            }
            // La entidad de cámara se anuncia como `character_loaded`; el Player
            // y los personajes 2D ya se reflejan con otros eventos.
            "character_loaded" => {
                if event.get("path").and_then(Value::as_str) == Some("[EditorCamera]") {
                    lines.push(("[Carga] Cámara del editor cargada".to_string(), false));
                }
            }
            // Cargas 2D: mensaje corto, sin ruta ni datos internos del objeto.
            "background_loaded" => {
                lines.push(("[Recursos] Fondo cargado".to_string(), false));
            }
            "scenario_loaded" => {
                let name = event
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty());
                // Varias entidades pueden compartir el mismo escenario: se
                // registra una sola vez por carga.
                let key = name.unwrap_or("escenario").to_string();
                if self.logged_scenarios.insert(key) {
                    lines.push((
                        match name {
                            Some(name) => format!("[2D] Escenario cargado «{name}»"),
                            None => "[2D] Escenario cargado".to_string(),
                        },
                        false,
                    ));
                }
            }
            "projectile_loaded" => {
                lines.push(("[2D] Proyectil cargado".to_string(), false));
            }
            "collider_created" => lines.push(("[Editor] colisionador creado".to_string(), false)),
            "execution_area_created" => {
                lines.push(("[Editor] área de ejecución creada".to_string(), false));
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
                    lines.push((line, false));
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
                lines.push((
                    format!("[Escenas] Creada «{name}» (id={id}); lista: {list}"),
                    false,
                ));
            }
            "editor_scene_switched" => {
                // Nueva escena: sus escenarios vuelven a registrarse.
                self.logged_scenarios.clear();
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
                lines.push((
                    format!("[Escenas] Escena activa {active_name} (id={active_id})"),
                    false,
                ));
            }
            // Bloqueo por cambios sin guardar: lo muestra la modal de escenas
            // (`switch_blocked_notice`), no una línea de consola.
            "editor_scene_switch_blocked" => {}
            // Export result is logged by `glb_export::on_event`.
            "glb_exported" => {}
            // Background task progress is shown by the sidebar task toasts.
            "background_task" => {}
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
                // El raptor demo no loguea aparte: ya lo resume la carga de demos.
                if event.get("model_id").and_then(Value::as_str) != Some("model_velociraptor_demo")
                {
                    let name = event_name(event).unwrap_or("modelo");
                    lines.push((format!("[Recursos] Precargando «{name}»…"), false));
                }
            }
            "model_asset_loaded"
            | "sprite_loaded"
            | "sound_loaded"
            | "font_loaded"
            | "hud_image_loaded"
            | "background_asset_loaded" => {
                if event.get("model_id").and_then(Value::as_str) != Some("model_velociraptor_demo")
                {
                    let name = event_name(event).unwrap_or("recurso");
                    lines.push((format!("[Recursos] «{name}» cargado"), false));
                }
            }
            "atlas_exhausted" => {
                let size = event.get("atlas_size").and_then(Value::as_u64).unwrap_or(0);
                let width = event.get("width").and_then(Value::as_u64).unwrap_or(0);
                let height = event.get("height").and_then(Value::as_u64).unwrap_or(0);
                lines.push((
                    format!(
                        "[Recursos] Atlas de sprites lleno: {width}×{height} no cabe en {size} px"
                    ),
                    true,
                ));
            }
            "model_asset_removed" => {
                if let Some(path) = event.get("path").and_then(Value::as_str) {
                    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
                    lines.push((format!("[Recursos] Modelo eliminado: {name}"), false));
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
                lines.push((
                    format!("[Recursos] No se pudo cargar «{name}»: {message}"),
                    true,
                ));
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
                lines.push((
                    format!("[Recursos] No se pudo cargar {kind} «{name}»: {message}"),
                    true,
                ));
            }
            // Nueva carga de proyecto: los escenarios vuelven a registrarse.
            "project_loaded_2d"
            | "project_loaded_3d"
            | "project_load_2d_complete"
            | "project_load_3d_complete" => {
                self.logged_scenarios.clear();
                self.scene_loading = false;
            }
            // Cambios de configuración del proyectil: sincronización interna de
            // la UI, no un evento físico que merezca una línea.
            "projectile_config_changed" => {}
            // Abrir/cerrar un menú UI es estado interno del runtime de menús.
            "ui_menu_changed" => {}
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
                lines.push((body, false));
            }
            // Progreso del cambio de tier de texturas: alimenta el bloqueo y el
            // loader del selector en la UI, pero como log es solo JSON interno.
            "texture_tier_apply_started"
            | "texture_tier_apply_progress"
            | "texture_tier_apply_finished" => {}
            "rhai_snippet_result" => {
                if let Some(error) = event
                    .get("error")
                    .and_then(Value::as_str)
                    .filter(|error| !error.is_empty())
                {
                    lines.push((format!("[Consola] {error}"), true));
                } else {
                    let value = event
                        .get("value")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                        .unwrap_or("ok");
                    lines.push((format!("[Consola] => {value}"), false));
                }
            }
            _ => {
                let json = event.to_string();
                let preview = if json.chars().count() > 240 {
                    format!("{}…", json.chars().take(240).collect::<String>())
                } else {
                    json
                };
                lines.push((format!("[{name}] {preview}"), false));
            }
        }

        for (text, is_error) in lines {
            let level = if is_error {
                log::Level::Error
            } else {
                log::Level::Info
            };
            self.push_entry(text, is_error, layer, level);
        }
    }
}
