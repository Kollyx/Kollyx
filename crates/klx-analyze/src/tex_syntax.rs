use klx_syntax::{Diagnostic, Span};

/// Compile-time syntax verifier for LaTeX and Mathematical formulas (`.tex`, `.md`, and `prelude` blocks).
///
/// Checks:
/// - `E0410`: Unbalanced braces `{` or `}`
/// - `E0411`: Mismatched or unclosed `\begin{env}` / `\end{env}` blocks
/// - `E0412`: Unclosed math delimiters (`$`, `$$`, `\(`, `\[`)
/// - `E0413`: Unmatched `\left` / `\right` scalable delimiters
/// - `E0414`: Malformed LaTeX macro arity (e.g. `\frac`, `\binom`, `\newcommand`, `\DeclareMathOperator`, `\textcolor`)
/// - `E0415`: Unterminated block comment (`/* ... */`, `<!-- ... -->`, `\begin{comment}...\end{comment}`)
pub fn check_latex_syntax(content: &str, file_name: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let stripped = blank_out_comments_and_verbatim(content, file_name, &mut diagnostics);

    check_balanced_braces(&stripped, content, file_name, &mut diagnostics);
    check_environments(&stripped, content, file_name, &mut diagnostics);
    check_math_delimiters(&stripped, content, file_name, &mut diagnostics);
    check_left_right_delimiters(&stripped, content, file_name, &mut diagnostics);
    check_macro_arities(&stripped, content, file_name, &mut diagnostics);

    diagnostics
}

/// Blanks out all line comments (`% ...`, `// ...` outside URLs) and block comments
/// (`/* ... */` nested, `<!-- ... -->`, `\begin{comment}...\end{comment}`, `\iffalse...\fi`)
/// with spaces of the exact same byte length so all `Span` offsets remain 100% preserved.
pub fn blank_out_comments_preserving_spans(content: &str) -> String {
    let mut dummy = Vec::new();
    blank_out_comments_and_verbatim(content, "", &mut dummy)
}

fn blank_range_preserving_newlines(bytes: &mut [u8], start: usize, end: usize) {
    for b in &mut bytes[start..end] {
        if *b != b'\n' && *b != b'\r' {
            *b = b' ';
        }
    }
}

