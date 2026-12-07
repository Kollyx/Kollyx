use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use klx_analyze::DocumentIndex;
use klx_eval::{BuildPlan, JournalPreset, PaperTarget, TargetIr};
use klx_resolve::ResolutionReport;
use klx_syntax::{Diagnostic, Span};

use crate::{collect_preludes, extract_bib_fields, scientific_markdown_to_latex};

#[derive(Debug, Clone)]
pub struct BundleOptions {
    pub arxiv_mode: bool,
    pub anonymize: bool,
    pub target_filter: Option<String>,
    pub output_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct BundleFileEntry {
    pub archive_path: String,
    pub size_bytes: usize,
    pub role: &'static str,
}

#[derive(Debug, Clone)]
pub struct BundleReport {
    pub target_name: String,
    pub archive_path: PathBuf,
    pub staging_dir: PathBuf,
    pub archive_size_bytes: usize,
    pub flattened_files_count: usize,
    pub stripped_comments_count: usize,
    pub stripped_todos_count: usize,
    pub inlined_bib_entries: usize,
    pub anonymized: bool,
    pub pdfoutput_injected: bool,
    pub files: Vec<BundleFileEntry>,
    pub diagnostics: Vec<Diagnostic>,
}

const ARXIV_FORBIDDEN_PACKAGES: &[(&str, &str)] = &[
    (
        "minted",
        "requires `-shell-escape` (`pygmentize`), which is disabled on ArXiv AutoTeX; use `listings` instead",
    ),
    (
        "pythontex",
        "requires arbitrary Python execution (`-shell-escape`), which is blocked by ArXiv",
    ),
    (
        "svg",
        "requires Inkscape `-shell-escape` invocation on ArXiv; pre-convert SVGs to PDF or TikZ",
    ),
    (
        "pst-pdf",
        "requires PostScript `dvips`/`ps2pdf` shell pipeline incompatible with `\\pdfoutput=1`",
    ),
    (
        "auto-pst-pdf",
        "requires `-shell-escape` external conversion disabled on ArXiv",
    ),
];

const ARXIV_FORBIDDEN_COMMANDS: &[(&str, &str)] = &[
    (
        "\\write18",
        "arbitrary shell execution (`\\write18`) is strictly prohibited by ArXiv security policy",
    ),
    (
        "\\immediate\\write18",
        "arbitrary shell execution (`\\immediate\\write18`) is prohibited by ArXiv",
    ),
    (
        "\\ShellEscape",
        "shell escape invocation is prohibited on ArXiv AutoTeX",
    ),
    (
        "\\input{|",
        "pipe input (`\\input{|...}`) requires shell escape and is blocked by ArXiv",
    ),
];

pub fn bundle_project(
    plan: &BuildPlan,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
    base_dir: &Path,
    opts: &BundleOptions,
) -> Result<Vec<BundleReport>, Diagnostic> {
    let mut reports = Vec::new();

    for target in &plan.targets {
        let TargetIr::Paper(paper) = target else {
            continue;
        };
        if let Some(filter) = &opts.target_filter
            && &paper.name != filter
            && !paper.variants.iter().any(|v| &v.name == filter)
        {
            continue;
        }
        let report = bundle_single_paper(paper, plan, index, resolution, base_dir, opts)?;
        reports.push(report);
    }

    if reports.is_empty() {
        return Err(Diagnostic::error(
            "E0700",
            "kollyx.klx",
            Span::NONE,
            "no `paper` target found to bundle for ArXiv/journal submission",
        )
        .with_hint("declare a `paper <name> { ... }` target in `kollyx.klx`"));
    }

    Ok(reports)
}

fn bundle_single_paper(
    paper: &PaperTarget,
    plan: &BuildPlan,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
    base_dir: &Path,
    opts: &BundleOptions,
) -> Result<BundleReport, Diagnostic> {
    let mut diagnostics = Vec::new();
    let effective_anonymize = opts.anonymize || paper.anonymize;

    // 1. Collect and flatten all preludes and input files (\input / \include) into a single stream
    let combined_prelude = collect_preludes(&paper.preludes, plan);
    let mut flattened_files_count = 0usize;
    let mut raw_merged_body = String::new();

    for input_rel in &paper.inputs {
        let (content, sub_count) =
            load_and_flatten_input(input_rel, base_dir, &mut diagnostics, 0)?;
        flattened_files_count += sub_count;
        raw_merged_body.push_str(&content);
        raw_merged_body.push_str("\n\n");
    }

    // 2. Audit raw prelude + body for ArXiv forbidden packages, shell-escape commands, and absolute paths
    if opts.arxiv_mode {
        audit_arxiv_compliance(&combined_prelude, "prelude", &mut diagnostics);
        audit_arxiv_compliance(&raw_merged_body, &paper.name, &mut diagnostics);
    }

    // 3. Strip private comments (% TODO, % FIXME, % NOTE, % DRAFT, % XXX, and internal comments)
    let (clean_prelude, pre_comments, pre_todos) = strip_private_comments(&combined_prelude);
    let (mut clean_body, body_comments, body_todos) = strip_private_comments(&raw_merged_body);
    let stripped_comments_count = pre_comments + body_comments;
    let stripped_todos_count = pre_todos + body_todos;

    // 4. Enforce double-blind `--anonymize` mode if active
    if effective_anonymize {
        clean_body =
            enforce_anonymization(&clean_body, &paper.authors, &paper.name, &mut diagnostics);
    }

    // 5. Synthesize static `.bbl` bibliography from resolved sources / lockfile
    let (static_bbl, inlined_bib_entries) = synthesize_static_bbl(index, resolution);

    // 6. Assemble single self-contained `ms.tex` with `\pdfoutput=1` on line 1 and static `.bbl` injected
    let journal = if opts.arxiv_mode {
        JournalPreset::Arxiv
    } else {
        paper.journal
    };
    let flattened_tex = assemble_arxiv_ms_tex(
        journal,
        &paper.title,
        &paper.authors,
        effective_anonymize,
        &clean_prelude,
        &clean_body,
        &static_bbl,
    );

    // 7. Write staging directory `dist/bundle/<paper_name>_arxiv/` and build `.tar.gz`
    let staging_dir = base_dir
        .join("dist")
        .join("bundle")
        .join(format!("{}_arxiv", paper.name));
    let _ = fs::create_dir_all(&staging_dir);

    let archive_path = opts.output_path.clone().unwrap_or_else(|| {
        base_dir
            .join("dist")
            .join("bundle")
            .join(format!("{}_arxiv.tar.gz", paper.name))
    });
    if let Some(parent) = archive_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let mut archive_entries: Vec<(String, Vec<u8>, &'static str)> = Vec::new();

    // (a) `ms.tex` — Primary self-contained LaTeX manuscript
    let ms_tex_bytes = flattened_tex.into_bytes();
    fs::write(staging_dir.join("ms.tex"), &ms_tex_bytes)
        .map_err(|e| Diagnostic::file_error("E0705", &staging_dir.join("ms.tex"), &e))?;
    archive_entries.push((
        "ms.tex".to_string(),
        ms_tex_bytes,
        "flattened manuscript + inlined .bbl",
    ));

    // (b) `ms.bbl` — Standalone static BibTeX `.bbl` for ArXiv AutoTeX compatibility
    let ms_bbl_bytes = static_bbl.into_bytes();
    fs::write(staging_dir.join("ms.bbl"), &ms_bbl_bytes)
        .map_err(|e| Diagnostic::file_error("E0705", &staging_dir.join("ms.bbl"), &e))?;
    archive_entries.push((
        "ms.bbl".to_string(),
        ms_bbl_bytes,
        "static pre-compiled bibliography",
    ));

    // (c) `00README.XXX` — Official ArXiv AutoTeX submission configuration manifest
    let readme_xxx = build_arxiv_00readme(&paper.title, effective_anonymize);
    let readme_bytes = readme_xxx.into_bytes();
    fs::write(staging_dir.join("00README.XXX"), &readme_bytes)
        .map_err(|e| Diagnostic::file_error("E0705", &staging_dir.join("00README.XXX"), &e))?;
    archive_entries.push((
        "00README.XXX".to_string(),
        readme_bytes,
        "ArXiv AutoTeX top-level manifest",
    ));

    // (d) `anc/formal_verification.json` — ArXiv Ancillary File with multi-prover formalization & CAS certificate (when not anonymized)
    if !effective_anonymize
        && (index.formal_coverage.formalized_items > 0 || index.cas_report.total_checks() > 0)
    {
        let anc_dir = staging_dir.join("anc");
        let _ = fs::create_dir_all(&anc_dir);
        let cert_json = build_ancillary_verification_json(index);
        let cert_bytes = cert_json.into_bytes();
        fs::write(anc_dir.join("formal_verification.json"), &cert_bytes).map_err(|e| {
            Diagnostic::file_error("E0705", &anc_dir.join("formal_verification.json"), &e)
        })?;
        archive_entries.push((
            "anc/formal_verification.json".to_string(),
            cert_bytes,
            "ArXiv ancillary formal proof & CAS certificate",
        ));
    }

    // 8. Package all files into a standard POSIX USTAR `.tar` compressed with RFC 1952 GZIP (`.tar.gz`)
    let tar_input: Vec<(&str, &[u8])> = archive_entries
        .iter()
        .map(|(name, data, _)| (name.as_str(), data.as_slice()))
        .collect();
    let tar_bytes = build_ustar_archive(&tar_input);
    let targz_bytes = compress_gzip(&tar_bytes);
    let archive_size_bytes = targz_bytes.len();

    fs::write(&archive_path, &targz_bytes)
        .map_err(|e| Diagnostic::file_error("E0705", &archive_path, &e))?;

    let files = archive_entries
        .into_iter()
        .map(|(archive_path, data, role)| BundleFileEntry {
            archive_path,
            size_bytes: data.len(),
            role,
        })
        .collect();

    Ok(BundleReport {
        target_name: paper.name.clone(),
        archive_path,
        staging_dir,
        archive_size_bytes,
        flattened_files_count,
        stripped_comments_count,
        stripped_todos_count,
        inlined_bib_entries,
        anonymized: effective_anonymize,
        pdfoutput_injected: true,
        files,
        diagnostics,
    })
}

/// Recursively loads a `.tex` or `.md` file and flattens any nested `\input{...}` or `\include{...}` directives.
fn load_and_flatten_input(
    rel_path: &str,
    base_dir: &Path,
    diagnostics: &mut Vec<Diagnostic>,
    depth: usize,
) -> Result<(String, usize), Diagnostic> {
    if depth > 16 {
        return Err(Diagnostic::error(
            "E0706",
            rel_path,
            Span::NONE,
            format!(
                "recursive `\\input` cycle detected while flattening `{}`",
                rel_path
            ),
        ));
    }

    let mut candidate = base_dir.join(rel_path);
    if !candidate.exists() && !rel_path.ends_with(".tex") && !rel_path.ends_with(".md") {
        let with_tex = base_dir.join(format!("{}.tex", rel_path));
        if with_tex.exists() {
            candidate = with_tex;
        }
    }
    if !candidate.exists() {
        let cwd_cand = Path::new(".").join(rel_path);
        if cwd_cand.exists() {
            candidate = cwd_cand;
        }
    }

    let raw = fs::read_to_string(&candidate).map_err(|e| {
        Diagnostic::file_error("E0705", &candidate, &e).with_hint(format!(
            "ensure `{}` exists before running `kollyx bundle --arxiv`",
            rel_path
        ))
    })?;

    let normalized = if rel_path.ends_with(".md") {
        scientific_markdown_to_latex(&raw)
    } else {
        raw
    };

    let mut out = String::with_capacity(normalized.len());
    let mut count = 1usize;

    for line in normalized.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('%')
            && let Some(sub_path) = extract_input_or_include_target(trimmed)
        {
            // Check for forbidden absolute paths in \input / \include
            if sub_path.starts_with('/') || sub_path.contains(':') || sub_path.starts_with('\\') {
                diagnostics.push(
                    Diagnostic::error(
                        "E0703",
                        rel_path,
                        Span::NONE,
                        format!(
                            "ArXiv bundle forbids absolute file path `{}` in `\\input`/`\\include`",
                            sub_path
                        ),
                    )
                    .with_hint("use a relative workspace path such as `src/section.tex`"),
                );
                continue;
            }
            let (sub_content, sub_cnt) =
                load_and_flatten_input(&sub_path, base_dir, diagnostics, depth + 1)?;
            count += sub_cnt;
            out.push_str(&sub_content);
            out.push('\n');
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }

    Ok((out, count))
}

fn extract_input_or_include_target(trimmed_line: &str) -> Option<String> {
    for cmd in ["\\input{", "\\include{"] {
        if let Some(rest) = trimmed_line.strip_prefix(cmd)
            && let Some(end) = rest.find('}')
        {
            let path = rest[..end].trim();
            if !path.is_empty() && !path.starts_with('|') {
                return Some(path.to_string());
            }
        }
    }
    None
}

/// Validates absence of ArXiv-prohibited packages (`minted`, `pythontex`, `svg`, `pst-pdf`),
/// shell-escape commands (`\write18`), and non-portable absolute paths in `\includegraphics`.
pub fn audit_arxiv_compliance(tex: &str, file_label: &str, diagnostics: &mut Vec<Diagnostic>) {
    for (line_idx, line) in tex.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('%') {
            continue;
        }
        let code_part = strip_line_comment_slice(trimmed);

        // 1. Check `\usepackage{...}` or `\usepackage[...]{...}` against forbidden packages
        if let Some(pos) = code_part.find("\\usepackage") {
            let after = &code_part[pos + "\\usepackage".len()..];
            if let Some(brace_open) = after.find('{')
                && let Some(brace_close) = after[brace_open + 1..].find('}')
            {
                let pkg_list = &after[brace_open + 1..brace_open + 1 + brace_close];
                for pkg in pkg_list.split(',').map(str::trim) {
                    for &(forbidden, reason) in ARXIV_FORBIDDEN_PACKAGES {
                        if pkg == forbidden {
                            diagnostics.push(
                                    Diagnostic::error(
                                        "E0701",
                                        file_label,
                                        Span::NONE,
                                        format!(
                                            "ArXiv policy violation (line {}): forbidden package `\\usepackage{{{}}}` ({})",
                                            line_idx + 1,
                                            forbidden,
                                            reason
                                        ),
                                    )
                                    .with_hint(format!("remove `\\usepackage{{{}}}` before submitting to ArXiv", forbidden)),
                                );
                        }
                    }
                }
            }
        }

        // 2. Check forbidden shell-escape commands (`\write18`, `\input{|...}`)
        for &(cmd, reason) in ARXIV_FORBIDDEN_COMMANDS {
            if code_part.contains(cmd) {
                diagnostics.push(
                    Diagnostic::error(
                        "E0702",
                        file_label,
                        Span::NONE,
                        format!(
                            "ArXiv security violation (line {}): `{}` found ({})",
                            line_idx + 1,
                            cmd,
                            reason
                        ),
                    )
                    .with_hint("remove all shell-escape commands for ArXiv AutoTeX submission"),
                );
            }
        }

        // 3. Check `\includegraphics` for absolute or parent-traversal (`..`) paths
        if let Some(pos) = code_part.find("\\includegraphics") {
            let after = &code_part[pos + "\\includegraphics".len()..];
            if let Some(brace_open) = after.find('{')
                && let Some(brace_close) = after[brace_open + 1..].find('}')
            {
                let img_path = after[brace_open + 1..brace_open + 1 + brace_close].trim();
                if img_path.starts_with('/')
                    || img_path.contains(':')
                    || img_path.starts_with("..")
                    || img_path.starts_with('\\')
                {
                    diagnostics.push(
                            Diagnostic::error(
                                "E0703",
                                file_label,
                                Span::NONE,
                                format!(
                                    "ArXiv path violation (line {}): non-portable path `{}` in `\\includegraphics`",
                                    line_idx + 1,
                                    img_path
                                ),
                            )
                            .with_hint("bundle all figures inside the submission root using relative paths"),
                        );
                }
            }
        }
    }
}

/// Removes private LaTeX and code comments (`% ...`, `// ...`, `/* ... */`, `<!-- ... -->`, `\begin{comment}...\end{comment}`),
/// preserving escaped `\%` characters. Returns `(cleaned_tex, total_comments_removed, todo_comments_removed)`.
pub fn strip_private_comments(tex: &str) -> (String, usize, usize) {
    let mut comments_removed = 0usize;
    let mut todos_removed = 0usize;

    // 1. Strip block comments first (`\begin{comment}...\end{comment}`, `<!-- ... -->`, and nested `/* ... */`)
    let mut work = tex.to_string();
    while let Some(start) = work.find("\\begin{comment}") {
        if let Some(end_rel) = work[start..].find("\\end{comment}") {
            let end = start + end_rel + "\\end{comment}".len();
            let blk = &work[start..end];
            comments_removed += 1;
            if is_private_todo_comment(blk) {
                todos_removed += 1;
            }
            work.replace_range(start..end, "");
        } else {
            break;
        }
    }
    while let Some(start) = work.find("<!--") {
        if let Some(end_rel) = work[start + 4..].find("-->") {
            let end = start + 4 + end_rel + 3;
            let blk = &work[start..end];
            comments_removed += 1;
            if is_private_todo_comment(blk) {
                todos_removed += 1;
            }
            work.replace_range(start..end, "");
        } else {
            break;
        }
    }
    work = strip_nested_block_comments_counted(&work, &mut comments_removed, &mut todos_removed);

    // 2. Strip single-line `%` and `//` comments
    let mut out = String::with_capacity(work.len());
    for line in work.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('%') || trimmed.starts_with("//") {
            comments_removed += 1;
            if is_private_todo_comment(trimmed) {
                todos_removed += 1;
            }
            continue;
        }

        if let Some(comment_idx) = find_line_comment_start(line) {
            let comment_tail = &line[comment_idx..];
            comments_removed += 1;
            if is_private_todo_comment(comment_tail) {
                todos_removed += 1;
            }
            let code_before = line[..comment_idx].trim_end();
            out.push_str(code_before);
            out.push('\n');
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }

    (out, comments_removed, todos_removed)
}

fn strip_nested_block_comments_counted(
    src: &str,
    comments_removed: &mut usize,
    todos_removed: &mut usize,
) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut block_start = 0usize;

