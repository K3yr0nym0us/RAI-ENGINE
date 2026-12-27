use std::fs;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::atomic::replace_file;
use super::read::ContainerReader;
use super::types::{ContainerWriteReport, EntryInput, EntryKind};
use super::write::write_container;

/// Writes `entries` (given as paths inside `staging_dir`) to `save_path` as a
/// `.raisave` container. Convenience for the editor packer: paths are taken
/// relative to `staging_dir`, sorted, and classified by the caller-provided
/// kind mapping through `classify`.
pub fn write_container_from_dir(
    staging_dir: &Path,
    save_path: &Path,
    classify: impl Fn(&str) -> EntryKind,
) -> Result<ContainerWriteReport, String> {
    fn collect(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .map_err(|error| format!("no se pudo leer {}: {error}", dir.display()))?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                collect(&path, root, out)?;
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .map_err(|_| format!("ruta fuera del staging: {}", path.display()))?;
            out.push((relative.to_string_lossy().replace('\\', "/"), path));
        }
        Ok(())
    }

    let mut files: Vec<(String, PathBuf)> = Vec::new();
    collect(staging_dir, staging_dir, &mut files)?;
    let inputs: Vec<EntryInput<'_>> = files
        .iter()
        .map(|(name, path)| EntryInput::file(name, classify(name), path))
        .collect();
    replace_file(save_path, |file| {
        let mut buffered = io::BufWriter::new(&mut *file);
        let report = write_container(&mut buffered, &inputs)?;
        buffered
            .flush()
            .map_err(|error| format!("no se pudo escribir {}: {error}", save_path.display()))?;
        drop(buffered);
        verify_written(file, &files)?;
        Ok(report)
    })
}

/// Reads the container back and compares every entry with its source, so a
/// damaged write never replaces the previous project.
fn verify_written(file: &mut fs::File, sources: &[(String, PathBuf)]) -> Result<(), String> {
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("no se pudo verificar el contenedor .raisave: {error}"))?;
    let mut reader = ContainerReader::open(file)?;
    if reader.entries().len() != sources.len() {
        return Err("verificación fallida: faltan entradas en el .raisave".to_string());
    }
    for (name, path) in sources {
        let expected = fs::read(path)
            .map_err(|error| format!("no se pudo leer {}: {error}", path.display()))?;
        if reader.read_entry(name)? != expected {
            return Err(format!(
                "verificación fallida: la entrada '{name}' no coincide"
            ));
        }
    }
    Ok(())
}
