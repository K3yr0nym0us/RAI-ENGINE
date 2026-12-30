//! Box/figure shapes: editor and user primitives, procedural mesh textures
//! and live box-shape snapshots.

use super::*;

use crate::engine3d::config_3d::box_shape_sync;

impl State {
    /// Keeps a figure's persisted shape size, real-size tiling and GPU mesh in
    /// sync with its transform scale after a persistent transform change.
    /// Returns `true` when the shape snapshot changed.
    pub(crate) fn sync_box_shape_with_transform(
        &mut self,
        id: crate::engine3d::ecs::EntityId,
    ) -> bool {
        if self.preview_playing || self.is_play_controller_active() {
            return false;
        }
        let Some(scale) = self
            .world
            .get::<crate::engine3d::ecs::Transform>(id)
            .map(|t| t.scale.to_array())
        else {
            return false;
        };
        let Some(mut shape) = self.save_registry.meta.get(&id).and_then(|meta| {
            if meta.merged_mesh.is_some() {
                None
            } else {
                meta.box_shape.clone()
            }
        }) else {
            return false;
        };
        let previous_repeat = shape.texture_repeat;
        if !box_shape_sync::resize_box_shape_to_scale(&mut shape, scale) {
            return false;
        }
        let Some(meta) = self.save_registry.meta.get_mut(&id) else {
            return false;
        };
        meta.box_shape = Some(shape.clone());
        if shape.texture_repeat != previous_repeat {
            let (mesh_idx, tex_idx) = self.ensure_box_shape_gpu_assets(&shape);
            if let Some(mesh) = self
                .world
                .get_mut::<crate::engine3d::ecs::MeshComponent>(id)
            {
                mesh.mesh_idx = mesh_idx;
                mesh.tex_idx = tex_idx;
            } else {
                self.world.insert(
                    id,
                    crate::engine3d::ecs::MeshComponent { mesh_idx, tex_idx },
                );
            }
        }
        if self.selected_entity == Some(id) {
            self.send_entity_selected_event(id);
        }
        true
    }

    /// Mesh + textura 1×1 compartidos para cajas del editor (`[EditorBox]`).
    pub fn ensure_editor_box_gpu_assets(&mut self) -> (usize, usize) {
        if let (Some(mesh_idx), Some(tex_idx)) = (self.editor_box_mesh_idx, self.editor_box_tex_idx)
        {
            return (mesh_idx, tex_idx);
        }
        let mesh_idx = self.meshes.len();
        self.meshes
            .push(crate::engine3d::mesh::create_cube(&self.vulkan));
        let white_px = [255u8, 255, 255, 255];
        let tex_idx = self.tex_layers.len();
        let block_layer = self
            .texture_array
            .pack(&self.vulkan, &white_px, 1, 1)
            .unwrap();
        self.tex_layers.push(block_layer);
        self.editor_box_mesh_idx = Some(mesh_idx);
        self.editor_box_tex_idx = Some(tex_idx);
        (mesh_idx, tex_idx)
    }

    /// Cubo del editor (muros/cajas de plantilla demo) sin archivo `.glb`.
    /// Usa marcador demo `[EditorBox]`: se excluye del guardado y «Limpiar escena» lo elimina.
    pub fn spawn_editor_box(
        &mut self,
        name: &str,
        position: [f32; 3],
        scale: [f32; 3],
    ) -> EntityId {
        self.spawn_box_entity(name, position, scale, "[EditorBox]", None, None, None)
    }

    /// Cubo creado por comando/editor/MCP: contenido de escena persistible (no demo).
    pub fn spawn_user_box(&mut self, name: &str, position: [f32; 3], scale: [f32; 3]) -> EntityId {
        let shape = crate::engine3d::ipc::BoxShapeSnapshot {
            width: scale[0].abs().max(0.05),
            height: scale[1].abs().max(0.05),
            depth: scale[2].abs().max(0.05),
            ..Default::default()
        };
        self.spawn_user_box_with_shape(name, position, [0.0, 0.0, 0.0, 1.0], shape)
    }

