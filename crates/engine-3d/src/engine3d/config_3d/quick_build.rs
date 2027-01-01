// ── Construcción rápida 3D (ghost + raycast + colocación) ────────────────────

use glam::{Vec3, Vec4};

use crate::engine3d::config_3d::blueprint_geometry::BlueprintGeometry;
use crate::engine3d::config_3d::is_gltf_model_path;
use crate::engine3d::config_3d::placement_ghost::shape_local_bounds;
use crate::engine3d::config_compat::ActiveTool;
use crate::engine3d::ecs::{EntityId, MeshComponent, NonSelectable, StaticModelParts, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::engine::entity_restore::{
    apply_entity_animations_snapshots, apply_entity_scripts_snapshots,
};
use crate::engine3d::entity_save_meta::EntitySaveMeta;
use crate::engine3d::ipc::{
    AnimationCommand, BlueprintPlacementMeta, EngineCommand, EngineCommand3dOnly,
    EngineCommandCommon, EngineEvent, SaveAnimationSnapshot, SaveScriptSnapshot, send_event,
};
use crate::engine3d::mesh::BoxShapeKind;
use rai_engine_core::editor_defaults::entity_label_for_category;

pub const GHOST_OFFSCREEN: f32 = -99999.0;
const GHOST_ALPHA: f32 = 0.38;
const PLACEMENT_RAY_MAX: f32 = 10_000.0;
const DEFAULT_ROTATION: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Metadatos del blueprint activo en construcción rápida (manifest `Blueprints` + instancia).
#[derive(Clone, Debug)]
pub struct QuickBuildBlueprint {
    pub template_name: String,
    pub model: String,
    pub rotation: [f32; 4],
    pub physics_enabled: bool,
    pub physics_type: String,
    pub colision: bool,
    /// `Entity3DCategory` del manifest (`environment`, `object`, `character`, …).
    pub category: Option<String>,
    pub entity_category: Option<String>,
    pub blueprint_id: Option<String>,
    pub scripts: Option<Vec<SaveScriptSnapshot>>,
    pub animations: Option<Vec<SaveAnimationSnapshot>>,
    /// Clip por defecto de la entidad original.
    pub default_animation: Option<String>,
    /// Clips con root motion activado en la entidad original.
    pub root_motion_animations: Option<Vec<String>>,
    pub retarget_clips: Vec<crate::engine3d::ipc::RetargetClipSource>,
    /// Set when the blueprint is a figure or a merged entity.
    pub geometry: Option<BlueprintGeometry>,
    /// Non-empty when the blueprint groups several entities.
    pub parts: Vec<crate::engine3d::ipc::BlueprintPartMeta>,
    /// Root scale stored by the blueprint manifest, when present.
    pub scale: Option<[f32; 3]>,
}

impl QuickBuildBlueprint {
    pub fn from_placement_meta(meta: &BlueprintPlacementMeta, preview_path: &str) -> Self {
        let template_name = meta
            .template_name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "Blueprint".to_string());
        let mut bp = Self {
            template_name: template_name.clone(),
            model: meta
                .model
                .clone()
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| preview_path.to_string()),
            rotation: meta.rotation.unwrap_or(DEFAULT_ROTATION),
            physics_enabled: meta.physics_enabled.unwrap_or(false),
            physics_type: meta
                .physics_type
                .clone()
                .unwrap_or_else(|| "static".to_string()),
            colision: meta.colision.unwrap_or(true),
            category: meta.category.clone(),
            entity_category: meta
                .category
                .as_deref()
                .and_then(|c| crate::engine3d::ipc::normalize_placement_entity_category(Some(c))),
            blueprint_id: meta.blueprint_id.clone(),
            scripts: meta.scripts.clone(),
            animations: meta.animations.clone(),
            default_animation: meta.default_animation.clone(),
            root_motion_animations: meta.root_motion_animations.clone(),
            retarget_clips: meta.retarget_clips.clone(),
            geometry: BlueprintGeometry::from_parts(
                meta.box_shape.as_ref(),
                meta.merged_mesh.as_ref(),
            ),
            parts: meta.parts.clone(),
            scale: meta.scale,
        };
        if bp.entity_category.is_none() {
            bp.entity_category =
                infer_category_from_template(&template_name, meta.category.as_deref());
        }
        let is_environment = bp.entity_category.as_deref() == Some("environment");
        if is_environment {
            bp.physics_enabled = true;
            bp.physics_type = "static".to_string();
            bp.colision = true;
        }
        bp
    }
}

fn infer_category_from_template(template_name: &str, category: Option<&str>) -> Option<String> {
    category
        .and_then(|c| crate::engine3d::ipc::normalize_placement_entity_category(Some(c)))
        .or_else(|| {
            rai_engine_core::editor_defaults::infer_entity_category_from_numbered_name(
                template_name,
            )
            .and_then(|c| crate::engine3d::ipc::normalize_placement_entity_category(Some(c)))
        })
}

fn is_model_file_path(path: &str) -> bool {
    // El `.raiasset` precocido (p. ej. el jugador base empaquetado, cuya
    // `source_path` registrada es la ruta del precocido) también es un modelo
    // cargable: `try_ensure_static_model_cached` lo resuelve por registro.
    path.starts_with("model_")
        || is_gltf_model_path(path)
        || path.to_ascii_lowercase().ends_with(".raiasset")
        || crate::engine3d::assets::registry::is_model_variant_key(path)
}

/// Categoría IPC para nombrado/físicas (manifest `environment` | `object` | `character`).
pub(crate) fn resolve_quick_build_entity_category(bp: &QuickBuildBlueprint) -> Option<String> {
    bp.entity_category
        .clone()
        .or_else(|| infer_category_from_template(&bp.template_name, bp.category.as_deref()))
}

