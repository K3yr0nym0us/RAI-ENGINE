//! Helpers for spawning child processes from the editor.

use std::process::Command;

/// Suppresses console allocation for child processes on Windows.
///
/// Release builds of the editor are GUI-subsystem executables (debug builds
/// are console subsystem). When the editor has no console of its own, Windows
/// allocates a new console window for every console-subsystem child (OpenCode
/// server, taskkill, toolchain scripts, browser opener) unless this flag is
/// set; piped stdio is unaffected (output capture still works). No-op on
/// non-Windows platforms.
pub(crate) fn apply_no_window(cmd: &mut Command) {
    rai_engine_core::platform::apply_no_window(cmd);
}
