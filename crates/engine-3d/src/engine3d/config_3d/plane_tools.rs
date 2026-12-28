use crate::engine3d::config_3d::plane_tool_rotate_dbg;
use crate::engine3d::platform::{query_key_e_held_os, query_key_q_held_os};

use glam::{Quat, Vec3};

use crate::engine3d::config_3d::quick_build::GHOST_OFFSCREEN;
use crate::engine3d::config_compat::ActiveTool;
use crate::engine3d::ecs::{EntityId, MeshComponent, NonSelectable, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::{EntitySaveMeta, entity_path_marker};
use crate::engine3d::ipc::{EngineEvent, send_event};

const GHOST_ALPHA: f32 = 0.38;
/// Velocidad de giro al mantener Q/E (grados/segundo).
const PLANE_TOOL_ROTATE_SPEED_DEG: f32 = 90.0;
/// Alpha de muros/triggers colocados: opacidad plana e idéntica en ambas caras
/// (el shader no aplica Fresnel ni el alpha de la textura a los muros).
pub const PLANE_WALL_VISUAL_ALPHA: f32 = 0.55;
/// Iluminación normal pero sin recibir sombras (shader: 0.25 ≤ render_kind < 0.5).
pub const PLANE_WALL_RENDER_KIND: f32 = 0.25;
/// Grosor de colisión Rapier (invisible; el mesh es un quad sin volumen).
pub const PLANE_TOOL_PHYSICS_DEPTH: f32 = 0.05;
pub const DEFAULT_PLANE_WIDTH: f32 = 4.0;
pub const DEFAULT_PLANE_HEIGHT: f32 = 3.0;

const COLLIDER_RGBA: [u8; 4] = [60, 220, 200, 120];
const TRIGGER_RGBA: [u8; 4] = [220, 80, 80, 120];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaneToolKind {
    Collider,
    ExecutionArea,
}

impl PlaneToolKind {
    fn marker_path(self) -> &'static str {
        match self {
            Self::Collider => "[Colisionador]",
            Self::ExecutionArea => "[ExecutionArea]",
        }
    }

    fn save_kind(self) -> &'static str {
        match self {
            Self::Collider => "collider",
            Self::ExecutionArea => "execution_area",
        }
    }

    fn label_base(self) -> &'static str {
        match self {
            Self::Collider => rai_engine_core::editor_defaults::entity_label::COLLIDER,
            Self::ExecutionArea => rai_engine_core::editor_defaults::entity_label::EXECUTION_AREA,
        }
    }

    fn color_rgba(self) -> [u8; 4] {
        match self {
            Self::Collider => COLLIDER_RGBA,
            Self::ExecutionArea => TRIGGER_RGBA,
        }
    }
}

/// `true` when the save meta describes a collider/execution-area wall entity.
pub(crate) fn is_plane_wall_meta(meta: &crate::engine3d::entity_save_meta::EntitySaveMeta) -> bool {
    meta.path == PlaneToolKind::Collider.marker_path()
        || meta.path == PlaneToolKind::ExecutionArea.marker_path()
        || meta.path == DEMO_INVISIBLE_WALL_MARKER
        || meta.path == DEMO_TRIGGER_WALL_MARKER
}

/// Marcador demo del muro invisible de esquina (construcción `draw_collider`).
pub const DEMO_INVISIBLE_WALL_MARKER: &str = "[DemoInvisibleWall]";
/// Marcador demo del muro trigger de esquina (construcción `draw_execution_area`).
pub const DEMO_TRIGGER_WALL_MARKER: &str = "[DemoTriggerWall]";

/// Altura de los muros demo de esquina: el centro pedido es `y = 2.31`, así la
/// base queda en el suelo (`y = 0`), como los `[ParkourWall]` de la plantilla
/// (centro `y = 2.0` con altura 4.0).
pub const DEMO_PLANE_WALL_HEIGHT: f32 = 2.0 * 2.31;

