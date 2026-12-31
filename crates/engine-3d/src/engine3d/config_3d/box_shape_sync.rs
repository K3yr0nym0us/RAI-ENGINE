//! Keeps a primitive figure's saved shape in sync with its transform size.
//!
//! A `[Box]` entity renders a unit mesh scaled by `Transform::scale`, but its
//! `BoxShapeSnapshot` stores the authored width/height/depth (used to rebuild
//! the mesh, texture tiling and collision on load). Both must agree whenever
//! the figure size changes through the engine.

use rai_engine_core::texture_library;

use crate::engine3d::ipc::BoxShapeSnapshot;

/// Smallest size a figure snapshot accepts (same floor as the shape editor).
pub(crate) const MIN_FIGURE_SIZE: f32 = 0.05;
const SIZE_EPSILON: f32 = 1e-4;
const DEFAULT_REPEAT_TOLERANCE: f32 = 0.011;

/// Width/height/depth of a figure whose transform scale is `scale`.
pub(crate) fn figure_size_from_scale(scale: [f32; 3]) -> [f32; 3] {
    scale.map(|value| {
        if value.is_finite() {
            value.abs().max(MIN_FIGURE_SIZE)
        } else {
            MIN_FIGURE_SIZE
        }
    })
}

fn has_texture(shape: &BoxShapeSnapshot) -> bool {
    shape
        .texture_path
        .as_deref()
        .is_some_and(|path| !path.trim().is_empty())
}

fn material_for_texture(path: Option<&str>) -> Option<&'static texture_library::Material> {
    let path = path?.trim();
    if path.is_empty() {
        return None;
    }
    texture_library::material_for_reference(path)
        .or_else(|| texture_library::material_for_project_path(path))
}

fn material_tile_meters(path: Option<&str>) -> Option<f32> {
    material_for_texture(path).map(|material| material.tile_meters)
}

fn same_texture_source(old: Option<&str>, new: Option<&str>) -> bool {
    if old == new {
        return true;
    }
    match (material_for_texture(old), material_for_texture(new)) {
        (Some(old), Some(new)) => old.id == new.id,
        _ => false,
    }
}

fn size_changed(old_size: [f32; 3], new_size: [f32; 3]) -> bool {
    old_size
        .iter()
        .zip(new_size)
        .any(|(old, new)| (old.abs() - new.abs()).abs() > SIZE_EPSILON)
}

/// Repeat for `shape` grown/shrunk from `old_size` to `new_size`.
///
/// A library material whose repeat was the real-size default gets the new
/// default directly (exact, no rounding drift on repeated undo/redo). Custom
/// tiling keeps the tile density it had on the old size.
fn resized_repeat(shape: &BoxShapeSnapshot, old_size: [f32; 3], new_size: [f32; 3]) -> [f32; 2] {
    let old_size = old_size.map(f32::abs);
    let new_size = new_size.map(f32::abs);
    if let Some(tile) = material_tile_meters(shape.texture_path.as_deref()) {
        let expected = texture_library::default_repeat(&shape.shape, old_size, tile);
        let matches_default = shape
            .texture_repeat
            .iter()
            .zip(expected.iter())
            .all(|(current, expected)| (*current - *expected).abs() <= DEFAULT_REPEAT_TOLERANCE);
        if matches_default {
            return texture_library::default_repeat(&shape.shape, new_size, tile);
        }
    }
    texture_library::resize_repeat(&shape.shape, shape.texture_repeat, old_size, new_size)
}

/// Syncs a figure snapshot size (and real-size tiling) to a transform scale.
/// Returns `true` when anything changed.
pub(crate) fn resize_box_shape_to_scale(shape: &mut BoxShapeSnapshot, scale: [f32; 3]) -> bool {
    let old_size = [shape.width, shape.height, shape.depth].map(f32::abs);
    let new_size = figure_size_from_scale(scale);
    if !size_changed(old_size, new_size) {
        return false;
    }
    if has_texture(shape) {
        shape.texture_repeat = resized_repeat(shape, old_size, new_size);
    }
    shape.width = new_size[0];
    shape.height = new_size[1];
    shape.depth = new_size[2];
    if let Some(radii) = shape.edge_radii {
        let clamped = crate::engine3d::mesh::clamp_edge_radii(radii, new_size);
        shape.edge_radii = clamped.iter().any(|value| *value > 0.0).then_some(clamped);
    }
    true
}

