# AGENTS.md — 3D Engine (`crates/engine-3d/src/engine3d/`)

Package `rai-engine-3d`. No coupling to `engine2d/`.

## Areas
- `engine/`: 3D runtime/logic.
- `vulkan/`: 3D Vulkan render/path.
- `ipc/`: 3D-specific IPC/commands.
- `particles/`: 3D particle system.
- `config_3d/` + `config_compat/`: config and compatibility.
- `assets/`: 3D asset handling.

## Rules
- All drawn content obeys the LOD system (`model_lod_enabled`, `lod_thresholds`, hysteresis and cross-fade of `config_3d/model_lod.rs` / `lod_transition.rs`); new drawables never skip it. Models take their distances from `model_lod_thresholds` scaled by their `config_3d/lod_policy.rs` bucket (size and triangles); the per-model factor only shortens them (the viewport factor may do either).
- 3D coordinates, camera, physics and spatial conventions are resolved in Rust.
- GPU changes: read `crates/vulkan/AGENTS.md` first. `blas_cache` (max age 120 RT frames + geometry identity), skinned/static mesh slots and thumbnail sets are released on scene reset/unbind.
- `RAI_VK_SYNC_FRAMES=1` is diagnostic only.

## Canonical model/texture path — do not regress
- Source GLB is read-only: import derives per-tier `.raiasset` in the imported cache; Texture Upscale Accept writes only the `<model_id>.enhanced.glb` anchored copy and reimports from it, Reject touches no GLB.
- Editor bake is BC by role (BC5 verified tangent normals, BC7 otherwise — albedo alpha, MR/AO/emissive opaque; RGBA8 only <64px or encode failure). A cook-only RGBA bake is an anti-pattern: RGBA chains cannot enter block arrays on TierSwitch.
- Reuse is governed by fingerprint (source size + mtime + importer_version); stale tiers are removed after the active tier rebakes, missing upper tiers bake lazily in background.
- Runtime: >1024 effective side routes to BC block arrays (Main = tier side, Mid = 2048; maps go to Mid on Ultra), <=1024 to the standard RGBA array. TierSwitch never encodes BC on the engine thread — already-encoded mip windows are uploaded.
- Color: albedo/emissive sRGB bytes decode in `forward.frag` (`srgb_to_linear3`); MR/AO/normals are linear raw bytes — never rewrite them as sRGB bytes on import. The sRGB swapchain encodes once at present.
- Normals: BC5 stores signed xy linear-quantized, `z` reconstructed in shader, then `xy *= normal_scale` (persisted `MaterialDesc.normal_scale`, 0 sentinel = 1.0) and a single normalize. Flat normal is (128,128,255); glTF Y+ is passed through, never flipped.
- Material sampling is LINEAR + MIPMAP_LINEAR with anisotropy `min(16, device limit)`; distance LOD caps come from `texture_graphics`.
- Build packaging transcodes only staged payload copies (BC passthrough, RGBA by role) and never writes project `.raiasset` files. Any bake-bytes semantic change must bump `RAI_IMPORTER_VERSION` (ssets/raiasset/types.rs in core).
- Full contract: `docs/yaml/rendering/Texture_Array_3D.yaml` (`canonical_model_loading_path`) and `docs/yaml/assets/Raiasset_Format.yaml` (`editor_contract`, `tier_bake`).
