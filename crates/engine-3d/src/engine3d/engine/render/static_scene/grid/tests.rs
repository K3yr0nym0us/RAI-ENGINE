use std::time::Duration;

use glam::Mat4;

use super::*;
use crate::engine3d::config_3d::shadow_cascades::slice_corners;

const THRESHOLDS: [f32; 3] = [40.0, 100.0, 150.0];
const EYE: Vec3 = Vec3::new(0.0, 2.0, 0.0);

/// A camera at [`EYE`] looking down -Z with a 90° square frustum.
fn view(eye: Vec3) -> View {
    let projection = Mat4::perspective_rh(90f32.to_radians(), 1.0, 0.1, 1000.0);
    let camera = Mat4::look_at_rh(eye, eye + Vec3::NEG_Z, Vec3::Y);
    View {
        frustum: FrustumPlanes::from_view_proj(&(projection * camera)),
        eye,
        casters: None,
        point_casters: PointLightCulling::default(),
        thresholds: THRESHOLDS,
        levels: 3,
    }
}

fn draw(class: DrawClass, mesh_idx: usize, position: Vec3) -> Draw {
    Draw {
        key: DrawKey {
            class,
            mesh_idx,
            layer: 0,
            probe: -1,
            albedo: AlbedoArray::Standard,
        },
        inst: InstanceData::new(Mat4::from_translation(position), 0.0, 0),
    }
}

fn item(id: EntityId, position: Vec3) -> Item {
    Item {
        id,
        center: position,
        half: Vec3::splat(0.5),
        lod_center: position,
        lod_half: Vec3::splat(0.5),
        origin: position,
        mesh_idx: 0,
        tex_idx: 0,
        bucket: 0,
        surface: [0; 4],
        near: vec![draw(DrawClass::Caster, 0, position)],
        billboard: None,
    }
}

fn run(grid: &mut Grid, view: &View, now: Instant) -> (Assembly, u64, Vec<Fading>) {
    let mut fading = Vec::new();
    let signature = grid.update(view, now, &mut fading);
    let mut out = Assembly::default();
    grid.assemble(|mesh, level| mesh * 10 + usize::from(level), &mut out);
    (out, signature, fading)
}

/// `(id, level, forward)` of every opaque instance.
fn drawn(assembly: &Assembly) -> Vec<(EntityId, u8, bool)> {
    let mut all: Vec<_> = assembly
        .batches
        .opaque
        .iter()
        .flat_map(|batch| {
            batch
                .entity_ids
                .iter()
                .enumerate()
                .map(|(i, &id)| (id, batch.lod, i < batch.forward_count))
        })
        .collect();
    all.sort_unstable();
    all
}

#[test]
fn entities_are_culled_and_levelled_like_one_by_one() {
    let mut grid = Grid::default();
    let positions = [
        Vec3::new(0.0, 0.0, -10.0),
        Vec3::new(1.0, 0.0, -70.0),
        Vec3::new(-3.0, 0.0, -130.0),
        // Behind the camera.
        Vec3::new(0.0, 0.0, 60.0),
    ];
    for (id, &position) in (1..).zip(&positions) {
        grid.upsert(item(id, position));
    }
    let (assembly, _, fading) = run(&mut grid, &view(EYE), Instant::now());
    assert!(fading.is_empty());
    assert_eq!(drawn(&assembly), [(1, 0, true), (2, 1, true), (3, 2, true)]);
}

