use crate::{DocumentIndex, MathKind};
use klx_eval::{BuildPlan, TargetIr};
use klx_syntax::{BodyItem, Diagnostic, Expr, Program, ScopedItem, Severity, Span, Stmt};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct LintRuleInfo {
    pub code: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub default_severity: Severity,
    pub auto_fixable: bool,
    pub summary: &'static str,
    pub explanation: &'static str,
}

pub const LINT_RULES: &[LintRuleInfo] = &[
    // --- L1xx: .klx DSL Lints ---
    LintRuleInfo {
        code: "L101",
        name: "unused-variable",
        category: "DSL (.klx)",
        default_severity: Severity::Warning,
        auto_fixable: false,
        summary: "Variable `@var` is declared but never referenced",
        explanation: "Variables declared with `@name = ...;` should be used in target properties, loops, or conditionals.\n\nBad:\n  @unused_year = 2025;\n\nGood:\n  @project_year = 2026;\n  anthology mono { title: \"Works (\" + @project_year + \")\"; }",
    },
    LintRuleInfo {
        code: "L102",
        name: "unused-prelude",
        category: "DSL (.klx)",
        default_severity: Severity::Warning,
        auto_fixable: false,
        summary: "`prelude` block is defined but not included in any `paper` target",
        explanation: "Every `prelude <name>` block should be listed in at least one target's `prelude: [...]` property.",
    },
    LintRuleInfo {
        code: "L103",
        name: "unpinned-source",
        category: "Reproducibility",
        default_severity: Severity::Warning,
        auto_fixable: false,
        summary: "Scientific source lacks `!sha256(...)`, `!pin`, or explicit version suffix",
        explanation: "To guarantee long-term academic reproducibility, pin sources with `!sha256(\"...\")`, `!pin`, or an explicit ArXiv version (`v1`, `v2`).",
    },
    LintRuleInfo {
        code: "L104",
        name: "single-point-of-failure",
        category: "Resilience",
        default_severity: Severity::Note,
        auto_fixable: false,
        summary: "Source has no fallback mirror (`||`) and no `!retry(n)` policy",
        explanation: "Consider adding a fallback mirror (`|| \"https://...\"`) or `!retry(3)` to protect builds against transient repository outages.",
    },
    LintRuleInfo {
        code: "L105",
        name: "duplicate-source-endpoint",
        category: "DSL (.klx)",
        default_severity: Severity::Warning,
        auto_fixable: false,
        summary: "Two different citation keys in `sources` point to the exact same primary URI",
        explanation: "Duplicate bibliography sources inflate the `.bib` file and cause inconsistent citation numbers in the manuscript.",
    },
    LintRuleInfo {
        code: "L106",
        name: "unplaced-fragment",
        category: "DSL (.klx)",
        default_severity: Severity::Warning,
        auto_fixable: false,
        summary: "TeX fragment (`@name = template(...)`) is never placed with `\\klxuse{name}`",
        explanation: "A fragment produced by a `template` (or a ```tex block bound to `@name`) only reaches the manuscript where an input file writes `\\klxuse{name}`.\n\nBad:\n  @main_thm = theorem_block(label: \"thm:main\", ...);   // never used\n\nGood:\n  % src/02_descent.tex\n  \\klxuse{main_thm}",
    },
    // --- L2xx: LaTeX & Mathematical Typography Lints (Auto-Fixable!) ---
    LintRuleInfo {
        code: "L201",
        name: "archaic-display-math",
        category: "LaTeX Typography",
        default_severity: Severity::Warning,
        auto_fixable: true,
        summary: "Archaic Plain-TeX `$$ ... $$` used instead of LaTeX `\\[ ... \\]`",
        explanation: "Plain-TeX `$$ ... $$` produces inconsistent vertical spacing in LaTeX classes (`amsart`, `IEEEtran`) and breaks `fleqn`.\n\nAuto-fix (`kollyx lint --fix`) converts `$$ ... $$` to `\\[ ... \\]`.",
    },
    LintRuleInfo {
        code: "L202",
        name: "missing-nonbreaking-tie",
        category: "LaTeX Typography",
        default_severity: Severity::Warning,
        auto_fixable: true,
        summary: "Missing non-breaking tie `~` before `\\cite`, `\\ref`, or `\\eqref`",
        explanation: "A regular space before `\\cite{...}`, `\\ref{...}`, or `\\eqref{...}` allows a line break right before `[1]` or `(1.1)`.\n\nBad:\n  following \\cite{scholze12} and Theorem \\ref{thm:main}\n\nGood (Auto-fixed by `--fix`):\n  following~\\cite{scholze12} and Theorem~\\ref{thm:main}",
    },
    LintRuleInfo {
        code: "L203",
        name: "bare-math-operator",
        category: "Math Rigor",
        default_severity: Severity::Warning,
        auto_fixable: true,
        summary: "Bare multi-letter operator in math mode (`Spec`, `Hom`, `Ker`, `Im`, `Gal`, `sin`, `log`, `lim`)",
        explanation: "Writing `Spec(A)` or `Hom(M, N)` in math mode without a backslash causes TeX to typeset it as a product of italic variables ($S \\cdot p \\cdot e \\cdot c$) instead of an upright operator ($\\operatorname{Spec}$).\n\nAuto-fix (`--fix`) prefixes known operators with `\\`.",
    },
    LintRuleInfo {
        code: "L204",
        name: "unscaled-tall-delimiters",
        category: "Math Typography",
        default_severity: Severity::Warning,
        auto_fixable: true,
        summary: "Unscaled parentheses `(...)` or brackets `[...]` around tall math (`\\frac`, `\\sum`, `\\prod`, `\\int`, `\\binom`)",
        explanation: "Standard `(` and `)` do not grow vertically to enclose fractions or big operators.\n\nBad:\n  (\\frac{A}{I^n})\n\nGood (Auto-fixed by `--fix`):\n  \\left(\\frac{A}{I^n}\\right)",
    },
    LintRuleInfo {
        code: "L205",
        name: "straight-quotes-in-tex",
        category: "LaTeX Typography",
        default_severity: Severity::Warning,
        auto_fixable: true,
        summary: "Straight ASCII double quotes `\"...\"` in LaTeX prose",
        explanation: "LaTeX renders straight `\"` as closing quotes on both sides. Use `` ``...'' `` or `\\emph{...}`.\n\nAuto-fix (`--fix`) converts `\"word\"` to `` ``word'' ``.",
    },
    LintRuleInfo {
        code: "L206",
        name: "raw-ascii-ellipsis",
        category: "LaTeX Typography",
        default_severity: Severity::Warning,
        auto_fixable: true,
        summary: "Raw ASCII ellipsis `...` used instead of `\\dots`, `\\ldots`, or `\\cdots`",
        explanation: "Raw `...` produces cramped periods in LaTeX. Use `\\dots` (or `\\cdots` / `\\ldots`).\n\nAuto-fix (`--fix`) replaces `...` with `\\dots`.",
    },
    // --- L3xx: Mathematical Proof & Structure Lints ---
    LintRuleInfo {
        code: "L301",
        name: "unlabeled-theorem",
        category: "Proof Structure",
        default_severity: Severity::Warning,
        auto_fixable: false,
        summary: "Theorem-like environment lacks a `\\label{...}`",
        explanation: "Every `theorem`, `lemma`, `definition`, `proposition`, and `corollary` should carry a `\\label{...}` so it can be tracked in `kollyx graph` and `@formal`.",
    },
    LintRuleInfo {
        code: "L302",
        name: "unproven-claim",
        category: "Proof Rigor",
        default_severity: Severity::Warning,
        auto_fixable: false,
        summary: "Theorem/lemma/corollary has neither a `\\begin{proof}` block nor an `@formal` Lean 4 binding",
        explanation: "Every mathematical claim (`theorem`, `lemma`, `proposition`, `corollary`) should be followed by a `\\begin{proof}...\\end{proof}` block or linked to a verified Lean 4 theorem in `@formal`.",
    },
    LintRuleInfo {
        code: "L303",
        name: "label-prefix-mismatch",
        category: "Proof Structure",
        default_severity: Severity::Warning,
        auto_fixable: false,
        summary: "`\\label{...}` prefix does not match environment kind (`thm:`, `lem:`, `def:`, `cor:`, `prop:`, `eq:`)",
        explanation: "Use canonical prefixes for labels:\n  • `theorem`     -> `\\label{thm:...}`\n  • `lemma`       -> `\\label{lem:...}`\n  • `definition`  -> `\\label{def:...}`\n  • `corollary`   -> `\\label{cor:...}`\n  • `proposition` -> `\\label{prop:...}`\n  • `equation`    -> `\\label{eq:...}`",
    },
    LintRuleInfo {
        code: "L304",
        name: "unused-helper-lemma",
        category: "Proof DAG",
        default_severity: Severity::Note,
        auto_fixable: false,
        summary: "Helper `lemma` is never referenced by any `theorem` or `corollary` proof in `kollyx graph`",
        explanation: "A `lemma` normally exists to support a `theorem`, `proposition`, or `corollary`. If it is a standalone result, consider promoting it to `theorem` or `proposition`.",
    },
    LintRuleInfo {
        code: "L305",
        name: "unformalized-theorem",
        category: "Formal Verification",
        default_severity: Severity::Note,
        auto_fixable: false,
        summary: "Manuscript declares `@formal`, but this theorem/corollary has no Lean 4 binding yet",
        explanation: "Add a binding `\"<label>\": \"LeanModule.theorem_name\";` inside `@formal { bindings: { ... } }` to reach 100% formalization coverage.",
    },
];