    while i < len {
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            if depth == 0 {
                block_start = i;
            }
            depth += 1;
            i += 2;
            continue;
        }
        if depth > 0 {
            if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    *comments_removed += 1;
                    if is_private_todo_comment(&src[block_start..i]) {
                        *todos_removed += 1;
                    }
                }
            } else {
                i += 1;
            }
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn find_line_comment_start(line: &str) -> Option<usize> {
    let pct = find_unescaped_percent(line);
    let slash = find_double_slash_comment(line);
    match (pct, slash) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn find_double_slash_comment(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    (0..bytes.len().saturating_sub(1)).find(|&i| {
        bytes[i] == b'/'
            && bytes[i + 1] == b'/'
            && (i == 0 || (bytes[i - 1] != b':' && bytes[i - 1] != b'\\'))
    })
}

fn is_private_todo_comment(comment: &str) -> bool {
    let upper = comment.to_ascii_uppercase();
    upper.contains("TODO")
        || upper.contains("FIXME")
        || upper.contains("XXX")
        || upper.contains("HACK")
        || upper.contains("DRAFT")
        || upper.contains("PRIVATE")
        || upper.contains("NOTE:")
}

fn find_unescaped_percent(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            // Count preceding backslashes
            let mut bs = 0usize;
            let mut j = i;
            while j > 0 && bytes[j - 1] == b'\\' {
                bs += 1;
                j -= 1;
            }
            if bs.is_multiple_of(2) {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn strip_line_comment_slice(line: &str) -> &str {
    match find_unescaped_percent(line) {
        Some(idx) => &line[..idx],
        None => line,
    }
}

/// Strips `\section*{Acknowledgments}` / `\begin{acknowledgments}` and verifies that none of the declared
/// author names leak in the anonymized manuscript body.
fn enforce_anonymization(
    tex: &str,
    declared_authors: &[String],
    target_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> String {
    let mut out = String::with_capacity(tex.len());
    let mut skipping_ack = false;

    for line in tex.lines() {
        let trimmed = line.trim();
        if trimmed.contains("\\section*{Acknowledgments}")
            || trimmed.contains("\\section*{Acknowledgements}")
            || trimmed.contains("\\begin{acknowledgments}")
            || trimmed.contains("\\thanks{")
        {
            skipping_ack = true;
            if trimmed.contains("\\thanks{") && !trimmed.contains("\\section") {
                skipping_ack = false;
            }
            continue;
        }
        if skipping_ack
            && (trimmed.starts_with("\\section") || trimmed.contains("\\end{acknowledgments}"))
        {
            skipping_ack = false;
            if trimmed.contains("\\end{acknowledgments}") {
                continue;
            }
        }
        if !skipping_ack {
            out.push_str(line);
            out.push('\n');
        }
    }

    // Verify no declared author surname/full name leaked into the manuscript prose under `--anonymize`
    for author in declared_authors {
        let clean_author = author.trim();
        if clean_author.is_empty() || clean_author.eq_ignore_ascii_case("Anonymous") {
            continue;
        }
        if out.contains(clean_author) {
            diagnostics.push(
                Diagnostic::error(
                    "E0704",
                    target_name,
                    Span::NONE,
                    format!(
                        "double-blind `--anonymize` leak: author name `{}` appears inside manuscript body",
                        clean_author
                    ),
                )
                .with_hint("remove self-identifying author references in the text before double-blind submission"),
            );
        }
    }

    out
}

/// Synthesizes a static LaTeX `.bbl` (`\begin{thebibliography}{99} ... \end{thebibliography}`)
/// from all cited sources in `kollyx.lock`.
pub fn synthesize_static_bbl(
    index: &DocumentIndex,
    resolution: &ResolutionReport,
) -> (String, usize) {
    let mut bbl = String::from("\\begin{thebibliography}{99}\n");
    let mut count = 0usize;

    let mut resolved_map = BTreeMap::new();
    for src in &resolution.lockfile.sources {
        resolved_map.insert(src.id.clone(), src);
    }

    for src in &resolution.lockfile.sources {
        let (author, title, year) = extract_bib_fields(&src.bibtex, &src.id);
        count += 1;
        bbl.push_str(&format!(
            "\\bibitem{{{key}}}\n{author}, \\emph{{{title}}}, {provider}:{req} ({year}). \\url{{{url}}}\n\n",
            key = src.id,
            author = author,
            title = title,
            provider = src.provider,
            req = src.requested,
            year = year,
            url = src.resolved_url
        ));
    }

    // Include any cited keys not in lockfile as fallback entries
    for cited in &index.citations {
        if !resolved_map.contains_key(cited) {
            count += 1;
            bbl.push_str(&format!(
                "\\bibitem{{{key}}}\nReference \\texttt{{{key}}}.\n\n",
                key = cited
            ));
        }
    }

    bbl.push_str("\\end{thebibliography}\n");
    (bbl, count)
}

fn assemble_arxiv_ms_tex(
    journal: JournalPreset,
    title: &str,
    authors: &[String],
    anonymize: bool,
    clean_prelude: &str,
    clean_body: &str,
    static_bbl: &str,
) -> String {
    let docclass = journal.latex_documentclass();
    let author_str = if anonymize {
        "Anonymous Submission".to_string()
    } else {
        authors.join(" \\and ")
    };

    // Strip any external `\bibliography{...}` or `\bibliographystyle{...}` from body and inline `static_bbl`
    let mut body_without_ext_bib = String::with_capacity(clean_body.len());
    for line in clean_body.lines() {
        let t = line.trim();
        if t.starts_with("\\bibliography{") || t.starts_with("\\bibliographystyle{") {
            continue;
        }
        body_without_ext_bib.push_str(line);
        body_without_ext_bib.push('\n');
    }

    format!(
        "\\pdfoutput=1\n\
{docclass}\n\
\\usepackage{{amsmath,amssymb,amsthm,hyperref,url}}\n\
\\newtheorem{{theorem}}{{Theorem}}[section]\n\
\\newtheorem{{lemma}}[theorem]{{Lemma}}\n\
\\newtheorem{{definition}}[theorem]{{Definition}}\n\
\\newtheorem{{corollary}}[theorem]{{Corollary}}\n\
{clean_prelude}\n\
\\title{{{title}}}\n\
\\author{{{author_str}}}\n\
\\date{{\\today}}\n\n\
\\begin{{document}}\n\
\\maketitle\n\n\
{body}\n\
{static_bbl}\n\
\\end{{document}}\n",
        docclass = docclass,
        clean_prelude = clean_prelude.trim(),
        title = title,
        author_str = author_str,
        body = body_without_ext_bib.trim(),
        static_bbl = static_bbl.trim()
    )
}

fn build_arxiv_00readme(title: &str, anonymized: bool) -> String {
    format!(
        "ms.tex toplevel\n\
% ArXiv AutoTeX Submission Bundle generated by Kollyx (klx)\n\
% Title: {title}\n\
% Engine: pdflatex (\\pdfoutput=1)\n\
% Anonymized (Double-Blind): {anonymized}\n"
    )
}

fn build_ancillary_verification_json(index: &DocumentIndex) -> String {
    let cov = &index.formal_coverage;
    let mut bindings_json = Vec::new();
    for fb in &cov.bindings_list {
        bindings_json.push(format!(
            "    {{\"label\": \"{}\", \"prover\": \"{}\", \"declaration\": \"{}\", \"status\": \"{}\"}}",
            fb.label,
            fb.prover.display_name(),
            fb.decl,
            fb.status.as_str()
        ));
    }
    let mut cas_json = Vec::new();
    for r in &index.cas_report.results {
        cas_json.push(format!(
            "    {{\"suite\": \"{}\", \"check\": \"{}\", \"category\": \"{}\", \"passed\": {}}}",
            r.suite_name, r.check_name, r.category, r.passed
        ));
    }
    format!(
        "{{\n  \"formalization_coverage_pct\": {},\n  \"verified_count\": {},\n  \"axiom_dependent_count\": {},\n  \"incomplete_count\": {},\n  \"formal_bindings\": [\n{}\n  ],\n  \"symbolic_cas_checks\": [\n{}\n  ]\n}}\n",
        cov.coverage_pct,
        cov.verified_count,
        cov.axiom_dependent_count,
        cov.incomplete_count,
        bindings_json.join(",\n"),
        cas_json.join(",\n")
    )
}

// ============================================================================
// Pure-Rust POSIX.1-1988 USTAR `.tar` + RFC 1952 GZIP (`.tar.gz`) Archiver
// ============================================================================

pub fn build_ustar_archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = Vec::new();

    for &(path, content) in files {
        let mut header = [0u8; 512];

        // File name (0..100)
        let name_bytes = path.as_bytes();
        let copy_len = name_bytes.len().min(99);
        header[..copy_len].copy_from_slice(&name_bytes[..copy_len]);

        // File mode `0000644\0` (100..108)
        header[100..108].copy_from_slice(b"0000644\0");
        // UID `0000000\0` (108..116)
        header[108..116].copy_from_slice(b"0000000\0");
        // GID `0000000\0` (116..124)
        header[116..124].copy_from_slice(b"0000000\0");

        // File size in 11-digit octal + NUL (124..136)
        let size_octal = format!("{:011o}\0", content.len());
        header[124..136].copy_from_slice(size_octal.as_bytes());

        // Deterministic mtime `1471228928` in octal (136..148) for reproducible builds
        let mtime_octal = format!("{:011o}\0", 1732795200u64);
        header[136..148].copy_from_slice(mtime_octal.as_bytes());

        // Checksum placeholder: 8 spaces (148..156)
        header[148..156].copy_from_slice(b"        ");

        // Typeflag '0' (regular file) at 156
        header[156] = b'0';

        // USTAR indicator "ustar\0" (257..263) and version "00" (263..265)
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");

        // Compute unsigned byte sum of header
        let chksum: u32 = header.iter().map(|&b| b as u32).sum();
        let chk_octal = format!("{:06o}\0 ", chksum);
        header[148..156].copy_from_slice(chk_octal.as_bytes());

        tar.extend_from_slice(&header);
        tar.extend_from_slice(content);

        // Pad file data to 512-byte boundary
        let rem = content.len() % 512;
        if rem != 0 {
            let pad = 512 - rem;
            tar.resize(tar.len() + pad, 0u8);
        }
    }

    // End-of-archive marker: two 512-byte zero blocks (1024 bytes)
    tar.resize(tar.len() + 1024, 0u8);
    tar
}

/// Compresses raw bytes into a valid RFC 1952 GZIP stream wrapping RFC 1951 DEFLATE blocks
/// and an IEEE 802.3 CRC-32 checksum + 32-bit ISIZE trailer.
pub fn compress_gzip(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 64);

    // 1. RFC 1952 10-byte GZIP header:
    // ID1=0x1f, ID2=0x8b, CM=0x08 (DEFLATE), FLG=0x00, MTIME=0, XFL=0, OS=0x03 (Unix)
    out.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03]);

    // 2. RFC 1951 DEFLATE stream using Fixed-Huffman coding (BTYPE=01) with LZ77 run-length/backref matching
    let deflate_stream = deflate_fixed_huffman(data);
    out.extend_from_slice(&deflate_stream);

    // 3. RFC 1952 8-byte trailer: CRC-32 (LE) + ISIZE (uncompressed size mod 2^32, LE)
    let crc = crc32_ieee(data);
    out.extend_from_slice(&crc.to_le_bytes());
    let isize_u32 = (data.len() as u64 & 0xFFFF_FFFF) as u32;
    out.extend_from_slice(&isize_u32.to_le_bytes());

    out
}