/// Replaces line/block comments and `\begin{verbatim}...\end{verbatim}` bodies with spaces
/// of the exact same byte length so all byte offsets (`Span`) remain 100% identical to `content`.
fn blank_out_comments_and_verbatim(
    content: &str,
    file_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> String {
    let mut bytes = content.as_bytes().to_vec();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // 1. Line comments starting with unescaped `%`
        if bytes[i] == b'%' && !is_escaped(&bytes, i) {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            blank_range_preserving_newlines(&mut bytes, start, i);
            continue;
        }

        // 2. Line comments starting with `//` (excluding URL schemes like `https://` or LaTeX `\\`)
        if i + 1 < len
            && bytes[i] == b'/'
            && bytes[i + 1] == b'/'
            && (i == 0 || (bytes[i - 1] != b':' && bytes[i - 1] != b'\\'))
        {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            blank_range_preserving_newlines(&mut bytes, start, i);
            continue;
        }

        // 3. Nested C/Rust-style block comments `/* ... /* nested */ ... */`
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            let mut depth = 1usize;
            while i + 1 < len && depth > 0 {
                if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if depth > 0 {
                if !file_name.is_empty() {
                    diagnostics.push(
                        Diagnostic::error(
                            "E0415",
                            file_name,
                            Span::new(start, start + 2),
                            "unclosed block comment `/* ... */`",
                        )
                        .with_label("block comment opened here is never closed")
                        .with_hint("close the block comment with `*/`")
                        .with_source(content.to_string()),
                    );
                }
                blank_range_preserving_newlines(&mut bytes, start, len);
                break;
            }
            blank_range_preserving_newlines(&mut bytes, start, i);
            continue;
        }

        // 4. HTML/Markdown block comments `<!-- ... -->`
        if i + 3 < len && &bytes[i..i + 4] == b"<!--" {
            let start = i;
            i += 4;
            if let Some(rel_end) = content[i..].find("-->") {
                i += rel_end + 3;
                blank_range_preserving_newlines(&mut bytes, start, i);
                continue;
            } else {
                if !file_name.is_empty() {
                    diagnostics.push(
                        Diagnostic::error(
                            "E0415",
                            file_name,
                            Span::new(start, start + 4),
                            "unclosed block comment `<!-- ... -->`",
                        )
                        .with_label("HTML/Markdown block comment opened here is never closed")
                        .with_hint("close the block comment with `-->`")
                        .with_source(content.to_string()),
                    );
                }
                blank_range_preserving_newlines(&mut bytes, start, len);
                break;
            }
        }

        // 5. LaTeX `\begin{comment} ... \end{comment}` and `\iffalse ... \fi` block comments, plus verbatim blocks
        if bytes[i] == b'\\' {
            if content[i..].starts_with("\\begin{comment}") {
                let start = i;
                let body_start = i + "\\begin{comment}".len();
                if let Some(rel_end) = content[body_start..].find("\\end{comment}") {
                    let end = body_start + rel_end + "\\end{comment}".len();
                    blank_range_preserving_newlines(&mut bytes, start, end);
                    i = end;
                    continue;
                } else {
                    if !file_name.is_empty() {
                        diagnostics.push(
                            Diagnostic::error(
                                "E0415",
                                file_name,
                                Span::new(start, body_start),
                                "unclosed `\\begin{comment}` block comment (missing `\\end{comment}`)",
                            )
                            .with_label("comment environment opened here is never closed")
                            .with_hint("add `\\end{comment}` to close the block comment")
                            .with_source(content.to_string()),
                        );
                    }
                    blank_range_preserving_newlines(&mut bytes, start, len);
                    break;
                }
            }

            if content[i..].starts_with("\\iffalse")
                && !content[i + "\\iffalse".len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
            {
                let start = i;
                let body_start = i + "\\iffalse".len();
                if let Some(rel_end) = content[body_start..].find("\\fi") {
                    let end = body_start + rel_end + "\\fi".len();
                    blank_range_preserving_newlines(&mut bytes, start, end);
                    i = end;
                    continue;
                }
            }

            for env in ["verbatim", "lstlisting", "minted"] {
                let b_tag = format!("\\begin{{{}}}", env);
                let e_tag = format!("\\end{{{}}}", env);
                if content[i..].starts_with(&b_tag) {
                    let body_start = i + b_tag.len();
                    if let Some(rel_end) = content[body_start..].find(&e_tag) {
                        blank_range_preserving_newlines(
                            &mut bytes,
                            body_start,
                            body_start + rel_end,
                        );
                        i = body_start + rel_end + e_tag.len();
                        break;
                    }
                }
            }
        }

        i += 1;
    }

    String::from_utf8(bytes).unwrap_or_else(|_| content.to_string())
}

fn is_escaped(bytes: &[u8], idx: usize) -> bool {
    let mut bs = 0usize;
    let mut j = idx;
    while j > 0 && bytes[j - 1] == b'\\' {
        bs += 1;
        j -= 1;
    }
    bs % 2 == 1
}

fn check_balanced_braces(
    stripped: &str,
    original: &str,
    file_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let bytes = stripped.as_bytes();
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            // Skip escaped character like \{ or \}
            i += 2;
            continue;
        }
        if bytes[i] == b'{' {
            stack.push(i);
        } else if bytes[i] == b'}' {
            if stack.pop().is_none() {
                diagnostics.push(
                    Diagnostic::error(
                        "E0410",
                        file_name,
                        Span::new(i, i + 1),
                        "unexpected closing brace `}` with no matching opening `{`",
                    )
                    .with_label("unmatched closing `}`")
                    .with_hint("remove this extra `}` or escape it as `\\}`")
                    .with_source(original.to_string()),
                );
            }
        }
        i += 1;
    }

    for unclosed_pos in stack {
        diagnostics.push(
            Diagnostic::error(
                "E0410",
                file_name,
                Span::new(unclosed_pos, unclosed_pos + 1),
                "unclosed opening brace `{` (missing matching `}`)",
            )
            .with_label("this `{` is never closed")
            .with_hint("add a matching closing `}` or escape a literal brace as `\\{`")
            .with_source(original.to_string()),
        );
    }
}

