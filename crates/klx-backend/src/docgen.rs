use klx_eval::{BuildPlan, TargetIr};

const KIND_SECTIONS: &[(&str, &str)] = &[
    ("var", "Variables"),
    ("prelude", "LaTeX Preludes"),
    ("formal", "Formal Verification (`@formal`)"),
    ("verify", "Symbolic Verification (`@verify`)"),
    ("sources", "Source Blocks"),
    ("source", "Bibliography Sources"),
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
