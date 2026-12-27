//! Progressive scene load. The scene appears once settings, primitives,
//! colliders, player and nearby models exist; distant passive models are then
//! decoded on worker threads and instantiated nearest first.
//!
//! Nothing that reads or edits the whole world runs while entities are missing:
//! such host commands are queued (see [`plan::runs_while_streaming`]), so a save
//! can never drop a pending entity.

pub mod plan;

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use glam::Vec3;

use super::State;
use super::load_proyect::restore::apply_full_entity_restore;
use super::load_proyect::schema::PendingRestore;
use crate::engine3d::ipc::{EngineCommand, EngineEvent, send_event, send_load_progress};

/// Distinct models decoded in the background at the same time.
pub const DECODES_IN_FLIGHT: usize = 4;
/// Time per frame for instantiating entities and for GPU uploads, each.
pub const FRAME_BUDGET: Duration = Duration::from_millis(4);

pub enum StreamSpawn {
    /// Manifest entity, restored exactly as the synchronous load would.
    Entity(Box<PendingRestore>),
    /// World generator blueprint placement.
    Placement(Box<PendingPlacement>),
}

pub struct PendingPlacement {
    pub blueprint_id: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub name: String,
    pub category: Option<String>,
    pub physics_enabled: bool,
    pub physics_type: String,
}

pub struct StreamItem {
    pub model: String,
    pub position: Vec3,
    pub radius: f32,
    pub spawn: StreamSpawn,
}

type ReadyTask = Box<dyn FnOnce(&mut State) + Send>;

pub struct SceneStream {
    items: Vec<StreamItem>,
    total: usize,
    requested: HashSet<String>,
    on_ready: Vec<ReadyTask>,
    started: Instant,
}

#[derive(Default)]
pub struct SceneStreamState {
    active: Option<SceneStream>,
    /// Host commands waiting for the whole world.
    commands: VecDeque<EngineCommand>,
    /// Scripts or moving entities exist: play cannot start on a partial world.
    pub needs_full_world: bool,
    /// Built game waiting to enter play.
    pub play_pending: bool,
}

impl State {
    pub fn scene_stream_active(&self) -> bool {
        self.scene_stream.active.is_some()
    }

    /// `(instantiated, total)` of the models that arrive after the first frame.
    pub fn scene_stream_progress(&self) -> Option<(usize, usize)> {
        let stream = self.scene_stream.active.as_ref()?;
        Some((stream.total - stream.items.len(), stream.total))
    }

    pub fn begin_scene_stream(&mut self, items: Vec<StreamItem>) {
        if items.is_empty() {
            return;
        }
        let total = items.len();
        log::info!("[carga] {total} modelos lejanos se cargan en segundo plano");
        self.scene_stream.active = Some(SceneStream {
            items,
            total,
            requested: HashSet::new(),
            on_ready: Vec::new(),
            started: Instant::now(),
        });
        send_event(&EngineEvent::SceneStreamProgress { loaded: 0, total });
        self.refresh_scene_stream_hud();
    }

    /// Adds models to the running stream, or starts one.
    pub fn extend_scene_stream(&mut self, items: Vec<StreamItem>) {
        match self.scene_stream.active.as_mut() {
            Some(stream) => {
                stream.total += items.len();
                stream.items.extend(items);
            }
            None => self.begin_scene_stream(items),
        }
    }

    /// Runs `task` once every entity of the scene exists (now, if already so).
    pub fn when_scene_ready(&mut self, task: impl FnOnce(&mut State) + Send + 'static) {
        match self.scene_stream.active.as_mut() {
            Some(stream) => stream.on_ready.push(Box::new(task)),
            None => task(self),
        }
    }

    /// Drops the pending entities of a scene that is being replaced.
    pub fn cancel_scene_stream(&mut self) {
        if let Some(stream) = self.scene_stream.active.take() {
            log::info!(
                "[carga] carga en segundo plano cancelada ({} pendientes)",
                stream.items.len()
            );
            send_event(&EngineEvent::SceneStreamProgress {
                loaded: stream.total,
                total: stream.total,
            });
            self.refresh_scene_stream_hud();
        }
    }

    pub fn defer_scene_command(&mut self, cmd: EngineCommand) {
        self.scene_stream.commands.push_back(cmd);
    }

    pub fn drop_scene_commands(&mut self) {
        self.scene_stream.commands.clear();
    }

    /// Next queued command, only once the world is complete.
    pub fn take_scene_command(&mut self) -> Option<EngineCommand> {
        if self.scene_stream_active() {
            return None;
        }
        self.scene_stream.commands.pop_front()
    }

    /// A built game enters play once what it can touch exists, including the
    /// generated terrain under the player.
    pub fn built_game_can_play(&mut self) -> bool {
        if self.scene_stream_active() && self.scene_stream.needs_full_world {
            return false;
        }
        if !self.worldgen_is_generating() {
            return true;
        }
        let feet = self.play_character_feet_position();
        self.physics
            .find_ground_y_at(feet.x, feet.z, 512.0, 1024.0)
            .is_some()
    }

