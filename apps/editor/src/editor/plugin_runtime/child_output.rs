//! Drains the output pipes of the OpenCode server: a full pipe blocks the
//! process that writes to it. Only a bounded, redacted part reaches the log.

use std::{
    io::{BufRead, BufReader, Read},
    process::Child,
};

const MAX_LINE_BYTES: usize = 512;
const MAX_LOGGED_LINES: usize = 100;

/// Words that mark a line as carrying a credential.
const SECRET_MARKERS: &[&str] = &[
    "apikey",
    "api_key",
    "api-key",
    "authorization",
    "basic ",
    "bearer",
    "cookie",
    "credential",
    "password",
    "secret",
    "token",
];

/// Reads stdout and stderr to their end on background threads.
pub(super) fn drain(child: &mut Child) {
    if let Some(stdout) = child.stdout.take() {
        spawn_drain("stdout", stdout);
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_drain("stderr", stderr);
    }
}

fn spawn_drain(stream: &'static str, pipe: impl Read + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name(format!("rai-opencode-{stream}"))
        .spawn(move || {
            let mut logged = 0;
            for_each_line(BufReader::new(pipe), |line| {
                if logged < MAX_LOGGED_LINES {
                    logged += 1;
                    let redacted = redact(line);
                    crate::editor::diagnostics::breadcrumb(
                        "opencode",
                        format!("{stream}: {redacted}"),
                    );
                    log::info!("[opencode] {stream}: {redacted}");
                    if logged == MAX_LOGGED_LINES {
                        log::info!("[opencode] {stream}: se omite el resto de la salida");
                    }
                }
            });
        });
    if let Err(error) = spawned {
        log::warn!("[opencode] no se pudo leer {stream}: {error}");
    }
}

/// Calls `line` for each non-empty line, keeping at most `MAX_LINE_BYTES` of
/// it in memory, until the pipe closes or fails.
fn for_each_line(mut reader: impl BufRead, mut line: impl FnMut(&str)) {
    let mut kept = Vec::new();
    let mut flush = |kept: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(kept);
        if !text.trim().is_empty() {
            line(text.trim_end());
        }
        kept.clear();
    };
    loop {
        let chunk = match reader.fill_buf() {
            Ok([]) => break,
            Ok(chunk) => chunk,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let newline = chunk.iter().position(|byte| *byte == b'\n');
        let part = &chunk[..newline.unwrap_or(chunk.len())];
        let room = MAX_LINE_BYTES.saturating_sub(kept.len());
        kept.extend_from_slice(&part[..part.len().min(room)]);
        let consumed = newline.map_or(chunk.len(), |at| at + 1);
        reader.consume(consumed);
        if newline.is_some() {
            flush(&mut kept);
        }
    }
    flush(&mut kept);
}

/// Hides whole lines that name a credential, and words that look like one.
fn redact(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if SECRET_MARKERS.iter().any(|marker| lower.contains(marker)) {
        return "[línea con credenciales omitida]".to_string();
    }
    line.split(' ')
        .map(|word| {
            let user_info = word.contains("://") && word.contains('@');
            let opaque = word
                .split(|c: char| !(c.is_ascii_alphanumeric() || "-_+=".contains(c)))
                .any(|run| run.len() >= 24 && run.chars().any(|c| c.is_ascii_digit()));
            if user_info || opaque {
                "[oculto]"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Cursor};

    use super::{MAX_LINE_BYTES, for_each_line, redact};

    #[test]
    fn long_lines_are_truncated_and_the_pipe_is_read_to_the_end() {
        let input = format!("{}\r\n\nlast", "a".repeat(10_000));
        let mut lines = Vec::new();
        for_each_line(BufReader::with_capacity(64, Cursor::new(input)), |line| {
            lines.push(line.to_string())
        });
        assert_eq!(lines, ["a".repeat(MAX_LINE_BYTES), "last".to_string()]);
    }

    #[test]
    fn credentials_never_reach_the_log() {
        for line in [
            "Authorization: Basic b3BlbmNvZGU6aHVudGVyMg==",
            "server password=hunter2",
            "key sk-0123456789abcdefghijklmnop",
            "open http://opencode:hunter2@127.0.0.1:4096",
        ] {
            let shown = redact(line);
            assert!(!shown.contains("hunter2"), "{shown}");
            assert!(!shown.contains("b3BlbmNv"), "{shown}");
            assert!(!shown.contains("sk-0123"), "{shown}");
        }
        assert_eq!(
            redact("listening on http://127.0.0.1:4096"),
            "listening on http://127.0.0.1:4096"
        );
    }
}
