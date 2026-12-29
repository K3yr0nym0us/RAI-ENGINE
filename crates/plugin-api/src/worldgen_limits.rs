//! How much of each thing a generated world of a given size may hold.
//!
//! One source for the worldgen plugin, which enforces them, and for the editor,
//! which shows them. `side` is the shorter side
//! of the visible world in metres.

/// Side (m) at which the base counts apply.
pub const REFERENCE_SIDE: f32 = 256.0;
/// Models closer than this still count as this far apart.
const MIN_SPACING: f32 = 2.0;
/// Squares of its spacing that each instance of a model needs.
const ROOM_PER_INSTANCE: f32 = 6.0;

/// Kinds of landform whose number is limited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldFeature {
    Mountains,
    Hills,
    Plains,
    Lakes,
    Rivers,
    Caves,
}

/// Side (m) at which the mountain count applies.
const MOUNTAIN_SIDE: f32 = 500.0;

/// Most landforms of a kind: a count at a reference side that grows with the
/// side (the square root of the area), always at least one.
#[must_use]
pub fn feature_cap(feature: WorldFeature, side: f32) -> u32 {
    let (at_reference, reference, most) = match feature {
        WorldFeature::Mountains => (3.0, MOUNTAIN_SIDE, 6),
        WorldFeature::Hills => (6.0, REFERENCE_SIDE, 24),
        WorldFeature::Plains => (3.0, REFERENCE_SIDE, 10),
        WorldFeature::Lakes => (3.0, REFERENCE_SIDE, 12),
        WorldFeature::Rivers => (2.0, REFERENCE_SIDE, 3),
        WorldFeature::Caves => (4.0, REFERENCE_SIDE, 16),
    };
    let wanted = (at_reference * side.max(0.0) / reference).round();
    (wanted as u32).clamp(1, most)
}

/// Largest desert, in percent of the map, for the water asked for: 50 with none,
/// minus up to 20 for rivers and 20 for lakes, never below 10. Disabled water
/// counts as zero. Cave pools do not count.
#[must_use]
pub fn desert_share_cap(side: f32, rivers: u32, lakes: u32) -> u32 {
    let used = |count: u32, feature| {
        let most = feature_cap(feature, side);
        count.min(most) as f32 / most as f32
    };
    let cap =
        50.0 - 20.0 * used(rivers, WorldFeature::Rivers) - 20.0 * used(lakes, WorldFeature::Lakes);
    (cap.round() as u32).max(10)
}

/// Most instances of one scattered model: the room its spacing leaves, always
/// at least one.
#[must_use]
pub fn model_instance_cap(side: f32, min_distance: f32) -> u32 {
    let spacing = min_distance.max(MIN_SPACING);
    let side = side.max(0.0);
    ((side * side / (ROOM_PER_INSTANCE * spacing * spacing)) as u32).max(1)
}

/// Deepest lake basin (m).
#[must_use]
pub fn lake_depth_cap(side: f32) -> f32 {
    (side * 0.05).max(3.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [WorldFeature; 6] = [
        WorldFeature::Mountains,
        WorldFeature::Hills,
        WorldFeature::Plains,
        WorldFeature::Lakes,
        WorldFeature::Rivers,
        WorldFeature::Caves,
    ];

    #[test]
    fn caps_never_shrink_as_the_world_grows_and_allow_one() {
        for feature in ALL {
            let mut previous = 1;
            for side in [0.0, 64.0, 128.0, 256.0, 512.0, 1024.0, 2000.0] {
                let cap = feature_cap(feature, side);
                assert!(cap >= previous, "{feature:?} at {side}");
                previous = cap;
            }
        }
        assert_eq!(feature_cap(WorldFeature::Mountains, 64.0), 1);
        assert_eq!(feature_cap(WorldFeature::Mountains, 256.0), 2);
    }

    #[test]
    fn mountains_are_three_per_500_m_and_never_more_than_six() {
        for (side, most) in [(500.0, 3), (1000.0, 6), (1500.0, 6), (2000.0, 6)] {
            assert_eq!(feature_cap(WorldFeature::Mountains, side), most, "{side} m");
        }
    }

    #[test]
    fn more_water_means_a_smaller_desert() {
        for (rivers, lakes, most) in [(0, 0, 50), (1, 2, 37), (2, 4, 23), (3, 6, 10), (9, 99, 10)] {
            assert_eq!(desert_share_cap(500.0, rivers, lakes), most);
        }
    }

    #[test]
    fn a_tiny_world_cannot_hold_hundreds_of_trees() {
        assert!(model_instance_cap(64.0, 5.0) < 50);
        assert!(model_instance_cap(64.0, 0.0) < 200);
        assert!(model_instance_cap(256.0, 5.0) >= 400);
        assert_eq!(model_instance_cap(32.0, 1000.0), 1);
    }
}
