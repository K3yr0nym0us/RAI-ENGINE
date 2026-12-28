//! Binding entidad → asset animado y reproducción de clips (GPU skinning).

use std::path::Path;
use std::sync::Arc;

use glam::{Mat4, Quat, Vec3};

use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT;
use crate::engine3d::config_3d::model_asset::{
    self, AnimKeyframe, AnimProperty, AnimationClip, GltfFile, HumanoidBone, HumanoidMap,
    MAX_JOINTS, ModelAsset, gltf_bind_globals_from_ibm,
};
use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::ModelClipInfoEvent;
use crate::engine3d::ipc::{EngineEvent, RetargetClipSource, send_event};
use crate::engine3d::mesh::{SkinnedMesh, SkinnedVertex, upload_skinned};

mod binding;
mod clip_retarget;
mod clip_sampling;
mod clip_selected;
mod first_person;
mod pose;
mod retarget_accessory;
mod retarget_humanoid;
mod retarget_plan;
mod retarget_reference;
mod state_binding;
mod state_playback;
mod state_retarget;

#[cfg(test)]
mod humanoid_retarget_tests;
#[cfg(test)]
pub mod root_motion_tests;
#[cfg(test)]
mod skinned_gpu_slot_tests;

use binding::*;
use clip_retarget::*;
use clip_sampling::*;
use clip_selected::*;
use pose::*;
use retarget_accessory::*;
use retarget_humanoid::*;
use retarget_plan::*;
use retarget_reference::*;

pub use binding::{
    EntityRetarget, ModelAnimationBinding, RetargetClipBinding, RetargetModelWideBinding,
    RetargetSourceLoadResult,
};
pub use clip_retarget::{
    apply_clip_to_locals_retargeted, apply_clip_to_locals_retargeted_with_options,
    asset_joint_globals_with_clip_retargeted,
};
pub use clip_sampling::root_motion_delta;
pub use clip_selected::asset_joint_globals_with_clip_selected;
pub use first_person::FirstPersonRig;
pub(crate) use pose::PoseRetargetLookup;
pub(crate) use pose::model_clip_play_is_noop;
pub use pose::{
    ActiveModelClip, ClipBlendState, GpuSkinnedMeshEntry, PendingModelAnimationUpload,
    UploadedSkinnedPart, asset_joint_globals_with_clip,
};
pub use retarget_plan::{RetargetDiagnostics, can_retarget, retarget_diagnostics};
