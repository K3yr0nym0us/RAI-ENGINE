use std::sync::Arc;
use std::time::Instant;

use rodio::Source as RodioSource;
use winit::dpi::PhysicalSize;

use rai_engine_core::i18n::LocaleId;

use crate::engine3d::config_3d::plane_tools::{PlaneToolKind, plane_tool_scale_from_preview};
use crate::engine3d::config_compat::ActiveTool;
use crate::engine3d::ecs::{NameComponent, Transform};
use crate::engine3d::ipc::{
    AnimationCommand, AnimationFrameData, BuildCommand, EngineCommand, EngineCommand3dOnly,
    EngineCommandCommon, EngineEvent, EntitiesCommand, ModelsCommand, ParticlesCommand,
    RenderingCommand, SceneCommand, SocketsCommand, TerrainCommand, WorldGenCommand, send_event,
};

use super::{
    ActiveAnimation, AnimationState, DecodedAudio, EntityTransformSnapshot, State, UndoAction,
};

pub mod animation;
pub mod assets;
pub mod entities;
pub mod graphics;
pub mod player_ui;
pub mod scenes;
pub mod scripts;
pub mod sockets;
pub mod system;
pub mod world;
pub mod worldgen;

impl State {
    pub fn window(&self) -> &std::sync::Arc<winit::window::Window> {
        &self.window
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        self.size
    }

    pub fn is_preview_playing(&self) -> bool {
        self.preview_playing
    }

