use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use klx_eval::{BuildPlan, TargetIr};
use klx_syntax::{Diagnostic, Program, Span, Stmt};

#[derive(Debug, Clone)]
pub struct FormatFileResult {
    pub path: PathBuf,
    pub display_path: String,
    pub kind: &'static str, // "klx", "tex", "bib"
    pub changed: bool,
    pub original_lines: usize,
    pub formatted_lines: usize,
}

#[derive(Debug, Clone, Default)]
pub struct FormatProjectReport {
    pub files: Vec<FormatFileResult>,
}

impl FormatProjectReport {
    pub fn changed_count(&self) -> usize {
        self.files.iter().filter(|f| f.changed).count()
    }
}

/// Runs the canonical formatter across the entire Kollyx project:
/// 1. Main `.klx` file and all imported `.klx` modules
/// 2. All `.tex` manuscript and exam bank files referenced by targets
/// 3. All `.bib` bibliography files in the workspace / `generated/` directory
pub fn run_project_formatter(
    main_klx_path: &Path,
    program: &Program,
    plan: &BuildPlan,
    base_dir: &Path,
    check_only: bool,
) -> Result<FormatProjectReport, Diagnostic> {
    let mut report = FormatProjectReport::default();
    let mut visited = BTreeSet::new();

    // 1. Format main `.klx` file
    format_single_file(main_klx_path, "klx", check_only, &mut visited, &mut report)?;

    // 2. Format any imported `.klx` files
    for stmt in &program.statements {
        if let Stmt::Import(imp) = stmt {
            let imp_path = resolve_workspace_path(base_dir, &imp.path);
            if imp_path.exists() {
                format_single_file(&imp_path, "klx", check_only, &mut visited, &mut report)?;
            }
        }
    }

    // 3. Format all `.tex` inputs and exam banks referenced in the build plan
    for target in &plan.targets {
        match target {
            TargetIr::Paper(paper) => {
                for input_rel in &paper.inputs {
                    if input_rel.ends_with(".tex") {
                        let p = resolve_workspace_path(base_dir, input_rel);
                        if p.exists() {
                            format_single_file(&p, "tex", check_only, &mut visited, &mut report)?;
                        }
                    }
                }
            }
            TargetIr::Exam(exam) => {
                if exam.bank.ends_with(".tex") {
                    let p = resolve_workspace_path(base_dir, &exam.bank);
                    if p.exists() {
                        format_single_file(&p, "tex", check_only, &mut visited, &mut report)?;
                    }
                }
            }
            _ => {}
        }
    }

    // 4. Format all `.bib` files referenced by `sources` `!bib(...)` or present in `generated/`
    let mut bib_paths = Vec::new();
    for (block_name, entries) in &plan.source_blocks {
        let default_bib = format!("generated/{}.bib", block_name);
        for spec in entries {
            if let Some(opt_custom) = &spec.emit_bib {
                let rel = opt_custom.as_deref().unwrap_or(&default_bib);
                bib_paths.push(resolve_workspace_path(base_dir, rel));
            }
        }
    }
    for bp in bib_paths {
        if bp.exists() {
            format_single_file(&bp, "bib", check_only, &mut visited, &mut report)?;
        }
    }

    Ok(report)
}

pub fn format_standalone_file(
    path: &Path,
    check_only: bool,
) -> Result<FormatFileResult, Diagnostic> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let kind = match ext.as_str() {
        "klx" => "klx",
        "tex" => "tex",
        "bib" => "bib",
        _ => {
            return Err(Diagnostic::error(
                "E0800",
                path.to_string_lossy(),
                Span::NONE,
                format!("unsupported file extension `.{}` for `kollyx fmt` (expected `.klx`, `.tex`, or `.bib`)", ext),
            ))
        }
    };
    let mut visited = BTreeSet::new();
    let mut report = FormatProjectReport::default();
    format_single_file(path, kind, check_only, &mut visited, &mut report)?;
    Ok(report.files.remove(0))
}

fn resolve_workspace_path(base_dir: &Path, rel: &str) -> PathBuf {
    let candidate = base_dir.join(rel);
    if candidate.exists() {
        return candidate;
    }
    let cwd_cand = Path::new(".").join(rel);
    if cwd_cand.exists() {
        return cwd_cand;
    }
    candidate
}

