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
- Verify with `cargo check --manifest-path Cargo.toml -p rai-engine-3d` or the clippy equivalent.

## Canonical model/texture path — do not regress
- Source GLB is read-only: import derives per-tier `.raiasset` in the imported cache; Texture Upscale Accept writes only the `<model_id>.enhanced.glb` anchored copy and reimports from it, Reject touches no GLB.
- Editor bake is BC by role (BC5 verified tangent normals, BC7 otherwise — albedo alpha, MR/AO/emissive opaque; RGBA8 only <64px or encode failure). Cook-only RGBA bake (cfe4e7e0) is an anti-pattern: RGBA chains cannot enter block arrays on TierSwitch.
- Reuse is governed by fingerprint (source size + mtime + importer_version); stale tiers are removed after the active tier rebakes, missing upper tiers bake lazily in background.
- Runtime: >1024 effective side routes to BC block arrays (Main = tier side, Mid = 2048; maps go to Mid on Ultra), <=1024 to the standard RGBA array. TierSwitch never encodes BC on the engine thread — already-encoded mip windows are uploaded.
- Color: albedo/emissive sRGB bytes decode in `forward.frag` (`srgb_to_linear3`); MR/AO/normals are linear raw bytes — never reintroduce the removed `encode_linear_data_rgba_as_srgb_bytes` rewrite. The sRGB swapchain encodes once at present.
- Normals: BC5 stores signed xy linear-quantized, `z` reconstructed in shader, then `xy *= normal_scale` (persisted `MaterialDesc.normal_scale`, 0 sentinel = 1.0) and a single normalize. Flat normal is (128,128,255); glTF Y+ is passed through, never flipped.
- Material sampling is LINEAR + MIPMAP_LINEAR with anisotropy `min(16, device limit)`; distance LOD caps come from `texture_graphics`.
- Build packaging transcodes only staged payload copies (BC passthrough, legacy RGBA by role) and never writes project `.raiasset` files. Any bake-bytes semantic change must bump `RAI_IMPORTER_VERSION` (currently 13).
- Full contract: `docs/yaml/rendering/Texture_Array_3D.yaml` (`canonical_model_loading_path`) and `docs/yaml/assets/Raiasset_Format.yaml` (`editor_contract`, `tier_bake`).
