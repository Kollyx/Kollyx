use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use klx_analyze::analyze_plan;
use klx_backend::{DoctestOutcome, run_doctests};
use klx_eval::{EvalContext, Evaluator};
use klx_pdf::style::StyleSheet;
use klx_proof::check_file;
use klx_syntax::{Severity, parse_str};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestFileKind {
    Klx,
    Kxp,
    Kxs,
}

impl TestFileKind {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension().and_then(|e| e.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("klx") => Some(Self::Klx),
            Some(ext) if ext.eq_ignore_ascii_case("kxp") => Some(Self::Kxp),
            Some(ext) if ext.eq_ignore_ascii_case("kxs") => Some(Self::Kxs),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Klx => "KLX",
            Self::Kxp => "KXP",
            Self::Kxs => "KXS",
        }
    }
}

#[derive(Debug, Clone)]
pub struct UnitTestCaseResult {
    pub path: String,
    pub kind: TestFileKind,
    pub passed: bool,
    pub duration_ms: u128,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct UnitTestReport {
    pub passed: usize,
    pub failed: usize,
    pub results: Vec<UnitTestCaseResult>,
}

impl UnitTestReport {
    pub fn total(&self) -> usize {
        self.passed + self.failed
    }

    pub fn render_json(&self) -> String {
        fn esc(s: &str) -> String {
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
        }
        let items: Vec<String> = self
            .results
            .iter()
            .map(|r| {
                format!(
                    "{{\"path\":\"{}\",\"kind\":\"{}\",\"passed\":{},\"duration_ms\":{},\"detail\":\"{}\"}}",
                    esc(&r.path),
                    r.kind.label(),
                    r.passed,
                    r.duration_ms,
                    esc(&r.detail)
                )
            })
            .collect();
        format!(
            "{{\"passed\":{},\"failed\":{},\"total\":{},\"results\":[{}]}}\n",
            self.passed,
            self.failed,
            self.total(),
            items.join(",")
        )
    }
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        "target" | ".git" | ".kollyx" | "dist" | "node_modules" | ".hg" | ".svn"
    )
}