struct BitWriter {
    buf: Vec<u8>,
    cur: u8,
    bit_pos: u8,
}

impl BitWriter {
    fn new(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
            cur: 0,
            bit_pos: 0,
        }
    }

    /// Writes `nbits` least-significant bits of `val` in LSB-first order (DEFLATE data elements).
    fn write_bits_lsb(&mut self, mut val: u16, nbits: u8) {
        for _ in 0..nbits {
            if (val & 1) != 0 {
                self.cur |= 1 << self.bit_pos;
            }
            self.bit_pos += 1;
            if self.bit_pos == 8 {
                self.buf.push(self.cur);
                self.cur = 0;
                self.bit_pos = 0;
            }
            val >>= 1;
        }
    }

    /// Writes `nbits` of a Huffman code in MSB-first order (RFC 1951 Section 3.1.1).
    fn write_huffman_msb(&mut self, code: u16, nbits: u8) {
        for i in (0..nbits).rev() {
            let bit = (code >> i) & 1;
            if bit != 0 {
                self.cur |= 1 << self.bit_pos;
            }
            self.bit_pos += 1;
            if self.bit_pos == 8 {
                self.buf.push(self.cur);
                self.cur = 0;
                self.bit_pos = 0;
            }
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bit_pos > 0 {
            self.buf.push(self.cur);
        }
        self.buf
    }
}