#[test]
fn a_cell_across_a_frustum_plane_is_culled_per_entity() {
    let mut grid = Grid::default();
    // Same cell, at 90° field of view only the first one is inside.
    grid.upsert(item(1, Vec3::new(2.0, 0.0, -10.0)));
    grid.upsert(item(2, Vec3::new(20.0, 0.0, -10.0)));
    let (assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    assert_eq!(drawn(&assembly), [(1, 0, true)]);

    // With the sun to the right it casts into the view without being drawn.
    let mut lit = view(EYE);
    let slice = slice_corners(EYE, Vec3::NEG_Z, Vec3::X, Vec3::Y, 1.0, 1.0, 0.1, 100.0);
    lit.casters = Some(CasterVolume::new(
        &slice,
        Vec3::new(1.0, 0.0, 0.0),
        30.0,
        f32::NEG_INFINITY,
    ));
    let (assembly, _, _) = run(&mut grid, &lit, Instant::now());
    assert_eq!(drawn(&assembly), [(1, 0, true), (2, 0, false)]);
    let batch = &assembly.batches.opaque[0];
    assert_eq!(batch.entity_ids, [1, 2], "casters go after the prefix");
}

#[test]
fn a_small_model_simplifies_sooner_than_a_large_one_beside_it() {
    let mut grid = Grid::default();
    let position = Vec3::new(0.0, 0.0, -26.0);
    grid.upsert(item(1, position));
    let mut small = item(2, position);
    // Half the distances: its LOD 1 starts at 20 m.
    small.bucket = -2;
    grid.upsert(small);
    let (assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    assert_eq!(drawn(&assembly), [(1, 0, true), (2, 1, true)]);
}

#[test]
fn a_cell_across_a_lod_band_levels_each_entity() {
    let mut grid = Grid::default();
    grid.upsert(item(1, Vec3::new(0.0, 0.0, -26.0)));
    grid.upsert(item(2, Vec3::new(0.0, 0.0, -46.0)));
    let (assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    assert_eq!(drawn(&assembly), [(1, 0, true), (2, 1, true)]);
    let meshes: Vec<_> = assembly.batches.opaque.iter().map(|b| b.mesh_idx).collect();
    assert!(meshes.contains(&0) && meshes.contains(&1), "{meshes:?}");
}

#[test]
fn moving_the_camera_fades_and_then_settles() {
    let mut grid = Grid::default();
    grid.upsert(item(1, Vec3::new(0.0, 0.0, -30.0)));
    let start = Instant::now();
    let (_, still, _) = run(&mut grid, &view(EYE), start);
    let (_, again, _) = run(&mut grid, &view(EYE), start);
    assert_eq!(still, again, "nothing to reassemble");

    let back = view(EYE + Vec3::Z * 20.0);
    let (assembly, _, fading) = run(&mut grid, &back, start);
    assert!(drawn(&assembly).is_empty(), "the per-frame path draws it");
    assert_eq!(fading.len(), 1);
    assert_eq!(
        (fading[0].level, fading[0].from, fading[0].forward),
        (1, 0, true)
    );

    let later = start + Duration::from_secs(1);
    let (assembly, _, fading) = run(&mut grid, &back, later);
    assert!(fading.is_empty());
    assert_eq!(drawn(&assembly), [(1, 1, true)]);
    assert_eq!(grid.level_of(1), Some(1));
}

#[test]
fn something_coming_back_on_screen_does_not_fade() {
    let mut grid = Grid::default();
    grid.upsert(item(1, Vec3::new(0.0, 0.0, -30.0)));
    let now = Instant::now();
    run(&mut grid, &view(EYE), now);
    let (assembly, _, _) = run(&mut grid, &view(EYE + Vec3::Z * -200.0), now);
    assert!(drawn(&assembly).is_empty());
    assert_eq!(grid.level_of(1), None);
    let (assembly, _, fading) = run(&mut grid, &view(EYE + Vec3::Z * 50.0), now);
    assert!(fading.is_empty());
    assert_eq!(drawn(&assembly), [(1, 1, true)]);
}

#[test]
fn the_billboard_replaces_every_part_far_away() {
    let mut grid = Grid::default();
    let position = Vec3::new(0.0, 0.0, -300.0);
    let mut tree = item(1, position);
    tree.near.push(draw(DrawClass::Caster, 7, position));
    tree.billboard = Some(draw(DrawClass::NoShadow, 0, position));
    grid.upsert(tree);
    let (assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    assert!(assembly.batches.opaque.is_empty());
    let [billboard] = assembly.batches.opaque_no_shadow.as_slice() else {
        panic!("one billboard batch");
    };
    assert_eq!((billboard.lod, billboard.mesh_idx), (3, 3));
    assert_eq!(billboard.forward_count, 1);
}

#[test]
fn only_real_changes_move_the_revision() {
    let mut grid = Grid::default();
    let position = Vec3::new(0.0, 0.0, -10.0);
    grid.upsert(item(1, position));
    grid.upsert(item(2, position + Vec3::X));
    grid.upsert(item(3, position - Vec3::X));
    let revision = grid.revision();
    grid.upsert(item(2, position + Vec3::X));
    grid.remove(99);
    assert_eq!(grid.revision(), revision);

    // Moving to another cell and removing keep every other entity intact.
    grid.upsert(item(1, Vec3::new(0.0, 0.0, -35.0)));
    grid.remove(3);
    assert!(grid.revision() > revision);
    let (assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    assert_eq!(drawn(&assembly), [(1, 0, true), (2, 0, true)]);
    for batch in &assembly.batches.opaque {
        for (instance, &id) in batch.instances.iter().zip(&batch.entity_ids) {
            let z = if id == 1 { -35.0 } else { -10.0 };
            assert_eq!(instance.model[3][2], z, "entity {id}");
        }
    }

    grid.clear();
    let (assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    assert!(drawn(&assembly).is_empty());
}

#[test]
fn cull_bounds_and_lod_bounds_are_used_for_their_own_decisions() {
    let mut grid = Grid::default();
    let position = Vec3::new(0.0, 0.0, -26.0);
    let mut rotated = item(1, position);
    // Conservative cull box extends over the LOD 1 threshold (40 m from EYE
    // at z=-26 is 28 m); the unchanged LOD box stays level 0.
    rotated.half = Vec3::new(30.0, 30.0, 30.0);
    grid.upsert(rotated);
    let (assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    assert_eq!(drawn(&assembly), [(1, 0, true)]);

    // LOD uses its own box: at 60 m the small cull box alone would be level 1,
    // but the wider LOD box brings the nearest point to 30 m (level 0).
    let mut far_lod = item(2, Vec3::new(0.0, 0.0, -60.0));
    far_lod.lod_half = Vec3::new(30.0, 30.0, 30.0);
    grid.upsert(far_lod);
    let (assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    assert!(
        drawn(&assembly)
            .iter()
            .any(|&(id, level, _)| id == 2 && level == 0)
    );
}

#[test]
fn point_light_ranges_collect_only_nearby_casters() {
    let mut grid = Grid::default();
    grid.upsert(item(1, Vec3::new(2.0, 0.0, 60.0)));
    grid.upsert(item(2, Vec3::new(120.0, 0.0, 60.0)));
    let mut lit = view(EYE);
    lit.point_casters.set(0, Vec3::new(0.0, 0.0, 60.0), 5.0);
    let (assembly, _, _) = run(&mut grid, &lit, Instant::now());
    let draw = &assembly.batches.opaque[0];
    assert_eq!(draw.entity_ids, [1], "only the caster inside the range");
    assert_eq!(draw.forward_count, 0);
}

#[test]
fn caster_ranges_cover_every_instance_of_their_batch() {
    let mut grid = Grid::default();
    grid.upsert(item(1, Vec3::new(2.0, 0.0, -10.0)));
    grid.upsert(item(2, Vec3::new(2.0, 0.0, -30.0)));
    let (assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    assert_eq!(assembly.casters.len(), assembly.batches.opaque.len());
    for (batch, list) in assembly.batches.opaque.iter().zip(&assembly.casters) {
        let mut next = 0;
        for range in &list.ranges {
            assert_eq!(range.start, next);
            next += range.count;
        }
        assert_eq!(next as usize, batch.instances.len());
    }
}

fn assert_same(kept: &Assembly, fresh: &Assembly) {
    let filled = |assembly: &Assembly| {
        let batches = &assembly.batches;
        let mut all: Vec<_> = [&batches.opaque, &batches.opaque_no_shadow]
            .into_iter()
            .flatten()
            .filter(|batch| !batch.instances.is_empty())
            .map(|batch| {
                (
                    batch.mesh_idx,
                    batch.lod,
                    batch.forward_count,
                    batch.entity_ids.clone(),
                    bytemuck::cast_slice::<InstanceData, u8>(&batch.instances).to_vec(),
                )
            })
            .collect();
        all.sort_unstable();
        all
    };
    assert_eq!(filled(kept), filled(fresh));
}

#[test]
fn a_kept_assembly_matches_a_new_one() {
    let mut grid = Grid::default();
    // Enough to be copied in parallel.
    for id in 1..=6000u32 {
        let x = (id % 60) as f32 - 30.0;
        let z = -((id / 60) as f32) * 1.5;
        grid.upsert(item(id, Vec3::new(x, 0.0, z)));
    }
    let mut kept = Assembly::default();
    let mut fading = Vec::new();
    let start = Instant::now();
    for step in 0..8u32 {
        if step == 3 {
            grid.remove(7);
            grid.upsert(item(9000, Vec3::new(0.0, 0.0, -5.0)));
        }
        let eye = EYE + Vec3::new(step as f32 * 4.0, 0.0, step as f32 * -6.0);
        // A second apart, so that no cross-fade is left.
        grid.update(
            &view(eye),
            start + Duration::from_secs(u64::from(step)),
            &mut fading,
        );
        grid.assemble(|mesh, level| mesh * 10 + usize::from(level), &mut kept);
        let mut fresh = Assembly::default();
        grid.assemble(|mesh, level| mesh * 10 + usize::from(level), &mut fresh);
        assert_same(&kept, &fresh);
    }
}

#[test]
fn only_what_changed_is_copied_again() {
    let mut grid = Grid::default();
    grid.upsert(item(1, Vec3::new(0.0, 0.0, -10.0)));
    let (mut assembly, _, _) = run(&mut grid, &view(EYE), Instant::now());
    let variant = |mesh: usize, _: u8| mesh;
    assembly.batches.opaque[0].entity_ids[0] = 99;
    grid.assemble(variant, &mut assembly);
    assert_eq!(assembly.batches.opaque[0].entity_ids, [99], "left alone");

    grid.upsert(item(2, Vec3::new(1.0, 0.0, -10.0)));
    grid.update(&view(EYE), Instant::now(), &mut Vec::new());
    grid.assemble(variant, &mut assembly);
    assert_eq!(assembly.batches.opaque[0].entity_ids, [1, 2]);
}
