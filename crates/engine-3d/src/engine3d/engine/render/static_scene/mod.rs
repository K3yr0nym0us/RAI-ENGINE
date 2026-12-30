//! Retained render data of the static entities.
//!
//! Every static entity is turned into instances once, and again only when it or
//! one of the inputs below changes:
//!
//! - its components and save meta, tracked by `World` and `MetaMap`;
//! - [`SceneInputs`], shared by all entities, which rebuild everything;
//! - the reflection probe volumes, which redo the entities inside them.
//!
//! Selected, hovered, animated and water entities are detached: the per-frame
//! path draws them, as it does the sides of a LOD cross-fade.

mod grid;

use std::hash::{Hash, Hasher};
use std::time::Instant;

pub(crate) use grid::{Assembly, Fading};
use grid::{Draw, DrawClass, DrawKey, Grid, Item, View};

use super::*;
use crate::engine3d::config_3d::WorldBounds3D;
use crate::engine3d::config_3d::model_lod::BILLBOARD_LEVEL;
use crate::engine3d::ecs::{
    EntityHasher, EntityId, EntitySet, GroundBlend, Hidden, MeshLocalAabb, NameComponent, Transform,
};
use crate::engine3d::engine::render::shadow_cull::{CasterVolume, PointLightCulling};
use crate::engine3d::probe_registry::ProbeField;

/// State every static instance is derived from.
#[derive(PartialEq)]
struct SceneInputs {
    /// Texture layers and arrays, material maps and LOD meshes.
    assets: u64,
    world_bounds: WorldBounds3D,
    sun: Option<EntityId>,
    background: Option<EntityId>,
    terrain_base: Option<u32>,
    preview_playing: bool,
    debug_mode: bool,
    /// Colliders and execution areas not drawn while playing.
    hidden_in_play: u64,
}

/// What culling and LOD depend on, besides the entities.
#[derive(PartialEq)]
struct ViewKey {
    view_proj: Mat4,
    eye: GlamVec3,
    casters: Option<CasterVolume>,
    point_casters: PointLightCulling,
    thresholds: [f32; 3],
    levels: usize,
}

#[derive(Default)]
pub(crate) struct StaticSceneCache {
    grid: Grid,
    /// Static entities that the per-frame path draws anyway (ground plane).
    per_frame: EntitySet,
    detached: EntitySet,
    inputs: Option<SceneInputs>,
    /// Texture and mesh counts covered by `inputs.assets`: assets added past
    /// them belong to no cached entity and rebuild nothing.
    marks: (usize, usize),
    probes: Vec<ProbeField>,
    view: Option<ViewKey>,
    /// Grid revision of the last culling pass.
    culled_revision: u64,
    signature: u64,
    fading: Vec<Fading>,
    /// Taken by the frame while it borrows the batches, then put back.
    pub assembly: Assembly,
    pub rt: RtStaticCache,
}

impl StaticSceneCache {
    /// Entities the per-frame path has to stage.
    pub fn per_frame_ids(&self) -> impl Iterator<Item = EntityId> {
        self.detached.union(&self.per_frame).copied()
    }

    /// Height of the lowest cached entity, infinite without any.
    pub fn floor(&self) -> f32 {
        self.grid.floor()
    }

    pub fn fading(&self) -> &[Fading] {
        &self.fading
    }
}

fn hash_of(value: impl Hash) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Order independent, for hashed collections.
fn hash_set_of(values: impl Iterator<Item = impl Hash>) -> u64 {
    values.fold(0, |all, value| all.wrapping_add(hash_of(value)))
}