/// Encodes `data` into a single final RFC 1951 Fixed-Huffman block (`BFINAL=1, BTYPE=01`),
/// compressing repeated zero padding and repeated substrings via LZ77 distance-1 RLE and literal tokens.
fn deflate_fixed_huffman(data: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter::new(data.len());

    // Block header: BFINAL = 1 (1 bit), BTYPE = 01 (2 bits, Fixed Huffman)
    bw.write_bits_lsb(1, 1);
    bw.write_bits_lsb(0b01, 2);

    let mut i = 0usize;
    while i < data.len() {
        // Check for a run of identical bytes (e.g., 512-byte zero blocks in `.tar`!)
        if i > 0 && data[i] == data[i - 1] {
            let b = data[i];
            let mut run_len = 0usize;
            while i + run_len < data.len() && data[i + run_len] == b && run_len < 258 {
                run_len += 1;
            }
            if run_len >= 3 {
                write_fixed_length_distance(&mut bw, run_len, 1);
                i += run_len;
                continue;
            }
        }
        write_fixed_literal_or_length(&mut bw, data[i] as u16);
        i += 1;
    }

    // End-of-block symbol: 256
    write_fixed_literal_or_length(&mut bw, 256);
    bw.finish()
}

fn write_fixed_literal_or_length(bw: &mut BitWriter, sym: u16) {
    // RFC 1951 Section 3.2.6 Fixed Huffman table:
    // 0..=143   -> 8 bits: 00110000 ..= 10111111 (0x30 + sym)
    // 144..=255 -> 9 bits: 110010000 ..= 111111111 (0x190 + (sym - 144))
    // 256..=279 -> 7 bits: 0000000 ..= 0010111 (sym - 256)
    // 280..=287 -> 8 bits: 11000000 ..= 11000111 (0xC0 + (sym - 280))
    if sym <= 143 {
        bw.write_huffman_msb(0x30 + sym, 8);
    } else if sym <= 255 {
        bw.write_huffman_msb(0x190 + (sym - 144), 9);
    } else if sym <= 279 {
        bw.write_huffman_msb(sym - 256, 7);
    } else {
        bw.write_huffman_msb(0xC0 + (sym - 280), 8);
    }
}