pub fn discover_test_files(
    roots: &[PathBuf],
    filter: Option<&str>,
) -> Vec<(PathBuf, TestFileKind)> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = roots.to_vec();
    while let Some(path) = stack.pop() {
        if path.is_file() {
            if let Some(kind) = TestFileKind::from_path(&path) {
                let path_str = path.to_string_lossy();
                if filter.is_none_or(|f| path_str.contains(f)) {
                    out.push((path, kind));
                }
            }
            continue;
        }
        if let Ok(entries) = fs::read_dir(&path) {
            let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            children.sort();
            for child in children.into_iter().rev() {
                if child.is_dir() {
                    if let Some(name) = child.file_name().and_then(|n| n.to_str()) {
                        if should_skip_dir(name) {
                            continue;
                        }
                    }
                }
                stack.push(child);
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

fn parse_expect_error(src: &str) -> Option<Option<String>> {
    for line in src.lines().take(20) {
        let trimmed = line.trim();
        let rest = trimmed
            .strip_prefix("//")
            .or_else(|| trimmed.strip_prefix("/*"))
            .map(str::trim);
        if let Some(comment) = rest {
            if let Some(after) = comment.strip_prefix("@expect-error") {
                let code = after.trim().trim_end_matches("*/").trim();
                return Some(if code.is_empty() {
                    None
                } else {
                    Some(code.to_string())
                });
            }
        }
    }
    None
}

fn has_directive(src: &str, directive: &str) -> bool {
    src.lines().take(20).any(|line| {
        let trimmed = line.trim();
        trimmed.starts_with("//") && trimmed.contains(directive)
    })
}

fn run_klx_unit_test(path: &Path, base_ctx: &EvalContext) -> (bool, String) {
    let Ok(src) = fs::read_to_string(path) else {
        return (false, "could not read `.klx` file".to_string());
    };
    let expect_err = parse_expect_error(&src);
    let file_str = path.to_string_lossy().to_string();
    let parent_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let program = match parse_str(&src, &file_str) {
        Ok(p) => p,
        Err(diag) => {
            if let Some(expected_code) = expect_err {
                let matched = expected_code
                    .as_deref()
                    .is_none_or(|code| diag.code == code);
                return if matched {
                    (true, format!("expected error `{}` observed", diag.code))
                } else {
                    (
                        false,
                        format!(
                            "expected error `{:?}`, got `{}`: {}",
                            expected_code, diag.code, diag.message
                        ),
                    )
                };
            }
            return (
                false,
                format!("parse error [{}]: {}", diag.code, diag.message),
            );
        }
    };

    let plan = match Evaluator::new(base_ctx.clone(), parent_dir, &file_str).eval_program(&program)
    {
        Ok(p) => p,
        Err(diag) => {
            if let Some(expected_code) = expect_err {
                let matched = expected_code
                    .as_deref()
                    .is_none_or(|code| diag.code == code);
                return if matched {
                    (true, format!("expected error `{}` observed", diag.code))
                } else {
                    (
                        false,
                        format!(
                            "expected error `{:?}`, got `{}`: {}",
                            expected_code, diag.code, diag.message
                        ),
                    )
                };
            }
            return (
                false,
                format!("eval error [{}]: {}", diag.code, diag.message),
            );
        }
    };

    let (index, diags) = match analyze_plan(&plan, parent_dir) {
        Ok(res) => res,
        Err(diag) => {
            if let Some(expected_code) = expect_err {
                let matched = expected_code
                    .as_deref()
                    .is_none_or(|code| diag.code == code);
                return if matched {
                    (true, format!("expected error `{}` observed", diag.code))
                } else {
                    (
                        false,
                        format!(
                            "expected error `{:?}`, got `{}`: {}",
                            expected_code, diag.code, diag.message
                        ),
                    )
                };
            }
            return (
                false,
                format!("analyze error [{}]: {}", diag.code, diag.message),
            );
        }
    };

    if let Some(first_err) = diags.iter().find(|d| d.severity == Severity::Error) {
        if let Some(expected_code) = expect_err {
            let matched = expected_code
                .as_deref()
                .is_none_or(|code| first_err.code == code);
            return if matched {
                (
                    true,
                    format!("expected error `{}` observed", first_err.code),
                )
            } else {
                (
                    false,
                    format!(
                        "expected error `{:?}`, got `{}`: {}",
                        expected_code, first_err.code, first_err.message
                    ),
                )
            };
        }
        return (
            false,
            format!("analysis error [{}]: {}", first_err.code, first_err.message),
        );
    }

    if let Some(expected_code) = expect_err {
        return (
            false,
            format!(
                "expected error `{:?}` but `.klx` passed without errors",
                expected_code
            ),
        );
    }

    // Check CAS results
    let cas_failed = index.cas_report.results.iter().find(|r| !r.passed);
    if let Some(fail) = cas_failed {
        return (
            false,
            format!(
                "CAS check `{}.{}` failed: {}",
                fail.suite_name, fail.check_name, fail.detail
            ),
        );
    }

    // Run doctests embedded in this `.klx` file
    let rel = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("test.klx")
        .to_string();
    let doc_rep = run_doctests(parent_dir, &[(rel, src.into_bytes())]);
    if doc_rep.failed > 0 {
        let first_fail = doc_rep
            .results
            .iter()
            .find_map(|r| match &r.outcome {
                DoctestOutcome::Failed(msg) => Some(msg.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "doctest failed".to_string());
        return (false, format!("doctest failed: {}", first_fail));
    }

    (
        true,
        format!(
            "{} target(s), {} CAS check(s), {} doctest(s)",
            plan.targets.len(),
            index.cas_report.passed_checks(),
            doc_rep.passed
        ),
    )
}

fn run_kxp_unit_test(path: &Path) -> (bool, String) {
    let Ok(src) = fs::read_to_string(path) else {
        return (false, "could not read `.kxp` file".to_string());
    };
    let expect_err = parse_expect_error(&src);
    let expect_no_axioms = has_directive(&src, "@expect-no-axioms");

    match check_file(path) {
        Ok(checked) => {
            if let Some(expected) = expect_err {
                return (
                    false,
                    format!(
                        "expected error `{:?}` but `.kxp` passed kernel verification",
                        expected
                    ),
                );
            }
            let mut axioms = BTreeSet::new();
            for decl in &checked.declarations {
                for ax in &decl.axioms {
                    axioms.insert(ax.clone());
                }
            }
            if expect_no_axioms && !axioms.is_empty() {
                let list: Vec<String> = axioms.into_iter().collect();
                return (
                    false,
                    format!(
                        "`@expect-no-axioms` violated: used axioms [{}]",
                        list.join(", ")
                    ),
                );
            }
            let ax_summary = if axioms.is_empty() {
                "no axioms".to_string()
            } else {
                let list: Vec<String> = axioms.into_iter().collect();
                format!("axioms: {}", list.join(", "))
            };
            (
                true,
                format!(
                    "{} declaration(s) kernel-checked ({})",
                    checked.declarations.len(),
                    ax_summary
                ),
            )
        }
        Err(err) => {
            let msg = err.to_string();
            if let Some(expected) = expect_err {
                let matched = expected.as_deref().is_none_or(|sub| msg.contains(sub));
                return if matched {
                    (
                        true,
                        "expected kernel/elaboration error observed".to_string(),
                    )
                } else {
                    (
                        false,
                        format!("expected error `{:?}`, got: {}", expected, msg),
                    )
                };
            }
            (false, msg)
        }
    }
}

fn run_kxs_unit_test(path: &Path) -> (bool, String) {
    let Ok(src) = fs::read_to_string(path) else {
        return (false, "could not read `.kxs` file".to_string());
    };
    let expect_err = parse_expect_error(&src);
    match StyleSheet::parse(&src) {
        Ok(sheet) => {
            if let Some(expected) = expect_err {
                return (
                    false,
                    format!(
                        "expected error `{:?}` but `.kxs` stylesheet parsed cleanly",
                        expected
                    ),
                );
            }
            let _light_theme = sheet.resolved_pdf_theme(false);
            let _dark_theme = sheet.resolved_pdf_theme(true);
            let light_css = sheet.to_css(false);
            let dark_css = sheet.to_css(true);
            (
                true,
                format!(
                    "{} rule(s), CSS light={}B dark={}B",
                    sheet.rules.len(),
                    light_css.len(),
                    dark_css.len()
                ),
            )
        }
        Err(err) => {
            if let Some(expected) = expect_err {
                let matched = expected.as_deref().is_none_or(|sub| err.contains(sub));
                return if matched {
                    (true, "expected `.kxs` parse error observed".to_string())
                } else {
                    (
                        false,
                        format!("expected error `{:?}`, got: {}", expected, err),
                    )
                };
            }
            (false, format!("stylesheet error: {}", err))
        }
    }
}

pub fn run_unit_test_suite(
    roots: &[PathBuf],
    filter: Option<&str>,
    eval_ctx: &EvalContext,
) -> UnitTestReport {
    let files = discover_test_files(roots, filter);
    let mut results = Vec::with_capacity(files.len());
    let mut passed_count = 0usize;
    let mut failed_count = 0usize;

    for (path, kind) in files {
        let start = Instant::now();
        let (passed, detail) = match kind {
            TestFileKind::Klx => run_klx_unit_test(&path, eval_ctx),
            TestFileKind::Kxp => run_kxp_unit_test(&path),
            TestFileKind::Kxs => run_kxs_unit_test(&path),
        };
        let duration_ms = start.elapsed().as_millis();
        if passed {
            passed_count += 1;
        } else {
            failed_count += 1;
        }
        results.push(UnitTestCaseResult {
            path: path.to_string_lossy().to_string(),
            kind,
            passed,
            duration_ms,
            detail,
        });
    }

    UnitTestReport {
        passed: passed_count,
        failed: failed_count,
        results,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use klx_eval::SecurityProfile;

    #[test]
    fn runs_unit_tests_for_klx_kxp_and_kxs_including_negative_cases() {
        let dir = std::env::temp_dir().join(format!("klx-unit-runner-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        fs::write(
            dir.join("ok.klx"),
            r#"
/// ```klx
/// let x = 2 + 3;
/// ```
let n = 5;
"#,
        )
        .unwrap();

        fs::write(
            dir.join("neg_range.klx"),
            r#"
// @expect-error E0253
let xs = 0..200000;
"#,
        )
        .unwrap();

        fs::write(
            dir.join("ok.kxp"),
            r#"
// @expect-no-axioms
import "std:eq";
data Flag: Type { off: Flag; on: Flag; }
claim id_flag(f: Flag): f = f { reflexive; }
"#,
        )
        .unwrap();

        fs::write(
            dir.join("bad.kxp"),
            r#"
// @expect-error unknown identifier
claim broken: Nat => missing_ident;
"#,
        )
        .unwrap();

        fs::write(
            dir.join("theme.kxs"),
            r#"
page {
    background: #ffffff;
    color: #111111;
}
:dark page {
    background: #101010;
    color: #eeeeee;
}
"#,
        )
        .unwrap();

        fs::write(
            dir.join("bad.kxs"),
            r#"
// @expect-error
page { unclosed
"#,
        )
        .unwrap();

        let ctx = EvalContext::from_profile(SecurityProfile::Restricted);
        let report = run_unit_test_suite(std::slice::from_ref(&dir), None, &ctx);
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(report.total(), 6, "{:#?}", report.results);
        assert_eq!(report.failed, 0, "{:#?}", report.results);
        assert_eq!(report.passed, 6);
    }
}
