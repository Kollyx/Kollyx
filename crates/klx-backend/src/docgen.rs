use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};

use klx_analyze::DocumentIndex;
use klx_eval::{AtlasTarget, BuildPlan, EvalContext, Evaluator, TargetIr};
use klx_resolve::ResolutionReport;
use klx_syntax::{Diagnostic, Span, extract_doc_comments, parse_str};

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
    let pct = (documented * 100).checked_div(total).unwrap_or(100);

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
            out.push_str(&format!(
                "- Defined in `{}`\n\n",
                item.file.replace('\\', "/")
            ));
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

fn is_klx_eval_fence(lang: &str) -> bool {
    parse_fence_attrs(lang).is_some()
        && lang
            .split([',', ' ', '\t'])
            .map(str::trim)
            .any(|tok| tok == "eval")
}

fn evaluate_atlas_klx_block(code: &str) -> Result<BuildPlan, String> {
    let mut eval_src = String::with_capacity(code.len());
    for line in code.lines() {
        let trimmed = line.trim_start();
        if trimmed == "#" {
            eval_src.push('\n');
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            eval_src.push_str(rest);
            eval_src.push('\n');
        } else {
            eval_src.push_str(line);
            eval_src.push('\n');
        }
    }
    let prog = klx_syntax::parse_str(&eval_src, "atlas-eval.klx")
        .map_err(|d| format!("{}: {}", d.code, d.message))?;
    Evaluator::new(EvalContext::default(), ".", "atlas-eval.klx")
        .eval_program(&prog)
        .map_err(|d| format!("{}: {}", d.code, d.message))
}

fn render_klx_eval_output_html(code: &str) -> String {
    match evaluate_atlas_klx_block(code) {
        Ok(plan) => {
            let mut body = String::new();
            let plots = crate::convert_plots(&plan, false);
            for spec in plots.values() {
                let svg = klx_pdf::render_plot_to_svg(spec);
                body.push_str("<div class=\"atlas-eval-plot\">");
                body.push_str(&svg);
                body.push_str("</div>");
            }
            for (name, frag) in &plan.fragments {
                let tex = frag.tex.trim();
                if tex.starts_with("\\klxplot{") {
                    continue;
                }
                let rendered = if tex.contains('\\') || tex.contains('$') {
                    klx_pdf::render_mixed_tex_to_html(tex, "")
                } else {
                    format!("<code>{}</code>", escape_html_atlas(tex))
                };
                let _ = write!(
                    body,
                    "<div class=\"atlas-eval-frag\"><span class=\"atlas-eval-name\">@{}</span> = {}</div>",
                    escape_html_atlas(name),
                    rendered
                );
            }
            if body.is_empty() {
                String::new()
            } else {
                format!("<div class=\"atlas-eval-output\">{body}</div>\n")
            }
        }
        Err(err) => format!(
            "<div class=\"atlas-eval-error\"><strong>Eval error:</strong> {}</div>\n",
            escape_html_atlas(&err)
        ),
    }
}

fn render_klx_eval_output_latex(code: &str) -> String {
    match evaluate_atlas_klx_block(code) {
        Ok(plan) => {
            let mut lines = Vec::new();
            for plot in plan.plots.values() {
                lines.push(format!(
                    "\\textbf{{[Plot]}} {}",
                    escape_tex_atlas(&plot.title)
                ));
            }
            for (name, frag) in &plan.fragments {
                let tex = frag.tex.trim();
                if tex.starts_with("\\klxplot{") {
                    continue;
                }
                lines.push(format!("\\texttt{{@{}}}: {}", escape_tex_atlas(name), tex));
            }
            if lines.is_empty() {
                String::new()
            } else {
                format!(
                    "\\begin{{tcolorbox}}[title=Evaluated Output, colframe=tip]\n{}\n\\end{{tcolorbox}}\n\n",
                    lines.join("\n\n")
                )
            }
        }
        Err(err) => format!(
            "\\begin{{tcolorbox}}[title=Eval Error, colframe=caution]\n{}\n\\end{{tcolorbox}}\n\n",
            escape_tex_atlas(&err)
        ),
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
        let base_line = src[..doc.span.start]
            .bytes()
            .filter(|&b| b == b'\n')
            .count()
            + 1;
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
                return Some(format!(
                    "from: `{}` · aspect ratio: {}",
                    s.from_target, s.aspect_ratio
                ));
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
            return Some(format!(
                "{} variant(s) · pick: {}",
                variants.len(),
                first.pick
            ));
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

#[derive(Debug, Clone)]
pub struct AtlasInputPage {
    pub rel_stem: String,
    pub title: String,
    pub source_file: String,
    pub markdown: String,
    pub latex_body: String,
    pub html_body: String,
}

/// Deepest directory level walked under an Atlas `input_dir`.
pub(crate) const ATLAS_MAX_SCAN_DEPTH: usize = 32;

fn atlas_path_error(key: &str, raw: &str, reason: &str) -> Diagnostic {
    Diagnostic::error(
        "E0510",
        "kollyx.klx",
        Span::NONE,
        format!("atlas `{key}: \"{raw}\"` {reason}"),
    )
    .with_hint(format!(
        "set `{key}` to a relative folder inside the project, e.g. `{key}: \"docs/atlas\"`"
    ))
}

/// Resolves a project-relative Atlas folder (`input_dir` / `out_dir`) and guarantees it stays
/// inside `base_dir`: absolute paths, drive prefixes and `..` are rejected, and every part of the
/// path that already exists is resolved through symlinks and must still land inside the project.
pub(crate) fn confine_atlas_dir(
    base_dir: &Path,
    raw: &str,
    key: &str,
) -> Result<PathBuf, Diagnostic> {
    let mut clean = PathBuf::new();
    for comp in Path::new(raw.trim()).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            _ => {
                return Err(atlas_path_error(
                    key,
                    raw,
                    "must be a relative path inside the project (no absolute paths, drive letters or `..`)",
                ));
            }
        }
    }
    if key == "out_dir" && clean.as_os_str().is_empty() {
        return Err(atlas_path_error(
            key,
            raw,
            "must name a subfolder; writing Atlas output into the project root would overwrite project files",
        ));
    }

    let base_real =
        fs::canonicalize(base_dir).map_err(|e| Diagnostic::file_error("E0510", base_dir, &e))?;
    let mut probe = base_real.clone();
    for part in clean.components() {
        probe.push(part);
        if fs::symlink_metadata(&probe).is_err() {
            // The rest does not exist yet: it will be created as plain folders under `probe`.
            break;
        }
        let real =
            fs::canonicalize(&probe).map_err(|e| Diagnostic::file_error("E0510", &probe, &e))?;
        if !real.starts_with(&base_real) {
            return Err(atlas_path_error(
                key,
                raw,
                "resolves outside the project through a symbolic link or junction",
            ));
        }
        probe = real;
    }
    Ok(base_dir.join(clean))
}

/// Lists the regular files under `dir` without following symbolic links or junctions, so a
/// link cannot pull in files from outside the project or loop the walk forever. Visited folders
/// are tracked by their real path and the depth is capped as a second line of defence.
fn collect_dir_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut visited = HashSet::new();
    collect_dir_files_inner(dir, 0, &mut visited, out);
}

fn collect_dir_files_inner(
    dir: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    out: &mut Vec<PathBuf>,
) {
    if depth > ATLAS_MAX_SCAN_DEPTH {
        return;
    }
    let Ok(real) = fs::canonicalize(dir) else {
        return;
    };
    if !visited.insert(real) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<(PathBuf, fs::FileType)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_type().ok().map(|t| (e.path(), t)))
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, kind) in items {
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            collect_dir_files_inner(&path, depth + 1, visited, out);
        } else if kind.is_file() {
            out.push(path);
        }
    }
}

fn collect_atlas_input_entries(atlas: &AtlasTarget, base_dir: &Path) -> Vec<AtlasDocEntry> {
    let mut entries = Vec::new();
    let Ok(input_root) = confine_atlas_dir(base_dir, &atlas.input_dir, "input_dir") else {
        return entries;
    };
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

/// Collects each `.klx`, `.kxp`, and `.md` file in `atlas.input_dir` as an independent
/// output page preserving relative subdirectories under `out_dir`.
pub fn collect_atlas_input_pages(atlas: &AtlasTarget, base_dir: &Path) -> Vec<AtlasInputPage> {
    let mut pages = Vec::new();
    let Ok(input_root) = confine_atlas_dir(base_dir, &atlas.input_dir, "input_dir") else {
        return pages;
    };
    if !input_root.exists() {
        return pages;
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
        let rel_to_input = path
            .strip_prefix(&input_root)
            .unwrap_or(&path)
            .with_extension("")
            .to_string_lossy()
            .replace('\\', "/");
        let rel_stem = if rel_to_input.eq_ignore_ascii_case("index")
            || rel_to_input.eq_ignore_ascii_case("readme")
            || rel_to_input.eq_ignore_ascii_case(&atlas.name)
        {
            format!("pages/{}", rel_to_input)
        } else {
            rel_to_input
        };
        let source_file = path
            .strip_prefix(base_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let default_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Document")
            .to_string();

        if ext == "md" {
            let trimmed = src.trim();
            if trimmed.is_empty() {
                continue;
            }
            let title = trimmed
                .lines()
                .find_map(|l| l.trim().strip_prefix("# ").map(str::trim))
                .unwrap_or(&default_title)
                .to_string();
            let markdown = format!("{}\n\n- Source: `{}`\n", trimmed, source_file);
            let latex_body = render_markdown_to_latex(trimmed);
            let html_body = render_markdown_to_html(trimmed);
            pages.push(AtlasInputPage {
                rel_stem,
                title,
                source_file,
                markdown,
                latex_body,
                html_body,
            });
            continue;
        }

        let docs = extract_doc_comments(&src);
        let module_doc: Vec<&str> = docs
            .iter()
            .filter(|d| d.inner)
            .map(|d| d.text.as_str())
            .collect();
        let item_docs: Vec<_> = docs.iter().filter(|d| !d.inner).collect();
        if module_doc.is_empty() && item_docs.is_empty() {
            continue;
        }
        let mut md = format!("# `{}`\n\n", source_file);
        if !module_doc.is_empty() {
            md.push_str(&strip_hidden_doctest_lines(&module_doc.join("\n\n")));
            md.push_str("\n\n");
        }
        for d in &item_docs {
            let sig = src[d.span.end..]
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with("//"))
                .unwrap_or("item")
                .trim_end_matches('{')
                .trim();
            md.push_str(&format!(
                "## `{}`\n\n{}\n\n",
                sig,
                strip_hidden_doctest_lines(&d.text)
            ));
        }
        let latex_body = render_markdown_to_latex(&md);
        let html_body = render_markdown_to_html(&md);
        pages.push(AtlasInputPage {
            rel_stem,
            title: default_title,
            source_file,
            markdown: md,
            latex_body,
            html_body,
        });
    }
    pages
}

fn escape_html_atlas(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Applies lightweight, zero-dependency syntax highlighting for Kollyx, KXP, KXS/CSS, and config snippets.
fn highlight_atlas_code(lang: &str, code: &str) -> String {
    let lang = lang.trim().to_ascii_lowercase();
    let is_klx = matches!(lang.as_str(), "klx" | "kollyx");
    let is_kxp = lang == "kxp";
    let is_css_or_kxs = matches!(lang.as_str(), "css" | "kxs");
    let is_shell_or_toml = matches!(lang.as_str(), "bash" | "sh" | "toml" | "json");
    if !(is_klx || is_kxp || is_css_or_kxs || is_shell_or_toml) {
        return escape_html_atlas(code);
    }

    let mut out = String::with_capacity(code.len() + 64);
    let bytes = code.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Line comments: // (klx/kxp/kxs) or # (bash/sh/toml)
        if ((is_klx || is_kxp || is_css_or_kxs) && bytes[i..].starts_with(b"//"))
            || (is_shell_or_toml && bytes[i] == b'#')
        {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            out.push_str("<span class=\"tok-cmt\">");
            out.push_str(&escape_html_atlas(&code[start..i]));
            out.push_str("</span>");
            continue;
        }
        // Block comments: /* ... */
        if (is_klx || is_kxp || is_css_or_kxs) && bytes[i..].starts_with(b"/*") {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !bytes[i..].starts_with(b"*/") {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push_str("<span class=\"tok-cmt\">");
            out.push_str(&escape_html_atlas(&code[start..i]));
            out.push_str("</span>");
            continue;
        }
        // Quoted strings: "..." or '...'
        if bytes[i] == b'"' || ((is_css_or_kxs || is_shell_or_toml) && bytes[i] == b'\'') {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push_str("<span class=\"tok-str\">");
            out.push_str(&escape_html_atlas(&code[start..i]));
            out.push_str("</span>");
            continue;
        }
        // Directives / CSS at-rules / hex colors: @name or #hex
        if (bytes[i] == b'@' && (is_klx || is_kxp || is_css_or_kxs))
            || (bytes[i] == b'#'
                && is_css_or_kxs
                && i + 1 < bytes.len()
                && bytes[i + 1].is_ascii_hexdigit())
        {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-'))
            {
                i += 1;
            }
            let cls = if bytes[start] == b'#' {
                "tok-num"
            } else {
                "tok-prop"
            };
            out.push_str("<span class=\"");
            out.push_str(cls);
            out.push_str("\">");
            out.push_str(&escape_html_atlas(&code[start..i]));
            out.push_str("</span>");
            continue;
        }
        // Numbers
        if bytes[i].is_ascii_digit()
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            out.push_str("<span class=\"tok-num\">");
            out.push_str(&escape_html_atlas(&code[start..i]));
            out.push_str("</span>");
            continue;
        }
        // Identifiers / keywords / CSS properties
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' || (is_css_or_kxs && bytes[i] == b'-')
        {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || (is_css_or_kxs && bytes[i] == b'-'))
            {
                i += 1;
            }
            let word = &code[start..i];
            let cls = if is_klx {
                if matches!(
                    word,
                    "let"
                        | "pub"
                        | "fn"
                        | "macro"
                        | "template"
                        | "import"
                        | "as"
                        | "from"
                        | "if"
                        | "else"
                        | "for"
                        | "in"
                        | "return"
                        | "paper"
                        | "atlas"
                        | "exam"
                        | "slides"
                        | "extract"
                        | "anthology"
                        | "prelude"
                        | "sources"
                        | "package"
                        | "dependencies"
                        | "struct"
                        | "enum"
                        | "trait"
                        | "impl"
                        | "profile"
                        | "use"
                        | "variant"
                        | "glossary"
                        | "web"
                        | "true"
                        | "false"
                ) {
                    Some("tok-kw")
                } else if matches!(
                    word,
                    "string" | "int" | "float" | "bool" | "tex" | "list" | "map"
                ) || word.starts_with(|c: char| c.is_ascii_uppercase())
                {
                    Some("tok-type")
                } else {
                    None
                }
            } else if is_kxp {
                if matches!(
                    word,
                    "import"
                        | "define"
                        | "claim"
                        | "theorem"
                        | "assume"
                        | "data"
                        | "structure"
                        | "class"
                        | "instance"
                        | "primitive"
                        | "fn"
                        | "given"
                        | "implicit"
                        | "levels"
                        | "explicit"
                        | "match"
                        | "with"
                        | "split"
                        | "rewrite"
                        | "have"
                        | "let"
                        | "show"
                        | "conclude"
                        | "reflexive"
                        | "assumption"
                        | "exact"
                        | "apply"
                        | "intro"
                        | "take"
                        | "cases"
                        | "induction"
                        | "contradiction"
                        | "ring"
                        | "omega"
                        | "simp"
                        | "auto"
                        | "decide"
                        | "pub"
                        | "infixl"
                        | "infixr"
                        | "prefix"
                ) {
                    Some("tok-kw")
                } else if matches!(word, "Prop" | "Type" | "Sort")
                    || word.starts_with(|c: char| c.is_ascii_uppercase())
                {
                    Some("tok-type")
                } else {
                    None
                }
            } else if is_css_or_kxs {
                let mut rest = i;
                while rest < bytes.len() && bytes[rest] == b' ' {
                    rest += 1;
                }
                if rest < bytes.len() && bytes[rest] == b':' {
                    Some("tok-prop")
                } else if matches!(
                    word,
                    "page"
                        | "typography"
                        | "colors"
                        | "header"
                        | "footer"
                        | "theme"
                        | "important"
                        | "true"
                        | "false"
                ) {
                    Some("tok-kw")
                } else {
                    None
                }
            } else if matches!(word, "true" | "false" | "null") {
                Some("tok-kw")
            } else {
                None
            };
            if let Some(cls) = cls {
                out.push_str("<span class=\"");
                out.push_str(cls);
                out.push_str("\">");
                out.push_str(&escape_html_atlas(word));
                out.push_str("</span>");
            } else {
                out.push_str(&escape_html_atlas(word));
            }
            continue;
        }
        // Single UTF-8 char fallback
        let ch = code[i..].chars().next().unwrap();
        let next = i + ch.len_utf8();
        out.push_str(&escape_html_atlas(&code[i..next]));
        i = next;
    }
    out
}