pub(crate) fn apply_blueprint_instance_metadata(
    state: &mut State,
    id: EntityId,
    bp: &QuickBuildBlueprint,
) {
    if let Some(cat) = resolve_quick_build_entity_category(bp) {
        if let Some(meta) = state.save_registry.meta.get_mut(&id) {
            meta.entity_category = Some(cat.clone());
        } else {
            state.save_registry.register_meta(
                id,
                EntitySaveMeta {
                    kind: "model".to_string(),
                    path: state.model_path_key(&bp.model),
                    visual_model_path: None,
                    entity_category: Some(cat),

                    box_shape: None,
                    merged_mesh: None,
                },
            );
        }
    }
    state.entity_colision.insert(id, bp.colision);
    apply_entity_scripts_snapshots(state, id, bp.scripts.as_deref());
    apply_entity_animations_snapshots(state, id, bp.animations.as_deref());
    // Retarget humanoid de la plantilla: se registra en la instancia con el
    // mismo camino que un restore (fuentes aún no cargadas se calientan async
    // y la lista de clips se reemite cuando resuelven).
    state.apply_retarget_source_from_restore(id, &bp.retarget_clips);
    if let Some(name) = bp.default_animation.as_deref() {
        state.handle_command(EngineCommand::Common(
            EngineCommandCommon::SetDefaultAnimation {
                id,
                animation_id: name.to_string(),
            },
        ));
    }
    for name in bp.root_motion_animations.iter().flatten() {
        state.handle_command(EngineCommand::Only3d(EngineCommand3dOnly::Animation(
            AnimationCommand::SetAnimationRootMotion {
                id,
                animation_id: name.clone(),
                enabled: true,
            },
        )));
    }
    // Figures and merged entities already have their own collider.
    if bp.geometry.is_none() && (bp.colision || bp.physics_enabled) {
        state.reconcile_entity_physics_with_mesh(id);
    }
}

/// Caso particular de `ray_plane_intersect` para el plano Y (sin `max_t`).
fn ray_intersect_y_plane(origin: Vec3, dir: Vec3, y: f32) -> Option<Vec3> {
    if dir.y.abs() < 1e-8 {
        return None;
    }
    let t = (y - origin.y) / dir.y;
    if t < 0.0 {
        return None;
    }
    Some(origin + dir * t)
}

/// Alinea el borde del AABB del objeto a la línea de cuadrícula más cercana (eje X o Z).
pub fn snap_axis_edges_to_grid(center: f32, half_extent: f32, cell: f32) -> f32 {
    if cell <= 1e-6 {
        return center;
    }
    let left = center - half_extent;
    let right = center + half_extent;
    let left_snap = (left / cell).round() * cell;
    let right_snap = (right / cell).round() * cell;
    if (left - left_snap).abs() <= (right - right_snap).abs() {
        left_snap + half_extent
    } else {
        right_snap - half_extent
    }
}

pub fn raycast_ground_point(origin: Vec3, dir: Vec3, ground_y: f32) -> Vec3 {
    if let Some(p) = ray_intersect_y_plane(origin, dir, ground_y) {
        return p;
    }
    let xz = glam::Vec2::new(dir.x, dir.z);
    if xz.length_squared() > 1e-8 {
        let xz_dir = Vec3::new(xz.x, 0.0, xz.y).normalize();
        let dist = 8.0_f32;
        return Vec3::new(
            origin.x + xz_dir.x * dist,
            ground_y,
            origin.z + xz_dir.z * dist,
        );
    }
    Vec3::new(origin.x, ground_y, origin.z)
}

impl State {
    pub fn viewport_ray(&self, pixel_x: f32, pixel_y: f32) -> Option<(Vec3, Vec3)> {
        let w = self.size.width as f32;
        let h = self.size.height as f32;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let aspect = w / h;

        let ndc_x = (2.0 * pixel_x / w) - 1.0;
        let ndc_y = -(2.0 * pixel_y / h) + 1.0;

        let inv_proj = self.camera.proj_matrix(aspect).inverse();
        let inv_view = self.camera_view_matrix().inverse();

        let clip_dir = Vec4::new(ndc_x, ndc_y, -1.0, 0.0);
        let view_dir = inv_proj * clip_dir;
        let view_dir = Vec4::new(view_dir.x, view_dir.y, -1.0, 0.0);
        let world_dir = (inv_view * view_dir).truncate().normalize();
        let ray_origin = self.camera_world_position();
        Some((ray_origin, world_dir))
    }

    /// World surface under the pixel (terraform brush; ghosts use
    /// `solve_ghost_spot`).
    pub fn raycast_placement_point(&mut self, pixel_x: f32, pixel_y: f32) -> Option<[f32; 3]> {
        let (origin, dir) = self.viewport_ray(pixel_x, pixel_y)?;

        if let Some(dist) =
            self.physics
                .raycast_first_hit_distance(origin, dir, PLACEMENT_RAY_MAX, &[])
        {
            let hit = origin + dir * dist;
            return Some(hit.to_array());
        }

        Some(raycast_ground_point(origin, dir, 0.0).to_array())
    }

    fn quick_build_effective_scale_3d(&self) -> Option<[f32; 3]> {
        self.quick_build_preview_scale
    }

