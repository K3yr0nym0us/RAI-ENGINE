use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use glam::{Mat4, Quat, Vec3};
use rai_engine_core::assets::image_decode;
use rai_engine_core::assets::{
    BakeInput, SourceExt, TextureCompressionProfile, compress_rtex_image, write_raiasset_atomic,
};

use super::*;
use crate::engine3d::config_3d::model_asset::{GltfFile, import_gltf};
use crate::engine3d::ecs::{EntityId, SurfacePbr, Transform, World};
use crate::engine3d::entity_save_meta::{EntitySaveMeta, EntitySaveRegistry};
use crate::engine3d::ipc::BoxShapeSnapshot;
use crate::engine3d::merge::data::{MergedMesh, MergedSubmesh};
use crate::engine3d::mesh::{BoxShapeKind, build_shape_cpu};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir()
            .join("rai_glb_export_tests")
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
            merged_mesh: Some(std::sync::Arc::new(mesh)),
        },
    );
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
        parts: Vec::new(),
        origin: None,
    }
}

fn solid(side: u32, pixel: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for _ in 0..side * side {
        out.extend_from_slice(&pixel);
    }
    out
}

fn write_texture_asset(
    path: &Path,
    side: u32,
    color: [u8; 4],
    normal: Option<[u8; 4]>,
    mr: Option<[u8; 4]>,
) {
    let color = compress_rtex_image(
        &solid(side, color),
        side,
        side,
        TextureCompressionProfile::Bc7Alpha,
    )
    .expect("color rtex");
    let mut textures = vec![color];
    if let Some(normal) = normal {
        textures.push(
            compress_rtex_image(
                &solid(side, normal),
                side,
                side,
                TextureCompressionProfile::Bc5,
            )
            .expect("normal rtex"),
        );
    }
    if let Some(mr) = mr {
        textures.push(
            compress_rtex_image(
                &solid(side, mr),
                side,
                side,
                TextureCompressionProfile::Bc7Opaque,
            )
            .expect("mr rtex"),
        );
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("asset dir");
    }
    let input = BakeInput {
        category: 0,
        source_ext: SourceExt::Unknown,
        source_size: 0,
        source_mtime_secs: 0,
        source_sha256: None,
        bake_tier: 0,
        textures,
        materials: Vec::new(),
        editor_parts: Vec::new(),
        play_parts: None,
        skinned_parts: None,
        skeleton: None,
        clips: Vec::new(),
    };
    write_raiasset_atomic(path, &input).expect("write raiasset");
}

fn write_png(path: &Path, side: u32, pixel: [u8; 4]) {
    write_png_dims(path, side, side, pixel);
}

fn write_png_dims(path: &Path, width: u32, height: u32, pixel: [u8; 4]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("image dir");
    }
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        rgba.extend_from_slice(&pixel);
    }
    let image = image::RgbaImage::from_raw(width, height, rgba).expect("image buffer");
    image
        .write_to(
            &mut std::fs::File::create(path).expect("create png"),
            image::ImageFormat::Png,
        )
        .expect("write png");
}

struct ParsedPrimitive {
    material: usize,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

struct ParsedNode {
    name: String,
    translation: [f32; 3],
    rotation: [f32; 4],
    world: Mat4,
    primitives: Vec<ParsedPrimitive>,
}

fn parse_nodes(file: &GltfFile) -> Vec<ParsedNode> {
    let mut out = Vec::new();
    for node in file.doc.nodes() {
        let Some(mesh) = node.mesh() else {
            continue;
        };
        let transform = node.transform();
        let (translation, rotation) = match &transform {
            gltf::scene::Transform::Decomposed {
                translation,
                rotation,
                ..
            } => (*translation, *rotation),
            gltf::scene::Transform::Matrix { .. } => ([0.0; 3], [0.0, 0.0, 0.0, 1.0]),
        };
        let mut primitives = Vec::new();
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|buffer| {
                file.buffers
                    .get(buffer.index())
                    .map(|data| data.0.as_slice())
            });
            let positions = reader
                .read_positions()
                .expect("positions")
                .collect::<Vec<_>>();
            let normals = reader.read_normals().expect("normals").collect::<Vec<_>>();
            let uvs = reader
                .read_tex_coords(0)
                .expect("uvs")
                .into_f32()
                .collect::<Vec<_>>();
            let indices = reader
                .read_indices()
                .expect("indices")
                .into_u32()
                .collect::<Vec<_>>();
            primitives.push(ParsedPrimitive {
                material: primitive.material().index().unwrap_or(0),
                positions,
                normals,
                uvs,
                indices,
            });
        }
        let world = match &transform {
            gltf::scene::Transform::Matrix { matrix } => Mat4::from_cols_array_2d(matrix),
            gltf::scene::Transform::Decomposed {
                translation,
                rotation,
                scale,
            } => Mat4::from_scale_rotation_translation(
                Vec3::from(*scale),
                Quat::from_array(*rotation),
                Vec3::from(*translation),
            ),
        };
        out.push(ParsedNode {
            name: node.name().unwrap_or_default().to_string(),
            translation,
            rotation,
            world,
            primitives,
        });
    }
    out
}