fn write_fixed_length_distance(bw: &mut BitWriter, len: usize, dist: usize) {
    // Length codes 257..=285 per RFC 1951 Section 3.2.5
    const LEN_TABLE: &[(u16, u8, usize, usize)] = &[
        (257, 0, 3, 3),
        (258, 0, 4, 4),
        (259, 0, 5, 5),
        (260, 0, 6, 6),
        (261, 0, 7, 7),
        (262, 0, 8, 8),
        (263, 0, 9, 9),
        (264, 0, 10, 10),
        (265, 1, 11, 12),
        (266, 1, 13, 14),
        (267, 1, 15, 16),
        (268, 1, 17, 18),
        (269, 2, 19, 22),
        (270, 2, 23, 26),
        (271, 2, 27, 30),
        (272, 2, 31, 34),
        (273, 3, 35, 42),
        (274, 3, 43, 50),
        (275, 3, 51, 58),
        (276, 3, 59, 66),
        (277, 4, 67, 82),
        (278, 4, 83, 98),
        (279, 4, 99, 114),
        (280, 4, 115, 130),
        (281, 5, 131, 162),
        (282, 5, 163, 194),
        (283, 5, 195, 226),
        (284, 5, 227, 257),
        (285, 0, 258, 258),
    ];

    for &(sym, extra_bits, min_l, max_l) in LEN_TABLE {
        if len >= min_l && len <= max_l {
            write_fixed_literal_or_length(bw, sym);
            if extra_bits > 0 {
                bw.write_bits_lsb((len - min_l) as u16, extra_bits);
            }
            break;
        }
    }

    // Distance code for dist = 1 is symbol 0 (5-bit fixed Huffman code 00000, 0 extra bits)
    let dist_code = (dist.saturating_sub(1)).min(3) as u16;
    bw.write_huffman_msb(dist_code, 5);
}