/// Ficha de un muro demo de esquina: misma construcción que las herramientas
/// de muro/trigger, con marcador demo propio (borrable con «Limpiar escena» y
/// excluido del manifiesto, a diferencia de los marcadores de usuario).
pub struct DemoPlaneWallSpec {
    pub kind: PlaneToolKind,
    pub marker_path: &'static str,
    pub display_name: &'static str,
    pub position: [f32; 3],
    pub scale: [f32; 3],
    /// Yaw en radianes (mismo que el `yaw` de la herramienta al colocar).
    pub yaw: f32,
}

/// Muros demo de las esquinas sur de la plantilla FP. Sin muros perimetrales
/// vecinos en esas esquinas (la pista parkour ocupa el norte), la longitud es
/// el defecto de la herramienta (`DEFAULT_PLANE_WIDTH`). En diagonal: cada
/// muro orienta su cara ancha hacia el spawn del jugador (centro del mapa,
/// `camera.target` en XZ = (0, 0) en `setup_default_3d_scene`), de modo que
/// desde el spawn se ve el plano completo hacia cada esquina y no el canto.
/// Con `Quat::from_rotation_y(yaw)` la normal local +Z pasa a
/// `(sin yaw, 0, cos yaw)`; para que apunte al origen desde `(x, z)` hace
/// falta `yaw = atan2(-x, -z)` (literal derivado de la posición, ver test).
pub const DEMO_PLANE_WALLS: &[DemoPlaneWallSpec] = &[
    DemoPlaneWallSpec {
        kind: PlaneToolKind::Collider,
        marker_path: DEMO_INVISIBLE_WALL_MARKER,
        display_name: "DemoInvisibleWall",
        position: [-10.45, 2.31, -10.10],
        scale: [DEFAULT_PLANE_WIDTH, DEMO_PLANE_WALL_HEIGHT, 1.0],
        // atan2(10.45, 10.10) ≈ 45.98°
        yaw: 0.802_428_1,
    },
    DemoPlaneWallSpec {
        kind: PlaneToolKind::ExecutionArea,
        marker_path: DEMO_TRIGGER_WALL_MARKER,
        display_name: "DemoTriggerWall",
        position: [11.31, 2.31, -11.04],
        scale: [DEFAULT_PLANE_WIDTH, DEMO_PLANE_WALL_HEIGHT, 1.0],
        // atan2(-11.31, 11.04) ≈ -45.69°
        yaw: -0.797_478_13,
    },
];

fn plane_area_kind(kind: &str) -> Result<PlaneToolKind, String> {
    match kind {
        "wall" => Ok(PlaneToolKind::Collider),
        "trigger" => Ok(PlaneToolKind::ExecutionArea),
        _ => Err(format!("kind must be wall or trigger, got '{kind}'")),
    }
}

fn validate_plane_area(
    position: [f32; 3],
    size: [f32; 2],
    yaw_degrees: f32,
    rotation: Option<[f32; 4]>,
) -> Result<(), String> {
    if !position.iter().all(|v| v.is_finite()) || !yaw_degrees.is_finite() {
        return Err("position and yaw_degrees must be finite".into());
    }
    if !size.iter().all(|v| v.is_finite() && *v > 0.0) {
        return Err("size must be two positive numbers".into());
    }
    if rotation.is_some_and(|q| {
        let length = q.iter().map(|v| v * v).sum::<f32>();
        !length.is_finite() || length < 1e-6
    }) {
        return Err("rotation must be a non-zero quaternion".into());
    }
    Ok(())
}

pub fn plane_tool_scale_from_preview(preview_scale: Option<[f32; 3]>) -> [f32; 3] {
    let [w, h, _] = preview_scale.unwrap_or([
        DEFAULT_PLANE_WIDTH,
        DEFAULT_PLANE_HEIGHT,
        PLANE_TOOL_PHYSICS_DEPTH,
    ]);
    plane_tool_visual_scale(w, h)
}

fn plane_tool_visual_scale(width: f32, height: f32) -> [f32; 3] {
    [width.max(0.05), height.max(0.05), 1.0]
}

