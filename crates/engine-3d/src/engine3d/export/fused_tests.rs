use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use glam::{Quat, Vec3};

use super::fused::{export_world_glb_fused, prepare_fused_world_export};
use crate::engine3d::ecs::{EntityId, NameComponent, SurfacePbr, Transform, World};
use crate::engine3d::entity_save_meta::{EntitySaveMeta, EntitySaveRegistry};
use crate::engine3d::ipc::BoxShapeSnapshot;
use crate::engine3d::merge::data::{MergedMesh, MergedPart, MergedSubmesh, SculptOrigin};
use crate::engine3d::merge::union::union_solids;
use crate::engine3d::mesh::{BoxShapeKind, build_shape_cpu};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir()
            .join("rai_glb_fused_export_tests")
            .join(format!("{label}_{}_{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn figure_meta(shape: BoxShapeSnapshot) -> EntitySaveMeta {
    EntitySaveMeta {
        kind: "model".to_string(),
        path: "[Box]".to_string(),
        visual_model_path: None,
        entity_category: None,
        box_shape: Some(shape),
        merged_mesh: None,
    }
}

fn spawn_figure(
    world: &mut World,
    registry: &mut EntitySaveRegistry,
    name: &str,
    shape: BoxShapeSnapshot,
    transform: Transform,
) -> EntityId {
    let id = world.spawn(Some(name));
    world.insert(id, transform);
    registry.register_meta(id, figure_meta(shape));
    id
}

fn cube_mesh(color: [f32; 4], texture_path: Option<String>) -> MergedMesh {
    let (vertices, indices, _) = build_shape_cpu(BoxShapeKind::Cube, [1.0, 1.0], 1);
    MergedMesh {
        submeshes: vec![MergedSubmesh {
            color,
            texture_path,
            texture_repeat: [1.0, 1.0],
            positions: vertices.iter().map(|v| v.position).collect(),
            normals: vertices.iter().map(|v| v.normal).collect(),
            uvs: vertices.iter().map(|v| v.uv).collect(),
            indices,
        }],
        parts: vec![MergedPart {
            center: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            half: [0.5; 3],
        }],
        origin: None,
    }
}

fn spawn_merged(
    world: &mut World,
    registry: &mut EntitySaveRegistry,
    name: &str,
    mesh: MergedMesh,
    transform: Transform,
) -> EntityId {
    let id = world.spawn(Some(name));
    world.insert(id, transform);
    registry.register_meta(
        id,
        EntitySaveMeta {
            kind: "model".to_string(),
            path: "[Merged]".to_string(),
            visual_model_path: None,
            entity_category: None,
            box_shape: None,
            merged_mesh: Some(Arc::new(mesh)),
        },
    );
    id
}

fn write_png(path: &Path, side: u32, pixel: [u8; 4]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("image dir");
    }
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for _ in 0..side * side {
        rgba.extend_from_slice(&pixel);
    }
    image::RgbaImage::from_raw(side, side, rgba)
        .expect("image buffer")
        .write_to(
            &mut std::fs::File::create(path).expect("create png"),
            image::ImageFormat::Png,
        )
        .expect("write png");
}