pub fn explain_lint_rule(code: &str) -> Option<String> {
    let upper = code.trim().to_uppercase();
    let rule = LINT_RULES
        .iter()
        .find(|r| r.code == upper || r.name.eq_ignore_ascii_case(code.trim()))?;

    let fix_badge = if rule.auto_fixable {
        "Yes (`kollyx lint --fix`)"
    } else {
        "No (manual resolution)"
    };

    Some(format!(
        "Lint Rule {} ({})\n\
        ──────────────────────────────────────────────────────────\n\
        Category:       {}\n\
        Default Level:  {:?}\n\
        Auto-Fixable:   {}\n\
        Summary:        {}\n\n\
        Explanation:\n{}\n",
        rule.code,
        rule.name,
        rule.category,
        rule.default_severity,
        fix_badge,
        rule.summary,
        rule.explanation
    ))
}

#[derive(Debug, Clone)]
pub struct TextFix {
    pub file: String,
    pub span: Span,
    pub replacement: String,
    pub rule_code: &'static str,
    pub description: String,
}

#[derive(Debug, Clone, Default)]
pub struct LintReport {
    pub diagnostics: Vec<Diagnostic>,
    pub fixes: Vec<TextFix>,
    pub counts_by_code: BTreeMap<&'static str, usize>,
}