fn format_single_file(
    path: &Path,
    kind: &'static str,
    check_only: bool,
    visited: &mut BTreeSet<PathBuf>,
    report: &mut FormatProjectReport,
) -> Result<(), Diagnostic> {
    let canonical_key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical_key) {
        return Ok(());
    }

    let raw = fs::read_to_string(path).map_err(|e| Diagnostic::file_error("E0801", path, &e))?;
    let normalized_orig = raw.replace("\r\n", "\n");
    let formatted = match kind {
        "klx" => format_klx_source(&normalized_orig),
        "tex" => format_tex_source(&normalized_orig),
        "bib" => format_bib_source(&normalized_orig),
        _ => normalized_orig.clone(),
    };

    let changed = formatted != normalized_orig;
    if changed && !check_only {
        fs::write(path, formatted.as_bytes())
            .map_err(|e| Diagnostic::file_error("E0802", path, &e))?;
    }

    report.files.push(FormatFileResult {
        path: path.to_path_buf(),
        display_path: path.to_string_lossy().replace('\\', "/"),
        kind,
        changed,
        original_lines: normalized_orig.lines().count(),
        formatted_lines: formatted.lines().count(),
    });

    Ok(())
}

// ============================================================================
// 1. Canonical `.klx` Formatter (4-space indentation + `sources` alignment)
// ============================================================================

pub fn format_klx_source(src: &str) -> String {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = String::with_capacity(src.len() + 128);
    let mut indent_level = 0usize;
    let mut i = 0usize;
    let mut prev_blank = true;

    while i < lines.len() {
        let trimmed = lines[i].trim();

        // Collapse multiple consecutive blank lines into at most one blank line
        if trimmed.is_empty() {
            if !prev_blank {
                out.push('\n');
                prev_blank = true;
            }
            i += 1;
            continue;
        }

        // Preserve multi-line block comments `/* ... */` or `<!-- ... -->` with current indentation
        if trimmed.starts_with("/*") {
            let pad = "    ".repeat(indent_level);
            let mut depth = 0i32;
            while i < lines.len() {
                let b_line = lines[i].trim();
                out.push_str(&pad);
                if b_line.starts_with('*') {
                    out.push(' ');
                }
                out.push_str(b_line);
                out.push('\n');
                depth += b_line.matches("/*").count() as i32;
                depth -= b_line.matches("*/").count() as i32;
                i += 1;
                if depth <= 0 {
                    break;
                }
            }
            prev_blank = false;
            continue;
        }

        // Handle raw ```tex ... ``` prelude blocks without mangling inner lines
        if trimmed.contains("```") {
            // Brackets outside the raw TeX (`) ```tex` of a template, `statement: ```tex`,
            // a closing "```);") still drive indentation; the TeX itself never does.
            let head = trimmed.split("```").next().unwrap_or("");
            let (mut opens, mut closes) = count_braces_outside_strings(head);
            if head.starts_with('}') || head.starts_with(')') {
                indent_level = indent_level.saturating_sub(1);
                closes = closes.saturating_sub(1);
            }
            let ticks_count = trimmed.matches("```").count();
            if ticks_count >= 2 {
                let tail = trimmed.rsplit("```").next().unwrap_or("");
                let (o, c) = count_braces_outside_strings(tail);
                opens += o;
                closes += c;
            }
            let pad = "    ".repeat(indent_level);
            out.push_str(&pad);
            out.push_str(trimmed);
            out.push('\n');
            prev_blank = false;

            // Count ``` occurrences on this line; if odd, we entered a raw block
            i += 1;
            if ticks_count == 1 {
                let mut raw_block_lines = Vec::new();
                while i < lines.len() {
                    let raw_line = lines[i];
                    if raw_line.trim().starts_with("```") {
                        break;
                    }
                    raw_block_lines.push(raw_line.trim_end());
                    i += 1;
                }
                let formatted_inner = format_tex_source(&raw_block_lines.join("\n"));
                for fl in formatted_inner.trim().lines() {
                    out.push_str(&pad);
                    out.push_str(fl.trim_end());
                    out.push('\n');
                }
                if i < lines.len() {
                    let closing = lines[i].trim();
                    let (o, c) = count_braces_outside_strings(closing.trim_start_matches('`'));
                    opens += o;
                    closes += c;
                    out.push_str(&pad);
                    out.push_str(closing);
                    out.push('\n');
                    i += 1;
                }
            }
            indent_level = (indent_level + opens).saturating_sub(closes);
            continue;
        }

        // Special canonical alignment for `sources <name> { ... }` blocks!
        if trimmed.starts_with("sources ") && trimmed.ends_with('{') {
            let pad = "    ".repeat(indent_level);
            let header = normalize_block_header(trimmed);
            out.push_str(&pad);
            out.push_str(&header);
            out.push('\n');
            i += 1;

            let mut src_lines = Vec::new();
            let mut brace_depth = 1i32;
            while i < lines.len() && brace_depth > 0 {
                let st = lines[i].trim();
                for ch in st.chars() {
                    if ch == '{' {
                        brace_depth += 1;
                    } else if ch == '}' {
                        brace_depth -= 1;
                    }
                }
                if brace_depth == 0 && st == "}" {
                    break;
                }
                src_lines.push(st);
                i += 1;
            }

            let aligned_sources = format_sources_block_entries(&src_lines, indent_level + 1);
            out.push_str(&aligned_sources);
            out.push_str(&pad);
            out.push_str("}\n");
            if i < lines.len() && lines[i].trim() == "}" {
                i += 1;
            }
            prev_blank = false;
            continue;
        }

        // Decrease indent before a line starting with `}`
        let starts_with_close = trimmed.starts_with('}') || trimmed.starts_with(')');
        if starts_with_close {
            indent_level = indent_level.saturating_sub(1);
        }

        let pad = "    ".repeat(indent_level);
        let formatted_line = normalize_klx_statement_line(trimmed);
        out.push_str(&pad);
        out.push_str(&formatted_line);
        out.push('\n');
        prev_blank = false;

        // Update indent level based on net braces outside string literals
        let (opens, closes) = count_braces_outside_strings(trimmed);
        let effective_closes = if starts_with_close {
            closes.saturating_sub(1)
        } else {
            closes
        };
        if opens > effective_closes {
            indent_level += opens - effective_closes;
        } else {
            indent_level = indent_level.saturating_sub(effective_closes - opens);
        }

        i += 1;
    }

    let mut final_str = out.trim().to_string();
    final_str.push('\n');
    final_str
}