    fn stream_anchors(&self) -> [Vec3; 2] {
        let camera = self.camera_world_position();
        let player = if self.play_character_entity.is_some() {
            self.play_character_feet_position()
        } else {
            camera
        };
        [camera, player]
    }

    /// Called every frame: keeps the decoders busy and instantiates whatever is
    /// ready, strictly nearest first, within the frame budget.
    pub fn advance_scene_stream(&mut self) {
        let Some(mut stream) = self.scene_stream.active.take() else {
            return;
        };
        let anchors = self.stream_anchors();
        let started = Instant::now();
        let before = stream.items.len();
        self.request_stream_decodes(&mut stream, &anchors);
        while !stream.items.is_empty() && started.elapsed() < FRAME_BUDGET {
            let Some(index) = plan::nearest_index(
                stream.items.iter().map(|i| (i.position, i.radius)),
                &anchors,
            ) else {
                break;
            };
            let model = stream.items[index].model.clone();
            if self.cached_static_model_parts(&model).is_some() {
                let item = stream.items.remove(index);
                self.spawn_stream_item(item);
                continue;
            }
            let key = self.model_cache_key(&model);
            let working = self.model_preload_inflight.contains(&key)
                || self
                    .model_preload_gpu_queue
                    .iter()
                    .any(|pending| pending.path == key);
            if stream.requested.contains(&model) && !working {
                log::error!("[carga] modelo no disponible, entidad omitida: {model}");
                stream.items.remove(index);
                continue;
            }
            break;
        }
        let loaded = stream.total - stream.items.len();
        if stream.items.len() != before {
            send_event(&EngineEvent::SceneStreamProgress {
                loaded,
                total: stream.total,
            });
        }
        if !stream.items.is_empty() {
            let changed = stream.items.len() != before;
            self.scene_stream.active = Some(stream);
            if changed {
                self.refresh_scene_stream_hud();
            }
            return;
        }
        let message = format!(
            "Modelos lejanos cargados ({} en {} ms)",
            stream.total,
            stream.started.elapsed().as_millis()
        );
        log::info!("[carga] {message}");
        send_load_progress(&message, None, None);
        self.refresh_scene_stream_hud();
        for task in stream.on_ready {
            task(self);
        }
    }

    fn request_stream_decodes(&mut self, stream: &mut SceneStream, anchors: &[Vec3]) {
        let mut order: Vec<usize> = (0..stream.items.len()).collect();
        order.sort_by(|&a, &b| {
            let distance = |i: usize| {
                let item = &stream.items[i];
                plan::surface_distance(item.position, item.radius, anchors)
            };
            distance(a).total_cmp(&distance(b))
        });
        let mut seen = HashSet::new();
        for index in order {
            if seen.len() >= DECODES_IN_FLIGHT {
                break;
            }
            let model = stream.items[index].model.clone();
            if self.cached_static_model_parts(&model).is_some() || !seen.insert(model.clone()) {
                continue;
            }
            if stream.requested.insert(model.clone()) {
                self.decode_model_in_background(&model);
            }
        }
    }

    /// Starts reading and decoding a model's `.raiasset` off the engine thread.
    pub fn decode_model_in_background(&mut self, model: &str) {
        let key = self.model_cache_key(model);
        if self.static_model_cache.contains_key(&key) || self.model_preload_inflight.contains(&key)
        {
            return;
        }
        let Some(entry) = self.imported_model_registry.get(&key).cloned() else {
            return;
        };
        if !entry.state.is_usable() || !entry.raiasset_path.is_file() {
            return;
        }
        let is_character = entry.category.as_deref() == Some("character");
        self.enqueue_gpu_from_raiasset_in_background(
            &entry.model_id,
            &entry.raiasset_path,
            &entry.name,
            is_character,
        );
    }

    fn spawn_stream_item(&mut self, item: StreamItem) {
        match item.spawn {
            StreamSpawn::Entity(pending) => {
                self.restoring_save_manifest = true;
                if let Ok(id) = self.spawn_cached_model_from_save(
                    &item.model,
                    pending.transform.position,
                    pending.transform.rotation,
                    pending.transform.scale,
                    pending.name.as_deref(),
                    pending.entity_category.clone(),
                    pending.blueprint_id.clone(),
                    pending.physics_enabled,
                    &pending.physics_type,
                    Some(pending.saved_entity_id),
                    false,
                ) {
                    apply_full_entity_restore(self, id, &pending, &item.model, false, false);
                }
                self.restoring_save_manifest = false;
            }
            StreamSpawn::Placement(placement) => {
                self.spawn_worldgen_placement(&item.model, *placement)
            }
        }
    }

    fn refresh_scene_stream_hud(&mut self) {
        if !self.embedded {
            self.rebuild_player_ui_overlay_live();
        }
    }
}
