use crate::engine2d::ecs::Transform;
use crate::engine2d::engine::AnimationState;
use crate::engine2d::engine::State;
use crate::engine2d::ipc::{
    EngineEvent, SaveAnimationFrameSnapshot, SaveAnimationSnapshot, SaveAssetRefSnapshot,
    SaveCamera2dSnapshot, SaveEntitySnapshot, SavePlayerTransformSnapshot,
    SavePlayerUiButtonSnapshot, SavePlayerUiImageSnapshot, SavePlayerUiObjectSnapshot,
    SavePlayerUiRadioGroupSnapshot, SavePlayerUiRangeSnapshot, SavePlayerUiSelectSnapshot,
    SavePlayerUiTextBoxSnapshot, SavePlayerUiTextInputSnapshot, SaveSceneSnapshotPayload,
    SaveScriptSnapshot, SaveWorldSnapshot, send_event, try_send_save_snapshot,
};

impl State {
    /// Scene payload the manifest save receives (active scene + others).
    pub fn save_snapshot_payload(&self) -> SaveSceneSnapshotPayload {
        let mut scene = self.build_save_scene_snapshot();
        scene.other_scenes = self.editor_scenes.other_scenes_for_save();
        scene
    }

    pub fn export_save_snapshot(&mut self) {
        self.undo_stack.capture_save_mark();
        let scene = Box::new(self.save_snapshot_payload());
        if let Err(scene) = try_send_save_snapshot(scene) {
            send_event(&EngineEvent::SaveSnapshotReady { scene });
        }
    }

    pub(super) fn build_save_scene_snapshot(&self) -> SaveSceneSnapshotPayload {
        let player_id = self.find_player_entity();
        let mut entities = Vec::new();

        for (id, _name) in self.world.query::<crate::engine2d::ecs::NameComponent>() {
            if player_id == Some(id) {
                continue;
            }
            let Some(meta) = self.resolve_entity_save_meta(id) else {
                continue;
            };
            let Some(t) = self.world.get::<Transform>(id) else {
                continue;
            };
            entities.push(self.build_entity_snapshot(id, t, &meta));
        }

        entities.sort_by_key(|e| e.id);

        let player = player_id.and_then(|id| self.build_player_entity_snapshot(id));
        let player_transform = player_id.and_then(|id| self.build_player_transform_snapshot(id));

        let camera2d = self.camera_2d.as_ref().map(|c| SaveCamera2dSnapshot {
            x: c.x,
            y: c.y,
            half_h: c.half_h,
        });

        SaveSceneSnapshotPayload {
            world: SaveWorldSnapshot {
                world_width: self.grid_config.world_width,
                world_height: self.grid_config.world_height,
                world_depth: 0.0,
                grid_visible: self.grid_config.visible,
                grid_cell_size: self.grid_config.cell_size,
                gravity: self.physics_2d.gravity_magnitude(),
                target_fps: self.target_fps,
            },
            background_path: self.background_path.clone(),
            other_scenes: Vec::new(),
            entities,
            player,
            player_transform,
            camera2d,
            sprites: self
                .sprite_store
                .iter()
                .map(|(id, (path, name, _, _))| SaveAssetRefSnapshot {
                    id: Some(id.clone()),
                    name: name.clone(),
                    path: path.clone(),
                })
                .collect(),
            models: Vec::new(),
            sounds: self
                .sound_store
                .iter()
                .map(|(id, (path, name))| SaveAssetRefSnapshot {
                    id: Some(id.clone()),
                    name: name.clone(),
                    path: path.clone(),
                })
                .collect(),
            backgrounds: self
                .background_store
                .iter()
                .map(|(id, (path, name))| SaveAssetRefSnapshot {
                    id: Some(id.clone()),
                    name: name.clone(),
                    path: path.clone(),
                })
                .collect(),
            fonts: self
                .font_store
                .iter()
                .map(|(id, (path, name))| SaveAssetRefSnapshot {
                    id: Some(id.clone()),
                    name: name.clone(),
                    path: path.clone(),
                })
                .collect(),
            hud_images: self
                .hud_image_store
                .iter()
                .map(|(id, meta)| SaveAssetRefSnapshot {
                    id: Some(id.clone()),
                    name: meta.name.clone(),
                    path: meta.path.clone(),
                })
                .collect(),
            player_ui_text_boxes: self.export_player_ui_text_boxes_snapshot(),
            player_ui_buttons: self.export_player_ui_buttons_snapshot(),
            player_ui_images: self.export_player_ui_images_snapshot(),
            player_ui_objects: self.export_player_ui_objects_snapshot(),
            player_ui_text_inputs: self.export_player_ui_text_inputs_snapshot(),
            player_ui_ranges: self.export_player_ui_ranges_snapshot(),
            player_ui_selects: self.export_player_ui_selects_snapshot(),
            player_ui_radios: self.export_player_ui_radios_snapshot(),
            player_ui_life_bars: self.export_player_ui_life_bars_snapshot(),
            player_life: Some(self.player_life.snapshot()),
            template_content: self.template_content.clone(),
        }
    }

