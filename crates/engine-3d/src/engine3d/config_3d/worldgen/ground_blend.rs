//! Blend of the lower part of a model with the terrain it rests on.
//!
//! The height is a per-entity option (`ecs::GroundBlend`). The ground plane and
//! the splat of the chunk column under each of those entities are cached here
//! and travel per instance to `forward.frag`, which paints the lower part of the
//! model with the same terrain material.

use std::collections::VecDeque;

use rai_engine_core::ground_blend::{BIOME_IDS, model_ground_blend};
use rapier3d::prelude::ColliderHandle;

use crate::engine3d::ecs::{EntityId, EntitySet, GroundBlend, Transform};
use crate::engine3d::engine::State;

/// Tallest blend of a model at scale 1, in metres.
pub const MAX_BLEND_HEIGHT: f32 = 2.0;
/// Entities whose ground is looked up in one frame.
const CONTACTS_PER_FRAME: usize = 64;
/// Queued entities examined in one frame, looked up or not.
const CHECKS_PER_FRAME: usize = 4096;
/// Half the distance between the samples that give the ground slope.
const SLOPE_STEP: f32 = 0.5;
const MAX_SLOPE: f32 = 2.0;

/// Ground under one entity, valid while neither it nor the terrain changes.
struct GroundContact {
    position: [u32; 3],
    revision: u64,
    /// `(blend_ground.xyz, blend_splat)`, `None` without terrain below.
    data: Option<([f32; 3], [f32; 4])>,
}

#[derive(Default)]
pub struct GroundContacts {
    revision: u64,
    by_entity: crate::engine3d::ecs::EntityMap<GroundContact>,
    /// Entities to check, so a resting scene is not scanned every frame.
    queue: VecDeque<EntityId>,
    queued: EntitySet,
    /// Terrain revision of the last full sweep.
    swept: Option<u64>,
}

impl GroundContacts {
    /// Every cached ground is looked up again, and kept until then.
    pub fn terrain_changed(&mut self) {
        self.revision += 1;
    }

    pub fn clear(&mut self) {
        self.by_entity.clear();
        self.queue.clear();
        self.queued.clear();
        self.terrain_changed();
    }

    /// Checks the ground of an entity that changed.
    pub(crate) fn queue(&mut self, id: EntityId) {
        if self.queued.insert(id) {
            self.queue.push_back(id);
        }
    }

    fn dequeue(&mut self) -> Option<EntityId> {
        let id = self.queue.pop_front()?;
        self.queued.remove(&id);
        Some(id)
    }

    /// Instance attributes `(blend_ground, blend_splat)` for a blend of
    /// `height` metres.
    pub fn instance_data(&self, id: EntityId, height: f32) -> Option<([f32; 4], [f32; 4])> {
        let (ground, splat) = self.by_entity.get(&id)?.data?;
        Some(([ground[0], ground[1], ground[2], height], splat))
    }
}

/// Valid blend height: 0 is off.
#[must_use]
pub fn clamp_blend_height(height: f32) -> f32 {
    if height.is_finite() {
        height.clamp(0.0, MAX_BLEND_HEIGHT)
    } else {
        0.0
    }
}

pub(super) fn matches_blueprint(id: &str, wanted: &str) -> bool {
    id == wanted || (wanted.ends_with(':') && id.starts_with(wanted))
}

/// `groundBlend` of a scatter rules JSON.
pub(super) fn rules_blend_height(rules_json: &str) -> f32 {
    serde_json::from_str::<serde_json::Value>(rules_json)
        .ok()
        .and_then(|rules| rules.get("groundBlend")?.as_f64())
        .map_or(0.0, |height| clamp_blend_height(height as f32))
}

/// Height at `(x, z)` and slope of the ground along X and Z.
fn ground_plane(sample: impl Fn(f32, f32) -> Option<f32>, x: f32, z: f32) -> Option<[f32; 3]> {
    let centre = sample(x, z)?;
    let slope = |before: Option<f32>, after: Option<f32>| {
        let value = match (before, after) {
            (Some(a), Some(b)) => (b - a) / (2.0 * SLOPE_STEP),
            (Some(a), None) => (centre - a) / SLOPE_STEP,
            (None, Some(b)) => (b - centre) / SLOPE_STEP,
            (None, None) => 0.0,
        };
        value.clamp(-MAX_SLOPE, MAX_SLOPE)
    };
    Some([
        centre,
        slope(sample(x - SLOPE_STEP, z), sample(x + SLOPE_STEP, z)),
        slope(sample(x, z - SLOPE_STEP), sample(x, z + SLOPE_STEP)),
    ])
}

