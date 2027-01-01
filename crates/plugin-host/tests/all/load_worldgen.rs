//! Loads the real World Generator plugin through the generic entrypoint.

use std::path::PathBuf;

use rai_plugin_api::WORLDGEN_ABI_VERSION;
use rai_plugin_host::worldgen::LoadedWorldgen;

fn dll_path() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("RAI_WORLDGEN_DLL") {
        let path = PathBuf::from(path);
        return path.exists().then_some(path);
    }
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library = if cfg!(windows) {
        "rai_worldgen.dll"
    } else {
        "librai_worldgen.so"
    };
    [
        workspace.join("target-ci/debug").join(library),
        workspace.join("target-debug/debug").join(library),
        workspace.join("target-release/release").join(library),
    ]
    .into_iter()
    .find(|path| path.exists())
}

#[test]
fn worldgen_plugin_exposes_the_generic_entrypoint() {
    let Some(path) = dll_path() else {
        eprintln!("worldgen cdylib not built; run `cargo build -p rai-worldgen` first");
        return;
    };
    let plugin = LoadedWorldgen::load(&path).expect("worldgen plugin must load");
    assert_eq!(plugin.api.abi_version, WORLDGEN_ABI_VERSION);
    assert!(!plugin.plugin_version.is_empty());
}