pub fn run_linter(
    program: &Program,
    plan: &BuildPlan,
    index: &DocumentIndex,
    klx_file: &str,
    klx_source: &str,
    allowed_codes: &BTreeSet<String>,
) -> LintReport {
    let mut report = LintReport::default();

    // 1. Run .klx DSL lints (L101..L105)
    lint_klx_dsl(program, plan, klx_file, klx_source, &mut report);

    // L106: fragments that no input places with `\klxuse{name}`
    for frag in plan.fragments.values() {
        let needle = format!("\\klxuse{{{}}}", frag.name);
        let placed = index.file_sources.values().any(|src| src.contains(&needle))
            || plan
                .fragments
                .values()
                .any(|f| f.name != frag.name && f.tex.contains(&needle));
        if !placed {
            report.diagnostics.push(
                Diagnostic::warning(
                    "L106",
                    &frag.file,
                    frag.span,
                    format!("fragment `{}` is never placed in a manuscript", frag.name),
                )
                .with_label("unplaced TeX fragment")
                .with_hint(format!(
                    "write `\\klxuse{{{}}}` in one of the paper's input files",
                    frag.name
                )),
            );
        }
    }

    // 2. Run LaTeX/Markdown typography & math rigor lints (L201..L206)
    for (file, content) in &index.file_sources {
        if file.starts_with("prelude:") {
            continue;
        }
        lint_manuscript_text(file, content, &mut report);
    }

    // 3. Run mathematical proof structure & DAG lints (L301..L305)
    lint_proof_structure(plan, index, &mut report);

    // Fragments are virtual files (`fragment:<name>`): fix the template in the `.klx`, not on disk.
    report.fixes.retain(|f| !f.file.starts_with("fragment:"));

    // Filter out any `--allow <CODE>` rules and inline `@allow(...)` directives
    report.diagnostics.retain(|d| {
        if d.severity != klx_syntax::Severity::Warning {
            return true;
        }
        !crate::is_warning_suppressed(
            d.code,
            &d.file,
            d.span,
            program,
            plan,
            klx_file,
            allowed_codes,
            Some(&index.file_sources),
        )
    });
    report.fixes.retain(|f| {
        !crate::is_warning_suppressed(
            f.rule_code,
            &f.file,
            f.span,
            program,
            plan,
            klx_file,
            allowed_codes,
            Some(&index.file_sources),
        )
    });

    for d in &report.diagnostics {
        *report.counts_by_code.entry(d.code).or_insert(0) += 1;
    }

    report
}

/// Applies all non-overlapping `TextFix`es to their target files on disk.
pub fn apply_lint_fixes(fixes: &[TextFix], base_dir: &Path) -> Result<usize, String> {
    let mut by_file: BTreeMap<String, Vec<&TextFix>> = BTreeMap::new();
    for fix in fixes {
        by_file.entry(fix.file.clone()).or_default().push(fix);
    }

    let mut applied_count = 0usize;

    for (rel_file, mut file_fixes) in by_file {
        let full_path = klx_syntax::resolve_contained_path(base_dir, &rel_file)
            .or_else(|_| klx_syntax::resolve_contained_path(Path::new("."), &rel_file))
            .map_err(|e| format!("invalid path `{}`: {}", rel_file, e))?;
        let mut content = fs::read_to_string(&full_path)
            .map_err(|e| format!("failed to read `{}`: {}", full_path.display(), e))?;

        // Sort descending by span start so replacements don't shift earlier byte offsets
        file_fixes.sort_by(|a, b| b.span.start.cmp(&a.span.start));

        let mut last_start = usize::MAX;
        for fix in file_fixes {
            if fix.span.end <= last_start && fix.span.end <= content.len() {
                content.replace_range(fix.span.start..fix.span.end, &fix.replacement);
                last_start = fix.span.start;
                applied_count += 1;
            }
        }

        fs::write(&full_path, &content)
            .map_err(|e| format!("failed to write fixed `{}`: {}", full_path.display(), e))?;
    }

    Ok(applied_count)
}

