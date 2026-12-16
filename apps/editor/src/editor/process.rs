//! Helpers for spawning child processes from the editor.

use std::process::Command;

/// Windows `CREATE_NO_WINDOW` flag value (0 on other platforms).
pub(crate) fn no_window_creation_flags() -> u32 {
    if cfg!(windows) { 0x0800_0000 } else { 0 }
}

/// Suppresses console allocation for child processes on Windows.
///
/// Release builds of the editor are GUI-subsystem executables (debug builds
/// are console subsystem). When the editor has no console of its own, Windows
/// allocates a new console window for every console-subsystem child (OpenCode
/// server, taskkill, toolchain scripts, browser opener) unless this flag is
/// set; piped stdio is unaffected (output capture still works). No-op on
/// non-Windows platforms.
pub(crate) fn apply_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(no_window_creation_flags());
    }
    #[cfg(not(windows))]
    let _ = (cmd, no_window_creation_flags());
}

#[cfg(test)]
mod tests {
    use super::{apply_no_window, no_window_creation_flags};
    use std::process::Command;

    #[test]
    fn no_window_creation_flags_match_the_platform() {
        // CREATE_NO_WINDOW on Windows; no equivalent flag elsewhere.
        let expected = if cfg!(windows) { 0x0800_0000 } else { 0 };
        assert_eq!(no_window_creation_flags(), expected);
        // Applying must be safe without spawning anything.
        let mut cmd = Command::new("rai-no-such-exe");
        apply_no_window(&mut cmd);
    }
}