/// Blend of the entities of the project being loaded. A scattered entity saved
/// without a value takes the one the editor shows for it.
#[derive(Default)]
pub struct BlendSettings {
    /// Changes asked for since the load, for entities still streaming in.
    overrides: Vec<(String, f32)>,
    /// `groundBlend` of the saved scatter rules, by blueprint.
    rules: Vec<(String, f32)>,
    /// `worldGenBiomeScatter` of the manifest.
    entries: serde_json::Value,
}

impl BlendSettings {
    pub(crate) fn from_project(
        world_gen: Option<&serde_json::Value>,
        biome_scatter: Option<&serde_json::Value>,
    ) -> Self {
        let rules = world_gen
            .and_then(|section| section.get("scatterRules")?.as_array())
            .into_iter()
            .flatten()
            .filter_map(|rule| {
                let id = rule.get("blueprintId")?.as_str()?;
                let height = rule.get("groundBlend")?.as_f64()?;
                Some((id.to_string(), clamp_blend_height(height as f32)))
            })
            .collect();
        Self {
            overrides: Vec::new(),
            rules,
            entries: biome_scatter.cloned().unwrap_or_default(),
        }
    }

    /// Height of an entity with the saved value `stored`; 0 is off.
    pub(crate) fn resolve(&self, stored: Option<f32>, blueprint_id: Option<&str>) -> f32 {
        let changed = blueprint_id.and_then(|id| {
            self.overrides
                .iter()
                .rev()
                .find(|(wanted, _)| matches_blueprint(id, wanted))
        });
        if let Some(&(_, height)) = changed {
            return height;
        }
        if let Some(height) = stored {
            return clamp_blend_height(height);
        }
        let Some(id) = blueprint_id else {
            return 0.0;
        };
        if let Some(&(_, height)) = self.rules.iter().find(|(rule, _)| rule == id) {
            return height;
        }
        self.entry_height(id).unwrap_or(0.0)
    }

    /// From the biome model list: `worldgen:biome:{biome}:{model}:{entry}`.
    fn entry_height(&self, blueprint_id: &str) -> Option<f32> {
        let mut parts = blueprint_id.strip_prefix("worldgen:biome:")?.split(':');
        let (biome, model) = (parts.next()?, parts.next()?);
        let index = BIOME_IDS.iter().position(|id| *id == biome)?;
        let entry = self
            .entries
            .get(index)
            .and_then(|list| list.as_array())
            .and_then(|list| {
                list.iter()
                    .find(|entry| entry.get("modelId").and_then(|v| v.as_str()) == Some(model))
            });
        let (on, height) = model_ground_blend(model);
        let on = entry
            .and_then(|entry| entry.get("blendGround")?.as_bool())
            .unwrap_or(on);
        let height = entry
            .and_then(|entry| entry.get("blendHeight")?.as_f64())
            .map_or(height, |value| value as f32);
        Some(if on { clamp_blend_height(height) } else { 0.0 })
    }
}

/// Value a save keeps: scattered entities store 0 when off, so that loading
/// does not take it for a missing one.
pub(crate) fn saved_blend_height(
    blend: Option<&GroundBlend>,
    blueprint_id: Option<&str>,
) -> Option<f32> {
    blend.map(|blend| blend.height).or_else(|| {
        blueprint_id
            .is_some_and(|id| id.starts_with("worldgen:"))
            .then_some(0.0)
    })
}

impl State {
    /// Sets the blend of one entity; 0 turns it off.
    pub(crate) fn set_entity_ground_blend(&mut self, id: EntityId, height: f32) {
        let height = clamp_blend_height(height);
        if self.world.get::<Transform>(id).is_none() {
            return;
        }
        if height > 0.0 {
            self.world.insert(id, GroundBlend { height });
        } else {
            self.world.remove::<GroundBlend>(id);
        }
    }

