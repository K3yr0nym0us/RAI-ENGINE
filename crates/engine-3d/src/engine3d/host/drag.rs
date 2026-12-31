use crate::engine3d::config_3d::editor_viewport_controls::GIZMO_CENTER_AXIS;
use crate::engine3d::config_3d::transform_gizmo::TransformGizmoMode;

pub(super) const ENTITY_CLICK_DRAG_THRESHOLD_PX: f32 = 5.0;

// ---------------------------------------------------------------------------
// Arrastre de entidades en el viewport (gizmo o libre en plano de vista)
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub(super) enum EntityDragMode {
    GizmoTranslate(usize),
    GizmoRotate {
        axis: usize,
        pivot: glam::Vec3,
        start_mouse: (f32, f32),
        plane_u: glam::Vec3,
        plane_v: glam::Vec3,
    },
    Free {
        plane_point: glam::Vec3,
        plane_normal: glam::Vec3,
        last_world: glam::Vec3,
    },
}

#[derive(Clone)]
pub(super) struct EntityGrabMode {
    pub(super) plane_point: glam::Vec3,
    pub(super) plane_normal: glam::Vec3,
    pub(super) start_world: glam::Vec3,
    pub(super) start_snapshots: Vec<crate::engine3d::engine::types::EntityTransformSnapshot>,
    pub(super) constraint_axis: Option<usize>,
}

pub(super) fn set_viewport_transform_constraint(
    entity_grab: &mut Option<EntityGrabMode>,
    axis: usize,
) {
    if let Some(session) = entity_grab.as_mut() {
        session.constraint_axis = Some(axis);
    }
}

pub(super) fn collect_transform_snapshots(
    state: &crate::engine3d::engine::State,
) -> Vec<crate::engine3d::engine::types::EntityTransformSnapshot> {
    let selected_ids = state.selected_entity_ids();
    let mut snapshots = Vec::new();
    for sel_id in selected_ids {
        if let Some(t) = state.world.get::<crate::engine3d::ecs::Transform>(sel_id) {
            snapshots.push((
                sel_id,
                t.position.to_array(),
                [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w],
                t.scale.to_array(),
            ));
        }
    }
    snapshots
}

pub(super) fn clear_entity_drag_fields(
    entity_drag: &mut Option<EntityDragMode>,
    entity_drag_start: &mut Option<Vec<crate::engine3d::engine::types::EntityTransformSnapshot>>,
    state: &mut crate::engine3d::engine::State,
) {
    *entity_drag = None;
    *entity_drag_start = None;
    state.set_active_gizmo_axis(None);
    state.set_snap_hint_visible(false);
    state.finish_transform_gizmo_rotation_drag();
}

/// `true` mientras se arrastra un anillo de rotación del gizmo.
pub(super) fn rotation_drag_active(entity_drag: &Option<EntityDragMode>) -> bool {
    matches!(entity_drag, Some(EntityDragMode::GizmoRotate { .. }))
}

pub(super) fn begin_entity_drag_fields(
    entity_drag: &mut Option<EntityDragMode>,
    entity_drag_start: &mut Option<Vec<crate::engine3d::engine::types::EntityTransformSnapshot>>,
    state: &mut crate::engine3d::engine::State,
    mode: EntityDragMode,
    set_snap_hint: bool,
) {
    *entity_drag = Some(mode);
    *entity_drag_start = Some(collect_transform_snapshots(state));
    state.set_snap_hint_visible(set_snap_hint);
    if let EntityDragMode::GizmoTranslate(axis) | EntityDragMode::GizmoRotate { axis, .. } = mode {
        state.set_active_gizmo_axis(Some(axis));
    } else {
        state.set_active_gizmo_axis(None);
    }
}

pub(super) fn try_begin_entity_drag_at_press(
    entity_drag: &mut Option<EntityDragMode>,
    entity_drag_start: &mut Option<Vec<crate::engine3d::engine::types::EntityTransformSnapshot>>,
    left_click_pos: &mut Option<(f32, f32)>,
    state: &mut crate::engine3d::engine::State,
    cur: (f32, f32),
) {
    let axis = if state.pivot_edit_mode.is_none() {
        state.pick_gizmo_axis(cur.0, cur.1)
    } else {
        None
    };

    if let Some(axis) = axis {
        if axis == GIZMO_CENTER_AXIS
            && state.transform_gizmo.mode() == TransformGizmoMode::Translate
        {
            let gizmo_axes_only = state
                .selected_entity_ids()
                .iter()
                .copied()
                .any(|id| state.sun_entity == Some(id) || state.is_reflection_probe_entity(id));
            if gizmo_axes_only {
                *left_click_pos = None;
                return;
            }
            if let Some(plane_point) = state.selection_center() {
                let plane_normal = state.camera.view_forward();
                if let Some(last_world) =
                    state.free_drag_world_point(cur.0, cur.1, plane_point, plane_normal)
                {
                    begin_entity_drag_fields(
                        entity_drag,
                        entity_drag_start,
                        state,
                        EntityDragMode::Free {
                            plane_point,
                            plane_normal,
                            last_world,
                        },
                        false,
                    );
                }
            }
        } else if axis <= 2 {
            match state.transform_gizmo.mode() {
                TransformGizmoMode::Translate => {
                    begin_entity_drag_fields(
                        entity_drag,
                        entity_drag_start,
                        state,
                        EntityDragMode::GizmoTranslate(axis),
                        false,
                    );
                }
                TransformGizmoMode::Rotate => {
                    let Some(pivot) = state.selection_center() else {
                        return;
                    };
                    let axis_world = [glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z][axis];
                    let (plane_u, plane_v) =
                        crate::engine3d::config_3d::editor_viewport_controls::rotation_plane_basis(
                            axis_world,
                            state.camera.view_forward(),
                        );
                    begin_entity_drag_fields(
                        entity_drag,
                        entity_drag_start,
                        state,
                        EntityDragMode::GizmoRotate {
                            axis,
                            pivot,
                            start_mouse: cur,
                            plane_u,
                            plane_v,
                        },
                        false,
                    );
                }
            }
        }
        *left_click_pos = None;
        return;
    }

    *left_click_pos = Some(cur);
}

