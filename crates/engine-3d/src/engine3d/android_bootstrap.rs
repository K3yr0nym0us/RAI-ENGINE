use std::io::Read;
use std::path::Path;

use android_activity::AndroidApp;

/// Copies the bundled game payload from APK assets to internal storage and
/// points the engine build dir at it. Safe to call on every resume/start.
pub fn prepare_build_payload(app: &AndroidApp) -> Result<(), String> {
    let internal = app
        .internal_data_path()
        .ok_or_else(|| "Android internal_data_path no disponible".to_string())?;
    let build_root = internal.join("build");
    let game_dir = build_root.join("game");
    std::fs::create_dir_all(&game_dir).map_err(|e| format!("crear {game_dir:?}: {e}"))?;

    // Always refresh build.json so updated installs pick up changes.
    copy_asset_file(app, "build.json", &build_root.join("build.json"))?;
    // Copy the game payload tree (manifest + assets).
    copy_asset_dir(app, "game", &game_dir)?;
    // Runtime assets loaded from disk by the engine (bundled models/i18n/fonts).
    let assets_dst = build_root.join("assets");
    let _ = copy_asset_dir(app, "assets", &assets_dst);

    rai_engine_core::startup_config::set_build_dir(Some(build_root));
    Ok(())
}

fn copy_asset_file(app: &AndroidApp, asset_path: &str, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("crear {parent:?}: {e}"))?;
    }
    let mut asset = app
        .asset_manager()
        .open(
            std::ffi::CString::new(asset_path)
                .map_err(|_| "ruta de asset inválida".to_string())?
                .as_c_str(),
        )
        .ok_or_else(|| format!("asset APK no encontrado: {asset_path}"))?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 16 * 1024];
    loop {
        let n = asset
            .read(&mut tmp)
            .map_err(|e| format!("leer asset {asset_path}: {e}"))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    std::fs::write(dst, &buf).map_err(|e| format!("escribir {dst:?}: {e}"))?;
    Ok(())
}

fn copy_asset_dir(app: &AndroidApp, asset_dir: &str, dst_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst_dir).map_err(|e| format!("crear {dst_dir:?}: {e}"))?;
    let dir_c = std::ffi::CString::new(asset_dir).map_err(|_| "ruta inválida".to_string())?;
    let dir = app
        .asset_manager()
        .open_dir(dir_c.as_c_str())
        .ok_or_else(|| format!("directorio de asset APK no encontrado: {asset_dir}"))?;

    let mut names: Vec<String> = Vec::new();
    for name in dir {
        let name = name.to_string_lossy().into_owned();
        if name.is_empty() {
            continue;
        }
        names.push(name);
    }

    for name in names {
        let child_asset = if asset_dir.is_empty() {
            name.clone()
        } else {
            format!("{asset_dir}/{name}")
        };
        let child_dst = dst_dir.join(&name);
        let child_c =
            std::ffi::CString::new(child_asset.clone()).map_err(|_| "ruta inválida".to_string())?;
        if app.asset_manager().open_dir(child_c.as_c_str()).is_some() {
            copy_asset_dir(app, &child_asset, &child_dst)?;
        } else if app.asset_manager().open(child_c.as_c_str()).is_some() {
            copy_asset_file(app, &child_asset, &child_dst)?;
        }
    }
    Ok(())
}
