use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetEntry;
use crate::editor::ui::components::NumberDraft;

use super::biomes::{BIOME_IDS, model_instance_cap, resolve_worldgen_env_model_path};
use super::catalog::{default_model_engine_entry, engine_model_for_id, worldgen_env_model};
use super::panel::{PanelState, ScatterRules};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationPhase {
    Scan,
    Mesh,
}

/// Tipo visual del aviso flotante del generador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldGenToastKind {
    Success,
    Error,
    Info,
}

/// Aviso flotante: no ocupa sitio en el formulario.
#[derive(Debug, Clone)]
pub struct WorldGenToast {
    pub message: String,
    pub kind: WorldGenToastKind,
    pub start_time: Option<f64>,
}

/// Progreso de generación mostrado en el botón principal.
#[derive(Debug, Clone, Copy)]
pub struct Generation {
    pub completed: u32,
    pub total: u32,
    pub phase: GenerationPhase,
}

#[derive(Debug, Clone)]
pub(super) struct PendingWorldgenScatter {
    pub(super) source_path: String,
    pub(super) model_name: String,
    pub(super) category: String,
    pub(super) biome_id: String,
    pub(super) blueprint_id: String,
    pub(super) rules: ScatterRules,
}

fn normalized_model_path(path: &str) -> String {
    path.trim().replace('\\', "/").to_ascii_lowercase()
}

fn model_ready_for_source(models: &[AssetEntry], source_path: &str) -> bool {
    let needle = normalized_model_path(source_path);
    !needle.is_empty()
        && models
            .iter()
            .any(|model| model.is_selectable() && normalized_model_path(&model.path) == needle)
}

fn model_importing_for_source(models: &[AssetEntry], source_path: &str) -> bool {
    let needle = normalized_model_path(source_path);
    !needle.is_empty()
        && models.iter().any(|model| {
            model.state.as_deref() == Some("importing")
                && normalized_model_path(&model.path) == needle
        })
}

fn model_failed_for_source(models: &[AssetEntry], source_path: &str) -> bool {
    let needle = normalized_model_path(source_path);
    !needle.is_empty()
        && models.iter().any(|model| {
            model.state.as_deref() == Some("failed") && normalized_model_path(&model.path) == needle
        })
}

struct ResolvedScatterModel {
    name: String,
    category: String,
    path: String,
}

/// Resolves a scatter entry to its model: catalog defaults come from the
/// engine's `models-library`, other ids from the engine model list (by
/// `model_id` or source path).
fn resolve_scatter_model(
    models: &[AssetEntry],
    library_path: &str,
    model_id: &str,
) -> Option<ResolvedScatterModel> {
    let model_id = model_id.trim();
    if model_id.is_empty() {
        return None;
    }
    if let Some(model) = worldgen_env_model(model_id) {
        let path = default_model_engine_entry(models, model)
            .and_then(|entry| {
                if !entry.path.trim().is_empty() {
                    Some(entry.path.clone())
                } else {
                    entry.asset.clone()
                }
            })
            .or_else(|| {
                resolve_worldgen_env_model_path(library_path, model.id)
                    .map(|path| path.to_string_lossy().into_owned())
            })?;
        return Some(ResolvedScatterModel {
            name: model.name.to_string(),
            category: "environment".to_string(),
            path,
        });
    }
    if let Some(entry) = engine_model_for_id(models, model_id) {
        let path = if !entry.path.trim().is_empty() {
            entry.path.clone()
        } else {
            entry.asset.clone()?
        };
        let name = if entry.name.trim().is_empty() {
            model_id.to_string()
        } else {
            entry.name.clone()
        };
        let category = entry
            .category
            .as_deref()
            .and_then(|raw| rai_engine_3d::ipc::normalize_model_library_category(Some(raw)))
            .unwrap_or_else(|| "environment".to_string())
            .to_string();
        return Some(ResolvedScatterModel {
            name,
            category,
            path,
        });
    }
    // Saved entry that stored a model source path instead of an engine id.
    let path = std::path::Path::new(model_id);
    if path.is_file() {
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.trim().is_empty())
            .unwrap_or("Model")
            .to_string();
        return Some(ResolvedScatterModel {
            name,
            category: "environment".to_string(),
            path: model_id.to_string(),
        });
    }
    None
}

