# AGENTS.md — 3D Engine (`crates/engine-3d/src/engine3d/`)

## Contract
- Independent 3D runtime. **No shared game runtime with 2D.**
- No coupling to `engine2d/` or 2D-specific logic.

## Areas
- `engine/`: 3D runtime/logic.
- `vulkan/`: 3D Vulkan render/path.
- `ipc/`: 3D-specific IPC/commands.
- `particles/`: 3D particle system.
- `config_3d/` + `config_compat/`: config and compatibility.
- `assets/`: 3D asset handling.

## Rules
- 3D coordinates, camera, physics, spatial conventions resolved in Rust.
- Reuse `rai-engine-core`/shared infra only when genuinely shared.
- Use `codegraph` before editing to locate definitions and dependencies.
- Verify with `cargo check --manifest-path Cargo.toml -p rai-engine-3d` or the clippy equivalent; targeted tests for pure lifetime/FFI helpers, debug validation layer when runnable, no `#[allow]` hiding warnings.
- **Vulkan/GPU:** `GpuBuffer`/`GpuImage` Drop is deferred via `SharedGpu` retirement (`gpu/retire.rs`); never direct-destroy handles possibly used by in-flight command buffers; `Accel::Drop` waits idle; raw handles explicit sync. `FRAMES_IN_FLIGHT = 2`: `begin_frame` waits only its slot, so per-frame buffers/descriptors are per-slot (never rewrite all slots while another frame/thumbnail is pending; use `device_wait_idle` on rare transitions/per-slot rebind). CPU writes to shared mapped memory (dynamic meshes, gizmo/HUD/texture arrays, skinned pose, RT buffers) need sync or per-slot buffers; rare target/RT/SSR/MSAA/descriptor/tier transitions wait idle. Caches bounded (BLAS 120 RT frames/geometry identity, gbuffer pipe prune, thumbnail sets, stable skinned/static mesh slots) and released on scene reset/unbind. `State.window: Arc<Window>` must stay the LAST field.
- **FFI/assets:** validate untrusted FFI before raw slices (pointers non-null/aligned, checked arithmetic, sane caps); keep library alive while fn pointers/handles/workers exist; join/quiesce worker before `world_free`/unload; never unload under stuck FFI even if UI blocks; `catch_unwind` at `extern "C"` boundaries; outputs freed once via guard; `PluginStr` bounded/copied immediately. Use `assets::image_decode` limits (16,384 px side, 512 MiB) for new decoders; `.raiasset` LZ4 cap 64 MiB (`decompress_into`, validated prefix/ratio/offsets); Rhai limits stay; no `unwrap`/`expect` on recoverable input/GPU-allocation paths.
- **Startup config:** never call `std::env::set_var`/`remove_var` at runtime; use `rai_engine_core::startup_config` (explicit config installed before engine threads; read-only env fallback legacy); tests use `configure_scoped` + mutex. `RAI_VK_SYNC_FRAMES=1` is diagnostic only.

## Canonical model/texture path — do not regress
- Source GLB is read-only: import derives per-tier `.raiasset` in the imported cache; Texture Upscale Accept writes only the `<model_id>.enhanced.glb` anchored copy and reimports from it, Reject touches no GLB.
- Editor bake is BC by role (BC5 verified tangent normals, BC7 otherwise — albedo alpha, MR/AO/emissive opaque; RGBA8 only <64px or encode failure). Cook-only RGBA bake (cfe4e7e0) is an anti-pattern: RGBA chains cannot enter block arrays on TierSwitch.
- Reuse is governed by fingerprint (source size + mtime + importer_version); stale tiers are removed after the active tier rebakes, missing upper tiers bake lazily in background.
- Runtime: >1024 effective side routes to BC block arrays (Main = tier side, Mid = 2048; maps go to Mid on Ultra), <=1024 to the standard RGBA array. TierSwitch never encodes BC on the engine thread — already-encoded mip windows are uploaded.
- Color: albedo/emissive sRGB bytes decode in `forward.frag` (`srgb_to_linear3`); MR/AO/normals are linear raw bytes — never reintroduce the removed `encode_linear_data_rgba_as_srgb_bytes` rewrite. The sRGB swapchain encodes once at present.
- Normals: BC5 stores signed xy linear-quantized, `z` reconstructed in shader, then `xy *= normal_scale` (persisted `MaterialDesc.normal_scale`, 0 sentinel = 1.0) and a single normalize. Flat normal is (128,128,255); glTF Y+ is passed through, never flipped.
- Material sampling is LINEAR + MIPMAP_LINEAR with anisotropy `min(16, device limit)`; distance LOD caps come from `texture_graphics`.
- Build packaging transcodes only staged payload copies (BC passthrough, legacy RGBA by role) and never writes project `.raiasset` files. Any bake-bytes semantic change must bump `RAI_IMPORTER_VERSION` (currently 17).
- Full contract: `docs/yaml/rendering/Texture_Array_3D.yaml` (`canonical_model_loading_path`) and `docs/yaml/assets/Raiasset_Format.yaml` (`editor_contract`, `tier_bake`).