fn slugify_atlas_heading(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

fn extract_on_this_page_toc(html: &str) -> String {
    let mut items = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find("<h2 id=\"") {
        let after = &rest[pos + 8..];
        let Some(id_end) = after.find('"') else {
            break;
        };
        let id = &after[..id_end];
        let Some(tag_close) = after[id_end..].find('>') else {
            break;
        };
        let content_start = &after[id_end + tag_close + 1..];
        let Some(h_end) = content_start.find("</h2>") else {
            break;
        };
        let raw_title = &content_start[..h_end];
        let clean_title = strip_html_tags_simple(raw_title);
        if !clean_title.is_empty() {
            items.push(format!(
                "<li><a href=\"#{}\">{}</a></li>",
                escape_html_atlas(id),
                escape_html_atlas(&clean_title)
            ));
        }
        rest = &content_start[h_end + 5..];
    }
    items.join("\n")
}

fn strip_html_tags_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn is_allowed_html_tag(tag_lower: &str) -> bool {
    matches!(
        tag_lower,
        "a" | "abbr"
            | "b"
            | "blockquote"
            | "br"
            | "caption"
            | "code"
            | "col"
            | "colgroup"
            | "dd"
            | "del"
            | "details"
            | "div"
            | "dl"
            | "dt"
            | "em"
            | "figcaption"
            | "figure"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "i"
            | "img"
            | "ins"
            | "kbd"
            | "li"
            | "mark"
            | "ol"
            | "p"
            | "pre"
            | "q"
            | "s"
            | "samp"
            | "small"
            | "span"
            | "strong"
            | "sub"
            | "summary"
            | "sup"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "u"
            | "ul"
            | "var"
            | "wbr"
    )
}

fn is_allowed_block_html_tag(tag_lower: &str) -> bool {
    matches!(
        tag_lower,
        "blockquote"
            | "details"
            | "div"
            | "dl"
            | "figure"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "ol"
            | "p"
            | "pre"
            | "summary"
            | "table"
            | "ul"
    )
}

fn is_safe_html_url(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with('/')
        || lower.starts_with("./")
        || lower.starts_with("../")
        || lower.starts_with('#')
    {
        return true;
    }
    !lower.contains(':')
}

fn is_allowed_html_attr(attr_lower: &str) -> bool {
    attr_lower.starts_with("data-")
        || matches!(
            attr_lower,
            "href"
                | "src"
                | "alt"
                | "title"
                | "class"
                | "id"
                | "width"
                | "height"
                | "align"
                | "colspan"
                | "rowspan"
                | "open"
                | "target"
                | "rel"
                | "role"
                | "aria-label"
        )
}

fn sanitize_html_attrs(raw_attrs: &str) -> String {
    let bytes = raw_attrs.as_bytes();
    let mut i = 0;
    let mut out = String::new();
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b':'))
        {
            i += 1;
        }
        if i == name_start {
            i += 1;
            continue;
        }
        let attr_name = raw_attrs[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut val: Option<String> = None;
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                val = Some(raw_attrs[v_start..i].to_string());
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let v_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                val = Some(raw_attrs[v_start..i].to_string());
            }
        }
        if !is_allowed_html_attr(&attr_name) {
            continue;
        }
        if matches!(attr_name.as_str(), "href" | "src") {
            let Some(ref v) = val else {
                continue;
            };
            if !is_safe_html_url(v) {
                continue;
            }
        }
        out.push(' ');
        out.push_str(&attr_name);
        if let Some(v) = val {
            out.push_str("=\"");
            out.push_str(&escape_html_atlas(&v));
            out.push('"');
        }
    }
    out
}

/// Parses an HTML tag starting at `input[0] == '<'`, returning `(sanitized_tag, consumed_bytes)`
/// if the tag is in the safe allowlist.
fn parse_safe_html_tag(input: &str) -> Option<(String, usize)> {
    if !input.starts_with('<') {
        return None;
    }
    if input.starts_with("<!--")
        && let Some(end_rel) = input[4..].find("-->")
    {
        return Some((String::new(), 4 + end_rel + 3));
    }
    let bytes = input.as_bytes();
    let mut i = 1usize;
    let is_closing = if i < bytes.len() && bytes[i] == b'/' {
        i += 1;
        true
    } else {
        false
    };
    let name_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let tag_lower = input[name_start..i].to_ascii_lowercase();
    if !is_allowed_html_tag(&tag_lower) {
        return None;
    }

    // Find closing '>' outside quotes
    let attr_start = i;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            break;
        }
        i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'>' {
        return None;
    }
    let tag_end = i + 1;
    let raw_inside = input[attr_start..i].trim();
    if is_closing {
        if !raw_inside.is_empty() {
            return None;
        }
        return Some((format!("</{}>", tag_lower), tag_end));
    }
    let (attrs_part, self_closing) = if let Some(stripped) = raw_inside.strip_suffix('/') {
        (stripped.trim(), true)
    } else {
        (raw_inside, false)
    };
    let safe_attrs = sanitize_html_attrs(attrs_part);
    let rendered = if self_closing {
        format!("<{}{} />", tag_lower, safe_attrs)
    } else {
        format!("<{}{}>", tag_lower, safe_attrs)
    };
    Some((rendered, tag_end))
}

fn starts_with_safe_block_html(trimmed: &str) -> bool {
    if trimmed.starts_with("<!--") {
        return trimmed.contains("-->");
    }
    if parse_safe_html_tag(trimmed).is_none() {
        return false;
    }
    let tag_head = trimmed[1..]
        .trim_start_matches('/')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    is_allowed_block_html_tag(&tag_head)
}

fn parse_github_callout(first_line: &str) -> Option<(&'static str, &'static str, &str)> {
    let trimmed = first_line.trim();
    const KINDS: &[(&str, &str, &str)] = &[
        ("[!NOTE]", "note", "Note"),
        ("[!TIP]", "tip", "Tip"),
        ("[!IMPORTANT]", "important", "Important"),
        ("[!WARNING]", "warning", "Warning"),
        ("[!CAUTION]", "caution", "Caution"),
    ];
    for &(marker, kind, label) in KINDS {
        if let Some(rest) = trimmed.strip_prefix(marker)
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            return Some((kind, label, rest.trim()));
        }
    }
    None
}

fn atlas_callout_icon_svg(kind: &str) -> &'static str {
    match kind {
        "note" => {
            "<svg viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" fill=\"currentColor\" aria-hidden=\"true\"><path d=\"M0 8a8 8 0 1 1 16 0A8 8 0 0 1 0 8Zm8-6.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13ZM6.5 7.75A.75.75 0 0 1 7.25 7h1a.75.75 0 0 1 .75.75v2.75h.25a.75.75 0 0 1 0 1.5h-2a.75.75 0 0 1 0-1.5h.25v-2h-.25a.75.75 0 0 1-.75-.75ZM8 6a1 1 0 1 1 0-2 1 1 0 0 1 0 2Z\"></path></svg>"
        }
        "tip" => {
            "<svg viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" fill=\"currentColor\" aria-hidden=\"true\"><path d=\"M8 1.5c-2.363 0-4 1.69-4 3.75 0 .984.424 1.625.984 2.304l.214.253c.223.264.47.556.673.848.284.411.537.896.621 1.49a.75.75 0 0 1-1.484.211c-.04-.282-.163-.547-.37-.847a8.456 8.456 0 0 0-.542-.68c-.084-.1-.173-.205-.268-.32C3.201 7.75 2.5 6.766 2.5 5.25 2.5 2.31 4.863 0 8 0s5.5 2.31 5.5 5.25c0 1.516-.701 2.5-1.328 3.259-.095.115-.184.22-.268.319-.207.245-.383.453-.541.681-.208.3-.33.565-.37.847a.751.751 0 0 1-1.485-.212c.084-.593.337-1.078.621-1.489.203-.292.45-.584.673-.848.075-.088.147-.173.213-.253.561-.679.985-1.32.985-2.304 0-2.06-1.637-3.75-4-3.75ZM5.75 12h4.5a.75.75 0 0 1 0 1.5h-4.5a.75.75 0 0 1 0-1.5ZM6 15.25a.75.75 0 0 1 .75-.75h2.5a.75.75 0 0 1 0 1.5h-2.5a.75.75 0 0 1-.75-.75Z\"></path></svg>"
        }
        "important" => {
            "<svg viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" fill=\"currentColor\" aria-hidden=\"true\"><path d=\"M0 1.75C0 .784.784 0 1.75 0h12.5C15.216 0 16 .784 16 1.75v9.5A1.75 1.75 0 0 1 14.25 13H8.06l-2.573 2.573A1.458 1.458 0 0 1 3 14.543V13H1.75A1.75 1.75 0 0 1 0 11.25Zm1.75-.25a.25.25 0 0 0-.25.25v9.5c0 .138.112.25.25.25h2a.75.75 0 0 1 .75.75v2.19l2.72-2.72a.749.749 0 0 1 .53-.22h6.5a.25.25 0 0 0 .25-.25v-9.5a.25.25 0 0 0-.25-.25Zm7 2.25v2.5a.75.75 0 0 1-1.5 0v-2.5a.75.75 0 0 1 1.5 0ZM9 9a1 1 0 1 1-2 0 1 1 0 0 1 2 0Z\"></path></svg>"
        }
        "warning" => {
            "<svg viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" fill=\"currentColor\" aria-hidden=\"true\"><path d=\"M6.457 1.047c.659-1.234 2.427-1.234 3.086 0l6.082 11.378A1.75 1.75 0 0 1 14.082 15H1.918a1.75 1.75 0 0 1-1.543-2.575Zm1.763.707a.25.25 0 0 0-.44 0L1.698 13.132a.25.25 0 0 0 .22.368h12.164a.25.25 0 0 0 .22-.368Zm.53 3.996v2.5a.75.75 0 0 1-1.5 0v-2.5a.75.75 0 0 1 1.5 0ZM9 11a1 1 0 1 1-2 0 1 1 0 0 1 2 0Z\"></path></svg>"
        }
        _ => {
            "<svg viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" fill=\"currentColor\" aria-hidden=\"true\"><path d=\"M4.47.22A.749.749 0 0 1 5 0h6c.199 0 .389.079.53.22l4.25 4.25c.141.14.22.331.22.53v6a.749.749 0 0 1-.22.53l-4.25 4.25A.749.749 0 0 1 11 16H5a.749.749 0 0 1-.53-.22L.22 11.53A.749.749 0 0 1 0 11V5c0-.199.079-.389.22-.53Zm.84 1.28L1.5 5.31v5.38l3.81 3.81h5.38l3.81-3.81V5.31L10.69 1.5ZM8 4a.75.75 0 0 1 .75.75v3.5a.75.75 0 0 1-1.5 0v-3.5A.75.75 0 0 1 8 4Zm0 8a1 1 0 1 1 0-2 1 1 0 0 1 0 2Z\"></path></svg>"
        }
    }
}