    /// Crea una primitiva de usuario con forma/skin/rotacion persistibles.
    pub fn spawn_user_box_with_shape(
        &mut self,
        name: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        shape: crate::engine3d::ipc::BoxShapeSnapshot,
    ) -> EntityId {
        let scale = [
            shape.width.abs().max(0.05),
            shape.height.abs().max(0.05),
            shape.depth.abs().max(0.05),
        ];
        let id = self.spawn_box_entity(name, position, scale, "[Box]", None, Some(shape), None);
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.rotation = glam::Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3])
                .normalize();
        }
        id
    }

    /// Spawns a figure using GPU assets already built for a blueprint part.
    pub(crate) fn spawn_cached_box_shape(
        &mut self,
        name: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        shape: crate::engine3d::ipc::BoxShapeSnapshot,
        entity_category: Option<String>,
        assets: (usize, usize),
    ) -> EntityId {
        let scale = [
            shape.width.abs().max(0.05),
            shape.height.abs().max(0.05),
            shape.depth.abs().max(0.05),
        ];
        let id = self.spawn_box_entity(
            name,
            position,
            scale,
            "[Box]",
            entity_category,
            Some(shape),
            Some(assets),
        );
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.rotation = glam::Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3])
                .normalize();
        }
        id
    }

    fn spawn_box_entity(
        &mut self,
        name: &str,
        position: [f32; 3],
        scale: [f32; 3],
        path_marker: &str,
        entity_category: Option<String>,
        box_shape: Option<crate::engine3d::ipc::BoxShapeSnapshot>,
        prebuilt_assets: Option<(usize, usize)>,
    ) -> EntityId {
        let label = self
            .resolve_entity_display_name(name, rai_engine_core::editor_defaults::entity_label::BOX);
        let box_shape = if let Some(mut shape) = box_shape {
            shape.color[3] = crate::engine3d::mesh::figure_glass_alpha(shape.color[3]);
            self.resolve_box_shape_texture(&mut shape);
            Some(shape)
        } else {
            None
        };
        let (block_mesh_idx, block_tex_idx) = if let Some(assets) = prebuilt_assets {
            assets
        } else if let Some(shape) = box_shape.as_ref() {
            self.ensure_box_shape_gpu_assets(shape)
        } else {
            self.ensure_editor_box_gpu_assets()
        };

        let id = self.world.spawn(Some(&label));
        self.world.insert(
            id,
            MeshComponent {
                mesh_idx: block_mesh_idx,
                tex_idx: block_tex_idx,
            },
        );
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = glam::Vec3::from_array(position);
            t.scale = glam::Vec3::from_array(scale);
        }
        let half = [scale[0] * 0.5, scale[1] * 0.5, scale[2] * 0.5];
        let requested_collision = box_shape.as_ref().map(|s| s.collision).unwrap_or(true);
        let shape_kind = box_shape
            .as_ref()
            .map(|s| crate::engine3d::mesh::BoxShapeKind::parse(&s.shape));
        let collision = requested_collision
            && shape_kind
                .map(|k| k.uses_simple_box_collider())
                .unwrap_or(true);
        if collision {
            self.physics
                .set_entity_physics(id, true, "static", position, half);
        } else {
            self.physics.remove_entity_body(id);
        }
        // Persist requested collision; hollow shapes remain passable through openings.
        self.entity_colision.insert(
            id,
            requested_collision
                && shape_kind
                    .map(|k| k.uses_simple_box_collider())
                    .unwrap_or(true),
        );
        self.scenario_entities.push(id);
        let meta = EntitySaveMeta {
            kind: "model".to_string(),
            path: path_marker.to_string(),
            visual_model_path: None,
            entity_category,
            box_shape,
            merged_mesh: None,
        };
        self.save_registry.register_meta(id, meta);
        self.push_remove_entity_undo(id);
        id
    }

    pub(crate) fn ensure_box_shape_gpu_assets(
        &mut self,
        shape: &crate::engine3d::ipc::BoxShapeSnapshot,
    ) -> (usize, usize) {
        let kind = crate::engine3d::mesh::BoxShapeKind::parse(&shape.shape);
        let mesh_idx = self.meshes.len();
        self.meshes.push(crate::engine3d::mesh::create_shape_mesh(
            &self.vulkan,
            kind,
            shape.texture_repeat,
            shape.steps,
        ));
        let tex_idx = self.ensure_box_shape_texture(shape);
        (mesh_idx, tex_idx)
    }

    pub(crate) fn ensure_box_shape_texture(
        &mut self,
        shape: &crate::engine3d::ipc::BoxShapeSnapshot,
    ) -> usize {
        // The colour texture stays opaque: glass transparency travels per entity
        // in `BoxShapeSnapshot::color[3]` (`InstanceData::flag_pad.y`), so shared
        // texture paths can still have different transparency.
        let opaque_color = [shape.color[0], shape.color[1], shape.color[2], 1.0];
        if let Some(path) = shape
            .texture_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            && let Some(tex) = self.load_box_texture_from_path(path, opaque_color)
        {
            return tex;
        }
        let rgba = [
            (shape.color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (shape.color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (shape.color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            255,
        ];
        let tex_idx = self.tex_layers.len();
        let layer = self
            .texture_array
            .pack(&self.vulkan, &rgba, 1, 1)
            .unwrap_or_else(|_| self.ensure_editor_box_gpu_assets().1 as u32);
        self.tex_layers.push(layer);
        tex_idx
    }

    pub(crate) fn resolve_shape_texture_tier_path(
        path: &std::path::Path,
        desired: u32,
    ) -> std::path::PathBuf {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            return path.to_path_buf();
        };
        if stem
            .rsplit_once("_t")
            .is_some_and(|(_, n)| n.parse::<u32>().is_ok())
        {
            return path.to_path_buf();
        }
        let Some(dir) = path.parent() else {
            return path.to_path_buf();
        };
        let mut available: Vec<(u32, std::path::PathBuf)> = [512u32, 1024, 2048, 4096]
            .into_iter()
            .filter_map(|side| {
                let candidate = dir.join(format!("{stem}_t{side}.raiasset"));
                candidate.is_file().then_some((side, candidate))
            })
            .collect();
        available.sort_by_key(|(side, _)| *side);
        if let Some((_, p)) = available.iter().find(|(side, _)| *side == desired) {
            return p.clone();
        }
        if let Some((_, p)) = available.iter().find(|(side, _)| *side > desired) {
            return p.clone();
        }
        if let Some((_, p)) = available.iter().rev().find(|(side, _)| *side < desired) {
            return p.clone();
        }
        path.to_path_buf()
    }

    pub(crate) fn resolve_shape_texture_path(&self, path: &str) -> Option<std::path::PathBuf> {
        let raw = std::path::PathBuf::from(path);
        if raw.is_absolute() {
            return raw.is_file().then_some(raw);
        }
        let rel = path.replace('\\', "/");
        let rel_path = std::path::PathBuf::from(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Some(extract_dir) = rai_engine_core::startup_config::extract_dir() {
            let candidate = std::path::PathBuf::from(&extract_dir).join(&rel_path);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    /// Turns a picked texture (library reference or external image) into a
    /// project-relative copy. A library reference with the default `[1, 1]`
    /// repeat also gets the tiling of the material's real-world size.
    pub(crate) fn resolve_box_shape_texture(
        &self,
        shape: &mut crate::engine3d::ipc::BoxShapeSnapshot,
    ) {
        let Some(path) = shape.texture_path.clone() else {
            return;
        };
        if let Some(id) = path
            .trim()
            .strip_prefix(rai_engine_core::texture_library::REFERENCE_PREFIX)
        {
            if let Some(material) = rai_engine_core::texture_library::material_for_reference(&path)
                && shape.texture_repeat == [1.0, 1.0]
            {
                shape.texture_repeat = rai_engine_core::texture_library::default_repeat(
                    &shape.shape,
                    [shape.width, shape.height, shape.depth],
                    material.tile_meters,
                );
            }
            shape.texture_path = Self::import_library_texture(&path);
            if shape.texture_path.is_none() {
                log::warn!("Textura de librería no disponible: {id}");
            }
        } else if let Some(imported) = self.import_box_shape_texture_if_external(&path) {
            shape.texture_path = Some(imported);
        }
    }

    /// Project-relative path of a library material. The files are prepared in
    /// the background; figures show their colour until then.
    fn import_library_texture(reference: &str) -> Option<String> {
        let material = rai_engine_core::texture_library::material_for_reference(reference)?;
        let extract = Self::shape_texture_project_dir()?;
        let relative = material.project_path();
        if !extract.join(&relative).is_file() {
            material.sources()?;
            crate::engine3d::assets::library_cook::request_install(material, &extract);
        }
        Some(relative)
    }

    pub(crate) fn shape_texture_project_dir() -> Option<std::path::PathBuf> {
        rai_engine_core::startup_config::extract_dir().map(std::path::PathBuf::from)
    }

    /// Imports an external absolute image into the project as a tiered shape texture.
    /// Returns the imported project-relative path when import happened.
    pub fn import_box_shape_texture_if_external(&self, path: &str) -> Option<String> {
        let raw = std::path::PathBuf::from(path);
        if !raw.is_absolute() || !raw.is_file() {
            return None;
        }
        let ext = raw
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "raiasset" {
            return None;
        }
        // A user texture keeps everything made from it in its own folder.
        if rai_engine_core::texture_refs::user_texture_folder(path).is_some() {
            return crate::engine3d::assets::shape_texture::bake_user_shape_texture(&raw)
                .inspect_err(|error| log::warn!("{path}: {error}"))
                .ok()
                .and_then(|baked| {
                    rai_engine_core::texture_refs::user_texture_rel(&baked.to_string_lossy())
                });
        }
        let extract = Self::shape_texture_project_dir()?;
        if raw.starts_with(&extract) {
            return None;
        }
        let imported =
            crate::engine3d::assets::shape_texture::import_shape_texture_raiasset(&raw, &extract)
                .ok()?;
        Some(imported.relative_path)
    }

    pub(crate) fn capture_box_shape_undo_snapshot(
        &self,
        id: crate::engine3d::ecs::EntityId,
    ) -> Option<(crate::engine3d::ipc::BoxShapeSnapshot, [f32; 3])> {
        let meta = self.save_registry.meta.get(&id)?;
        let shape = meta.box_shape.clone()?;
        let scale = self
            .world
            .get::<crate::engine3d::ecs::Transform>(id)
            .map(|t| t.scale.to_array())
            .unwrap_or([shape.width, shape.height, shape.depth]);
        Some((shape, scale))
    }

    pub(crate) fn apply_box_shape_snapshot(
        &mut self,
        id: crate::engine3d::ecs::EntityId,
        mut shape: crate::engine3d::ipc::BoxShapeSnapshot,
        before_scale: [f32; 3],
        emit_selected: bool,
    ) {
        if self
            .world
            .get::<crate::engine3d::ecs::Transform>(id)
            .is_none()
        {
            return;
        }
        shape.width = shape.width.abs().max(0.05);
        shape.height = shape.height.abs().max(0.05);
        shape.depth = shape.depth.abs().max(0.05);
        shape.texture_repeat[0] = shape.texture_repeat[0].abs().max(0.01);
        shape.texture_repeat[1] = shape.texture_repeat[1].abs().max(0.01);
        shape.steps = shape.steps.clamp(1, 64);
        shape.color[3] = crate::engine3d::mesh::figure_glass_alpha(shape.color[3]);
        if let Some(previous) = self
            .save_registry
            .meta
            .get(&id)
            .and_then(|meta| meta.box_shape.clone())
        {
            box_shape_sync::resize_box_shape_after_snapshot_edit(&mut shape, &previous);
        }

        self.resolve_box_shape_texture(&mut shape);
        let (mesh_idx, tex_idx) = self.ensure_box_shape_gpu_assets(&shape);
        if let Some(mesh) = self
            .world
            .get_mut::<crate::engine3d::ecs::MeshComponent>(id)
        {
            mesh.mesh_idx = mesh_idx;
            mesh.tex_idx = tex_idx;
        } else {
            self.world.insert(
                id,
                crate::engine3d::ecs::MeshComponent { mesh_idx, tex_idx },
            );
        }

        if let Some(t) = self.world.get_mut::<crate::engine3d::ecs::Transform>(id) {
            // Preserve sign/axis intent? shapes use positive dimensions; keep previous sign as fallback.
            let sx = if before_scale[0].is_sign_negative() {
                -1.0
            } else {
                1.0
            };
            let sy = if before_scale[1].is_sign_negative() {
                -1.0
            } else {
                1.0
            };
            let sz = if before_scale[2].is_sign_negative() {
                -1.0
            } else {
                1.0
            };
            t.scale = glam::Vec3::new(shape.width * sx, shape.height * sy, shape.depth * sz);
        }

        let half = glam::Vec3::new(shape.width * 0.5, shape.height * 0.5, shape.depth * 0.5);
        let shape_kind = crate::engine3d::mesh::BoxShapeKind::parse(&shape.shape);
        let collision = shape.collision && shape_kind.uses_simple_box_collider();
        let position = self
            .world
            .get::<crate::engine3d::ecs::Transform>(id)
            .map(|t| t.position.to_array())
            .unwrap_or([0.0, 0.0, 0.0]);
        if collision {
            self.physics
                .set_entity_physics(id, true, "static", position, half.to_array());
        } else {
            self.physics.remove_entity_body(id);
        }
        self.entity_colision.insert(id, collision);

        let marker = "[Box]";
        let marker_path = marker.to_string();
        let mut meta = self.save_registry.meta.get(&id).cloned().unwrap_or(
            crate::engine3d::entity_save_meta::EntitySaveMeta {
                kind: "model".to_string(),
                path: marker_path.clone(),
                visual_model_path: None,
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            },
        );
        meta.kind = "model".to_string();
        if meta.path.trim().is_empty() {
            meta.path = marker_path;
        }
        meta.box_shape = Some(shape);
        self.save_registry.register_meta(id, meta);

        if emit_selected && self.selected_entity == Some(id) {
            self.send_entity_selected_event(id);
        }
    }
}