fn lint_klx_dsl(
    program: &Program,
    plan: &BuildPlan,
    klx_file: &str,
    klx_source: &str,
    report: &mut LintReport,
) {
    // L101: Unused @var declarations
    let mut declared_vars: BTreeMap<String, (Span, bool)> = BTreeMap::new();
    let mut referenced_vars: BTreeSet<String> = BTreeSet::new();

    for stmt in &program.statements {
        collect_vars_in_stmt(stmt, &mut declared_vars, &mut referenced_vars);
    }

    for (var_name, (span, is_const)) in declared_vars {
        // Fragments are consumed by `\klxuse{...}` in input files (checked by L106).
        if !referenced_vars.contains(&var_name) && !plan.fragments.contains_key(&var_name) {
            let (what, label, usage) = if is_const {
                (
                    "constant",
                    "unused `let` constant",
                    format!("`{}` or `${{{}}}`", var_name, var_name),
                )
            } else {
                (
                    "variable",
                    "unused `@var` declaration",
                    format!("`@{}`", var_name),
                )
            };
            let shown = if is_const {
                var_name.clone()
            } else {
                format!("@{}", var_name)
            };
            report.diagnostics.push(
                Diagnostic::warning(
                    "L101",
                    klx_file,
                    span,
                    format!("{} `{}` is declared but never used", what, shown),
                )
                .with_label(label)
                .with_hint(format!(
                    "reference {} in a target or remove this declaration",
                    usage
                ))
                .with_source(klx_source.to_string()),
            );
        }
    }

    // L102: Unused prelude blocks
    let mut used_preludes = BTreeSet::new();
    for target in &plan.targets {
        if let TargetIr::Paper(p) = target {
            for pr in &p.preludes {
                used_preludes.insert(pr.clone());
            }
        }
    }
    for (name, prelude) in &plan.preludes {
        if !name.contains('.') && !used_preludes.contains(name) {
            report.diagnostics.push(
                Diagnostic::warning(
                    "L102",
                    klx_file,
                    prelude.span,
                    format!(
                        "`prelude {}` is defined but not included in any `paper` target",
                        name
                    ),
                )
                .with_label("unused LaTeX prelude block")
                .with_hint(format!(
                    "add `{}` to `prelude: [...]` in your `paper` target",
                    name
                ))
                .with_source(klx_source.to_string()),
            );
        }
    }

    // L103, L104, L105: Scientific sources checks
    let mut seen_primary_uris: BTreeMap<String, String> = BTreeMap::new();
    for entries in plan.source_blocks.values() {
        for spec in entries {
            let has_explicit_version = spec.chain.first().is_some_and(|ep| match ep {
                klx_syntax::ProviderEndpoint::Provider { reference, .. } => {
                    reference.contains("v1")
                        || reference.contains("v2")
                        || reference.contains("v3")
                        || reference.contains("v4")
                }
                _ => false,
            });

            if spec.expected_blake3.is_none()
                && spec.expected_sha256.is_none()
                && !spec.pinned
                && !has_explicit_version
            {
                report.diagnostics.push(
                    Diagnostic::warning(
                        "L103",
                        klx_file,
                        spec.span,
                        format!(
                            "source `{}` is not pinned with `!sha256(...)`, `!pin`, or an explicit version",
                            spec.id
                        ),
                    )
                    .with_label("unpinned external source")
                    .with_hint(format!("add `!pin` or `!sha256(\"...\")` to `{}` for strict reproducibility", spec.id))
                    .with_source(klx_source.to_string()),
                );
            }

            if spec.chain.len() == 1 && spec.retries <= 1 {
                report.diagnostics.push(Diagnostic {
                    severity: Severity::Note,
                    code: "L104",
                    message: format!(
                        "source `{}` has no fallback mirror (`||`) and no `!retry(n)` policy",
                        spec.id
                    ),
                    span: spec.span,
                    file: klx_file.to_string(),
                    label: Some("single endpoint without retry policy".to_string()),
                    hint: Some(
                        "consider adding `!retry(3)` or a fallback mirror `|| \"https://...\"`"
                            .to_string(),
                    ),
                    notes: Vec::new(),
                    source_override: Some(klx_source.to_string()),
                });
            }

            if let Some(first) = spec.chain.first() {
                let key_uri = match first {
                    klx_syntax::ProviderEndpoint::Provider {
                        scheme, reference, ..
                    } => {
                        format!("{}:{}", scheme.as_str(), reference)
                    }
                    klx_syntax::ProviderEndpoint::MirrorUrl { url, .. } => url.clone(),
                };
                if let Some(prev_id) = seen_primary_uris.insert(key_uri.clone(), spec.id.clone()) {
                    report.diagnostics.push(
                        Diagnostic::warning(
                            "L105",
                            klx_file,
                            spec.span,
                            format!(
                                "source `{}` duplicates the same primary endpoint `{}` already declared by `{}`",
                                spec.id, key_uri, prev_id
                            ),
                        )
                        .with_label("duplicate bibliography source")
                        .with_source(klx_source.to_string()),
                    );
                }
            }
        }
    }
}