const fn build_crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut j = 0;
        while j < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            j += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC32_TABLE: [u32; 256] = build_crc32_table();

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        let idx = ((crc ^ byte as u32) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_TABLE[idx];
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_private_comments_audits_forbidden_packages_and_builds_valid_targz() {
        let raw_tex = r#"
\usepackage{amsmath,minted}
% TODO: remove private note before ArXiv upload
We prove flatness % FIXME: double-check lemma 2.1
with 100\% confidence.
\write18{rm -rf /}
\includegraphics{/Users/secret/plot.pdf}
"#;

        let mut diags = Vec::new();
        audit_arxiv_compliance(raw_tex, "test.tex", &mut diags);
        // Should catch E0701 (minted), E0702 (\write18), and E0703 (/Users/secret/plot.pdf)
        assert!(diags.iter().any(|d| d.code == "E0701"));
        assert!(diags.iter().any(|d| d.code == "E0702"));
        assert!(diags.iter().any(|d| d.code == "E0703"));

        let (cleaned, total_comments, todos) = strip_private_comments(raw_tex);
        assert_eq!(total_comments, 2);
        assert_eq!(todos, 2);
        assert!(!cleaned.contains("TODO"));
        assert!(!cleaned.contains("FIXME"));
        assert!(cleaned.contains("100\\% confidence."));

        // Test USTAR + GZIP archive headers
        let tar = build_ustar_archive(&[("ms.tex", b"\\pdfoutput=1\n\\documentclass{article}\n")]);
        assert_eq!(tar.len(), 512 + 512 + 1024);
        assert_eq!(&tar[257..263], b"ustar\0");

        let gz = compress_gzip(&tar);
        assert_eq!(&gz[0..3], &[0x1f, 0x8b, 0x08]);
        // Compressed size should be smaller than uncompressed tar due to RLE on 0-blocks!
        assert!(gz.len() < tar.len());
    }
}