impl State {
    pub fn ensure_plane_tool_wall_mesh(&mut self) -> usize {
        if let Some(idx) = self.plane_tool_wall_mesh_idx {
            return idx;
        }
        let mesh_idx = self.meshes.len();
        self.meshes
            .push(crate::engine3d::mesh::create_unit_wall_quad_xy(
                &self.vulkan,
            ));
        self.plane_tool_wall_mesh_idx = Some(mesh_idx);
        mesh_idx
    }

    pub fn is_plane_wall_entity(&self, id: EntityId) -> bool {
        self.save_registry
            .meta
            .get(&id)
            .is_some_and(is_plane_wall_meta)
    }

    pub fn ensure_plane_tool_colored_texture(&mut self, rgba: [u8; 4]) -> usize {
        if let Some(&idx) = self.plane_tool_tex_cache.get(&rgba) {
            return idx;
        }
        let tex_idx = self.tex_layers.len();
        let block_layer = self.texture_array.pack(&self.vulkan, &rgba, 1, 1).unwrap();
        self.tex_layers.push(block_layer);
        self.plane_tool_tex_cache.insert(rgba, tex_idx);
        tex_idx
    }

    fn plane_tool_effective_scale(&self) -> [f32; 3] {
        match &self.active_tool {
            ActiveTool::PlacePlaneTool { size, .. } => plane_tool_visual_scale(size[0], size[1]),
            _ => plane_tool_scale_from_preview(self.plane_tool_preview_scale),
        }
    }

    fn plane_tool_physics_half_extents(&self, width: f32, height: f32) -> [f32; 3] {
        [
            width.max(0.05) * 0.5,
            height.max(0.05) * 0.5,
            PLANE_TOOL_PHYSICS_DEPTH * 0.5,
        ]
    }

    /// Size of the solid box of a wall or trigger plane drawn with `scale`.
    pub(crate) fn plane_tool_solid_size(&self, scale: Vec3) -> Vec3 {
        Vec3::from_array(self.plane_tool_physics_half_extents(scale.x.abs(), scale.y.abs())) * 2.0
    }

    /// Spot under the pixel for the wall or trigger ghost.
    fn plane_tool_spot(&mut self, pixel_x: f32, pixel_y: f32) -> Option<[f32; 3]> {
        let size = self.plane_tool_solid_size(Vec3::from_array(self.plane_tool_effective_scale()));
        let rotation = Quat::from_rotation_y(self.plane_tool_yaw());
        self.solve_ghost_spot(
            pixel_x,
            pixel_y,
            ([-0.5; 3], [0.5; 3]),
            rotation,
            size,
            self.shift_held,
        )
    }
    pub fn activate_plane_tool(&mut self, kind: PlaneToolKind, size: [f32; 2]) {
        self.clear_plane_tool_rotate_held();
        if let Some(ghost_id) = self.plane_tool_ghost_id.take() {
            self.world.despawn(ghost_id);
        }
        let w = size[0].max(0.05);
        let h = size[1].max(0.05);
        let scale = plane_tool_visual_scale(w, h);
        self.plane_tool_preview_scale = Some(scale);
        self.active_tool = ActiveTool::PlacePlaneTool {
            kind,
            size: [w, h],
            cursor_world: None,
            yaw: 0.0,
        };
        self.plane_tool_ghost_id = self.spawn_plane_tool_ghost(kind, scale);
        self.tool_overlay_buffer = crate::engine3d::gizmo::build_from_vertices(&self.vulkan, &[]);
        if let Some((px, py)) = self.tool_cursor_pixels {
            self.update_plane_tool_cursor_3d(px, py);
        }
        log::info!("[plane_tool] activada {:?} tamaño {:.2}×{:.2}", kind, w, h);
        send_event(&EngineEvent::PlaneToolReady {
            tool: match kind {
                PlaneToolKind::Collider => "draw_collider",
                PlaneToolKind::ExecutionArea => "draw_execution_area",
            }
            .to_string(),
            width: w,
            height: h,
        });
        self.window().focus_window();
    }

