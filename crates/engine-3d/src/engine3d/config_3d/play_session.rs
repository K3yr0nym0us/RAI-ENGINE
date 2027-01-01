//! Everything gameplay can change, captured when play starts. Stopping keeps
//! where things ended up, what was removed and what was carried; the rest
//! (scripts state, HUD, settings, effects) is put back. A level restart or load
//! puts everything back. Transforms and the camera views live in
//! [`super::preview_editor`].

use rai_engine_core::player_ui::game_menu::GameMenuHost;
use std::collections::{HashMap, HashSet};

use rai_engine_core::camera_filters::CameraFilters;
use rai_engine_core::i18n::LocaleId;
use rai_engine_core::player_ui::{
    PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject, PlayerUiRadioGroup,
    PlayerUiRange, PlayerUiSelect, PlayerUiTextBox, PlayerUiTextInput,
};

use super::entity_attachments::EntityAttachmentLocal;
use super::physics_3d::EntityBodySnapshot;
use super::projectiles::ProjectileConfig;
use super::reflection_graphics::{ReflectionMode, ReflectionTier};
use super::shadow_graphics::ShadowTier;
use super::texture_graphics::TextureGraphicsTier;
use crate::engine3d::ecs::{EntityId, Hidden, Interactable, SuspendedEntity, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::engine::undo_history::UndoStack;
use crate::engine3d::ipc::{ControlBindingsData, EngineCommand, EngineCommandCommon};
use crate::engine3d::particles::EmitterConfig;

type Screens<T> = HashMap<String, Vec<T>>;

struct EntityBaseline {
    physics: Option<EntityBodySnapshot>,
    interactable: Option<Interactable>,
}

struct HudBaseline {
    text_boxes: Screens<PlayerUiTextBox>,
    buttons: Screens<PlayerUiButton>,
    images: Screens<PlayerUiImage>,
    objects: Screens<PlayerUiObject>,
    text_inputs: Screens<PlayerUiTextInput>,
    ranges: Screens<PlayerUiRange>,
    selects: Screens<PlayerUiSelect>,
    radios: Screens<PlayerUiRadioGroup>,
    life_bars: Screens<PlayerUiLifeBar>,
    menu_enabled: HashMap<String, bool>,
    active_screen: Option<String>,
    next_id: u32,
}

pub(crate) struct GraphicsBaseline {
    pub(crate) camera_filters: CameraFilters,
    vsync: bool,
    taa: (bool, f32, f32),
    textures: TextureGraphicsTier,
    reflection_tier: ReflectionTier,
    reflection_mode: ReflectionMode,
    rt_tier: ReflectionTier,
    shadow_tier: ShadowTier,
}

pub struct PlaySession {
    entities: HashMap<EntityId, EntityBaseline>,
    suspended: Vec<SuspendedEntity>,
    scenario_entities: Vec<EntityId>,
    character_entities: Vec<EntityId>,
    collider_entities: Vec<EntityId>,
    execution_area_entities: Vec<EntityId>,
    control_bindings: HashMap<u32, ControlBindingsData>,
    facing_right: HashMap<u32, bool>,
    default_animations: HashMap<u32, String>,
    anim_transforms: HashMap<u32, (glam::Vec3, glam::Vec3)>,
    consumed_interactions: HashSet<EntityId>,
    emitters: Vec<(u64, EmitterConfig)>,
    sun_hidden: bool,
    sun_authored_phase: f32,
    language: LocaleId,
    locale: LocaleId,
    graphics: GraphicsBaseline,
    hud: HudBaseline,
    attachments: HashMap<EntityId, EntityAttachmentLocal>,
    projectiles: HashMap<EntityId, ProjectileConfig>,
    undo_len: usize,
    redo_stack: UndoStack,
}

impl State {
    /// Call before play touches anything.
    pub(crate) fn begin_play_session(&mut self) {
        let entities = self
            .world
            .entities()
            .iter()
            .map(|&id| {
                let baseline = EntityBaseline {
                    physics: self.physics.snapshot_entity_body(id),
                    interactable: self.world.get::<Interactable>(id).cloned(),
                };
                (id, baseline)
            })
            .collect();
        self.play_session = Some(Box::new(PlaySession {
            entities,
            suspended: Vec::new(),
            scenario_entities: self.scenario_entities.clone(),
            character_entities: self.character_entities.clone(),
            collider_entities: self.collider_entities.clone(),
            execution_area_entities: self.execution_area_entities.clone(),
            control_bindings: self.control_bindings_by_entity.clone(),
            facing_right: self.entity_facing_right.clone(),
            default_animations: self.default_animation_by_entity.clone(),
            anim_transforms: self.anim_saved_transforms.clone(),
            consumed_interactions: self.interaction_consumed.clone(),
            emitters: self.particles.emitter_configs(),
            sun_hidden: self.sun_hidden,
            sun_authored_phase: self.sun_authored_phase,
            language: self.i18n.active_language().clone(),
            locale: self.i18n.formatting_locale().clone(),
            graphics: self.graphics_baseline(),
            hud: HudBaseline {
                text_boxes: self.player_ui_text_boxes.clone(),
                buttons: self.player_ui_buttons.clone(),
                images: self.player_ui_images.clone(),
                objects: self.player_ui_objects.clone(),
                text_inputs: self.player_ui_text_inputs.clone(),
                ranges: self.player_ui_ranges.clone(),
                selects: self.player_ui_selects.clone(),
                radios: self.player_ui_radios.clone(),
                life_bars: self.player_ui_life_bars.clone(),
                menu_enabled: self.player_ui_menu_screen_enabled.clone(),
                active_screen: self.player_ui_active_player_screen_id.clone(),
                next_id: self.player_ui_text_next_id,
            },
            attachments: self.entity_attachments.clone(),
            projectiles: self.entity_projectile_config.clone(),
            undo_len: self.undo_stack.len(),
            redo_stack: std::mem::take(&mut self.redo_stack),
        }));
    }

    pub(crate) fn graphics_baseline(&self) -> GraphicsBaseline {
        GraphicsBaseline {
            camera_filters: self.camera_filters,
            vsync: self.vsync_enabled,
            taa: (self.taa_enabled, self.taa_blend, self.taa_jitter_scale),
            textures: self.graphics_texture_tier,
            reflection_tier: self.reflection_tier,
            reflection_mode: self.reflection_mode,
            rt_tier: self.rt_tier,
            shadow_tier: self.shadow_tier,
        }
    }

    /// Script teleport: the entity ends up at `position`, the player included.
    pub(crate) fn teleport_entity(&mut self, id: EntityId, position: glam::Vec3) {
        if !position.is_finite() {
            log::warn!("[script] teleport: posición no válida para la entidad {id}");
            return;
        }
        let Some(from) = self.world.get::<Transform>(id).map(|t| t.position) else {
            return;
        };
        if self.play_character_entity == Some(id) {
            let feet = self.play_character_feet_position() + (position - from);
            self.set_play_character_feet_position(feet);
            self.reset_play_controller_motion();
            return;
        }
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = position;
        }
        if let Some(saved) = self.anim_saved_transforms.get_mut(&id) {
            saved.0 = position;
        }
        self.sync_entity_physics_pose(id);
        self.sync_attached_children_of(id);
    }

    /// Removal requested by gameplay. The entity is set aside until play stops:
    /// a level restart brings it back, stopping removes it for good.
    pub(crate) fn despawn_for_play(&mut self, id: EntityId) {
        if !self.preview_playing || self.play_session.is_none() {
            self.handle_command(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
                id,
            }));
            return;
        }
        if self.editor_camera_entity == Some(id) {
            return;
        }
        if self.sun_entity == Some(id) {
            self.set_sun_hidden(true);
            return;
        }
        self.stop_model_clip(id);
        let Some(entity) = self.world.suspend(id) else {
            return;
        };
        self.physics.remove_entity_body(id);
        self.scenario_entities.retain(|&e| e != id);
        self.character_entities.retain(|&e| e != id);
        self.collider_entities.retain(|&e| e != id);
        self.execution_area_entities.retain(|&e| e != id);
        self.execution_overlaps
            .retain(|(trigger, actor)| *trigger != id && *actor != id);
        self.control_bindings_by_entity.remove(&id);
        self.npc_runtime.remove(&id);
        self.active_projectiles.retain(|p| p.entity_id != id);
        self.script_engine.suspend_entity(id);
        if let Some(session) = self.play_session.as_mut() {
            session.suspended.push(entity);
        }
    }

    /// Call when play stops, before the transforms are restored.
    pub(crate) fn end_play_session(&mut self) {
        let Some(session) = self.play_session.take() else {
            return;
        };
        let session = *session;
        let keep = self.play_scenes.keeps_play_results();
        let mut removed = Vec::new();
        for entity in session.suspended {
            removed.push(entity.id);
            self.world.resume(entity);
        }
        for id in self.world.entities().to_vec() {
            self.world.remove::<Hidden>(id);
        }
        self.entity_projectile_config = session.projectiles;
        self.forget_script_entity_state();
        self.script_pressed_keys.clear();
        self.control_bindings_by_entity = session.control_bindings;
        self.entity_facing_right = session.facing_right;
        self.default_animation_by_entity = session.default_animations;
        if keep {
            // Removed before the scripts come back, so `on_stop` runs once.
            for id in removed {
                // Listed again so the removal reports its kind to the editor.
                for (list, before) in [
                    (&mut self.scenario_entities, &session.scenario_entities),
                    (&mut self.character_entities, &session.character_entities),
                    (&mut self.collider_entities, &session.collider_entities),
                    (
                        &mut self.execution_area_entities,
                        &session.execution_area_entities,
                    ),
                ] {
                    if before.contains(&id) && !list.contains(&id) {
                        list.push(id);
                    }
                }
                self.handle_command(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
                    id,
                }));
            }
        } else {
            self.entity_attachments = session.attachments;
            self.scenario_entities = session.scenario_entities;
            self.character_entities = session.character_entities;
            self.collider_entities = session.collider_entities;
            self.execution_area_entities = session.execution_area_entities;
            self.anim_saved_transforms = session.anim_transforms;
        }
        self.script_engine.reset_entity_play_state();
        self.interaction_consumed = session.consumed_interactions;
        self.bone_physics_sim.clear();
        self.bone_physics_entity_motion.clear();
        self.particles.restore_emitter_configs(&session.emitters);
        self.sun_authored_phase = session.sun_authored_phase;
        if self.sun_hidden != session.sun_hidden {
            self.set_sun_hidden(session.sun_hidden);
        }
        self.reset_preview_player_settings();
        self.set_active_language(session.language);
        self.set_formatting_locale(session.locale);
        self.restore_play_graphics(session.graphics);
        self.restore_play_hud(session.hud);
        self.undo_stack.truncate(session.undo_len);
        self.redo_stack = session.redo_stack;
        self.sync_editor_scenes_undo_dirty_to_renderer();
        self.restore_play_physics(session.entities, keep);
    }

    /// Bodies go back after the transforms so they start at rest in place.
    fn restore_play_physics(&mut self, entities: HashMap<EntityId, EntityBaseline>, keep: bool) {
        if keep {
            self.keep_preview_editor_view();
        } else {
            self.restore_preview_editor_snapshots_on_enter();
        }
        for (id, baseline) in entities {
            if let Some(interactable) = baseline.interactable
                && (!keep || self.world.get::<Transform>(id).is_some())
            {
                self.world.insert(id, interactable);
            }
            if keep {
                self.physics.rest_entity_body(id);
                continue;
            }
            match baseline.physics {
                // Gone with a scene change: no body without its entity.
                Some(_) if self.world.get::<Transform>(id).is_none() => {}
                Some(saved) => self.physics.restore_entity_body(id, saved),
                None => self.physics.remove_entity_body(id),
            }
        }
        if self.play_character_entity.is_some() {
            self.ensure_play_character_kinematic_only();
        }
    }

    pub(crate) fn restore_play_graphics(&mut self, saved: GraphicsBaseline) {
        if self.camera_filters != saved.camera_filters {
            self.set_camera_filters_runtime(saved.camera_filters);
        }
        if self.vsync_enabled != saved.vsync {
            self.set_vsync(saved.vsync);
        }
        if (self.taa_enabled, self.taa_blend, self.taa_jitter_scale) != saved.taa {
            self.set_taa(saved.taa.0, Some(saved.taa.1), Some(saved.taa.2));
        }
        if self.graphics_texture_tier != saved.textures {
            self.set_graphics_texture_tier(saved.textures);
        }
        if self.reflection_mode != saved.reflection_mode {
            self.set_reflection_mode(saved.reflection_mode);
        }
        if self.reflection_tier != saved.reflection_tier {
            self.set_reflection_tier(saved.reflection_tier);
        }
        if self.rt_tier != saved.rt_tier {
            self.set_rt_tier(saved.rt_tier);
        }
        if self.shadow_tier != saved.shadow_tier {
            self.set_shadow_tier(saved.shadow_tier);
        }
    }

    fn restore_play_hud(&mut self, saved: HudBaseline) {
        self.player_ui_text_boxes = saved.text_boxes;
        self.player_ui_buttons = saved.buttons;
        self.player_ui_images = saved.images;
        self.player_ui_objects = saved.objects;
        self.player_ui_text_inputs = saved.text_inputs;
        self.player_ui_ranges = saved.ranges;
        self.player_ui_selects = saved.selects;
        self.player_ui_radios = saved.radios;
        self.player_ui_life_bars = saved.life_bars;
        self.player_ui_menu_screen_enabled = saved.menu_enabled;
        self.player_ui_active_player_screen_id = saved.active_screen;
        // A script may have switched the active belt, life bar or inventory.
        self.ui_scopes.restore_selection();
        self.player_ui_text_next_id = saved.next_id;
        self.player_ui_pending_remove.clear();
        self.rebuild_player_ui_overlay();
    }
}
