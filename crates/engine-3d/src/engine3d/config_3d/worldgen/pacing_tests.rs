use std::time::Duration;

use super::lifecycle::sort_nearest_first;
use super::types::{PendingScatterPose, frame_budget_allows};

#[test]
fn frame_budget_guarantees_the_minimum_and_stops_at_the_cap() {
    let budget = Duration::from_millis(5);
    let late = Duration::from_millis(50);
    // Below the minimum the elapsed time does not matter.
    assert!(frame_budget_allows(1, 2, 16, late, budget));
    // Above it, only while there is time left and under the cap.
    assert!(frame_budget_allows(2, 2, 16, Duration::ZERO, budget));
    assert!(!frame_budget_allows(2, 2, 16, late, budget));
    assert!(!frame_budget_allows(16, 2, 16, Duration::ZERO, budget));
}

#[test]
fn scatter_poses_are_placed_nearest_to_the_camera_first() {
    let pose = |index, x| PendingScatterPose {
        position: [x, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        index,
    };
    let mut poses = vec![pose(0, 30.0), pose(1, -5.0), pose(2, 12.0)];
    sort_nearest_first(&mut poses, glam::Vec3::ZERO);
    let order: Vec<usize> = poses.iter().map(|pose| pose.index).collect();
    assert_eq!(order, [1, 2, 0]);
}