/// Applies the shape snapshot size just received from `set_box_shape` while
/// keeping real-size tiling when only the size changed.
pub(crate) fn resize_box_shape_after_snapshot_edit(
    shape: &mut BoxShapeSnapshot,
    previous: &BoxShapeSnapshot,
) -> bool {
    if shape.shape != previous.shape
        || !same_texture_source(
            shape.texture_path.as_deref(),
            previous.texture_path.as_deref(),
        )
        || shape.texture_repeat != previous.texture_repeat
    {
        return false;
    }
    let old_size = [previous.width, previous.height, previous.depth].map(f32::abs);
    let new_size = [shape.width, shape.height, shape.depth].map(f32::abs);
    if !size_changed(old_size, new_size) {
        return false;
    }
    if has_texture(shape) {
        shape.texture_repeat = resized_repeat(shape, old_size, new_size);
    }
    true
}

/// Shape (size + tiling) to rebuild a saved figure with, taking the saved
/// transform scale as authoritative. Legacy files whose snapshot still has an
/// older size are corrected here; already synced files are left untouched.
pub(crate) fn prepare_box_shape_for_saved_scale(
    mut shape: BoxShapeSnapshot,
    scale: [f32; 3],
) -> BoxShapeSnapshot {
    resize_box_shape_to_scale(&mut shape, scale);
    shape
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine3d::engine::load_proyect::SavedEntity3D;
    use crate::engine3d::mesh::BoxShapeKind;

    fn library_shape(kind: BoxShapeKind, size: [f32; 3]) -> (BoxShapeSnapshot, f32) {
        let material = texture_library::materials()
            .first()
            .expect("texture library has materials");
        let mut shape = BoxShapeSnapshot {
            shape: kind.as_str().to_string(),
            width: size[0],
            height: size[1],
            depth: size[2],
            texture_path: Some(format!(
                "{}{}",
                texture_library::REFERENCE_PREFIX,
                material.id
            )),
            ..Default::default()
        };
        shape.texture_repeat = texture_library::default_repeat(
            &shape.shape,
            [shape.width, shape.height, shape.depth],
            material.tile_meters,
        );
        (shape, material.tile_meters)
    }

    #[test]
    fn every_primitive_keeps_its_size_and_real_tiling_when_scaled() {
        for &kind in BoxShapeKind::all() {
            let (mut shape, tile) = library_shape(kind, [1.0, 1.0, 1.0]);
            let new_scale = [3.0, 2.0, 4.0];
            assert!(resize_box_shape_to_scale(&mut shape, new_scale), "{kind:?}");
            assert_eq!(
                [shape.width, shape.height, shape.depth],
                new_scale,
                "{kind:?}"
            );
            assert_eq!(
                shape.texture_repeat,
                texture_library::default_repeat(kind.as_str(), new_scale, tile),
                "{kind:?}"
            );
            assert!(
                !resize_box_shape_to_scale(&mut shape, new_scale),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn custom_tiling_keeps_its_density_when_scaled() {
        let mut shape = BoxShapeSnapshot {
            width: 1.0,
            height: 1.0,
            depth: 1.0,
            texture_path: Some("textures/shapes/custom.raiasset".to_string()),
            texture_repeat: [2.0, 3.0],
            ..Default::default()
        };
        assert!(resize_box_shape_to_scale(&mut shape, [2.0, 1.0, 1.0]));
        assert_eq!(shape.texture_repeat, [4.0, 3.0]);
        assert!(resize_box_shape_to_scale(&mut shape, [1.0, 1.0, 1.0]));
        assert_eq!(shape.texture_repeat, [2.0, 3.0]);
    }

    #[test]
    fn saving_after_scaling_and_reloading_keeps_size_tiling_and_collision() {
        let (shape, tile) = library_shape(BoxShapeKind::Stairs, [1.0, 1.0, 1.0]);
        let mut edited = shape.clone();
        let scale = [3.0, 2.0, 4.0];
        assert!(resize_box_shape_to_scale(&mut edited, scale));
        let expected_repeat = texture_library::default_repeat("stairs", scale, tile);

        let saved = serde_json::json!({
            "id": 12,
            "name": "Stairs",
            "category": "object",
            "model": "[Box]",
            "position": [1.0, 2.0, 3.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": scale,
            "box_shape": edited,
        });
        let entity: SavedEntity3D = serde_json::from_value(saved).expect("saved entity");
        assert_eq!(entity.scale, scale);
        let loaded = prepare_box_shape_for_saved_scale(
            entity.box_shape.clone().expect("box shape"),
            entity.scale,
        );
        assert_eq!([loaded.width, loaded.height, loaded.depth], scale);
        assert_eq!(loaded.texture_repeat, expected_repeat);
        // The collision box comes from the restored transform size.
        let half = entity.scale.map(|value| value * 0.5);
        assert_eq!(half, [1.5, 1.0, 2.0]);
        // Applying the saved scale again does not scale anything twice.
        let again =
            prepare_box_shape_for_saved_scale(entity.box_shape.expect("box shape"), entity.scale);
        assert_eq!(again, loaded);
    }

    #[test]
    fn legacy_scaled_figure_recovers_saved_transform_size_without_double_scaling() {
        let (shape, tile) = library_shape(BoxShapeKind::Arch, [1.0, 1.0, 1.0]);
        let saved_scale = [2.0, 1.5, 0.5];
        let saved = serde_json::json!({
            "id": 4,
            "name": "Arch",
            "category": "object",
            "model": "[Box]",
            "position": [0.0, 0.0, 0.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": saved_scale,
            "box_shape": shape,
        });
        let entity: SavedEntity3D = serde_json::from_value(saved).expect("saved entity");
        let loaded =
            prepare_box_shape_for_saved_scale(entity.box_shape.expect("box shape"), entity.scale);
        let expected_size = figure_size_from_scale(saved_scale);
        assert_eq!([loaded.width, loaded.height, loaded.depth], expected_size);
        assert_eq!(
            loaded.texture_repeat,
            texture_library::default_repeat("arch", expected_size, tile)
        );
        // A second pass leaves the recovered shape as is.
        let mut again = loaded.clone();
        assert!(!resize_box_shape_to_scale(&mut again, saved_scale));
        assert_eq!(again, loaded);
    }

    #[test]
    fn editing_only_the_shape_size_adjusts_tiling_without_touching_custom_tiling() {
        let (previous, tile) = library_shape(BoxShapeKind::Torus, [1.0, 1.0, 1.0]);
        let mut edited = previous.clone();
        edited.width = 2.0;
        edited.depth = 2.0;
        assert!(resize_box_shape_after_snapshot_edit(&mut edited, &previous));
        assert_eq!(
            edited.texture_repeat,
            texture_library::default_repeat("torus", [2.0, 1.0, 2.0], tile)
        );

        let (cube, _) = library_shape(BoxShapeKind::Cube, [1.0, 1.0, 1.0]);
        let mut previous = cube;
        previous.texture_repeat = [5.0, 7.0];
        let mut custom = previous.clone();
        custom.height = 3.0;
        custom.depth = 3.0;
        assert!(resize_box_shape_after_snapshot_edit(&mut custom, &previous));
        assert_ne!(custom.texture_repeat, [5.0, 7.0]);
        let before = previous.clone();
        let mut edited_repeat = previous;
        edited_repeat.texture_repeat = [9.0, 9.0];
        edited_repeat.height = 3.0;
        assert!(!resize_box_shape_after_snapshot_edit(
            &mut edited_repeat,
            &before
        ));
        assert_eq!(edited_repeat.texture_repeat, [9.0, 9.0]);
    }
}