    pub fn load_quick_build_ghost_3d(&mut self, path: &str, scale: [f32; 3]) -> Option<EntityId> {
        use crate::engine3d::config_3d::static_model_cache::StaticModelCacheOutcome;

        if !is_model_file_path(path) {
            log::warn!("[quick_build] ruta no es modelo 3D: {path}");
            return None;
        }

        match self.try_ensure_static_model_cached(path) {
            Ok(StaticModelCacheOutcome::Ready) => {}
            Ok(StaticModelCacheOutcome::Pending) => {
                // La precarga sigue: el ghost se crea en un frame posterior
                // (`try_spawn_deferred_quick_build_ghost`), sin bloquear aquí.
                return None;
            }
            Err(e) => {
                log::warn!("[quick_build] no se pudo precargar ghost desde {path}: {e}");
                return None;
            }
        }
        let part = *self.cached_static_model_parts(path)?.first()?;

        let ghost_id = self.world.spawn(Some("__qb_ghost__"));
        self.world.insert(
            ghost_id,
            MeshComponent {
                mesh_idx: part.mesh_idx,
                tex_idx: part.tex_idx,
            },
        );
        self.world.insert(
            ghost_id,
            Transform {
                position: Vec3::new(GHOST_OFFSCREEN, GHOST_OFFSCREEN, GHOST_OFFSCREEN),
                scale: Vec3::new(scale[0], scale[1], scale[2]),
                ..Default::default()
            },
        );
        self.world.insert(ghost_id, NonSelectable);
        Some(ghost_id)
    }

    /// Si Quick Build pidió el ghost mientras la malla se precargaba, lo crea en
    /// cuanto está en caché, sin bloquear.
    pub fn try_spawn_deferred_quick_build_ghost(&mut self) {
        if !matches!(self.active_tool, ActiveTool::QuickBuildPlace { .. }) {
            return;
        }
        let Some(bp) = self.quick_build_blueprint.clone() else {
            return;
        };
        if !bp.parts.is_empty() {
            if self.quick_build_group_ghosts.len() < bp.parts.len() {
                self.spawn_missing_group_ghosts(&bp);
                if self.tool_cursor_pixels.is_some() {
                    self.refresh_tool_ghost();
                }
            }
            return;
        }
        if self.quick_build_ghost_id.is_some() {
            return;
        }
        let Some(path) = self.quick_build_preview_path.clone() else {
            return;
        };
        // Una ruta que no es modelo nunca pasará el predicado: el intento
        // inicial ya avisó y reintentar en cada frame solo spamea el log.
        if !is_model_file_path(&path) {
            return;
        }
        if !self
            .static_model_cache
            .contains_key(&self.model_cache_key(&path))
        {
            return;
        }
        let scale = self.quick_build_preview_scale.unwrap_or([1.0, 1.0, 1.0]);
        self.quick_build_ghost_id = self.load_quick_build_ghost_3d(&path, scale);
        self.refresh_tool_ghost();
    }

    pub fn update_tool_overlay_cursor_3d(&mut self, pixel_x: f32, pixel_y: f32) {
        self.tool_cursor_pixels = Some((pixel_x, pixel_y));

        if self.sculpt_is_active() {
            self.update_sculpt_cursor_3d(pixel_x, pixel_y);
            return;
        }
        if self.cut_is_active() {
            self.update_cut_cursor_3d(pixel_x, pixel_y);
            return;
        }
        if matches!(self.active_tool, ActiveTool::Terraform { .. }) {
            self.update_terraform_cursor_3d(pixel_x, pixel_y);
            return;
        }

        if matches!(self.active_tool, ActiveTool::PlacePlaneTool { .. }) {
            self.update_plane_tool_cursor_3d(pixel_x, pixel_y);
            return;
        }

        let Some(spot) = self.quick_build_spot(pixel_x, pixel_y) else {
            return;
        };
        match &mut self.active_tool {
            ActiveTool::QuickBuildPlace { cursor_world }
            | ActiveTool::PlaceParticleEmitter { cursor_world } => {
                *cursor_world = Some(spot);
            }
            _ => return,
        }
        let rotation = self.quick_build_ghost_rotation();
        let scale = self.quick_build_effective_scale_3d();
        let grouped = self
            .quick_build_blueprint
            .as_ref()
            .is_some_and(|bp| !bp.parts.is_empty());
        if grouped {
            let root_scale = scale
                .or_else(|| self.quick_build_blueprint.as_ref().and_then(|bp| bp.scale))
                .unwrap_or([1.0, 1.0, 1.0]);
            self.sync_group_ghost_transforms(spot, rotation, root_scale);
            return;
        }
        if let Some(ghost_id) = self.quick_build_ghost_id
            && let Some(t) = self.world.get_mut::<Transform>(ghost_id)
        {
            if let Some(scale) = scale {
                t.scale = Vec3::from_array(scale);
            }
            t.rotation = rotation;
            t.position = Vec3::from_array(spot);
        }
    }

    /// Re-aims the ghost without a mouse move (it rotated, or the scene changed).
    pub fn refresh_tool_ghost(&mut self) {
        if self.cut_is_active() {
            self.rebuild_cut_preview();
            return;
        }
        if let Some((x, y)) = self.tool_cursor_pixels {
            self.update_tool_overlay_cursor_3d(x, y);
        }
    }

    fn quick_build_ghost_rotation(&self) -> glam::Quat {
        if self.pending_box_shape.is_some() {
            self.pending_box_shape_rotation_quat()
        } else if matches!(self.active_tool, ActiveTool::QuickBuildPlace { .. }) {
            let [x, y, z, w] = self
                .quick_build_blueprint
                .as_ref()
                .map_or(DEFAULT_ROTATION, |blueprint| blueprint.rotation);
            glam::Quat::from_xyzw(x, y, z, w).normalize()
        } else {
            glam::Quat::IDENTITY
        }
    }