    pub fn focus_editor_window(&self) {
        // El motor vive en el editor: la colocación no tiene que devolver foco.
    }

    pub fn sync_plane_tool_from_set_active(&mut self, kind: PlaneToolKind, size: [f32; 2]) {
        if let ActiveTool::PlacePlaneTool {
            kind: active_kind,
            size: active_size,
            ..
        } = &self.active_tool
            && *active_kind == kind
        {
            let old_h = active_size[1];
            self.apply_plane_tool_preview_size(size[0], size[1], old_h);
            return;
        }
        self.activate_plane_tool(kind, size);
    }

    fn plane_tool_yaw(&self) -> f32 {
        match &self.active_tool {
            ActiveTool::PlacePlaneTool { yaw, .. } => *yaw,
            _ => 0.0,
        }
    }

    /// `degrees` > 0 rota a la derecha (E); < 0 a la izquierda (Q). Magnitud en grados.
    pub fn rotate_plane_tool(&mut self, degrees: f32) {
        if degrees.abs() < f32::EPSILON {
            return;
        }
        let delta = degrees.to_radians();
        let new_yaw = if let ActiveTool::PlacePlaneTool { yaw, .. } = &mut self.active_tool {
            *yaw += delta;
            *yaw
        } else {
            return;
        };
        if let Some(ghost_id) = self.plane_tool_ghost_id
            && let Some(t) = self.world.get_mut::<Transform>(ghost_id)
        {
            t.rotation = Quat::from_rotation_y(new_yaw);
        }
        self.refresh_tool_ghost();
    }

    pub fn clear_plane_tool_rotate_held(&mut self) {
        self.plane_tool_rotate_left = false;
        self.plane_tool_rotate_right = false;
    }

    pub fn apply_plane_tool_held_rotation(&mut self) {
        if !matches!(self.active_tool, ActiveTool::PlacePlaneTool { .. }) {
            return;
        }
        // Q/E: solo polling OS en el motor (sin flags de IPC).
        let os_q = query_key_q_held_os();
        let os_e = query_key_e_held_os();
        let left = os_q;
        let right = os_e;
        if !left && !right {
            plane_tool_rotate_dbg::log_apply_rotation(
                self.engine_window_focused,
                os_q,
                os_e,
                left,
                right,
                0.0,
            );
            return;
        }
        let mut degrees = 0.0f32;
        if left {
            degrees -= PLANE_TOOL_ROTATE_SPEED_DEG * self.delta_time;
        }
        if right {
            degrees += PLANE_TOOL_ROTATE_SPEED_DEG * self.delta_time;
        }
        plane_tool_rotate_dbg::log_apply_rotation(
            self.engine_window_focused,
            os_q,
            os_e,
            left,
            right,
            degrees,
        );
        if degrees.abs() >= f32::EPSILON {
            self.rotate_plane_tool(degrees);
        }
    }

    pub fn apply_plane_tool_preview_size(&mut self, width: f32, height: f32, previous_height: f32) {
        if !matches!(self.active_tool, ActiveTool::PlacePlaneTool { .. }) {
            return;
        }
        let w = width.max(0.05);
        let h = height.max(0.05);
        let scale = plane_tool_visual_scale(w, h);
        self.plane_tool_preview_scale = Some(scale);

        if let ActiveTool::PlacePlaneTool {
            size, cursor_world, ..
        } = &mut self.active_tool
        {
            *size = [w, h];
            if let Some(pos) = cursor_world {
                let ground_y = pos[1] - previous_height * 0.5;
                *pos = [pos[0], ground_y + h * 0.5, pos[2]];
            }
        }

        if let Some(ghost_id) = self.plane_tool_ghost_id
            && let Some(t) = self.world.get_mut::<Transform>(ghost_id)
        {
            t.scale = Vec3::from_array(scale);
            if let ActiveTool::PlacePlaneTool { cursor_world, .. } = &self.active_tool
                && let Some(pos) = cursor_world
            {
                t.position = Vec3::from_array(*pos);
            }
        }
    }

