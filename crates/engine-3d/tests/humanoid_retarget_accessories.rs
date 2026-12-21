//! Regression tests for humanoid retargeting of non-humanoid accessory bones
//! (props, markers, un-mapped target joints) on real GLB character assets plus
//! a synthetic IBM-bind rig.
//!
//! `fsb_operator.glb` hangs its weapon/pouches/magazines (`Gun_99`,
//! `pouch_*`, `Magazine.*`, `Plane_*`) off the scene root as standalone
//! accessory joints driven by TRS channels in its own clip. Retargeting only
//! maps HumanoidBone joints, so those accessories must stay attached through
//! either source-channel transfer (same-named joints) or a target-humanoid
//! anchor instead of freezing at their bind world position.

#[path = "humanoid_retarget_accessories/real_assets.rs"]
mod real_assets;
#[path = "humanoid_retarget_accessories/support.rs"]
mod support;
#[path = "humanoid_retarget_accessories/synthetic.rs"]
mod synthetic;