fn format_sources_block_entries(raw_lines: &[&str], entry_indent: usize) -> String {
    // Parse logical entries (each ends with `;`) or comments
    enum SrcItem {
        Blank,
        Comment(String),
        Entry {
            key: String,
            rhs_lines: Vec<String>,
        },
    }

    let mut items = Vec::new();
    let mut idx = 0usize;
    while idx < raw_lines.len() {
        let t = raw_lines[idx].trim();
        if t.is_empty() {
            items.push(SrcItem::Blank);
            idx += 1;
            continue;
        }
        if t.starts_with("//") || t.starts_with('#') || t.starts_with('%') {
            items.push(SrcItem::Comment(t.to_string()));
            idx += 1;
            continue;
        }
        if let Some(eq_pos) = t.find('=') {
            let key = t[..eq_pos].trim().to_string();
            let first_rhs = t[eq_pos + 1..].trim().to_string();
            let mut rhs_lines = vec![first_rhs];
            while !rhs_lines.last().unwrap().ends_with(';') && idx + 1 < raw_lines.len() {
                idx += 1;
                let cont = raw_lines[idx].trim();
                if !cont.is_empty() {
                    rhs_lines.push(cont.to_string());
                }
            }
            items.push(SrcItem::Entry { key, rhs_lines });
        }
        idx += 1;
    }

    let max_key_len = items
        .iter()
        .filter_map(|item| match item {
            SrcItem::Entry { key, .. } => Some(key.len()),
            _ => None,
        })
        .max()
        .unwrap_or(0);

    let pad = "    ".repeat(entry_indent);
    let mut out = String::new();
    let mut last_was_blank = true;

    for item in items {
        match item {
            SrcItem::Blank => {
                if !last_was_blank {
                    out.push('\n');
                    last_was_blank = true;
                }
            }
            SrcItem::Comment(c) => {
                out.push_str(&pad);
                out.push_str(&c);
                out.push('\n');
                last_was_blank = false;
            }
            SrcItem::Entry { key, rhs_lines } => {
                let key_padded = format!("{:<width$}", key, width = max_key_len);
                out.push_str(&format!("{}{} = {}\n", pad, key_padded, rhs_lines[0]));
                let cont_pad = format!("{}{}   ", pad, " ".repeat(max_key_len));
                for cont in rhs_lines.iter().skip(1) {
                    out.push_str(&format!("{}{}\n", cont_pad, cont));
                }
                last_was_blank = false;
            }
        }
    }

    out
}