    fn spawn_plane_tool_ghost(&mut self, kind: PlaneToolKind, scale: [f32; 3]) -> Option<EntityId> {
        let mesh_idx = self.ensure_plane_tool_wall_mesh();
        let tex_idx = self.ensure_plane_tool_colored_texture(kind.color_rgba());
        let ghost_id = self.world.spawn(Some("__plane_ghost__"));
        self.world
            .insert(ghost_id, MeshComponent { mesh_idx, tex_idx });
        self.world.insert(
            ghost_id,
            Transform {
                position: Vec3::new(GHOST_OFFSCREEN, GHOST_OFFSCREEN, GHOST_OFFSCREEN),
                scale: Vec3::from_array(scale),
                ..Default::default()
            },
        );
        self.world.insert(ghost_id, NonSelectable);
        Some(ghost_id)
    }

    pub fn deactivate_plane_tool(&mut self) {
        self.clear_plane_tool_rotate_held();
        if let Some(ghost_id) = self.plane_tool_ghost_id.take() {
            self.world.despawn(ghost_id);
        }
        self.plane_tool_preview_scale = None;
        if matches!(self.active_tool, ActiveTool::PlacePlaneTool { .. }) {
            self.active_tool = ActiveTool::None;
        }
    }

    pub fn update_plane_tool_cursor_3d(&mut self, pixel_x: f32, pixel_y: f32) {
        if !matches!(self.active_tool, ActiveTool::PlacePlaneTool { .. }) {
            return;
        }

        let Some(spot) = self.plane_tool_spot(pixel_x, pixel_y) else {
            return;
        };
        let scale = self.plane_tool_effective_scale();
        let yaw = self.plane_tool_yaw();

        if let ActiveTool::PlacePlaneTool { cursor_world, .. } = &mut self.active_tool {
            *cursor_world = Some(spot);
        }

        if let Some(ghost_id) = self.plane_tool_ghost_id
            && let Some(t) = self.world.get_mut::<Transform>(ghost_id)
        {
            t.scale = Vec3::from_array(scale);
            t.position = Vec3::from_array(spot);
            t.rotation = Quat::from_rotation_y(yaw);
        }
    }

    pub fn place_plane_tool_at_cursor(&mut self, pixels: Option<(f32, f32)>) -> bool {
        let kind = match &self.active_tool {
            ActiveTool::PlacePlaneTool { kind, .. } => *kind,
            _ => return false,
        };

        let stored = match &self.active_tool {
            ActiveTool::PlacePlaneTool { cursor_world, .. } => *cursor_world,
            _ => None,
        };
        // The click places exactly where the ghost is shown.
        let position = stored.or_else(|| {
            let (px, py) = pixels?;
            self.plane_tool_spot(px, py)
        });
        let Some(pos) = position else {
            send_event(&EngineEvent::Error {
                message: "[plane_tool] sin posición (apunta al suelo o una superficie)".into(),
            });
            return false;
        };

        let scale = self.plane_tool_effective_scale();
        let yaw = self.plane_tool_yaw();
        self.spawn_plane_entity_at(kind, pos, scale, None, None, true, Some(yaw), None);
        self.deactivate_plane_tool();
        self.focus_editor_window();
        true
    }

    pub fn build_plane_tool_ghost_overlay(
        &self,
    ) -> Option<(
        usize,
        crate::engine3d::mesh::InstanceData,
        crate::engine3d::texture::AlbedoArray,
    )> {
        let ActiveTool::PlacePlaneTool { .. } = self.active_tool else {
            return None;
        };
        let ghost_id = self.plane_tool_ghost_id?;
        let mc = self.world.get::<MeshComponent>(ghost_id)?;
        let t = self.world.get::<Transform>(ghost_id)?;
        if t.position.x < GHOST_OFFSCREEN + 1.0 {
            return None;
        }
        let layer = self.texture_layer_for(mc.tex_idx);
        let albedo = self.albedo_array_for(mc.tex_idx);
        let mut inst = crate::engine3d::mesh::InstanceData::new(t.to_matrix(), 0.0, layer);
        inst.flag_pad[1] = GHOST_ALPHA;
        // Mismo tratamiento que el muro colocado: alpha plano en ambas caras.
        inst.flag_pad[2] = PLANE_WALL_RENDER_KIND;
        Some((mc.mesh_idx, inst, albedo))
    }

