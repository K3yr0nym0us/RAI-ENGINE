//! Raycast y selección de entidades y ejes del gizmo.

use super::*;

/// Radio de agarre en pantalla de un emisor (el mismo para pick y resaltado).
const EMITTER_PICK_RADIUS_PX: f32 = 28.0;
/// Mínimo de píxeles para poder agarrar el sol cuando está muy lejos.
const SUN_PICK_MIN_RADIUS_PX: f32 = 14.0;
/// Azul del hover de modelos, con alfa para que el disco sea translúcido.
const HOVER_FILL: [f32; 4] = [0.12, 0.60, 0.88, 0.30];
/// Círculo base de cada emisor en edición: mismo azul, más tenue que el hover.
const EMITTER_BASE_FILL: [f32; 4] = [0.12, 0.60, 0.88, 0.15];

/// Señal de visibilidad de los gizmos de escena en edición y de los helpers
/// de debug en play (la misma que ya usan el probe gizmo y los límites del
/// mundo en el render): visible en edición y en play con `debug_mode`
/// (IPC `set_debug_mode`, botón de debug junto a Play); oculta en play
/// normal y durante la edición de UI del jugador.
fn show_emitter_circles(
    preview_playing: bool,
    player_ui_edit_active: bool,
    debug_mode: bool,
) -> bool {
    (!preview_playing || debug_mode) && !player_ui_edit_active
}

/// Hover effectivo: el render de capturas oculta el resaltado bajo el ratón
/// sin tocar el estado guardado del usuario.
fn visible_hover<T: Copy>(hovered: Option<T>, suppress_mouse_hover: bool) -> Option<T> {
    if suppress_mouse_hover { None } else { hovered }
}

/// Key contribution of the hover state: `suppress_mouse_hover` masks the
/// hovered ids so cached overlay buffers rebuild per capture/normal frame.
fn mix_hover_state(
    hash: &mut u64,
    hovered_entity: Option<EntityId>,
    hovered_emitter: Option<u64>,
    suppress_mouse_hover: bool,
) {
    crate::engine3d::gizmo::mix_u64(hash, u64::from(suppress_mouse_hover));
    let hovered_entity = visible_hover(hovered_entity, suppress_mouse_hover);
    let hovered_emitter = visible_hover(hovered_emitter, suppress_mouse_hover);
    crate::engine3d::gizmo::mix_u64(hash, hovered_entity.map(u64::from).unwrap_or(0));
    crate::engine3d::gizmo::mix_u64(hash, hovered_emitter.unwrap_or(0));
}

/// Color del círculo de un emisor: el hover conserva el relleno actual como
/// énfasis; el resto lleva el círculo base, siempre visible en edición.
fn emitter_circle_color(hovered: bool, suppress_mouse_hover: bool) -> [f32; 4] {
    if hovered && !suppress_mouse_hover {
        HOVER_FILL
    } else {
        EMITTER_BASE_FILL
    }
}

/// Two-sided ray/triangle hit distance (Möller–Trumbore), in the ray's own
/// parameter scale. Pure geometry helper shared by entity picking and tests.
fn ray_triangle_distance(
    origin: glam::Vec3,
    dir: glam::Vec3,
    a: glam::Vec3,
    b: glam::Vec3,
    c: glam::Vec3,
) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let h = dir.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-10 {
        return None;
    }
    let s = origin - a;
    let u = s.dot(h) / det;
    let q = s.cross(e1);
    let v = dir.dot(q) / det;
    if u < -1e-5 || v < -1e-5 || u + v > 1.0 + 1e-5 {
        return None;
    }
    let t = e2.dot(q) / det;
    (t > 1e-4).then_some(t)
}

/// Nearest ray/triangle hit over cached CPU triangle data. Does not allocate
/// or rebuild anything per mouse move.
pub(crate) fn ray_mesh_distance(
    positions: &[[f32; 3]],
    indices: &[u32],
    origin: glam::Vec3,
    dir: glam::Vec3,
) -> Option<f32> {
    let mut best: Option<f32> = None;
    for tri in indices.as_chunks::<3>().0 {
        let (Some(&pa), Some(&pb), Some(&pc)) = (
            positions.get(tri[0] as usize),
            positions.get(tri[1] as usize),
            positions.get(tri[2] as usize),
        ) else {
            continue;
        };
        if let Some(t) = ray_triangle_distance(
            origin,
            dir,
            glam::Vec3::from_array(pa),
            glam::Vec3::from_array(pb),
            glam::Vec3::from_array(pc),
        ) && best.is_none_or(|b| t < b)
        {
            best = Some(t);
        }
    }
    best
}

