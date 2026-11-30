use klx_eval::{BuildPlan, TargetIr};
use klx_syntax::extract_doc_comments;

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
                    out.push_str(doc);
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
            md.push_str(&module_docs.join("\n\n"));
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
                md.push_str(&format!("### `{}`\n\n{}\n\n", clean_sig, d.text));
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
}