impl State {
    fn static_scene_inputs(&self, (textures, meshes): (usize, usize)) -> SceneInputs {
        let mut assets = EntityHasher::default();
        for &layer in self.tex_layers.iter().take(textures) {
            assets.write_u32(layer);
        }
        assets.write_u32(self.fallback_layer);
        // Ray tracing materials.
        for value in self.tex_layer_albedo.iter().take(textures).flatten() {
            assets.write_u32(value.to_bits());
        }
        let known = |tex: &&usize| **tex < textures;
        assets.write_u64(hash_set_of(self.hi_res_tex_indices.iter().filter(known)));
        assets.write_u64(hash_set_of(self.mid_res_tex_indices.iter().filter(known)));
        assets.write_u64(hash_set_of(
            self.figure_maps
                .iter()
                .filter(|(tex, _)| **tex < textures)
                .map(|(tex, maps)| (tex, maps.normal_tex_idx, maps.mr_tex_idx)),
        ));
        assets.write_u64(hash_set_of(
            self.billboards
                .iter()
                .filter(|(mesh, _)| **mesh < meshes)
                .map(|(mesh, billboard)| {
                    let albedo = billboard.albedo_tex;
                    (mesh, albedo, self.billboard_normal_tex(albedo))
                }),
        ));
        assets.write_u64(hash_set_of(
            self.mesh_lod_variants
                .iter()
                .filter(|(mesh, _)| **mesh < meshes),
        ));

        let hidden_in_play = if self.preview_playing && !self.debug_mode {
            hash_of((&self.collider_entities, &self.execution_area_entities))
        } else {
            0
        };
        SceneInputs {
            assets: assets.finish(),
            world_bounds: self.world_bounds_3d,
            sun: self.sun_entity,
            background: self.background_entity,
            terrain_base: self.worldgen.material_base,
            preview_playing: self.preview_playing,
            debug_mode: self.debug_mode,
            hidden_in_play,
        }
    }

    fn detached_entities(&self) -> EntitySet {
        let mut set = EntitySet::default();
        set.extend(self.selected_entity);
        set.extend(self.selected_entities.iter().copied());
        set.extend(self.hovered_entity);
        set.extend(self.interaction_highlight_target);
        set.extend(self.quick_build_ghost_id);
        set.extend(self.quick_build_group_ghosts.iter().map(|(_, id)| *id));
        set.extend(self.plane_tool_ghost_id);
        set.extend(self.play_character_entity);
        // Moves with the day cycle; in the grid it would reassemble every frame.
        set.extend(self.sun_entity);
        set.extend(self.water.entity());
        set.extend(self.water.mass.surface_entities());
        set.extend(self.model_animation_bindings.keys().copied());
        set
    }

    /// Brings the cache up to date with the scene. Call it after
    /// `lod_transitions.begin_frame`.
    pub(super) fn sync_static_scene(
        &mut self,
        cache: &mut StaticSceneCache,
        probe_fields: &[ProbeField],
    ) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("scene/cache_sync");
        let mut changes = EntitySet::default();
        self.world.take_changes(&mut changes);
        self.save_registry.meta.take_changes(&mut changes);

        let detached = self.detached_entities();
        for &id in detached.difference(&cache.detached) {
            if let Some(level) = cache.grid.level_of(id) {
                self.lod_transitions.seed(id, level);
            }
            changes.insert(id);
        }
        changes.extend(cache.detached.difference(&detached).copied());
        cache.detached = detached;

        let inputs = self.static_scene_inputs(cache.marks);
        let rebuild = cache.inputs.as_ref() != Some(&inputs);
        let marks = (self.tex_layers.len(), self.meshes.len());
        if rebuild || marks != cache.marks {
            cache.marks = marks;
            cache.inputs = Some(self.static_scene_inputs(marks));
        }
        // Open until the entities are derived again: a one-off cost. Seen on
        // every frame it means some input never settles.
        #[cfg(feature = "profiling")]
        let _rebuild_scope = puffin::profile_scope_custom_if!(rebuild, "scene/cache_rebuild");
        if rebuild {
            cache.grid.clear();
            cache.per_frame.clear();
            cache.assembly = Assembly::default();
            changes.extend(
                self.world
                    .query2::<MeshComponent, Transform>()
                    .map(|(id, _, _)| id),
            );
        } else if cache.probes != probe_fields {
            let covers = |fields: &[ProbeField], point: GlamVec3| {
                fields
                    .iter()
                    .any(|field| point.distance(field.center) <= field.radius_m.max(0.15))
            };
            changes.extend(
                cache.grid.ids_where(|origin| {
                    covers(&cache.probes, origin) || covers(probe_fields, origin)
                }),
            );
        }
        cache.probes.clear();
        cache.probes.extend_from_slice(probe_fields);

        if changes.is_empty() {
            return;
        }
        for &id in &changes {
            if self.world.get::<GroundBlend>(id).is_some() {
                self.worldgen.ground_contacts.queue(id);
            }
        }

