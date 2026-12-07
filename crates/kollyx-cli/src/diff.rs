//! `kollyx diff` — Scientific, formal-proof, and Atlas API diff against a git ref/tag/commit.

use klx_analyze::{CasCheckSummary, run_symbolic_verifications};
use klx_eval::{BuildPlan, EvalContext, Evaluator, TargetIr};
use klx_syntax::{Diagnostic, Span};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolChange {
    pub kind: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyChange {
    pub suite: String,
    pub check: String,
    pub category: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KxpFileChange {
    pub status: String,
    pub path: String,
    pub decl_count: usize,
    pub ok: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetImpact {
    pub kind: String,
    pub name: String,
    pub outputs: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct DiffReport {
    pub base_ref: String,
    pub klx_file: String,
    pub added_symbols: Vec<SymbolChange>,
    pub removed_symbols: Vec<SymbolChange>,
    pub modified_symbols: Vec<SymbolChange>,
    pub verify_added: Vec<VerifyChange>,
    pub verify_removed: Vec<VerifyChange>,
    pub verify_changed: Vec<VerifyChange>,
    pub kxp_changes: Vec<KxpFileChange>,
    pub impacted_targets: Vec<TargetImpact>,
    pub changed_files_count: usize,
}

fn eval_klx_source(src: &str, base_dir: &Path, file_label: &str) -> Result<BuildPlan, Diagnostic> {
    let prog = klx_syntax::parse_str(src, file_label)?;
    let ctx = EvalContext {
        disable_compute: true,
        offline: true,
        ..EvalContext::default()
    };
    Evaluator::new(ctx, base_dir, file_label).eval_program(&prog)
}

pub fn diff_plans(
    base_ref: &str,
    klx_file: &str,
    base_plan: Option<&BuildPlan>,
    curr_plan: &BuildPlan,
) -> DiffReport {
    let mut report = DiffReport {
        base_ref: base_ref.to_string(),
        klx_file: klx_file.to_string(),
        ..DiffReport::default()
    };

    let base_items: BTreeMap<(String, String), Option<String>> = base_plan
        .map(|p| {
            p.item_docs
                .iter()
                .map(|d| ((d.kind.clone(), d.name.clone()), d.doc.clone()))
                .collect()
        })
        .unwrap_or_default();
    let curr_items: BTreeMap<(String, String), Option<String>> = curr_plan
        .item_docs
        .iter()
        .map(|d| ((d.kind.clone(), d.name.clone()), d.doc.clone()))
        .collect();

    for ((kind, name), doc) in &curr_items {
        match base_items.get(&(kind.clone(), name.clone())) {
            None => report.added_symbols.push(SymbolChange {
                kind: kind.clone(),
                name: name.clone(),
            }),
            Some(old_doc) if old_doc != doc => report.modified_symbols.push(SymbolChange {
                kind: kind.clone(),
                name: name.clone(),
            }),
            _ => {}
        }
    }
    for (kind, name) in base_items.keys() {
        if !curr_items.contains_key(&(kind.clone(), name.clone())) {
            report.removed_symbols.push(SymbolChange {
                kind: kind.clone(),
                name: name.clone(),
            });
        }
    }

    let base_cas: BTreeMap<(String, String), CasCheckSummary> = base_plan
        .map(|p| {
            run_symbolic_verifications(p, klx_file)
                .results
                .into_iter()
                .map(|r| ((r.suite_name.clone(), r.check_name.clone()), r))
                .collect()
        })
        .unwrap_or_default();
    let curr_cas: BTreeMap<(String, String), CasCheckSummary> =
        run_symbolic_verifications(curr_plan, klx_file)
            .results
            .into_iter()
            .map(|r| ((r.suite_name.clone(), r.check_name.clone()), r))
            .collect();

    for ((suite, check), r) in &curr_cas {
        let status_str = if r.passed { "pass" } else { "fail" };
        match base_cas.get(&(suite.clone(), check.clone())) {
            None => report.verify_added.push(VerifyChange {
                suite: suite.clone(),
                check: check.clone(),
                category: r.category.to_string(),
                status: status_str.to_string(),
                detail: r.detail.clone(),
            }),
            Some(old) if old.passed != r.passed || old.detail != r.detail => {
                let old_s = if old.passed { "pass" } else { "fail" };
                report.verify_changed.push(VerifyChange {
                    suite: suite.clone(),
                    check: check.clone(),
                    category: r.category.to_string(),
                    status: format!("{old_s} -> {status_str}"),
                    detail: r.detail.clone(),
                });
            }
            _ => {}
        }
    }
    for ((suite, check), old) in &base_cas {
        if !curr_cas.contains_key(&(suite.clone(), check.clone())) {
            report.verify_removed.push(VerifyChange {
                suite: suite.clone(),
                check: check.clone(),
                category: old.category.to_string(),
                status: "removed".to_string(),
                detail: old.detail.clone(),
            });
        }
    }

    report
}

fn target_summary(t: &TargetIr) -> (String, String, Vec<String>) {
    match t {
        TargetIr::Paper(p) => (
            "paper".to_string(),
            p.name.clone(),
            p.outputs
                .iter()
                .map(|o| format!("{o:?}").to_lowercase())
                .collect(),
        ),
        TargetIr::Atlas(a) => (
            "atlas".to_string(),
            a.name.clone(),
            a.outputs
                .iter()
                .map(|o| format!("atlas-{o:?}").to_lowercase())
                .collect(),
        ),
        TargetIr::Slides(s) => (
            "slides".to_string(),
            s.name.clone(),
            s.outputs
                .iter()
                .map(|o| format!("{o:?}").to_lowercase())
                .collect(),
        ),
        TargetIr::Extract(e) => (
            "extract".to_string(),
            e.name.clone(),
            vec!["extract".into()],
        ),
        TargetIr::Exam(e) => (
            "exam".to_string(),
            e.name.clone(),
            vec!["pdf".into(), "latex".into()],
        ),
        TargetIr::Anthology(a) => (
            "anthology".to_string(),
            a.name.clone(),
            vec!["pdf".into(), "web-paper".into()],
        ),
    }
}

fn run_git(cwd: &Path, args: &[&str]) -> Result<String, Diagnostic> {
    let out = ProcessCommand::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| {
            Diagnostic::error(
                "E0910",
                "diff",
                Span::NONE,
                format!("failed to invoke `git {}`: {}", args.join(" "), e),
            )
        })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(Diagnostic::error(
            "E0911",
            "diff",
            Span::NONE,
            format!("`git {}` failed: {}", args.join(" "), stderr),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn compute_project_diff(
    base_ref: &str,
    klx_file: &Path,
    base_dir: &Path,
) -> Result<DiffReport, Diagnostic> {
    let repo_root_raw = run_git(base_dir, &["rev-parse", "--show-toplevel"])?;
    let repo_root = PathBuf::from(repo_root_raw.trim());
    let _ = run_git(&repo_root, &["rev-parse", "--verify", base_ref])?;

    let abs_klx = fs::canonicalize(klx_file).unwrap_or_else(|_| klx_file.to_path_buf());
    let abs_root = fs::canonicalize(&repo_root).unwrap_or_else(|_| repo_root.clone());
    let rel_klx = abs_klx
        .strip_prefix(&abs_root)
        .unwrap_or(klx_file)
        .to_string_lossy()
        .replace('\\', "/");

    let curr_src = fs::read_to_string(klx_file).map_err(|e| {
        Diagnostic::error(
            "E0912",
            "diff",
            Span::NONE,
            format!("failed to read `{}`: {}", klx_file.display(), e),
        )
    })?;
    let curr_plan = eval_klx_source(&curr_src, base_dir, &rel_klx)?;

    let git_show_spec = format!("{base_ref}:{rel_klx}");
    let base_plan = match run_git(&repo_root, &["show", &git_show_spec]) {
        Ok(base_src) => eval_klx_source(&base_src, base_dir, &git_show_spec).ok(),
        Err(_) => None,
    };

    let mut report = diff_plans(base_ref, &rel_klx, base_plan.as_ref(), &curr_plan);

    // Collect changed .kxp files (tracked diff + untracked working-tree .kxp files)
    let mut seen_kxp = BTreeSet::new();
    if let Ok(kxp_diff) = run_git(
        &repo_root,
        &["diff", "--name-status", base_ref, "--", "*.kxp"],
    ) {
        for line in kxp_diff.lines() {
            let mut parts = line.splitn(2, '\t');
            let status = parts.next().unwrap_or("").trim();
            let path = parts.next().unwrap_or("").trim();
            if status.is_empty() || path.is_empty() || !seen_kxp.insert(path.to_string()) {
                continue;
            }
            let full = repo_root.join(path);
            let (decl_count, ok) = if full.is_file() {
                if let Ok(src) = fs::read_to_string(&full) {
                    let mut sess = klx_proof::Session::new();
                    let (checked, errs) = sess.check_all(&src);
                    (checked.len(), errs.is_empty())
                } else {
                    (0, false)
                }
            } else {
                (0, true)
            };
            report.kxp_changes.push(KxpFileChange {
                status: status.to_string(),
                path: path.to_string(),
                decl_count,
                ok,
            });
        }
    }
    if let Ok(untracked) = run_git(
        &repo_root,
        &["ls-files", "--others", "--exclude-standard", "--", "*.kxp"],
    ) {
        for path in untracked.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if !seen_kxp.insert(path.to_string()) {
                continue;
            }
            let full = repo_root.join(path);
            let (decl_count, ok) = if let Ok(src) = fs::read_to_string(&full) {
                let mut sess = klx_proof::Session::new();
                let (checked, errs) = sess.check_all(&src);
                (checked.len(), errs.is_empty())
            } else {
                (0, false)
            };
            report.kxp_changes.push(KxpFileChange {
                status: "A".to_string(),
                path: path.to_string(),
                decl_count,
                ok,
            });
        }
    }

    // Impact summary on PDF / HTML targets
    let changed_files: Vec<String> = run_git(&repo_root, &["diff", "--name-only", base_ref])
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    report.changed_files_count = changed_files.len();

    let has_klx_change = changed_files
        .iter()
        .any(|f| f == &rel_klx || f.ends_with(".klx"));
    let has_tex_or_md_change = changed_files
        .iter()
        .any(|f| f.ends_with(".tex") || f.ends_with(".md") || f.ends_with(".kxs"));
    let has_kxp_change = !report.kxp_changes.is_empty();

    if has_klx_change || has_tex_or_md_change || has_kxp_change {
        for target in &curr_plan.targets {
            let (kind, name, outputs) = target_summary(target);
            let mut reasons = Vec::new();
            if has_klx_change {
                reasons.push("manifest/API updated");
            }
            if has_tex_or_md_change
                && matches!(kind.as_str(), "paper" | "atlas" | "book" | "thesis")
            {
                reasons.push("manuscript/docs/style modified");
            }
            if has_kxp_change {
                reasons.push("formal proofs modified");
            }
            if !reasons.is_empty() {
                report.impacted_targets.push(TargetImpact {
                    kind,
                    name,
                    outputs,
                    reason: reasons.join(", "),
                });
            }
        }
    }

    Ok(report)
}

pub fn format_diff_text(r: &DiffReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Kollyx Diff against `{}` (`{}`)\n",
        r.base_ref, r.klx_file
    ));
    out.push_str(&format!(
        "  • Atlas / API symbols: +{} added, -{} removed, ~{} docstring-updated\n",
        r.added_symbols.len(),
        r.removed_symbols.len(),
        r.modified_symbols.len()
    ));
    for s in &r.added_symbols {
        out.push_str(&format!("    + {} {}\n", s.kind, s.name));
    }
    for s in &r.removed_symbols {
        out.push_str(&format!("    - {} {}\n", s.kind, s.name));
    }
    for s in &r.modified_symbols {
        out.push_str(&format!("    ~ {} {}\n", s.kind, s.name));
    }

    out.push_str(&format!(
        "  • @verify checks: +{} added, -{} removed, ~{} changed\n",
        r.verify_added.len(),
        r.verify_removed.len(),
        r.verify_changed.len()
    ));
    for v in &r.verify_added {
        out.push_str(&format!(
            "    + [{}] {}.{} ({}) — {}\n",
            v.category, v.suite, v.check, v.status, v.detail
        ));
    }
    for v in &r.verify_removed {
        out.push_str(&format!("    - [{}] {}.{}\n", v.category, v.suite, v.check));
    }
    for v in &r.verify_changed {
        out.push_str(&format!(
            "    ~ [{}] {}.{} ({}) — {}\n",
            v.category, v.suite, v.check, v.status, v.detail
        ));
    }

    out.push_str(&format!(
        "  • Formal proofs (.kxp): {} file(s) changed\n",
        r.kxp_changes.len()
    ));
    for k in &r.kxp_changes {
        let mark = if k.ok { "✓" } else { "✗" };
        out.push_str(&format!(
            "    [{}] {} ({} decls, {})\n",
            k.status, k.path, k.decl_count, mark
        ));
    }

    out.push_str(&format!(
        "  • PDF/HTML target impact ({} changed workspace file(s)): {} target(s) affected\n",
        r.changed_files_count,
        r.impacted_targets.len()
    ));
    for t in &r.impacted_targets {
        out.push_str(&format!(
            "    • {} `{}` [{}] ({})\n",
            t.kind,
            t.name,
            t.outputs.join(", "),
            t.reason
        ));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffs_atlas_symbols_and_verify_checks_cleanly() {
        let base_src = r#"
/// Old square doc.
fn square(x: int) { return x * x; }
let OLD_CONST = 1;
@verify phys {
    units newton { equation: "F = m * a"; vars: { F: "N"; m: "kg"; a: "m/s^2"; }; }
}
"#;
        let curr_src = r#"
/// Updated square doc.
fn square(x: int) { return x * x; }
fn cube(x: int) { return x * x * x; }
@verify phys {
    units newton { equation: "F = m * a"; vars: { F: "N"; m: "kg"; a: "m/s^2"; }; }
    units bad { equation: "E = m * v"; vars: { E: "J"; m: "kg"; v: "m/s"; }; }
}
"#;
        let base_plan = eval_klx_source(base_src, Path::new("."), "base.klx").unwrap();
        let curr_plan = eval_klx_source(curr_src, Path::new("."), "curr.klx").unwrap();
        let report = diff_plans("HEAD~1", "kollyx.klx", Some(&base_plan), &curr_plan);

        assert!(
            report
                .added_symbols
                .iter()
                .any(|s| s.kind == "fn" && s.name.starts_with("cube"))
        );
        assert!(report.removed_symbols.iter().any(|s| s.name == "OLD_CONST"));
        assert!(
            report
                .modified_symbols
                .iter()
                .any(|s| s.kind == "fn" && s.name.starts_with("square"))
        );
        assert_eq!(report.verify_added.len(), 1);
        assert_eq!(report.verify_added[0].check, "bad");
        assert_eq!(report.verify_added[0].status, "fail");

        let rendered = format_diff_text(&report);
        assert!(
            rendered.contains("Atlas / API symbols: +1 added, -1 removed, ~1 docstring-updated"),
            "{rendered}"
        );
        assert!(rendered.contains("@verify checks: +1 added"), "{rendered}");
    }
}