fn check_environments(
    stripped: &str,
    original: &str,
    file_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut stack: Vec<(String, Span)> = Vec::new();
    let bytes = stripped.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            let rest = &stripped[i..];
            if rest.starts_with("\\begin{") {
                let name_start = i + 7;
                if let Some(rel_close) = stripped[name_start..].find('}') {
                    let env_name = stripped[name_start..name_start + rel_close]
                        .trim()
                        .to_string();
                    let span = Span::new(i, name_start + rel_close + 1);
                    stack.push((env_name, span));
                    i = name_start + rel_close + 1;
                    continue;
                }
            } else if rest.starts_with("\\end{") {
                let name_start = i + 5;
                if let Some(rel_close) = stripped[name_start..].find('}') {
                    let close_name = stripped[name_start..name_start + rel_close].trim();
                    let close_span = Span::new(i, name_start + rel_close + 1);
                    match stack.pop() {
                        Some((open_name, _open_span)) if open_name == close_name => {}
                        Some((open_name, _open_span)) => {
                            diagnostics.push(
                                Diagnostic::error(
                                    "E0411",
                                    file_name,
                                    close_span,
                                    format!(
                                        "mismatched LaTeX environment: opened `\\begin{{{}}}`, but closed with `\\end{{{}}}`",
                                        open_name, close_name
                                    ),
                                )
                                .with_label(format!("expected `\\end{{{}}}` here", open_name))
                                .with_hint(format!(
                                    "change `\\end{{{}}}` to `\\end{{{}}}` or close `{}` first",
                                    close_name, open_name, open_name
                                ))
                                .with_source(original.to_string()),
                            );
                        }
                        None => {
                            diagnostics.push(
                                Diagnostic::error(
                                    "E0411",
                                    file_name,
                                    close_span,
                                    format!(
                                        "unexpected `\\end{{{}}}` without a matching `\\begin{{{}}}`",
                                        close_name, close_name
                                    ),
                                )
                                .with_label("unmatched `\\end{...}`")
                                .with_source(original.to_string()),
                            );
                        }
                    }
                    i = name_start + rel_close + 1;
                    continue;
                }
            }
        }
        i += 1;
    }

    for (open_name, open_span) in stack {
        diagnostics.push(
            Diagnostic::error(
                "E0411",
                file_name,
                open_span,
                format!(
                    "unclosed LaTeX environment `\\begin{{{}}}` (missing `\\end{{{}}}`)",
                    open_name, open_name
                ),
            )
            .with_label(format!(
                "`\\begin{{{}}}` opened here is never closed",
                open_name
            ))
            .with_hint(format!(
                "add `\\end{{{}}}` to close this environment",
                open_name
            ))
            .with_source(original.to_string()),
        );
    }
}

fn check_math_delimiters(
    stripped: &str,
    original: &str,
    file_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let bytes = stripped.as_bytes();
    let mut i = 0;
    let mut open_inline_dollar: Option<usize> = None;
    let mut open_display_dollar: Option<usize> = None;
    let mut open_inline_paren: Option<usize> = None;
    let mut open_display_bracket: Option<usize> = None;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            if i + 1 < bytes.len() {
                match bytes[i + 1] {
                    b'(' => {
                        if open_inline_paren.is_none() {
                            open_inline_paren = Some(i);
                        }
                        i += 2;
                        continue;
                    }
                    b')' => {
                        if open_inline_paren.take().is_none() {
                            diagnostics.push(
                                Diagnostic::error(
                                    "E0412",
                                    file_name,
                                    Span::new(i, i + 2),
                                    "unmatched closing inline math delimiter `\\)`",
                                )
                                .with_label("no matching `\\(` before this")
                                .with_source(original.to_string()),
                            );
                        }
                        i += 2;
                        continue;
                    }
                    b'[' => {
                        // Make sure this is `\[` display math, not `\item[...]` or `\\[4pt]`
                        let is_linebreak_arg = i > 0 && bytes[i - 1] == b'\\';
                        if !is_linebreak_arg && open_display_bracket.is_none() {
                            open_display_bracket = Some(i);
                        }
                        i += 2;
                        continue;
                    }
                    b']' => {
                        if open_display_bracket.take().is_none() {
                            diagnostics.push(
                                Diagnostic::error(
                                    "E0412",
                                    file_name,
                                    Span::new(i, i + 2),
                                    "unmatched closing display math delimiter `\\]`",
                                )
                                .with_label("no matching `\\[` before this")
                                .with_source(original.to_string()),
                            );
                        }
                        i += 2;
                        continue;
                    }
                    _ => {
                        i += 2;
                        continue;
                    }
                }
            }
        }

        if bytes[i] == b'$' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'$' {
                if open_display_dollar.take().is_none() {
                    open_display_dollar = Some(i);
                }
                i += 2;
                continue;
            } else {
                if open_inline_dollar.take().is_none() {
                    open_inline_dollar = Some(i);
                }
                i += 1;
                continue;
            }
        }

        i += 1;
    }

    if let Some(pos) = open_inline_dollar {
        diagnostics.push(
            Diagnostic::error(
                "E0412",
                file_name,
                Span::new(pos, pos + 1),
                "unclosed inline math mode `$` (missing closing `$`)",
            )
            .with_label("inline math mode `$` opened here is never closed")
            .with_hint("add a closing `$` at the end of the mathematical formula")
            .with_source(original.to_string()),
        );
    }
    if let Some(pos) = open_display_dollar {
        diagnostics.push(
            Diagnostic::error(
                "E0412",
                file_name,
                Span::new(pos, pos + 2),
                "unclosed display math mode `$$` (missing closing `$$`)",
            )
            .with_label("display math `$$` opened here is never closed")
            .with_source(original.to_string()),
        );
    }
    if let Some(pos) = open_inline_paren {
        diagnostics.push(
            Diagnostic::error(
                "E0412",
                file_name,
                Span::new(pos, pos + 2),
                "unclosed inline math mode `\\(` (missing closing `\\)`)",
            )
            .with_label("`\\(` opened here is never closed")
            .with_hint("close the formula with `\\)`")
            .with_source(original.to_string()),
        );
    }
    if let Some(pos) = open_display_bracket {
        diagnostics.push(
            Diagnostic::error(
                "E0412",
                file_name,
                Span::new(pos, pos + 2),
                "unclosed display math mode `\\[` (missing closing `\\]`)",
            )
            .with_label("`\\[` opened here is never closed")
            .with_hint("close the display formula with `\\]`")
            .with_source(original.to_string()),
        );
    }
}

