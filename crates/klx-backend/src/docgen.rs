use std::path::Path;

use klx_eval::{BuildPlan, EvalContext, Evaluator, TargetIr};
use klx_syntax::{extract_doc_comments, parse_str};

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
/// generates per-file Markdown docs + `docs/api.md` + `docs/index.md` (Rustdoc-style),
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
/// Supports `klx`, `kollyx`, or bare ```` ``` ```` fences, plus Rustdoc-style modifiers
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
}
