use std::env;
use std::fmt;
use std::io;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub const NONE: Self = Self {
        start: usize::MAX,
        end: usize::MAX,
    };

    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub const fn is_none(self) -> bool {
        self.start == usize::MAX
    }

    pub const fn is_meaningful(self) -> bool {
        !self.is_none() && !(self.start == 0 && self.end == 0)
    }

    pub const fn merge(self, other: Self) -> Self {
        if self.is_none() {
            return other;
        }
        if other.is_none() {
            return self;
        }
        let start = if self.start < other.start {
            self.start
        } else {
            other.start
        };
        let end = if self.end > other.end {
            self.end
        } else {
            other.end
        };
        Self { start, end }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub span: Span,
    pub file: String,
    pub label: Option<String>,
    pub hint: Option<String>,
    pub notes: Vec<String>,
    pub source_override: Option<String>,
}

struct Palette {
    reset: &'static str,
    bold: &'static str,
    dim: &'static str,
    red: &'static str,
    yellow: &'static str,
    blue: &'static str,
    cyan: &'static str,
    green: &'static str,
}

impl Palette {
    fn detect() -> Self {
        if env::var_os("NO_COLOR").is_some() {
            Self {
                reset: "",
                bold: "",
                dim: "",
                red: "",
                yellow: "",
                blue: "",
                cyan: "",
                green: "",
            }
        } else {
            Self {
                reset: "\x1b[0m",
                bold: "\x1b[1m",
                dim: "\x1b[2m",
                red: "\x1b[1;31m",
                yellow: "\x1b[1;33m",
                blue: "\x1b[1;34m",
                cyan: "\x1b[1;36m",
                green: "\x1b[1;32m",
            }
        }
    }
}