fn normalize_block_header(line: &str) -> String {
    if let Some(before_brace) = line.strip_suffix('{') {
        format!("{} {{", before_brace.trim_end())
    } else {
        line.to_string()
    }
}

fn normalize_klx_statement_line(trimmed: &str) -> String {
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('%') {
        return trimmed.to_string();
    }
    if trimmed.ends_with('{') && !trimmed.ends_with(" {") {
        return normalize_block_header(trimmed);
    }
    // Normalize `@var = expr;` spacing around top-level `=`
    if trimmed.starts_with('@') && !trimmed.ends_with('{') {
        if let Some(eq_idx) = trimmed.find('=') {
            if iftrimmed_is_single_eq(trimmed, eq_idx) {
                let lhs = trimmed[..eq_idx].trim();
                let rhs = trimmed[eq_idx + 1..].trim();
                return format!("{} = {}", lhs, rhs);
            }
        }
    }
    // Normalize `key: value;` spacing after `:` (only when `:` is outside string literals and not a provider URI)
    if let Some(colon_idx) = find_property_colon(trimmed) {
        let key = trimmed[..colon_idx].trim();
        let val = trimmed[colon_idx + 1..].trim();
        return format!("{}: {}", key, val);
    }
    trimmed.to_string()
}

fn iftrimmed_is_single_eq(s: &str, eq_idx: usize) -> bool {
    let bytes = s.as_bytes();
    let prev_not_bang_or_eq = eq_idx == 0 || !matches!(bytes[eq_idx - 1], b'=' | b'!' | b'.');
    let next_not_eq = eq_idx + 1 >= bytes.len() || bytes[eq_idx + 1] != b'=';
    prev_not_bang_or_eq && next_not_eq
}

fn find_property_colon(line: &str) -> Option<usize> {
    let mut in_str = false;
    let mut prev_bs = false;
    for (idx, ch) in line.char_indices() {
        if ch == '"' && !prev_bs {
            in_str = !in_str;
        }
        if !in_str && ch == ':' {
            let prefix = line[..idx].trim();
            if matches!(prefix, "arxiv" | "doi" | "isbn" | "hal" | "oeis") {
                return None;
            }
            return Some(idx);
        }
        prev_bs = ch == '\\' && !prev_bs;
    }
    None
}

fn count_braces_outside_strings(line: &str) -> (usize, usize) {
    let mut opens = 0usize;
    let mut closes = 0usize;
    let mut in_str = false;
    let mut prev_bs = false;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if !in_str && b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        if b == b'"' && !prev_bs {
            in_str = !in_str;
        } else if !in_str {
            if b == b'{' || b == b'(' {
                opens += 1;
            } else if b == b'}' || b == b')' {
                closes += 1;
            }
        }
        prev_bs = b == b'\\' && !prev_bs;
        i += 1;
    }
    (opens, closes)
}

// ============================================================================
// 2. Canonical `.tex` Formatter (Aligns `align` / `tabular` / `tikzcd` / matrices)
// ============================================================================

const ALIGNED_MATH_AND_TABLE_ENVS: &[&str] = &[
    "align",
    "align*",
    "aligned",
    "tabular",
    "array",
    "pmatrix",
    "bmatrix",
    "vmatrix",
    "Vmatrix",
    "Bmatrix",
    "cases",
    "dcases",
    "rcases",
    "tikzcd",
];

const LIST_ENVS: &[&str] = &["itemize", "enumerate", "description", "choices"];

