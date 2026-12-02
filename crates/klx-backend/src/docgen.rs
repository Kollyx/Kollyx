use std::fs;
use std::path::{Path, PathBuf};

use klx_analyze::DocumentIndex;
use klx_eval::{AtlasTarget, BuildPlan, EvalContext, Evaluator, TargetIr};
use klx_resolve::ResolutionReport;
use klx_syntax::{extract_doc_comments, parse_str, Diagnostic, Span};

const KIND_SECTIONS: &[(&str, &str)] = &[
    ("const", "Constants (`let`)"),
    ("var", "Variables"),
    ("prelude", "LaTeX Preludes"),
    ("formal", "Formal Verification (`@formal`)"),
    ("verify", "Symbolic Verification (`@verify`)"),
    ("sources", "Source Blocks"),
    ("source", "Bibliography Sources"),
    ("fn", "Functions"),
    ("macro", "Macros"),
    ("template", "Templates"),
    ("paper", "Papers"),
    ("extract", "Extracts"),
    ("anthology", "Anthologies"),
    ("atlas", "Atlases"),
    ("slides", "Slides"),
    ("exam", "Exams"),
];

/// Renders Markdown API documentation from the docstrings (`///`, `//!`, `/** */`) of a `.klx` project.
pub fn render_project_docs_markdown(plan: &BuildPlan, project_name: &str) -> String {
    let total = plan.item_docs.len();
    let documented = plan.item_docs.iter().filter(|d| d.doc.is_some()).count();
    let pct = if total == 0 { 100 } else { documented * 100 / total };

    let mut out = format!("# {} — Kollyx API Documentation\n\n", project_name);
    if let Some(module_doc) = &plan.module_doc {
        out.push_str(module_doc);
        out.push_str("\n\n");
    }
    out.push_str(&format!(
        "> **Documentation coverage:** {}/{} items ({}%)\n\n",
        documented, total, pct
    ));

    for (kind, title) in KIND_SECTIONS {
        let items: Vec<_> = plan.item_docs.iter().filter(|d| d.kind == *kind).collect();
        if items.is_empty() {
            continue;
        }
        out.push_str(&format!("## {}\n\n", title));
        for item in items {
            let label = match *kind {
                "var" | "source" => item.name.clone(),
                "const" => format!("let {}", item.name),
                "formal" => format!("@formal {}", item.name),
                "verify" => format!("@verify {}", item.name),
                other => format!("{} {}", other, item.name),
            };
            out.push_str(&format!("### `{}`\n\n", label));
            match &item.doc {
                Some(doc) => {
                    out.push_str(&strip_hidden_doctest_lines(doc));
                    out.push_str("\n\n");
                }
                None => out.push_str("_Undocumented._\n\n"),
            }
            if let Some(sig) = target_signature(plan, kind, &item.name) {
                out.push_str(&format!("- {}\n", sig));
            }
            out.push_str(&format!("- Defined in `{}`\n\n", item.file.replace('\\', "/")));
        }
    }

    out
}