    fn export_player_ui_text_boxes_snapshot(&self) -> Vec<SavePlayerUiTextBoxSnapshot> {
        let mut out = Vec::new();
        for (key, boxes) in &self.ui_all_elements().text_boxes {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in boxes {
                out.push(SavePlayerUiTextBoxSnapshot {
                    scope: scope.to_string(),
                    screen_id: screen_id.to_string(),
                    id: b.id,
                    font_path: b.font_path.clone(),
                    font_name: b.font_name.clone(),
                    text: b.text.clone(),
                    text_color: b.text_color,
                    font_size: b.font_size,
                    center_x: b.center_x,
                    center_y: b.center_y,
                    width: b.width,
                    height: b.height,
                    source_aspect: b.source_aspect,
                    z_index: b.z_index,
                    locked: b.locked,
                    animations: b.animation_fields(),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.scope.as_str(), a.screen_id.as_str(), a.id).cmp(&(
                b.scope.as_str(),
                b.screen_id.as_str(),
                b.id,
            ))
        });
        out
    }

    fn export_player_ui_buttons_snapshot(&self) -> Vec<SavePlayerUiButtonSnapshot> {
        let mut out = Vec::new();
        for (key, buttons) in &self.ui_all_elements().buttons {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in buttons {
                out.push(SavePlayerUiButtonSnapshot {
                    scope: scope.to_string(),
                    screen_id: screen_id.to_string(),
                    id: b.id,
                    label: b.label.clone(),
                    role: b.role.clone(),
                    visible: b.visible,
                    script_rhai: b.script_rhai.clone(),
                    shape_type: b.shape_type.clone(),
                    round: b.round,
                    background_color: b.background_color,
                    texture_path: b.texture_path.clone(),
                    transparency_background: b.transparency_background,
                    text: b.text.clone(),
                    text_color: b.text_color,
                    transparency_text: b.transparency_text,
                    font_path: b.font_path.clone(),
                    font_name: b.font_name.clone(),
                    border_color: b.border_color,
                    border_weight: b.border_weight,
                    center_x: b.center_x,
                    center_y: b.center_y,
                    width: b.width,
                    height: b.height,
                    source_aspect: Some(b.source_aspect),
                    z_index: b.z_index,
                    locked: b.locked,
                    animations: b.animation_fields(),
                    hover_background_color: b.hover_background_color,
                    pressed_background_color: b.pressed_background_color,
                    hover_text_color: b.hover_text_color,
                    pressed_text_color: b.pressed_text_color,
                    hover_sound: b.hover_sound.clone(),
                    select_sound: b.select_sound.clone(),
                    font_size: b.font_size,
                    padding_x: b.padding_x,
                    padding_y: b.padding_y,
                });
            }
        }
        out.sort_by(|a, b| {
            (a.scope.as_str(), a.screen_id.as_str(), a.id).cmp(&(
                b.scope.as_str(),
                b.screen_id.as_str(),
                b.id,
            ))
        });
        out
    }

    fn export_player_ui_text_inputs_snapshot(&self) -> Vec<SavePlayerUiTextInputSnapshot> {
        let mut out = Vec::new();
        for (key, items) in &self.ui_all_elements().text_inputs {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in items {
                out.push(SavePlayerUiTextInputSnapshot {
                    scope: scope.to_string(),
                    screen_id: screen_id.to_string(),
                    id: b.id,
                    label: b.label.clone(),
                    visible: b.visible,
                    text: b.text.clone(),
                    placeholder: b.placeholder.clone(),
                    max_length: b.max_length,
                    read_only: b.read_only,
                    font_path: b.font_path.clone(),
                    font_name: b.font_name.clone(),
                    font_size: b.font_size,
                    padding_x: b.padding_x,
                    padding_y: b.padding_y,
                    center_x: b.center_x,
                    center_y: b.center_y,
                    width: b.width,
                    height: b.height,
                    source_aspect: Some(b.source_aspect),
                    z_index: b.z_index,
                    locked: b.locked,
                    animations: b.animation_fields(),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.scope.as_str(), a.screen_id.as_str(), a.id).cmp(&(
                b.scope.as_str(),
                b.screen_id.as_str(),
                b.id,
            ))
        });
        out
    }

    fn export_player_ui_ranges_snapshot(&self) -> Vec<SavePlayerUiRangeSnapshot> {
        let mut out = Vec::new();
        for (key, items) in &self.ui_all_elements().ranges {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in items {
                out.push(SavePlayerUiRangeSnapshot {
                    scope: scope.to_string(),
                    screen_id: screen_id.to_string(),
                    id: b.id,
                    label: b.label.clone(),
                    visible: b.visible,
                    value: b.value,
                    min: b.min,
                    max: b.max,
                    step: b.step,
                    center_x: b.center_x,
                    center_y: b.center_y,
                    width: b.width,
                    height: b.height,
                    source_aspect: Some(b.source_aspect),
                    z_index: b.z_index,
                    locked: b.locked,
                    animations: b.animation_fields(),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.scope.as_str(), a.screen_id.as_str(), a.id).cmp(&(
                b.scope.as_str(),
                b.screen_id.as_str(),
                b.id,
            ))
        });
        out
    }

    fn export_player_ui_selects_snapshot(&self) -> Vec<SavePlayerUiSelectSnapshot> {
        let mut out = Vec::new();
        for (key, items) in &self.ui_all_elements().selects {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in items {
                out.push(SavePlayerUiSelectSnapshot {
                    scope: scope.to_string(),
                    screen_id: screen_id.to_string(),
                    id: b.id,
                    label: b.label.clone(),
                    visible: b.visible,
                    options: b.options.clone(),
                    selected: b.selected,
                    font_path: b.font_path.clone(),
                    font_name: b.font_name.clone(),
                    font_size: b.font_size,
                    padding_x: b.padding_x,
                    padding_y: b.padding_y,
                    center_x: b.center_x,
                    center_y: b.center_y,
                    width: b.width,
                    height: b.height,
                    source_aspect: Some(b.source_aspect),
                    z_index: b.z_index,
                    locked: b.locked,
                    animations: b.animation_fields(),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.scope.as_str(), a.screen_id.as_str(), a.id).cmp(&(
                b.scope.as_str(),
                b.screen_id.as_str(),
                b.id,
            ))
        });
        out
    }

    fn export_player_ui_radios_snapshot(&self) -> Vec<SavePlayerUiRadioGroupSnapshot> {
        let mut out = Vec::new();
        for (key, items) in &self.ui_all_elements().radios {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in items {
                out.push(SavePlayerUiRadioGroupSnapshot {
                    scope: scope.to_string(),
                    screen_id: screen_id.to_string(),
                    id: b.id,
                    label: b.label.clone(),
                    visible: b.visible,
                    options: b.options.clone(),
                    selected: b.selected,
                    font_path: b.font_path.clone(),
                    font_name: b.font_name.clone(),
                    font_size: b.font_size,
                    padding_x: b.padding_x,
                    padding_y: b.padding_y,
                    center_x: b.center_x,
                    center_y: b.center_y,
                    width: b.width,
                    height: b.height,
                    source_aspect: Some(b.source_aspect),
                    z_index: b.z_index,
                    locked: b.locked,
                    animations: b.animation_fields(),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.scope.as_str(), a.screen_id.as_str(), a.id).cmp(&(
                b.scope.as_str(),
                b.screen_id.as_str(),
                b.id,
            ))
        });
        out
    }

    fn export_player_ui_images_snapshot(&self) -> Vec<SavePlayerUiImageSnapshot> {
        let mut out = Vec::new();
        for (key, images) in &self.ui_all_elements().images {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for img in images {
                out.push(SavePlayerUiImageSnapshot {
                    scope: scope.to_string(),
                    screen_id: screen_id.to_string(),
                    id: img.id,
                    image_path: img.image_path.clone(),
                    image_name: img.image_name.clone(),
                    center_x: img.center_x,
                    center_y: img.center_y,
                    width: img.width,
                    height: img.height,
                    source_aspect: img.source_aspect,
                    z_index: img.z_index,
                    locked: img.locked,
                    animations: img.animation_fields(),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.scope.as_str(), a.screen_id.as_str(), a.id).cmp(&(
                b.scope.as_str(),
                b.screen_id.as_str(),
                b.id,
            ))
        });
        out
    }

    fn export_player_ui_objects_snapshot(&self) -> Vec<SavePlayerUiObjectSnapshot> {
        let mut out = Vec::new();
        for (key, objects) in &self.ui_all_elements().objects {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for obj in objects {
                if obj.vertices.len() < 3 {
                    continue;
                }
                out.push(SavePlayerUiObjectSnapshot {
                    scope: scope.to_string(),
                    screen_id: screen_id.to_string(),
                    id: obj.id,
                    vertices: obj.vertices.clone(),
                    source_aspect: obj.source_aspect,
                    fill_color: obj.fill_color,
                    texture_path: obj.texture_path.clone(),
                    z_index: obj.z_index,
                    locked: obj.locked,
                    animations: obj.animation_fields(),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.scope.as_str(), a.screen_id.as_str(), a.id).cmp(&(
                b.scope.as_str(),
                b.screen_id.as_str(),
                b.id,
            ))
        });
        out
    }

    pub(crate) fn find_player_entity(&self) -> Option<u32> {
        if let Some(id) = self.player_entity
            && self.world.get::<Transform>(id).is_some()
        {
            return Some(id);
        }
        self.character_entities
            .iter()
            .copied()
            .find(|&id| self.is_player_entity(id))
    }

    fn build_entity_snapshot(
        &self,
        id: u32,
        t: &Transform,
        meta: &crate::engine2d::entity_save_meta::EntitySaveMeta,
    ) -> SaveEntitySnapshot {
        let physics_enabled = self.physics_2d.has_physics(id);
        let physics_type = if physics_enabled {
            Some(self.physics_2d.get_body_type(id).to_string())
        } else {
            None
        };
        let animations = {
            let list: Vec<SaveAnimationSnapshot> = self
                .animations
                .get(&id)
                .map(|map| {
                    map.iter()
                        .map(|(anim_name, anim)| self.animation_to_snapshot(id, anim_name, anim))
                        .collect()
                })
                .unwrap_or_default();
            if list.is_empty() { None } else { Some(list) }
        };
        let scripts = {
            let list: Vec<SaveScriptSnapshot> = self
                .save_registry
                .script_sources
                .get(&id)
                .map(|sources| {
                    sources
                        .iter()
                        .map(|s| SaveScriptSnapshot {
                            id: s.id.clone(),
                            name: s.name.clone(),
                            source: s.source.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if list.is_empty() { None } else { Some(list) }
        };
        let control_bindings = self.control_bindings_by_entity.get(&id).cloned();
        SaveEntitySnapshot {
            id,
            name: self.entity_display_name(id),
            kind: meta.kind.clone(),
            path: meta.path.clone(),
            position: t.position.to_array(),
            rotation: [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
            scale: t.scale.to_array(),
            physics_enabled: Some(physics_enabled),
            physics_type,
            points: meta.points,
            animations,
            scripts,
            control_bindings,
            visual_model_path: meta.visual_model_path.clone(),
            projectile: if meta.kind == "projectile" {
                Some(self.projectile_config_for(id))
            } else {
                None
            },
            hardness: self.entity_hardness_for(id),
        }
    }

    fn build_player_entity_snapshot(&self, id: u32) -> Option<SaveEntitySnapshot> {
        let t = self.world.get::<Transform>(id)?;
        let path = self
            .save_registry
            .meta
            .get(&id)
            .map(|m| m.path.clone())
            .or_else(|| {
                self.world
                    .get::<crate::engine2d::config_2d::CharacterMarker>(id)
                    .map(|c| c.path.clone())
            })
            .unwrap_or_else(|| "[Player]".to_string());
        let meta = crate::engine2d::entity_save_meta::EntitySaveMeta {
            kind: "character".to_string(),
            path,
            visual_model_path: self
                .save_registry
                .meta
                .get(&id)
                .and_then(|m| m.visual_model_path.clone()),
            points: None,
        };
        Some(self.build_entity_snapshot(id, t, &meta))
    }

    fn build_player_transform_snapshot(&self, id: u32) -> Option<SavePlayerTransformSnapshot> {
        let t = self.world.get::<Transform>(id)?;
        let control_bindings = self.control_bindings_by_entity.get(&id).cloned();
        let visual_model_path = self
            .save_registry
            .meta
            .get(&id)
            .and_then(|m| m.visual_model_path.clone());

        Some(SavePlayerTransformSnapshot {
            position: t.position.to_array(),
            scale: t.scale.to_array(),
            yaw: 0.0,
            pitch: 0.0,
            fov_y: 0.0,
            frustum_distance: 0.0,
            visual_model_path,
            control_bindings,
        })
    }

    fn animation_to_snapshot(
        &self,
        entity_id: u32,
        animation_id: &str,
        anim: &AnimationState,
    ) -> SaveAnimationSnapshot {
        let is_default = self
            .default_animation_by_entity
            .get(&entity_id)
            .map(|d| d == animation_id)
            .unwrap_or(false);
        animation_snapshot(animation_id, anim, is_default)
    }
}

fn animation_snapshot(
    animation_id: &str,
    anim: &AnimationState,
    is_default: bool,
) -> SaveAnimationSnapshot {
    // Autoría del sprite (no la dirección runtime del personaje al guardar).
    // manifiesto facing_right=true → arte dibujado mirando derecha → flip_horizontal=false en motor.
    let facing_right = Some(!anim.flip_horizontal);

    SaveAnimationSnapshot {
        id: animation_id.to_string(),
        name: anim.name.clone(),
        fps: anim.fps,
        loop_: anim.loop_,
        is_default: if is_default { Some(true) } else { None },
        facing_right,
        logical_w: anim.logical_w,
        logical_h: anim.logical_h,
        audio_id: anim.audio_id.clone(),
        frames: anim
            .frames
            .iter()
            .map(|f| {
                let (pivot_x, pivot_y) = f.resolved_pivot(anim.logical_w, anim.logical_h);
                SaveAnimationFrameSnapshot {
                    path: f.path.clone(),
                    pivot_x,
                    pivot_y,
                    src_x: f.src_x,
                    src_y: f.src_y,
                    src_w: f.src_w,
                    src_h: f.src_h,
                }
            })
            .collect(),
        scripts: anim
            .scripts
            .iter()
            .map(|s| SaveScriptSnapshot {
                id: s.id.clone(),
                name: s.name.clone(),
                source: s.source.clone(),
            })
            .collect(),
        is_cancelable: if anim.is_cancelable { Some(true) } else { None },
        root_motion: None,
    }
}

#[cfg(test)]
mod tests {
    use crate::engine2d::engine::AnimationState;
    use crate::engine2d::ipc::SaveSceneSnapshotPayload;

    fn sample_save_payload() -> SaveSceneSnapshotPayload {
        serde_json::from_value(serde_json::json!({
            "world": {
                "world_width": 100.0,
                "world_height": 50.0,
                "world_depth": 0.0,
                "grid_visible": true,
                "grid_cell_size": 1.0,
                "gravity": 15.0,
                "target_fps": 60
            },
            "entities": [{
                "id": 5,
                "name": "Hero",
                "kind": "character",
                "path": "[Player]",
                "position": [1.0, 2.0, 0.0],
                "rotation": [0.0, 0.0, 0.0, 1.0],
                "scale": [1.0, 1.0, 1.0],
                "scripts": [{ "id": "scr_1", "name": "move.rhai", "source": "fn tick() { move_forward(); }" }]
            }],
            "sprites": [],
            "models": [],
            "sounds": [],
            "backgrounds": [],
            "player_ui_text_inputs": [],
            "player_ui_ranges": [],
            "player_ui_selects": [],
            "player_ui_radios": [],
            "player_ui_life_bars": []
        }))
        .expect("snapshot 2D de muestra")
    }

    #[test]
    fn save_payload_roundtrips_with_the_versioned_format() {
        let payload = sample_save_payload();
        let bytes = rai_engine_core::save_format::encode(&payload).expect("encode snapshot");
        let decoded: SaveSceneSnapshotPayload =
            rai_engine_core::save_format::decode(&bytes).expect("decode snapshot");
        assert_eq!(
            serde_json::to_value(&decoded).expect("decoded json"),
            serde_json::to_value(&payload).expect("payload json")
        );
    }

    #[test]
    fn animation_snapshot_keeps_its_audio_id() {
        let anim = AnimationState {
            name: "Attack".to_string(),
            frames: Vec::new(),
            fps: 12,
            loop_: false,
            flip_horizontal: false,
            audio_id: Some("snd_saved".to_string()),
            audio_decoded: None,
            logical_w: 64,
            logical_h: 64,
            scripts: Vec::new(),
            is_cancelable: true,
        };
        let snapshot = super::animation_snapshot("anim_saved", &anim, false);
        assert_eq!(snapshot.audio_id.as_deref(), Some("snd_saved"));
    }
}