fn render_inline_markdown(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Inline code: `...`
        if bytes[i] == b'`'
            && let Some(end_rel) = input[i + 1..].find('`')
        {
            let code = &input[i + 1..i + 1 + end_rel];
            out.push_str("<code>");
            out.push_str(&escape_html_atlas(code));
            out.push_str("</code>");
            i += 1 + end_rel + 1;
            continue;
        }
        // Inline math: $...$ (not $$)
        if bytes[i] == b'$'
            && !input[i..].starts_with("$$")
            && let Some(end_rel) = input[i + 1..].find('$')
        {
            let math = &input[i + 1..i + 1 + end_rel];
            if !math.is_empty() && !math.contains('\n') {
                out.push('$');
                out.push_str(&escape_html_atlas(math));
                out.push('$');
                i += 1 + end_rel + 1;
                continue;
            }
        }
        // Inline math: \(...\)
        if input[i..].starts_with("\\(")
            && let Some(end_rel) = input[i + 2..].find("\\)")
        {
            let math = &input[i + 2..i + 2 + end_rel];
            out.push_str("\\(");
            out.push_str(&escape_html_atlas(math));
            out.push_str("\\)");
            i += 2 + end_rel + 2;
            continue;
        }
        // Markdown link: [label](url)
        if bytes[i] == b'['
            && let Some(close_br) = input[i + 1..].find(']')
        {
            let after_br = i + 1 + close_br + 1;
            if input[after_br..].starts_with('(')
                && let Some(close_par) = input[after_br + 1..].find(')')
            {
                let label = &input[i + 1..i + 1 + close_br];
                let url = &input[after_br + 1..after_br + 1 + close_par];
                out.push_str("<a href=\"");
                out.push_str(&escape_html_atlas(url.trim()));
                out.push_str("\">");
                out.push_str(&render_inline_markdown(label));
                out.push_str("</a>");
                i = after_br + 1 + close_par + 1;
                continue;
            }
        }
        // Bold: **...**
        if input[i..].starts_with("**")
            && let Some(end_rel) = input[i + 2..].find("**")
        {
            let inner = &input[i + 2..i + 2 + end_rel];
            out.push_str("<strong>");
            out.push_str(&render_inline_markdown(inner));
            out.push_str("</strong>");
            i += 2 + end_rel + 2;
            continue;
        }
        // Italic: *...*
        if bytes[i] == b'*'
            && !input[i..].starts_with("**")
            && let Some(end_rel) = input[i + 1..].find('*')
        {
            let inner = &input[i + 1..i + 1 + end_rel];
            if !inner.is_empty() {
                out.push_str("<em>");
                out.push_str(&render_inline_markdown(inner));
                out.push_str("</em>");
                i += 1 + end_rel + 1;
                continue;
            }
        }
        // Safe inline HTML tag or comment
        if bytes[i] == b'<'
            && let Some((sanitized, consumed)) = parse_safe_html_tag(&input[i..])
        {
            out.push_str(&sanitized);
            i += consumed;
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
        i += ch.len_utf8();
    }
    out
}

/// Renders Markdown (including `mermaid` fenced diagrams, MathJax `$...$`/`$$...$$`,
/// tables, lists, blockquotes, and code blocks) into HTML for Atlas `web-paper` output.
pub fn render_markdown_to_html(md: &str) -> String {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = String::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code / mermaid blocks (supports 3+ backticks so ````klx can wrap ```tex)
        let fence_len = trimmed.bytes().take_while(|&b| b == b'`').count();
        if fence_len >= 3 {
            let lang = trimmed[fence_len..].trim();
            i += 1;
            let mut body = Vec::new();
            while i < lines.len() {
                let close = lines[i].trim();
                let close_len = close.bytes().take_while(|&b| b == b'`').count();
                if close_len >= fence_len && close[close_len..].trim().is_empty() {
                    break;
                }
                body.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            let is_eval = is_klx_eval_fence(lang);
            let joined = body.join("\n");
            let display_code = if is_eval {
                body.iter()
                    .copied()
                    .filter(|l| {
                        let t = l.trim_start();
                        !(t == "#" || t.starts_with("# "))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                joined.clone()
            };
            if lang.eq_ignore_ascii_case("mermaid") {
                out.push_str("<div class=\"mermaid\">\n");
                out.push_str(&escape_html_atlas(&display_code));
                out.push_str("\n</div>\n");
            } else {
                let display_lang = if is_eval {
                    "klx"
                } else if lang.is_empty() {
                    "text"
                } else {
                    lang
                };
                out.push_str("<div class=\"atlas-codeblock\"><div class=\"atlas-codehead\"><span class=\"atlas-dots\"><i></i><i></i><i></i></span><span class=\"atlas-lang\">");
                out.push_str(&escape_html_atlas(display_lang));
                out.push_str("</span><button type=\"button\" class=\"atlas-copy-btn\" onclick=\"copyAtlasCode(this)\">Copy</button></div><pre><code");
                if !lang.is_empty() {
                    out.push_str(" class=\"language-");
                    out.push_str(&escape_html_atlas(display_lang));
                    out.push('"');
                }
                out.push('>');
                out.push_str(&highlight_atlas_code(display_lang, &display_code));
                out.push_str("</code></pre></div>\n");
                if is_eval {
                    out.push_str(&render_klx_eval_output_html(&joined));
                }
            }
            continue;
        }

        // Display math block: $$...$$
        if trimmed.starts_with("$$") {
            if trimmed.len() > 4 && trimmed.ends_with("$$") {
                let inner = &trimmed[2..trimmed.len() - 2];
                out.push_str("<div class=\"atlas-math\">$$");
                out.push_str(&escape_html_atlas(inner));
                out.push_str("$$</div>\n");
                i += 1;
                continue;
            }
            i += 1;
            let mut body = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("$$") {
                body.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            out.push_str("<div class=\"atlas-math\">$$\n");
            out.push_str(&escape_html_atlas(&body.join("\n")));
            out.push_str("\n$$</div>\n");
            continue;
        }

        // ATX Headings
        if let Some(rest) = trimmed.strip_prefix('#') {
            let hashes = 1 + rest.chars().take_while(|&c| c == '#').count();
            if hashes <= 6 {
                let heading_text = trimmed[hashes..].trim();
                let slug = slugify_atlas_heading(heading_text);
                out.push_str(&format!(
                    "<h{lvl} id=\"{slug}\">{txt}</h{lvl}>\n",
                    lvl = hashes,
                    slug = escape_html_atlas(&slug),
                    txt = render_inline_markdown(heading_text)
                ));
                i += 1;
                continue;
            }
        }

        // Blockquote / GitHub Callouts ([!NOTE], [!TIP], [!IMPORTANT], [!WARNING], [!CAUTION])
        if trimmed.starts_with("> ") || trimmed == ">" {
            let mut quote_lines = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(q) = t.strip_prefix("> ") {
                    quote_lines.push(q);
                    i += 1;
                } else if t == ">" {
                    quote_lines.push("");
                    i += 1;
                } else {
                    break;
                }
            }
            if let Some(first) = quote_lines.first().copied()
                && let Some((kind, label, trailing)) = parse_github_callout(first)
            {
                let mut body_lines: Vec<&str> = Vec::new();
                if !trailing.is_empty() {
                    body_lines.push(trailing);
                }
                body_lines.extend_from_slice(&quote_lines[1..]);
                let icon = atlas_callout_icon_svg(kind);
                out.push_str(&format!(
                    "<div class=\"atlas-callout atlas-callout-{kind}\" role=\"note\"><div class=\"atlas-callout-title\">{icon}<span>{label}</span></div><div class=\"atlas-callout-body\">"
                ));
                out.push_str(&render_markdown_to_html(&body_lines.join("\n")));
                out.push_str("</div></div>\n");
            } else {
                out.push_str("<blockquote>");
                out.push_str(&render_markdown_to_html(&quote_lines.join("\n")));
                out.push_str("</blockquote>\n");
            }
            continue;
        }

        // Standalone safe block HTML tag (e.g. <details>, <summary>, <div>, <hr>, </details>)
        if starts_with_safe_block_html(trimmed) {
            out.push_str(&render_inline_markdown(trimmed));
            out.push('\n');
            i += 1;
            continue;
        }

        // Markdown table
        if trimmed.starts_with('|')
            && i + 1 < lines.len()
            && lines[i + 1].trim().starts_with('|')
            && lines[i + 1].contains("---")
        {
            let parse_row = |r: &str| -> Vec<String> {
                r.trim()
                    .trim_matches('|')
                    .split('|')
                    .map(|c| render_inline_markdown(c.trim()))
                    .collect()
            };
            let headers = parse_row(trimmed);
            i += 2;
            out.push_str("<table><thead><tr>");
            for h in headers {
                out.push_str(&format!("<th>{}</th>", h));
            }
            out.push_str("</tr></thead><tbody>\n");
            while i < lines.len() && lines[i].trim().starts_with('|') {
                let cols = parse_row(lines[i]);
                out.push_str("<tr>");
                for c in cols {
                    out.push_str(&format!("<td>{}</td>", c));
                }
                out.push_str("</tr>\n");
                i += 1;
            }
            out.push_str("</tbody></table>\n");
            continue;
        }

        // Unordered list
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            out.push_str("<ul>\n");
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
                    out.push_str(&format!("<li>{}</li>\n", render_inline_markdown(item)));
                    i += 1;
                } else {
                    break;
                }
            }
            out.push_str("</ul>\n");
            continue;
        }

        // Ordered list
        let is_ol = |s: &str| -> Option<usize> {
            let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && s[digits..].starts_with(". ") {
                Some(digits + 2)
            } else {
                None
            }
        };
        if is_ol(trimmed).is_some() {
            out.push_str("<ol>\n");
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(off) = is_ol(t) {
                    out.push_str(&format!("<li>{}</li>\n", render_inline_markdown(&t[off..])));
                    i += 1;
                } else {
                    break;
                }
            }
            out.push_str("</ol>\n");
            continue;
        }

        // Paragraph
        let mut para = Vec::new();
        while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty()
                || t.starts_with("```")
                || t.starts_with("$$")
                || t.starts_with('#')
                || t.starts_with("> ")
                || t.starts_with("- ")
                || t.starts_with("* ")
                || is_ol(t).is_some()
                || starts_with_safe_block_html(t)
            {
                break;
            }
            para.push(t);
            i += 1;
        }
        out.push_str("<p>");
        out.push_str(&render_inline_markdown(&para.join(" ")));
        out.push_str("</p>\n");
    }

    out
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

fn is_remote_style_url(s: &str) -> bool {
    s.starts_with("https://") || s.starts_with("http://")
}

fn resolve_atlas_style_path(
    atlas: &AtlasTarget,
    base_dir: &Path,
    rel: &str,
) -> Result<Result<PathBuf, String>, Diagnostic> {
    let rel_path = Path::new(rel);
    let has_parent_escape = rel_path.is_absolute()
        || rel_path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        });
    if has_parent_escape {
        return Err(Diagnostic::error(
            "E0322",
            "atlas",
            Span::NONE,
            format!(
                "atlas `{}` invalid style path `{}`: path must stay inside project root",
                atlas.name, rel
            ),
        ));
    }
    match klx_syntax::resolve_contained_path(base_dir, rel) {
        Ok(p) => Ok(Ok(p)),
        Err(e) if !base_dir.join(rel).exists() => Ok(Err(format!(
            "warning[W0322]: atlas `{}` could not find style `{}`: {}",
            atlas.name, rel, e
        ))),
        Err(e) => Err(Diagnostic::error(
            "E0322",
            "atlas",
            Span::NONE,
            format!("atlas `{}` invalid style path `{}`: {}", atlas.name, rel, e),
        )),
    }
}

fn is_pkg_theme_spec(s: &str) -> bool {
    let t = s.trim();
    t.starts_with("pkg:") || t.starts_with("kpm:")
}

fn resolve_installed_pkg_dir(
    base_dir: &Path,
    pkg_name: &str,
    req_ver: Option<&str>,
) -> Option<PathBuf> {
    if !crate::pm::is_valid_pkg_name(pkg_name) {
        return None;
    }
    let pkg_root = crate::pm::pkg_rel_path(&base_dir.join(".kollyx").join("packages"), pkg_name);
    if !pkg_root.is_dir() {
        return None;
    }
    let lock = crate::pm::read_lockfile(base_dir);
    let mut candidates: Vec<(String, PathBuf)> = fs::read_dir(&pkg_root)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            p.is_dir()
                .then(|| (e.file_name().to_string_lossy().to_string(), p))
        })
        .collect();
    candidates.sort_by(|a, b| crate::pm::cmp_semver_str(&a.0, &b.0));

    if let Some(req) = req_ver {
        return candidates
            .into_iter()
            .rev()
            .find(|(ver, _)| crate::pm::semver_matches(ver, req))
            .map(|(_, p)| p);
    }
    if let Some(locked) = lock.get(pkg_name) {
        let locked_dir = pkg_root.join(&locked.version);
        if locked_dir.is_dir() {
            return Some(locked_dir);
        }
    }
    candidates.into_iter().last().map(|(_, p)| p)
}

fn rgb_to_hex(rgb: (f64, f64, f64)) -> String {
    let to_u8 = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        to_u8(rgb.0),
        to_u8(rgb.1),
        to_u8(rgb.2)
    )
}

fn kxs_to_atlas_css(src: &str) -> Result<String, String> {
    let sheet = klx_pdf::StyleSheet::parse(src)?;
    let mut out = String::new();
    for (selector, dark) in [(":root", false), (":root[data-theme=\"dark\"]", true)] {
        let ov = sheet.resolved_pdf_theme(dark);
        let mut props = Vec::new();
        if let Some(c) = ov.page_bg {
            props.push(format!("  --bg: {};", rgb_to_hex(c)));
        }
        if let Some(c) = ov.page_fg {
            props.push(format!("  --fg: {};", rgb_to_hex(c)));
        }
        if let Some(c) = ov.accent {
            props.push(format!("  --accent: {};", rgb_to_hex(c)));
        }
        if let Some(c) = ov.theorem_bg {
            props.push(format!("  --surface: {};", rgb_to_hex(c)));
        }
        if let Some(c) = ov.theorem_border {
            props.push(format!("  --border: {};", rgb_to_hex(c)));
        }
        if !props.is_empty() {
            out.push_str(selector);
            out.push_str(" {\n");
            for p in props {
                out.push_str(&p);
                out.push('\n');
            }
            out.push_str("}\n");
        }
    }
    Ok(out)
}

fn read_theme_stylesheet_file(path: &Path) -> Result<String, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("could not read `{}`: {e}", path.display()))?;
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("kxs"))
    {
        kxs_to_atlas_css(&content)
    } else {
        Ok(content)
    }
}

