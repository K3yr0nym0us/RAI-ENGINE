//! Broad-phase scratch for entity picking: candidates sorted by AABB entry
//! distance so the narrow phase stops as soon as no remaining box can beat the
//! closest real hit.

use glam::Vec3;

use crate::engine3d::ecs::EntityId;

/// One entity whose world pick AABB the ray enters at `entry`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PickCandidate {
    pub entry: f32,
    pub entity: EntityId,
    pub center: Vec3,
    pub half: Vec3,
}

/// Reused per-State buffers so a pick does not allocate.
#[derive(Default)]
pub(crate) struct PickScratch {
    pub candidates: Vec<PickCandidate>,
}

/// Sorts candidates by AABB entry distance (ties keep an arbitrary but
/// deterministic order via entity id).
pub(crate) fn sort_pick_candidates(candidates: &mut [PickCandidate]) {
    candidates.sort_unstable_by(|a, b| {
        a.entry
            .total_cmp(&b.entry)
            .then_with(|| a.entity.cmp(&b.entity))
    });
}

/// Whether a candidate entering at `entry` can still produce a closer hit
/// than `closest`. Sorted candidates make the first `false` an early out.
pub(crate) fn candidate_can_beat(entry: f32, closest: Option<f32>) -> bool {
    closest.is_none_or(|best| entry < best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(entry: f32, entity: EntityId) -> PickCandidate {
        PickCandidate {
            entry,
            entity,
            center: Vec3::ZERO,
            half: Vec3::ONE,
        }
    }

    #[test]
    fn candidates_sort_by_entry_distance() {
        let mut list = vec![cand(5.0, 3), cand(1.0, 1), cand(3.0, 2), cand(1.0, 9)];
        sort_pick_candidates(&mut list);
        let entries: Vec<f32> = list.iter().map(|c| c.entry).collect();
        assert_eq!(entries, vec![1.0, 1.0, 3.0, 5.0]);
        assert_eq!(list[0].entity, 1, "ties break by entity id");
        assert_eq!(list[1].entity, 9);
    }

    #[test]
    fn sorted_broad_phase_tests_in_order_and_stops_at_first_hopeless_box() {
        // Far box first in the input; only near ones may be narrow-tested.
        let mut list = vec![cand(5.0, 30), cand(3.0, 20), cand(1.0, 10)];
        sort_pick_candidates(&mut list);
        // Narrow hits: 10 -> 1.1, 20 -> 3.2, 30 -> 5.1.
        let hits = |id: EntityId| match id {
            10 => Some(1.1),
            20 => Some(3.2),
            30 => Some(5.1),
            _ => None,
        };
        let mut tested = Vec::new();
        let mut best: Option<f32> = None;
        for c in &list {
            if !candidate_can_beat(c.entry, best) {
                break;
            }
            tested.push(c.entity);
            if let Some(t) = hits(c.entity)
                && best.is_none_or(|b| t < b)
            {
                best = Some(t);
            }
        }
        assert_eq!(tested, vec![10], "entry 3.0 >= best 1.1 stops early");
        assert_eq!(best, Some(1.1));
    }

    #[test]
    fn misses_continue_until_a_hit_lets_later_boxes_prune() {
        let mut list = vec![cand(1.0, 10), cand(0.5, 5), cand(4.0, 40), cand(9.0, 90)];
        sort_pick_candidates(&mut list);
        // 5 misses, 10 misses, 40 hits at 4.5, 90 pruned by entry 9 >= 4.5.
        let hits = |id: EntityId| match id {
            40 => Some(4.5),
            _ => None,
        };
        let mut tested = Vec::new();
        let mut best: Option<f32> = None;
        for c in &list {
            if !candidate_can_beat(c.entry, best) {
                break;
            }
            tested.push(c.entity);
            if let Some(t) = hits(c.entity)
                && best.is_none_or(|b| t < b)
            {
                best = Some(t);
            }
        }
        assert_eq!(tested, vec![5, 10, 40]);
        assert_eq!(best, Some(4.5));
    }
}