fn image_bytes(file: &GltfFile, index: usize) -> Vec<u8> {
    let image = file.doc.images().nth(index).expect("image");
    match image.source() {
        gltf::image::Source::View { view, .. } => {
            let buffer = &file.buffers[view.buffer().index()].0;
            let start = view.offset();
            let end = start + view.length();
            buffer[start..end].to_vec()
        }
        _ => panic!("expected an embedded image"),
    }
}

fn image_rgba(file: &GltfFile, index: usize) -> (u32, u32, Vec<u8>) {
    let bytes = image_bytes(file, index);
    let decoded = image_decode::decode_image_bytes(&bytes)
        .expect("decode embedded image")
        .to_rgba8();
    let (width, height) = decoded.dimensions();
    (width, height, decoded.into_raw())
}

fn approx(actual: f32, expected: f32, tolerance: f32, label: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{label}: expected {expected}, got {actual}"
    );
}

#[test]
fn exports_figures_with_pivot_transforms_and_materials() {
    let dir = TempDir::new("figures");
    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();

    let solid_cube = BoxShapeSnapshot {
        color: [0.82, 0.2, 0.1, 1.0],
        ..Default::default()
    };
    let cube_id = spawn_figure(
        &mut world,
        &mut registry,
        "Cube",
        solid_cube,
        Transform {
            position: Vec3::new(2.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(1.0, 2.0, 3.0),
        },
    );
    world.insert(
        cube_id,
        SurfacePbr {
            roughness: 0.05,
            metallic: 1.0,
            ior: 0.0,
            opacity: 1.0,
        },
    );
    let glass_cube = BoxShapeSnapshot {
        color: [0.2, 0.4, 0.6, 0.35],
        ..Default::default()
    };
    let glass_id = spawn_figure(
        &mut world,
        &mut registry,
        "Glass",
        glass_cube,
        Transform::default(),
    );

    let path = dir.path.join("scene.glb");
    let report = export_world_glb(
        &world,
        &registry,
        &[cube_id, glass_id],
        &path,
        Some(&dir.path),
    )
    .expect("export");
    assert_eq!(report.exported_entities, 2);
    assert_eq!(report.exported_materials, 2);
    assert_eq!(report.exported_textures, 0);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    let file = import_gltf(&path).expect("engine loader");
    assert_eq!(file.doc.meshes().count(), 2);
    assert_eq!(file.doc.images().count(), 0);
    let nodes = parse_nodes(&file);
    assert_eq!(nodes.len(), 2);

    let cube = nodes.iter().find(|n| n.name == "Cube").expect("cube node");
    // Pivot is the bottom centre of the whole selection: (1.0, -0.5, 0.0).
    approx(cube.translation[0], 1.0, 1e-5, "cube tx");
    approx(cube.translation[1], 1.5, 1e-5, "cube ty");
    approx(cube.translation[2], 0.0, 1e-5, "cube tz");
    approx(cube.rotation[3], 1.0, 1e-5, "cube identity rotation");
    let prim = &cube.primitives[0];
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for position in &prim.positions {
        let world_pos = cube.world.transform_point3(Vec3::from(*position));
        for axis in 0..3 {
            min[axis] = min[axis].min(world_pos[axis]);
            max[axis] = max[axis].max(world_pos[axis]);
        }
    }
    approx(min[0], 0.5, 1e-4, "cube world min x");
    approx(max[0], 1.5, 1e-4, "cube world max x");
    approx(min[1], 0.5, 1e-4, "cube world min y");
    approx(max[1], 2.5, 1e-4, "cube world max y");
    approx(min[2], -1.5, 1e-4, "cube world min z");
    approx(max[2], 1.5, 1e-4, "cube world max z");

    let material = file.doc.materials().nth(prim.material).expect("material");
    assert_eq!(material.alpha_mode(), gltf::material::AlphaMode::Opaque);
    let pbr = material.pbr_metallic_roughness();
    let factor = pbr.base_color_factor();
    approx(factor[0], srgb_to_linear(0.82), 1e-4, "cube r");
    approx(factor[1], srgb_to_linear(0.2), 1e-4, "cube g");
    approx(factor[2], srgb_to_linear(0.1), 1e-4, "cube b");
    approx(factor[3], 1.0, 1e-4, "cube a");
    approx(pbr.metallic_factor(), 1.0, 1e-5, "cube metallic");
    approx(pbr.roughness_factor(), 0.05, 1e-5, "cube roughness");
    assert!(pbr.base_color_texture().is_none());
    assert!(material.normal_texture().is_none());

    let glass = nodes
        .iter()
        .find(|n| n.name == "Glass")
        .expect("glass node");
    approx(glass.translation[0], -1.0, 1e-5, "glass tx");
    approx(glass.translation[1], 0.5, 1e-5, "glass ty");
    approx(glass.translation[2], 0.0, 1e-5, "glass tz");
    let glass_material = file
        .doc
        .materials()
        .nth(glass.primitives[0].material)
        .expect("glass material");
    assert_eq!(
        glass_material.alpha_mode(),
        gltf::material::AlphaMode::Blend
    );
    let glass_pbr = glass_material.pbr_metallic_roughness();
    approx(glass_pbr.base_color_factor()[3], 0.35, 1e-4, "glass alpha");
    approx(glass_pbr.roughness_factor(), 0.12, 1e-5, "glass roughness");
    approx(glass_pbr.metallic_factor(), 0.0, 1e-5, "glass metallic");

    let mut scene_min = [f32::INFINITY; 3];
    let mut scene_max = [f32::NEG_INFINITY; 3];
    for node in &nodes {
        for prim in &node.primitives {
            for position in &prim.positions {
                let point = node.world.transform_point3(Vec3::from(*position));
                for axis in 0..3 {
                    scene_min[axis] = scene_min[axis].min(point[axis]);
                    scene_max[axis] = scene_max[axis].max(point[axis]);
                }
            }
        }
    }
    approx(scene_min[1], 0.0, 1e-4, "selection bottom at pivot");
    approx(
        (scene_min[0] + scene_max[0]) * 0.5,
        0.0,
        1e-4,
        "pivot centre x",
    );
    approx(
        (scene_min[2] + scene_max[2]) * 0.5,
        0.0,
        1e-4,
        "pivot centre z",
    );
}

#[test]
fn exports_flat_merged_colour_even_when_it_shares_the_white_layer() {
    let dir = TempDir::new("flat_merged");
    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let id = spawn_merged(
        &mut world,
        &mut registry,
        "Flat",
        cube_mesh([0.82, 0.2, 0.1, 1.0], None),
        Transform::default(),
    );
    let path = dir.path.join("flat.glb");
    let report = export_world_glb(&world, &registry, &[id], &path, Some(&dir.path))
        .expect("export flat merged");
    assert_eq!(report.exported_textures, 0);
    let file = import_gltf(&path).expect("engine loader");
    let nodes = parse_nodes(&file);
    let prim = &nodes[0].primitives[0];
    let material = file.doc.materials().nth(prim.material).expect("material");
    let pbr = material.pbr_metallic_roughness();
    approx(
        pbr.base_color_factor()[0],
        srgb_to_linear(0.82),
        1e-4,
        "flat r",
    );
    approx(
        pbr.base_color_factor()[1],
        srgb_to_linear(0.2),
        1e-4,
        "flat g",
    );
    approx(
        pbr.base_color_factor()[2],
        srgb_to_linear(0.1),
        1e-4,
        "flat b",
    );
    assert!(pbr.base_color_texture().is_none());
}

#[test]
fn exports_merged_figures_with_embedded_maps_uvs_and_dedup() {
    let dir = TempDir::new("textured");
    let asset = dir.path.join("textures").join("brick.raiasset");
    write_texture_asset(
        &asset,
        8,
        [255, 96, 48, 255],
        Some([128, 128, 255, 255]),
        Some([255, 128, 51, 255]),
    );
    let raw_path = asset.to_string_lossy().into_owned();

    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let mut shape = BoxShapeSnapshot {
        texture_path: Some(raw_path.clone()),
        texture_repeat: [2.0, 3.0],
        color: [1.0, 1.0, 1.0, 1.0],
        ..Default::default()
    };
    let a1 = spawn_figure(
        &mut world,
        &mut registry,
        "OpaqueA",
        shape.clone(),
        Transform::default(),
    );
    shape.color = [1.0, 1.0, 1.0, 0.5];
    let glass = spawn_figure(
        &mut world,
        &mut registry,
        "GlassB",
        shape,
        Transform {
            position: Vec3::new(3.0, 0.0, 0.0),
            ..Default::default()
        },
    );
    // Same material as OpaqueA: must reuse its material and all three images.
    let a2 = spawn_merged(
        &mut world,
        &mut registry,
        "OpaqueC",
        cube_mesh(
            [1.0, 1.0, 1.0, 1.0],
            Some(
                dir.path
                    .join("textures")
                    .join("brick.raiasset")
                    .to_string_lossy()
                    .into_owned(),
            ),
        ),
        Transform::default(),
    );

    let path = dir.path.join("textured.glb");
    let report = export_world_glb(&world, &registry, &[a1, glass, a2], &path, Some(&dir.path))
        .expect("export");
    assert_eq!(report.exported_entities, 3);
    assert_eq!(report.exported_materials, 2);
    assert_eq!(report.exported_textures, 3);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    let file = import_gltf(&path).expect("engine loader");
    assert_eq!(file.doc.images().count(), 3);
    assert!(file.material_textures.contains_key(&0));
    let nodes = parse_nodes(&file);

    let opaque = nodes.iter().find(|n| n.name == "OpaqueA").expect("opaque");
    let prim = &opaque.primitives[0];
    let max_u = prim.uvs.iter().map(|uv| uv[0]).fold(f32::MIN, f32::max);
    let max_v = prim.uvs.iter().map(|uv| uv[1]).fold(f32::MIN, f32::max);
    approx(max_u, 2.0, 1e-5, "u tiling");
    approx(max_v, 3.0, 1e-5, "v tiling");

    let material = file.doc.materials().nth(prim.material).expect("material");
    assert_eq!(material.alpha_mode(), gltf::material::AlphaMode::Opaque);
    let pbr = material.pbr_metallic_roughness();
    approx(pbr.base_color_factor()[0], 1.0, 1e-5, "textured factor r");
    approx(pbr.base_color_factor()[3], 1.0, 1e-5, "textured factor a");
    approx(pbr.roughness_factor(), 1.0, 1e-5, "map roughness factor");
    approx(pbr.metallic_factor(), 1.0, 1e-5, "map metallic factor");
    let color_tex = pbr
        .base_color_texture()
        .expect("base colour texture")
        .texture()
        .source()
        .index();
    let normal_tex = material
        .normal_texture()
        .expect("normal texture")
        .texture()
        .source()
        .index();
    let mr_tex = pbr
        .metallic_roughness_texture()
        .expect("MR texture")
        .texture()
        .source()
        .index();
    assert_ne!(color_tex, normal_tex);
    assert_ne!(normal_tex, mr_tex);
    assert_ne!(color_tex, mr_tex);
    assert_eq!(&image_bytes(&file, color_tex)[..3], &[0xFF, 0xD8, 0xFF]);
    assert_eq!(&image_bytes(&file, normal_tex)[..4], b"\x89PNG");
    assert_eq!(&image_bytes(&file, mr_tex)[..4], b"\x89PNG");

    let (width, height, color) = image_rgba(&file, color_tex);
    assert_eq!((width, height), (8, 8));
    assert!(color[0].abs_diff(255) <= 16, "color r {}", color[0]);
    assert!(color[1].abs_diff(96) <= 16, "color g {}", color[1]);
    assert!(color[2].abs_diff(48) <= 16, "color b {}", color[2]);
    assert_eq!(color[3], 255);

    let (_, _, normal) = image_rgba(&file, normal_tex);
    assert!(normal[0].abs_diff(128) <= 20, "normal r {}", normal[0]);
    assert!(normal[1].abs_diff(128) <= 20, "normal g {}", normal[1]);
    assert!(normal[2] >= 220, "normal reconstructed z {}", normal[2]);

    let (_, _, mr) = image_rgba(&file, mr_tex);
    assert!(mr[1].abs_diff(128) <= 16, "roughness byte {}", mr[1]);
    assert!(mr[2].abs_diff(51) <= 16, "metallic byte {}", mr[2]);

    let glass_node = nodes.iter().find(|n| n.name == "GlassB").expect("glass");
    let glass_material = file
        .doc
        .materials()
        .nth(glass_node.primitives[0].material)
        .expect("glass material");
    assert_eq!(
        glass_material.alpha_mode(),
        gltf::material::AlphaMode::Blend
    );
    let glass_pbr = glass_material.pbr_metallic_roughness();
    approx(glass_pbr.base_color_factor()[3], 0.5, 1e-4, "glass alpha");
    approx(glass_pbr.roughness_factor(), 0.12, 1e-5, "glass roughness");
    approx(glass_pbr.metallic_factor(), 0.0, 1e-5, "glass metallic");
    let glass_color = glass_pbr
        .base_color_texture()
        .expect("glass base colour")
        .texture()
        .source()
        .index();
    assert_eq!(glass_color, color_tex);

    let opaque_c = nodes
        .iter()
        .find(|n| n.name == "OpaqueC")
        .expect("opaque c");
    assert_eq!(opaque_c.primitives[0].material, prim.material);
}

#[test]
fn exports_sculpted_merged_mesh_with_glass_and_source_texture() {
    let dir = TempDir::new("user_texture");
    let folder = dir.path.join("textures").join("user").join("wall_1");
    let baked = folder.join("wall.raiasset");
    write_texture_asset(&baked, 4, [10, 20, 30, 255], None, None);
    let source = folder.join("wall.png");
    write_png(&source, 4, [200, 100, 50, 255]);

    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    // A sculpted mesh: merged geometry in the entity's local space, glass alpha.
    let id = spawn_merged(
        &mut world,
        &mut registry,
        "Sculpt",
        cube_mesh(
            [1.0, 1.0, 1.0, 0.6],
            Some(baked.to_string_lossy().into_owned()),
        ),
        Transform {
            position: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(2.0, 2.0, 2.0),
        },
    );

    let path = dir.path.join("sculpt.glb");
    let report = export_world_glb(&world, &registry, &[id], &path, None).expect("export");
    assert_eq!(report.exported_entities, 1);
    assert_eq!(report.exported_materials, 1);
    assert_eq!(report.exported_textures, 1);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    let file = import_gltf(&path).expect("engine loader");
    let nodes = parse_nodes(&file);
    let prim = &nodes[0].primitives[0];
    let material = file.doc.materials().nth(prim.material).expect("material");
    assert_eq!(material.alpha_mode(), gltf::material::AlphaMode::Blend);
    let pbr = material.pbr_metallic_roughness();
    approx(pbr.base_color_factor()[3], 0.6, 1e-4, "merged glass alpha");
    assert!(material.normal_texture().is_none());
    assert!(pbr.metallic_roughness_texture().is_none());
    let image = pbr
        .base_color_texture()
        .expect("source texture")
        .texture()
        .source()
        .index();
    let (width, height, rgba) = image_rgba(&file, image);
    assert_eq!((width, height), (4, 4));
    assert!(rgba[0].abs_diff(200) <= 12, "r {}", rgba[0]);
    assert!(rgba[1].abs_diff(100) <= 12, "g {}", rgba[1]);
    assert!(rgba[2].abs_diff(50) <= 12, "b {}", rgba[2]);
    assert_eq!(rgba[3], 255);
}

#[test]
fn missing_texture_warns_and_falls_back_to_colour_while_loose_png_embeds() {
    let dir = TempDir::new("fallback");
    let missing = BoxShapeSnapshot {
        color: [0.5, 0.25, 0.75, 1.0],
        texture_path: Some("textures/does_not_exist.raiasset".to_string()),
        ..Default::default()
    };
    let png = dir.path.join("loose.png");
    write_png(&png, 2, [10, 200, 30, 255]);
    let loose = BoxShapeSnapshot {
        texture_path: Some(png.to_string_lossy().into_owned()),
        ..Default::default()
    };

    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let a = spawn_figure(
        &mut world,
        &mut registry,
        "Missing",
        missing,
        Transform::default(),
    );
    let b = spawn_figure(
        &mut world,
        &mut registry,
        "Loose",
        loose,
        Transform {
            position: Vec3::new(2.0, 0.0, 0.0),
            ..Default::default()
        },
    );

    let path = dir.path.join("fallback.glb");
    let report =
        export_world_glb(&world, &registry, &[a, b], &path, Some(&dir.path)).expect("export");
    assert_eq!(report.exported_textures, 1);
    assert!(report.warnings.iter().any(|w| w.contains("does_not_exist")));

    let file = import_gltf(&path).expect("engine loader");
    let nodes = parse_nodes(&file);
    let missing_node = nodes.iter().find(|n| n.name == "Missing").expect("missing");
    let missing_material = file
        .doc
        .materials()
        .nth(missing_node.primitives[0].material)
        .expect("material");
    let pbr = missing_material.pbr_metallic_roughness();
    assert!(pbr.base_color_texture().is_none());
    approx(
        pbr.base_color_factor()[0],
        srgb_to_linear(0.5),
        1e-4,
        "fallback r",
    );
    approx(
        pbr.base_color_factor()[1],
        srgb_to_linear(0.25),
        1e-4,
        "fallback g",
    );
    approx(
        pbr.base_color_factor()[2],
        srgb_to_linear(0.75),
        1e-4,
        "fallback b",
    );

    let loose_node = nodes.iter().find(|n| n.name == "Loose").expect("loose");
    let loose_material = file
        .doc
        .materials()
        .nth(loose_node.primitives[0].material)
        .expect("loose material");
    let image = loose_material
        .pbr_metallic_roughness()
        .base_color_texture()
        .expect("loose texture")
        .texture()
        .source()
        .index();
    let (_, _, rgba) = image_rgba(&file, image);
    assert!(rgba[0].abs_diff(10) <= 12, "r {}", rgba[0]);
    assert!(rgba[1].abs_diff(200) <= 12, "g {}", rgba[1]);
    assert!(rgba[2].abs_diff(30) <= 12, "b {}", rgba[2]);
    assert_eq!(rgba[3], 255);
}

#[test]
fn negative_and_nonuniform_scales_fix_normals_and_winding() {
    let dir = TempDir::new("mirrored");
    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let id = spawn_figure(
        &mut world,
        &mut registry,
        "Mirrored",
        BoxShapeSnapshot::default(),
        Transform {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation,
            scale: Vec3::new(-2.0, 3.0, 4.0),
        },
    );

    let path = dir.path.join("mirrored.glb");
    export_world_glb(&world, &registry, &[id], &path, Some(&dir.path)).expect("export");
    let file = import_gltf(&path).expect("engine loader");
    let nodes = parse_nodes(&file);
    let node = &nodes[0];
    let expected_rotation = rotation.to_array();
    for (actual, expected) in node.rotation.iter().zip(expected_rotation.iter()) {
        approx(*actual, *expected, 1e-5, "rotation");
    }
    approx(node.translation[0], 0.0, 1e-5, "node tx");
    approx(node.translation[1], 1.5, 1e-5, "node ty");
    approx(node.translation[2], 0.0, 1e-5, "node tz");

    let prim = &node.primitives[0];
    for normal in &prim.normals {
        let length = Vec3::from(*normal).length();
        approx(length, 1.0, 1e-4, "unit normal");
    }
    let mut local_min = Vec3::splat(f32::INFINITY);
    let mut local_max = Vec3::splat(f32::NEG_INFINITY);
    let mut world_min = Vec3::splat(f32::INFINITY);
    let mut world_max = Vec3::splat(f32::NEG_INFINITY);
    for position in &prim.positions {
        let local = Vec3::from(*position);
        local_min = local_min.min(local);
        local_max = local_max.max(local);
        let world = node.world.transform_point3(local);
        world_min = world_min.min(world);
        world_max = world_max.max(world);
    }
    approx(local_min.x, -1.0, 1e-4, "scaled x min");
    approx(local_max.x, 1.0, 1e-4, "scaled x max");
    approx(local_min.y, -1.5, 1e-4, "scaled y min");
    approx(local_max.y, 1.5, 1e-4, "scaled y max");
    approx(local_min.z, -2.0, 1e-4, "scaled z min");
    approx(local_max.z, 2.0, 1e-4, "scaled z max");
    approx(world_min.y, 0.0, 1e-4, "world bottom");
    approx(
        (world_min.x + world_max.x) * 0.5,
        0.0,
        1e-4,
        "world centre x",
    );
    approx(
        (world_min.z + world_max.z) * 0.5,
        0.0,
        1e-4,
        "world centre z",
    );
    approx(world_max.x - world_min.x, 4.0, 1e-4, "world width");
    approx(world_max.y - world_min.y, 3.0, 1e-4, "world height");
    approx(world_max.z - world_min.z, 2.0, 1e-4, "world depth");

    let mut triangles = 0usize;
    for triangle in prim.indices.as_chunks::<3>().0 {
        let p0 = Vec3::from(prim.positions[triangle[0] as usize]);
        let p1 = Vec3::from(prim.positions[triangle[1] as usize]);
        let p2 = Vec3::from(prim.positions[triangle[2] as usize]);
        let geometric = (p1 - p0).cross(p2 - p0);
        assert!(geometric.length() > 1e-6);
        let centroid = (p0 + p1 + p2) / 3.0;
        assert!(
            geometric.dot(centroid) > 0.0,
            "mirrored triangle winding points inwards"
        );
        let stored = Vec3::from(prim.normals[triangle[0] as usize]);
        assert!(
            geometric.normalize().dot(stored) > 0.8,
            "normal disagrees with winding"
        );
        triangles += 1;
    }
    assert_eq!(triangles, 12);
}

#[test]
fn skips_imported_models_with_warnings_and_rejects_empty_selections() {
    let dir = TempDir::new("skip");
    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let figure = spawn_figure(
        &mut world,
        &mut registry,
        "Figure",
        BoxShapeSnapshot::default(),
        Transform::default(),
    );
    let model_path = dir.path.join("robot.glb");
    std::fs::write(&model_path, b"source model bytes").expect("write source model");
    let imported = world.spawn(Some("Robot"));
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

    let path = dir.path.join("only_figure.glb");
    let report = export_world_glb(
        &world,
        &registry,
        &[figure, imported, 999_999],
        &path,
        Some(&dir.path),
    )
    .expect("export");
    assert_eq!(report.exported_entities, 1);
    assert_eq!(report.warnings.len(), 2, "{:?}", report.warnings);
    assert!(report.warnings.iter().any(|w| w.contains("imported")));
    assert!(report.warnings.iter().any(|w| w.contains("999999")));

    let imported_only = dir.path.join("imported_only.glb");
    let error = export_world_glb(
        &world,
        &registry,
        &[imported],
        &imported_only,
        Some(&dir.path),
    )
    .expect_err("nothing exportable");
    assert!(error.contains("no exportable geometry"));
    assert!(!imported_only.exists());

    // Never overwrite the source model even when it is named as the target.
    let error = export_world_glb(
        &world,
        &registry,
        &[figure, imported],
        &model_path,
        Some(&dir.path),
    )
    .expect_err("source asset must not be overwritten");
    assert!(error.contains("refusing to overwrite"));
    assert_eq!(
        std::fs::read(&model_path).expect("source intact"),
        b"source model bytes".to_vec()
    );

    // Successful export writes atomically and leaves no temporary files behind.
    export_world_glb(&world, &registry, &[figure], &path, Some(&dir.path)).expect("export");
    let leftovers: Vec<_> = std::fs::read_dir(&dir.path)
        .expect("dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn validates_max_texture_side_values() {
    assert_eq!(validate_max_texture_side(None).expect("default"), 1024);
    for side in ALLOWED_MAX_TEXTURE_SIDES {
        assert_eq!(
            validate_max_texture_side(Some(side)).expect("allowed"),
            side
        );
    }
    let error = validate_max_texture_side(Some(1000)).expect_err("unsupported");
    assert!(error.contains("max_texture_side"));
    assert!(error.contains("4096"));
}

#[test]
fn downscales_textures_and_encodes_by_role() {
    let dir = TempDir::new("downscale");
    let big = dir.path.join("big.png");
    write_png_dims(&big, 600, 300, [200, 100, 50, 255]);
    let alpha = dir.path.join("alpha.png");
    write_png(&alpha, 8, [200, 100, 50, 128]);

    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let big_id = spawn_figure(
        &mut world,
        &mut registry,
        "Big",
        BoxShapeSnapshot {
            texture_path: Some(big.to_string_lossy().into_owned()),
            ..Default::default()
        },
        Transform::default(),
    );
    let alpha_id = spawn_figure(
        &mut world,
        &mut registry,
        "Alpha",
        BoxShapeSnapshot {
            texture_path: Some(alpha.to_string_lossy().into_owned()),
            ..Default::default()
        },
        Transform {
            position: Vec3::new(3.0, 0.0, 0.0),
            ..Default::default()
        },
    );

    let path = dir.path.join("downscaled.glb");
    export_world_glb_with_side(
        &world,
        &registry,
        &[big_id, alpha_id],
        &path,
        Some(&dir.path),
        Some(512),
    )
    .expect("export");
    let file = import_gltf(&path).expect("engine loader");
    let nodes = parse_nodes(&file);

    let big_node = nodes.iter().find(|n| n.name == "Big").expect("big node");
    let big_material = file
        .doc
        .materials()
        .nth(big_node.primitives[0].material)
        .expect("big material");
    let big_image = big_material
        .pbr_metallic_roughness()
        .base_color_texture()
        .expect("big texture")
        .texture()
        .source()
        .index();
    assert_eq!(&image_bytes(&file, big_image)[..3], &[0xFF, 0xD8, 0xFF]);
    let (width, height, rgba) = image_rgba(&file, big_image);
    assert_eq!((width, height), (512, 256));
    assert!(rgba[0].abs_diff(200) <= 12, "r {}", rgba[0]);
    assert!(rgba[1].abs_diff(100) <= 12, "g {}", rgba[1]);
    assert!(rgba[2].abs_diff(50) <= 12, "b {}", rgba[2]);

    let alpha_node = nodes
        .iter()
        .find(|n| n.name == "Alpha")
        .expect("alpha node");
    let alpha_material = file
        .doc
        .materials()
        .nth(alpha_node.primitives[0].material)
        .expect("alpha material");
    let alpha_image = alpha_material
        .pbr_metallic_roughness()
        .base_color_texture()
        .expect("alpha texture")
        .texture()
        .source()
        .index();
    assert_eq!(&image_bytes(&file, alpha_image)[..4], b"\x89PNG");
    let (width, height, rgba) = image_rgba(&file, alpha_image);
    assert_eq!((width, height), (8, 8));
    assert_eq!(rgba[..4], [200, 100, 50, 128]);
}

#[test]
fn cancelled_export_writes_nothing() {
    let dir = TempDir::new("cancelled");
    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let figure = spawn_figure(
        &mut world,
        &mut registry,
        "Figure",
        BoxShapeSnapshot::default(),
        Transform::default(),
    );
    let path = dir.path.join("cancelled.glb");
    let snapshot = prepare_world_export(&world, &registry, &[figure], &path, Some(&dir.path), None)
        .expect("snapshot");
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let error = execute_export(snapshot, cancel).expect_err("cancelled");
    assert!(error.contains("cancelled"));
    assert!(!path.exists());
}

#[test]
fn export_reports_progress_up_to_total() {
    let dir = TempDir::new("progress");
    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let figure = spawn_figure(
        &mut world,
        &mut registry,
        "Figure",
        BoxShapeSnapshot::default(),
        Transform::default(),
    );
    let path = dir.path.join("progress.glb");
    let snapshot = prepare_world_export(&world, &registry, &[figure], &path, Some(&dir.path), None)
        .expect("snapshot");
    let mut progress = Vec::new();
    execute_export_with_progress(
        snapshot,
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        |done, total| progress.push((done, total)),
    )
    .expect("export");
    assert!(!progress.is_empty());
    assert_eq!(progress.last().copied(), Some((1, 1)));
    assert!(path.exists());
}

#[test]
fn export_glb_includes_piece_animation_and_round_trips() {
    let dir = TempDir::new("piece_anim");
    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let figure = spawn_figure(
        &mut world,
        &mut registry,
        "Door",
        BoxShapeSnapshot::default(),
        Transform::default(),
    );
    let clip = crate::engine3d::config_3d::piece_animation::PieceAnimationClip {
        id: "anim_door".to_string(),
        name: "Open door".to_string(),
        duration: 1.0,
        loop_: false,
        reverse: false,
        tracks: vec![crate::engine3d::config_3d::piece_animation::PieceTrack {
            entity_id: figure,
            pivot: [-0.5, 0.0, 0.0],
            rest_position: [0.0, 0.0, 0.0],
            rest_rotation: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            keyframes: vec![
                crate::engine3d::config_3d::piece_animation::PieceKeyframe {
                    time: 0.0,
                    position: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                    interpolation:
                        crate::engine3d::config_3d::piece_animation::PieceInterpolation::Linear,
                },
                crate::engine3d::config_3d::piece_animation::PieceKeyframe {
                    time: 1.0,
                    position: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.70710677, 0.70710677],
                    scale: [1.0, 1.0, 1.0],
                    interpolation:
                        crate::engine3d::config_3d::piece_animation::PieceInterpolation::Linear,
                },
            ],
        }],
    };
    let path = dir.path.join("door.glb");
    let report = export_world_glb_with_clips_and_side(
        &world,
        &registry,
        &[figure],
        &path,
        Some(&dir.path),
        None,
        &[clip],
    )
    .expect("export with clip");
    assert_eq!(report.exported_entities, 1);

    let bytes = std::fs::read(&path).expect("read glb");
    let glb = gltf::Gltf::from_slice(&bytes).expect("parse glb");
    let anim = glb.animations().next().expect("animation present");
    assert_eq!(anim.name(), Some("anim_door"));
    let channel_count = anim.channels().count();
    assert!(
        channel_count >= 3,
        "expected TRS channels, got {channel_count}"
    );
    let mut targets_node = false;
    for channel in anim.channels() {
        if channel.target().node().index() == 0 {
            targets_node = true;
        }
    }
    assert!(targets_node, "animation should target exported node");
}

#[test]
fn exported_piece_animation_glb_imports_as_model_clip() {
    let dir = TempDir::new("piece_anim_import");
    let mut world = World::new();
    let mut registry = EntitySaveRegistry::new();
    let figure = spawn_figure(
        &mut world,
        &mut registry,
        "Door",
        BoxShapeSnapshot::default(),
        Transform::default(),
    );
    let clip = crate::engine3d::config_3d::piece_animation::PieceAnimationClip {
        id: "anim_door".to_string(),
        name: "Door".to_string(),
        duration: 1.0,
        loop_: false,
        reverse: false,
        tracks: vec![crate::engine3d::config_3d::piece_animation::PieceTrack {
            entity_id: figure,
            pivot: [-0.5, 0.0, 0.0],
            rest_position: [0.0, 0.0, 0.0],
            rest_rotation: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            keyframes: vec![
                crate::engine3d::config_3d::piece_animation::PieceKeyframe {
                    time: 0.0,
                    position: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                    interpolation:
                        crate::engine3d::config_3d::piece_animation::PieceInterpolation::Linear,
                },
                crate::engine3d::config_3d::piece_animation::PieceKeyframe {
                    time: 1.0,
                    position: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.70710677, 0.70710677],
                    scale: [1.0, 1.0, 1.0],
                    interpolation:
                        crate::engine3d::config_3d::piece_animation::PieceInterpolation::Linear,
                },
            ],
        }],
    };
    let path = dir.path.join("door.glb");
    export_world_glb_with_clips_and_side(
        &world,
        &registry,
        &[figure],
        &path,
        Some(&dir.path),
        None,
        &[clip],
    )
    .expect("export");

    let file = import_gltf(&path).expect("import exported glb");
    let asset =
        crate::engine3d::config_3d::model_asset::load_gltf_asset_from_file(file.as_ref(), None)
            .expect("load node-rig model asset");
    assert!(
        asset
            .clips
            .iter()
            .any(|c| c.id == "anim_door" || c.name == "anim_door"),
        "exported clip must be importable as a model clip; got {:?}",
        asset
            .clips
            .iter()
            .map(|c| (&c.id, &c.name))
            .collect::<Vec<_>>()
    );
}
