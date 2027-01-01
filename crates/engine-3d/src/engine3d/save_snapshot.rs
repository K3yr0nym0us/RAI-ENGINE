use rai_engine_core::logging::short_value;

use crate::engine3d::assets::registry::relative_manifest_path_for;
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{
    EngineEvent, SaveAssetRefSnapshot, SavePlayerUiTextBoxSnapshot, SaveSceneSnapshotPayload,
    SaveWorldSnapshot, send_event, try_send_save_snapshot,
};
use crate::engine3d::save_entity_3d::{
    build_config_camera_snapshot, build_config_editor_camera_snapshot, build_entity_3d_snapshot,
    build_player_snapshot,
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

    pub fn build_save_scene_snapshot(&self) -> SaveSceneSnapshotPayload {
        let player_id = self.play_character_entity;
        let editor_camera_id = self.editor_camera_entity;
        let mut entities = Vec::new();

        for (id, _name) in self.world.query::<crate::engine3d::ecs::NameComponent>() {
            if player_id == Some(id) || editor_camera_id == Some(id) {
                continue;
            }
            let Some(meta) = self.resolve_entity_save_meta(id) else {
                continue;
            };
            if self.is_runtime_projectile(id) {
                continue;
            }
            let Some(t) = self.world.get::<crate::engine3d::ecs::Transform>(id) else {
                continue;
            };
            entities.push(build_entity_3d_snapshot(self, id, &meta, t));
        }

        entities.sort_by_key(|e| e.id);

        SaveSceneSnapshotPayload {
            world: SaveWorldSnapshot {
                world_radius: self.world_bounds_3d.radius(),
                world_width: self.world_bounds_3d.width(),
                world_height: self.world_bounds_3d.height,
                world_depth: self.world_bounds_3d.depth(),
                world_center_x: self.world_bounds_3d.center().x,
                world_center_z: self.world_bounds_3d.center().z,
                grid_visible: self.grid_config.visible,
                grid_cell_size: self.grid_config.cell_size,
                gravity: self.physics.gravity_magnitude(),
                target_fps: self.target_fps,
                light_ambient: Some(self.directional_light_ambient),
                light_intensity: Some(self.light_intensity),
                shadow_darkness: Some(self.shadow_darkness),
                sun_cycle_enabled: Some(self.sun_cycle_enabled),
                sun_hidden: Some(self.sun_hidden),
                sun_rise_cardinal: Some(self.sun_rise_cardinal.as_str().to_string()),
                sun_cycle_day: Some(
                    self.sun_cycle_day_secs
                        / crate::engine3d::config_3d::directional_light::SUN_CYCLE_SECONDS_PER_UNIT,
                ),
                sun_cycle_night: Some(
                    self.sun_cycle_night_secs
                        / crate::engine3d::config_3d::directional_light::SUN_CYCLE_SECONDS_PER_UNIT,
                ),
                sun_cycle_phase: Some(self.sun_authored_phase),
                graphics_texture_tier: Some(self.graphics_texture_tier.wire().to_string()),
                reflection_tier: Some(self.reflection_tier.wire().to_string()),
                reflection_mode: Some(self.reflection_mode.wire().to_string()),
                rt_tier: Some(self.rt_tier.wire().to_string()),
                reflection_probes: Some(self.reflection_probes_enabled),
                shadow_tier: Some(self.shadow_tier.wire().to_string()),
                msaa_tier: Some(self.msaa_tier.wire().to_string()),
                ssaa_tier: Some(self.ssaa_tier.wire().to_string()),
                taa_enabled: Some(self.taa_enabled),
                taa_blend: Some(self.taa_blend),
                taa_jitter_scale: Some(self.taa_jitter_scale),
                model_lod_enabled: Some(self.model_lod_enabled),
                model_lod1_distance_m: Some(self.model_lod1_distance_m),
                model_lod2_distance_m: Some(self.model_lod2_distance_m),
                particles: Some({
                    let mut snapshot = self.particles.export();
                    self.water_export_into(&mut snapshot.emitters);
                    snapshot
                }),
            },
            background_path: self.background_path.clone(),
            entities,
            player: build_player_snapshot(self),
            config_camera: build_config_camera_snapshot(self),
            config_editor_camera: build_config_editor_camera_snapshot(self),
            camera2d: None,
            sprites: Vec::new(),
            piece_animations: self.piece_clips.clone(),
            other_scenes: Vec::new(),
            models: self
                .model_store
                .iter()
                .filter_map(|(path, entry)| {
                    let model_id = entry.model_id.as_ref()?;
                    let reg = self.imported_model_registry.get(model_id)?;
                    if !reg.state.is_usable() {
                        return None;
                    }
                    if !reg.raiasset_path.is_file() {
                        log::warn!(
                            "[save] biblioteca omitida (sin .raiasset): {} ({})",
                            short_value(&entry.name, 80),
                            short_value(model_id, 80)
                        );
                        return None;
                    }
                    Some(SaveAssetRefSnapshot {
                        id: None,
                        name: entry.name.clone(),
                        path: path.clone(),
                        category: entry.category.clone(),
                        model_id: Some(model_id.clone()),
                        asset: Some(relative_manifest_path_for(&reg.raiasset_path, model_id)),
                        global: self.globalized_models.contains(model_id).then_some(true),
                    })
                })
                .collect(),
            sounds: self
                .sound_store
                .iter()
                .map(|(id, (path, name))| SaveAssetRefSnapshot {
                    id: Some(id.clone()),
                    name: name.clone(),
                    path: path.clone(),
                    category: None,
                    model_id: None,
                    asset: None,
                    global: None,
                })
                .collect(),
            backgrounds: self
                .background_store
                .iter()
                .map(|(id, (path, name))| SaveAssetRefSnapshot {
                    id: Some(id.clone()),
                    name: name.clone(),
                    path: path.clone(),
                    category: None,
                    model_id: None,
                    asset: None,
                    global: None,
                })
                .collect(),
            fonts: self
                .font_store
                .iter()
                .map(|(id, (path, name))| SaveAssetRefSnapshot {
                    id: Some(id.clone()),
                    name: name.clone(),
                    path: path.clone(),
                    category: None,
                    model_id: None,
                    asset: None,
                    global: None,
                })
                .collect(),
            hud_images: self
                .hud_image_store
                .iter()
                .map(|(id, meta)| SaveAssetRefSnapshot {
                    id: Some(id.clone()),
                    name: meta.name.clone(),
                    path: meta.path.clone(),
                    category: None,
                    model_id: None,
                    asset: None,
                    global: None,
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
            world_gen_3d: self.build_world_gen_3d_snapshot(),
            template_content: self.template_content.clone(),
        }
    }

    /// Sección `worldGen3d` del snapshot: config, reglas de scatter y
    /// colocaciones de blueprints. `None` si no hay mundo generado.
    fn build_world_gen_3d_snapshot(&self) -> Option<serde_json::Value> {
        let config: serde_json::Value = self
            .worldgen
            .config_json
            .as_deref()
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or(serde_json::Value::Null);
        if config.is_null() && self.worldgen.terrain_edits.is_empty() {
            return None;
        }
        let scatter_rules: Vec<serde_json::Value> = self
            .worldgen
            .scatter_rules
            .iter()
            .map(|rule| (&rule.0, &rule.1))
            // Saved while inserting: the queued requests keep their rules too.
            .chain(
                self.worldgen
                    .scatter_requests
                    .iter()
                    .filter(|request| {
                        !self
                            .worldgen
                            .scatter_rules
                            .iter()
                            .any(|(id, _)| *id == request.blueprint_id)
                    })
                    .map(|request| (&request.blueprint_id, &request.rules_json)),
            )
            .filter_map(|(id, json)| {
                let mut value: serde_json::Value = serde_json::from_str(json).ok()?;
                if value.get("blueprintId").is_none() {
                    value["blueprintId"] = serde_json::Value::String(id.clone());
                }
                Some(value)
            })
            .collect();
        let placements: Vec<serde_json::Value> = self
            .worldgen
            .placements
            .iter()
            .map(|p| {
                serde_json::json!({
                    "blueprintId": p.blueprint_id,
                    "position": p.position,
                    "rotation": p.rotation,
                    "scale": p.scale,
                })
            })
            .collect();
        let terraform_edits: Vec<serde_json::Value> = self
            .worldgen
            .terrain_edits
            .iter()
            .map(|stroke| serde_json::to_value(stroke).unwrap_or(serde_json::json!([])))
            .collect();
        Some(serde_json::json!({
            "config": config,
            "scatterRules": scatter_rules,
            "placements": placements,
            "terraformEdits": terraform_edits,
        }))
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

    fn export_player_ui_buttons_snapshot(
        &self,
    ) -> Vec<crate::engine3d::ipc::SavePlayerUiButtonSnapshot> {
        let mut out = Vec::new();
        for (key, buttons) in &self.ui_all_elements().buttons {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in buttons {
                out.push(crate::engine3d::ipc::SavePlayerUiButtonSnapshot {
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

    fn export_player_ui_text_inputs_snapshot(
        &self,
    ) -> Vec<crate::engine3d::ipc::SavePlayerUiTextInputSnapshot> {
        let mut out = Vec::new();
        for (key, items) in &self.ui_all_elements().text_inputs {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in items {
                out.push(crate::engine3d::ipc::SavePlayerUiTextInputSnapshot {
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

    fn export_player_ui_ranges_snapshot(
        &self,
    ) -> Vec<crate::engine3d::ipc::SavePlayerUiRangeSnapshot> {
        let mut out = Vec::new();
        for (key, items) in &self.ui_all_elements().ranges {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in items {
                out.push(crate::engine3d::ipc::SavePlayerUiRangeSnapshot {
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

    fn export_player_ui_selects_snapshot(
        &self,
    ) -> Vec<crate::engine3d::ipc::SavePlayerUiSelectSnapshot> {
        let mut out = Vec::new();
        for (key, items) in &self.ui_all_elements().selects {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in items {
                out.push(crate::engine3d::ipc::SavePlayerUiSelectSnapshot {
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

    fn export_player_ui_radios_snapshot(
        &self,
    ) -> Vec<crate::engine3d::ipc::SavePlayerUiRadioGroupSnapshot> {
        let mut out = Vec::new();
        for (key, items) in &self.ui_all_elements().radios {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for b in items {
                out.push(crate::engine3d::ipc::SavePlayerUiRadioGroupSnapshot {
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

    fn export_player_ui_images_snapshot(
        &self,
    ) -> Vec<crate::engine3d::ipc::SavePlayerUiImageSnapshot> {
        let mut out = Vec::new();
        for (key, images) in &self.ui_all_elements().images {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for img in images {
                out.push(crate::engine3d::ipc::SavePlayerUiImageSnapshot {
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

    fn export_player_ui_objects_snapshot(
        &self,
    ) -> Vec<crate::engine3d::ipc::SavePlayerUiObjectSnapshot> {
        let mut out = Vec::new();
        for (key, objects) in &self.ui_all_elements().objects {
            let Some((scope, screen_id)) = key.split_once(':') else {
                continue;
            };
            for obj in objects {
                if obj.vertices.len() < 3 {
                    continue;
                }
                out.push(crate::engine3d::ipc::SavePlayerUiObjectSnapshot {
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

    pub fn animation_to_snapshot(
        &self,
        entity_id: u32,
        animation_id: &str,
        anim: &crate::engine3d::engine::AnimationState,
    ) -> crate::engine3d::ipc::SaveAnimationSnapshot {
        let is_default = self
            .default_animation_by_entity
            .get(&entity_id)
            .map(|d| d == animation_id)
            .unwrap_or(false);
        let root_motion = self
            .root_motion_by_clip
            .get(&entity_id)
            .and_then(|by_name| by_name.get(animation_id))
            .copied()
            .filter(|&enabled| enabled);
        animation_snapshot(animation_id, anim, is_default, root_motion)
    }
}

fn animation_snapshot(
    animation_id: &str,
    anim: &crate::engine3d::engine::AnimationState,
    is_default: bool,
    root_motion: Option<bool>,
) -> crate::engine3d::ipc::SaveAnimationSnapshot {
    use crate::engine3d::ipc::{
        SaveAnimationFrameSnapshot, SaveAnimationSnapshot, SaveScriptSnapshot,
    };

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
                let (px, py) = f.resolved_pivot(anim.logical_w, anim.logical_h);
                SaveAnimationFrameSnapshot {
                    path: f.path.clone(),
                    pivot_x: px,
                    pivot_y: py,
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
        embedded_in_model: None,
        root_motion,
    }
}

#[cfg(test)]
mod tests {
    use crate::engine3d::ipc::SaveSceneSnapshotPayload;

    fn sample_save_payload() -> SaveSceneSnapshotPayload {
        serde_json::from_value(serde_json::json!({
            "world": {
                "world_radius": 50.0,
                "world_width": 100.0,
                "world_height": 20.0,
                "world_depth": 100.0,
                "grid_visible": true,
                "grid_cell_size": 1.0,
                "gravity": 15.0,
                "target_fps": 60
            },
            "entities": [{
                "id": 3,
                "name": "Hero",
                "category": "character",
                "model": "[Player]",
                "position": [1.0, 2.0, 3.0],
                "rotation": [0.0, 0.0, 0.0, 1.0],
                "scale": [1.0, 1.0, 1.0],
                "colision": true,
                "scripts": [{ "id": "scr_move", "name": "move.rhai", "source": "fn tick() { move_forward(); }" }]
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
        .expect("snapshot 3D de muestra")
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
        let anim = crate::engine3d::engine::AnimationState {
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
        let snapshot = super::animation_snapshot("anim_saved", &anim, false, None);
        assert_eq!(snapshot.audio_id.as_deref(), Some("snd_saved"));
    }
}