fn resolve_pkg_theme_css(
    atlas: &AtlasTarget,
    base_dir: &Path,
    spec: &str,
) -> Result<Result<String, String>, Diagnostic> {
    let trimmed = spec
        .trim()
        .strip_prefix("pkg:")
        .or_else(|| spec.trim().strip_prefix("kpm:"))
        .unwrap_or(spec.trim());
    let (head, subpath) = if trimmed.starts_with('@') {
        if let Some(after_at) = trimmed.get(1..)
            && let Some(scope_slash) = after_at.find('/')
        {
            let pkg_start = 1 + scope_slash + 1;
            match trimmed[pkg_start..].find('/') {
                Some(rel_slash) => (
                    &trimmed[..pkg_start + rel_slash],
                    Some(trimmed[pkg_start + rel_slash + 1..].trim_matches('/'))
                        .filter(|s| !s.is_empty()),
                ),
                None => (trimmed, None),
            }
        } else {
            (trimmed, None)
        }
    } else {
        match trimmed.split_once('/') {
            Some((h, s)) => (h, Some(s.trim_matches('/')).filter(|s| !s.is_empty())),
            None => (trimmed, None),
        }
    };
    let (pkg_name, req_ver) = crate::pm::split_pkg_name_and_req(head);
    let Some(pkg_dir) = resolve_installed_pkg_dir(base_dir, pkg_name, req_ver) else {
        return Ok(Err(format!(
            "warning[W0322]: atlas `{}` could not find installed theme package `{}` (run `kollyx install {}`)",
            atlas.name, spec, pkg_name
        )));
    };

    if let Some(sub) = subpath {
        let resolved = klx_syntax::resolve_contained_path(&pkg_dir, sub).map_err(|e| {
            Diagnostic::error(
                "E0322",
                "atlas",
                Span::NONE,
                format!(
                    "atlas `{}` invalid package theme path `{}`: {}",
                    atlas.name, spec, e
                ),
            )
        })?;
        return match read_theme_stylesheet_file(&resolved) {
            Ok(css) => Ok(Ok(format!("/* {spec} */\n{css}\n"))),
            Err(e) => Ok(Err(format!(
                "warning[W0322]: atlas `{}` could not load theme `{}`: {}",
                atlas.name, spec, e
            ))),
        };
    }

    let preferred = [
        "atlas-theme.css",
        "theme.css",
        "style.css",
        "styles/atlas-theme.css",
        "styles/theme.css",
        "themes/atlas-theme.css",
        "themes/theme.css",
        "theme.kxs",
        "styles/theme.kxs",
        "themes/theme.kxs",
    ];
    for rel in preferred {
        let cand = pkg_dir.join(rel);
        if cand.is_file()
            && let Ok(css) = read_theme_stylesheet_file(&cand)
        {
            return Ok(Ok(format!("/* {spec} ({rel}) */\n{css}\n")));
        }
    }

    let mut discovered = Vec::new();
    for dir in [
        pkg_dir.clone(),
        pkg_dir.join("styles"),
        pkg_dir.join("themes"),
    ] {
        if let Ok(entries) = fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| {
                            ext.eq_ignore_ascii_case("css") || ext.eq_ignore_ascii_case("kxs")
                        })
                {
                    discovered.push(p);
                }
            }
        }
    }
    discovered.sort();
    if discovered.is_empty() {
        return Ok(Err(format!(
            "warning[W0322]: atlas `{}` theme package `{}` contains no `.css` or `.kxs` files",
            atlas.name, spec
        )));
    }
    let mut combined = String::new();
    for p in discovered {
        match read_theme_stylesheet_file(&p) {
            Ok(css) => {
                combined.push_str(&format!("/* {} */\n{}\n", spec, css));
            }
            Err(e) => {
                return Ok(Err(format!(
                    "warning[W0322]: atlas `{}` failed to load theme `{}`: {}",
                    atlas.name, spec, e
                )));
            }
        }
    }
    Ok(Ok(combined))
}

/// Returns `W0322` warning messages for any local or `pkg:` `atlas` theme/styles entries that cannot be read.
pub fn collect_missing_atlas_styles(
    atlas: &AtlasTarget,
    base_dir: &Path,
) -> Result<Vec<String>, Diagnostic> {
    let mut warnings = Vec::new();
    if is_pkg_theme_spec(&atlas.theme)
        && let Err(w) = resolve_pkg_theme_css(atlas, base_dir, &atlas.theme)?
    {
        warnings.push(w);
    }
    for rel in &atlas.styles {
        if is_remote_style_url(rel) {
            continue;
        }
        if is_pkg_theme_spec(rel) {
            if let Err(w) = resolve_pkg_theme_css(atlas, base_dir, rel)? {
                warnings.push(w);
            }
            continue;
        }
        match resolve_atlas_style_path(atlas, base_dir, rel)? {
            Ok(path) => {
                if let Err(e) = read_theme_stylesheet_file(&path) {
                    warnings.push(format!(
                        "warning[W0322]: atlas `{}` could not read style `{}`: {}",
                        atlas.name, rel, e
                    ));
                }
            }
            Err(w) => warnings.push(w),
        }
    }
    Ok(warnings)
}

struct LoadedAtlasStyles {
    inline_css: String,
    remote_links_html: String,
}

fn load_atlas_custom_styles(
    atlas: &AtlasTarget,
    base_dir: &Path,
) -> Result<LoadedAtlasStyles, Diagnostic> {
    let mut inline_css = String::new();
    let mut remote_links_html = String::new();
    if is_pkg_theme_spec(&atlas.theme) {
        match resolve_pkg_theme_css(atlas, base_dir, &atlas.theme)? {
            Ok(css) => inline_css.push_str(&css),
            Err(w) => inline_css.push_str(&format!("/* {w} */\n")),
        }
    }
    for rel in &atlas.styles {
        if is_remote_style_url(rel) {
            remote_links_html.push_str(&format!(
                "<link rel=\"stylesheet\" href=\"{}\" />\n",
                escape_html_atlas(rel)
            ));
            continue;
        }
        if is_pkg_theme_spec(rel) {
            match resolve_pkg_theme_css(atlas, base_dir, rel)? {
                Ok(css) => inline_css.push_str(&css),
                Err(w) => inline_css.push_str(&format!("/* {w} */\n")),
            }
            continue;
        }
        match resolve_atlas_style_path(atlas, base_dir, rel)? {
            Ok(path) => match read_theme_stylesheet_file(&path) {
                Ok(content) => inline_css.push_str(&format!("/* {} */\n{}\n", rel, content)),
                Err(e) => inline_css.push_str(&format!(
                    "/* warning[W0322]: missing style `{}` ({}) */\n",
                    rel, e
                )),
            },
            Err(w) => inline_css.push_str(&format!("/* {} */\n", w)),
        }
    }
    Ok(LoadedAtlasStyles {
        inline_css,
        remote_links_html,
    })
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
        for e in &extra {
            out.push_str(&format!(
                "### `{}`\n\n{}\n\n- Source: `{}`\n\n",
                e.heading, e.body, e.source_file
            ));
        }
    }
    out
}

fn render_inline_markdown_to_latex(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Inline code: `...`
        if bytes[i] == b'`'
            && let Some(end_rel) = input[i + 1..].find('`')
        {
            let code = &input[i + 1..i + 1 + end_rel];
            out.push_str("\\texttt{");
            out.push_str(&escape_tex_atlas(code));
            out.push('}');
            i += 1 + end_rel + 1;
            continue;
        }
        // Inline math: $...$ (preserved unescaped for klx-pdf math engine)
        if bytes[i] == b'$'
            && !input[i..].starts_with("$$")
            && let Some(end_rel) = input[i + 1..].find('$')
        {
            let math = &input[i + 1..i + 1 + end_rel];
            if !math.is_empty() && !math.contains('\n') {
                out.push('$');
                out.push_str(math);
                out.push('$');
                i += 1 + end_rel + 1;
                continue;
            }
        }
        // Inline math: \(...\)
        if input[i..].starts_with("\\(")
            && let Some(end_rel) = input[i + 2..].find("\\)")
        {
            let math = &input[i + 2..i + 2 + end_rel];
            out.push('$');
            out.push_str(math);
            out.push('$');
            i += 2 + end_rel + 2;
            continue;
        }
        // Markdown link: [label](url)
        if bytes[i] == b'['
            && let Some(close_br) = input[i + 1..].find(']')
        {
            let after_br = i + 1 + close_br + 1;
            if input[after_br..].starts_with('(')
                && let Some(close_par) = input[after_br + 1..].find(')')
            {
                let label = &input[i + 1..i + 1 + close_br];
                let url = &input[after_br + 1..after_br + 1 + close_par];
                out.push_str(&render_inline_markdown_to_latex(label));
                out.push_str(" (\\texttt{");
                out.push_str(&escape_tex_atlas(url.trim()));
                out.push_str("})");
                i = after_br + 1 + close_par + 1;
                continue;
            }
        }
        // Bold: **...**
        if input[i..].starts_with("**")
            && let Some(end_rel) = input[i + 2..].find("**")
        {
            let inner = &input[i + 2..i + 2 + end_rel];
            out.push_str("\\textbf{");
            out.push_str(&render_inline_markdown_to_latex(inner));
            out.push('}');
            i += 2 + end_rel + 2;
            continue;
        }
        // Italic: *...*
        if bytes[i] == b'*'
            && !input[i..].starts_with("**")
            && let Some(end_rel) = input[i + 1..].find('*')
        {
            let inner = &input[i + 1..i + 1 + end_rel];
            if !inner.is_empty() {
                out.push_str("\\textit{");
                out.push_str(&render_inline_markdown_to_latex(inner));
                out.push('}');
                i += 1 + end_rel + 1;
                continue;
            }
        }
        // Safe inline HTML tag or comment -> convert common formatting to LaTeX, strip wrappers
        if bytes[i] == b'<'
            && let Some((sanitized, consumed)) = parse_safe_html_tag(&input[i..])
        {
            let lower = sanitized.to_ascii_lowercase();
            if lower.starts_with("<br") {
                out.push_str("\\\\ ");
            } else if lower.starts_with("<hr") {
                out.push_str("\\hrulefill ");
            } else if lower == "<strong>" || lower == "<b>" {
                out.push_str("\\textbf{");
            } else if lower == "</strong>" || lower == "</b>" {
                out.push('}');
            } else if lower == "<em>" || lower == "<i>" {
                out.push_str("\\textit{");
            } else if lower == "</em>" || lower == "</i>" {
                out.push('}');
            } else if lower == "<code>" || lower == "<kbd>" || lower == "<samp>" {
                out.push_str("\\texttt{");
            } else if lower == "</code>" || lower == "</kbd>" || lower == "</samp>" {
                out.push('}');
            }
            i += consumed;
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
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
        i += ch.len_utf8();
    }
    out
}

