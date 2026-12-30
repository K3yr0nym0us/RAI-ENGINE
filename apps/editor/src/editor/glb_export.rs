//! Export the selected 3D figures and merged/sculpted meshes as one `.glb`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::ui::components::ToastKind;

/// Longest error text shown in the floating toast; the console has the full text.
const TOAST_MAX_CHARS: usize = 90;

#[derive(Clone)]
pub(crate) struct ExportNotice {
    pub text: String,
    pub kind: ToastKind,
    pub start_time: Option<f64>,
}

/// Default file name offered in the save dialog.
pub(crate) fn glb_file_name(names: &[String]) -> String {
    if let [name] = names {
        let cleaned: String = name
            .trim()
            .chars()
            .map(|c| {
                if c.is_control()
                    || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let cleaned = cleaned.trim_matches(|c: char| c == '_' || c.is_whitespace());
        if !cleaned.is_empty() {
            return format!("{cleaned}.glb");
        }
    }
    "selection.glb".to_string()
}

/// The file dialog filter does not append the extension on every platform.
pub(crate) fn with_glb_extension(path: PathBuf) -> PathBuf {
    let is_glb = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("glb"));
    if is_glb {
        path
    } else {
        path.with_extension("glb")
    }
}

pub(crate) fn clip_toast(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    clipped.push('…');
    clipped
}

pub(crate) fn export_command(ids: &[u64], path: &str) -> Value {
    json!({
        "cmd": "export_glb",
        "ids": ids,
        "path": path,
    })
}

/// Opens the native save dialog and asks the engine to export `ids`.
pub(crate) fn export_selection(app: &mut EditorApp, ids: &[u64], names: &[String]) {
    if ids.is_empty() {
        return;
    }
    let locale = app.cli.locale;
    let Some(path) = rfd::FileDialog::new()
        .set_title(tr(locale, "Export as .glb"))
        .add_filter(tr(locale, "glTF 2.0 (.glb)"), &["glb"])
        .set_file_name(glb_file_name(names))
        .save_file()
    else {
        return;
    };
    let path = with_glb_extension(path);
    let text = path.to_string_lossy().into_owned();
    app.send_engine(export_command(ids, &text));
    let file = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&text);
    app.push_log(
        format!("[3D] {} «{file}»", tr(locale, "Exporting .glb…")),
        false,
    );
}

/// Handles the engine's `glb_exported` event.
pub(crate) fn on_event(app: &mut EditorApp, event: &Value) {
    let locale = app.cli.locale;
    let path = event
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let file = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path);
    if let Some(error) = event.get("error").and_then(Value::as_str) {
        let headline = tr(locale, "GLB export failed");
        app.push_log(format!("[3D] {headline} «{file}»: {error}"), true);
        set_notice(
            app,
            ToastKind::Error,
            clip_toast(&format!("{headline}: {error}"), TOAST_MAX_CHARS),
        );
        return;
    }

    let count = |key: &str| event.get(key).and_then(Value::as_u64).unwrap_or(0);
    let warnings: Vec<&str> = event
        .get("warnings")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let headline = tr(locale, "GLB exported");
    let summary = format!(
        "{headline} «{file}» — {} {}, {} {}, {} {}",
        count("entities"),
        tr(locale, "entities"),
        count("materials"),
        tr(locale, "materials"),
        count("textures"),
        tr(locale, "Textures"),
    );
    app.push_log(format!("[3D] {summary}"), false);
    for warning in &warnings {
        app.push_log(format!("[3D] {}: {warning}", tr(locale, "Warning")), false);
    }
    let suffix = if warnings.is_empty() {
        String::new()
    } else {
        format!(" ({} {})", warnings.len(), tr(locale, "warnings"))
    };
    let toast = format!("{headline} «{file}»{suffix}");
    set_notice(
        app,
        if warnings.is_empty() {
            ToastKind::Success
        } else {
            ToastKind::Info
        },
        toast,
    );
}

