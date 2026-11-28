use crate::diag::Span;

/// A documentation comment extracted from `.klx` source.
///
/// Supported syntaxes (must start a line, ignoring indentation):
/// - `/// text`      outer line doc (consecutive lines are merged)
/// - `//! text`      inner/module doc (documents the whole file)
/// - `/** text */`   outer block doc (leading ` * ` on each line is stripped)
///
/// `////` (4+ slashes), `/***` and `/**/` are ordinary comments, like in Rust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocComment {
    pub text: String,
    pub span: Span,
    pub inner: bool,
    pub line_style: bool,
}

/// Scans `.klx` source for doc comments, skipping string literals and raw ```tex blocks.
pub fn extract_doc_comments(src: &str) -> Vec<DocComment> {
    let b = src.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    let mut out: Vec<DocComment> = Vec::new();
    let mut at_line_start = true;

    while i < n {
        let c = b[i];
        if c == b'\n' {
            at_line_start = true;
            i += 1;
            continue;
        }
        if c == b' ' || c == b'\t' || c == b'\r' {
            i += 1;
            continue;
        }

        // String literal
        if c == b'"' {
            at_line_start = false;
            i += 1;
            while i < n && b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }

        // Raw ```tex ... ``` block
        if c == b'`' && src[i..].starts_with("```") {
            at_line_start = false;
            i += 3;
            match src[i..].find("```") {
                Some(rel) => i += rel + 3,
                None => i = n,
            }
            continue;
        }

        // Line comments: `///` (outer), `//!` (inner), `//`/`////` (plain)
        if c == b'/' && i + 1 < n && b[i + 1] == b'/' {
            let is_outer = i + 2 < n && b[i + 2] == b'/' && !(i + 3 < n && b[i + 3] == b'/');
            let is_inner = i + 2 < n && b[i + 2] == b'!';
            let eol = src[i..].find('\n').map(|r| i + r).unwrap_or(n);
            if at_line_start && (is_outer || is_inner) {
                let raw = src[i + 3..eol].trim_end_matches('\r');
                let line = raw.strip_prefix(' ').unwrap_or(raw);

                let mut merged = false;
                if let Some(last) = out.last_mut() {
                    let gap = &src[last.span.end..i];
                    if last.line_style
                        && last.inner == is_inner
                        && gap.trim().is_empty()
                        && gap.matches('\n').count() == 1
                    {
                        last.text.push('\n');
                        last.text.push_str(line);
                        last.span = Span::new(last.span.start, eol);
                        merged = true;
                    }
                }
                if !merged {
                    out.push(DocComment {
                        text: line.to_string(),
                        span: Span::new(i, eol),
                        inner: is_inner,
                        line_style: true,
                    });
                }
            }
            at_line_start = false;
            i = eol;
            continue;
        }

        // Block comments (nestable): `/** ... */` is a doc comment at line start
        if c == b'/' && i + 1 < n && b[i + 1] == b'*' {
            let is_doc = at_line_start
                && i + 2 < n
                && b[i + 2] == b'*'
                && !(i + 3 < n && (b[i + 3] == b'/' || b[i + 3] == b'*'));
            let start = i;
            i += 2;
            let mut depth = 1usize;
            while i + 1 < n && depth > 0 {
                if b[i] == b'/' && b[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if b[i] == b'*' && b[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            at_line_start = false;
            if depth > 0 {
                i = n;
                continue;
            }
            if is_doc {
                let inner_src = &src[start + 3..i - 2];
                let cleaned: Vec<String> = inner_src
                    .lines()
                    .map(|l| {
                        let t = l.trim_start();
                        let t = t.strip_prefix('*').unwrap_or(t);
                        let t = t.strip_prefix(' ').unwrap_or(t);
                        t.trim_end().to_string()
                    })
                    .collect();
                out.push(DocComment {
                    text: cleaned.join("\n").trim().to_string(),
                    span: Span::new(start, i),
                    inner: false,
                    line_style: false,
                });
            }
            continue;
        }

        at_line_start = false;
        i += 1;
    }

    out
}