    /// Spot under the pixel for the active model, figure or emitter ghost.
    fn quick_build_spot(&mut self, pixel_x: f32, pixel_y: f32) -> Option<[f32; 3]> {
        let (bounds, scale) = match self.active_tool {
            ActiveTool::QuickBuildPlace { .. } => {
                let scale = self
                    .quick_build_effective_scale_3d()
                    .unwrap_or([1.0, 1.0, 1.0]);
                let grouped_bounds = self
                    .quick_build_blueprint
                    .as_ref()
                    .filter(|bp| !bp.parts.is_empty())
                    .and_then(|bp| self.group_local_bounds(bp));
                let bounds = if grouped_bounds.is_some() {
                    grouped_bounds
                } else {
                    match (&self.pending_box_shape, &self.quick_build_preview_path) {
                        (Some(shape), _) => {
                            Some(shape_local_bounds(BoxShapeKind::parse(&shape.shape)))
                        }
                        (None, Some(path)) => self
                            .quick_build_blueprint
                            .as_ref()
                            .and_then(|b| b.geometry.as_ref())
                            .map(BlueprintGeometry::local_bounds)
                            .or_else(|| self.cached_model_bounds(path)),
                        (None, None) => None,
                    }
                };
                (bounds, Vec3::from_array(scale))
            }
            ActiveTool::PlaceParticleEmitter { .. } => {
                let scale = self
                    .quick_build_ghost_id
                    .and_then(|id| self.world.get::<Transform>(id))
                    .map_or(Vec3::ONE, |t| t.scale);
                (None, scale)
            }
            _ => return None,
        };
        // Free by default; Shift lines any ghost up with the grid.
        let snap =
            self.shift_held || (self.pending_box_shape.is_some() && self.pending_box_shape_snap);
        let rotation = self.quick_build_ghost_rotation();
        self.solve_ghost_spot(
            pixel_x,
            pixel_y,
            bounds.unwrap_or(([-0.5; 3], [0.5; 3])),
            rotation,
            scale,
            snap,
        )
    }

    pub fn handle_tool_click_3d(&mut self, pixel_x: f32, pixel_y: f32) -> bool {
        if !matches!(self.active_tool, ActiveTool::QuickBuildPlace { .. }) {
            return false;
        }

        let cursor_world = match &self.active_tool {
            ActiveTool::QuickBuildPlace { cursor_world } => *cursor_world,
            _ => None,
        };

        // What the ghost shows is what gets placed.
        let position = cursor_world.or_else(|| self.quick_build_spot(pixel_x, pixel_y));

        let Some([cx, cy, cz]) = position else {
            log::warn!(
                "[quick_build] click sin posición válida (px=({pixel_x:.1}, {pixel_y:.1}), cursor_world={cursor_world:?})"
            );
            return true;
        };

        let scale = self
            .quick_build_effective_scale_3d()
            .unwrap_or([1.0, 1.0, 1.0]);

        let kind = self.quick_build_preview_kind.as_deref().unwrap_or("model");

        match kind {
            "model" => {
                self.place_quick_build_model_at([cx, cy, cz], scale);
            }
            "character" => {
                if let Some(path) = self.quick_build_preview_path.clone() {
                    self.load_character(&path);
                }
            }
            "scenario" => {
                log::warn!("[quick_build] escenario 2D no soportado en viewport 3D");
            }
            other => {
                log::warn!("[quick_build] kind no soportado en 3D: {other}");
            }
        }
        true
    }

    /// `(mesh_idx, instancia, array de albedo)` para cada malla del fantasma.
    pub fn build_tool_ghost_overlay(
        &self,
    ) -> Vec<(
        usize,
        crate::engine3d::mesh::InstanceData,
        crate::engine3d::texture::AlbedoArray,
    )> {
        if self.suppress_mouse_hover {
            return Vec::new();
        }
        self.build_plane_tool_ghost_overlay()
            .into_iter()
            .chain(self.build_quick_build_ghost_overlay())
            .chain(self.build_particle_ghost_overlay())
            .collect()
    }

    /// Overlay del ghost del emisor de partículas (marcador coloreado).
    pub fn build_particle_ghost_overlay(
        &self,
    ) -> Option<(
        usize,
        crate::engine3d::mesh::InstanceData,
        crate::engine3d::texture::AlbedoArray,
    )> {
        if !matches!(self.active_tool, ActiveTool::PlaceParticleEmitter { .. }) {
            return None;
        }
        let ghost_id = self.quick_build_ghost_id?;
        let mc = self.world.get::<MeshComponent>(ghost_id)?;
        let t = self.world.get::<Transform>(ghost_id)?;
        if t.position.x < GHOST_OFFSCREEN + 1.0 {
            return None;
        }
        let layer = self.texture_layer_for(mc.tex_idx);
        let albedo = self.albedo_array_for(mc.tex_idx);
        let mut inst = crate::engine3d::mesh::InstanceData::new(t.to_matrix(), 0.0, layer);
        inst.flag_pad[1] = GHOST_ALPHA + 0.2;
        Some((mc.mesh_idx, inst, albedo))
    }