fn set_notice(app: &mut EditorApp, kind: ToastKind, text: String) {
    app.glb_export_notice = Some(ExportNotice {
        text,
        kind,
        start_time: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::cli::Cli;

    #[test]
    fn default_names_are_safe_and_single_entities_keep_their_name() {
        assert_eq!(glb_file_name(&["Box_01".to_string()]), "Box_01.glb");
        assert_eq!(glb_file_name(&["a/b:c".to_string()]), "a_b_c.glb");
        assert_eq!(glb_file_name(&["???".to_string()]), "selection.glb");
        assert_eq!(
            glb_file_name(&["A".to_string(), "B".to_string()]),
            "selection.glb"
        );
        assert_eq!(glb_file_name(&[]), "selection.glb");
    }

    #[test]
    fn extension_is_always_glb() {
        assert_eq!(
            with_glb_extension(PathBuf::from("C:/tmp/model.GLB")),
            PathBuf::from("C:/tmp/model.GLB")
        );
        assert_eq!(
            with_glb_extension(PathBuf::from("C:/tmp/model")),
            PathBuf::from("C:/tmp/model.glb")
        );
        assert_eq!(
            with_glb_extension(PathBuf::from("C:/tmp/model.obj")),
            PathBuf::from("C:/tmp/model.glb")
        );
    }

    #[test]
    fn toast_text_is_clipped_for_the_single_line_toast() {
        assert_eq!(clip_toast("short", 10), "short");
        assert_eq!(clip_toast("abcdefghij", 10), "abcdefghij");
        assert_eq!(clip_toast("abcdefghijk", 10), "abcdefghi…");
    }

    #[test]
    fn export_command_carries_ids_and_path() {
        let command = export_command(&[3, 7], "C:/tmp/model.glb");
        assert_eq!(command["cmd"], "export_glb");
        assert_eq!(command["ids"], json!([3, 7]));
        assert_eq!(command["path"], "C:/tmp/model.glb");
    }

    #[test]
    fn success_event_logs_counts_and_shows_a_success_toast() {
        let mut app = EditorApp::new(Cli::default());
        app.handle_engine_event(&json!({
            "event": "glb_exported",
            "path": "C:/tmp/model.glb",
            "entities": 2,
            "materials": 1,
            "textures": 3,
            "warnings": [],
        }));
        let notice = app.glb_export_notice.as_ref().expect("notice");
        assert!(matches!(notice.kind, ToastKind::Success));
        assert!(notice.text.contains("model.glb"));
        assert!(
            app.log_history
                .iter()
                .any(|entry| entry.text.contains("model.glb"))
        );
        assert!(app.log_history.iter().any(|entry| entry.text.contains("2")));
    }

    #[test]
    fn warnings_are_logged_and_turn_the_toast_into_an_info_notice() {
        let mut app = EditorApp::new(Cli::default());
        app.handle_engine_event(&json!({
            "event": "glb_exported",
            "path": "C:/tmp/model.glb",
            "entities": 1,
            "materials": 1,
            "textures": 0,
            "warnings": ["Entity \"Robot\" (4) skipped: imported or skinned models are not exported"],
        }));
        let notice = app.glb_export_notice.as_ref().expect("notice");
        assert!(matches!(notice.kind, ToastKind::Info));
        assert!(notice.text.contains("1"));
        assert!(
            app.log_history
                .iter()
                .any(|entry| entry.text.contains("Robot"))
        );
    }

    #[test]
    fn error_event_logs_the_error_and_shows_an_error_toast() {
        let mut app = EditorApp::new(Cli::default());
        app.handle_engine_event(&json!({
            "event": "glb_exported",
            "path": "C:/tmp/model.glb",
            "error": "no exportable geometry in the selection",
            "entities": 0,
            "materials": 0,
            "textures": 0,
            "warnings": [],
        }));
        let notice = app.glb_export_notice.as_ref().expect("notice");
        assert!(matches!(notice.kind, ToastKind::Error));
        assert!(notice.text.contains("no exportable geometry"));
        assert!(
            app.log_history
                .iter()
                .any(|entry| entry.is_error && entry.text.contains("no exportable geometry"))
        );
    }
}
