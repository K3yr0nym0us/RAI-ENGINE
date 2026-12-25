# AGENTS.md — `rai-engine-core` (`crates/core/`)

- Shared infra for engines and editor: IPC/protocol, i18n catalogs and runtime, text shaping, player UI, scripting, utilities. Not built standalone.
- No Vulkan/GPU code here (`SharedGpu` lives in `crates/vulkan`) and no 2D/3D game-specific logic.
- Before changing public APIs, trace usages with `codegraph` in both engines, `apps/` and `plugins/`; verify dependents too.