impl Diagnostic {
    pub fn error(
        code: &'static str,
        file: impl Into<String>,
        span: Span,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::Error,
            code,
            message: message.into(),
            span,
            file: file.into(),
            label: None,
            hint: None,
            notes: Vec::new(),
            source_override: None,
        }
    }

    pub fn file_error(code: &'static str, path: &Path, err: &io::Error) -> Self {
        let file_display = path.display().to_string();
        let friendly_reason = match err.kind() {
            io::ErrorKind::NotFound => "file does not exist on disk".to_string(),
            io::ErrorKind::PermissionDenied => "permission denied while opening file".to_string(),
            io::ErrorKind::InvalidData => "file contains invalid UTF-8 data".to_string(),
            _ => format!("I/O error ({})", err.kind()),
        };

        let mut diag = Self::error(
            code,
            &file_display,
            Span::NONE,
            format!("cannot read `{}`: {}", file_display, friendly_reason),
        );

        if let Ok(cwd) = env::current_dir() {
            let abs = cwd.join(path);
            diag.notes.push(format!("searched at `{}`", abs.display()));
        }

        diag
    }

    pub fn warning(
        code: &'static str,
        file: impl Into<String>,
        span: Span,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::Warning,
            code,
            message: message.into(),
            span,
            file: file.into(),
            label: None,
            hint: None,
            notes: Vec::new(),
            source_override: None,
        }
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    pub fn with_source(mut self, src: impl Into<String>) -> Self {
        self.source_override = Some(src.into());
        self
    }

    pub fn render(&self, fallback_source: &str) -> String {
        let p = Palette::detect();
        let (sev_color, sev_label) = match self.severity {
            Severity::Error => (p.red, "error"),
            Severity::Warning => (p.yellow, "warning"),
            Severity::Note => (p.cyan, "note"),
        };

        let active_source = self.source_override.as_deref().unwrap_or(fallback_source);

        let mut out = format!(
            "{}{}[{}]{}: {}{}{}{}",
            sev_color, sev_label, self.code, p.reset, p.bold, self.message, p.reset, ""
        );

        let has_valid_span = !active_source.is_empty() && !self.span.is_none();

        if has_valid_span {
            let lines: Vec<&str> = active_source.lines().collect();
            let (line_idx, col_idx, line_text) = locate_line(active_source, self.span.start);
            let line_no = line_idx + 1;
            let col_no = col_idx + 1;

            let max_line_no = (line_no + 1).min(lines.len().max(1));
            let gutter_width = max_line_no.to_string().len().max(2);
            let empty_gutter = " ".repeat(gutter_width);

            out.push_str(&format!(
                "\n  {}╭─▸{} {}:{}:{}",
                p.blue, p.reset, self.file, line_no, col_no
            ));
            out.push_str(&format!("\n{} {} │{}", p.blue, empty_gutter, p.reset));

            // Optional previous context line
            if line_idx > 0 {
                if let Some(prev_line) = lines.get(line_idx - 1) {
                    if !prev_line.trim().is_empty() {
                        out.push_str(&format!(
                            "\n{}{:>width$} │{} {}{}{}",
                            p.blue,
                            line_no - 1,
                            p.reset,
                            p.dim,
                            prev_line.trim_end_matches('\r'),
                            p.reset,
                            width = gutter_width
                        ));
                    }
                }
            }

            // Primary offending line
            out.push_str(&format!(
                "\n{}{:>width$} │{} {}",
                p.blue,
                line_no,
                p.reset,
                line_text,
                width = gutter_width
            ));

            // Caret underline + inline label
            let max_rem = line_text.len().saturating_sub(col_idx).max(1);
            let raw_len = self.span.end.saturating_sub(self.span.start).max(1);
            let caret_len = raw_len.min(max_rem);
            let pad = " ".repeat(col_idx);
            let carets = "^".repeat(caret_len);
            let inline_label = self.label.as_deref().unwrap_or(&self.message);

            out.push_str(&format!(
                "\n{} {} │{} {}{}{}{} {}{}{}",
                p.blue,
                empty_gutter,
                p.reset,
                pad,
                sev_color,
                carets,
                p.reset,
                sev_color,
                inline_label,
                p.reset
            ));

            // Optional next context line
            if let Some(next_line) = lines.get(line_idx + 1) {
                if !next_line.trim().is_empty() {
                    out.push_str(&format!(
                        "\n{}{:>width$} │{} {}{}{}",
                        p.blue,
                        line_no + 1,
                        p.reset,
                        p.dim,
                        next_line.trim_end_matches('\r'),
                        p.reset,
                        width = gutter_width
                    ));
                }
            }

            if self.notes.is_empty() && self.hint.is_none() {
                out.push_str(&format!("\n{} {} ╰───{}", p.blue, empty_gutter, p.reset));
            } else {
                out.push_str(&format!("\n{} {} │{}", p.blue, empty_gutter, p.reset));
                for note in &self.notes {
                    out.push_str(&format!(
                        "\n{} {} = {}note{}: {}",
                        p.blue, empty_gutter, p.cyan, p.reset, note
                    ));
                }
                if let Some(hint) = &self.hint {
                    out.push_str(&format!(
                        "\n{} {} ╰─▸ {}help{}: {}",
                        p.blue, empty_gutter, p.green, p.reset, hint
                    ));
                }
            }
        } else {
            // Spanless / File / Project diagnostic (no fake `:1:1` empty snippet)
            if !self.file.is_empty() {
                out.push_str(&format!(
                    "\n  {}╭─▸{} target: `{}`",
                    p.blue, p.reset, self.file
                ));
            }
            for note in &self.notes {
                out.push_str(&format!(
                    "\n  {}│{}  {}note{}: {}",
                    p.blue, p.reset, p.cyan, p.reset, note
                ));
            }
            if let Some(hint) = &self.hint {
                out.push_str(&format!(
                    "\n  {}╰─▸{} {}help{}: {}",
                    p.blue, p.reset, p.green, p.reset, hint
                ));
            }
        }

        out
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.render(""))
    }
}

pub fn locate_line(source: &str, byte_offset: usize) -> (usize, usize, &str) {
    let clamped = byte_offset.min(source.len());
    let mut line_start = 0;
    let mut line_idx = 0;
    for (idx, ch) in source.char_indices() {
        if idx >= clamped {
            break;
        }
        if ch == '\n' {
            line_idx += 1;
            line_start = idx + 1;
        }
    }
    let line_end = source[line_start..]
        .find('\n')
        .map(|i| line_start + i)
        .unwrap_or(source.len());
    let line_text = source[line_start..line_end].trim_end_matches('\r');
    let col_idx = clamped.saturating_sub(line_start);
    (line_idx, col_idx, line_text)
}

/// Computes Levenshtein edit distance to power "did you mean `...`?" hints.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0; b_chars.len() + 1];

    for (i, &ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        prev.copy_from_slice(&curr);
    }
    prev[b_chars.len()]
}

pub fn suggest_closest<'a>(
    query: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let mut best: Option<(&'a str, usize)> = None;
    for cand in candidates {
        let dist = edit_distance(query, cand);
        let max_allowed = (query.len().max(cand.len()) / 2).max(2);
        if dist <= max_allowed {
            if best.is_none() || dist < best.unwrap().1 {
                best = Some((cand, dist));
            }
        }
    }
    best.map(|(s, _)| s)
}