fn check_left_right_delimiters(
    stripped: &str,
    original: &str,
    file_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut stack: Vec<Span> = Vec::new();
    let bytes = stripped.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            let rest = &stripped[i..];
            if is_cmd_token(rest, "\\left")
                && !rest.starts_with("\\leftarrow")
                && !rest.starts_with("\\leftrightarrow")
            {
                stack.push(Span::new(i, i + 5));
                i += 5;
                continue;
            }
            if is_cmd_token(rest, "\\right")
                && !rest.starts_with("\\rightarrow")
                && !rest.starts_with("\\rightharpoonup")
            {
                if stack.pop().is_none() {
                    diagnostics.push(
                        Diagnostic::error(
                            "E0413",
                            file_name,
                            Span::new(i, i + 6),
                            "`\\right` delimiter has no matching `\\left`",
                        )
                        .with_label("unmatched `\\right`")
                        .with_hint("pair every `\\right` with a preceding `\\left` (e.g. `\\left( ... \\right)`)")
                        .with_source(original.to_string()),
                    );
                }
                i += 6;
                continue;
            }
        }
        i += 1;
    }

    for open_span in stack {
        diagnostics.push(
            Diagnostic::error(
                "E0413",
                file_name,
                open_span,
                "`\\left` delimiter is missing a matching `\\right`",
            )
            .with_label("unclosed `\\left` delimiter")
            .with_hint("close with `\\right)` / `\\right]` / `\\right.`")
            .with_source(original.to_string()),
        );
    }
}

