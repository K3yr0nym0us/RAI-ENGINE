//! Internal (in-window) modals are forbidden: every dialog of the editor and the
//! launcher is a native OS window (`editor::modal_window`, `editor::ui::dialogs`).

use std::path::{Path, PathBuf};

const FORBIDDEN: [&str; 4] = [
    "egui::Modal",
    "Modal::new(",
    "UiKind::Modal",
    "egui::Window::",
];

fn rust_sources(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", dir.display()));
    for entry in entries {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            rust_sources(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn editor_and_launcher_have_no_internal_modals() {
    let apps = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    rust_sources(&apps.join("editor/src"), &mut files);
    rust_sources(&apps.join("launcher/src"), &mut files);
    assert!(!files.is_empty());

    let mut offenders = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("readable source");
        for (number, line) in source.lines().enumerate() {
            // Comments may name what is forbidden.
            let code = !line.trim_start().starts_with("//");
            if code && FORBIDDEN.iter().any(|pattern| line.contains(pattern)) {
                offenders.push(format!(
                    "{}:{}: {}",
                    file.display(),
                    number + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "internal modals are forbidden, open a native window instead:\n{}",
        offenders.join("\n")
    );
}
