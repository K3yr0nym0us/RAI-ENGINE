//! Compatibility re-export: image decode lives in `rai-engine-core` so other
//! crates (e.g. the player UI) can use the same limited decoder.
pub use rai_engine_core::assets::image_decode::*;