pub(super) fn try_promote_left_click_to_entity_drag(
    entity_drag: &mut Option<EntityDragMode>,
    entity_drag_start: &mut Option<Vec<crate::engine3d::engine::types::EntityTransformSnapshot>>,
    left_click_pos: &mut Option<(f32, f32)>,
    state: &mut crate::engine3d::engine::State,
    press: (f32, f32),
    current: (f32, f32),
) {
    if entity_drag.is_some() {
        return;
    }
    let dx = (current.0 - press.0).abs();
    let dy = (current.1 - press.1).abs();
    if dx < ENTITY_CLICK_DRAG_THRESHOLD_PX && dy < ENTITY_CLICK_DRAG_THRESHOLD_PX {
        return;
    }

    let Some(hit) = state.selected_entity_at_pixel(press.0, press.1) else {
        return;
    };
    // El sol y las sondas se mueven SOLO con las flechas del gizmo.
    if state.sun_entity == Some(hit) || state.is_reflection_probe_entity(hit) {
        return;
    }
    if let Some(plane_point) = state.selection_center() {
        let plane_normal = state.camera.view_forward();
        if let Some(last_world) =
            state.free_drag_world_point(current.0, current.1, plane_point, plane_normal)
        {
            begin_entity_drag_fields(
                entity_drag,
                entity_drag_start,
                state,
                EntityDragMode::Free {
                    plane_point,
                    plane_normal,
                    last_world,
                },
                false,
            );
            *left_click_pos = None;
        }
    }
}

pub(super) fn finish_entity_drag_fields(
    entity_drag: &mut Option<EntityDragMode>,
    entity_drag_start: &mut Option<Vec<crate::engine3d::engine::types::EntityTransformSnapshot>>,
    state: &mut crate::engine3d::engine::State,
) {
    if let Some(start_snapshots) = entity_drag_start.take() {
        let mut changed_snapshots: Vec<crate::engine3d::engine::types::EntityTransformSnapshot> =
            Vec::new();
        for (id, pos, rot, scl) in start_snapshots {
            if let Some(t) = state.world.get::<crate::engine3d::ecs::Transform>(id) {
                let changed = t.position.to_array() != pos
                    || [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w] != rot
                    || t.scale.to_array() != scl;
                if changed {
                    changed_snapshots.push((id, pos, rot, scl));
                }
            }
        }
        if !changed_snapshots.is_empty() {
            if changed_snapshots.len() == 1 {
                let (id, pos, rot, scl) = changed_snapshots[0];
                state.push_undo_transform(id, pos, rot, scl);
            } else {
                state.push_undo_transforms(changed_snapshots);
            }
        }
    }
    clear_entity_drag_fields(entity_drag, entity_drag_start, state);
}

pub(super) fn try_begin_entity_grab(
    state: &crate::engine3d::engine::State,
    cursor: (f32, f32),
) -> Option<EntityGrabMode> {
    if state.pivot_edit_mode.is_some() || state.selected_entity_ids().is_empty() {
        return None;
    }
    let plane_point = state.selection_center()?;
    let plane_normal = state.camera.view_forward();
    let start_world = state.free_drag_world_point(cursor.0, cursor.1, plane_point, plane_normal)?;
    Some(EntityGrabMode {
        plane_point,
        plane_normal,
        start_world,
        start_snapshots: collect_transform_snapshots(state),
        constraint_axis: None,
    })
}

pub(super) fn cancel_entity_grab(
    entity_grab: &mut Option<EntityGrabMode>,
    state: &mut crate::engine3d::engine::State,
) {
    if let Some(session) = entity_grab.take() {
        state.restore_transform_snapshots(&session.start_snapshots);
        state.set_snap_hint_visible(false);
    }
}

pub(super) fn finish_entity_grab_confirm(
    entity_grab: &mut Option<EntityGrabMode>,
    state: &mut crate::engine3d::engine::State,
) {
    let Some(session) = entity_grab.take() else {
        return;
    };
    let mut changed_snapshots: Vec<crate::engine3d::engine::types::EntityTransformSnapshot> =
        Vec::new();
    for (id, pos, rot, scl) in session.start_snapshots {
        if let Some(t) = state.world.get::<crate::engine3d::ecs::Transform>(id) {
            let changed = t.position.to_array() != pos
                || [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w] != rot
                || t.scale.to_array() != scl;
            if changed {
                changed_snapshots.push((id, pos, rot, scl));
            }
        }
    }
    if !changed_snapshots.is_empty() {
        if changed_snapshots.len() == 1 {
            let (id, pos, rot, scl) = changed_snapshots[0];
            state.push_undo_transform(id, pos, rot, scl);
        } else {
            state.push_undo_transforms(changed_snapshots);
        }
    }
    state.set_snap_hint_visible(false);
}