fn textured_mixed_scene(dir: &TempDir) -> (World, EntitySaveRegistry, Vec<EntityId>, String) {
    let texture = dir.path.join("wood.png");
    write_png(&texture, 4, [180, 120, 60, 255]);

    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    // Rounded cube, a textured rotated cube and a cut-style merged piece whose
    // origin remembers the figure before cutting.
    let rounded = spawn_figure(
        &mut world,
        &mut registry,
        "Rounded",
        BoxShapeSnapshot {
            shape: "cube".to_string(),
            color: [0.82, 0.2, 0.1, 1.0],
            edge_radii: Some([0.08; 12]),
            ..Default::default()
        },
        Transform::default(),
    );
    world.insert(
        rounded,
        SurfacePbr {
            roughness: 0.05,
            metallic: 1.0,
            ior: 0.0,
            opacity: 1.0,
        },
    );
    let textured = spawn_figure(
        &mut world,
        &mut registry,
        "Textured",
        BoxShapeSnapshot {
            shape: "cube".to_string(),
            color: [1.0, 1.0, 1.0, 1.0],
            texture_path: Some(texture.to_string_lossy().into_owned()),
            ..Default::default()
        },
        Transform {
            position: Vec3::new(1.0, 0.1, 0.0),
            rotation: Quat::from_rotation_y(0.35),
            scale: Vec3::new(1.0, 0.8, 1.0),
        },
    );
    let mut cut = cube_mesh([0.15, 0.35, 0.85, 1.0], None);
    cut.origin = Some(SculptOrigin::Figure(BoxShapeSnapshot::default()));
    let cut_id = spawn_merged(
        &mut world,
        &mut registry,
        "Cut",
        cut,
        Transform {
            position: Vec3::new(0.45, 0.55, 0.4),
            rotation: Quat::from_rotation_z(0.5),
            scale: Vec3::new(0.8, 1.2, 0.9),
        },
    );
    (
        world,
        registry,
        vec![rounded, textured, cut_id],
        "Rounded".to_string(),
    )
}