/// Disco relleno en el plano de la cámara para marcar la zona clickeable.
/// Un único color en todos los vértices: se ve como un área homogénea.
fn filled_disc(
    origin: GlamVec3,
    right: GlamVec3,
    up: GlamVec3,
    radius: f32,
    color: [f32; 4],
) -> Vec<crate::engine3d::gizmo::GizmoVertex> {
    use crate::engine3d::gizmo::GizmoVertex;

    const SEGMENTS: usize = 48;
    let mut verts = Vec::with_capacity(SEGMENTS * 3);
    let point = |angle: f32| origin + (right * angle.cos() + up * angle.sin()) * radius;
    for segment in 0..SEGMENTS {
        let a = point(std::f32::consts::TAU * segment as f32 / SEGMENTS as f32);
        let b = point(std::f32::consts::TAU * (segment + 1) as f32 / SEGMENTS as f32);
        for p in [origin, a, b] {
            verts.push(GizmoVertex {
                position: p.to_array(),
                color,
            });
        }
    }
    verts
}

fn filled_hover_disc(
    origin: GlamVec3,
    right: GlamVec3,
    up: GlamVec3,
    radius: f32,
) -> Vec<crate::engine3d::gizmo::GizmoVertex> {
    filled_disc(origin, right, up, radius, HOVER_FILL)
}

impl State {
    pub fn entity_at_pixel(&self, pixel_x: f32, pixel_y: f32) -> Option<EntityId> {
        self.ray_cast(pixel_x, pixel_y)
    }

    /// Círculo en mundo que coincide con el halo de la partícula del sol. Lo
    /// comparten el pick y el resaltado de hover para que no se desalineen.
    fn sun_hover_circle(&self) -> Option<(GlamVec3, f32)> {
        let id = self.sun_entity.filter(|_| !self.sun_hidden)?;
        if self.world.get::<NonSelectable>(id).is_some() {
            return None;
        }
        let transform = self.world.get::<Transform>(id)?;
        let (sx, _) = self.project_to_screen(transform.position)?;

        let scale = transform
            .scale
            .x
            .abs()
            .min(transform.scale.y.abs())
            .min(transform.scale.z.abs());
        let mut radius = ((scale * 0.5 + 0.06).max(0.1)) * 4.5;
        let right = self
            .camera_view_matrix()
            .transpose()
            .x_axis
            .truncate()
            .normalize();
        let (sx_right, _) = self.project_to_screen(transform.position + right * radius)?;
        // Si está lejos, el halo puede quedar por debajo del mínimo de agarre.
        let px_per_m = (sx_right - sx).abs() / radius.max(1.0e-3);
        radius = radius.max(SUN_PICK_MIN_RADIUS_PX / px_per_m.max(1.0e-3));
        Some((transform.position, radius))
    }

    /// El sol no tiene malla: su zona clickeable es el halo de la partícula.
    pub fn sun_at_pixel(&self, pixel_x: f32, pixel_y: f32) -> Option<EntityId> {
        let id = self.sun_entity?;
        let (origin, radius) = self.sun_hover_circle()?;
        let (sx, sy) = self.project_to_screen(origin)?;
        let right = self
            .camera_view_matrix()
            .transpose()
            .x_axis
            .truncate()
            .normalize();
        let (sx_right, _) = self.project_to_screen(origin + right * radius)?;
        let radius_px = (sx_right - sx).abs().max(SUN_PICK_MIN_RADIUS_PX);

        let dx = sx - pixel_x;
        let dy = sy - pixel_y;
        (dx * dx + dy * dy <= radius_px * radius_px).then_some(id)
    }

