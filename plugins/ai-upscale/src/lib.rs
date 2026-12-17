//! `rai_ai_upscale` — AI texture upscale plugin for RAI-ENGINE.
//!
//! Independent from the graphics engine: the host sends any decoded RGBA8
//! texture plus a target tier size (ceiling 4096) and a tile budget derived
//! from the detected VRAM, and gets neural-enhanced RGBA8 pixels back.
//!
//! **Backend:** the bundled `real-esrgan-ncnn-vulkan` binary (upstream
//! <https://github.com/xinntao/Real-ESRGAN-ncnn-vulkan>, native ×2 model
//! `realesr-animevideov3`) is invoked as a subprocess over temporary PNG
//! files. It writes the next texture tier directly instead of generating
//! ×4 and downsampling. The plugin resolves the bundle from its own DLL
//! directory (`real-esrgan/`), so the v1 ABI needs no host changes. A
//! missing binary or model fails the job with a clear message — there is
//! no classic-filter fallback.
//!
//! - [`processor`]: bundle resolution + subprocess invocation (scale
//!   mapping per tier, VRAM tile budget → `-t`, kill-on-cancel, timeout).
//! - [`plugin_ffi`]: C ABI facade (`rai_ai_upscale.dll`, ABI v1) following
//!   the worldgen single-allocator / catch-unwind pattern.

pub mod plugin_ffi;
pub mod processor;
