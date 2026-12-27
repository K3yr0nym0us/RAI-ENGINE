use std::ops::Range;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;

use super::PANEL_KEYS;

/// Safe actions the assistant may propose, in catalog order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    /// Opens one of the documented editor panels.
    OpenPanel { key: String },
}

impl CommandKind {
    /// Resolves a canonical panel key; unknown keys never become commands.
    pub fn open_panel(key: &str) -> Option<Self> {
        if PANEL_KEYS.contains(&key) {
            Some(Self::OpenPanel {
                key: key.to_string(),
            })
        } else {
            None
        }
    }

    /// Localized one-line description shown in the confirmation card.
    pub fn label(&self, locale: Locale) -> String {
        match self {
            Self::OpenPanel { key } => {
                format!(
                    "{} «{}»",
                    tr(locale, "Open panel"),
                    super::panel_title(key, locale)
                )
            }
        }
    }

    /// Runs the command through the editor's existing channels.
    ///
    /// This is the only place where a proposal becomes an action: no shell, no
    /// filesystem access beyond what the editor itself already exposes.
    pub fn apply(&self, app: &mut EditorApp) -> Result<(), String> {
        match self {
            Self::OpenPanel { key } if key == "mundo" => {
                app.right_sidebar.open_accordion("world_workspace");
                Ok(())
            }
            Self::OpenPanel { key } => app
                .left_sidebar
                .open_section_key(key)
                .then_some(())
                .ok_or_else(|| format!("Unknown panel key: {key}")),
        }
    }
}

/// Localized title of a canonical panel key.
pub fn panel_title(key: &str, locale: Locale) -> &'static str {
    match key {
        "scenes" => tr(locale, "Scenes"),
        "resources" => tr(locale, "Resources"),
        "entities" => tr(locale, "Entities"),
        "ui" => tr(locale, "User interface"),
        "herramientas" => tr(locale, "Tools"),
        "controles" => tr(locale, "Controls"),
        "camera" => tr(locale, "Camera"),
        "mundo" => tr(locale, "World settings"),
        "git" => tr(locale, "Git status"),
        _ => tr(locale, "Unknown panel"),
    }
}

// ---------------------------------------------------------------------------
// Parser de etiquetas del modelo
// ---------------------------------------------------------------------------

/// Normalizes a raw panel key: case, `tools`/`controls` aliases and the
/// `accordion-<key>` form used by highlight ids.
pub fn canonical_panel_key(raw: &str) -> Option<&'static str> {
    let mut value = raw.trim().to_ascii_lowercase();
    if let Some(stripped) = value.strip_prefix("accordion-") {
        value = stripped.to_string();
    }
    let value = match value.as_str() {
        "tools" => "herramientas",
        "controls" => "controles",
        other => other,
    };
    PANEL_KEYS.iter().copied().find(|known| *known == value)
}

/// Removes reasoning blocks before the reply is displayed or parsed.
pub fn strip_thinking(reply: &str) -> String {
    let mut text = reply.to_string();
    for (open, close) in [
        ("<redacted_thinking>", "</redacted_thinking>"),
        ("<thinking>", "</thinking>"),
        (" thinking", "</think>"),
    ] {
        text = strip_blocks(&text, open, close);
    }
    // A veces el modelo omite la apertura y deja el cierre: se descarta todo lo
    // anterior al último cierre conocido.
    for close in ["</redacted_thinking>", "</thinking>", "</think>"] {
        if let Some(index) = rfind_ci(&text, close) {
            text = text[index + close.len()..].to_string();
        }
    }
    text.trim().to_string()
}

fn strip_blocks(text: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = find_ci(rest, open) {
        out.push_str(&rest[..start]);
        let after = &rest[start + open.len()..];
        match find_ci(after, close) {
            Some(end) => rest = &after[end + close.len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .to_ascii_lowercase()
        .find(&needle.to_ascii_lowercase())
}

fn rfind_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .to_ascii_lowercase()
        .rfind(&needle.to_ascii_lowercase())
}

/// Finds `TAG[:=]value` occurrences (ASCII case-insensitive) anywhere in the
/// text. Returns the byte ranges to strip and the raw values, in order.
fn scan_tags(text: &str, tag: &str) -> Vec<(Range<usize>, String)> {
    let mut found = Vec::new();
    let lower = text.to_ascii_lowercase();
    let needle = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(offset) = lower[search..].find(&needle) {
        let start = search + offset;
        let mut cursor = start + needle.len();
        cursor = skip_spaces(text, cursor);
        let rest = &text[cursor..];
        if !(rest.starts_with(':') || rest.starts_with('=')) {
            search = cursor;
            continue;
        }
        cursor = skip_spaces(text, cursor + 1);
        let value_start = cursor;
        let mut value_end = cursor;
        for (index, character) in text[value_start..].char_indices() {
            if character.is_whitespace() || character == '|' {
                break;
            }
            value_end = value_start + index + character.len_utf8();
        }
        found.push((start..value_end, text[value_start..value_end].to_string()));
        search = value_end;
    }
    found
}

fn skip_spaces(text: &str, index: usize) -> usize {
    index + text[index..].len() - text[index..].trim_start_matches([' ', '\t']).len()
}

/// Splits the machine tags documented in `docs/ai` from a finished reply.
///
/// Thinking blocks are dropped first, then `OPEN_ACCORDION[:=]<key>` is
/// accepted anywhere in the text (aliases normalized) and removed from the
/// visible answer together with `HIGHLIGHT` tags. Unknown tags and unknown
/// panel keys are dropped, never executed.
pub fn parse_reply(reply: &str) -> (String, Vec<CommandKind>) {
    let text = super::strip_thinking(reply);
    let mut commands = Vec::new();
    let mut ranges = Vec::new();
    for (range, raw) in scan_tags(&text, "OPEN_ACCORDION") {
        if let Some(key) = canonical_panel_key(&raw)
            && let Some(command) = CommandKind::open_panel(key)
            && !commands.contains(&command)
        {
            commands.push(command);
        }
        ranges.push(range);
    }
    for (range, _) in scan_tags(&text, "HIGHLIGHT") {
        // Element highlighting is not exposed as a command yet.
        ranges.push(range);
    }
    ranges.sort_by_key(|range| range.start);
    let mut visible = String::with_capacity(text.len());
    let mut cursor = 0;
    for range in ranges {
        if range.start < cursor {
            continue;
        }
        visible.push_str(&text[cursor..range.start]);
        cursor = range.end;
    }
    visible.push_str(&text[cursor..]);
    (tidy_visible_text(&visible), commands)
}

fn tidy_visible_text(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut last_blank = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "|" || trimmed == "-" {
            continue;
        }
        let cleaned = trimmed.trim_end_matches('|').trim_end();
        if cleaned.is_empty() {
            if last_blank {
                continue;
            }
            last_blank = true;
        } else {
            last_blank = false;
        }
        lines.push(cleaned);
    }
    while lines.last() == Some(&"") {
        lines.pop();
    }
    lines.join("\n")
}