    /// Fantasma de colocacion estatico. Dibuja todas las mallas del modelo
    /// (mismo transform) para que el preview este completo. Se ordenan de cerca
    /// a lejos: el pase blend escribe profundidad y asi cada pixel se mezcla una
    /// sola vez en vez de acumular capas (parches "solidos" en modelos multiparte).
    pub fn build_quick_build_ghost_overlay(
        &self,
    ) -> Vec<(
        usize,
        crate::engine3d::mesh::InstanceData,
        crate::engine3d::texture::AlbedoArray,
    )> {
        if !matches!(self.active_tool, ActiveTool::QuickBuildPlace { .. }) {
            return Vec::new();
        }
        if !self.quick_build_group_ghosts.is_empty() {
            let mut overlay = Vec::new();
            for &(index, ghost_id) in &self.quick_build_group_ghosts {
                let Some(t) = self.world.get::<Transform>(ghost_id) else {
                    continue;
                };
                if t.position.x < GHOST_OFFSCREEN + 1.0 {
                    continue;
                }
                let model = t.to_matrix();
                let bp_part = self
                    .quick_build_blueprint
                    .as_ref()
                    .and_then(|bp| bp.parts.get(index));
                let is_figure = bp_part
                    .is_some_and(|part| part.box_shape.is_some() || part.merged_mesh.is_some());
                if let Some(parts) = self.world.get::<StaticModelParts>(ghost_id) {
                    for part in &parts.parts {
                        let layer = self.texture_layer_for(part.tex_idx);
                        let albedo = self.albedo_array_for(part.tex_idx);
                        let mut inst = crate::engine3d::mesh::InstanceData::new(model, 0.0, layer);
                        if is_figure {
                            let flat = self.figure_tex_uses_flat_color(part.tex_idx);
                            let rgb = if flat {
                                [
                                    part.base_color_factor[0],
                                    part.base_color_factor[1],
                                    part.base_color_factor[2],
                                ]
                            } else {
                                [1.0, 1.0, 1.0]
                            };
                            inst.base_color_factor[..3].copy_from_slice(&rgb);
                        }
                        inst.flag_pad[1] = GHOST_ALPHA;
                        inst.flag_pad[2] = crate::engine3d::mesh::RENDER_KIND_GHOST;
                        overlay.push((part.mesh_idx, inst, albedo));
                    }
                } else if let Some(mc) = self.world.get::<MeshComponent>(ghost_id) {
                    let layer = self.texture_layer_for(mc.tex_idx);
                    let albedo = self.albedo_array_for(mc.tex_idx);
                    let mut inst = crate::engine3d::mesh::InstanceData::new(model, 0.0, layer);
                    if let Some(shape) = bp_part.and_then(|part| part.box_shape.as_ref())
                        && self.figure_tex_uses_flat_color(mc.tex_idx)
                    {
                        crate::engine3d::mesh::set_figure_flat_base_color(
                            &mut inst,
                            [shape.color[0], shape.color[1], shape.color[2]],
                        );
                    }
                    inst.flag_pad[1] = GHOST_ALPHA;
                    inst.flag_pad[2] = crate::engine3d::mesh::RENDER_KIND_GHOST;
                    overlay.push((mc.mesh_idx, inst, albedo));
                }
            }
            return overlay;
        }
        let Some(ghost_id) = self.quick_build_ghost_id else {
            return Vec::new();
        };
        let Some(t) = self.world.get::<Transform>(ghost_id) else {
            return Vec::new();
        };
        if t.position.x < GHOST_OFFSCREEN + 1.0 {
            return Vec::new();
        }
        let model = t.to_matrix();
        // Merged blueprint ghost: one mesh per material.
        if let Some(ghost_parts) = self.world.get::<StaticModelParts>(ghost_id) {
            return ghost_parts
                .parts
                .iter()
                .map(|part| {
                    let layer = self.texture_layer_for(part.tex_idx);
                    let albedo = self.albedo_array_for(part.tex_idx);
                    let mut inst = crate::engine3d::mesh::InstanceData::new(model, 0.0, layer);
                    let flat = self.figure_tex_uses_flat_color(part.tex_idx);
                    let rgb = if flat {
                        [
                            part.base_color_factor[0],
                            part.base_color_factor[1],
                            part.base_color_factor[2],
                        ]
                    } else {
                        [1.0, 1.0, 1.0]
                    };
                    inst.base_color_factor[..3].copy_from_slice(&rgb);
                    inst.flag_pad[1] = GHOST_ALPHA;
                    inst.flag_pad[2] = crate::engine3d::mesh::RENDER_KIND_GHOST;
                    (part.mesh_idx, inst, albedo)
                })
                .collect();
        }
        let cached_parts = if self
            .quick_build_blueprint
            .as_ref()
            .is_some_and(|bp| bp.geometry.is_some())
        {
            None
        } else {
            self.quick_build_preview_path
                .as_deref()
                .and_then(|path| self.cached_static_model_parts(path))
        };
        let Some(parts) = cached_parts else {
            // Shape tool (and any single-mesh ghost without cached model parts):
            // render the ghost entity's own mesh with the same translucent style.
            let Some(mc) = self.world.get::<MeshComponent>(ghost_id) else {
                return Vec::new();
            };
            let layer = self.texture_layer_for(mc.tex_idx);
            let albedo = self.albedo_array_for(mc.tex_idx);
            let mut inst = crate::engine3d::mesh::InstanceData::new(model, 0.0, layer);
            let shape_color = self
                .pending_box_shape
                .as_ref()
                .map(|shape| shape.color)
                .or_else(
                    || match self.quick_build_blueprint.as_ref()?.geometry.as_ref()? {
                        BlueprintGeometry::Figure(shape) => Some(shape.color),
                        BlueprintGeometry::Merged(_) => None,
                    },
                );
            if let Some(color) = shape_color
                && self.figure_tex_uses_flat_color(mc.tex_idx)
            {
                crate::engine3d::mesh::set_figure_flat_base_color(
                    &mut inst,
                    [color[0], color[1], color[2]],
                );
            }
            inst.flag_pad[1] = GHOST_ALPHA;
            inst.flag_pad[2] = crate::engine3d::mesh::RENDER_KIND_GHOST;
            return vec![(mc.mesh_idx, inst, albedo)];
        };
        let eye = self.camera_world_position();
        let mut overlay: Vec<(
            f32,
            usize,
            crate::engine3d::mesh::InstanceData,
            crate::engine3d::texture::AlbedoArray,
        )> = parts
            .iter()
            .map(|part| {
                let (min, max) = part.local_bounds;
                let center = Vec3::new(
                    (min[0] + max[0]) * 0.5,
                    (min[1] + max[1]) * 0.5,
                    (min[2] + max[2]) * 0.5,
                );
                let distance = model.transform_point3(center).distance_squared(eye);
                let layer = self.texture_layer_for(part.tex_idx);
                let albedo = self.albedo_array_for(part.tex_idx);
                let mut inst = crate::engine3d::mesh::InstanceData::new(model, 0.0, layer);
                inst.flag_pad[1] = GHOST_ALPHA;
                inst.flag_pad[2] = crate::engine3d::mesh::RENDER_KIND_GHOST;
                (distance, part.mesh_idx, inst, albedo)
            })
            .collect();
        overlay.sort_by(|a, b| a.0.total_cmp(&b.0));
        overlay
            .into_iter()
            .map(|(_, mesh_idx, inst, albedo)| (mesh_idx, inst, albedo))
            .collect()
    }