pub(super) fn scatter_commands(scatter: &PendingWorldgenScatter) -> [Value; 2] {
    let rules = &scatter.rules;
    [
        json!({
            "cmd": "register_blueprint",
            "blueprint": {
                "blueprint_id": scatter.blueprint_id,
                "model": scatter.source_path,
                "template_name": scatter.model_name,
                "category": scatter.category,
                "colision": rules.collision,
                "physics_type": "static",
                "ground_blend": rules.ground_blend(),
            }
        }),
        json!({
            "cmd": "world_gen_scatter",
            "rules_json": json!({
                "blueprintId": scatter.blueprint_id,
                "biomes": [scatter.biome_id],
                "altitudeMin": rules.altitude_min,
                "altitudeMax": rules.altitude_max,
                "maxSlopeDeg": rules.max_slope_deg,
                "maxInstances": rules.max_instances,
                "density": rules.density as f32 / 100.0,
                "scaleMin": rules.scale_min as f32 / 100.0,
                "scaleMax": rules.scale_max as f32 / 100.0,
                "randomRotation": rules.random_rotation,
                "minDistance": rules.min_distance,
                "cluster": { "enabled": rules.cluster_enabled, "size": rules.cluster_size, "radius": 0 },
                "groundBlend": rules.ground_blend(),
                "collision": rules.collision,
            })
            .to_string(),
        }),
    ]
}

/// Applies the ground blend of an entry to what is already placed, without
/// scattering again. The prefix covers the entry ids of earlier sessions.
pub fn ground_blend_command(biome: usize, model_id: &str, rules: &ScatterRules) -> Option<Value> {
    let biome_id = BIOME_IDS.get(biome)?;
    Some(json!({
        "cmd": "set_ground_blend",
        "blueprint_id": format!("worldgen:biome:{biome_id}:{model_id}:"),
        "height": rules.ground_blend(),
    }))
}

/// Enables or disables the static collider of a scatter model's placed
/// instances, queued jobs and saved rules without scattering again. The
/// blueprint prefix covers the entry ids of earlier sessions.
pub fn collision_command(biome: usize, model_id: &str, collision: bool) -> Option<Value> {
    let biome_id = BIOME_IDS.get(biome)?;
    Some(json!({
        "cmd": "set_blueprint_collision",
        "blueprint_id": format!("worldgen:biome:{biome_id}:{model_id}:"),
        "collision": collision,
    }))
}

/// Model entry open in its own editor window.
#[derive(Debug, Clone, Default)]
pub struct ScatterEditor {
    pub biome: usize,
    pub index: usize,
    /// Typed text of the ten numeric fields.
    pub drafts: [NumberDraft; 10],
}

/// Estado completo de la ventana nativa.
#[derive(Debug, Clone, Default)]
pub struct WorldGenState {
    pub open: bool,
    /// `true` mientras exista un mundo generado (habilita el botón Clear).
    pub world_generated: bool,
    pub panel: PanelState,
    pub toast: Option<WorldGenToast>,
    pub generation: Option<Generation>,
    pub distributing: bool,
    pub library_path: Option<String>,
    pub pending_scatter: u32,
    pub finish_handled: bool,
    /// Instances asked for and actually placed by the current distribution.
    pub requested_instances: u32,
    pub placed_instances: u32,
    pub commands: Vec<Value>,
    /// Índice de bioma cuya textura se está previsualizando en modal.
    pub biome_texture_preview: Option<usize>,
    /// Texture slot waiting for the answer of the change question.
    pub biome_texture_choice: Option<usize>,
    /// Texture slot whose footstep sound is being edited in its own window.
    pub footstep_editor: Option<usize>,
    /// Sync inicial de overrides panel<->project_state realizado.
    pub biome_textures_synced: bool,
    /// Acordeón de scatter abierto (índice de bioma).
    pub open_scatter_biome: Option<usize>,
    /// Model entry being edited in its own window.
    pub scatter_editor: Option<ScatterEditor>,
    /// `(biome, entry)` waiting for the removal to be confirmed.
    pub scatter_remove_confirm: Option<(usize, usize)>,
    /// Distribución pendiente de arrancar cuando la lista de modelos esté disponible.
    pub(super) needs_distribution: bool,
    /// Scatters esperando a que su modelo termine de importarse.
    pub(super) pending_scatters: Vec<PendingWorldgenScatter>,
    /// Rutas fuente ya solicitadas para importaci\u00f3n en esta distribuci\u00f3n.
    pub(super) pending_import_paths: Vec<String>,
    /// Blueprints registered in the engine registry (`engine_blueprints`),
    /// normalized to the editor blueprint shape. Worldgen scatter blueprints
    /// are generated here and never saved to `project_state.blueprints`.
    pub engine_blueprints: Vec<Value>,
}