    pub fn push_undo_transform(
        &mut self,
        id: u32,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) {
        if !self.is_applying_undo {
            self.redo_stack.clear();
        }
        self.undo_stack.push(UndoAction::RestoreTransform {
            id,
            position,
            rotation,
            scale,
        });
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    pub fn push_undo_transforms(&mut self, items: Vec<EntityTransformSnapshot>) {
        if items.is_empty() {
            return;
        }
        if !self.is_applying_undo {
            self.redo_stack.clear();
        }
        self.undo_stack
            .push(UndoAction::RestoreTransforms { items });
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    /// Vacía historial undo/redo tras carga de escena o descarte (estado limpio del editor).
    pub fn clear_editor_undo_redo(&mut self) {
        let had_history = !self.undo_stack.is_empty() || !self.redo_stack.is_empty();
        let was_dirty = self.undo_stack.is_dirty();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.is_applying_undo = false;
        if had_history || was_dirty {
            self.sync_editor_scenes_undo_dirty_to_renderer();
        }
    }

    pub fn apply_undo(&mut self) {
        self.sculpt_release();
        let Some((action, before, after)) = self.undo_stack.pop_with_boundary() else {
            return;
        };
        self.is_applying_undo = true;
        self.redo_stack.set_replay(before, after);
        match action {
            UndoAction::RestoreTransform {
                id,
                position,
                rotation,
                scale,
            } => {
                if let Some(t) = self.world.get::<Transform>(id) {
                    self.redo_stack.push(UndoAction::RestoreTransform {
                        id,
                        position: t.position.to_array(),
                        rotation: [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                        scale: t.scale.to_array(),
                    });
                }
                self.handle_command(EngineCommand::Common(EngineCommandCommon::SetTransform {
                    id,
                    position: Some(position),
                    position_axis: None,
                    rotation: Some(rotation),
                    scale: Some(scale),
                    scale_axis: None,
                    track_undo: Some(false),
                    body_rotation_only: None,
                    rotation_euler_delta: None,
                    rotation_euler_degrees: None,
                }));
            }
            UndoAction::RestoreTransforms { items } => {
                let mut redo_items: Vec<EntityTransformSnapshot> = Vec::new();
                for (id, _, _, _) in &items {
                    if let Some(t) = self.world.get::<Transform>(*id) {
                        redo_items.push((
                            *id,
                            t.position.to_array(),
                            [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                            t.scale.to_array(),
                        ));
                    }
                }
                if !redo_items.is_empty() {
                    self.redo_stack
                        .push(UndoAction::RestoreTransforms { items: redo_items });
                }
                for (id, position, rotation, scale) in items {
                    self.handle_command(EngineCommand::Common(EngineCommandCommon::SetTransform {
                        id,
                        position: Some(position),
                        position_axis: None,
                        rotation: Some(rotation),
                        scale: Some(scale),
                        scale_axis: None,
                        track_undo: Some(false),
                        body_rotation_only: None,
                        rotation_euler_delta: None,
                        rotation_euler_degrees: None,
                    }));
                }
            }
            UndoAction::RemoveEntity { snapshot } => {
                let id = snapshot.id;
                self.handle_command(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
                    id,
                }));
                self.redo_stack.push(UndoAction::RestoreEntity { snapshot });
            }
            UndoAction::RestoreEntity { .. } => {}
            // Only recorded inside a group.
            UndoAction::SunHidden { .. } => {}
            UndoAction::MassWater { id, previous } => {
                let current = self.mass_water_revert(id, previous);
                self.redo_stack.push(UndoAction::MassWater {
                    id,
                    previous: current,
                });
            }
            UndoAction::Group(actions) => {
                let inverse = self.revert_group(actions);
                self.redo_stack.push(UndoAction::Group(inverse));
            }
            UndoAction::UiCopy { copy } => {
                let inverse = self.toggle_ui_copy(*copy);
                self.redo_stack.push(UndoAction::UiCopy {
                    copy: Box::new(inverse),
                });
            }
            UndoAction::RestorePlayerUiHud { snapshot } => {
                if let Some(current) =
                    self.capture_player_ui_hud_undo_snapshot_with_key(&snapshot.key)
                {
                    self.redo_stack.push(UndoAction::RestorePlayerUiHud {
                        snapshot: Box::new(current),
                    });
                }
                self.restore_player_ui_hud_undo_snapshot(*snapshot);
            }
            UndoAction::RemoveEntitySocket { entity_id, socket } => {
                self.redo_stack.push(UndoAction::RestoreEntitySocket {
                    entity_id,
                    socket: socket.clone(),
                });
                self.apply_undo_remove_entity_socket(entity_id, &socket);
            }
            UndoAction::RestoreEntitySocket { .. } => {}
            UndoAction::RestoreSocketAttachment {
                child_id,
                previous_attachment,
                previous_position,
                previous_rotation,
                previous_scale,
                applied_attachment,
            } => {
                self.redo_stack.push(UndoAction::RestoreSocketAttachment {
                    child_id,
                    previous_attachment: self.entity_attachments.get(&child_id).cloned(),
                    previous_position: self
                        .world
                        .get::<Transform>(child_id)
                        .map(|t| t.position.to_array())
                        .unwrap_or(previous_position),
                    previous_rotation: self
                        .world
                        .get::<Transform>(child_id)
                        .map(|t| [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w])
                        .unwrap_or(previous_rotation),
                    previous_scale: self
                        .world
                        .get::<Transform>(child_id)
                        .map(|t| t.scale.to_array())
                        .unwrap_or(previous_scale),
                    applied_attachment: applied_attachment.clone(),
                });
                self.apply_undo_socket_attachment(
                    child_id,
                    previous_attachment,
                    previous_position,
                    previous_rotation,
                    previous_scale,
                );
            }
            UndoAction::RestoreBonePhysics {
                entity_id,
                bone_name,
                before,
                after,
            } => {
                self.redo_stack.push(UndoAction::RestoreBonePhysics {
                    entity_id,
                    bone_name: bone_name.clone(),
                    before: after,
                    after: before,
                });
                self.apply_undo_bone_physics(entity_id, &bone_name, before);
            }
            UndoAction::RestoreBoxShape {
                id,
                before,
                before_scale,
            } => {
                if let Some(current) = self.capture_box_shape_undo_snapshot(id) {
                    self.redo_stack.push(UndoAction::RestoreBoxShape {
                        id,
                        before: current.0,
                        before_scale: current.1,
                    });
                }
                self.apply_box_shape_snapshot(id, before, before_scale, true);
            }
            UndoAction::RestoreSculpt { id, state } => {
                if let Some(state) = self.swap_sculpt_state(id, &state) {
                    self.redo_stack
                        .push(UndoAction::RestoreSculpt { id, state });
                }
            }
            UndoAction::RestoreMaterial { id, state } => {
                if let Some(current) = self.sculpt_state(id) {
                    self.redo_stack.push(UndoAction::RestoreMaterial {
                        id,
                        state: Box::new(current),
                    });
                }
                self.apply_sculpt_state(id, &state);
                if self.selected_entity == Some(id) {
                    self.send_entity_selected_event(id);
                }
            }
            UndoAction::RestoreTerraform { before, stroke } => {
                let current = self.terraform_current_snapshots(&before);
                self.redo_stack.push(UndoAction::RestoreTerraform {
                    before: current,
                    stroke: stroke.clone(),
                });
                self.restore_terraform_snapshots(&before);
                self.worldgen.terrain_edits.pop();
            }
            UndoAction::RestorePieceAnimations { before, after } => {
                self.redo_stack.push(UndoAction::RestorePieceAnimations {
                    before: after,
                    after: before.clone(),
                });
                self.apply_piece_animations_undo(before);
            }
        }
        self.redo_stack.clear_replay();
        self.is_applying_undo = false;
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    pub fn apply_redo(&mut self) {
        self.sculpt_release();
        let Some((action, before, after)) = self.redo_stack.pop_with_boundary() else {
            return;
        };
        self.is_applying_undo = true;
        self.undo_stack.set_current(after);
        self.undo_stack.set_replay(before, after);
        match action {
            UndoAction::RestoreTransform {
                id,
                position,
                rotation,
                scale,
            } => {
                if let Some(t) = self.world.get::<Transform>(id) {
                    self.undo_stack.push(UndoAction::RestoreTransform {
                        id,
                        position: t.position.to_array(),
                        rotation: [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                        scale: t.scale.to_array(),
                    });
                }
                self.handle_command(EngineCommand::Common(EngineCommandCommon::SetTransform {
                    id,
                    position: Some(position),
                    position_axis: None,
                    rotation: Some(rotation),
                    scale: Some(scale),
                    scale_axis: None,
                    track_undo: Some(false),
                    body_rotation_only: None,
                    rotation_euler_delta: None,
                    rotation_euler_degrees: None,
                }));
            }
            UndoAction::RestoreTransforms { items } => {
                let mut undo_items: Vec<EntityTransformSnapshot> = Vec::new();
                for (id, _, _, _) in &items {
                    if let Some(t) = self.world.get::<Transform>(*id) {
                        undo_items.push((
                            *id,
                            t.position.to_array(),
                            [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                            t.scale.to_array(),
                        ));
                    }
                }
                if !undo_items.is_empty() {
                    self.undo_stack
                        .push(UndoAction::RestoreTransforms { items: undo_items });
                }
                for (id, position, rotation, scale) in items {
                    self.handle_command(EngineCommand::Common(EngineCommandCommon::SetTransform {
                        id,
                        position: Some(position),
                        position_axis: None,
                        rotation: Some(rotation),
                        scale: Some(scale),
                        scale_axis: None,
                        track_undo: Some(false),
                        body_rotation_only: None,
                        rotation_euler_delta: None,
                        rotation_euler_degrees: None,
                    }));
                }
            }
            UndoAction::Group(actions) => {
                let inverse = self.revert_group(actions);
                self.undo_stack.push(UndoAction::Group(inverse));
            }
            UndoAction::RestoreEntity { snapshot } => {
                self.restore_entity_from_undo_snapshot(&snapshot);
                self.undo_stack.push(UndoAction::RemoveEntity { snapshot });
            }
            UndoAction::RemoveEntity { snapshot } => {
                let id = snapshot.id;
                self.handle_command(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
                    id,
                }));
                self.undo_stack.push(UndoAction::RestoreEntity { snapshot });
            }
            UndoAction::UiCopy { copy } => {
                let inverse = self.toggle_ui_copy(*copy);
                self.undo_stack.push(UndoAction::UiCopy {
                    copy: Box::new(inverse),
                });
            }
            UndoAction::RestorePlayerUiHud { snapshot } => {
                if let Some(current) =
                    self.capture_player_ui_hud_undo_snapshot_with_key(&snapshot.key)
                {
                    self.undo_stack.push(UndoAction::RestorePlayerUiHud {
                        snapshot: Box::new(current),
                    });
                }
                self.restore_player_ui_hud_undo_snapshot(*snapshot);
            }
            UndoAction::RemoveEntitySocket { .. } => {}
            UndoAction::MassWater { id, previous } => {
                let current = self.mass_water_revert(id, previous);
                self.undo_stack.push(UndoAction::MassWater {
                    id,
                    previous: current,
                });
            }
            // Only recorded inside a group.
            UndoAction::SunHidden { .. } => {}
            UndoAction::RestoreEntitySocket { entity_id, socket } => {
                self.undo_stack.push(UndoAction::RemoveEntitySocket {
                    entity_id,
                    socket: socket.clone(),
                });
                self.apply_redo_restore_entity_socket(entity_id, &socket);
            }
            UndoAction::RestoreSocketAttachment {
                child_id,
                previous_attachment: _,
                previous_position: _,
                previous_rotation: _,
                previous_scale: _,
                applied_attachment,
            } => {
                if let Some(t) = self.world.get::<Transform>(child_id) {
                    self.undo_stack.push(UndoAction::RestoreSocketAttachment {
                        child_id,
                        previous_attachment: self.entity_attachments.get(&child_id).cloned(),
                        previous_position: t.position.to_array(),
                        previous_rotation: [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                        previous_scale: t.scale.to_array(),
                        applied_attachment: applied_attachment.clone(),
                    });
                }
                self.apply_redo_socket_attachment(child_id, &applied_attachment);
            }
            UndoAction::RestoreBonePhysics {
                entity_id,
                bone_name,
                before,
                after,
            } => {
                self.undo_stack.push(UndoAction::RestoreBonePhysics {
                    entity_id,
                    bone_name: bone_name.clone(),
                    before: after,
                    after: before,
                });
                self.apply_undo_bone_physics(entity_id, &bone_name, after);
            }
            UndoAction::RestoreBoxShape {
                id,
                before,
                before_scale,
            } => {
                if let Some(current) = self.capture_box_shape_undo_snapshot(id) {
                    self.undo_stack.push(UndoAction::RestoreBoxShape {
                        id,
                        before: current.0,
                        before_scale: current.1,
                    });
                }
                self.apply_box_shape_snapshot(id, before, before_scale, true);
            }
            UndoAction::RestoreSculpt { id, state } => {
                if let Some(state) = self.swap_sculpt_state(id, &state) {
                    self.undo_stack
                        .push(UndoAction::RestoreSculpt { id, state });
                }
            }
            UndoAction::RestoreMaterial { id, state } => {
                if let Some(current) = self.sculpt_state(id) {
                    self.undo_stack.push(UndoAction::RestoreMaterial {
                        id,
                        state: Box::new(current),
                    });
                }
                self.apply_sculpt_state(id, &state);
                if self.selected_entity == Some(id) {
                    self.send_entity_selected_event(id);
                }
            }
            UndoAction::RestoreTerraform { before, stroke } => {
                let current = self.terraform_current_snapshots(&before);
                self.undo_stack.push(UndoAction::RestoreTerraform {
                    before: current,
                    stroke: stroke.clone(),
                });
                self.replay_terraform_stroke_live(&stroke);
                self.worldgen.terrain_edits.push(stroke);
            }
            UndoAction::RestorePieceAnimations { before, after } => {
                self.undo_stack.push(UndoAction::RestorePieceAnimations {
                    before: after,
                    after: before.clone(),
                });
                self.apply_piece_animations_undo(before);
            }
        }
        self.undo_stack.clear_replay();
        self.is_applying_undo = false;
        self.sync_editor_scenes_undo_dirty_to_renderer();
    }

    pub fn handle_command(&mut self, cmd: EngineCommand) {
        let mut cmd = Some(cmd);
        if let Some(c) = cmd.take() {
            cmd = self.cmd_system(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_scenes(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_entities(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_assets(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_graphics(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_world(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_worldgen(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_player_ui(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_animation(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_scripts(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_sockets(c);
        }
        if let Some(cmd) = cmd {
            log::warn!("[commands] comando sin manejar: {cmd:?}");
        }
    }
}