    /// Coloca usando la misma vía que el acordeón Entidades (`spawn_cached_model_part_at`),
    /// en la posición del ghost (no clona el mesh del ghost).
    pub fn place_quick_build_model_at(
        &mut self,
        position: [f32; 3],
        scale: [f32; 3],
    ) -> Option<EntityId> {
        if let Some(bp) = self
            .quick_build_blueprint
            .clone()
            .filter(|b| b.geometry.is_some() || !b.parts.is_empty())
        {
            if !bp.parts.is_empty() {
                let rotation = glam::Quat::from_xyzw(
                    bp.rotation[0],
                    bp.rotation[1],
                    bp.rotation[2],
                    bp.rotation[3],
                )
                .normalize();
                match self.place_blueprint_group(&bp, position, rotation, scale, true) {
                    Ok(ids) => {
                        let primary = ids.first().copied();
                        self.finish_place_once_if_needed();
                        if self.quick_build_blueprint.is_some() {
                            self.refresh_tool_ghost();
                        }
                        return primary;
                    }
                    Err(message) => {
                        send_event(&EngineEvent::Error { message });
                        return None;
                    }
                }
            }
            let id = self.place_geometry_blueprint(&bp, position, scale)?;
            self.finish_place_once_if_needed();
            self.refresh_tool_ghost();
            return Some(id);
        }
        let preview_path = self.quick_build_preview_path.clone()?;
        match self.try_ensure_static_model_cached(&preview_path) {
            Ok(crate::engine3d::config_3d::static_model_cache::StaticModelCacheOutcome::Ready) => {}
            Ok(
                crate::engine3d::config_3d::static_model_cache::StaticModelCacheOutcome::Pending,
            ) => {
                // La precarga sigue: no se bloquea el hilo. El ghost ya se crea
                // al terminar y desde ahí el usuario puede volver a colocar.
                return None;
            }
            Err(e) => {
                log::error!("[quick_build] error cargando modelo: {e}");
                send_event(&EngineEvent::Error { message: e });
                return None;
            }
        }
        let bp = self.quick_build_blueprint.clone();
        let rotation = bp.as_ref().map(|b| b.rotation).unwrap_or(DEFAULT_ROTATION);
        // Quick Build mantiene `model`; «Crear entidad» puede pedir `character`,
        // `scenario` o `projectile` para conservar el kind del accordion.
        let kind = self
            .quick_build_spawn_kind
            .clone()
            .unwrap_or_else(|| "model".to_string());
        let entity_category = bp.as_ref().and_then(resolve_quick_build_entity_category);
        let is_environment = entity_category.as_deref() == Some("environment");
        let default_label = entity_label_for_category(entity_category.as_deref());
        // Instancias: nombre nuevo por categoría (Environment_05, Object_03, …), no el de la plantilla.
        let entity_name = self.next_numbered_entity_name(default_label);
        let physics_enabled = if is_environment {
            true
        } else {
            bp.as_ref().map(|b| b.physics_enabled).unwrap_or(false)
        };
        let physics_type = if is_environment {
            "static"
        } else {
            bp.as_ref()
                .map(|b| b.physics_type.as_str())
                .unwrap_or("static")
        };
        let id = self.spawn_cached_model_entity_at(
            &preview_path,
            position,
            rotation,
            scale,
            &entity_name,
            &kind,
            bp.as_ref().and_then(|b| b.blueprint_id.clone()),
            entity_category.clone(),
            physics_enabled,
            physics_type,
            None,
            true,
        )?;
        if let Some(ref blueprint) = bp {
            apply_blueprint_instance_metadata(self, id, blueprint);
        } else {
            self.entity_colision.insert(id, physics_enabled);
            if physics_enabled {
                self.reconcile_entity_physics_with_mesh(id);
            }
        }
        send_event(&EngineEvent::EntityCreated {
            id,
            blueprint_id: bp
                .as_ref()
                .and_then(|blueprint| blueprint.blueprint_id.clone()),
            blueprint_part: None,
        });
        Some(id)
    }

    /// Confirmación del ghost de partículas: avisa al editor de la posición
    /// elegida para que actualice el formulario; no crea nada en el motor aún.
    pub fn place_particle_emitter_at_cursor(&mut self, pixels: Option<(f32, f32)>) -> bool {
        if !matches!(self.active_tool, ActiveTool::PlaceParticleEmitter { .. }) {
            return false;
        }
        let stored = match &self.active_tool {
            ActiveTool::PlaceParticleEmitter { cursor_world } => *cursor_world,
            _ => None,
        };
        let position = stored.or_else(|| {
            let (px, py) = pixels?;
            self.quick_build_spot(px, py)
        });
        let Some([x, y, z]) = position else {
            send_event(&EngineEvent::Error {
                message: "[partículas] sin posición (mueve el ghost sobre el suelo)".into(),
            });
            return false;
        };
        // El ghost apoya sobre la superficie: su base es el suelo que el
        // emisor debe usar como plano de colisión.
        let half = self
            .quick_build_ghost_id
            .and_then(|id| self.world.get::<Transform>(id))
            .map_or(0.0, |t| t.scale.y.abs() * 0.5);
        send_event(&EngineEvent::ParticleEmitterPlaced {
            x,
            y,
            z,
            ground_y: y - half,
        });
        true
    }

