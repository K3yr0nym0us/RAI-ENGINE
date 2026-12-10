//! Parseo de skeleton, malla skinned y clips de animación (paso aparte de `mesh_3d`).

use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use glam::{Mat4, Quat, Vec3, Vec4};

use crate::engine3d::config_3d::skin_diag;
use crate::engine3d::mesh::SkinnedVertex;

pub mod animation;
pub mod asset;
pub mod humanoid;
pub mod import;
pub mod material;
pub mod play;
pub mod skeleton;
pub mod types;

pub use self::animation::*;
pub use self::asset::*;
pub use self::humanoid::*;
pub use self::import::*;
pub use self::material::*;
pub use self::play::*;
pub use self::skeleton::*;
pub use self::types::*;

pub use crate::engine3d::config_3d::model_asset_fbx::fbx_skinned_play_forward_xz;
