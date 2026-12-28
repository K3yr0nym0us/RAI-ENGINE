//! How much of each thing a generated world of a given size may hold.
//!
//! One source for the worldgen plugin, which enforces them on worlds of terrain
//! version 2, and for the editor, which shows them. `side` is the shorter side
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
    Valleys,
    Plains,
    Cliffs,
    Lakes,
    Rivers,
    Caves,
    Waterfalls,
}

/// Most landforms of a kind: a count at [`REFERENCE_SIDE`] that grows with the
/// side (the square root of the area), always at least one.
#[must_use]
pub fn feature_cap(feature: WorldFeature, side: f32) -> u32 {
    let (at_reference, most) = match feature {
        WorldFeature::Mountains => (4.0, 12),
        WorldFeature::Hills => (6.0, 24),
        WorldFeature::Valleys | WorldFeature::Plains | WorldFeature::Cliffs => (3.0, 10),
        WorldFeature::Lakes => (3.0, 12),
        WorldFeature::Rivers => (2.0, 3),
        WorldFeature::Caves => (4.0, 16),
        WorldFeature::Waterfalls => (2.0, 8),
    };
    let wanted = (at_reference * side.max(0.0) / REFERENCE_SIDE).round();
    (wanted as u32).clamp(1, most)
}

/// Most instances of one scattered model: the room its spacing leaves, always
/// at least one.
#[must_use]
pub fn model_instance_cap(side: f32, min_distance: f32) -> u32 {
    let spacing = min_distance.max(MIN_SPACING);
    let side = side.max(0.0);
    ((side * side / (ROOM_PER_INSTANCE * spacing * spacing)) as u32).max(1)
}

/// Highest cliff step (m).
#[must_use]
pub fn cliff_drop_cap(side: f32) -> f32 {
    (side * 0.075).max(3.0)
}

/// Deepest planned valley (m).
#[must_use]
pub fn valley_depth_cap(side: f32) -> f32 {
    (side * 0.07).max(3.0)
}

/// Deepest lake basin (m).
#[must_use]
pub fn lake_depth_cap(side: f32) -> f32 {
    (side * 0.05).max(3.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [WorldFeature; 9] = [
        WorldFeature::Mountains,
        WorldFeature::Hills,
        WorldFeature::Valleys,
        WorldFeature::Plains,
        WorldFeature::Cliffs,
        WorldFeature::Lakes,
        WorldFeature::Rivers,
        WorldFeature::Caves,
        WorldFeature::Waterfalls,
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
        assert_eq!(feature_cap(WorldFeature::Mountains, 256.0), 4);
    }

    #[test]
    fn a_tiny_world_cannot_hold_hundreds_of_trees() {
        assert!(model_instance_cap(64.0, 5.0) < 50);
        assert!(model_instance_cap(64.0, 0.0) < 200);
        assert!(model_instance_cap(256.0, 5.0) >= 400);
        assert_eq!(model_instance_cap(32.0, 1000.0), 1);
    }
}