    pub fn place_quick_build_at_cursor(&mut self, pixels: Option<(f32, f32)>) -> bool {
        if !matches!(self.active_tool, ActiveTool::QuickBuildPlace { .. }) {
            return false;
        }
        let stored = match &self.active_tool {
            ActiveTool::QuickBuildPlace { cursor_world } => *cursor_world,
            _ => None,
        };
        // The click places exactly where the ghost is shown.
        let position = stored.or_else(|| {
            let (px, py) = pixels?;
            self.quick_build_spot(px, py)
        });
        let Some(pos) = position else {
            send_event(&EngineEvent::Error {
                message: "[quick_build] sin posición (mueve el ghost sobre el suelo)".into(),
            });
            return false;
        };
        if let Some(shape) = self.pending_box_shape.clone() {
            let mut shape = shape;
            shape.width = shape.width.abs().max(0.05);
            shape.height = shape.height.abs().max(0.05);
            shape.depth = shape.depth.abs().max(0.05);

            let rot = self.pending_box_shape_rotation_quat();
            let name = if self.pending_box_shape_name.trim().is_empty() {
                "Box".to_string()
            } else {
                self.pending_box_shape_name.trim().to_string()
            };
            let _id =
                self.spawn_user_box_with_shape(&name, pos, [rot.x, rot.y, rot.z, rot.w], shape);
            // Keep placing (shape tool stays active) unless explicitly place-once.
            if self.quick_build_place_once {
                self.finish_place_once_if_needed();
            }
            // The ghost now overlaps what was just placed: move it out.
            self.refresh_tool_ghost();
            return true;
        }
        let scale = self
            .quick_build_effective_scale_3d()
            .unwrap_or([1.0, 1.0, 1.0]);
        let placed = self.place_quick_build_model_at(pos, scale).is_some();
        if placed {
            self.finish_place_once_if_needed();
            self.refresh_tool_ghost();
        }
        placed
    }

    /// «Crear entidad» activa el mismo ghost que Quick Build pero en modo
    /// un solo uso: al colocar, se retira el fantasma y se desactiva la
    /// herramienta. Quick Build (`quick_build_place_once == false`) conserva
    /// el ghost para colocar varias instancias de la blueprint activa.
    /// Unified shape rotation: stored as [X,Y,Z] degrees, applied as YXZ (Y, X, Z).
    pub fn pending_box_shape_rotation_quat(&self) -> glam::Quat {
        glam::Quat::from_euler(
            glam::EulerRot::YXZ,
            self.pending_box_shape_rotation_deg[1].to_radians(),
            self.pending_box_shape_rotation_deg[0].to_radians(),
            self.pending_box_shape_rotation_deg[2].to_radians(),
        )
    }

    pub fn rotate_pending_box_shape(&mut self, delta_deg: f32) {
        if self.pending_box_shape.is_none() {
            return;
        }
        let axis = (self.pending_box_shape_rotation_axis as usize).min(2);
        self.pending_box_shape_rotation_deg[axis] =
            (self.pending_box_shape_rotation_deg[axis] + delta_deg).rem_euclid(360.0);
        self.pending_box_shape_yaw_deg = self.pending_box_shape_rotation_deg[1];
        let quat = self.pending_box_shape_rotation_quat();
        if let Some(ghost_id) = self.quick_build_ghost_id
            && let Some(t) = self.world.get_mut::<Transform>(ghost_id)
        {
            t.rotation = quat;
        }
        // Its extents changed: keep it outside the other entities.
        self.refresh_tool_ghost();
    }

    /// Turns the figure ghost while Q or E stays pressed.
    pub fn box_shape_rotate_tick(&mut self) {
        if self.pending_box_shape.is_none() {
            self.box_shape_rotate_held.clear();
            return;
        }
        let direction = self.box_shape_rotate_held.direction();
        if direction != 0.0 {
            // Q turns one way and E the other, at the terraform brush speed.
            let speed = rai_engine_core::terraform::TERRAFORM_ROTATE_SPEED_RAD_PER_S.to_degrees();
            self.rotate_pending_box_shape(-direction * speed * self.delta_time.clamp(0.0, 0.05));
        }
    }

    pub fn finish_place_once_if_needed(&mut self) {
        if !self.quick_build_place_once {
            return;
        }
        self.quick_build_place_once = false;
        self.clear_quick_build_ghosts();
        self.quick_build_preview_path = None;
        self.quick_build_preview_kind = None;
        self.quick_build_preview_scale = None;
        self.quick_build_spawn_kind = None;
        self.quick_build_blueprint = None;
        self.active_tool = ActiveTool::None;
        self.tool_overlay_buffer = crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        self.pending_box_shape = None;
        self.pending_box_shape_name.clear();
        self.pending_box_shape_yaw_deg = 0.0;
        self.pending_box_shape_rotation_deg = [0.0, 0.0, 0.0];
        self.pending_box_shape_rotation_axis = 1;
        self.pending_box_shape_snap = false;
        send_event(&EngineEvent::ToolCancelled);
    }

    pub fn cancel_active_editor_tool(&mut self) {
        let was_active = !matches!(self.active_tool, ActiveTool::None);
        if !was_active {
            return;
        }
        self.clear_quick_build_ghosts();
        self.deactivate_plane_tool();
        self.deactivate_terraform();
        self.deactivate_sculpt();
        self.deactivate_cut();
        self.quick_build_preview_path = None;
        self.quick_build_preview_kind = None;
        self.quick_build_preview_scale = None;
        self.quick_build_place_once = false;
        self.quick_build_spawn_kind = None;
        self.quick_build_blueprint = None;
        self.pending_box_shape = None;
        self.pending_box_shape_name.clear();
        self.pending_box_shape_yaw_deg = 0.0;
        self.pending_box_shape_rotation_deg = [0.0, 0.0, 0.0];
        self.pending_box_shape_rotation_axis = 1;
        self.pending_box_shape_snap = false;
        self.active_tool = ActiveTool::None;
        self.tool_overlay_buffer = crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        send_event(&EngineEvent::ToolCancelled);
        log::info!("Herramienta cancelada");
    }