    /// Sets the blend of every instance of a blueprint, placed or still queued,
    /// without scattering again. A `blueprint_id` ending in `:` is a prefix.
    pub(crate) fn set_blueprint_ground_blend(&mut self, blueprint_id: &str, height: f32) {
        let height = clamp_blend_height(height);
        self.worldgen
            .blend_settings
            .overrides
            .push((blueprint_id.to_string(), height));
        let entities: Vec<EntityId> = self
            .entity_blueprint_ids
            .iter()
            .filter(|(_, blueprint)| matches_blueprint(blueprint, blueprint_id))
            .map(|(&id, _)| id)
            .collect();
        for id in entities {
            self.set_entity_ground_blend(id, height);
        }
        for job in &mut self.worldgen.scatter_jobs {
            if matches_blueprint(&job.blueprint_id, blueprint_id) {
                job.ground_blend = height;
            }
        }
        for (id, rules) in self.worldgen.rules_mut() {
            if matches_blueprint(id, blueprint_id)
                && let Ok(mut value) = serde_json::from_str::<serde_json::Value>(rules)
                && let Some(object) = value.as_object_mut()
            {
                object.insert("groundBlend".to_string(), height.into());
                *rules = value.to_string();
            }
        }
        for (id, meta) in &mut self.blueprint_registry {
            if matches_blueprint(id, blueprint_id) {
                meta.ground_blend = Some(height);
            }
        }
    }

    /// Looks up the ground of a few entities that have none, or a stale one.
    pub(super) fn worldgen_tick_ground_blend(&mut self) {
        let cell = self.worldgen.chunk_cell;
        if cell <= 0.0 || self.worldgen.columns.is_empty() {
            return;
        }
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("worldgen/ground_blend");
        let contacts = &mut self.worldgen.ground_contacts;
        // A new terrain revision is swept once the previous one has drained.
        if contacts.swept != Some(contacts.revision) && contacts.queue.is_empty() {
            contacts.swept = Some(contacts.revision);
            for (id, _) in self.world.query::<GroundBlend>() {
                contacts.queue(id);
            }
        }
        let mut looked_up = 0;
        let mut checked = 0;
        while looked_up < CONTACTS_PER_FRAME && checked < CHECKS_PER_FRAME {
            let Some(id) = self.worldgen.ground_contacts.dequeue() else {
                break;
            };
            checked += 1;
            if self.world.get::<GroundBlend>(id).is_none() {
                continue;
            }
            let Some(position) = self.world.get::<Transform>(id).map(|t| t.position) else {
                continue;
            };
            let contacts = &self.worldgen.ground_contacts;
            let previous = contacts.by_entity.get(&id);
            let bits = position.to_array().map(f32::to_bits);
            if previous.is_some_and(|c| c.revision == contacts.revision && c.position == bits) {
                continue;
            }
            looked_up += 1;
            let previous = previous.and_then(|c| c.data);
            let data = self.ground_contact_at(position, cell);
            let contact = GroundContact {
                position: bits,
                revision: self.worldgen.ground_contacts.revision,
                data,
            };
            self.worldgen.ground_contacts.by_entity.insert(id, contact);
            if data != previous {
                self.world.mark_changed(id);
            }
        }
    }

