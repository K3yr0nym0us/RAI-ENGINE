//! Launches `rai_engine_editor` as a child of the launcher.
//!
//! The editor lives next to the launcher in both layouts: the cargo target
//! directory during development and the Velopack package directory once
//! installed. `RAI_EDITOR_PATH` can override the resolved binary.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::project::{LaunchRequest, ProjectType};

/// Windows `CREATE_NO_WINDOW` flag value (0 on other platforms).
fn no_window_creation_flags() -> u32 {
    if cfg!(windows) { 0x0800_0000 } else { 0 }
}

/// Suppresses console allocation for the editor child on Windows.
///
/// Debug builds of the editor are console-subsystem executables (release
/// builds are GUI subsystem). When the launcher itself runs without a
/// console, Windows allocates a new console window for such a child unless
/// this flag is set; the inherited stdio handles are unaffected (editor
/// output still goes to the parent's console when there is one). No-op on
/// non-Windows platforms.
fn apply_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(no_window_creation_flags());
    }
    #[cfg(not(windows))]
    let _ = (cmd, no_window_creation_flags());
}

/// Spawns the editor for `request` and returns the running child.
pub fn spawn(request: &LaunchRequest) -> Result<Child, String> {
    let editor = editor_path()?;
    let mut command = Command::new(&editor);
    command
        .args(args_for(request))
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    apply_no_window(&mut command);
    command.spawn().map_err(|error| {
        format!(
            "No se pudo iniciar el editor ({}): {error}",
            editor.display()
        )
    })
}

/// Arguments forwarded to the editor. New projects carry `--project-type`;
/// `.raisave` projects only carry the path so the editor reads the container
/// (importing a legacy ZIP `.save` if needed) and decides 2D/3D from its
/// manifest.
fn args_for(request: &LaunchRequest) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::with_capacity(4);
    if request.project_type != ProjectType::Save {
        args.push("--project-type".into());
        args.push(request.project_type.as_str().into());
    }
    if let Some(save_path) = &request.save_path {
        args.push("--save-path".into());
        args.push(save_path.into());
    }
    args.push("--confirm-exit".into());
    args
}

fn editor_path() -> Result<PathBuf, String> {
    if let Some(override_path) = std::env::var_os("RAI_EDITOR_PATH") {
        let path = PathBuf::from(override_path);
        if path.is_file() {
            return Ok(path);
        }
        return Err(format!(
            "RAI_EDITOR_PATH no apunta a un archivo válido: {}",
            path.display()
        ));
    }

    let exe = std::env::current_exe()
        .map_err(|error| format!("No se pudo resolver el ejecutable del launcher: {error}"))?;
    let dir = exe
        .parent()
        .ok_or_else(|| "El ejecutable del launcher no tiene carpeta padre".to_owned())?;
    let name = if cfg!(windows) {
        "rai_engine_editor.exe"
    } else {
        "rai_engine_editor"
    };
    let path = dir.join(name);
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!(
            "No se encontró el editor junto al launcher: {}",
            path.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use std::process::Command;

    use super::{apply_no_window, args_for, no_window_creation_flags};
    use crate::project::{LaunchRequest, ProjectType};

    fn args(request: &LaunchRequest) -> Vec<String> {
        args_for(request)
            .into_iter()
            .map(OsString::into_string)
            .collect::<Result<_, _>>()
            .expect("arguments are UTF-8")
    }

    #[test]
    fn new_projects_pass_the_project_type_and_confirm_exit() {
        assert_eq!(
            args(&LaunchRequest::new_project(ProjectType::ThreeD)),
            ["--project-type", "3D", "--confirm-exit"]
        );
    }

    #[test]
    fn no_window_creation_flags_match_the_platform() {
        // CREATE_NO_WINDOW on Windows; no equivalent flag elsewhere.
        let expected = if cfg!(windows) { 0x0800_0000 } else { 0 };
        assert_eq!(no_window_creation_flags(), expected);
        // Applying must be safe without spawning anything.
        let mut cmd = Command::new("rai-no-such-exe");
        apply_no_window(&mut cmd);
    }

    #[test]
    fn saved_projects_pass_only_the_save_path() {
        assert_eq!(
            args(&LaunchRequest::saved_project("C:\\game.save".to_owned())),
            ["--save-path", "C:\\game.save", "--confirm-exit"]
        );
    }
}