pub fn format_tex_source(src: &str) -> String {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = String::with_capacity(src.len() + 128);
    let mut i = 0usize;
    let mut prev_blank = true;
    let mut list_depth = 0usize;

    while i < lines.len() {
        let raw_line = lines[i].trim_end();
        let trimmed = raw_line.trim();

        if trimmed.is_empty() {
            if !prev_blank {
                out.push('\n');
                prev_blank = true;
            }
            i += 1;
            continue;
        }

        // Check if this line opens a multi-line aligned environment (`\begin{align}`, `\begin{tabular}{...}`, `\begin{tikzcd}`, etc.)
        if let Some(env_name) = detect_aligned_env_start(trimmed) {
            let end_tag = format!("\\end{{{}}}", env_name);
            // Only use multi-line table/align formatter if `\end{...}` is on a subsequent line
            if !trimmed.contains(&end_tag) {
                out.push_str(trimmed);
                out.push('\n');
                i += 1;

                let mut env_rows = Vec::new();
                while i < lines.len() {
                    let row_trim = lines[i].trim();
                    if row_trim.starts_with(&end_tag) {
                        break;
                    }
                    env_rows.push(row_trim);
                    i += 1;
                }

                let aligned_body = format_aligned_env_rows(&env_rows);
                out.push_str(&aligned_body);

                if i < lines.len() {
                    out.push_str(lines[i].trim());
                    out.push('\n');
                    i += 1;
                }
                prev_blank = false;
                continue;
            }
        }

        // Check list environment depth (`itemize`, `enumerate`, `description`, `choices`)
        if is_list_env_end(trimmed) {
            list_depth = list_depth.saturating_sub(1);
        }

        let list_indent = if list_depth > 0 {
            if trimmed.starts_with("\\item") {
                "  ".repeat(list_depth)
            } else {
                "  ".repeat(list_depth + 1)
            }
        } else {
            String::new()
        };

        out.push_str(&list_indent);
        out.push_str(trimmed);
        out.push('\n');
        prev_blank = false;

        if is_list_env_start(trimmed) {
            list_depth += 1;
        }

        i += 1;
    }

    let mut final_str = out.trim().to_string();
    final_str.push('\n');
    final_str
}

fn detect_aligned_env_start(trimmed: &str) -> Option<&'static str> {
    for &env in ALIGNED_MATH_AND_TABLE_ENVS {
        let tag = format!("\\begin{{{}}}", env);
        if trimmed.starts_with(&tag) {
            return Some(env);
        }
    }
    None
}

fn is_list_env_start(trimmed: &str) -> bool {
    LIST_ENVS
        .iter()
        .any(|env| trimmed.starts_with(&format!("\\begin{{{}}}", env)))
}

fn is_list_env_end(trimmed: &str) -> bool {
    LIST_ENVS
        .iter()
        .any(|env| trimmed.starts_with(&format!("\\end{{{}}}", env)))
}

/// Aligns columns separated by `&` and trailing row terminators `\\` across all rows
/// of `\begin{align}`, `\begin{tabular}`, `\begin{tikzcd}`, `\begin{cases}`, or matrix environments.
fn format_aligned_env_rows(rows: &[&str]) -> String {
    enum RowKind {
        RuleOrComment(String),
        Cells {
            cells: Vec<String>,
            has_row_break: bool,
            trailing_after_break: String,
        },
    }

    let mut parsed_rows = Vec::with_capacity(rows.len());
    let mut max_cols = 0usize;

    for &raw_row in rows {
        let t = raw_row.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('%')
            || t == "\\hline"
            || t == "\\toprule"
            || t == "\\midrule"
            || t == "\\bottomrule"
        {
            parsed_rows.push(RowKind::RuleOrComment(t.to_string()));
            continue;
        }

        // Check if row has `&` alignment tabs
        if !t.contains('&') {
            parsed_rows.push(RowKind::RuleOrComment(t.to_string()));
            continue;
        }

        let (before_break, has_row_break, trailing_after_break) =
            if let Some(bs_pos) = t.rfind("\\\\") {
                (
                    t[..bs_pos].trim(),
                    true,
                    t[bs_pos + 2..].trim().to_string(),
                )
            } else {
                (t, false, String::new())
            };

        let cells: Vec<String> = before_break
            .split('&')
            .map(|c| c.trim().to_string())
            .collect();
        max_cols = max_cols.max(cells.len());
        parsed_rows.push(RowKind::Cells {
            cells,
            has_row_break,
            trailing_after_break,
        });
    }

    if max_cols <= 1 {
        let mut simple = String::new();
        for r in rows {
            if !r.trim().is_empty() {
                simple.push_str("  ");
                simple.push_str(r.trim());
                simple.push('\n');
            }
        }
        return simple;
    }

    // Compute maximum display width (in chars) for each column
    let mut col_widths = vec![0usize; max_cols];
    for r in &parsed_rows {
        if let RowKind::Cells { cells, .. } = r {
            for (c_idx, cell) in cells.iter().enumerate() {
                col_widths[c_idx] = col_widths[c_idx].max(cell.chars().count());
            }
        }
    }

    let mut out = String::new();
    for r in parsed_rows {
        match r {
            RowKind::RuleOrComment(line) => {
                out.push_str("  ");
                out.push_str(&line);
                out.push('\n');
            }
            RowKind::Cells {
                cells,
                has_row_break,
                trailing_after_break,
            } => {
                out.push_str("  ");
                let mut formatted_cells = Vec::with_capacity(cells.len());
                for (c_idx, cell) in cells.iter().enumerate() {
                    let is_last_col = c_idx + 1 == cells.len();
                    let w = col_widths[c_idx];
                    let char_len = cell.chars().count();
                    if is_last_col && !has_row_break {
                        formatted_cells.push(cell.clone());
                    } else {
                        let pad = " ".repeat(w.saturating_sub(char_len));
                        formatted_cells.push(format!("{}{}", cell, pad));
                    }
                }
                out.push_str(&formatted_cells.join(" & "));
                if has_row_break {
                    out.push_str(" \\\\");
                    if !trailing_after_break.is_empty() {
                        out.push(' ');
                        out.push_str(&trailing_after_break);
                    }
                }
                out.push('\n');
            }
        }
    }

    out
}