fn collect_vars_in_stmt(
    stmt: &Stmt,
    declared: &mut BTreeMap<String, (Span, bool)>,
    referenced: &mut BTreeSet<String>,
) {
    match stmt {
        Stmt::VarDecl(v) => {
            declared.insert(v.name.clone(), (v.span, v.is_const));
            collect_vars_in_expr(&v.value, referenced);
        }
        Stmt::Formal(f) => {
            for kv in &f.properties {
                collect_vars_in_expr(&kv.value, referenced);
            }
        }
        Stmt::Verify(v) => {
            for item in &v.body {
                collect_vars_in_body_item(item, declared, referenced);
            }
        }
        Stmt::Package(p) => {
            for kv in &p.properties {
                collect_vars_in_expr(&kv.value, referenced);
            }
        }
        Stmt::Dependencies(d) => {
            for kv in &d.entries {
                collect_vars_in_expr(&kv.value, referenced);
            }
        }
        Stmt::Data(d) => {
            for entry in &d.entries {
                collect_vars_in_expr(&entry.path, referenced);
            }
        }
        Stmt::Compute(c) => {
            for item in &c.body {
                collect_vars_in_body_item(item, declared, referenced);
            }
        }
        Stmt::Target(t) => {
            for item in &t.body {
                collect_vars_in_body_item(item, declared, referenced);
            }
        }
        Stmt::For(f) => {
            collect_vars_in_expr(&f.iterable, referenced);
            for s in &f.body {
                match s {
                    ScopedItem::Stmt(st) => collect_vars_in_stmt(st, declared, referenced),
                    ScopedItem::Body(b) => collect_vars_in_body_item(b, declared, referenced),
                }
            }
        }
        Stmt::If(i) | Stmt::When(i) => {
            collect_vars_in_expr(&i.condition, referenced);
            for s in i.then_branch.iter().chain(i.else_branch.iter()) {
                match s {
                    ScopedItem::Stmt(st) => collect_vars_in_stmt(st, declared, referenced),
                    ScopedItem::Body(b) => collect_vars_in_body_item(b, declared, referenced),
                }
            }
        }
        Stmt::Match(m) => {
            collect_vars_in_expr(&m.expr, referenced);
            for arm in &m.arms {
                for pat in arm.patterns.iter().flatten() {
                    collect_vars_in_expr(pat, referenced);
                }
                for s in &arm.body {
                    match s {
                        ScopedItem::Stmt(st) => collect_vars_in_stmt(st, declared, referenced),
                        ScopedItem::Body(b) => collect_vars_in_body_item(b, declared, referenced),
                    }
                }
            }
        }
        Stmt::Call(c) => {
            for a in &c.args {
                collect_vars_in_expr(a, referenced);
            }
        }
        // Bodies only contribute references; their local declarations are not project-level vars.
        Stmt::FnDef(f) => collect_vars_in_scoped(&f.body, &mut BTreeMap::new(), referenced),
        Stmt::MacroDef(m) => collect_vars_in_scoped(&m.body, &mut BTreeMap::new(), referenced),
        Stmt::Return(Some(e), _) => collect_vars_in_expr(e, referenced),
        _ => {}
    }
}

fn collect_vars_in_scoped(
    items: &[ScopedItem],
    declared: &mut BTreeMap<String, (Span, bool)>,
    referenced: &mut BTreeSet<String>,
) {
    for s in items {
        match s {
            ScopedItem::Stmt(st) => collect_vars_in_stmt(st, declared, referenced),
            ScopedItem::Body(b) => collect_vars_in_body_item(b, declared, referenced),
        }
    }
}

fn collect_vars_in_body_item(
    item: &BodyItem,
    declared: &mut BTreeMap<String, (Span, bool)>,
    referenced: &mut BTreeSet<String>,
) {
    match item {
        BodyItem::Property(kv) => collect_vars_in_expr(&kv.value, referenced),
        BodyItem::NestedBlock { label, body, .. } => {
            if let Some(l) = label {
                collect_vars_in_expr(l, referenced);
            }
            for sub in body {
                collect_vars_in_body_item(sub, declared, referenced);
            }
        }
        BodyItem::For(f) => {
            collect_vars_in_expr(&f.iterable, referenced);
            for s in &f.body {
                match s {
                    ScopedItem::Stmt(st) => collect_vars_in_stmt(st, declared, referenced),
                    ScopedItem::Body(b) => collect_vars_in_body_item(b, declared, referenced),
                }
            }
        }
        BodyItem::If(i) | BodyItem::When(i) => {
            collect_vars_in_expr(&i.condition, referenced);
            for s in i.then_branch.iter().chain(i.else_branch.iter()) {
                match s {
                    ScopedItem::Stmt(st) => collect_vars_in_stmt(st, declared, referenced),
                    ScopedItem::Body(b) => collect_vars_in_body_item(b, declared, referenced),
                }
            }
        }
        BodyItem::Match(m) => {
            collect_vars_in_expr(&m.expr, referenced);
            for arm in &m.arms {
                for pat in arm.patterns.iter().flatten() {
                    collect_vars_in_expr(pat, referenced);
                }
                for s in &arm.body {
                    match s {
                        ScopedItem::Stmt(st) => collect_vars_in_stmt(st, declared, referenced),
                        ScopedItem::Body(b) => collect_vars_in_body_item(b, declared, referenced),
                    }
                }
            }
        }
    }
}