    /// Nearest real-geometry hit distance of an entity against a world ray.
    /// The world AABB is only the broad phase; merged/cut/figure/static meshes
    /// test their cached CPU triangles so openings and frames let rays through.
    /// Entities without CPU geometry, animated/skinned models, probes and very
    /// thin local AABBs keep the AABB result as fallback.
    pub(crate) fn entity_ray_distance(
        &self,
        entity: EntityId,
        transform: &Transform,
        center: GlamVec3,
        half: GlamVec3,
        ray_origin: GlamVec3,
        ray_dir: GlamVec3,
    ) -> Option<f32> {
        let broad = Self::ray_intersects_aabb(ray_origin, ray_dir, center, half)?;
        if self.is_reflection_probe_entity(entity)
            || self.model_animation_bindings.contains_key(&entity)
            || self.play_character_entity == Some(entity)
        {
            return Some(broad);
        }
        let inverse = transform.to_matrix().inverse();
        if !inverse
            .to_cols_array_2d()
            .iter()
            .flatten()
            .all(|value| value.is_finite())
        {
            return Some(broad);
        }
        let local_o = inverse.transform_point3(ray_origin);
        let local_d = inverse.transform_vector3(ray_dir);
        let mut best: Option<f32> = None;
        let mut any_geometry = false;
        let mut missing = false;
        if let Some(parts) = self.world.get::<StaticModelParts>(entity) {
            for part in &parts.parts {
                self.trace_pick_mesh(
                    part.mesh_idx,
                    local_o,
                    local_d,
                    &mut best,
                    &mut any_geometry,
                    &mut missing,
                );
            }
        } else if let Some(mc) = self.world.get::<MeshComponent>(entity) {
            self.trace_pick_mesh(
                mc.mesh_idx,
                local_o,
                local_d,
                &mut best,
                &mut any_geometry,
                &mut missing,
            );
        } else {
            missing = true;
        }
        if let Some(t) = best {
            return Some(t);
        }
        if missing || !any_geometry {
            return Some(broad);
        }
        // Planar/very thin local meshes: avoid precision misses around edges.
        if let Some(aabb) = self.world.get::<MeshLocalAabb>(entity) {
            let size = (aabb.max - aabb.min).abs();
            if size.x.min(size.y).min(size.z) < 1e-4 {
                return Some(broad);
            }
        }
        None
    }

    fn trace_pick_mesh(
        &self,
        mesh_idx: usize,
        origin: glam::Vec3,
        dir: glam::Vec3,
        best: &mut Option<f32>,
        any_geometry: &mut bool,
        missing: &mut bool,
    ) {
        let Some(mesh) = self.meshes.get(mesh_idx) else {
            *missing = true;
            return;
        };
        if mesh.rt_positions.is_empty() || mesh.rt_indices.len() < 3 {
            *missing = true;
            return;
        }
        *any_geometry = true;
        if let Some(t) = ray_mesh_distance(&mesh.rt_positions, &mesh.rt_indices, origin, dir)
            && best.is_none_or(|b| t < b)
        {
            *best = Some(t);
        }
    }

    pub fn ray_cast(&self, pixel_x: f32, pixel_y: f32) -> Option<EntityId> {
        use glam::Vec4;

        if let Some(id) = self.sun_at_pixel(pixel_x, pixel_y) {
            return Some(id);
        }

        let w = self.size.width as f32;
        let h = self.size.height as f32;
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

        let mut closest: Option<(f32, EntityId)> = None;
        let mut memo = crate::engine3d::config_3d::model_ops::ModelBoundsMemo::default();
        let local_aabb = self.world.storage::<MeshLocalAabb>();
        for &entity in self.world.entities() {
            if self.world.get::<NonSelectable>(entity).is_some() {
                continue;
            }
            let Some(transform) = self.world.get::<Transform>(entity) else {
                continue;
            };
            let (center, half) = if self.is_reflection_probe_entity(entity) {
                self.reflection_probe_pick_aabb(transform)
            } else if self.world.get::<MeshComponent>(entity).is_none() {
                continue;
            } else {
                self.entity_world_pick_aabb_with_storage(entity, transform, &mut memo, local_aabb)
            };
            if closest.is_some_and(|(ct, _)| {
                Self::ray_intersects_aabb(ray_origin, world_dir, center, half)
                    .is_none_or(|broad| broad >= ct)
            }) {
                continue;
            }
            if let Some(t) =
                self.entity_ray_distance(entity, transform, center, half, ray_origin, world_dir)
                && closest.is_none_or(|(ct, _)| t < ct)
            {
                closest = Some((t, entity));
            }
        }
        closest.map(|(_, id)| id)
    }