fn check_macro_arities(
    stripped: &str,
    original: &str,
    file_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    // Commands requiring exactly 2 braced arguments {arg1}{arg2} (with optional [opt] before or between)
    let binary_cmds: &[(&str, &str)] = &[
        (
            "\\frac",
            "`\\frac{numerator}{denominator}` requires 2 braced arguments",
        ),
        (
            "\\dfrac",
            "`\\dfrac{numerator}{denominator}` requires 2 braced arguments",
        ),
        (
            "\\tfrac",
            "`\\tfrac{numerator}{denominator}` requires 2 braced arguments",
        ),
        ("\\binom", "`\\binom{n}{k}` requires 2 braced arguments"),
        (
            "\\newcommand",
            "`\\newcommand{\\name}{body}` requires 2 braced arguments",
        ),
        (
            "\\renewcommand",
            "`\\renewcommand{\\name}{body}` requires 2 braced arguments",
        ),
        (
            "\\DeclareMathOperator",
            "`\\DeclareMathOperator{\\op}{text}` requires 2 braced arguments",
        ),
        (
            "\\textcolor",
            "`\\textcolor{color}{text}` requires 2 braced arguments",
        ),
        ("\\href", "`\\href{url}{text}` requires 2 braced arguments"),
        ("\\SI", "`\\SI{value}{unit}` requires 2 braced arguments"),
        ("\\qty", "`\\qty{value}{unit}` requires 2 braced arguments"),
    ];

    let bytes = stripped.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            let rest = &stripped[i..];
            for &(cmd, usage_msg) in binary_cmds {
                if is_cmd_token(rest, cmd) {
                    let cmd_span = Span::new(i, i + cmd.len());
                    let mut cur = rest[cmd.len()..]
                        .trim_start()
                        .trim_start_matches('*')
                        .trim_start();
                    // Skip optional [opt]
                    if cur.starts_with('[') {
                        if let Some(c) = cur.find(']') {
                            cur = cur[c + 1..].trim_start();
                        }
                    }
                    let Some(after_arg1) = consume_balanced_braces(cur) else {
                        diagnostics.push(
                            Diagnostic::error(
                                "E0414",
                                file_name,
                                cmd_span,
                                format!("malformed `{}` call: {}", cmd, usage_msg),
                            )
                            .with_label("missing first `{...}` argument")
                            .with_hint(format!("syntax: {}", usage_msg))
                            .with_source(original.to_string()),
                        );
                        break;
                    };
                    let mut cur2 = after_arg1.trim_start();
                    // \newcommand{\foo}[1]{...} can have [arity] between arg1 and arg2
                    if cur2.starts_with('[') {
                        if let Some(c) = cur2.find(']') {
                            cur2 = cur2[c + 1..].trim_start();
                        }
                    }
                    if consume_balanced_braces(cur2).is_none() {
                        diagnostics.push(
                            Diagnostic::error(
                                "E0414",
                                file_name,
                                cmd_span,
                                format!(
                                    "malformed `{}` call: missing second `{{...}}` argument",
                                    cmd
                                ),
                            )
                            .with_label("missing second `{...}` argument")
                            .with_hint(format!("syntax: {}", usage_msg))
                            .with_source(original.to_string()),
                        );
                    }
                    break;
                }
            }
        }
        i += 1;
    }
}

fn is_cmd_token(rest: &str, cmd: &str) -> bool {
    if let Some(after) = rest.strip_prefix(cmd) {
        after.is_empty() || !after.as_bytes()[0].is_ascii_alphabetic()
    } else {
        false
    }
}

fn consume_balanced_braces(s: &str) -> Option<&str> {
    if !s.starts_with('{') {
        return None;
    }
    let mut depth = 0usize;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'{' {
            depth += 1;
        } else if bytes[i] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(&s[i + 1..]);
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_compile_time_latex_and_math_syntax_errors() {
        let bad_tex = r#"
\begin{theorem}
We have $\left( \frac{1} + x $ and \end{lemma}
"#;
        let diags = check_latex_syntax(bad_tex, "bad.tex");
        let codes: Vec<&str> = diags.iter().map(|d| d.code).collect();
        assert!(codes.contains(&"E0411")); // mismatched \begin{theorem} vs \end{lemma}
        assert!(codes.contains(&"E0413")); // \left( without \right
        assert!(codes.contains(&"E0414")); // \frac{1} missing second braced argument
    }

    #[test]
    fn ignores_syntax_inside_line_and_block_comments_and_detects_unclosed_blocks() {
        let commented_tex = r#"
% Standard LaTeX line comment with unbalanced { and $
// C-style line comment with unbalanced { and \begin{theorem}
We visit \url{https://github.com/leanprover-community/mathlib4}.
/* Outer block comment
   \begin{theorem} unclosed $ \frac{1} {
   /* Nested block comment $$$ {{{ */
*/
<!-- Markdown block comment with broken \frac{1} and $ -->
\begin{comment}
  Draft block with unclosed { and $\left(
\end{comment}
\iffalse
  Disabled TeX block with unclosed { and $
\fi
"#;
        let diags = check_latex_syntax(commented_tex, "clean_comments.tex");
        assert!(diags.is_empty(), "expected 0 errors, got: {:?}", diags);

        let unclosed_block = "Valid text /* unclosed block comment";
        let err_diags = check_latex_syntax(unclosed_block, "unclosed.tex");
        assert_eq!(err_diags.len(), 1);
        assert_eq!(err_diags[0].code, "E0415");
    }
}
