//! World generation capability ABI.
//!
//! This module is the single source of truth for the types and function
//! pointers exchanged between the host and a worldgen plugin.

use std::ffi::c_void;

/// Version of the worldgen ABI.
pub const ABI_VERSION: u32 = 3;

/// Voxels per chunk axis.
pub const CHUNK_SIZE: u32 = 32;

/// Canonical biome names of the world generator, indexed by the byte the
/// plugin returns in [`WgChunkTextures::biome`].
pub const BIOME_NAMES: [&str; 4] = ["grassland", "forest", "desert", "snow"];

/// Chunk mesh buffers returned by the plugin.
///
/// Ownership: pointers stay valid until the matching `free_mesh_buffers`
/// function pointer is called. Counts are element counts, not bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WgMeshBuffers {
    /// 3 `f32` per vertex, world coordinates.
    pub positions: *mut f32,
    /// 3 `f32` per vertex.
    pub normals: *mut f32,
    /// 2 `f32` per vertex.
    pub uvs: *mut f32,
    /// 3 `u32` per triangle.
    pub indices: *mut u32,
    /// Number of vertices.
    pub vertex_count: usize,
    /// Number of indices (multiple of 3).
    pub index_count: usize,
}

impl WgMeshBuffers {
    /// Empty buffers.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            positions: std::ptr::null_mut(),
            normals: std::ptr::null_mut(),
            uvs: std::ptr::null_mut(),
            indices: std::ptr::null_mut(),
            vertex_count: 0,
            index_count: 0,
        }
    }
}

/// Splat and preview albedo for a chunk column.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WgChunkTextures {
    /// RGBA8 splat weights (R=grass, G=rock, B=sand, A=snow).
    pub splat: *mut u8,
    /// RGBA8 preview albedo.
    pub albedo: *mut u8,
    /// Length of each buffer in bytes (`dim² * 4`).
    pub len: usize,
    /// Texture dimension in texels.
    pub dim: u32,
    /// Dominant biome of the column, as an index into [`BIOME_NAMES`].
    pub biome: u8,
}

impl WgChunkTextures {
    /// Empty buffers.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            splat: std::ptr::null_mut(),
            albedo: std::ptr::null_mut(),
            len: 0,
            dim: 0,
            biome: 0,
        }
    }
}

/// Blueprint instance placement (C layout).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WgPlacement {
    /// Surface position in meters.
    pub position: [f32; 3],
    /// Yaw rotation in radians.
    pub yaw: f32,
    /// Uniform scale.
    pub scale: [f32; 3],
}

/// Placement list returned by `scatter`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WgScatterPlacements {
    /// Placement array.
    pub data: *mut WgPlacement,
    /// Number of placements.
    pub len: usize,
}

impl WgScatterPlacements {
    /// Empty list.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            data: std::ptr::null_mut(),
            len: 0,
        }
    }
}

/// Worldgen operation status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Status {
    /// Success (empty chunks are a success with zero counters).
    Ok = 0,
    /// Null argument or invalid handle.
    NullArgument = 1,
    /// Invalid JSON config.
    InvalidConfig = 2,
    /// Panic caught at the FFI boundary.
    InternalPanic = 3,
    /// Output allocation failed.
    OutOfMemory = 4,
    /// Chunk outside the configured world.
    ChunkOutOfRange = 5,
}

impl From<Status> for i32 {
    fn from(status: Status) -> Self {
        status as i32
    }
}

/// Function table exported by a worldgen plugin.
///
/// All handles are opaque pointers owned by the plugin. The host must keep the
/// library loaded while any handle or buffer is alive.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WorldgenApiV1 {
    /// Must equal [`ABI_VERSION`].
    pub abi_version: u32,
    /// Creates a world from a JSON config.
    pub world_create: unsafe extern "C" fn(*const u8, usize) -> *mut c_void,
    /// Frees a world handle.
    pub world_free: unsafe extern "C" fn(*mut c_void),
    /// Returns `1` for content, `0` for empty and `-1` for invalid.
    pub chunk_status: unsafe extern "C" fn(*const c_void, i32, i32, i32) -> i32,
    /// Builds a chunk mesh.
    pub mesh_chunk:
        unsafe extern "C" fn(*mut c_void, i32, i32, i32, u32, *mut WgMeshBuffers) -> i32,
    /// Copies the last error as UTF-8; returns bytes written.
    pub last_error: unsafe extern "C" fn(*const c_void, *mut u8, usize) -> usize,
    /// Frees mesh buffers.
    pub free_mesh_buffers: unsafe extern "C" fn(*const WgMeshBuffers),
    /// Builds splat/albedo textures for a column.
    pub chunk_textures:
        unsafe extern "C" fn(*mut c_void, i32, i32, u32, *mut WgChunkTextures) -> i32,
    /// Frees chunk textures.
    pub free_chunk_textures: unsafe extern "C" fn(*const WgChunkTextures),
    /// Computes blueprint placements.
    pub scatter:
        unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut WgScatterPlacements) -> i32,
    /// Frees scatter placements.
    pub free_scatter: unsafe extern "C" fn(*const WgScatterPlacements),
}