    pub fn spawn_quick_build_instance_at(
        &mut self,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> Option<EntityId> {
        let _ = rotation;
        self.place_quick_build_model_at(position, scale)
    }

    /// Instancia un modelo 3D como una sola entidad con todas sus piezas.
    pub fn load_model_single(&mut self, path: &str, entity_category: Option<&str>, kind: &str) {
        use crate::engine3d::config_3d::static_model_cache::StaticModelCacheOutcome;

        if self.queue_load_model_if_preloading(path, entity_category, true, kind) {
            return;
        }
        // Sin espera: si la precarga sigue, se encola y se reintenta al terminar.
        match self.try_ensure_static_model_cached(path) {
            Ok(StaticModelCacheOutcome::Ready) => {}
            Ok(StaticModelCacheOutcome::Pending) => {
                self.queue_load_model(path, entity_category, true, kind);
                return;
            }
            Err(e) => {
                log::error!("Error cargando modelo: {e}");
                send_event(&EngineEvent::Error { message: e });
                return;
            }
        }
        if self
            .cached_static_model_parts(path)
            .is_none_or(|parts| parts.is_empty())
        {
            send_event(&EngineEvent::Error {
                message: format!("Modelo vacío: {path}"),
            });
            return;
        }
        self.spawn_cached_model_centered(path, entity_category, kind);
    }
}

#[cfg(test)]
mod tests {
    use super::{QuickBuildBlueprint, is_model_file_path};
    use crate::engine3d::ipc::{
        BlueprintPlacementMeta, RetargetClipSource, enrich_blueprint_placement_meta,
    };
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn placement_meta_accepts_and_forwards_editor_retarget_keys() {
        // Mismo payload que `quick_build_modal::placement_command` envía en
        // `preview_blueprint`: las claves retarget_* no se rechazan ni se
        // pierden al construir el blueprint de instancia.
        let payload = json!({
            "category": "character",
            "model": "model_player",
            "colision": true,
            "physics_type": "dynamic",
            "physics_enabled": true,
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0],
            "blueprint_id": "bp_hero",
            "template_name": "Hero",
            "retarget_clips": [
                { "clip_id": "Wave", "source_model_id": "model_source" }
            ],
        });
        let meta: BlueprintPlacementMeta =
            serde_json::from_value(payload).expect("preview_blueprint deserializa");
        assert_eq!(meta.retarget_clips.len(), 1);

        let bp = QuickBuildBlueprint::from_placement_meta(&meta, "model_player");
        assert_eq!(
            bp.retarget_clips,
            vec![RetargetClipSource {
                clip_id: "Wave".to_string(),
                source_model_id: "model_source".to_string(),
            }]
        );
    }

    #[test]
    fn placement_meta_without_retarget_fields_still_defaults() {
        let meta: BlueprintPlacementMeta = serde_json::from_value(json!({
            "category": "environment",
            "blueprint_id": "bp_rock"
        }))
        .expect("preview_blueprint sin retarget");
        assert!(meta.retarget_clips.is_empty());
    }

    #[test]
    fn enrich_blueprint_placement_meta_merges_registry_retarget() {
        let mut registry = HashMap::new();
        registry.insert(
            "bp_hero".to_string(),
            BlueprintPlacementMeta {
                box_shape: None,
                merged_mesh: None,
                parts: Vec::new(),
                category: Some("character".to_string()),
                model: None,
                colision: None,
                physics_type: None,
                physics_enabled: None,
                rotation: None,
                scale: None,
                blueprint_id: Some("bp_hero".to_string()),
                template_name: None,
                scripts: None,
                animations: None,
                default_animation: None,
                root_motion_animations: None,
                retarget_clips: vec![RetargetClipSource {
                    clip_id: "Wave".to_string(),
                    source_model_id: "model_source".to_string(),
                }],
                ground_blend: None,
            },
        );
        let mut meta = BlueprintPlacementMeta {
            box_shape: None,
            merged_mesh: None,
            parts: Vec::new(),
            category: Some("character".to_string()),
            model: Some("model_player".to_string()),
            colision: None,
            physics_type: None,
            physics_enabled: None,
            rotation: None,
            scale: None,
            blueprint_id: Some("bp_hero".to_string()),
            template_name: None,
            scripts: None,
            animations: None,
            default_animation: None,
            root_motion_animations: None,
            retarget_clips: Vec::new(),
            ground_blend: None,
        };
        enrich_blueprint_placement_meta(
            &registry,
            &HashMap::new(),
            &|path: &str| path.to_string(),
            &mut meta,
            "model_player",
        );
        assert_eq!(meta.retarget_clips.len(), 1);
    }

    #[test]
    fn ghost_predicate_accepts_source_models_ids_and_variants() {
        for path in [
            "C:/proyecto/models-library/character/hero.glb",
            "C:/proyecto/models-library/character/hero.gltf",
            "model_male_base_mesh",
            "model_hero",
            "C:/proyecto/models-library/character/hero.glb#v1a2b3c",
        ] {
            assert!(is_model_file_path(path), "debe aceptar {path}");
        }
    }

    #[test]
    fn ghost_predicate_accepts_raiasset_precocido() {
        // Ruta tal cual la almacena el blueprint del jugador base: la
        // registrada como `source_path` del modelo empaquetado.
        for path in [
            "C:/Users/keyro/Documents/Proyectos/RAI-ENGINE/assets/models-library/character/player_demo_model.raiasset",
            "imported/models/model_hero.raiasset",
            "C:/proyecto/models-library/character/hero_t1024.RAIASSET",
        ] {
            assert!(is_model_file_path(path), "debe aceptar {path}");
        }
    }

    #[test]
    fn ghost_predicate_rejects_non_models() {
        for path in [
            "",
            "[Player]",
            "C:/proyecto/Textures/albedo.png",
            "C:/proyecto/models-library/character/hero.fbx",
            "C:/proyecto/readme.txt",
            "C:/proyecto/models-library/character/sin_extension",
        ] {
            assert!(!is_model_file_path(path), "debe rechazar {path}");
        }
    }
}