fn collect_vars_in_expr(expr: &Expr, referenced: &mut BTreeSet<String>) {
    match expr {
        Expr::VarRef(path, _) => {
            if let Some(first) = path.first() {
                referenced.insert(first.clone());
            }
        }
        // `let` constants are referenced by bare name.
        Expr::Ident(name, _) => {
            referenced.insert(name.clone());
        }
        Expr::Interp(parts, _) => {
            for p in parts {
                if let klx_syntax::InterpPart::Expr(e) = p {
                    collect_vars_in_expr(e, referenced);
                }
            }
        }
        Expr::List(items, _) => {
            for item in items {
                collect_vars_in_expr(item, referenced);
            }
        }
        Expr::Map(pairs, _) | Expr::StructInit { fields: pairs, .. } => {
            for kv in pairs {
                collect_vars_in_expr(&kv.value, referenced);
            }
        }
        Expr::Range { start, end, .. } => {
            collect_vars_in_expr(start, referenced);
            collect_vars_in_expr(end, referenced);
        }
        Expr::Call { args, .. } => {
            for a in args {
                collect_vars_in_expr(a, referenced);
            }
        }
        Expr::NamedArg { value, .. } => collect_vars_in_expr(value, referenced),
        Expr::Binary { lhs, rhs, .. } => {
            collect_vars_in_expr(lhs, referenced);
            collect_vars_in_expr(rhs, referenced);
        }
        _ => {}
    }
}

fn lint_manuscript_text(file: &str, content: &str, report: &mut LintReport) {
    // L201: Archaic `$$ ... $$` display math
    let mut cursor = 0usize;
    while let Some(rel) = content[cursor..].find("$$") {
        let start = cursor + rel;
        if let Some(end_rel) = content[start + 2..].find("$$") {
            let end = start + 2 + end_rel + 2;
            let inner = &content[start + 2..start + 2 + end_rel];
            let span = Span::new(start, end);
            let replacement = format!("\\[{}\\]", inner);

            report.diagnostics.push(
                Diagnostic::warning(
                    "L201",
                    file,
                    span,
                    "archaic Plain-TeX `$$ ... $$` display math delimiter used",
                )
                .with_label("prefer LaTeX `\\[ ... \\]` or `\\begin{equation}`")
                .with_hint(
                    "run `kollyx lint --fix` to automatically convert `$$ ... $$` to `\\[ ... \\]`",
                )
                .with_source(content.to_string()),
            );

            report.fixes.push(TextFix {
                file: file.to_string(),
                span,
                replacement,
                rule_code: "L201",
                description: "Convert `$$...$$` to `\\[...\\]`".to_string(),
            });

            cursor = end;
        } else {
            break;
        }
    }

    // L202: Missing non-breaking tie `~` before \cite{...}, \ref{...}, \eqref{...}
    for cmd in ["\\cite{", "\\ref{", "\\eqref{"] {
        let mut pos = 0usize;
        while let Some(rel) = content[pos..].find(cmd) {
            let abs = pos + rel;
            if abs > 0 {
                let prev_byte = content.as_bytes()[abs - 1];
                // Check if preceded by a regular horizontal space ' ' (and not start of line/indent)
                if prev_byte == b' '
                    && abs >= 2
                    && !content.as_bytes()[abs - 2].is_ascii_whitespace()
                {
                    let cmd_end = content[abs..]
                        .find('}')
                        .map(|i| abs + i + 1)
                        .unwrap_or(abs + cmd.len());
                    let span = Span::new(abs - 1, cmd_end);
                    let fix_span = Span::new(abs - 1, abs);
                    let cmd_name = cmd.trim_end_matches('{');

                    report.diagnostics.push(
                        Diagnostic::warning(
                            "L202",
                            file,
                            span,
                            format!("missing non-breaking tie `~` before `{}`", cmd_name),
                        )
                        .with_label(format!(
                            "use `~{}{{...}}` to prevent an orphaned line break",
                            cmd_name
                        ))
                        .with_hint("run `kollyx lint --fix` to replace the space with `~`")
                        .with_source(content.to_string()),
                    );

                    report.fixes.push(TextFix {
                        file: file.to_string(),
                        span: fix_span,
                        replacement: "~".to_string(),
                        rule_code: "L202",
                        description: format!("Insert non-breaking tie `~` before `{}`", cmd_name),
                    });
                }
            }
            pos = abs + cmd.len();
        }
    }

    // L203: Bare multi-letter math operators inside $...$ (e.g. `Spec(`, `Hom(`, `Ker(`, `Gal(`, `sin(`, `log(`)
    for (m_start, m_end, math_slice) in iter_inline_math_spans(content) {
        for op in [
            "Spec", "Hom", "Proj", "Ext", "Tor", "Ker", "Coker", "Gal", "Aut", "sin", "cos", "log",
            "lim",
        ] {
            let pat = format!("{}(", op);
            let mut mpos = 0usize;
            while let Some(rel) = math_slice[mpos..].find(&pat) {
                let abs_op_start = m_start + mpos + rel;
                let prev_ch = if abs_op_start > 0 {
                    content.as_bytes()[abs_op_start - 1]
                } else {
                    b' '
                };
                if prev_ch != b'\\' && !prev_ch.is_ascii_alphabetic() {
                    let span = Span::new(abs_op_start, abs_op_start + op.len());
                    report.diagnostics.push(
                        Diagnostic::warning(
                            "L203",
                            file,
                            span,
                            format!("bare multi-letter operator `{}` in math mode", op),
                        )
                        .with_label(format!(
                            "typesets as italic product of letters; use `\\{}`",
                            op
                        ))
                        .with_hint(format!(
                            "run `kollyx lint --fix` to replace `{}` with `\\{}`",
                            op, op
                        ))
                        .with_source(content.to_string()),
                    );
                    report.fixes.push(TextFix {
                        file: file.to_string(),
                        span,
                        replacement: format!("\\{}", op),
                        rule_code: "L203",
                        description: format!("Replace bare `{}` with `\\{}`", op, op),
                    });
                }
                mpos += rel + pat.len();
            }
        }
        let _ = m_end;
    }

    // L206: Raw ASCII `...` ellipsis
    let mut epos = 0usize;
    while let Some(rel) = content[epos..].find("...") {
        let abs = epos + rel;
        let span = Span::new(abs, abs + 3);
        report.diagnostics.push(
            Diagnostic::warning(
                "L206",
                file,
                span,
                "raw ASCII ellipsis `...` used instead of LaTeX `\\dots`",
            )
            .with_label("replace `...` with `\\dots` for proper mathematical/typographical spacing")
            .with_hint("run `kollyx lint --fix` to convert `...` to `\\dots`")
            .with_source(content.to_string()),
        );
        report.fixes.push(TextFix {
            file: file.to_string(),
            span,
            replacement: "\\dots".to_string(),
            rule_code: "L206",
            description: "Convert `...` to `\\dots`".to_string(),
        });
        epos = abs + 3;
    }
}

