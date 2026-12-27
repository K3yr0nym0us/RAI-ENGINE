//! Generated water of a worldgen plugin: the columns of its lakes and rivers.
//!
//! Optional table next to [`crate::worldgen::WorldgenApiV1`], so that plugins
//! without it keep loading.

use std::ffi::c_void;

/// Version of the generated-water ABI.
pub const ABI_VERSION: u32 = 1;

/// Most columns a host accepts.
pub const MAX_COLUMNS: usize = 600_000;

/// One XZ column of resting water, in the plugin's own coordinates.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WgWaterColumn {
    /// Column index: `x * cell_size` metres.
    pub x: i32,
    /// Column index: `z * cell_size` metres.
    pub z: i32,
    /// Terrain height under the water.
    pub floor: f32,
    /// Water surface height, above `floor`.
    pub level: f32,
    /// Downstream direction on XZ of a river; zero in still water.
    pub flow: [f32; 2],
}

/// Columns returned by `water`, owned by the plugin until `free_water`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WgWater {
    /// Column array.
    pub data: *mut WgWaterColumn,
    /// Number of columns.
    pub len: usize,
    /// Side of a column in metres.
    pub cell_size: f32,
}

impl WgWater {
    /// No water.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            data: std::ptr::null_mut(),
            len: 0,
            cell_size: 1.0,
        }
    }
}

/// Function table of the generated water.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WorldgenWaterApiV1 {
    /// Must equal [`ABI_VERSION`].
    pub abi_version: u32,
    /// Computes the water of a world handle of the worldgen table.
    pub water: unsafe extern "C" fn(*mut c_void, *mut WgWater) -> i32,
    /// Releases the output of `water`.
    pub free_water: unsafe extern "C" fn(*const WgWater),
}