// ============================================================================
// 3. Canonical `.bib` Formatter (Sorts entries by citation key & aligns fields)
// ============================================================================

#[derive(Debug, Clone)]
struct BibEntryAst {
    entry_type: String,
    cite_key: String,
    fields: Vec<(String, String)>,
}

pub fn format_bib_source(src: &str) -> String {
    let mut header_comments = Vec::new();
    let mut entries = Vec::new();

    for line in src.lines() {
        let t = line.trim();
        if t.starts_with('%') {
            header_comments.push(t.to_string());
        } else if t.starts_with('@') {
            break;
        }
    }

    let mut cursor = 0usize;
    while let Some(at_rel) = src[cursor..].find('@') {
        let at_pos = cursor + at_rel;
        let Some(open_rel) = src[at_pos..].find('{') else {
            break;
        };
        let entry_type = src[at_pos + 1..at_pos + open_rel]
            .trim()
            .to_ascii_lowercase();
        let body_start = at_pos + open_rel + 1;

        // Find matching closing `}` of the BibTeX entry
        let mut depth = 1usize;
        let mut end_pos = None;
        for (idx, ch) in src[body_start..].char_indices() {
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if depth == 0 {
                    end_pos = Some(body_start + idx);
                    break;
                }
            }
        }

        let Some(body_end) = end_pos else {
            break;
        };
        let inner = &src[body_start..body_end];
        cursor = body_end + 1;

        if let Some(comma_idx) = inner.find(',') {
            let cite_key = inner[..comma_idx].trim().to_string();
            let fields_str = &inner[comma_idx + 1..];
            let fields = parse_bibtex_fields(fields_str);
            entries.push(BibEntryAst {
                entry_type,
                cite_key,
                fields,
            });
        }
    }

    if entries.is_empty() {
        return format!("{}\n", src.trim());
    }

    // Sort entries alphabetically by citation key
    entries.sort_by(|a, b| a.cite_key.cmp(&b.cite_key));

    let mut out = String::new();
    for c in &header_comments {
        out.push_str(c);
        out.push('\n');
    }
    if !header_comments.is_empty() {
        out.push('\n');
    }

    for (idx, entry) in entries.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&format!("@{}{{{},\n", entry.entry_type, entry.cite_key));
        let max_field_len = entry
            .fields
            .iter()
            .map(|(k, _)| k.len())
            .max()
            .unwrap_or(6);
        for (f_key, f_val) in &entry.fields {
            let key_padded = format!("{:<width$}", f_key, width = max_field_len);
            out.push_str(&format!("  {} = {{{}}},\n", key_padded, f_val));
        }
        out.push_str("}\n");
    }

    out
}