fn normalize_engine_blueprint(entry: &Value) -> Option<Value> {
    let id = entry.get("id")?.as_str()?.to_string();
    let category = entry
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("environment")
        .to_string();
    let name = entry
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(id.as_str())
        .to_string();
    let physics_enabled = entry
        .get("physics_enabled")
        .or_else(|| entry.get("colision"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let colision = entry
        .get("colision")
        .or_else(|| entry.get("physics_enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(physics_enabled);
    let physics_type = entry
        .get("physics_type")
        .and_then(Value::as_str)
        .unwrap_or("static")
        .to_string();
    Some(json!({
        "id": id,
        "name": name,
        "model": entry.get("model").cloned().unwrap_or(Value::Null),
        "category": category,
        "entity_category": category,
        "colision": colision,
        "physics_enabled": physics_enabled,
        "physics_type": physics_type,
        "scale": entry.get("scale").cloned().unwrap_or(json!([1.0, 1.0, 1.0])),
        "rotation": entry.get("rotation").cloned().unwrap_or(json!([0.0, 0.0, 0.0, 1.0])),
        "scripts": entry.get("scripts").cloned().unwrap_or(json!([])),
        "animations": entry.get("animations").cloned().unwrap_or(json!([])),
        "ground_blend": entry.get("ground_blend").cloned().unwrap_or(json!(0.0)),
        "generated": true,
    }))
}

impl WorldGenState {
    pub fn edit_scatter(&mut self, biome: usize, index: usize) {
        self.scatter_editor = Some(ScatterEditor {
            biome,
            index,
            drafts: Default::default(),
        });
    }
    pub fn inputs_locked(&self) -> bool {
        self.generation.is_some() || self.distributing
    }

    pub fn clear_distribution(&mut self) {
        self.pending_scatter = 0;
        self.distributing = false;
        self.needs_distribution = false;
        self.pending_scatters.clear();
        self.pending_import_paths.clear();
    }

    pub fn show_toast(&mut self, kind: WorldGenToastKind, message: impl Into<String>) {
        self.toast = Some(WorldGenToast {
            message: message.into(),
            kind,
            start_time: None,
        });
    }

    /// Replaces the engine blueprint list from an `engine_blueprints` event.
    pub fn apply_engine_blueprints(&mut self, event: &Value) {
        let blueprints = event
            .get("blueprints")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.engine_blueprints = blueprints
            .iter()
            .filter_map(normalize_engine_blueprint)
            .collect();
    }

    /// Blueprint registered in the engine, normalized for the editor.
    pub fn find_engine_blueprint(&self, blueprint_id: &str) -> Option<&Value> {
        self.engine_blueprints
            .iter()
            .find(|blueprint| blueprint.get("id").and_then(Value::as_str) == Some(blueprint_id))
    }

    /// Updates the local copy of a registered blueprint after a group edit.
    pub fn update_engine_blueprint_local(&mut self, blueprint_id: &str, patch: &Value) {
        let Some(entry) = self
            .engine_blueprints
            .iter_mut()
            .find(|blueprint| blueprint.get("id").and_then(Value::as_str) == Some(blueprint_id))
        else {
            return;
        };
        let Some(patch) = patch.as_object() else {
            return;
        };
        let Some(entry) = entry.as_object_mut() else {
            return;
        };
        for (key, value) in patch {
            entry.insert(key.clone(), value.clone());
            if key == "category" {
                entry.insert("entity_category".to_string(), value.clone());
            }
        }
        if patch.contains_key("physics_enabled") || patch.contains_key("colision") {
            let enabled = patch
                .get("physics_enabled")
                .or_else(|| patch.get("colision"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            entry.insert("physics_enabled".to_string(), json!(enabled));
            entry.insert("colision".to_string(), json!(enabled));
        }
    }

    /// Aplica los eventos `world_gen_*` del motor para actualizar la UI.
    pub fn apply_event(&mut self, name: &str, event: &Value) {
        match name {
            "world_gen_progress" => {
                let phase = if event.get("phase").and_then(Value::as_str) == Some("scan") {
                    GenerationPhase::Scan
                } else {
                    GenerationPhase::Mesh
                };
                let completed = event.get("completed").and_then(Value::as_u64).unwrap_or(0) as u32;
                let total = event.get("total").and_then(Value::as_u64).unwrap_or(0) as u32;
                self.generation = Some(Generation {
                    completed,
                    total,
                    phase,
                });
            }
            "world_gen_error" => {
                self.finish_handled = true;
                self.pending_scatter = 0;
                self.generation = None;
                self.distributing = false;
                self.needs_distribution = false;
                self.pending_scatters.clear();
                self.pending_import_paths.clear();
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("World generation failed")
                    .to_string();
                self.show_toast(WorldGenToastKind::Error, message);
            }
            "world_gen_completed" => {
                self.generation = None;
                self.world_generated = true;
                if !self.finish_handled {
                    self.finish_handled = true;
                    self.needs_distribution = true;
                }
            }
            "world_gen_status" => {
                if event.get("state").and_then(Value::as_str) == Some("complete") {
                    self.generation = None;
                    self.world_generated = true;
                    if !self.finish_handled {
                        self.finish_handled = true;
                        self.needs_distribution = true;
                    }
                } else if event.get("state").and_then(Value::as_str) == Some("library_error") {
                    self.finish_handled = true;
                    self.pending_scatter = 0;
                    self.generation = None;
                    self.distributing = false;
                    self.needs_distribution = false;
                    self.pending_scatters.clear();
                    self.pending_import_paths.clear();
                    self.show_toast(WorldGenToastKind::Error, "World generation failed");
                }
            }
            "world_gen_scatter_done" => {
                self.pending_scatter = self.pending_scatter.saturating_sub(1);
                let count = event.get("count").and_then(Value::as_u64).unwrap_or(0);
                self.placed_instances = self.placed_instances.saturating_add(count as u32);
                if self.pending_scatter == 0
                    && self.pending_scatters.is_empty()
                    && !self.needs_distribution
                {
                    self.distributing = false;
                    self.show_world_ready();
                }
            }
            _ => {}
        }
    }

    fn show_world_ready(&mut self) {
        let (placed, requested) = (self.placed_instances, self.requested_instances);
        if placed < requested {
            self.show_toast(
                WorldGenToastKind::Info,
                format!("World ready: {placed} of {requested} objects placed (no room for more)"),
            );
        } else {
            self.show_toast(WorldGenToastKind::Success, "World ready");
        }
    }

    /// Importa ya los modelos que pedirá la distribución (entradas de los
    /// biomas activos que aún no están en Recursos), para que la importación
    /// se solape con la generación del terreno en vez de ir detrás.
    pub fn preload_scatter_models(&mut self, models: &[AssetEntry]) {
        let Some(library_path) = self.library_path.clone() else {
            return;
        };
        for (entries, enabled) in self
            .panel
            .biome_scatter_entries
            .iter()
            .zip(self.panel.biomes)
        {
            if !enabled {
                continue;
            }
            for entry in entries {
                let Some(model) = resolve_scatter_model(models, &library_path, &entry.model_id)
                else {
                    continue;
                };
                let path = model.path;
                let requested = self
                    .pending_import_paths
                    .iter()
                    .any(|p| normalized_model_path(p) == normalized_model_path(&path));
                if requested
                    || !std::path::Path::new(&path).is_file()
                    || model_ready_for_source(models, &path)
                    || model_importing_for_source(models, &path)
                {
                    continue;
                }
                self.commands.push(json!({
                    "cmd": "load_model_asset",
                    "path": path,
                    "name": model.name,
                    "category": model.category,
                }));
                self.pending_import_paths.push(path);
            }
        }
    }

    /// Encola los comandos de scatter: entradas por bioma activo (defaults del
    /// catálogo y modelos del motor). Si el modelo fuente no está importado como
    /// `.raiasset`, dispara la importación (comando `load_model_asset`, misma
    /// lógica que Recursos) y difiere el scatter hasta que el modelo esté listo.
    pub fn start_distribution(&mut self, models: &[AssetEntry]) {
        self.generation = None;
        let Some(library_path) = self.library_path.clone() else {
            self.distributing = false;
            self.needs_distribution = false;
            self.show_toast(WorldGenToastKind::Error, "Worldgen plugin not installed");
            return;
        };
        self.needs_distribution = false;
        self.pending_scatters.clear();
        self.pending_import_paths.clear();
        self.requested_instances = 0;
        self.placed_instances = 0;

        let mut commands = Vec::new();
        let mut pending_count: u32 = 0;
        for (index, biome_id) in BIOME_IDS.iter().enumerate() {
            if !self.panel.biomes[index] {
                continue;
            }
            let entries = &self.panel.biome_scatter_entries[index];
            for (entry_index, entry) in entries.iter().enumerate() {
                let model_id = entry.model_id.trim();
                let Some(model) = resolve_scatter_model(models, &library_path, model_id) else {
                    continue;
                };
                let model_path = model.path;
                // A plugin install without this model would wait forever on its import.
                if !model_ready_for_source(models, &model_path)
                    && !std::path::Path::new(&model_path).is_file()
                {
                    continue;
                }
                let entry_key = if entry.id.trim().is_empty() {
                    format!("{entry_index}")
                } else {
                    entry.id.clone()
                };
                let blueprint_id = format!("worldgen:biome:{biome_id}:{model_id}:{entry_key}");
                let scatter = PendingWorldgenScatter {
                    source_path: model_path.clone(),
                    model_name: model.name,
                    category: model.category,
                    biome_id: (*biome_id).to_string(),
                    blueprint_id,
                    rules: entry.rules.clone(),
                };
                let cap = model_instance_cap(self.panel.size, scatter.rules.min_distance);
                self.requested_instances = self
                    .requested_instances
                    .saturating_add(scatter.rules.quota().min(cap));
                if model_ready_for_source(models, &model_path) {
                    commands.extend(scatter_commands(&scatter));
                    pending_count += 1;
                } else {
                    if !model_importing_for_source(models, &model_path)
                        && !self
                            .pending_import_paths
                            .iter()
                            .any(|p| normalized_model_path(p) == normalized_model_path(&model_path))
                    {
                        commands.push(json!({
                            "cmd": "load_model_asset",
                            "path": model_path,
                            "name": scatter.model_name.clone(),
                            "category": scatter.category.clone(),
                        }));
                        self.pending_import_paths.push(scatter.source_path.clone());
                    }
                    self.pending_scatters.push(scatter);
                }
            }
        }

        if pending_count == 0 && self.pending_scatters.is_empty() {
            self.distributing = false;
            self.show_world_ready();
            return;
        }

        self.pending_scatter = pending_count;
        self.distributing = pending_count > 0 || !self.pending_scatters.is_empty();
        if !self.pending_scatters.is_empty() {
            self.show_toast(
                WorldGenToastKind::Info,
                "Importing world models before placing them.",
            );
        }
        self.commands.extend(commands);
    }

    /// Reintenta la distribución pendiente cuando cambia la lista de modelos.
    pub fn sync_pending_models(&mut self, models: &[AssetEntry]) {
        if self.needs_distribution {
            self.start_distribution(models);
        }
        if self.pending_scatters.is_empty() {
            if self.distributing && self.pending_scatter == 0 {
                self.distributing = false;
                self.show_world_ready();
            }
            return;
        }

        let mut commands = Vec::new();
        let mut still_pending: Vec<PendingWorldgenScatter> = Vec::new();
        let mut failed_names: Vec<String> = Vec::new();
        let mut saw_importing = false;

        for scatter in std::mem::take(&mut self.pending_scatters) {
            if model_ready_for_source(models, &scatter.source_path) {
                commands.extend(scatter_commands(&scatter));
                self.pending_scatter += 1;
            } else if model_failed_for_source(models, &scatter.source_path) {
                failed_names.push(scatter.model_name.clone());
            } else {
                if model_importing_for_source(models, &scatter.source_path) {
                    saw_importing = true;
                } else {
                    let key = normalized_model_path(&scatter.source_path);
                    let already_requested = self
                        .pending_import_paths
                        .iter()
                        .any(|p| normalized_model_path(p) == key);
                    if !already_requested {
                        commands.push(json!({
                            "cmd": "load_model_asset",
                            "path": scatter.source_path,
                            "name": scatter.model_name,
                            "category": scatter.category,
                        }));
                        self.pending_import_paths.push(scatter.source_path.clone());
                    }
                }
                still_pending.push(scatter);
            }
        }

        if !failed_names.is_empty() {
            failed_names.sort();
            failed_names.dedup();
            self.show_toast(
                WorldGenToastKind::Error,
                format!("Model import failed: {}", failed_names.join(", ")),
            );
        }

        self.pending_scatters = still_pending;
        self.commands.extend(commands);

        if self.pending_scatters.is_empty() && self.pending_scatter == 0 && !saw_importing {
            self.distributing = false;
            if failed_names.is_empty() {
                self.show_world_ready();
            }
        } else {
            self.distributing =
                self.distributing || !self.pending_scatters.is_empty() || self.pending_scatter > 0;
        }
    }
}

/// Envía todos los comandos pendientes del estado al motor.
pub fn flush_commands(app: &mut EditorApp) {
    let commands = std::mem::take(&mut app.worldgen.commands);
    for command in commands {
        app.send_engine(command);
    }
}