fn fused_reference_export(
    world: &World,
    registry: &EntitySaveRegistry,
    ids: &[EntityId],
    name: &str,
    path: &Path,
    extract_dir: &Path,
) {
    let input = prepare_fused_world_export(world, registry, ids, path, Some(extract_dir), None)
        .expect("prepare");
    let union = union_solids(&input.solids, &input.materials).expect("union");
    let mut fused_world = World::new();
    let mut fused_registry = EntitySaveRegistry::new();
    let merged = spawn_merged(
        &mut fused_world,
        &mut fused_registry,
        name,
        union.mesh,
        Transform {
            position: union.pivot.as_vec3(),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    if let Some(pbr) = world.get::<SurfacePbr>(ids[0]).copied() {
        fused_world.insert(merged, pbr);
    }
    super::export_world_glb(
        &fused_world,
        &fused_registry,
        &[merged],
        path,
        Some(extract_dir),
    )
    .expect("reference fuse then export");
}

#[test]
fn fused_export_matches_fuse_then_export_for_rounded_textured_and_cut_pieces() {
    let dir = TempDir::new("equivalence");
    let (world, registry, ids, name) = textured_mixed_scene(&dir);
    let fused_path = dir.path.join("virtual.glb");
    let report =
        export_world_glb_fused(&world, &registry, &ids, &fused_path, Some(&dir.path), None)
            .expect("virtual fused export");
    assert_eq!(report.exported_entities, 1);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    let reference_path = dir.path.join("reference.glb");
    fused_reference_export(&world, &registry, &ids, &name, &reference_path, &dir.path);
    let virtual_bytes = std::fs::read(&fused_path).expect("virtual glb");
    let reference_bytes = std::fs::read(&reference_path).expect("reference glb");
    assert_eq!(
        virtual_bytes.len(),
        reference_bytes.len(),
        "fused export size differs from fuse then export"
    );
    assert_eq!(
        virtual_bytes, reference_bytes,
        "fused export bytes differ from fuse then export"
    );
}

fn meta_snapshot(registry: &EntitySaveRegistry) -> Vec<(EntityId, EntitySaveMeta)> {
    let mut entries: Vec<(EntityId, EntitySaveMeta)> = registry
        .meta
        .iter()
        .map(|(&id, meta)| (id, meta.clone()))
        .collect();
    entries.sort_by_key(|(id, _)| *id);
    entries
}

struct WorldSnapshot {
    entities: Vec<EntityId>,
    names: Vec<Option<String>>,
    transforms: Vec<[f32; 10]>,
    meta: Vec<(EntityId, EntitySaveMeta)>,
}

fn snapshot(world: &World, registry: &EntitySaveRegistry) -> WorldSnapshot {
    let entities = world.entities().to_vec();
    let names = entities
        .iter()
        .map(|&id| world.get::<NameComponent>(id).map(|n| n.name.clone()))
        .collect();
    let transforms = entities
        .iter()
        .map(|&id| {
            let t = world.get::<Transform>(id).expect("transform");
            let p = t.position.to_array();
            let r = t.rotation.to_array();
            let s = t.scale.to_array();
            [p[0], p[1], p[2], r[0], r[1], r[2], r[3], s[0], s[1], s[2]]
        })
        .collect();
    WorldSnapshot {
        entities,
        names,
        transforms,
        meta: meta_snapshot(registry),
    }
}

fn assert_snapshot_eq(world: &World, registry: &EntitySaveRegistry, before: &WorldSnapshot) {
    let after = snapshot(world, registry);
    assert_eq!(after.entities, before.entities);
    assert_eq!(after.names, before.names);
    assert_eq!(after.transforms, before.transforms);
    assert_eq!(after.meta, before.meta);
}

#[test]
fn fused_export_leaves_scene_world_and_registry_unchanged() {
    let dir = TempDir::new("unchanged");
    let (world, registry, ids, _) = textured_mixed_scene(&dir);
    let before = snapshot(&world, &registry);
    let path = dir.path.join("unchanged.glb");
    export_world_glb_fused(&world, &registry, &ids, &path, Some(&dir.path), None)
        .expect("virtual fused export");
    assert_snapshot_eq(&world, &registry, &before);
    assert!(path.exists());
}

#[test]
fn fused_export_reports_non_fusible_pieces_and_writes_nothing() {
    let dir = TempDir::new("blocked");
    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let figure = spawn_figure(
        &mut world,
        &mut registry,
        "Box",
        BoxShapeSnapshot::default(),
        Transform::default(),
    );
    let model_path = dir.path.join("robot.glb");
    std::fs::write(&model_path, b"source model bytes").expect("write source model");
    let imported = world.spawn(Some("Robot"));
    world.insert(imported, Transform::default());
    registry.register_meta(
        imported,
        EntitySaveMeta {
            kind: "model".to_string(),
            path: model_path.to_string_lossy().into_owned(),
            visual_model_path: None,
            entity_category: Some("character".to_string()),
            box_shape: None,
            merged_mesh: None,
        },
    );
    let before = snapshot(&world, &registry);
    let path = dir.path.join("blocked.glb");
    let error = export_world_glb_fused(
        &world,
        &registry,
        &[figure, imported],
        &path,
        Some(&dir.path),
        None,
    )
    .expect_err("non-fusible piece must fail");
    assert!(
        error.contains(&format!("Entity {imported} cannot be exported fused")),
        "{error}"
    );
    assert!(
        error.contains("only figures and merged entities"),
        "{error}"
    );
    assert!(!path.exists());
    assert_snapshot_eq(&world, &registry, &before);

    let single = dir.path.join("single.glb");
    let error =
        export_world_glb_fused(&world, &registry, &[figure], &single, Some(&dir.path), None)
            .expect_err("single piece must fail");
    assert!(error.contains("at least two"), "{error}");
    assert!(!single.exists());
    assert_snapshot_eq(&world, &registry, &before);
}

#[test]
fn fused_export_rejects_invalid_target_before_doing_work() {
    let dir = TempDir::new("target");
    let (world, registry, ids, _) = textured_mixed_scene(&dir);
    let before = snapshot(&world, &registry);
    let error = export_world_glb_fused(
        &world,
        &registry,
        &ids,
        &dir.path.join("model.obj"),
        Some(&dir.path),
        None,
    )
    .expect_err("non-glb target");
    assert!(error.contains(".glb"), "{error}");
    assert_snapshot_eq(&world, &registry, &before);
}