/// Converts Markdown (including `mermaid` blocks, `$...$`/`$$...$$` math, lists,
/// headings, and code blocks) into LaTeX for Atlas `.tex` and `.pdf` output.
pub fn render_markdown_to_latex(md: &str) -> String {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = String::new();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code / mermaid blocks
        if trimmed.starts_with("```") {
            let lang = trimmed.trim_start_matches('`').trim();
            i += 1;
            let mut body = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                body.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            let is_eval = is_klx_eval_fence(lang);
            let joined = body.join("\n");
            let display_code = if is_eval {
                body.iter()
                    .copied()
                    .filter(|l| {
                        let t = l.trim_start();
                        !(t == "#" || t.starts_with("# "))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                joined.clone()
            };
            if lang.eq_ignore_ascii_case("mermaid") {
                out.push_str("\\noindent\\textbf{[Mermaid Diagram]}\n");
            }
            out.push_str("\\begin{verbatim}\n");
            out.push_str(&display_code);
            out.push_str("\n\\end{verbatim}\n\n");
            if is_eval {
                out.push_str(&render_klx_eval_output_latex(&joined));
            }
            continue;
        }

        // Display math block: $$...$$ (preserved unescaped for klx-pdf)
        if trimmed.starts_with("$$") {
            if trimmed.len() > 4 && trimmed.ends_with("$$") {
                let inner = &trimmed[2..trimmed.len() - 2];
                out.push_str("$$\n");
                out.push_str(inner);
                out.push_str("\n$$\n\n");
                i += 1;
                continue;
            }
            i += 1;
            let mut body = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("$$") {
                body.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            out.push_str("$$\n");
            out.push_str(&body.join("\n"));
            out.push_str("\n$$\n\n");
            continue;
        }

        // ATX Headings
        if let Some(rest) = trimmed.strip_prefix('#') {
            let hashes = 1 + rest.chars().take_while(|&c| c == '#').count();
            if hashes <= 6 {
                let heading_text = trimmed[hashes..].trim();
                let rendered = render_inline_markdown_to_latex(heading_text);
                match hashes {
                    1 | 2 => out.push_str(&format!("\\subsubsection*{{{rendered}}}\n\n")),
                    3 | 4 => out.push_str(&format!("\\paragraph{{{rendered}}}\n\n")),
                    _ => out.push_str(&format!(
                        "\\noindent\\textbf{{{rendered}}}\\par\\medskip\n\n"
                    )),
                }
                i += 1;
                continue;
            }
        }

        // Blockquote
        if trimmed.starts_with("> ") || trimmed == ">" {
            let mut quote_lines = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(q) = t.strip_prefix("> ") {
                    quote_lines.push(q);
                    i += 1;
                } else if t == ">" {
                    quote_lines.push("");
                    i += 1;
                } else {
                    break;
                }
            }
            if let Some(first) = quote_lines.first().copied()
                && let Some((kind, label, trailing)) = parse_github_callout(first)
            {
                let mut body_lines: Vec<&str> = Vec::new();
                if !trailing.is_empty() {
                    body_lines.push(trailing);
                }
                body_lines.extend_from_slice(&quote_lines[1..]);
                let body_tex = render_markdown_to_latex(&body_lines.join("\n"));
                out.push_str(&format!(
                    "\\begin{{tcolorbox}}[title={label}, colframe={kind}]\n{}\n\\end{{tcolorbox}}\n\n",
                    body_tex.trim()
                ));
            } else {
                out.push_str("\\begin{quote}\n");
                out.push_str(&render_markdown_to_latex(&quote_lines.join("\n")));
                out.push_str("\\end{quote}\n\n");
            }
            continue;
        }

        // Standalone safe block HTML tag -> render inner text or omit wrapper in LaTeX
        if starts_with_safe_block_html(trimmed) {
            let rendered = render_inline_markdown_to_latex(trimmed);
            if !rendered.trim().is_empty() {
                out.push_str(rendered.trim());
                out.push_str("\n\n");
            }
            i += 1;
            continue;
        }

        // Unordered list
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            out.push_str("\\begin{itemize}\n");
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
                    out.push_str(&format!(
                        "  \\item {}\n",
                        render_inline_markdown_to_latex(item)
                    ));
                    i += 1;
                } else {
                    break;
                }
            }
            out.push_str("\\end{itemize}\n\n");
            continue;
        }

        // Ordered list
        let is_ol = |s: &str| -> Option<usize> {
            let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && s[digits..].starts_with(". ") {
                Some(digits + 2)
            } else {
                None
            }
        };
        if is_ol(trimmed).is_some() {
            out.push_str("\\begin{enumerate}\n");
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(off) = is_ol(t) {
                    out.push_str(&format!(
                        "  \\item {}\n",
                        render_inline_markdown_to_latex(&t[off..])
                    ));
                    i += 1;
                } else {
                    break;
                }
            }
            out.push_str("\\end{enumerate}\n\n");
            continue;
        }

        // Paragraph
        let mut para = Vec::new();
        while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty()
                || t.starts_with("```")
                || t.starts_with("$$")
                || t.starts_with('#')
                || t.starts_with("> ")
                || t.starts_with("- ")
                || t.starts_with("* ")
                || is_ol(t).is_some()
                || starts_with_safe_block_html(t)
            {
                break;
            }
            para.push(t);
            i += 1;
        }
        out.push_str(&render_inline_markdown_to_latex(&para.join(" ")));
        out.push_str("\n\n");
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
        tex.push_str(&format!(
            "\\section{{Overview}}\n{}\n\n",
            render_markdown_to_latex(module_doc)
        ));
    }
    for (kind, title) in KIND_SECTIONS {
        let items: Vec<_> = plan.item_docs.iter().filter(|d| d.kind == *kind).collect();
        if items.is_empty() {
            continue;
        }
        tex.push_str(&format!(
            "\\section{{{}}}\n",
            render_inline_markdown_to_latex(title)
        ));
        for item in items {
            let doc_text = item
                .doc
                .as_deref()
                .map(strip_hidden_doctest_lines)
                .unwrap_or_else(|| "Undocumented.".to_string());
            tex.push_str(&format!(
                "\\subsection{{{}}}\n{}\n\n",
                escape_tex_atlas(&item.name),
                render_markdown_to_latex(&doc_text)
            ));
        }
    }
    let extra = collect_atlas_input_entries(atlas, base_dir);
    if !extra.is_empty() {
        tex.push_str("\\section{Input Documentation}\n");
        for e in &extra {
            tex.push_str(&format!(
                "\\subsection{{{}}}\n{}\n\n",
                escape_tex_atlas(&e.heading),
                render_markdown_to_latex(&e.body)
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

fn escape_json_atlas(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

fn summarize_atlas_snippet(text: &str) -> String {
    let clean = strip_html_tags_simple(text);
    let compact: String = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in compact.chars().enumerate() {
        if idx >= 110 {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

fn build_atlas_search_index_json(
    plan: Option<&BuildPlan>,
    extra: &[AtlasDocEntry],
    pages: &[AtlasInputPage],
) -> String {
    let mut entries = Vec::new();
    let push_entry = |entries: &mut Vec<String>, title: &str, kind: &str, url: &str, snip: &str| {
        entries.push(format!(
            "{{\"title\":\"{}\",\"kind\":\"{}\",\"url\":\"{}\",\"snippet\":\"{}\"}}",
            escape_json_atlas(title),
            escape_json_atlas(kind),
            escape_json_atlas(url),
            escape_json_atlas(&summarize_atlas_snippet(snip)),
        ));
    };

    if let Some(p) = plan {
        if let Some(module_doc) = &p.module_doc {
            push_entry(
                &mut entries,
                "Overview",
                "overview",
                "index.html#overview",
                module_doc,
            );
        }
        for item in &p.item_docs {
            let card_id = format!(
                "{}-{}",
                slugify_atlas_heading(&item.kind),
                slugify_atlas_heading(&item.name)
            );
            let doc = item
                .doc
                .as_deref()
                .map(strip_hidden_doctest_lines)
                .unwrap_or_default();
            push_entry(
                &mut entries,
                &format!("{} {}", item.kind, item.name),
                &item.kind,
                &format!("index.html#{card_id}"),
                &doc,
            );
        }
    }

    for e in extra {
        let entry_id = format!("input-{}", slugify_atlas_heading(&e.heading));
        push_entry(
            &mut entries,
            &e.heading,
            "doc",
            &format!("index.html#{entry_id}"),
            &e.body,
        );
    }

    for page in pages {
        let page_url = format!("{}.html", page.rel_stem);
        push_entry(&mut entries, &page.title, "page", &page_url, &page.markdown);
        let mut rest = page.html_body.as_str();
        while let Some(pos) = rest.find("<h2 id=\"") {
            let after = &rest[pos + 8..];
            let Some(id_end) = after.find('"') else {
                break;
            };
            let id = &after[..id_end];
            let Some(tag_close) = after[id_end..].find('>') else {
                break;
            };
            let content_start = &after[id_end + tag_close + 1..];
            let Some(h_end) = content_start.find("</h2>") else {
                break;
            };
            let heading = strip_html_tags_simple(&content_start[..h_end]);
            if !heading.is_empty() {
                push_entry(
                    &mut entries,
                    &heading,
                    "section",
                    &format!("{page_url}#{id}"),
                    &page.title,
                );
            }
            rest = &content_start[h_end + 5..];
        }
    }

    format!("[{}]", entries.join(","))
}

fn build_atlas_sidebar_html(
    atlas: &AtlasTarget,
    pages: &[AtlasInputPage],
    active_rel_stem: Option<&str>,
    root_prefix: &str,
) -> String {
    let mut nav = String::new();
    let ov_active = if active_rel_stem.is_none() {
        " active"
    } else {
        ""
    };
    nav.push_str(&format!(
        "<a class=\"atlas-nav-link{}\" href=\"{}index.html\" data-nav-label=\"overview\">Overview</a>\n",
        ov_active, root_prefix
    ));

    // Group pages by top-level directory (if any) vs root-level pages
    let mut root_pages = Vec::new();
    let mut folders: std::collections::BTreeMap<String, Vec<&AtlasInputPage>> =
        std::collections::BTreeMap::new();
    for p in pages {
        if let Some((dir, _)) = p.rel_stem.split_once('/') {
            folders.entry(dir.to_string()).or_default().push(p);
        } else {
            root_pages.push(p);
        }
    }

    for p in root_pages {
        let act = if active_rel_stem == Some(p.rel_stem.as_str()) {
            " active"
        } else {
            ""
        };
        nav.push_str(&format!(
            "<a class=\"atlas-nav-link{}\" href=\"{}{}.html\" data-nav-label=\"{}\">{}</a>\n",
            act,
            root_prefix,
            escape_html_atlas(&p.rel_stem),
            escape_html_atlas(&p.title.to_lowercase()),
            escape_html_atlas(&p.title)
        ));
    }

    for (folder, items) in folders {
        let mut group_links = String::new();
        for p in items {
            let act = if active_rel_stem == Some(p.rel_stem.as_str()) {
                " active"
            } else {
                ""
            };
            group_links.push_str(&format!(
                "<a class=\"atlas-nav-link atlas-nav-sub{}\" href=\"{}{}.html\" data-nav-label=\"{} {}\">{}</a>\n",
                act,
                root_prefix,
                escape_html_atlas(&p.rel_stem),
                escape_html_atlas(&folder.to_lowercase()),
                escape_html_atlas(&p.title.to_lowercase()),
                escape_html_atlas(&p.title)
            ));
        }
        let folder_label = {
            let mut chars = folder.chars();
            match chars.next() {
                None => folder.clone(),
                Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
            }
        };
        nav.push_str(&format!(
            "<details class=\"atlas-nav-group\" open><summary>{}</summary><div class=\"atlas-nav-children\">{}</div></details>\n",
            escape_html_atlas(&folder_label),
            group_links
        ));
    }

    let _ = atlas;
    nav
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
    let pages = collect_atlas_input_pages(atlas, base_dir);

    let mut main_html = String::new();

    if let Some(module_doc) = &plan.module_doc {
        let _ = writeln!(
            main_html,
            "<section id=\"overview\"><h2 id=\"overview-heading\">Overview</h2><div class=\"atlas-doc\">{}</div></section>",
            render_markdown_to_html(module_doc)
        );
    }

    let mut items_by_kind: HashMap<&str, Vec<_>> = HashMap::new();
    for item in &plan.item_docs {
        items_by_kind
            .entry(item.kind.as_str())
            .or_default()
            .push(item);
    }

    for (kind, title) in KIND_SECTIONS {
        let Some(items) = items_by_kind.get(kind) else {
            continue;
        };
        let sec_id = format!("sec-{}", kind);
        let _ = writeln!(
            main_html,
            "<section id=\"{}\"><h2 id=\"{}\">{}</h2>",
            sec_id,
            sec_id,
            render_inline_markdown(title)
        );
        for item in items {
            let doc = item
                .doc
                .as_deref()
                .map(strip_hidden_doctest_lines)
                .unwrap_or_else(|| "Undocumented.".to_string());
            let card_id = format!(
                "{}-{}",
                slugify_atlas_heading(&item.kind),
                slugify_atlas_heading(&item.name)
            );
            let _ = writeln!(
                main_html,
                "<article class=\"atlas-card\" id=\"{card_id}\"><h3><code>{} {}</code><a class=\"atlas-anchor\" href=\"#{card_id}\" aria-label=\"Link to {}\">#</a></h3><div class=\"atlas-doc\">{}</div><small>{}</small></article>",
                escape_html_atlas(&item.kind),
                escape_html_atlas(&item.name),
                escape_html_atlas(&item.name),
                render_markdown_to_html(&doc),
                escape_html_atlas(&item.file.replace('\\', "/"))
            );
        }
        main_html.push_str("</section>\n");
    }

    if !extra.is_empty() {
        main_html.push_str(
            "<section id=\"input-docs\"><h2 id=\"input-docs\">Input Documentation</h2>\n",
        );
        for e in &extra {
            let entry_id = format!("input-{}", slugify_atlas_heading(&e.heading));
            let _ = writeln!(
                main_html,
                "<article class=\"atlas-card\" id=\"{entry_id}\"><h3>{}<a class=\"atlas-anchor\" href=\"#{entry_id}\" aria-label=\"Link to {}\">#</a></h3><div class=\"atlas-doc\">{}</div><small>{}</small></article>",
                escape_html_atlas(&e.heading),
                escape_html_atlas(&e.heading),
                render_markdown_to_html(&e.body),
                escape_html_atlas(&e.source_file)
            );
        }
        main_html.push_str("</section>\n");
    }

    if atlas.unify_glossary && !index.symbols.is_empty() {
        main_html.push_str(
            "<section id=\"glossary\"><h2 id=\"glossary\">Unified Notation Glossary</h2><ul>\n",
        );
        for (sym, entries) in &index.symbols {
            if let Some(first) = entries.first() {
                let desc = first
                    .description
                    .as_deref()
                    .unwrap_or("Mathematical operator / symbol");
                let _ = writeln!(
                    main_html,
                    "<li><code>{}</code> — {}</li>",
                    escape_html_atlas(sym),
                    escape_html_atlas(desc)
                );
            }
        }
        main_html.push_str("</ul></section>\n");
    }

    let sidebar_nav = build_atlas_sidebar_html(atlas, &pages, None, "");
    let on_this_page = if atlas.auto_toc {
        extract_on_this_page_toc(&main_html)
    } else {
        String::new()
    };

    let search_index_json = build_atlas_search_index_json(Some(plan), &extra, &pages);

    Ok(render_atlas_html_shell(
        atlas,
        &atlas.title,
        &atlas.title,
        "Docs › Overview",
        "kollyx.klx",
        "",
        &sidebar_nav,
        &on_this_page,
        &main_html,
        &search_index_json,
        &custom_css,
    ))
}

/// Renders an individual HTML page for an input file collected from `atlas.input_dir`.
pub fn render_atlas_page_html(
    atlas: &AtlasTarget,
    page: &AtlasInputPage,
    all_pages: &[AtlasInputPage],
    base_dir: &Path,
) -> Result<String, Diagnostic> {
    render_atlas_page_html_with_plan(atlas, page, all_pages, None, base_dir)
}

/// Renders an individual HTML page with full API search index from `plan` when available.
pub fn render_atlas_page_html_with_plan(
    atlas: &AtlasTarget,
    page: &AtlasInputPage,
    all_pages: &[AtlasInputPage],
    plan: Option<&BuildPlan>,
    base_dir: &Path,
) -> Result<String, Diagnostic> {
    let custom_css = load_atlas_custom_styles(atlas, base_dir)?;
    let depth = page.rel_stem.matches('/').count();
    let root_prefix = "../".repeat(depth);
    let sidebar_nav =
        build_atlas_sidebar_html(atlas, all_pages, Some(&page.rel_stem), &root_prefix);
    let main_html = format!("<div class=\"atlas-doc\">{}</div>", page.html_body);
    let on_this_page = if atlas.auto_toc {
        extract_on_this_page_toc(&main_html)
    } else {
        String::new()
    };
    let breadcrumb = format!("Docs › {}", page.rel_stem.replace('/', " › "));
    let full_title = format!("{} — {}", page.title, atlas.title);
    let search_index_json = build_atlas_search_index_json(plan, &[], all_pages);
    Ok(render_atlas_html_shell(
        atlas,
        &full_title,
        &page.title,
        &breadcrumb,
        &page.source_file,
        &root_prefix,
        &sidebar_nav,
        &on_this_page,
        &main_html,
        &search_index_json,
        &custom_css,
    ))
}

#[allow(clippy::too_many_arguments)]
fn render_atlas_html_shell(
    atlas: &AtlasTarget,
    head_title: &str,
    page_heading: &str,
    breadcrumb: &str,
    source_file: &str,
    root_prefix: &str,
    sidebar_nav: &str,
    on_this_page: &str,
    main_html: &str,
    search_index_json: &str,
    styles: &LoadedAtlasStyles,
) -> String {
    let mode_buttons: String = atlas
        .modes
        .iter()
        .map(|m| {
            format!(
                "<button type=\"button\" class=\"atlas-btn\" onclick=\"setAtlasMode('{}')\">{}</button>",
                escape_html_atlas(m),
                escape_html_atlas(m)
            )
        })
        .collect::<Vec<_>>()
        .join(" ");

    let right_toc = if atlas.auto_toc && !on_this_page.is_empty() {
        format!(
            "<aside class=\"atlas-right\"><div class=\"atlas-onthispage\"><h3>On this page</h3><ul>{}</ul></div></aside>",
            on_this_page
        )
    } else {
        "<aside class=\"atlas-right\"></aside>".to_string()
    };

    format!(
        r#"<!doctype html>
<html lang="en" data-theme="{default_mode}" data-atlas-theme="{theme}">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<link rel="icon" type="image/png" href="data:image/png;base64,{favicon_b64}" />
<title>{head_title}</title>
<script>
window.MathJax = {{
  tex: {{
    inlineMath: [['$', '$'], ['\\(', '\\)']],
    displayMath: [['$$', '$$'], ['\\[', '\\]']]
  }}
}};
</script>
<script defer src="https://cdn.jsdelivr.net/npm/mathjax@3/es5/tex-chtml.js"></script>
<style>
:root {{
  --bg: #ffffff;
  --surface: #f8fafc;
  --surface-2: #f1f5f9;
  --fg: #0f172a;
  --muted: #64748b;
  --border: #e2e8f0;
  --accent: #6366f1;
  --accent-soft: rgba(99, 102, 241, 0.12);
  --code-pill-bg: rgba(99, 102, 241, 0.10);
  --code-pill-fg: #4338ca;
  --tok-kw: #7c3aed;
  --tok-type: #0369a1;
  --tok-str: #047857;
  --tok-num: #b45309;
  --tok-cmt: #64748b;
  --tok-prop: #4338ca;
}}
:root[data-theme="dark"] {{
  --bg: #0b0d12;
  --surface: #11141b;
  --surface-2: #161a23;
  --fg: #e2e8f0;
  --muted: #94a3b8;
  --border: #1e2430;
  --accent: #818cf8;
  --accent-soft: rgba(129, 140, 248, 0.14);
  --code-pill-bg: rgba(99, 102, 241, 0.18);
  --code-pill-fg: #a5b4fc;
  --tok-kw: #c084fc;
  --tok-type: #38bdf8;
  --tok-str: #34d399;
  --tok-num: #fbbf24;
  --tok-cmt: #64748b;
  --tok-prop: #a5b4fc;
}}
* {{ box-sizing: border-box; }}
body {{ margin: 0; font-family: Inter, system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--fg); line-height: 1.65; }}
.atlas-topbar {{
  position: sticky; top: 0; z-index: 30;
  display: flex; justify-content: space-between; align-items: center;
  height: 56px; padding: 0 1.5rem;
  background: var(--bg); border-bottom: 1px solid var(--border);
}}
.atlas-brand {{ display: flex; align-items: center; gap: 0.75rem; font-weight: 700; font-size: 1rem; color: var(--fg); text-decoration: none; }}
.atlas-logo {{ height: 26px; width: auto; display: block; }}
.atlas-logo-dark {{ display: none; }}
:root[data-theme="dark"] .atlas-logo-light {{ display: none; }}
:root[data-theme="dark"] .atlas-logo-dark {{ display: block; }}
.atlas-badge {{ font-size: 0.68rem; font-weight: 600; letter-spacing: 0.06em; padding: 0.15rem 0.5rem; border-radius: 6px; border: 1px solid var(--border); background: var(--surface); color: var(--code-pill-fg); }}
.atlas-top-actions {{ display: flex; align-items: center; gap: 0.5rem; }}
.atlas-btn {{
  display: inline-flex; align-items: center; gap: 0.35rem;
  padding: 0.35rem 0.7rem; border-radius: 6px; font-size: 0.8rem; font-weight: 500;
  border: 1px solid var(--border); background: var(--surface); color: var(--fg);
  cursor: pointer; text-decoration: none;
}}
.atlas-btn:hover {{ border-color: var(--accent); }}
.atlas-shell {{
  display: grid; grid-template-columns: 260px minmax(0, 1fr) 220px;
  max-width: 1440px; margin: 0 auto; min-height: calc(100vh - 56px);
}}
.atlas-left {{
  position: sticky; top: 56px; height: calc(100vh - 56px); overflow-y: auto;
  padding: 1.25rem 1rem; border-right: 1px solid var(--border);
}}
.atlas-filter {{
  width: 100%; padding: 0.5rem 0.75rem; margin-bottom: 1rem;
  border-radius: 6px; border: 1px solid var(--border);
  background: var(--surface); color: var(--fg); font-size: 0.85rem; outline: none;
}}
.atlas-filter:focus {{ border-color: var(--accent); }}
.atlas-search-results {{ display: flex; flex-direction: column; gap: 0.3rem; margin-bottom: 0.85rem; max-height: 50vh; overflow-y: auto; border: 1px solid var(--border); border-radius: 8px; padding: 0.35rem; background: var(--bg); }}
.atlas-search-results[hidden] {{ display: none; }}
.atlas-search-item {{ display: flex; flex-direction: column; gap: 0.15rem; padding: 0.45rem 0.55rem; border-radius: 6px; text-decoration: none; color: var(--fg); }}
.atlas-search-item:hover {{ background: var(--accent-soft); }}
.atlas-search-head {{ display: flex; align-items: center; gap: 0.4rem; }}
.atlas-search-kind {{ font-size: 0.68rem; text-transform: uppercase; font-weight: 700; padding: 0.08rem 0.35rem; border-radius: 4px; background: var(--code-pill-bg); color: var(--code-pill-fg); }}
.atlas-search-title {{ font-size: 0.84rem; font-weight: 600; }}
.atlas-search-snippet {{ font-size: 0.76rem; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }}
.atlas-search-empty {{ font-size: 0.8rem; color: var(--muted); padding: 0.45rem 0.55rem; }}
.atlas-nav-link {{
  display: block; padding: 0.38rem 0.65rem; border-radius: 6px;
  color: var(--muted); text-decoration: none; font-size: 0.875rem; margin-bottom: 2px;
  overflow-wrap: anywhere;
}}
.atlas-nav-link:hover {{ color: var(--fg); background: var(--surface); }}
.atlas-nav-link.active {{ color: var(--fg); background: var(--accent-soft); font-weight: 600; }}
.atlas-nav-group {{ margin: 0.35rem 0; }}
.atlas-nav-group summary {{
  cursor: pointer; padding: 0.38rem 0.65rem; font-size: 0.875rem; font-weight: 500;
  color: var(--muted); list-style: none; border-radius: 6px;
}}
.atlas-nav-group summary:hover {{ color: var(--fg); }}
.atlas-nav-children {{ padding-left: 0.75rem; border-left: 1px solid var(--border); margin-left: 0.65rem; }}
.atlas-center {{ min-width: 0; padding: 2rem 3rem; max-width: 880px; width: 100%; margin: 0 auto; }}
.atlas-page-meta {{ display: flex; justify-content: space-between; align-items: flex-start; flex-wrap: wrap; gap: 1rem; }}
.atlas-breadcrumb {{ font-size: 0.8rem; color: var(--muted); margin-bottom: 0.25rem; overflow-wrap: anywhere; }}
.atlas-source-path {{ font-family: ui-monospace, SFMono-Regular, monospace; font-size: 0.75rem; color: var(--muted); overflow-wrap: anywhere; }}
.atlas-page-title {{ font-size: 2.15rem; line-height: 1.2; margin: 0.5rem 0 1.25rem; padding-bottom: 1rem; border-bottom: 1px solid var(--border); }}
.atlas-right {{ position: sticky; top: 56px; height: calc(100vh - 56px); overflow-y: auto; padding: 1.75rem 1.25rem; }}
.atlas-onthispage h3 {{ font-size: 0.78rem; text-transform: uppercase; letter-spacing: 0.05em; color: var(--muted); margin: 0 0 0.75rem; }}
.atlas-onthispage ul {{ list-style: none; padding: 0; margin: 0; border-left: 1px solid var(--border); }}
.atlas-onthispage li a {{ display: block; padding: 0.25rem 0 0.25rem 0.85rem; font-size: 0.82rem; color: var(--muted); text-decoration: none; }}
.atlas-onthispage li a:hover {{ color: var(--accent); }}
.atlas-card {{ background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 1rem 1.25rem; margin-bottom: 1rem; }}
.atlas-card h3 {{ display: flex; align-items: center; gap: 0.45rem; margin-top: 0; }}
.atlas-anchor {{ opacity: 0; color: var(--muted); text-decoration: none; font-weight: 400; font-size: 0.9em; transition: opacity 0.15s ease; }}
.atlas-card h3:hover .atlas-anchor, .atlas-anchor:focus {{ opacity: 1; color: var(--accent); text-decoration: none; }}
.atlas-doc h2 {{ margin-top: 2rem; font-size: 1.35rem; }}
.atlas-doc h3 {{ margin-top: 1.4rem; font-size: 1.1rem; }}
.atlas-doc a {{ color: var(--accent); text-decoration: none; }}
.atlas-doc a:hover {{ text-decoration: underline; }}
.atlas-doc code {{ background: var(--code-pill-bg); color: var(--code-pill-fg); padding: 0.14rem 0.4rem; border-radius: 4px; font-size: 0.88em; font-family: ui-monospace, SFMono-Regular, monospace; }}
.atlas-codeblock {{ background: var(--surface); border: 1px solid var(--border); border-radius: 8px; overflow: hidden; margin: 1rem 0; }}
.atlas-codehead {{ display: flex; align-items: center; gap: 0.5rem; padding: 0.45rem 0.85rem; background: var(--surface-2); border-bottom: 1px solid var(--border); }}
.atlas-dots {{ display: inline-flex; gap: 5px; margin-right: 0.35rem; }}
.atlas-dots i {{ width: 9px; height: 9px; border-radius: 50%; background: var(--border); display: inline-block; }}
.atlas-lang {{ font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); margin-right: auto; }}
.atlas-copy-btn {{ background: transparent; border: 1px solid var(--border); color: var(--muted); border-radius: 5px; padding: 0.15rem 0.5rem; font-size: 0.72rem; cursor: pointer; }}
.atlas-copy-btn:hover {{ color: var(--fg); border-color: var(--accent); }}
.atlas-codeblock pre {{ margin: 0; padding: 0.9rem 1rem; overflow-x: auto; background: transparent; }}
.atlas-codeblock pre code {{ background: transparent; color: var(--fg); padding: 0; font-size: 0.86rem; }}
.atlas-eval-output {{ margin: -0.5rem 0 1rem; padding: 0.85rem 1rem; border: 1px solid var(--border); border-left: 4px solid #1a7f37; border-radius: 0 0 8px 8px; background: var(--surface); display: flex; flex-direction: column; gap: 0.5rem; }}
.atlas-eval-plot svg {{ max-width: 100%; height: auto; display: block; }}
.atlas-eval-frag {{ font-size: 0.88rem; }}
.atlas-eval-name {{ font-weight: 700; color: var(--accent); }}
.atlas-eval-error {{ margin: -0.5rem 0 1rem; padding: 0.75rem 1rem; border: 1px solid #cf222e; border-radius: 0 0 8px 8px; background: rgba(207, 34, 46, 0.08); color: #cf222e; font-size: 0.85rem; }}
.tok-kw {{ color: var(--tok-kw); font-weight: 600; }}
.tok-type {{ color: var(--tok-type); }}
.tok-str {{ color: var(--tok-str); }}
.tok-num {{ color: var(--tok-num); }}
.tok-cmt {{ color: var(--tok-cmt); font-style: italic; }}
.tok-prop {{ color: var(--tok-prop); }}
.atlas-doc blockquote {{ border-left: 3px solid var(--accent); margin: 0.85rem 0; padding: 0.25rem 1rem; color: var(--muted); }}
.atlas-callout {{ border-left: 4px solid var(--accent); border-radius: 6px; margin: 1rem 0; padding: 0.75rem 1rem; background: rgba(127, 127, 127, 0.08); }}
.atlas-callout-title {{ display: flex; align-items: center; gap: 0.45rem; font-weight: 700; font-size: 0.85rem; letter-spacing: 0.02em; text-transform: uppercase; margin-bottom: 0.35rem; }}
.atlas-callout-title svg {{ flex-shrink: 0; }}
.atlas-callout-body > :first-child {{ margin-top: 0; }}
.atlas-callout-body > :last-child {{ margin-bottom: 0; }}
.atlas-callout-note {{ border-left-color: #0969da; background: rgba(9, 105, 218, 0.08); }}
.atlas-callout-note .atlas-callout-title {{ color: #0969da; }}
.atlas-callout-tip {{ border-left-color: #1a7f37; background: rgba(26, 127, 55, 0.08); }}
.atlas-callout-tip .atlas-callout-title {{ color: #1a7f37; }}
.atlas-callout-important {{ border-left-color: #8250df; background: rgba(130, 80, 223, 0.08); }}
.atlas-callout-important .atlas-callout-title {{ color: #8250df; }}
.atlas-callout-warning {{ border-left-color: #9a6700; background: rgba(154, 103, 0, 0.10); }}
.atlas-callout-warning .atlas-callout-title {{ color: #9a6700; }}
.atlas-callout-caution {{ border-left-color: #cf222e; background: rgba(207, 34, 46, 0.09); }}
.atlas-callout-caution .atlas-callout-title {{ color: #cf222e; }}
.atlas-doc table {{ border-collapse: collapse; display: block; overflow-x: auto; max-width: 100%; width: max-content; min-width: 100%; margin: 1rem 0; }}
.atlas-doc th, .atlas-doc td {{ border: 1px solid var(--border); padding: 0.5rem 0.75rem; text-align: left; }}
.atlas-math {{ overflow-x: auto; padding: 0.4rem 0; }}
.mermaid {{ margin: 1rem 0; text-align: center; }}
@media (max-width: 1100px) {{
  .atlas-shell {{ grid-template-columns: 240px minmax(0, 1fr); }}
  .atlas-right {{ display: none; }}
}}
@media (max-width: 780px) {{
  .atlas-topbar {{ height: auto; min-height: 56px; padding: 0.6rem 1rem; flex-wrap: wrap; gap: 0.5rem; }}
  .atlas-shell {{ grid-template-columns: 1fr; }}
  .atlas-left {{ position: static; height: auto; max-height: 45vh; border-right: none; border-bottom: 1px solid var(--border); }}
  .atlas-center {{ padding: 1.25rem; }}
}}
{custom_css}
</style>
{remote_links_html}</head>
<body>
<header class="atlas-topbar">
  <a class="atlas-brand" href="{root_prefix}index.html">
    <img class="atlas-logo atlas-logo-light" src="data:image/png;base64,{logo_light_b64}" alt="Atlas" />
    <img class="atlas-logo atlas-logo-dark" src="data:image/png;base64,{logo_dark_b64}" alt="Atlas" />
    <span>{atlas_title}</span>
    <span class="atlas-badge">DOCS</span>
  </a>
  <div class="atlas-top-actions">
    {mode_buttons}
    <a class="atlas-btn" href="{root_prefix}index.html">← Home</a>
  </div>
</header>
<div class="atlas-shell">
  <aside class="atlas-left">
    <input type="search" class="atlas-filter" placeholder="Search symbols & docs... (/)" oninput="filterAtlasNav(this.value)" onkeydown="if(event.key==='Enter'){{const first=document.querySelector('#atlas-search-results .atlas-search-item');if(first){{window.location.href=first.getAttribute('href');}}}}" />
    <div id="atlas-search-results" class="atlas-search-results" hidden></div>
    <nav id="atlas-sidebar-nav">{sidebar_nav}</nav>
  </aside>
  <main class="atlas-center">
    <div class="atlas-page-meta">
      <div>
        <div class="atlas-breadcrumb">{breadcrumb}</div>
        <div class="atlas-source-path">{source_file}</div>
      </div>
      <button type="button" class="atlas-btn" onclick="copyAtlasPage(this)">Copy page</button>
    </div>
    <h1 class="atlas-page-title">{page_heading}</h1>
    {main_html}
  </main>
  {right_toc}
</div>
<script id="atlas-search-index" type="application/json">{search_index_json}</script>
<script>
const __atlasRootPrefix = "{root_prefix}";
let __atlasSearchIndex = null;
function getAtlasSearchIndex() {{
  if (__atlasSearchIndex !== null) return __atlasSearchIndex;
  try {{
    const raw = document.getElementById('atlas-search-index')?.textContent || '[]';
    __atlasSearchIndex = JSON.parse(raw);
  }} catch (_) {{
    __atlasSearchIndex = [];
  }}
  return __atlasSearchIndex;
}}
function formatAtlasSearchParam(q) {{
  const colonIdx = q.indexOf(':');
  if (colonIdx > 0) {{
    const prefix = q.slice(0, colonIdx).trim().toLowerCase();
    const rest = q.slice(colonIdx + 1).trim();
    if (/^[a-z]+$/.test(prefix)) {{
      return prefix + ':' + encodeURIComponent(rest);
    }}
  }}
  return encodeURIComponent(q);
}}
document.addEventListener('keydown', (e) => {{
  if (e.key === '/' && !['INPUT', 'TEXTAREA'].includes(document.activeElement?.tagName || '')) {{
    e.preventDefault();
    document.querySelector('.atlas-filter')?.focus();
  }}
}});
window.filterAtlasNav = (q, skipUrlSync) => {{
  const raw = (q || '').trim();
  const needle = raw.toLowerCase();
  let kindFilter = '';
  let term = needle;
  const colonIdx = needle.indexOf(':');
  if (colonIdx > 0) {{
    const pfx = needle.slice(0, colonIdx).trim();
    if (/^[a-z]+$/.test(pfx)) {{
      kindFilter = pfx;
      term = needle.slice(colonIdx + 1).trim();
    }}
  }}
  if (!skipUrlSync && window.history?.replaceState) {{
    const nextUrl = raw
      ? window.location.pathname + '?q=' + formatAtlasSearchParam(raw) + window.location.hash
      : window.location.pathname + window.location.hash;
    window.history.replaceState(null, '', nextUrl);
  }}
  document.querySelectorAll('#atlas-sidebar-nav .atlas-nav-link').forEach((el) => {{
    const label = el.dataset.navLabel || el.textContent.toLowerCase();
    el.style.display = (!term || label.includes(term)) ? '' : 'none';
  }});
  const box = document.getElementById('atlas-search-results');
  if (!box) return;
  if (!needle) {{
    box.hidden = true;
    box.replaceChildren();
    return;
  }}
  const matches = getAtlasSearchIndex()
    .filter((item) => {{
      if (kindFilter && item.kind.toLowerCase() !== kindFilter) return false;
      if (!term) return true;
      const hay = (item.title + ' ' + item.kind + ' ' + item.snippet).toLowerCase();
      return hay.includes(term);
    }})
    .slice(0, 12);
  box.replaceChildren();
  if (matches.length === 0) {{
    const empty = document.createElement('div');
    empty.className = 'atlas-search-empty';
    empty.textContent = 'No matching symbols or pages.';
    box.appendChild(empty);
  }} else {{
    for (const item of matches) {{
      const a = document.createElement('a');
      a.className = 'atlas-search-item';
      a.href = __atlasRootPrefix + item.url;
      const head = document.createElement('div');
      head.className = 'atlas-search-head';
      const kind = document.createElement('span');
      kind.className = 'atlas-search-kind';
      kind.textContent = item.kind;
      const title = document.createElement('span');
      title.className = 'atlas-search-title';
      title.textContent = item.title;
      head.append(kind, title);
      a.appendChild(head);
      if (item.snippet) {{
        const snip = document.createElement('div');
        snip.className = 'atlas-search-snippet';
        snip.textContent = item.snippet;
        a.appendChild(snip);
      }}
      box.appendChild(a);
    }}
  }}
  box.hidden = false;
}};
window.copyAtlasCode = (btn) => {{
  const code = btn.closest('.atlas-codeblock')?.querySelector('code')?.textContent || '';
  navigator.clipboard?.writeText(code);
  const prev = btn.textContent;
  btn.textContent = 'Copied';
  setTimeout(() => {{ btn.textContent = prev; }}, 1200);
}};
window.copyAtlasPage = (btn) => {{
  const text = document.querySelector('.atlas-center')?.innerText || '';
  navigator.clipboard?.writeText(text);
  const prev = btn.textContent;
  btn.textContent = 'Copied!';
  setTimeout(() => {{ btn.textContent = prev; }}, 1200);
}};
</script>
<script type="module">
import mermaid from 'https://cdn.jsdelivr.net/npm/mermaid@11/dist/mermaid.esm.min.mjs';
const nodes = Array.from(document.querySelectorAll('.mermaid'));
nodes.forEach((n, idx) => {{ n.dataset.src = n.textContent; n.id = 'atlas-mmd-' + idx; }});
async function renderMermaid() {{
  const dark = document.documentElement.getAttribute('data-theme') === 'dark';
  mermaid.initialize({{ startOnLoad: false, theme: dark ? 'dark' : 'default' }});
  for (const n of nodes) {{
    n.removeAttribute('data-processed');
    n.textContent = n.dataset.src || '';
  }}
  if (nodes.length > 0) await mermaid.run({{ nodes }});
}}
window.setAtlasMode = (mode) => {{
  document.documentElement.setAttribute('data-theme', mode);
  renderMermaid();
}};
renderMermaid();
</script>
</body>
</html>
"#,
        default_mode = escape_html_atlas(&atlas.default_mode),
        theme = escape_html_atlas(&atlas.theme),
        head_title = escape_html_atlas(head_title),
        favicon_b64 = crate::atlas_assets::ATLAS_FAVICON_B64,
        logo_light_b64 = crate::atlas_assets::ATLAS_LOGO_LIGHT_B64,
        logo_dark_b64 = crate::atlas_assets::ATLAS_LOGO_DARK_B64,
        atlas_title = escape_html_atlas(&atlas.title),
        page_heading = escape_html_atlas(page_heading),
        breadcrumb = escape_html_atlas(breadcrumb),
        source_file = escape_html_atlas(source_file),
        root_prefix = escape_html_atlas(root_prefix),
        custom_css = styles.inline_css,
        remote_links_html = styles.remote_links_html,
        mode_buttons = mode_buttons,
        sidebar_nav = sidebar_nav,
        right_toc = right_toc,
        main_html = main_html,
        search_index_json = search_index_json,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use klx_eval::{EvalContext, Evaluator};
    use klx_syntax::parse_str;

    /// Creates a directory symlink (a junction-like link on Windows). Returns `false` when the
    /// OS refuses (e.g. Windows without Developer Mode), so link tests skip instead of failing.
    pub(crate) fn try_symlink_dir(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
        #[cfg(windows)]
        {
            // Junctions need no privilege, unlike symlinks (Developer Mode), and are the
            // link an untrusted project is most likely to ship on Windows.
            std::os::windows::fs::symlink_dir(target, link).is_ok()
                || std::process::Command::new("cmd")
                    .arg("/C")
                    .arg("mklink")
                    .arg("/J")
                    .arg(link)
                    .arg(target)
                    .output()
                    .is_ok_and(|o| o.status.success())
        }
    }

    fn fresh_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn atlas_dirs_must_stay_inside_the_project() {
        let project = fresh_dir("klx_atlas_confine_lexical");
        assert!(confine_atlas_dir(&project, "docs/atlas", "out_dir").is_ok());
        assert!(confine_atlas_dir(&project, "./docs", "input_dir").is_ok());
        for bad in ["../outside", "docs/../../outside", "/etc", "", "."] {
            assert!(
                confine_atlas_dir(&project, bad, "out_dir").is_err(),
                "accepted `{bad}`"
            );
        }
        #[cfg(windows)]
        for bad in ["C:/Windows", "C:relative", r"\\server\share\x", r"\rooted"] {
            assert!(
                confine_atlas_dir(&project, bad, "out_dir").is_err(),
                "accepted `{bad}`"
            );
        }
        let _ = fs::remove_dir_all(&project);
    }

    #[test]
    fn atlas_dirs_reject_symlinks_that_leave_the_project() {
        let root = fresh_dir("klx_atlas_confine_symlink");
        let project = root.join("project");
        let outside = root.join("outside");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&outside).unwrap();
        if !try_symlink_dir(&outside, &project.join("escape")) {
            eprintln!("skipping: symlinks unavailable on this system");
            return;
        }
        assert!(confine_atlas_dir(&project, "escape", "out_dir").is_err());
        assert!(confine_atlas_dir(&project, "escape/sub/deeper", "out_dir").is_err());
        assert!(confine_atlas_dir(&project, "escape", "input_dir").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn input_scan_skips_links_and_terminates_on_cycles() {
        let root = fresh_dir("klx_atlas_scan_cycle");
        let docs = root.join("docs");
        fs::create_dir_all(docs.join("nested")).unwrap();
        fs::write(docs.join("nested/page.md"), "# Page").unwrap();
        let outside = root.join("secret");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("leak.md"), "# Leak").unwrap();

        let linked = try_symlink_dir(&docs, &docs.join("nested").join("loop"))
            && try_symlink_dir(&outside, &docs.join("leak"));
        let mut files = Vec::new();
        collect_dir_files(&docs, &mut files);
        assert_eq!(
            files,
            vec![docs.join("nested").join("page.md")],
            "{files:?}"
        );
        if !linked {
            eprintln!("note: symlinks unavailable; only the plain walk was checked");
        }
        let _ = fs::remove_dir_all(&root);
    }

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
        assert_eq!(
            find("prelude", "global").as_deref(),
            Some("Global macros.\nSpans two lines.")
        );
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
        assert_eq!(
            cases.len(),
            5,
            "tex block must be ignored, expected 5 klx doctests"
        );
        assert!(cases[0].code.starts_with("let hidden_base = 3;"));
        assert!(cases[2].should_fail);
        assert!(cases[3].no_run);
        assert!(cases[4].ignore);

        let rendered =
            strip_hidden_doctest_lines("```klx\n# let hidden_base = 3;\nassert_eq(3, 3);\n```");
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
        fs::write(
            dir.join("custom.css"),
            "body { border-top: 4px solid #ff00aa; }",
        )
        .unwrap();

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
        assert!(!artifacts.iter().any(|a| a.kind == "atlas-latex"));
        assert!(!dir.join("docs/atlas/function_name.tex").exists());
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
    styles: ["custom.css", "https://cdn.example.com/atlas-theme.css"];
    outputs: [web-paper];
    out_dir: "docs/custom_atlas/";
}
"#;
        let prog_custom = parse_str(src_custom, "kollyx.klx").unwrap();
        let ev_custom = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx");
        let plan_custom = ev_custom.eval_program(&prog_custom).unwrap();
        let res_custom =
            klx_resolve::resolve_plan(&plan_custom, src_custom, "kollyx.klx", &dir, true).unwrap();
        let (index_custom, diags_custom) = klx_analyze::analyze_plan(&plan_custom, &dir).unwrap();
        assert!(diags_custom.iter().all(|d| d.code != "W0322"));
        crate::compile_all_targets(&plan_custom, &index_custom, &res_custom, &dir, None).unwrap();
        let custom_html = fs::read_to_string(dir.join("docs/custom_atlas/index.html")).unwrap();
        assert!(custom_html.contains("border-top: 4px solid #ff00aa"));
        assert!(custom_html.contains(
            r#"<link rel="stylesheet" href="https://cdn.example.com/atlas-theme.css" />"#
        ));

        // 4. missing style file emits W0322 warning without failing the build
        let src_missing_file = r#"
atlas warn_atlas {
    title: "Warn Atlas";
    theme: "custom";
    styles: ["does_not_exist.css"];
    outputs: [web-paper];
    out_dir: "docs/warn_atlas/";
}
"#;
        let prog_warn = parse_str(src_missing_file, "kollyx.klx").unwrap();
        let ev_warn = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx");
        let plan_warn = ev_warn.eval_program(&prog_warn).unwrap();
        let res_warn =
            klx_resolve::resolve_plan(&plan_warn, src_missing_file, "kollyx.klx", &dir, true)
                .unwrap();
        let (index_warn, _) = klx_analyze::analyze_plan(&plan_warn, &dir).unwrap();
        crate::compile_all_targets(&plan_warn, &index_warn, &res_warn, &dir, None).unwrap();
        let TargetIr::Atlas(ref atlas_warn) = plan_warn.targets[0] else {
            panic!("expected atlas")
        };
        let warnings = collect_missing_atlas_styles(atlas_warn, &dir).unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("W0322"));
        assert!(warnings[0].contains("does_not_exist.css"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atlas_renders_markdown_mermaid_and_mathjax() {
        let dir = std::env::temp_dir().join(format!("klx_atlas_rich_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("docs")).unwrap();
        fs::write(
            dir.join("docs/arch.md"),
            "# Architecture\n\n**Flow** with $E = mc^2$:\n\n```mermaid\nflowchart LR\n  A[Docstrings] --> B[Atlas]\n```\n\n$$\n\\int_0^1 x^2\\,dx = \\frac{1}{3}\n$$\n\n- Item one\n- [Docs](https://example.com)\n",
        )
        .unwrap();

        let src = r#"
/// Computes **square** $x^2$.
fn sq(x: int) {
    return x * x;
}

atlas rich_atlas {
    title: "Rich Atlas";
    outputs: [pdf, tex-file, web-paper];
    input_dir: "docs/";
    out_dir: "dist/rich/";
}
"#;
        let program = parse_str(src, "kollyx.klx").unwrap();
        let ev = Evaluator::new(EvalContext::default(), &dir, "kollyx.klx");
        let plan = ev.eval_program(&program).unwrap();
        let res = klx_resolve::resolve_plan(&plan, src, "kollyx.klx", &dir, true).unwrap();
        let (index, _) = klx_analyze::analyze_plan(&plan, &dir).unwrap();
        crate::compile_all_targets(&plan, &index, &res, &dir, None).unwrap();

        let tex = fs::read_to_string(dir.join("dist/rich/rich_atlas.tex")).unwrap();
        assert!(tex.contains(r"\subsubsection*{Architecture}"));
        assert!(tex.contains(r"\textbf{Flow}"));
        assert!(tex.contains("$E = mc^2$"));
        assert!(tex.contains(r"\textbf{[Mermaid Diagram]}"));
        assert!(tex.contains(r"\begin{itemize}"));
        assert!(!tex.contains(r"\bibliography{generated/refs}"));
        assert!(tex.contains(r"\emergencystretch 3em"));
        assert!(dir.join("dist/rich/rich_atlas.pdf").exists());

        // Per-file outputs generated from `input_dir` (`docs/arch.md`)
        assert!(dir.join("dist/rich/arch.md").exists());
        assert!(dir.join("dist/rich/arch.tex").exists());
        assert!(dir.join("dist/rich/arch.pdf").exists());
        let page_html = fs::read_to_string(dir.join("dist/rich/arch.html")).unwrap();
        assert!(page_html.contains(r#"<h1 id="architecture">Architecture</h1>"#));
        assert!(page_html.contains("index.html"));

        let html = fs::read_to_string(dir.join("dist/rich/index.html")).unwrap();
        assert!(html.contains(r#"<h1 id="architecture">Architecture</h1>"#));
        assert!(html.contains("Search symbols & docs..."));
        assert!(html.contains("Copy page"));
        assert!(html.contains("On this page"));
        assert!(html.contains("<strong>Flow</strong>"));
        assert!(html.contains("<strong>square</strong>"));
        assert!(html.contains(r#"<div class="mermaid">"#));
        assert!(html.contains("A[Docstrings] --&gt; B[Atlas]"));
        assert!(html.contains("$E = mc^2$"));
        assert!(html.contains(r#"<div class="atlas-math">"#));
        assert!(html.contains(r#"\int_0^1 x^2\,dx = \frac{1}{3}"#));
        assert!(html.contains("<ul>"));
        assert!(html.contains(r#"<a href="https://example.com">Docs</a>"#));
        assert!(html.contains("window.MathJax"));
        assert!(html.contains("tex-chtml.js"));
        assert!(html.contains("mermaid.esm.min.mjs"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atlas_highlights_klx_kxp_kxs_css_and_handles_nested_fences() {
        let md = "````klx\n// comment\npaper demo {\n    title: \"Hi\";\n}\n```tex\n\\alpha\n```\n````\n\n```kxp\nimport \"std:quot\";\nclaim c: True => True.intro;\n```\n\n```kxs\n@theme custom {\n    color: #6366f1;\n}\n```\n\n```css\n:root { --accent: #818cf8; }\n```\n";
        let html = render_markdown_to_html(md);
        assert!(html.contains(r#"class="language-klx""#));
        assert!(html.contains(r#"<span class="tok-kw">paper</span>"#));
        assert!(html.contains(r#"<span class="tok-cmt">// comment</span>"#));
        assert!(html.contains(r#"<span class="tok-str">&quot;Hi&quot;</span>"#));
        assert!(html.contains("\\alpha"));
        assert!(html.contains(r#"class="language-kxp""#));
        assert!(html.contains(r#"<span class="tok-kw">claim</span>"#));
        assert!(html.contains(r#"class="language-kxs""#));
        assert!(html.contains(r#"<span class="tok-prop">@theme</span>"#));
        assert!(html.contains(r#"<span class="tok-num">#6366f1</span>"#));
        assert!(html.contains(r#"class="language-css""#));
        assert!(html.contains(r#"<span class="tok-prop">--accent</span>"#));
    }

    #[test]
    fn publishes_and_consumes_atlas_css_and_kxs_theme_packages_via_vellyum() {
        let base = std::env::temp_dir().join(format!("klx_atlas_pkg_theme_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let reg_dir = base.join("registry");
        let theme_src_dir = base.join("theme_pkg");
        let kxs_src_dir = base.join("kxs_pkg");
        let keys_dir = base.join("keys");
        let consumer_dir = base.join("consumer");
        fs::create_dir_all(&reg_dir).unwrap();
        fs::create_dir_all(theme_src_dir.join("styles")).unwrap();
        fs::create_dir_all(&kxs_src_dir).unwrap();
        fs::create_dir_all(&consumer_dir).unwrap();

        let (kp, _, _) = crate::pm::generate_and_save_pqc_keypair(&keys_dir).unwrap();

        let publish_pkg = |dir: &Path, klx_src: &str| {
            let klx_file = dir.join("kollyx.klx");
            fs::write(&klx_file, klx_src).unwrap();
            let prog = parse_str(klx_src, "kollyx.klx").unwrap();
            let plan = Evaluator::new(EvalContext::default(), dir, "kollyx.klx")
                .eval_program(&prog)
                .unwrap();
            let res = klx_resolve::resolve_plan(&plan, klx_src, "kollyx.klx", dir, true).unwrap();
            let (idx, _) = klx_analyze::analyze_plan(&plan, dir).unwrap();
            crate::pm::publish_project(
                &klx_file,
                &plan,
                &idx,
                &res,
                dir,
                &crate::pm::PublishOptions {
                    registry: crate::pm::KpmRegistry::LocalDir(reg_dir.clone()),
                    mirrors: Vec::new(),
                    kind_override: None,
                    hash_alg: klx_resolve::HashAlgorithm::Blake3,
                    token: None,
                    signing_key: Some(kp.secret_key),
                    encrypt_for: Vec::new(),
                    dry_run: false,
                },
            )
            .unwrap()
        };

        // 1. Publish scoped CSS theme package `@acme/nome-tema@1.0.0` signed with SLH-DSA
        let theme_klx = "package @acme/nome-tema {\n    version: \"1.0.0\";\n    description: \"Atlas CSS theme\";\n    license: \"MIT\";\n}\n";
        fs::write(
            theme_src_dir.join("styles/atlas-theme.css"),
            ":root { --accent: #ec4899; }\n",
        )
        .unwrap();
        let pub_rep = publish_pkg(&theme_src_dir, theme_klx);
        assert_eq!(pub_rep.entry.name, "@acme/nome-tema");
        assert!(pub_rep.entry.pqc_sig.is_some());

        // 2. Publish KXS-only theme package `kxs-tema@1.0.0`
        let kxs_klx = "package kxs-tema {\n    version: \"1.0.0\";\n    description: \"Atlas KXS theme\";\n    license: \"MIT\";\n}\n";
        fs::write(
            kxs_src_dir.join("theme.kxs"),
            "page { background: #fffbeb; color: #1f2937; accent-color: #d97706; }\n:dark page { background: #1c1917; color: #fafaf9; }\n",
        )
        .unwrap();
        publish_pkg(&kxs_src_dir, kxs_klx);

        // 3. Install both theme packages into consumer project
        let install_opts = crate::pm::InstallOptions {
            trust_store_path: Some(base.join("trusted_keys.toml")),
            require_pqc: true,
            ..crate::pm::InstallOptions::default()
        };
        let reg = [crate::pm::KpmRegistry::LocalDir(reg_dir)];
        crate::pm::install_packages_with_options(
            Some("@acme/nome-tema:1.0.0"),
            None,
            &reg,
            &consumer_dir,
            &install_opts,
        )
        .unwrap();
        assert!(
            consumer_dir
                .join(".kollyx/packages/@acme/nome-tema/1.0.0/styles/atlas-theme.css")
                .is_file()
        );
        crate::pm::install_packages_with_options(
            Some("kxs-tema@1.0.0"),
            None,
            &reg,
            &consumer_dir,
            &install_opts,
        )
        .unwrap();

        // 4. Build Atlas targets using `theme: "pkg:nome-tema@1.0.0"` and `theme: "pkg:kxs-tema@1.0.0"`
        let consumer_klx = r#"
/// Demo fn.
fn hello(x: int) { return x; }

atlas css_docs {
    title: "CSS Pkg Docs";
    theme: "pkg:@acme/nome-tema:1.0.0";
    outputs: [web-paper];
    out_dir: "dist/css_docs/";
}

atlas kxs_docs {
    title: "KXS Pkg Docs";
    theme: "pkg:kxs-tema@1.0.0";
    outputs: [web-paper];
    out_dir: "dist/kxs_docs/";
}
"#;
        let program = parse_str(consumer_klx, "kollyx.klx").unwrap();
        let ev = Evaluator::new(EvalContext::default(), &consumer_dir, "kollyx.klx");
        let plan = ev.eval_program(&program).unwrap();
        let res = klx_resolve::resolve_plan(&plan, consumer_klx, "kollyx.klx", &consumer_dir, true)
            .unwrap();
        let (index, _) = klx_analyze::analyze_plan(&plan, &consumer_dir).unwrap();
        crate::compile_all_targets(&plan, &index, &res, &consumer_dir, None).unwrap();

        let css_html = fs::read_to_string(consumer_dir.join("dist/css_docs/index.html")).unwrap();
        assert!(css_html.contains("data-atlas-theme=\"pkg:@acme/nome-tema:1.0.0\""));
        assert!(css_html.contains("--accent: #ec4899;"));

        let kxs_html = fs::read_to_string(consumer_dir.join("dist/kxs_docs/index.html")).unwrap();
        assert!(kxs_html.contains("data-atlas-theme=\"pkg:kxs-tema@1.0.0\""));
        assert!(kxs_html.contains("--bg: #fffbeb;"));
        assert!(kxs_html.contains("--accent: #d97706;"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn atlas_renders_safe_html_tags_and_github_callouts() {
        let md = r#"
> [!NOTE]
> Useful info with **bold** and <kbd>Ctrl+S</kbd>.

> [!TIP]
> Helpful advice.

> [!IMPORTANT]
> Key details.

> [!WARNING]
> Be careful.

> [!CAUTION]
> Danger ahead.

> Regular quote.

<details>
<summary>More details</summary>

Inside <strong>HTML</strong> and <a href="https://example.com" onclick="alert(1)">safe link</a>.

</details>

<script>alert(1)</script> and <a href="javascript:alert(1)">bad</a>
"#;
        let html = render_markdown_to_html(md);
        for kind in ["note", "tip", "important", "warning", "caution"] {
            assert!(
                html.contains(&format!("class=\"atlas-callout atlas-callout-{kind}\"")),
                "{html}"
            );
        }
        assert!(
            html.contains("<blockquote><p>Regular quote.</p>\n</blockquote>"),
            "{html}"
        );
        assert!(html.contains("<kbd>Ctrl+S</kbd>"), "{html}");
        assert!(html.contains("<details>"), "{html}");
        assert!(html.contains("<summary>More details</summary>"), "{html}");
        assert!(html.contains("</details>"), "{html}");
        assert!(html.contains("<strong>HTML</strong>"), "{html}");
        assert!(
            html.contains("<a href=\"https://example.com\">safe link</a>"),
            "{html}"
        );
        assert!(!html.contains("onclick="), "{html}");
        assert!(!html.contains("<script>"), "{html}");
        assert!(
            html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{html}"
        );
        assert!(html.contains("<svg viewBox=\"0 0 16 16\""), "{html}");
        assert!(!html.contains("javascript:alert(1)"), "{html}");

        let tex = render_markdown_to_latex(md);
        for (kind, label) in [
            ("note", "Note"),
            ("tip", "Tip"),
            ("important", "Important"),
            ("warning", "Warning"),
            ("caution", "Caution"),
        ] {
            assert!(
                tex.contains(&format!(
                    "\\begin{{tcolorbox}}[title={label}, colframe={kind}]"
                )),
                "{tex}"
            );
        }
        assert!(tex.contains("\\texttt{Ctrl+S}"), "{tex}");
        assert!(tex.contains("\\textbf{HTML}"), "{tex}");
        assert!(!tex.contains("<details>"), "{tex}");
        assert!(!tex.contains("<summary>"), "{tex}");
        assert!(!tex.contains("<kbd>"), "{tex}");
    }

    #[test]
    fn atlas_latex_heading_levels_and_inline_html_section_titles() {
        let tex = render_markdown_to_latex("# Top\n\n### Mid\n\n##### Small\n");
        assert!(tex.contains("\\subsubsection*{Top}"), "{tex}");
        assert!(tex.contains("\\paragraph{Mid}"), "{tex}");
        assert!(
            tex.contains("\\noindent\\textbf{Small}\\par\\medskip"),
            "{tex}"
        );

        assert_eq!(
            render_inline_markdown("Constants (`let`)"),
            "Constants (<code>let</code>)"
        );
        assert!(crate::atlas_assets::ATLAS_FAVICON_B64.starts_with("iVBOR"));
        assert!(crate::atlas_assets::ATLAS_LOGO_LIGHT_B64.starts_with("iVBOR"));
        assert!(crate::atlas_assets::ATLAS_LOGO_DARK_B64.starts_with("iVBOR"));

        let program = parse_str(
            "/// Squares `x` cleanly.\nfn square(x: int) { return x * x; }\n",
            "main.klx",
        )
        .expect("parse");
        let plan = Evaluator::new(EvalContext::default(), ".", "main.klx")
            .eval_program(&program)
            .expect("eval");
        let idx_json = build_atlas_search_index_json(Some(&plan), &[], &[]);
        assert!(
            idx_json.contains("\"title\":\"fn square(x: int)\""),
            "{idx_json}"
        );
        assert!(
            idx_json.contains("\"url\":\"index.html#fn-square-x-int\""),
            "{idx_json}"
        );
    }

    #[test]
    fn atlas_executes_klx_eval_blocks_and_embeds_svg_and_fragments() {
        let md = "```klx,eval\n# let d = 42 m;\n@ans = si(d);\n@curve = plot(kind: \"line\", title: \"Growth\", data: [[0, 0], [1, 2], [2, 8]]);\n```\n";
        let html = render_markdown_to_html(md);
        assert!(html.contains("class=\"atlas-eval-output\""), "{html}");
        assert!(html.contains("<svg"), "{html}");
        assert!(html.contains("@ans"), "{html}");
        assert!(html.contains("42"), "{html}");
        assert!(!html.contains("let d = 42 m;"), "{html}");

        let tex = render_markdown_to_latex(md);
        assert!(
            tex.contains("\\begin{tcolorbox}[title=Evaluated Output, colframe=tip]"),
            "{tex}"
        );
        assert!(tex.contains("Growth"), "{tex}");
        assert!(tex.contains("42"), "{tex}");
    }
}