    pub fn sync_plane_wall_physics(&mut self, id: EntityId) {
        if !self.collider_entities.contains(&id) {
            return;
        }
        let Some(t) = self.world.get::<Transform>(id).cloned() else {
            return;
        };
        let half = self.plane_tool_physics_half_extents(t.scale.x.abs(), t.scale.y.abs());
        let body_type = if self.physics.has_physics(id) {
            self.physics.get_body_type(id).to_string()
        } else {
            "static".to_string()
        };
        self.physics.set_entity_physics_oriented(
            id,
            true,
            &body_type,
            t.position.to_array(),
            t.rotation,
            half,
        );
    }

    pub fn spawn_plane_entity_at(
        &mut self,
        kind: PlaneToolKind,
        position: [f32; 3],
        scale: [f32; 3],
        forced_id: Option<EntityId>,
        display_name: Option<&str>,
        track_undo: bool,
        yaw: Option<f32>,
        saved_rotation: Option<[f32; 4]>,
    ) -> Option<EntityId> {
        self.spawn_plane_entity_with_marker(
            kind,
            kind.marker_path(),
            position,
            scale,
            forced_id,
            display_name,
            track_undo,
            yaw,
            saved_rotation,
            true,
        )
    }

    /// Wall or trigger created from numbers instead of a viewport click.
    pub fn spawn_plane_area(
        &mut self,
        kind: &str,
        position: [f32; 3],
        size: [f32; 2],
        yaw_degrees: f32,
        rotation: Option<[f32; 4]>,
        name: Option<&str>,
    ) -> Result<EntityId, String> {
        let kind = plane_area_kind(kind)?;
        validate_plane_area(position, size, yaw_degrees, rotation)?;
        self.spawn_plane_entity_at(
            kind,
            position,
            [size[0], size[1], 1.0],
            None,
            name,
            true,
            Some(yaw_degrees.to_radians()),
            rotation,
        )
        .ok_or_else(|| "could not create the area".to_string())
    }

    /// Construcción y spawn exactos de las herramientas de muro/trigger, con
    /// marcador de persistencia sustituible. Los muros demo pasan su marcador
    /// propio y `emit_created_event = false` (la siembra/carga no debe anunciar
    /// creación como si el usuario dibujara con la herramienta); el resto
    /// (mesh, textura, listas de collider/trigger, Rapier, meta `kind`) es el
    /// mismo que en `spawn_plane_entity_at`.
    fn spawn_plane_entity_with_marker(
        &mut self,
        kind: PlaneToolKind,
        marker_path: &str,
        position: [f32; 3],
        scale: [f32; 3],
        forced_id: Option<EntityId>,
        display_name: Option<&str>,
        track_undo: bool,
        yaw: Option<f32>,
        saved_rotation: Option<[f32; 4]>,
        emit_created_event: bool,
    ) -> Option<EntityId> {
        let label = display_name
            .filter(|n| !n.trim().is_empty())
            .map(|n| n.to_owned())
            .unwrap_or_else(|| self.next_numbered_entity_name(kind.label_base()));

        let visual_scale = plane_tool_visual_scale(scale[0], scale[1]);
        let mesh_idx = self.ensure_plane_tool_wall_mesh();
        let tex_idx = self.ensure_plane_tool_colored_texture(kind.color_rgba());

        let id = if let Some(forced) = forced_id {
            if self.world.get::<Transform>(forced).is_some() {
                forced
            } else {
                self.world.spawn(Some(&label))
            }
        } else {
            self.world.spawn(Some(&label))
        };

        let rotation = if let Some([x, y, z, w]) = saved_rotation {
            Quat::from_xyzw(x, y, z, w).normalize()
        } else {
            Quat::from_rotation_y(yaw.unwrap_or(0.0))
        };

        self.world.insert(id, MeshComponent { mesh_idx, tex_idx });
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = Vec3::from_array(position);
            t.scale = Vec3::from_array(visual_scale);
            t.rotation = rotation;
        } else {
            self.world.insert(
                id,
                Transform {
                    position: Vec3::from_array(position),
                    scale: Vec3::from_array(visual_scale),
                    rotation,
                },
            );
        }