fn iter_inline_math_spans(content: &str) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'$' {
                // Skip $$...$$
                if let Some(end_rel) = content[i + 2..].find("$$") {
                    i = i + 2 + end_rel + 2;
                    continue;
                } else {
                    break;
                }
            }
            let start = i + 1;
            if let Some(end_rel) = content[start..].find('$') {
                let end = start + end_rel;
                out.push((start, end, &content[start..end]));
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn lint_proof_structure(plan: &BuildPlan, index: &DocumentIndex, report: &mut LintReport) {
    let has_formal_block = !plan.formal_sets.is_empty();

    // Compute incoming proof references to detect orphan helper lemmas (L304)
    let mut incoming_count: BTreeMap<usize, usize> = BTreeMap::new();
    for &(_from, to) in &index.proof_deps {
        *incoming_count.entry(to).or_insert(0) += 1;
    }

    for item in &index.items {
        let src_opt = index.file_sources.get(&item.file).cloned();

        // L301: Theorem-like environment without \label{...}
        if item.kind != MathKind::Equation && item.label.is_none() {
            let mut diag = Diagnostic::warning(
                "L301",
                &item.file,
                Span::NONE,
                format!(
                    "`\\begin{{{}}}` ({}) has no `\\label{{...}}`",
                    item.env_name,
                    item.title.as_deref().unwrap_or("unlabeled")
                ),
            )
            .with_hint(format!(
                "add `\\label{{{}:...}}` so `kollyx graph` and `@formal` can track it",
                expected_label_prefix(item.kind)
            ));
            if let Some(s) = &src_opt {
                diag = diag.with_source(s.clone());
            }
            report.diagnostics.push(diag);
        }

        // L302: Claim (Theorem/Lemma/Corollary/Proposition) without proof AND without @formal binding
        if matches!(
            item.kind,
            MathKind::Theorem | MathKind::Lemma | MathKind::Corollary | MathKind::Proposition
        ) && item.proof_tex.is_none()
            && item.formal_decl.is_none()
        {
            let mut diag = Diagnostic::warning(
                "L302",
                &item.file,
                item.label_span,
                format!(
                    "{} `{}` has neither a `\\begin{{proof}}` block nor a Lean 4 `@formal` binding",
                    item.kind.as_str(),
                    item.label.as_deref().unwrap_or("unlabeled")
                ),
            )
            .with_label("unproven mathematical claim")
            .with_hint(
                "add a `\\begin{proof}...\\end{proof}` block or link a Lean 4 proof in `@formal`",
            );
            if let Some(s) = &src_opt {
                diag = diag.with_source(s.clone());
            }
            report.diagnostics.push(diag);
        }

        // L303: Label prefix convention (thm:, lem:, def:, cor:, prop:, eq:)
        if let Some(lbl) = &item.label {
            let expected_prefix = expected_label_prefix(item.kind);
            if !lbl.starts_with(&format!("{}:", expected_prefix)) {
                let mut diag = Diagnostic::warning(
                    "L303",
                    &item.file,
                    item.label_span,
                    format!(
                        "label `\\label{{{}}}` on `{}` does not follow the `{}:*` prefix convention",
                        lbl, item.env_name, expected_prefix
                    ),
                )
                .with_label(format!("expected `{}:...` prefix", expected_prefix))
                .with_hint(format!("rename label to `{}:{}`", expected_prefix, lbl));
                if let Some(s) = &src_opt {
                    diag = diag.with_source(s.clone());
                }
                report.diagnostics.push(diag);
            }
        }

        // L304: Orphan helper lemma
        if item.kind == MathKind::Lemma && incoming_count.get(&item.id).copied().unwrap_or(0) == 0 {
            let mut diag = Diagnostic {
                severity: Severity::Note,
                code: "L304",
                message: format!(
                    "helper lemma `{}` is never referenced in any `\\begin{{proof}}` block",
                    item.label.as_deref().unwrap_or("unlabeled")
                ),
                span: item.label_span,
                file: item.file.clone(),
                label: Some("unreferenced lemma in theorem DAG".to_string()),
                hint: Some("reference it with `\\ref{...}` inside a downstream proof or promote it to `theorem`".to_string()),
                notes: Vec::new(),
                source_override: src_opt.clone(),
            };
            let _ = &mut diag;
            report.diagnostics.push(diag);
        }

        // L305: Unformalized theorem/corollary when @formal is active
        if has_formal_block
            && matches!(item.kind, MathKind::Theorem | MathKind::Corollary)
            && item.formal_decl.is_none()
        {
            if let Some(lbl) = &item.label {
                report.diagnostics.push(Diagnostic {
                    severity: Severity::Note,
                    code: "L305",
                    message: format!(
                        "{} `{}` is not yet bound in `@formal` Lean 4 verification block",
                        item.kind.as_str(),
                        lbl
                    ),
                    span: item.label_span,
                    file: item.file.clone(),
                    label: Some("no Lean 4 `@formal` binding".to_string()),
                    hint: Some(format!(
                        "add `\"{}\": \"LeanModule.theorem_name\";` to `@formal`",
                        lbl
                    )),
                    notes: Vec::new(),
                    source_override: src_opt,
                });
            }
        }
    }
}

fn expected_label_prefix(kind: MathKind) -> &'static str {
    match kind {
        MathKind::Theorem => "thm",
        MathKind::Lemma => "lem",
        MathKind::Definition => "def",
        MathKind::Corollary => "cor",
        MathKind::Proposition => "prop",
        MathKind::Equation => "eq",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan_document;
    use klx_eval::{EvalContext, Evaluator};
    use klx_syntax::parse_str;

    #[test]
    fn linter_detects_dsl_typography_and_proof_issues_and_produces_fixes() {
        let klx_src = r#"
            @unused_var = 42;
            prelude unused_macros ```tex
            \newcommand{\Foo}{bar}
            ```
            sources refs {
                unpinned_paper = doi:10.1007/BF02684747 !bib;
            }
        "#;
        let prog = parse_str(klx_src, "test.klx").unwrap();
        let plan = Evaluator::new(EvalContext::default(), ".", "test.klx")
            .eval_program(&prog)
            .unwrap();

        let tex_src = r#"
We cite \cite{unpinned_paper} and write $$x = 1...$$ and $Spec(A)$.
\begin{theorem}[Bad Prefix]\label{wrong:main}
Statement without proof.
\end{theorem}
"#;
        let mut index = DocumentIndex::default();
        index
            .file_sources
            .insert("test.tex".to_string(), tex_src.to_string());
        scan_document(tex_src, "test.tex", &BTreeMap::new(), &mut index);

        let report = run_linter(&prog, &plan, &index, "test.klx", klx_src, &BTreeSet::new());

        let codes: BTreeSet<&str> = report.diagnostics.iter().map(|d| d.code).collect();
        assert!(codes.contains("L101")); // unused @unused_var
        assert!(codes.contains("L102")); // unused prelude
        assert!(codes.contains("L103")); // unpinned source
        assert!(codes.contains("L201")); // archaic $$...$$
        assert!(codes.contains("L202")); // missing ~ before \cite
        assert!(codes.contains("L203")); // bare Spec(A) in math
        assert!(codes.contains("L206")); // raw ... ellipsis
        assert!(codes.contains("L302")); // unproven theorem
        assert!(codes.contains("L303")); // wrong:main instead of thm:main
        assert!(!report.fixes.is_empty());
    }
}
