//! Runs the system `git` without a shell, without terminal prompts and with the
//! repository settings that execute programs switched off.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::GitProblem;

pub(super) const LOCAL_TIMEOUT: Duration = Duration::from_secs(120);
pub(super) const PUSH_TIMEOUT: Duration = Duration::from_secs(600);
const POLL: Duration = Duration::from_millis(15);
const DRAIN: Duration = Duration::from_secs(5);
const MESSAGE_LINES: usize = 6;

/// Overrides that win over whatever the repository configures.
const OVERRIDES: &[&str] = &[
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    "core.pager=cat",
    "core.quotePath=false",
    "diff.external=",
    "diff.ignoreSubmodules=all",
    "submodule.recurse=false",
    "push.recurseSubmodules=no",
    "protocol.ext.allow=never",
    "gc.auto=0",
    "maintenance.auto=false",
];

pub(super) struct Output {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).trim().to_string()
    }

    /// What git said, ready to be shown: last lines only, without credentials.
    pub fn failure(&self) -> GitProblem {
        let bytes = if self.stderr.is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let text = scrub(&String::from_utf8_lossy(bytes));
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        let first = lines.len().saturating_sub(MESSAGE_LINES);
        GitProblem::Failed(lines[first..].join("\n"))
    }
}

/// Removes `user:password@` from any URL in `text`.
pub(super) fn scrub(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(scheme) = rest.find("://") {
        let (head, tail) = rest.split_at(scheme + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'')
            .unwrap_or(tail.len());
        rest = match tail[..end].rfind('@') {
            Some(at) => &tail[at + 1..],
            None => tail,
        };
    }
    out.push_str(rest);
    out
}

pub(super) fn run(dir: &Path, args: &[&str]) -> Result<Output, GitProblem> {
    run_with(dir, args, None, LOCAL_TIMEOUT)
}

/// Like [`run`], failing with git's own message on a non-zero exit.
pub(super) fn checked(dir: &Path, args: &[&str]) -> Result<Output, GitProblem> {
    let output = run(dir, args)?;
    if output.success {
        Ok(output)
    } else {
        Err(output.failure())
    }
}

pub(super) fn run_with(
    dir: &Path,
    args: &[&str],
    input: Option<Vec<u8>>,
    timeout: Duration,
) -> Result<Output, GitProblem> {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir);
    command.args(["--no-pager", "--no-optional-locks", "--literal-pathspecs"]);
    for setting in OVERRIDES {
        command.args(["-c", setting]);
    }
    command
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        // Wins over `core.sshCommand`, and never waits for a passphrase.
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => GitProblem::Missing,
        _ => GitProblem::Failed(error.to_string()),
    })?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        std::thread::spawn(move || {
            // A git that fails early closes the pipe; its exit status says why.
            let _ = stdin.write_all(&input);
        });
    }
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(GitProblem::TimedOut);
            }
            Err(error) => return Err(GitProblem::Failed(error.to_string())),
        }
    };
    // A helper left running may keep the pipes open: do not wait for it.
    Ok(Output {
        success: status.success(),
        stdout: stdout.recv_timeout(DRAIN).unwrap_or_default(),
        stderr: stderr.recv_timeout(DRAIN).unwrap_or_default(),
    })
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = sender.send(bytes);
    });
    receiver
}