    fn ground_contact_at(&self, position: glam::Vec3, cell: f32) -> Option<([f32; 3], [f32; 4])> {
        let offset = self.worldgen.scene_offset;
        let cx = ((position.x - offset.x) / cell).floor() as i32;
        let cz = ((position.z - offset.z) / cell).floor() as i32;
        let &(tex_idx, tile, _, _) = self.worldgen.columns.get(&(cx, cz))?;
        let chunks = self
            .worldgen
            .spawned
            .iter()
            .filter(|((x, _, z), _)| (x - cx).abs() <= 1 && (z - cz).abs() <= 1)
            .map(|(_, chunk)| chunk.entity_id);
        let terrain: Vec<ColliderHandle> =
            self.physics.entity_solids(chunks).keys().copied().collect();
        let ground = ground_plane(
            |x, z| self.physics.top_surface(&terrain, x, z),
            position.x,
            position.z,
        )?;
        let layer = crate::engine3d::texture::untag_layer(self.texture_layer_for(tex_idx));
        let splat = [
            (tile + 256 * layer) as f32,
            offset.x + cx as f32 * cell,
            offset.z + cz as f32 * cell,
            cell.recip(),
        ];
        Some((ground, splat))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_plane_follows_the_slope() {
        let plane = ground_plane(|x, z| Some(3.0 + 0.5 * x - 0.25 * z), 2.0, 4.0).unwrap();

        assert_eq!(plane, [3.0, 0.5, -0.25]);
    }

    #[test]
    fn a_missing_side_uses_the_other_one() {
        let plane = ground_plane(|x, _| (x <= 0.0).then_some(x), 0.0, 0.0).unwrap();

        assert_eq!(plane, [0.0, 1.0, 0.0]);
        assert_eq!(ground_plane(|_, _| None, 0.0, 0.0), None);
    }

    #[test]
    fn blend_height_of_the_rules_is_bounded_and_off_by_default() {
        assert_eq!(rules_blend_height(r#"{"groundBlend":0.3}"#), 0.3);
        assert_eq!(
            rules_blend_height(r#"{"groundBlend":90}"#),
            MAX_BLEND_HEIGHT
        );
        assert_eq!(rules_blend_height(r#"{"groundBlend":-1}"#), 0.0);
        assert_eq!(rules_blend_height("{}"), 0.0);
        assert_eq!(clamp_blend_height(f32::NAN), 0.0);
    }

    #[test]
    fn a_trailing_colon_matches_every_entry_of_a_model() {
        let id = "worldgen:biome:forest:fir_tree_01:wg-biome-1-0";

        assert!(matches_blueprint(id, "worldgen:biome:forest:fir_tree_01:"));
        assert!(matches_blueprint(id, id));
        assert!(!matches_blueprint(id, "worldgen:biome:forest:fir_tree"));
    }

    #[test]
    fn a_loaded_scattered_entity_takes_what_the_editor_shows() {
        let world_gen = serde_json::json!({ "scatterRules": [
            { "blueprintId": "worldgen:biome:forest:fern_02:a", "groundBlend": 0.4 },
            { "blueprintId": "worldgen:biome:forest:tree_stump_01:b" },
        ]});
        let entries = serde_json::json!([
            [],
            [
                { "modelId": "fir_tree_01", "blendGround": false, "blendHeight": 0.25 },
                { "modelId": "boulder_01", "blendGround": true, "blendHeight": 0.5 },
                { "modelId": "tree_stump_01" },
            ],
        ]);
        let settings = BlendSettings::from_project(Some(&world_gen), Some(&entries));
        let load = |stored, model: &str, entry: &str| {
            let id = format!("worldgen:biome:forest:{model}:{entry}");
            settings.resolve(stored, Some(&id))
        };

        // Saved before the option: rules, then the model list, then the default.
        assert_eq!(load(None, "fern_02", "a"), 0.4);
        assert_eq!(load(None, "fir_tree_01", "c"), 0.0);
        assert_eq!(load(None, "boulder_01", "d"), 0.5);
        assert_eq!(load(None, "tree_stump_01", "b"), 0.3);
        assert_eq!(load(None, "pine_roots", "e"), 0.1);
        // A stored value wins, off included.
        assert_eq!(load(Some(0.0), "tree_stump_01", "b"), 0.0);
        assert_eq!(load(Some(0.2), "fir_tree_01", "c"), 0.2);
        // Anything not scattered stays off.
        assert_eq!(settings.resolve(None, Some("bp_1")), 0.0);
        assert_eq!(settings.resolve(None, None), 0.0);
    }

    #[test]
    fn a_scattered_entity_saves_that_the_blend_is_off() {
        let scattered = Some("worldgen:biome:forest:fir_tree_01:a");

        assert_eq!(saved_blend_height(None, scattered), Some(0.0));
        assert_eq!(saved_blend_height(None, Some("bp_1")), None);
        let on = GroundBlend { height: 0.3 };
        assert_eq!(saved_blend_height(Some(&on), None), Some(0.3));
    }

    #[test]
    fn cached_ground_carries_the_requested_height() {
        let mut contacts = GroundContacts::default();
        contacts.queue(7);
        contacts.queue(7);
        assert_eq!(contacts.dequeue(), Some(7));
        assert_eq!(contacts.dequeue(), None, "queued once");
        contacts.by_entity.insert(
            7,
            GroundContact {
                position: [0; 3],
                revision: 0,
                data: Some(([1.0, 2.0, 3.0], [4.0, 5.0, 6.0, 7.0])),
            },
        );

        assert_eq!(
            contacts.instance_data(7, 0.5),
            Some(([1.0, 2.0, 3.0, 0.5], [4.0, 5.0, 6.0, 7.0]))
        );
        assert_eq!(contacts.instance_data(8, 0.5), None);
    }
}
