//! Box/figure shapes: editor and user primitives, procedural mesh textures
//! and live box-shape snapshots.

use super::*;

use crate::engine3d::config_3d::box_shape_sync;
use crate::engine3d::mesh::{
    EDGE_NAMES, ShapeMeshKey, clamp_edge_radii, create_box_shape_mesh, sanitize_box_shape_geometry,
};

fn parse_edge_selection(
    edges: &crate::engine3d::ipc::EdgeRadiusTargets,
) -> Result<Vec<usize>, String> {
    match edges {
        crate::engine3d::ipc::EdgeRadiusTargets::Preset(preset) => {
            match preset.trim().to_ascii_lowercase().as_str() {
                "all" => Ok((0..12).collect()),
                "vertical" => Ok(vec![0, 1, 2, 3]),
                "top" => Ok(vec![4, 5, 6, 7]),
                "bottom" => Ok(vec![8, 9, 10, 11]),
                other => Err(format!(
                    "unknown edges preset '{other}': use all, vertical, top, bottom or an array of edge names"
                )),
            }
        }
        crate::engine3d::ipc::EdgeRadiusTargets::Names(names) => {
            let mut out = Vec::new();
            for raw in names {
                let name = raw.trim().to_ascii_lowercase();
                let Some(index) = EDGE_NAMES.iter().position(|edge| *edge == name) else {
                    return Err(format!(
                        "unknown edge '{raw}': expected one of {}",
                        EDGE_NAMES.join(", ")
                    ));
                };
                if !out.contains(&index) {
                    out.push(index);
                }
            }
            Ok(out)
        }
    }
}