        match kind {
            PlaneToolKind::Collider => {
                self.entity_colision.insert(id, true);
                self.collider_entities.push(id);
                self.sync_plane_wall_physics(id);
            }
            PlaneToolKind::ExecutionArea => {
                self.execution_area_entities.push(id);
            }
        }

        self.save_registry.register_meta(
            id,
            EntitySaveMeta {
                kind: kind.save_kind().to_string(),
                path: marker_path.to_string(),
                visual_model_path: None,
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            },
        );

        if track_undo {
            self.push_remove_entity_undo(id);
        }

        if emit_created_event {
            match kind {
                PlaneToolKind::Collider => {
                    send_event(&EngineEvent::ColliderCreated {
                        id,
                        points: None,
                        position: Some(position),
                        scale: Some(visual_scale),
                    });
                }
                PlaneToolKind::ExecutionArea => {
                    send_event(&EngineEvent::ExecutionAreaCreated {
                        id,
                        points: None,
                        position: Some(position),
                        scale: Some(visual_scale),
                    });
                }
            }
        }

        Some(id)
    }

    pub fn restore_collider_plane_from_save(
        &mut self,
        name: &str,
        position: [f32; 3],
        scale: [f32; 3],
        rotation: Option<[f32; 4]>,
        forced_id: Option<EntityId>,
    ) -> Option<EntityId> {
        self.spawn_plane_entity_at(
            PlaneToolKind::Collider,
            position,
            scale,
            forced_id,
            Some(name),
            false,
            None,
            rotation,
        )
    }

    pub fn restore_trigger_plane_from_save(
        &mut self,
        name: &str,
        position: [f32; 3],
        scale: [f32; 3],
        rotation: Option<[f32; 4]>,
        forced_id: Option<EntityId>,
    ) -> Option<EntityId> {
        self.spawn_plane_entity_at(
            PlaneToolKind::ExecutionArea,
            position,
            scale,
            forced_id,
            Some(name),
            false,
            None,
            rotation,
        )
    }

    /// Muro demo de esquina con la construcción exacta de la herramienta
    /// (`kind` collider/execution area), pero marcador demo propio. Sin evento
    /// de creación: nace de la siembra/restauración de la demo, no de un trazo
    /// del usuario. En edición se ve como los muros de la herramienta
    /// (`is_plane_wall_entity`); en play el render lo oculta igual que a
    /// cualquier collider/trigger (lista `collider_entities` /
    /// `execution_area_entities`) y el trigger dispara en preview vía la
    /// misma lista de áreas de ejecución.
    pub fn spawn_demo_plane_wall(
        &mut self,
        kind: PlaneToolKind,
        marker_path: &str,
        display_name: &str,
        position: [f32; 3],
        scale: [f32; 3],
        track_undo: bool,
        yaw: Option<f32>,
        saved_rotation: Option<[f32; 4]>,
    ) -> Option<EntityId> {
        self.spawn_plane_entity_with_marker(
            kind,
            marker_path,
            position,
            scale,
            None,
            Some(display_name),
            track_undo,
            yaw,
            saved_rotation,
            false,
        )
    }

    /// Siembra (o repara) los muros demo de esquina de la plantilla FP.
    /// Idempotente como el resto de siembras demo: si ya existe una entidad
    /// con el marcador, no duplica (p. ej. `setup_default_3d_scene` →
    /// `apply_3d_placeholder_sun_and_player`).
    pub fn ensure_demo_plane_walls(&mut self) {
        for spec in DEMO_PLANE_WALLS {
            let present = self
                .save_registry
                .meta
                .values()
                .any(|m| entity_path_marker(&m.path) == Some(spec.marker_path));
            if present {
                continue;
            }
            self.spawn_demo_plane_wall(
                spec.kind,
                spec.marker_path,
                spec.display_name,
                spec.position,
                spec.scale,
                true,
                Some(spec.yaw),
                None,
            );
        }
    }
}