/// Automatically scans `.klx` source files for docstrings (`//!`, `///`, `/** */`),
/// generates per-file Markdown docs, `docs/api.md`, and `docs/index.md`,
/// and returns `(archive_path, markdown_bytes)` pairs to be bundled inside `.vlypkg`.
pub fn generate_package_docs_markdown(
    plan: &BuildPlan,
    project_name: &str,
    klx_sources: &[(String, Vec<u8>)],
) -> Vec<(String, Vec<u8>)> {
    let mut out_files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut index_links: Vec<(String, String)> = Vec::new();

    // 1. Full project API overview
    let api_md = render_project_docs_markdown(plan, project_name);
    out_files.push(("docs/api.md".to_string(), api_md.into_bytes()));
    index_links.push(("Project API Overview".to_string(), "api.md".to_string()));

    // 2. Per-file docstring extraction for every `.klx` file in the package
    for (rel_path, bytes) in klx_sources {
        if !rel_path.ends_with(".klx") {
            continue;
        }
        let src = String::from_utf8_lossy(bytes);
        let docs = extract_doc_comments(&src);
        let stem = rel_path.trim_end_matches(".klx").replace('\\', "/");
        let doc_rel = format!("docs/{}.md", stem);
        let link_rel = format!("{}.md", stem);

        let mut md = format!("# `{}`\n\n", rel_path.replace('\\', "/"));
        let module_docs: Vec<&str> = docs
            .iter()
            .filter(|d| d.inner)
            .map(|d| d.text.as_str())
            .collect();
        if !module_docs.is_empty() {
            let joined = module_docs.join("\n\n");
            md.push_str(&strip_hidden_doctest_lines(&joined));
            md.push_str("\n\n");
        }

        let item_docs: Vec<_> = docs.iter().filter(|d| !d.inner).collect();
        if item_docs.is_empty() && module_docs.is_empty() {
            md.push_str("_No docstrings (`//!`, `///`, `/** */`) found in this file._\n");
        } else if !item_docs.is_empty() {
            md.push_str("## Documented Items\n\n");
            for d in item_docs {
                let sig = src[d.span.end..]
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty() && !l.starts_with("//"))
                    .unwrap_or("item");
                let clean_sig = sig.trim_end_matches('{').trim();
                let rendered_doc = strip_hidden_doctest_lines(&d.text);
                md.push_str(&format!("### `{}`\n\n{}\n\n", clean_sig, rendered_doc));
            }
        }

        out_files.push((doc_rel, md.into_bytes()));
        index_links.push((rel_path.replace('\\', "/"), link_rel));
    }

    // 3. Root `docs/index.md` indexing all generated Markdown docs
    let mut index_md = format!("# {} — Vellyum Package Documentation\n\n", project_name);
    index_md.push_str("Auto-generated from `.klx` docstrings (`//!`, `///`, `/** */`).\n\n");
    index_md.push_str("## Modules & API\n\n");
    for (label, href) in index_links {
        index_md.push_str(&format!("- [{}]({})\n", label, href));
    }
    out_files.insert(0, ("docs/index.md".to_string(), index_md.into_bytes()));

    out_files
}

