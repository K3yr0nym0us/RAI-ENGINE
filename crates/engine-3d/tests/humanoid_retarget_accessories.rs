//! Regression tests for humanoid retargeting of non-humanoid accessory bones
//! (props, markers, un-mapped target joints) on engine-shipped GLB assets plus
//! synthetic rigs.
//!
//! Real-asset coverage uses `assets/models-library/character/player_demo_model.glb` (bundled
//! player rig): it validates that un-mapped markers keep following their mapped
//! humanoid parents during retargeting. Standalone prop/accessory attachment is
//! covered by the synthetic IBM-bind rig in `synthetic.rs`.

#[path = "humanoid_retarget_accessories/real_assets.rs"]
mod real_assets;
#[path = "humanoid_retarget_accessories/support.rs"]
mod support;
#[path = "humanoid_retarget_accessories/synthetic.rs"]
mod synthetic;