    pub fn pick_entity(&mut self, pixel_x: f32, pixel_y: f32) {
        if self.player_ui_edit_active {
            return;
        }
        if self.socket_bone_pick_entity.is_some() {
            let _ = self.try_pick_socket_bone_click(pixel_x, pixel_y);
            return;
        }
        if self.bone_physics_pick_entity.is_some() {
            let _ = self.try_pick_bone_physics_click(pixel_x, pixel_y);
            return;
        }
        match self.ray_cast(pixel_x, pixel_y) {
            Some(entity) => {
                if self.ctrl_held {
                    if let Some(idx) = self.selected_entities.iter().position(|&e| e == entity) {
                        self.selected_entities.swap_remove(idx);
                        if self.selected_entity == Some(entity) {
                            self.selected_entity = self.selected_entities.last().copied();
                        }
                        if self.selected_entities.is_empty() {
                            self.selected_entity = None;
                            send_event(&EngineEvent::EntityDeselected);
                        } else if let Some(active_id) = self.selected_entity {
                            self.send_entity_selected_event(active_id);
                        }
                        send_event(&EngineEvent::MultiSelectChanged {
                            ids: self.selected_entities.clone(),
                        });
                        if self.sun_entity != Some(entity) {
                            self.sync_editor_camera_focus();
                        }
                        return;
                    } else {
                        self.selected_entities.push(entity);
                        self.selected_entity = Some(entity);
                    }
                } else {
                    if self.selected_entity == Some(entity)
                        && self.selected_entities.len() == 1
                        && self.selected_entities[0] == entity
                    {
                        return;
                    }
                    self.selected_entities.clear();
                    self.selected_entities.push(entity);
                    self.selected_entity = Some(entity);
                }
                self.send_entity_selected_event(entity);
                if self.editor_camera_entity == Some(entity) {
                    self.sync_editor_viewport_from_camera_entity();
                }
                if self.ctrl_held && self.selected_entities.len() > 1 {
                    send_event(&EngineEvent::MultiSelectChanged {
                        ids: self.selected_entities.clone(),
                    });
                }
                // El sol es un icono lejano: seleccionarlo no debe recentrar la
                // órbita (parece que el sol se acerca a la cámara). El gizmo es
                // quien debe moverlo.
                if self.sun_entity != Some(entity) {
                    self.sync_editor_camera_focus();
                }
            }
            None => {
                if !self.ctrl_held
                    && (self.selected_entity.is_some() || !self.selected_entities.is_empty())
                {
                    let was_sun = self
                        .sun_entity
                        .is_some_and(|id| self.selected_entity == Some(id));
                    self.selected_entity = None;
                    self.selected_entities.clear();
                    send_event(&EngineEvent::EntityDeselected);
                    if !was_sun {
                        self.sync_editor_camera_focus();
                    }
                }
            }
        }
    }

    pub fn project_to_screen(&self, p: GlamVec3) -> Option<(f32, f32)> {
        let w = self.size.width as f32;
        let h = self.size.height as f32;
        let vp = self.camera.proj_matrix(w / h) * self.camera_view_matrix();
        let c = vp * glam::Vec4::new(p.x, p.y, p.z, 1.0);
        if c.w <= 0.0 {
            return None;
        }
        Some(((c.x / c.w + 1.0) * 0.5 * w, (1.0 - c.y / c.w) * 0.5 * h))
    }