#[cfg(test)]
mod demo_plane_wall_tests {
    use super::*;

    #[test]
    fn plane_area_arguments_are_validated() {
        assert!(plane_area_kind("trigger").is_ok());
        assert!(plane_area_kind("door").is_err());
        assert!(validate_plane_area([0.0; 3], [2.0, 1.0], 90.0, None).is_ok());
        assert!(validate_plane_area([0.0; 3], [0.0, 1.0], 0.0, None).is_err());
        assert!(validate_plane_area([0.0; 3], [1.0; 2], 0.0, Some([0.0; 4])).is_err());
    }
    use crate::engine3d::entity_save_meta::is_demo_entity_path;

    #[test]
    fn demo_plane_walls_have_exact_centers_and_tool_construction() {
        assert_eq!(DEMO_PLANE_WALLS.len(), 2);
        let invisible = &DEMO_PLANE_WALLS[0];
        let trigger = &DEMO_PLANE_WALLS[1];

        assert_eq!(invisible.kind, PlaneToolKind::Collider);
        assert_eq!(invisible.marker_path, DEMO_INVISIBLE_WALL_MARKER);
        assert_eq!(invisible.position, [-10.45, 2.31, -10.10]);

        assert_eq!(trigger.kind, PlaneToolKind::ExecutionArea);
        assert_eq!(trigger.marker_path, DEMO_TRIGGER_WALL_MARKER);
        assert_eq!(trigger.position, [11.31, 2.31, -11.04]);

        // Diagonal de cara al spawn: el jugador nace en el centro del mapa
        // (pies = `camera.target`, XZ = (0, 0) en `setup_default_3d_scene`).
        // La normal del quad tras `Quat::from_rotation_y(yaw)` es
        // (sin yaw, 0, cos yaw); debe apuntar al origen desde el centro del
        // muro (producto punto con la dirección al spawn ≈ 1), para que desde
        // el spawn se vea la cara ancha y no el canto del muro.
        for spec in DEMO_PLANE_WALLS {
            let to_spawn = glam::Vec3::new(-spec.position[0], 0.0, -spec.position[2]);
            let normal = glam::Vec3::new(spec.yaw.sin(), 0.0, spec.yaw.cos());
            let dot = normal.dot(to_spawn.normalize());
            assert!(
                (dot - 1.0).abs() < 1e-4,
                "{}: la normal debe apuntar al spawn (dot={dot})",
                spec.display_name
            );
            // Y también coincide con atan2(-x, -z) derivado de la posición.
            let expected_yaw = (-spec.position[0]).atan2(-spec.position[2]);
            assert!(
                (spec.yaw - expected_yaw).abs() < 1e-4,
                "{}: yaw {} != atan2 esperado {expected_yaw}",
                spec.display_name,
                spec.yaw
            );
        }

        for spec in DEMO_PLANE_WALLS {
            // Marcadores demo propios (borrables/excluidos del guardado)…
            assert!(
                is_demo_entity_path(spec.marker_path),
                "{} debe ser demo",
                spec.marker_path
            );
            // …con la longitud por defecto de la herramienta y base en el suelo.
            assert_eq!(spec.scale[0], DEFAULT_PLANE_WIDTH);
            let base_y = spec.position[1] - spec.scale[1] * 0.5;
            assert!(base_y.abs() < f32::EPSILON, "base en el suelo: {base_y}");
        }

        // Los marcadores de usuario de las herramientas NO son demo.
        assert!(!is_demo_entity_path("[Colisionador]"));
        assert!(!is_demo_entity_path("[ExecutionArea]"));
    }
}
