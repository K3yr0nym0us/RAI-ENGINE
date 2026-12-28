//! Blend of the lower part of a model with the terrain it rests on.
//!
//! The height is a per-entity option (`ecs::GroundBlend`). The ground plane and
//! the splat of the chunk column under each of those entities are cached here
//! and travel per instance to `forward.frag`, which paints the lower part of the
//! model with the same terrain material.

use std::collections::HashMap;

use rapier3d::prelude::ColliderHandle;

use crate::engine3d::ecs::{EntityId, GroundBlend, Transform};
use crate::engine3d::engine::State;

/// Tallest blend of a model at scale 1, in metres.
pub const MAX_BLEND_HEIGHT: f32 = 2.0;
/// Entities whose ground is looked up in one frame.
const CONTACTS_PER_FRAME: usize = 64;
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
    by_entity: HashMap<EntityId, GroundContact>,
}

impl GroundContacts {
    /// Every cached ground is looked up again, and kept until then.
    pub fn terrain_changed(&mut self) {
        self.revision += 1;
    }

    pub fn clear(&mut self) {
        self.by_entity.clear();
        self.terrain_changed();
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

fn matches_blueprint(id: &str, wanted: &str) -> bool {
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
        for (id, rules) in &mut self.worldgen.scatter_rules {
            if matches_blueprint(id, blueprint_id)
                && let Ok(mut value) = serde_json::from_str::<serde_json::Value>(rules)
                && let Some(object) = value.as_object_mut()
            {
                object.insert("groundBlend".to_string(), height.into());
                *rules = value.to_string();
            }
        }
    }

    /// Looks up the ground of a few entities that have none, or a stale one.
    pub(super) fn worldgen_tick_ground_blend(&mut self) {
        let cell = self.worldgen.chunk_cell;
        if cell <= 0.0 || self.worldgen.columns.is_empty() {
            return;
        }
        let contacts = &self.worldgen.ground_contacts;
        let stale: Vec<(EntityId, glam::Vec3)> = self
            .world
            .query::<GroundBlend>()
            .filter_map(|(id, _)| {
                let position = self.world.get::<Transform>(id)?.position;
                let fresh = contacts.by_entity.get(&id).is_some_and(|c| {
                    c.revision == contacts.revision
                        && c.position == position.to_array().map(f32::to_bits)
                });
                (!fresh).then_some((id, position))
            })
            .take(CONTACTS_PER_FRAME)
            .collect();
        for (id, position) in stale {
            let data = self.ground_contact_at(position, cell);
            let contact = GroundContact {
                position: position.to_array().map(f32::to_bits),
                revision: self.worldgen.ground_contacts.revision,
                data,
            };
            self.worldgen.ground_contacts.by_entity.insert(id, contact);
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
    fn cached_ground_carries_the_requested_height() {
        let mut contacts = GroundContacts::default();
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