fn normalized_quat(rotation: [f32; 4]) -> glam::Quat {
    let quat = glam::Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3]);
    if quat.is_finite() && quat.length_squared() > 1e-12 {
        quat.normalize()
    } else {
        glam::Quat::IDENTITY
    }
}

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
        let previous_radii = shape.edge_radii;
        if !box_shape_sync::resize_box_shape_to_scale(&mut shape, scale) {
            return false;
        }
        sanitize_box_shape_geometry(&mut shape);
        let Some(meta) = self.save_registry.meta.get_mut(&id) else {
            return false;
        };
        meta.box_shape = Some(shape.clone());
        let geometry_changed = shape.texture_repeat != previous_repeat
            || shape.edge_radii.is_some()
            || previous_radii.is_some();
        if geometry_changed {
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
    /// La textura es la capa blanca compartida (`fallback_layer`): no consume
    /// capas del array.
    pub fn ensure_editor_box_gpu_assets(&mut self) -> (usize, usize) {
        if let (Some(mesh_idx), Some(tex_idx)) = (self.editor_box_mesh_idx, self.editor_box_tex_idx)
        {
            return (mesh_idx, tex_idx);
        }
        let white_tex_idx = self.ensure_shared_white_tex_idx();
        let mesh_idx = self.meshes.len();
        self.meshes
            .push(crate::engine3d::mesh::create_cube(&self.vulkan));
        self.editor_box_mesh_idx = Some(mesh_idx);
        self.editor_box_tex_idx = Some(white_tex_idx);
        (mesh_idx, white_tex_idx)
    }

    /// Cubo del editor (muros/cajas de plantilla demo) sin archivo `.glb`.
    /// Usa marcador demo `[EditorBox]`: se excluye del guardado y «Limpiar escena» lo elimina.
    pub fn spawn_editor_box(
        &mut self,
        name: &str,
        position: [f32; 3],
        scale: [f32; 3],
    ) -> EntityId {
        self.spawn_box_entity(
            name,
            position,
            glam::Quat::IDENTITY,
            scale,
            "[EditorBox]",
            None,
            None,
            None,
        )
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
        self.spawn_box_entity(
            name,
            position,
            normalized_quat(rotation),
            scale,
            "[Box]",
            None,
            Some(shape),
            None,
        )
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
        self.spawn_box_entity(
            name,
            position,
            normalized_quat(rotation),
            scale,
            "[Box]",
            entity_category,
            Some(shape),
            Some(assets),
        )
    }

    fn spawn_box_entity(
        &mut self,
        name: &str,
        position: [f32; 3],
        rotation: glam::Quat,
        scale: [f32; 3],
        path_marker: &str,
        entity_category: Option<String>,
        box_shape: Option<crate::engine3d::ipc::BoxShapeSnapshot>,
        prebuilt_assets: Option<(usize, usize)>,
    ) -> EntityId {
        let label = self
            .resolve_entity_display_name(name, rai_engine_core::editor_defaults::entity_label::BOX);
        let box_shape = if let Some(mut shape) = box_shape {
            sanitize_box_shape_geometry(&mut shape);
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
            t.rotation = rotation;
            t.scale = glam::Vec3::from_array(scale);
        }
        let requested_collision = box_shape.as_ref().map(|s| s.collision).unwrap_or(true);
        let shape_kind = box_shape
            .as_ref()
            .map(|s| crate::engine3d::mesh::BoxShapeKind::parse(&s.shape));
        let collision = requested_collision
            && shape_kind
                .map(|k| k.uses_simple_box_collider())
                .unwrap_or(true);
        let meta = EntitySaveMeta {
            kind: "model".to_string(),
            path: path_marker.to_string(),
            visual_model_path: None,
            entity_category,
            box_shape,
            merged_mesh: None,
        };
        self.save_registry.register_meta(id, meta);
        if collision {
            self.set_entity_physics_from_transform_box(id, "static");
        } else {
            self.physics.remove_entity_body(id);
        }
        // Persist requested collision; hollow shapes remain passable through openings.
        self.entity_colision.insert(id, collision);
        self.scenario_entities.push(id);
        self.push_remove_entity_undo(id);
        id
    }

    pub(crate) fn ensure_box_shape_gpu_assets(
        &mut self,
        shape: &crate::engine3d::ipc::BoxShapeSnapshot,
    ) -> (usize, usize) {
        let mut clean = shape.clone();
        sanitize_box_shape_geometry(&mut clean);
        let key = ShapeMeshKey::for_shape(&clean);
        let tex_idx = self.ensure_box_shape_texture(&clean);
        if let Some(&mesh_idx) = self.box_shape_mesh_cache.get(&key) {
            return (mesh_idx, tex_idx);
        }
        let mesh_idx = self.meshes.len();
        self.meshes
            .push(create_box_shape_mesh(&self.vulkan, &clean));
        self.box_shape_mesh_cache.insert(key, mesh_idx);
        (mesh_idx, tex_idx)
    }

    pub(crate) fn ensure_box_shape_texture(
        &mut self,
        shape: &crate::engine3d::ipc::BoxShapeSnapshot,
    ) -> usize {
        // Textured figures share one cached layer per image. Untextured ones
        // share the white fallback layer and carry their colour (and glass
        // alpha) per instance, so they never allocate texture-array layers.
        // The fallback path (missing/failed texture) also uses that white slot
        // without packing anything.
        let opaque_color = [shape.color[0], shape.color[1], shape.color[2], 1.0];
        if let Some(path) = shape
            .texture_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            && let Some(tex) = self.load_box_texture_from_path(path, opaque_color)
        {
            return tex;
        }
        self.ensure_shared_white_tex_idx()
    }

    pub(crate) fn resolve_shape_texture_tier_path(
        path: &std::path::Path,
        desired: u32,
    ) -> std::path::PathBuf {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            return path.to_path_buf();
        };
        if rai_engine_core::assets::split_tier_stem(stem).is_some() {
            return path.to_path_buf();
        }
        rai_engine_core::assets::resolve_texture_tier_path(path, desired)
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

    /// Resolves a material texture reference (`library:<id>`, project-relative
    /// or external image) to the project path stored on the entity. Empty
    /// clears the texture; unknown library ids are rejected.
    pub(crate) fn resolve_material_texture_reference(
        &self,
        raw: &str,
    ) -> Result<Option<String>, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        if trimmed.starts_with(rai_engine_core::texture_library::REFERENCE_PREFIX) {
            if rai_engine_core::texture_library::material_for_reference(trimmed).is_none() {
                return Err(format!("unknown library texture '{trimmed}'"));
            }
            let resolved = Self::import_library_texture(trimmed)
                .ok_or_else(|| format!("library texture '{trimmed}' is not available"))?;
            return Ok(Some(resolved));
        }
        if let Some(imported) = self.import_box_shape_texture_if_external(trimmed) {
            return Ok(Some(imported));
        }
        Ok(Some(trimmed.replace('\\', "/")))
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

    pub(crate) fn apply_set_edge_radius(
        &mut self,
        id: crate::engine3d::ecs::EntityId,
        edges: crate::engine3d::ipc::EdgeRadiusTargets,
        radius: f32,
    ) {
        let Some((has_merged, shape)) = self
            .save_registry
            .meta
            .get(&id)
            .map(|meta| (meta.merged_mesh.is_some(), meta.box_shape.clone()))
        else {
            send_event(&EngineEvent::Error {
                message: format!("Entity {id} not found"),
            });
            return;
        };
        if has_merged {
            send_event(&EngineEvent::Error {
                message: format!(
                    "Entity {id} is sculpted or merged: reset its shape before editing it as a figure"
                ),
            });
            return;
        }
        let Some(mut shape) = shape else {
            send_event(&EngineEvent::Error {
                message: format!("Entity {id} is not a figure"),
            });
            return;
        };
        let previous_shape = shape.clone();
        if crate::engine3d::mesh::BoxShapeKind::parse(&shape.shape)
            != crate::engine3d::mesh::BoxShapeKind::Cube
        {
            send_event(&EngineEvent::Error {
                message: "Edge rounding is only supported on cube figures".to_string(),
            });
            return;
        }
        if !radius.is_finite() || radius < 0.0 {
            send_event(&EngineEvent::Error {
                message: "radius must be a finite number >= 0".to_string(),
            });
            return;
        }
        let indices = match parse_edge_selection(&edges) {
            Ok(indices) => indices,
            Err(message) => {
                send_event(&EngineEvent::Error { message });
                return;
            }
        };
        let Some((before, before_scale)) = self.capture_box_shape_undo_snapshot(id) else {
            return;
        };
        sanitize_box_shape_geometry(&mut shape);
        let mut radii = shape.edge_radii.unwrap_or([0.0; 12]);
        for index in indices {
            radii[index] = radius;
        }
        radii = clamp_edge_radii(radii, [shape.width, shape.height, shape.depth]);
        shape.edge_radii = radii.iter().any(|value| *value > 0.0).then_some(radii);
        if previous_shape == shape {
            return;
        }
        if !self.is_applying_undo {
            self.redo_stack.clear();
            self.undo_stack
                .push(crate::engine3d::engine::UndoAction::RestoreBoxShape {
                    id,
                    before,
                    before_scale,
                });
            self.sync_editor_scenes_undo_dirty_to_renderer();
        }
        self.apply_box_shape_snapshot(id, shape, before_scale, true);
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
        if let Some(previous) = self
            .save_registry
            .meta
            .get(&id)
            .and_then(|meta| meta.box_shape.clone())
        {
            box_shape_sync::resize_box_shape_after_snapshot_edit(&mut shape, &previous);
        }
        sanitize_box_shape_geometry(&mut shape);
        shape.color[3] = crate::engine3d::mesh::figure_glass_alpha(shape.color[3]);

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

        let shape_kind = crate::engine3d::mesh::BoxShapeKind::parse(&shape.shape);
        let collision = shape.collision && shape_kind.uses_simple_box_collider();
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
        if collision {
            self.set_entity_physics_from_transform_box(id, "static");
        } else {
            self.physics.remove_entity_body(id);
        }
        self.entity_colision.insert(id, collision);

        if emit_selected && self.selected_entity == Some(id) {
            self.send_entity_selected_event(id);
        }
    }
}