        let source = InstanceSource::new(self);
        let names = self.world.storage::<NameComponent>();
        let local_aabbs = self.world.storage::<MeshLocalAabb>();
        let mut bounds_memo = Default::default();
        for id in changes {
            let mesh = self.world.get::<MeshComponent>(id);
            let transform = self.world.get::<Transform>(id);
            let (Some(mesh), Some(transform)) = (mesh, transform) else {
                cache.grid.remove(id);
                cache.per_frame.remove(&id);
                continue;
            };
            if cache.detached.contains(&id) || self.world.get::<Hidden>(id).is_some() {
                cache.grid.remove(id);
                cache.per_frame.remove(&id);
                continue;
            }
            let is_ground = names
                .and_then(|storage| storage.get(id))
                .is_some_and(|n| n.name.eq_ignore_ascii_case("ground"));
            if is_ground {
                cache.grid.remove(id);
                cache.per_frame.insert(id);
                continue;
            }
            cache.per_frame.remove(&id);
            let bounds = self.entity_world_render_bounds_with_storage(
                id,
                transform,
                &mut bounds_memo,
                local_aabbs,
            );
            let (center, half) = (bounds.cull_center, bounds.cull_half);
            if !self.world_bounds_3d.intersects_world_aabb(center, half) {
                cache.grid.remove(id);
                continue;
            }
            let model = transform.to_matrix();
            let casts = !entity_skips_shadow_cast_with(self, id, names);
            let draw = |built: BuiltInstance, billboard: bool| {
                let class = if instance_is_transparent(&built.inst) {
                    DrawClass::Blend
                } else if billboard || !casts {
                    DrawClass::NoShadow
                } else {
                    DrawClass::Caster
                };
                Draw {
                    key: DrawKey {
                        class,
                        mesh_idx: built.mesh_idx,
                        layer: built.layer,
                        probe: built.probe_layer,
                        albedo: built.albedo,
                    },
                    inst: built.inst,
                }
            };
            let entry = (id, mesh.mesh_idx, mesh.tex_idx, model, 0, 0.0);
            let mut near = Vec::new();
            if let Some(built) = source.primary(&entry, probe_fields) {
                near.push(draw(built, false));
            }
            source.parts(&entry, probe_fields, |built| near.push(draw(built, false)));
            let billboard = self.billboards.get(&mesh.mesh_idx).and_then(|billboard| {
                let level = BILLBOARD_LEVEL as i32;
                let entry = (id, mesh.mesh_idx, billboard.albedo_tex, model, level, 0.0);
                source
                    .primary(&entry, probe_fields)
                    .map(|built| draw(built, true))
            });
            cache.grid.upsert(Item {
                id,
                center,
                half,
                lod_center: bounds.lod_center,
                lod_half: bounds.lod_half,
                origin: transform.position,
                mesh_idx: mesh.mesh_idx,
                tex_idx: mesh.tex_idx,
                bucket: self.model_lod_bucket(id, mesh.mesh_idx, bounds.lod_half),
                surface: self.world.get::<SurfacePbr>(id).map_or([0; 4], |pbr| {
                    [pbr.roughness, pbr.metallic, pbr.ior, pbr.opacity].map(f32::to_bits)
                }),
                near,
                billboard,
            });
        }
    }

    /// Culls the cache for this camera and rebuilds its batches if the outcome
    /// differs from the last frame.
    pub(super) fn cull_static_scene(
        &self,
        cache: &mut StaticSceneCache,
        view_proj: &Mat4,
        eye: GlamVec3,
        casters: Option<CasterVolume>,
        point_casters: PointLightCulling,
        now: Instant,
    ) {
        let (thresholds, levels) = self.model_lod_thresholds();
        let key = ViewKey {
            view_proj: *view_proj,
            eye,
            casters,
            point_casters,
            thresholds,
            levels,
        };
        let revision = cache.grid.revision();
        if cache.view.as_ref() != Some(&key)
            || cache.culled_revision != revision
            || !cache.fading.is_empty()
        {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("scene/cache_cull");
            let view = View {
                frustum: FrustumPlanes::from_view_proj(view_proj),
                eye,
                casters,
                point_casters,
                thresholds,
                levels,
            };
            cache.signature = cache.grid.update(&view, now, &mut cache.fading);
            cache.view = Some(key);
            cache.culled_revision = revision;
        }
        let stamp = (revision, cache.signature);
        if cache.assembly.stamp != Some(stamp) {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("scene/cache_assemble");
            let variant = |mesh_idx: usize, level: u8| {
                self.lod_mesh_idx_for(mesh_idx, usize::from(level))
                    .unwrap_or(mesh_idx)
            };
            cache.grid.assemble(variant, &mut cache.assembly);
            cache.assembly.stamp = Some(stamp);
        }
    }
}