fn parse_bibtex_fields(s: &str) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    for line in s.lines() {
        let t = line.trim().trim_end_matches(',');
        if t.is_empty() {
            continue;
        }
        if let Some(eq_idx) = t.find('=') {
            let key = t[..eq_idx].trim().to_ascii_lowercase();
            let raw_val = t[eq_idx + 1..].trim();
            let val = if raw_val.starts_with('{') && raw_val.ends_with('}') && raw_val.len() >= 2 {
                &raw_val[1..raw_val.len() - 1]
            } else if raw_val.starts_with('"') && raw_val.ends_with('"') && raw_val.len() >= 2 {
                &raw_val[1..raw_val.len() - 1]
            } else {
                raw_val
            };
            fields.push((key, val.trim().to_string()));
        }
    }
    fields.sort_by(|a, b| a.0.cmp(&b.0));
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_typed_params_templates_and_inline_tex_arguments() {
        let messy = "template t(\nlabel: label,\nrefs: list<cite> = []\n) ```tex\n\\label{{{label}}}\n```\n\n@x = t(\nlabel: \"thm:a\",\nbody: ```tex\nA\n```,\n);\n";
        let formatted = format_klx_source(messy);
        let expected = "template t(\n    label: label,\n    refs: list<cite> = []\n) ```tex\n\\label{{{label}}}\n```\n\n@x = t(\n    label: \"thm:a\",\n    body: ```tex\n    A\n    ```,\n);\n";
        assert_eq!(formatted, expected);
        assert_eq!(format_klx_source(&formatted), formatted, "formatter must be idempotent");
    }

    #[test]
    fn formats_klx_aligns_sources_aligns_tex_tables_and_sorts_bib() {
        // 1. Test .klx formatting & `sources` vertical alignment
        let messy_klx = r#"
@year=2026;
sources refs{
scholze12 = arxiv:1111.4914v1 !pin;
cf = doi:10.1007/BF02684747 !retry(3);
}
paper main{
title:"Adic Cohomology";
if cli.anonymize{
authors:["Anonymous"];
}
}
"#;
        let fmt_klx = format_klx_source(messy_klx);
        assert!(fmt_klx.contains("@year = 2026;"));
        assert!(fmt_klx.contains("    scholze12 = arxiv:1111.4914v1 !pin;\n    cf        = doi:10.1007/BF02684747 !retry(3);"));
        assert!(fmt_klx.contains("    title: \"Adic Cohomology\";"));
        assert!(fmt_klx.contains("        authors: [\"Anonymous\"];"));

        // 2. Test .tex `\begin{tabular}` and `\begin{align}` column alignment
        let messy_tex = r#"
\begin{tabular}{lcc}
\hline
Degree & Rank & Torsion \\
$H^0$ & $1$ & $0$ \\
$H^1$ & $2g$ & $\Z/p\Z$ \\
\hline
\end{tabular}

\begin{align}
f(x) &= x^2 + 2x + 1 \\
g(x, y) &= y^3
\end{align}
"#;
        let fmt_tex = format_tex_source(messy_tex);
        assert!(fmt_tex.contains("  Degree & Rank & Torsion  \\\\"));
        assert!(fmt_tex.contains("  $H^0$  & $1$  & $0$      \\\\"));
        assert!(fmt_tex.contains("  $H^1$  & $2g$ & $\\Z/p\\Z$ \\\\"));
        assert!(fmt_tex.contains("  f(x)    & = x^2 + 2x + 1 \\\\"));
        assert!(fmt_tex.contains("  g(x, y) & = y^3"));

        // 3. Test .bib alphabetical sorting & field alignment
        let messy_bib = r#"
@ARTICLE{scholze12,
  Title = {Perfectoid Spaces},
  Author = {Peter Scholze},
  Year = {2012}
}

@BOOK{grothendieck67,
  author = {Alexander Grothendieck},
  title = {EGA IV},
  year = {1967}
}
"#;
        let fmt_bib = format_bib_source(messy_bib);
        let groth_pos = fmt_bib.find("@book{grothendieck67,").unwrap();
        let scholze_pos = fmt_bib.find("@article{scholze12,").unwrap();
        assert!(groth_pos < scholze_pos);
        assert!(fmt_bib.contains("  author = {Peter Scholze},\n  title  = {Perfectoid Spaces},\n  year   = {2012},"));
    }
}