/// A fenced Kollyx code example extracted from a docstring (`//!`, `///`, `/** */`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctestCase {
    pub file: String,
    pub index: usize,
    pub line: usize,
    pub code: String,
    pub ignore: bool,
    pub no_run: bool,
    pub should_fail: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoctestOutcome {
    Passed,
    Ignored,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctestResult {
    pub case: DoctestCase,
    pub outcome: DoctestOutcome,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DoctestReport {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub ignored: usize,
    pub results: Vec<DoctestResult>,
}

fn parse_fence_attrs(info: &str) -> Option<(bool, bool, bool)> {
    let tokens: Vec<&str> = info
        .split([',', ' ', '\t'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut is_klx = tokens.is_empty();
    let mut ignore = false;
    let mut no_run = false;
    let mut should_fail = false;

    for (idx, tok) in tokens.iter().enumerate() {
        match *tok {
            "klx" | "kollyx" => is_klx = true,
            "ignore" => {
                if idx == 0 {
                    is_klx = true;
                }
                ignore = true;
            }
            "no_run" => {
                if idx == 0 {
                    is_klx = true;
                }
                no_run = true;
            }
            "should_fail" | "compile_fail" => {
                if idx == 0 {
                    is_klx = true;
                }
                should_fail = true;
            }
            other if idx == 0 && !matches!(other, "klx" | "kollyx") => {
                return None;
            }
            _ => {}
        }
    }
    if is_klx {
        Some((ignore, no_run, should_fail))
    } else {
        None
    }
}

fn strip_hidden_doctest_lines(markdown: &str) -> String {
    let mut out = Vec::new();
    let mut in_klx_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if !in_klx_fence {
                in_klx_fence = parse_fence_attrs(rest).is_some();
            } else {
                in_klx_fence = false;
            }
            out.push(line);
            continue;
        }
        if in_klx_fence && (trimmed == "#" || trimmed.starts_with("# ")) {
            continue;
        }
        out.push(line);
    }
    out.join("\n")
}

/// Extracts all Kollyx doctest code blocks from docstrings (`//!`, `///`, `/** */`) in `src`.
///
/// Supports `klx`, `kollyx`, or bare ```` ``` ```` fences, plus doctest modifiers
/// (`ignore`, `no_run`, `should_fail`, `compile_fail`) and hidden `# ` setup lines.
pub fn extract_doctests(rel_path: &str, src: &str) -> Vec<DoctestCase> {
    let docs = extract_doc_comments(src);
    let mut cases = Vec::new();
    let mut index = 0usize;

    for doc in docs {
        let base_line = src[..doc.span.start].bytes().filter(|&b| b == b'\n').count() + 1;
        let mut in_fence = false;
        let mut attrs: Option<(bool, bool, bool)> = None;
        let mut buf = Vec::new();
        let mut fence_line = base_line;

        for (offset, line) in doc.text.lines().enumerate() {
            let trimmed = line.trim_start();
            if let Some(info) = trimmed.strip_prefix("```") {
                if !in_fence {
                    in_fence = true;
                    attrs = parse_fence_attrs(info);
                    buf.clear();
                    fence_line = base_line + offset;
                } else {
                    if let Some((ignore, no_run, should_fail)) = attrs.take() {
                        index += 1;
                        cases.push(DoctestCase {
                            file: rel_path.replace('\\', "/"),
                            index,
                            line: fence_line,
                            code: buf.join("\n"),
                            ignore,
                            no_run,
                            should_fail,
                        });
                    }
                    in_fence = false;
                    buf.clear();
                }
                continue;
            }
            if in_fence && attrs.is_some() {
                if let Some(unhidden) = trimmed.strip_prefix("# ") {
                    buf.push(unhidden.to_string());
                } else if trimmed == "#" {
                    buf.push(String::new());
                } else {
                    buf.push(line.to_string());
                }
            }
        }
    }

    cases
}

/// Compiles (`parse_str`) and executes (`Evaluator`) all Kollyx doctests found in `klx_sources`.
pub fn run_doctests(base_dir: &Path, klx_sources: &[(String, Vec<u8>)]) -> DoctestReport {
    let mut report = DoctestReport::default();

    for (rel_path, bytes) in klx_sources {
        if !rel_path.ends_with(".klx") {
            continue;
        }
        let src = String::from_utf8_lossy(bytes);
        for case in extract_doctests(rel_path, &src) {
            report.total += 1;
            if case.ignore {
                report.ignored += 1;
                report.results.push(DoctestResult {
                    case,
                    outcome: DoctestOutcome::Ignored,
                });
                continue;
            }

            let virtual_name = format!("{}#doctest-{}", case.file, case.index);
            let exec_res = parse_str(&case.code, &virtual_name).and_then(|prog| {
                if case.no_run {
                    Ok(())
                } else {
                    Evaluator::new(EvalContext::default(), base_dir, &virtual_name)
                        .eval_program(&prog)
                        .map(|_| ())
                }
            });

            let outcome = if case.should_fail {
                match exec_res {
                    Err(_) => {
                        report.passed += 1;
                        DoctestOutcome::Passed
                    }
                    Ok(()) => {
                        report.failed += 1;
                        DoctestOutcome::Failed(
                            "doctest was marked `should_fail`, but compiled and ran without error"
                                .to_string(),
                        )
                    }
                }
            } else {
                match exec_res {
                    Ok(()) => {
                        report.passed += 1;
                        DoctestOutcome::Passed
                    }
                    Err(diag) => {
                        report.failed += 1;
                        DoctestOutcome::Failed(format!("[{}] {}", diag.code, diag.message))
                    }
                }
            };

            report.results.push(DoctestResult { case, outcome });
        }
    }

    report
}

fn target_signature(plan: &BuildPlan, kind: &str, name: &str) -> Option<String> {
    for t in &plan.targets {
        match (kind, t) {
            ("paper", TargetIr::Paper(p)) if p.name == name => {
                let outputs: Vec<&str> = p.outputs.iter().map(|o| o.as_str()).collect();
                return Some(format!(
                    "journal: `{}` · outputs: {} · inputs: {} file(s)",
                    p.journal.as_str(),
                    outputs.join(", "),
                    p.inputs.len()
                ));
            }
            ("extract", TargetIr::Extract(e)) if e.name == name => {
                return Some(format!("from: `{}`", e.from_target));
            }
            ("anthology", TargetIr::Anthology(a)) if a.name == name => {
                return Some(format!("members: {}", a.members.join(", ")));
            }
            ("slides", TargetIr::Slides(s)) if s.name == name => {
                return Some(format!("from: `{}` · aspect ratio: {}", s.from_target, s.aspect_ratio));
            }
            ("atlas", TargetIr::Atlas(a)) if a.name == name => {
                let outputs: Vec<&str> = a.outputs.iter().map(|o| o.as_str()).collect();
                return Some(format!(
                    "theme: `{}` · journal: `{}` · outputs: {} · out_dir: `{}`",
                    a.theme,
                    a.journal.as_str(),
                    outputs.join(", "),
                    a.out_dir
                ));
            }
            _ => {}
        }
    }
    if kind == "exam" {
        let prefix = format!("{}_", name);
        let variants: Vec<_> = plan
            .targets
            .iter()
            .filter_map(|t| match t {
                TargetIr::Exam(e) if e.name.starts_with(&prefix) => Some(e),
                _ => None,
            })
            .collect();
        if let Some(first) = variants.first() {
            return Some(format!("{} variant(s) · pick: {}", variants.len(), first.pick));
        }
    }
    None
}

#[derive(Debug, Clone)]
struct AtlasDocEntry {
    source_file: String,
    heading: String,
    body: String,
}

fn collect_dir_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|d| d.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_dir_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn collect_atlas_input_entries(atlas: &AtlasTarget, base_dir: &Path) -> Vec<AtlasDocEntry> {
    let mut entries = Vec::new();
    let input_root = base_dir.join(&atlas.input_dir);
    if !input_root.exists() {
        return entries;
    }
    let out_root = base_dir.join(&atlas.out_dir);
    let mut files = Vec::new();
    collect_dir_files(&input_root, &mut files);
    for path in files {
        if path.starts_with(&out_root) {
            continue;
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !matches!(ext, "klx" | "kxp" | "md") {
            continue;
        }
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(base_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if ext == "md" {
            let trimmed = src.trim();
            if !trimmed.is_empty() {
                entries.push(AtlasDocEntry {
                    source_file: rel.clone(),
                    heading: path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Document")
                        .to_string(),
                    body: trimmed.to_string(),
                });
            }
            continue;
        }
        let docs = extract_doc_comments(&src);
        let module_doc: Vec<&str> = docs
            .iter()
            .filter(|d| d.inner)
            .map(|d| d.text.as_str())
            .collect();
        if !module_doc.is_empty() {
            entries.push(AtlasDocEntry {
                source_file: rel.clone(),
                heading: format!("Module `{}`", rel),
                body: strip_hidden_doctest_lines(&module_doc.join("\n\n")),
            });
        }
        for d in docs.iter().filter(|d| !d.inner) {
            let sig = src[d.span.end..]
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with("//"))
                .unwrap_or("item");
            entries.push(AtlasDocEntry {
                source_file: rel.clone(),
                heading: sig.trim_end_matches('{').trim().to_string(),
                body: strip_hidden_doctest_lines(&d.text),
            });
        }
    }
    entries
}

fn escape_html_atlas(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn escape_tex_atlas(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\textbackslash{}"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '_' => out.push_str("\\_"),
            '&' => out.push_str("\\&"),
            '%' => out.push_str("\\%"),
            '#' => out.push_str("\\#"),
            '$' => out.push_str("\\$"),
            _ => out.push(ch),
        }
    }
    out
}

fn load_atlas_custom_styles(atlas: &AtlasTarget, base_dir: &Path) -> Result<String, Diagnostic> {
    let mut css = String::new();
    for rel in &atlas.styles {
        let path = klx_syntax::resolve_contained_path(base_dir, rel).map_err(|e| {
            Diagnostic::error(
                "E0322",
                "atlas",
                Span::NONE,
                format!("atlas `{}` invalid style path `{}`: {}", atlas.name, rel, e),
            )
        })?;
        let content = fs::read_to_string(&path).map_err(|e| {
            Diagnostic::error(
                "E0322",
                "atlas",
                Span::NONE,
                format!(
                    "atlas `{}` could not read style `{}`: {}",
                    atlas.name,
                    path.display(),
                    e
                ),
            )
        })?;
        css.push_str(&format!("/* {} */\n{}\n", rel, content));
    }
    Ok(css)
}

/// Renders Markdown documentation for an `atlas` target from project docstrings and `input_dir`.
pub fn render_atlas_markdown(atlas: &AtlasTarget, plan: &BuildPlan, base_dir: &Path) -> String {
    let mut out = format!("# {}\n\n", atlas.title);
    out.push_str(&format!(
        "> Generated by **Atlas** (`{}` · theme: `{}` · journal: `{}`)\n\n",
        atlas.name,
        atlas.theme,
        atlas.journal.as_str()
    ));
    if atlas.auto_toc {
        out.push_str("## Table of Contents\n\n");
        out.push_str("- [Project API Docstrings](#project-api-docstrings)\n");
        let extra = collect_atlas_input_entries(atlas, base_dir);
        if !extra.is_empty() {
            out.push_str("- [Input Directory Documentation](#input-directory-documentation)\n");
        }
        out.push('\n');
    }
    out.push_str("## Project API Docstrings\n\n");
    out.push_str(&render_project_docs_markdown(plan, &atlas.title));
    let extra = collect_atlas_input_entries(atlas, base_dir);
    if !extra.is_empty() {
        out.push_str("\n## Input Directory Documentation\n\n");
        for e in extra {
            out.push_str(&format!("### `{}`\n\n{}\n\n- Source: `{}`\n\n", e.heading, e.body, e.source_file));
        }
    }
    out
}

/// Renders LaTeX body for an `atlas` target from project docstrings and `input_dir`.
pub fn render_atlas_latex_body(
    atlas: &AtlasTarget,
    plan: &BuildPlan,
    index: &DocumentIndex,
    base_dir: &Path,
) -> String {
    let mut tex = String::new();
    if atlas.auto_toc {
        tex.push_str("\\tableofcontents\n\\newpage\n\n");
    }
    if let Some(module_doc) = &plan.module_doc {
        tex.push_str(&format!("\\section{{Overview}}\n{}\n\n", escape_tex_atlas(module_doc)));
    }
    for (kind, title) in KIND_SECTIONS {
        let items: Vec<_> = plan.item_docs.iter().filter(|d| d.kind == *kind).collect();
        if items.is_empty() {
            continue;
        }
        tex.push_str(&format!("\\section{{{}}}\n", escape_tex_atlas(title)));
        for item in items {
            let doc_text = item
                .doc
                .as_deref()
                .map(strip_hidden_doctest_lines)
                .unwrap_or_else(|| "Undocumented.".to_string());
            tex.push_str(&format!(
                "\\subsection{{{}}}\n{}\n\n",
                escape_tex_atlas(&item.name),
                escape_tex_atlas(&doc_text)
            ));
        }
    }
    let extra = collect_atlas_input_entries(atlas, base_dir);
    if !extra.is_empty() {
        tex.push_str("\\section{Input Documentation}\n");
        for e in extra {
            tex.push_str(&format!(
                "\\subsection{{{}}}\n{}\n\n",
                escape_tex_atlas(&e.heading),
                escape_tex_atlas(&e.body)
            ));
        }
    }
    if atlas.unify_glossary && !index.symbols.is_empty() {
        tex.push_str("\\section*{Unified Notation Glossary}\n");
        for (sym, entries) in &index.symbols {
            if let Some(first) = entries.first() {
                let desc = first
                    .description
                    .as_deref()
                    .unwrap_or("Mathematical operator / symbol");
                tex.push_str(&format!(
                    "\\noindent\\textbf{{\\texttt{{{}}}}}: {}\\\\\n",
                    escape_tex_atlas(sym),
                    escape_tex_atlas(desc)
                ));
            }
        }
    }
    tex
}

/// Renders an interactive HTML `web-paper` Atlas site from project docstrings and `input_dir`.
pub fn render_atlas_html(
    atlas: &AtlasTarget,
    plan: &BuildPlan,
    index: &DocumentIndex,
    _resolution: &ResolutionReport,
    base_dir: &Path,
) -> Result<String, Diagnostic> {
    let custom_css = load_atlas_custom_styles(atlas, base_dir)?;
    let extra = collect_atlas_input_entries(atlas, base_dir);

    let mut toc_html = String::new();
    let mut main_html = String::new();

    if let Some(module_doc) = &plan.module_doc {
        main_html.push_str(&format!(
            "<section id=\"overview\"><h2>Overview</h2><p>{}</p></section>\n",
            escape_html_atlas(module_doc)
        ));
        if atlas.auto_toc {
            toc_html.push_str("<li><a href=\"#overview\">Overview</a></li>\n");
        }
    }

    for (kind, title) in KIND_SECTIONS {
        let items: Vec<_> = plan.item_docs.iter().filter(|d| d.kind == *kind).collect();
        if items.is_empty() {
            continue;
        }
        let sec_id = format!("sec-{}", kind);
        if atlas.auto_toc {
            toc_html.push_str(&format!(
                "<li><a href=\"#{}\">{}</a></li>\n",
                sec_id,
                escape_html_atlas(title)
            ));
        }
        main_html.push_str(&format!(
            "<section id=\"{}\"><h2>{}</h2>\n",
            sec_id,
            escape_html_atlas(title)
        ));
        for item in items {
            let doc = item
                .doc
                .as_deref()
                .map(strip_hidden_doctest_lines)
                .unwrap_or_else(|| "Undocumented.".to_string());
            main_html.push_str(&format!(
                "<article class=\"atlas-card\"><h3><code>{} {}</code></h3><p>{}</p><small>{}</small></article>\n",
                escape_html_atlas(&item.kind),
                escape_html_atlas(&item.name),
                escape_html_atlas(&doc),
                escape_html_atlas(&item.file.replace('\\', "/"))
            ));
        }
        main_html.push_str("</section>\n");
    }

    if !extra.is_empty() {
        if atlas.auto_toc {
            toc_html.push_str("<li><a href=\"#input-docs\">Input Documentation</a></li>\n");
        }
        main_html.push_str("<section id=\"input-docs\"><h2>Input Documentation</h2>\n");
        for e in extra {
            main_html.push_str(&format!(
                "<article class=\"atlas-card\"><h3>{}</h3><p>{}</p><small>{}</small></article>\n",
                escape_html_atlas(&e.heading),
                escape_html_atlas(&e.body),
                escape_html_atlas(&e.source_file)
            ));
        }
        main_html.push_str("</section>\n");
    }

    if atlas.unify_glossary && !index.symbols.is_empty() {
        if atlas.auto_toc {
            toc_html.push_str("<li><a href=\"#glossary\">Unified Glossary</a></li>\n");
        }
        main_html.push_str("<section id=\"glossary\"><h2>Unified Notation Glossary</h2><ul>\n");
        for (sym, entries) in &index.symbols {
            if let Some(first) = entries.first() {
                let desc = first
                    .description
                    .as_deref()
                    .unwrap_or("Mathematical operator / symbol");
                main_html.push_str(&format!(
                    "<li><code>{}</code> — {}</li>\n",
                    escape_html_atlas(sym),
                    escape_html_atlas(desc)
                ));
            }
        }
        main_html.push_str("</ul></section>\n");
    }

    let mode_buttons: String = atlas
        .modes
        .iter()
        .map(|m| {
            format!(
                "<button type=\"button\" onclick=\"document.documentElement.setAttribute('data-theme','{}')\">{}</button>",
                escape_html_atlas(m),
                escape_html_atlas(m)
            )
        })
        .collect::<Vec<_>>()
        .join(" ");

    let toc_nav = if atlas.auto_toc && !toc_html.is_empty() {
        format!("<nav class=\"atlas-toc\"><h2>Contents</h2><ul>{}</ul></nav>", toc_html)
    } else {
        String::new()
    };

    Ok(format!(
        r#"<!doctype html>
<html lang="en" data-theme="{default_mode}" data-atlas-theme="{theme}">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>{title}</title>
<style>
:root {{ --bg: #ffffff; --fg: #1a1f24; --card: #f6f8fa; --border: #d0d7de; --accent: #0969da; }}
:root[data-theme="dark"] {{ --bg: #0d1117; --fg: #e6edf3; --card: #161b22; --border: #30363d; --accent: #58a6ff; }}
body {{ margin: 0; font-family: system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--fg); line-height: 1.6; }}
header {{ display: flex; justify-content: space-between; align-items: center; padding: 1rem 2rem; border-bottom: 1px solid var(--border); }}
.atlas-layout {{ display: grid; grid-template-columns: 260px 1fr; gap: 2rem; max-width: 1200px; margin: 0 auto; padding: 2rem; }}
.atlas-toc ul {{ list-style: none; padding-left: 0; }}
.atlas-toc a {{ color: var(--accent); text-decoration: none; }}
.atlas-card {{ background: var(--card); border: 1px solid var(--border); border-radius: 8px; padding: 1rem 1.25rem; margin-bottom: 1rem; }}
{custom_css}
</style>
</head>
<body>
<header>
  <div><h1>{title}</h1><small>Atlas · theme: {theme} · journal: {journal}</small></div>
  <div class="atlas-modes">{mode_buttons}</div>
</header>
<div class="atlas-layout">
  {toc_nav}
  <main>{main_html}</main>
</div>
</body>
</html>
"#,
        default_mode = escape_html_atlas(&atlas.default_mode),
        theme = escape_html_atlas(&atlas.theme),
        title = escape_html_atlas(&atlas.title),
        journal = escape_html_atlas(atlas.journal.as_str()),
        custom_css = custom_css,
        mode_buttons = mode_buttons,
        toc_nav = toc_nav,
        main_html = main_html,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use klx_eval::{EvalContext, Evaluator};
    use klx_syntax::parse_str;

    #[test]
    fn renders_markdown_docs_from_line_and_block_docstrings() {
        let src = r#"
//! Adic descent project.
//! Second line.

/// Global macros.
/// Spans two lines.
prelude global ```tex
\newcommand{\Z}{\mathbb{Z}}
```

/** Lean 4 proof bindings.
 * Verified against mathlib4.
 */
@formal lean { toolchain: "leanprover/lean4:v4.14.0"; }

// plain comment, not a docstring
paper main { title: "T"; }

//// four slashes is NOT a doc
slides talk { from: main; }
"#;
        let prog = parse_str(src, "demo.klx").unwrap();
        assert_eq!(
            prog.module_doc.as_deref(),
            Some("Adic descent project.\nSecond line.")
        );

        let plan = Evaluator::new(EvalContext::default(), ".", "demo.klx")
            .eval_program(&prog)
            .unwrap();
        let find = |kind: &str, name: &str| {
            plan.item_docs
                .iter()
                .find(|d| d.kind == kind && d.name == name)
                .unwrap()
                .doc
                .clone()
        };
        assert_eq!(find("prelude", "global").as_deref(), Some("Global macros.\nSpans two lines."));
        assert_eq!(
            find("formal", "lean").as_deref(),
            Some("Lean 4 proof bindings.\nVerified against mathlib4.")
        );
        assert_eq!(find("paper", "main"), None);
        assert_eq!(find("slides", "talk"), None);

        let md = render_project_docs_markdown(&plan, "demo");
        assert!(md.contains("# demo — Kollyx API Documentation"));
        assert!(md.contains("Adic descent project."));
        assert!(md.contains("2/4 items (50%)"));
        assert!(md.contains("### `@formal lean`"));
        assert!(md.contains("_Undocumented._"));
        assert!(md.contains("journal: `ams`"));
    }

    #[test]
    fn extracts_and_runs_doctests_with_rustdoc_attributes() {
        let src = r#"
//! Module with doctests.
//! ```klx
//! # let hidden_base = 3;
//! fn sq(x) { return x * x; }
//! assert_eq(sq(hidden_base), 9);
//! ```
//!
//! ```tex
//! \frac{a}{b}
//! ```

/// Example using bare fence and `assert`.
/// ```
/// assert(2 + 2 == 4);
/// ```
///
/// ```klx,should_fail
/// assert(1 == 2, "expected failure");
/// ```
///
/// ```klx,no_run
/// // Parsed without executing
/// @x = 1;
/// ```
///
/// ```klx,ignore
/// @@ syntax error ignored
/// ```
let ok_const = 42;
"#;
        let cases = extract_doctests("kollyx.klx", src);
        assert_eq!(cases.len(), 5, "tex block must be ignored, expected 5 klx doctests");
        assert!(cases[0].code.starts_with("let hidden_base = 3;"));
        assert!(cases[2].should_fail);
        assert!(cases[3].no_run);
        assert!(cases[4].ignore);

        let rendered = strip_hidden_doctest_lines(
            "```klx\n# let hidden_base = 3;\nassert_eq(3, 3);\n```",
        );
        assert!(!rendered.contains("hidden_base"));
        assert!(rendered.contains("assert_eq(3, 3);"));

        let report = run_doctests(
            Path::new("."),
            &[("kollyx.klx".to_string(), src.as_bytes().to_vec())],
        );
        assert_eq!(report.total, 5);
        assert_eq!(report.passed, 4);
        assert_eq!(report.failed, 0);
        assert_eq!(report.ignored, 1);

        let failing_src = "/// ```klx\n/// assert_eq(1, 2);\n/// ```\nlet x = 1;\n";
        let fail_report = run_doctests(
            Path::new("."),
            &[("fail.klx".to_string(), failing_src.as_bytes().to_vec())],
        );
        assert_eq!(fail_report.failed, 1);
        assert!(matches!(
            fail_report.results[0].outcome,
            DoctestOutcome::Failed(_)
        ));
    }

    #[test]
    fn atlas_generates_docs_from_docstrings_and_enforces_custom_styles() {
        let dir = std::env::temp_dir().join(format!("klx_atlas_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("docs")).unwrap();
        fs::write(dir.join("docs/guide.md"), "# Guide\n\nExtra guide text.").unwrap();
        fs::write(dir.join("custom.css"), "body { border-top: 4px solid #ff00aa; }").unwrap();

        // 1. theme: "default" without `styles` succeeds and emits pdf, web-paper, tex, md
        let src_default = r#"
//! Module overview docstring.

/// Computes the square of `x`.
fn square(x: int) {
    return x * x;
}

atlas function_name {
    title: "Function Name Atlas";
    theme: "default";
    modes: ["light", "dark"];
    default_mode: "light";
    auto_toc: true;
    merge_bibliography: true;
    unify_glossary: true;
    journal: ams;
    outputs: [pdf, web-paper];
    input_dir: "docs/";
    out_dir: "docs/atlas/";
}
"#;
        let program = parse_str(src_default, "kollyx.klx").unwrap();
        let ev = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx");
        let plan = ev.eval_program(&program).unwrap();
        let res = klx_resolve::resolve_plan(&plan, src_default, "kollyx.klx", &dir, true).unwrap();
        let (index, _) = klx_analyze::analyze_plan(&plan, &dir).unwrap();
        let artifacts = crate::compile_all_targets(&plan, &index, &res, &dir, None).unwrap();
        assert!(artifacts.iter().any(|a| a.kind == "atlas-markdown"));
        assert!(artifacts.iter().any(|a| a.kind == "atlas-latex"));
        assert!(artifacts.iter().any(|a| a.kind == "atlas-pdf"));
        assert!(artifacts.iter().any(|a| a.kind == "atlas-web-paper"));

        let html = fs::read_to_string(dir.join("docs/atlas/index.html")).unwrap();
        assert!(html.contains("Function Name Atlas"));
        assert!(html.contains("Computes the square of"));
        assert!(html.contains("Extra guide text."));
        assert!(html.contains(r#"data-theme="light""#));

        // 2. theme: "custom" without `styles` fails with E0320
        let src_missing_styles = r#"
atlas broken_atlas {
    title: "Broken";
    theme: "custom";
}
"#;
        let prog_err = parse_str(src_missing_styles, "kollyx.klx").unwrap();
        let ev_err = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx");
        let err = ev_err.eval_program(&prog_err).unwrap_err();
        assert_eq!(err.code, "E0320");

        // 3. theme: "custom" with `styles` embeds custom CSS
        let src_custom = r#"
/// Custom documented item.
let magic = 7;

atlas custom_atlas {
    title: "Custom Atlas";
    theme: "custom";
    styles: ["custom.css"];
    outputs: [web-paper];
    out_dir: "docs/custom_atlas/";
}
"#;
        let prog_custom = parse_str(src_custom, "kollyx.klx").unwrap();
        let ev_custom = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx");
        let plan_custom = ev_custom.eval_program(&prog_custom).unwrap();
        let res_custom = klx_resolve::resolve_plan(&plan_custom, src_custom, "kollyx.klx", &dir, true).unwrap();
        let (index_custom, _) = klx_analyze::analyze_plan(&plan_custom, &dir).unwrap();
        crate::compile_all_targets(&plan_custom, &index_custom, &res_custom, &dir, None).unwrap();
        let custom_html = fs::read_to_string(dir.join("docs/custom_atlas/index.html")).unwrap();
        assert!(custom_html.contains("border-top: 4px solid #ff00aa"));

        let _ = fs::remove_dir_all(&dir);
    }
}