    /// Picking de emisores de partículas (F5): proyecta el origen de cada
    /// emisor de escena al espacio de pantalla y devuelve el más cercano al
    /// cursor dentro del radio de agarre. El clima (id reservado) no se pica.
    pub fn emitter_at_pixel(&self, pixel_x: f32, pixel_y: f32) -> Option<u64> {
        let radius2 = EMITTER_PICK_RADIUS_PX * EMITTER_PICK_RADIUS_PX;
        let mut best: Option<(f32, u64)> = None;
        for (id, origin) in self.particles.pickable().chain(self.water.pickable()) {
            let Some((sx, sy)) = self.project_to_screen(GlamVec3::from(origin)) else {
                continue;
            };
            let dx = sx - pixel_x;
            let dy = sy - pixel_y;
            let d2 = dx * dx + dy * dy;
            if d2 <= radius2 && best.is_none_or(|(best_d2, _)| d2 < best_d2) {
                best = Some((d2, id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Click IZQUIERDO del editor: solo selecciona entidades. Las propiedades
    /// de los emisores se abren con click DERECHO (ver `host.rs`), para no
    /// interferir con la selección/arrastre de modelos.
    pub fn pick_editor_click(&mut self, pixel_x: f32, pixel_y: f32) {
        self.pick_entity(pixel_x, pixel_y);
    }

    pub fn hover_highlight_overlay_key(&self) -> u64 {
        let mut hash = crate::engine3d::gizmo::overlay_hash();
        crate::engine3d::gizmo::mix_u64(&mut hash, u64::from(self.preview_playing));
        crate::engine3d::gizmo::mix_u64(&mut hash, u64::from(self.player_ui_edit_active));
        crate::engine3d::gizmo::mix_u64(&mut hash, u64::from(self.debug_mode));
        let view_t = self.camera_view_matrix().transpose();
        crate::engine3d::gizmo::mix_vec3(&mut hash, view_t.x_axis.truncate().to_array());
        crate::engine3d::gizmo::mix_vec3(&mut hash, view_t.y_axis.truncate().to_array());
        mix_hover_state(
            &mut hash,
            self.hovered_entity,
            self.hovered_emitter,
            self.suppress_mouse_hover,
        );
        crate::engine3d::gizmo::mix_u64(&mut hash, self.sun_entity.map(u64::from).unwrap_or(0));
        // Los círculos base de todos los emisores dependen de la posición de
        // la cámara (radio en pantalla) y de la lista de emisores pickables.
        crate::engine3d::gizmo::mix_vec3(&mut hash, self.camera_world_position().to_array());
        for (id, origin) in self.particles.pickable().chain(self.water.pickable()) {
            crate::engine3d::gizmo::mix_u64(&mut hash, id);
            crate::engine3d::gizmo::mix_vec3(&mut hash, origin);
        }
        if let Some((origin, radius)) = self.sun_hover_circle() {
            crate::engine3d::gizmo::mix_vec3(&mut hash, origin.to_array());
            crate::engine3d::gizmo::mix_f32(&mut hash, radius);
        }
        hash
    }

    /// Zona de hover del sol y círculos de los emisores de escena: un disco
    /// relleno y translúcido del mismo azul que resalta los modelos 3D, no un
    /// anillo de líneas. En edición (y en play con modo debug) cada emisor
    /// pickable lleva siempre su círculo base (radio de pick); el que está
    /// bajo el cursor conserva el relleno de hover como énfasis. En play
    /// normal no se pinta ninguno. El radio es exactamente el que usa el pick.
    pub fn hover_highlight_overlay_verts(&self) -> Vec<crate::engine3d::gizmo::GizmoVertex> {
        if !show_emitter_circles(
            self.preview_playing,
            self.player_ui_edit_active,
            self.debug_mode,
        ) {
            return Vec::new();
        }
        let view_t = self.camera_view_matrix().transpose();
        let right = view_t.x_axis.truncate().normalize();
        let up = view_t.y_axis.truncate().normalize();

        let hovered_entity = visible_hover(self.hovered_entity, self.suppress_mouse_hover);
        let hovered_emitter = visible_hover(self.hovered_emitter, self.suppress_mouse_hover);
        let mut verts = Vec::new();
        if hovered_entity.is_some_and(|id| self.sun_entity == Some(id))
            && let Some((origin, radius)) = self.sun_hover_circle()
        {
            verts.extend(filled_hover_disc(origin, right, up, radius));
        }

        for (id, origin) in self.particles.pickable().chain(self.water.pickable()) {
            let origin = GlamVec3::from(origin);
            let Some((sx, _)) = self.project_to_screen(origin) else {
                continue;
            };
            let Some((sx_right, _)) = self.project_to_screen(origin + right) else {
                continue;
            };
            let px_per_m = (sx_right - sx).abs().max(1.0e-3);
            let radius = (EMITTER_PICK_RADIUS_PX / px_per_m).clamp(0.05, 12.0);
            let color =
                emitter_circle_color(hovered_emitter == Some(id), self.suppress_mouse_hover);
            verts.extend(filled_disc(origin, right, up, radius, color));
        }
        verts
    }

    pub fn pick_gizmo_axis(&self, pixel_x: f32, pixel_y: f32) -> Option<usize> {
        if self.socket_bone_pick_entity.is_some() || self.bone_physics_pick_entity.is_some() {
            return None;
        }
        let origin = self.selection_center()?;
        match self.transform_gizmo.mode() {
            TransformGizmoMode::Translate => {
                self.pick_translate_gizmo_axis(origin, pixel_x, pixel_y)
            }
            TransformGizmoMode::Rotate => self.pick_rotate_gizmo_axis(origin, pixel_x, pixel_y),
        }
    }

    pub fn pick_translate_gizmo_axis(
        &self,
        origin: GlamVec3,
        pixel_x: f32,
        pixel_y: f32,
    ) -> Option<usize> {
        let so = self.project_to_screen(origin)?;

        let center_dist = ((pixel_x - so.0).powi(2) + (pixel_y - so.1).powi(2)).sqrt();
        if center_dist < editor_viewport_controls::GIZMO_CENTER_PICK_RADIUS_PX {
            return Some(editor_viewport_controls::GIZMO_CENTER_AXIS);
        }

        let gizmo_scale = self.transform_gizmo_world_scale().unwrap_or(1.0);
        let len = rai_engine_core::gizmo::axis_world_length(gizmo_scale);
        let axis_starts = self
            .transform_gizmo_axis_start_mesh()
            .unwrap_or([0.0, 0.0, 0.0]);
        const THRESH: f32 = 16.0;
        let dirs = [GlamVec3::X, GlamVec3::Y, GlamVec3::Z];

        let mut best: Option<(f32, usize)> = None;
        for (i, &dir) in dirs.iter().enumerate() {
            let start_world = origin + dir * axis_starts[i] * gizmo_scale;
            if let (Some(base), Some(tip)) = (
                self.project_to_screen(start_world),
                self.project_to_screen(start_world + dir * len),
            ) {
                let d = point_to_segment_2d(pixel_x, pixel_y, base.0, base.1, tip.0, tip.1);
                if d < THRESH && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
        }
        best.map(|(_, i)| i)
    }

    pub fn pick_rotate_gizmo_axis(
        &self,
        origin: GlamVec3,
        pixel_x: f32,
        pixel_y: f32,
    ) -> Option<usize> {
        let gizmo_scale = self.transform_gizmo_rotation_world_scale().unwrap_or(1.0);
        let radius = crate::engine3d::gizmo::GIZMO_ROTATION_RING_RADIUS * gizmo_scale;
        const THRESH: f32 = 18.0;
        const SEGMENTS: u32 = 48;

        let mut best: Option<(f32, usize)> = None;
        for axis in 0..3 {
            let mut prev_screen = None;
            for seg in 0..=SEGMENTS {
                let t = std::f32::consts::TAU * seg as f32 / SEGMENTS as f32;
                let local = crate::engine3d::gizmo::rotation_ring_point(axis, radius, t);
                let world = origin + GlamVec3::from_array(local);
                if let Some(screen) = self.project_to_screen(world) {
                    if let Some((px, py)) = prev_screen {
                        let d = point_to_segment_2d(pixel_x, pixel_y, px, py, screen.0, screen.1);
                        if d < THRESH && best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, axis));
                        }
                    }
                    prev_screen = Some(screen);
                }
            }
        }
        best.map(|(_, i)| i)
    }

    pub fn is_entity_selected(&self, id: EntityId) -> bool {
        self.selected_entities.contains(&id) || self.selected_entity == Some(id)
    }

    pub fn selected_entity_at_pixel(&self, pixel_x: f32, pixel_y: f32) -> Option<EntityId> {
        let hit = self.ray_cast(pixel_x, pixel_y)?;
        if self.is_entity_selected(hit) {
            Some(hit)
        } else {
            None
        }
    }

    pub fn selected_entity_ids(&self) -> Vec<EntityId> {
        if !self.selected_entities.is_empty() {
            self.selected_entities.clone()
        } else {
            self.selected_entity.into_iter().collect()
        }
    }

    pub fn update_hover(&mut self, pixel_x: f32, pixel_y: f32) {
        self.hovered_emitter = None;
        if self.player_ui_edit_active {
            return;
        }
        if self.socket_bone_pick_entity.is_some() {
            self.update_socket_bone_pick_hover(pixel_x, pixel_y);
            if self.hovered_entity.is_some() {
                self.hovered_entity = None;
                crate::engine3d::ipc::send_event(
                    &crate::engine3d::ipc::EngineEvent::EntityUnhovered,
                );
            }
            self.hovered_gizmo_axis = None;
            return;
        }
        if self.bone_physics_pick_entity.is_some() {
            self.update_bone_physics_pick_hover(pixel_x, pixel_y);
            if self.hovered_entity.is_some() {
                self.hovered_entity = None;
                crate::engine3d::ipc::send_event(
                    &crate::engine3d::ipc::EngineEvent::EntityUnhovered,
                );
            }
            self.hovered_gizmo_axis = None;
            return;
        }
        let prev_hover = self.hovered_entity;
        self.hovered_entity = self.ray_cast(pixel_x, pixel_y);
        self.hovered_gizmo_axis = self.pick_gizmo_axis(pixel_x, pixel_y);
        // El resaltado del emisor comparte prioridad con el hover de modelos:
        // si hay entidad bajo el cursor, manda ella (igual que en el click).
        if self.hovered_entity.is_none()
            && !self.is_preview_playing()
            && !crate::engine3d::config_compat::is_editor_placement_tool(&self.active_tool)
        {
            self.hovered_emitter = self.emitter_at_pixel(pixel_x, pixel_y);
        }
        match (prev_hover, self.hovered_entity) {
            (None, Some(id)) => crate::engine3d::ipc::send_event(
                &crate::engine3d::ipc::EngineEvent::EntityHovered { id },
            ),
            (Some(_), None) => crate::engine3d::ipc::send_event(
                &crate::engine3d::ipc::EngineEvent::EntityUnhovered,
            ),
            (Some(a), Some(b)) if a != b => crate::engine3d::ipc::send_event(
                &crate::engine3d::ipc::EngineEvent::EntityHovered { id: b },
            ),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_disc_is_filled_and_uses_one_uniform_color() {
        let verts = filled_hover_disc(GlamVec3::ZERO, GlamVec3::X, GlamVec3::Y, 2.0);
        assert_eq!(verts.len(), 48 * 3);
        assert!(verts.iter().all(|vertex| vertex.color == HOVER_FILL));
    }

    #[test]
    fn emitter_circles_show_in_edit_and_debug_play_only() {
        // (preview_playing, player_ui_edit_active, debug_mode)
        assert!(show_emitter_circles(false, false, false), "edición");
        assert!(show_emitter_circles(false, false, true), "edición + debug");
        assert!(!show_emitter_circles(true, false, false), "play normal");
        assert!(show_emitter_circles(true, false, true), "play + debug");
        assert!(
            !show_emitter_circles(false, true, false),
            "edición de UI del jugador"
        );
        assert!(
            !show_emitter_circles(true, true, true),
            "play + debug en edición de UI del jugador"
        );
    }

    #[test]
    fn hovered_emitter_keeps_hover_fill_others_get_base_circle() {
        assert_eq!(emitter_circle_color(true, false), HOVER_FILL);
        assert_eq!(emitter_circle_color(false, false), EMITTER_BASE_FILL);
        assert_eq!(emitter_circle_color(true, true), EMITTER_BASE_FILL);
        assert!(emitter_circle_color(false, false)[3] < emitter_circle_color(true, false)[3]);
        let verts = filled_disc(
            GlamVec3::ZERO,
            GlamVec3::X,
            GlamVec3::Y,
            2.0,
            emitter_circle_color(false, false),
        );
        assert_eq!(verts.len(), 48 * 3);
        assert!(verts.iter().all(|vertex| vertex.color == EMITTER_BASE_FILL));
    }

    #[test]
    fn suppressed_hover_hides_highlights_and_changes_overlay_key() {
        assert_eq!(visible_hover(Some(7u32), true), None);
        assert_eq!(visible_hover(Some(7u32), false), Some(7));
        let mut normal = crate::engine3d::gizmo::overlay_hash();
        mix_hover_state(&mut normal, Some(7), Some(9), false);
        let mut capture = crate::engine3d::gizmo::overlay_hash();
        mix_hover_state(&mut capture, Some(7), Some(9), true);
        let mut no_hover_capture = crate::engine3d::gizmo::overlay_hash();
        mix_hover_state(&mut no_hover_capture, None, None, true);
        let mut no_hover_normal = crate::engine3d::gizmo::overlay_hash();
        mix_hover_state(&mut no_hover_normal, None, None, false);
        assert_ne!(normal, capture);
        assert_ne!(capture, no_hover_normal);
        assert_eq!(capture, no_hover_capture);
    }

    fn quad(positions: &mut Vec<[f32; 3]>, indices: &mut Vec<u32>, a: [f32; 2], b: [f32; 2]) {
        let base = positions.len() as u32;
        positions.extend_from_slice(&[
            [a[0], a[1], 0.0],
            [b[0], a[1], 0.0],
            [b[0], b[1], 0.0],
            [a[0], b[1], 0.0],
        ]);
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    #[test]
    fn frame_opening_does_not_catch_rays_but_real_geometry_does() {
        // Frame: four bars around an opening [-1,1]^2; pane filling the opening.
        let mut frame_pos: Vec<[f32; 3]> = Vec::new();
        let mut frame_idx: Vec<u32> = Vec::new();
        quad(&mut frame_pos, &mut frame_idx, [-3.0, 1.0], [3.0, 2.0]); // top
        quad(&mut frame_pos, &mut frame_idx, [-3.0, -2.0], [3.0, -1.0]); // bottom
        quad(&mut frame_pos, &mut frame_idx, [-3.0, -1.0], [-1.0, 1.0]); // left
        quad(&mut frame_pos, &mut frame_idx, [1.0, -1.0], [3.0, 1.0]); // right
        let mut pane_pos: Vec<[f32; 3]> = Vec::new();
        let mut pane_idx: Vec<u32> = Vec::new();
        quad(&mut pane_pos, &mut pane_idx, [-1.0, -1.0], [1.0, 1.0]);
        let o = glam::Vec3::new(0.0, 0.0, 5.0);
        let dir = glam::Vec3::NEG_Z;
        assert_eq!(ray_mesh_distance(&frame_pos, &frame_idx, o, dir), None);
        let pane = ray_mesh_distance(&pane_pos, &pane_idx, o, dir).expect("pane hit");
        assert!((pane - 5.0).abs() < 1e-4);
        // Ray at the top bar still hits the frame.
        let bar = ray_mesh_distance(&frame_pos, &frame_idx, glam::Vec3::new(0.0, 1.5, 5.0), dir)
            .expect("bar hit");
        assert!((bar - 5.0).abs() < 1e-4);
    }

    #[test]
    fn nearest_real_hit_wins_between_pane_and_back_wall() {
        let mut front_pos = Vec::new();
        let mut front_idx = Vec::new();
        quad(&mut front_pos, &mut front_idx, [-1.0, -1.0], [1.0, 1.0]);
        let back_pos = front_pos
            .iter()
            .map(|p| [p[0], p[1], -3.0])
            .collect::<Vec<_>>();
        let o = glam::Vec3::new(0.0, 0.0, 5.0);
        let dir = glam::Vec3::NEG_Z;
        let front = ray_mesh_distance(&front_pos, &front_idx, o, dir).unwrap();
        let back = ray_mesh_distance(&back_pos, &front_idx, o, dir).unwrap();
        assert!(front < back);
    }
}
