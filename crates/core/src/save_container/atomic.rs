//! Crash-safe replacement of a project file: the new content goes to a
//! temporary file in the same folder, is flushed to disk and checked, and only
//! then renamed over the target. Any failure leaves the previous file intact,
//! and no backup copy is ever kept.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TEMP_SUFFIX: &str = ".rai-tmp";
/// Antivirus and indexers hold new files open for a moment on Windows.
const RENAME_ATTEMPTS: u32 = 20;
const RENAME_RETRY_DELAY: Duration = Duration::from_millis(100);

/// Replaces `target` with what `fill` writes. `fill` receives the open
/// temporary file and must leave it complete and verified; an error from it
/// discards the temporary and keeps `target` as it was.
pub(super) fn replace_file<T>(
    target: &Path,
    fill: impl FnOnce(&mut File) -> Result<T, String>,
) -> Result<T, String> {
    let target = resolve_link(target);
    let folder = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&folder)
        .map_err(|error| format!("no se pudo crear {}: {error}", folder.display()))?;
    let name = target
        .file_name()
        .ok_or_else(|| format!("ruta de guardado no válida: {}", target.display()))?;
    remove_stale_temporaries(&folder, name);

    let temporary = folder.join(temporary_name(name));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("no se pudo crear {}: {error}", temporary.display()))?;
    let result = commit(file, &temporary, &target, fill);
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    } else {
        sync_folder(&folder);
    }
    result
}

fn commit<T>(
    mut file: File,
    temporary: &Path,
    target: &Path,
    fill: impl FnOnce(&mut File) -> Result<T, String>,
) -> Result<T, String> {
    // Held until the rename: it tells other writers this temporary is alive.
    // Some network filesystems have no locks; saving still works there.
    let _ = file.try_lock();
    let value = fill(&mut file)?;
    file.sync_all()
        .map_err(|error| format!("no se pudo escribir {}: {error}", target.display()))?;
    if let Ok(metadata) = fs::metadata(target) {
        // A read-only target stays protected instead of being renamed over.
        if metadata.permissions().readonly() {
            return Err(format!("{} es de solo lectura", target.display()));
        }
        file.set_permissions(metadata.permissions())
            .map_err(|error| format!("no se pudo escribir {}: {error}", target.display()))?;
    }
    rename_over(temporary, target)
        .map_err(|error| format!("no se pudo reemplazar {}: {error}", target.display()))?;
    Ok(value)
}

fn rename_over(temporary: &Path, target: &Path) -> io::Result<()> {
    let mut attempt = 1;
    loop {
        match fs::rename(temporary, target) {
            Err(error)
                if cfg!(windows)
                    && error.kind() == io::ErrorKind::PermissionDenied
                    && attempt < RENAME_ATTEMPTS =>
            {
                attempt += 1;
                std::thread::sleep(RENAME_RETRY_DELAY);
            }
            result => return result,
        }
    }
}

/// Saving through a symbolic link updates the file it points to.
fn resolve_link(target: &Path) -> PathBuf {
    let is_link = fs::symlink_metadata(target).is_ok_and(|meta| meta.file_type().is_symlink());
    if is_link && let Ok(resolved) = fs::canonicalize(target) {
        return resolved;
    }
    target.to_path_buf()
}

fn temporary_prefix(name: &OsStr) -> String {
    format!(".{}.", name.to_string_lossy())
}

fn temporary_name(name: &OsStr) -> String {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!(
        "{}{}-{stamp}{TEMP_SUFFIX}",
        temporary_prefix(name),
        std::process::id()
    )
}

/// Removes what an interrupted save of this same file left behind. A temporary
/// still locked belongs to a save in progress and is kept.
fn remove_stale_temporaries(folder: &Path, name: &OsStr) {
    let prefix = temporary_prefix(name);
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let entry_name = entry.file_name().to_string_lossy().into_owned();
        let ours = entry_name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(TEMP_SUFFIX))
            .and_then(|rest| rest.split_once('-'))
            .is_some_and(|(pid, stamp)| {
                pid.parse::<u32>().is_ok() && stamp.parse::<u128>().is_ok()
            });
        if !ours || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path();
        let abandoned = OpenOptions::new()
            .write(true)
            .open(&path)
            .is_ok_and(|file| file.try_lock().is_ok());
        if abandoned {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Persists the rename itself. Windows has no directory handle to flush.
fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    if let Ok(handle) = File::open(folder) {
        let _ = handle.sync_all();
    }
    #[cfg(not(unix))]
    let _ = folder;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn folder(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("rai-atomic-{tag}-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn write(target: &Path, bytes: &[u8]) -> Result<(), String> {
        replace_file(target, |file| {
            file.write_all(bytes).map_err(|error| error.to_string())
        })
    }

    #[test]
    fn replaces_the_target_and_leaves_no_other_file() {
        let dir = folder("replace");
        let target = dir.join("game.raisave");
        write(&target, b"first").unwrap();
        write(&target, b"second").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second");
        assert_eq!(names(&dir), ["game.raisave"]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_write_keeps_the_previous_file() {
        let dir = folder("failure");
        let target = dir.join("game.raisave");
        write(&target, b"good").unwrap();
        let error = replace_file::<()>(&target, |file| {
            file.write_all(b"half").unwrap();
            Err("disk full".to_string())
        })
        .unwrap_err();
        assert_eq!(error, "disk full");
        assert_eq!(fs::read(&target).unwrap(), b"good");
        assert_eq!(names(&dir), ["game.raisave"]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_read_only_target_is_not_replaced() {
        let dir = folder("readonly");
        let target = dir.join("game.raisave");
        write(&target, b"good").unwrap();
        let original = fs::metadata(&target).unwrap().permissions();
        let mut locked = original.clone();
        locked.set_readonly(true);
        fs::set_permissions(&target, locked).unwrap();
        assert!(write(&target, b"new").is_err());
        assert_eq!(fs::read(&target).unwrap(), b"good");
        assert_eq!(names(&dir), ["game.raisave"]);
        fs::set_permissions(&target, original).unwrap();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn only_abandoned_temporaries_of_the_same_file_are_removed() {
        let dir = folder("stale");
        let target = dir.join("game.raisave");
        let stale = dir.join(".game.raisave.1-2.rai-tmp");
        let live = dir.join(".game.raisave.3-4.rai-tmp");
        let other = dir.join(".other.raisave.5-6.rai-tmp");
        let foreign = dir.join(".game.raisave.notes.rai-tmp");
        for path in [&stale, &live, &other, &foreign] {
            fs::write(path, b"x").unwrap();
        }
        let writer = OpenOptions::new().write(true).open(&live).unwrap();
        writer.try_lock().unwrap();
        write(&target, b"new").unwrap();
        assert_eq!(
            names(&dir),
            [
                ".game.raisave.3-4.rai-tmp",
                ".game.raisave.notes.rai-tmp",
                ".other.raisave.5-6.rai-tmp",
                "game.raisave",
            ]
        );
        drop(writer);
        let _ = fs::remove_dir_all(dir);
    }
}
