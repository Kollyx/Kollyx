pub mod cas;
pub mod fmt;
pub mod linter;
pub mod tex_syntax;

pub use cas::{
    CasCheckSummary, CasVerificationReport, lookup_oeis_sequence, run_symbolic_verifications,
};
pub use fmt::{
    FormatFileResult, FormatProjectReport, format_bib_source, format_klx_source,
    format_standalone_file, format_tex_source, run_project_formatter,
};
pub use linter::{
    LINT_RULES, LintReport, LintRuleInfo, TextFix, apply_lint_fixes, explain_lint_rule, run_linter,
};
pub use tex_syntax::{blank_out_comments_preserving_spans, check_latex_syntax};

use klx_eval::{BuildPlan, FormalBinding, FormalStatus, ProverKind, TargetIr};
use klx_syntax::{Diagnostic, Severity, Span, suggest_closest};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

fn normalize_rel_path(p: &str) -> String {
    let s = p.replace('\\', "/");
    s.strip_prefix("./").unwrap_or(&s).to_string()
}

fn extract_comment_allow_codes(line: &str, marker: &str) -> Vec<String> {
    let trimmed = line.trim();
    if !(trimmed.starts_with('%') || trimmed.starts_with("<!--") || trimmed.starts_with("//")) {
        return Vec::new();
    }
    let mut codes = Vec::new();
    let mut rest = trimmed;
    while let Some(pos) = rest.find(marker) {
        let after = &rest[pos + marker.len()..];
        if let Some(close) = after.find(')') {
            for part in after[..close].split(',') {
                let c = part
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_ascii_uppercase();
                if !c.is_empty() {
                    codes.push(c);
                }
            }
            rest = &after[close + 1..];
        } else {
            break;
        }
    }
    codes
}

fn is_suppressed_in_text(src: &str, span: Span, upper_code: &str) -> bool {
    // 1. File-level `@allow-file(...)`
    for line in src.lines() {
        if extract_comment_allow_codes(line, "@allow-file(")
            .iter()
            .any(|c| c == upper_code)
        {
            return true;
        }
    }
    if span == Span::NONE {
        return false;
    }
    // 2. Block/paragraph/equation-level `@allow(...)` on contiguous lines above `span.start`
    let offset = span.start.min(src.len());
    let prefix = &src[..offset];
    let current_line_idx = prefix.bytes().filter(|&b| b == b'\n').count();
    let lines: Vec<&str> = src.lines().collect();
    if current_line_idx >= lines.len() {
        return false;
    }
    if extract_comment_allow_codes(lines[current_line_idx], "@allow(")
        .iter()
        .any(|c| c == upper_code)
    {
        return true;
    }
    let mut idx = current_line_idx;
    while idx > 0 {
        idx -= 1;
        let line = lines[idx];
        if line.trim().is_empty() {
            break;
        }
        if extract_comment_allow_codes(line, "@allow(")
            .iter()
            .any(|c| c == upper_code)
        {
            return true;
        }
    }
    false
}

pub fn is_warning_suppressed(
    code: &str,
    file: &str,
    span: Span,
    program: &klx_syntax::Program,
    plan: &BuildPlan,
    klx_file: &str,
    cli_allowed: &BTreeSet<String>,
    file_sources: Option<&BTreeMap<String, String>>,
) -> bool {
    let upper = code.to_ascii_uppercase();
    if cli_allowed.contains(&upper) {
        return true;
    }
    if let Some(sources) = file_sources {
        let norm_file = normalize_rel_path(file);
        if let Some(src) = sources.get(file).or_else(|| {
            sources
                .iter()
                .find(|(k, _)| normalize_rel_path(k) == norm_file)
                .map(|(_, v)| v)
        }) {
            if is_suppressed_in_text(src, span, &upper) {
                return true;
            }
        }
    }
    if program.allows.is_empty() {
        return false;
    }

    let norm_file = normalize_rel_path(file);
    let norm_klx = normalize_rel_path(klx_file);
    let is_klx_file = norm_file == norm_klx
        || norm_file == "kollyx.klx"
        || Path::new(&norm_file).file_name() == Path::new(&norm_klx).file_name();

    for allow in &program.allows {
        if !allow.codes.iter().any(|c| c == &upper) {
            continue;
        }
        if is_klx_file
            && span != Span::NONE
            && span.start >= allow.target_span.start
            && span.end <= allow.target_span.end
        {
            return true;
        }
        if let Some(frag_name) = file.strip_prefix("fragment:") {
            if let Some(frag) = plan.fragments.get(frag_name) {
                if frag.span.start >= allow.target_span.start
                    && frag.span.end <= allow.target_span.end
                {
                    return true;
                }
            }
        }
        if let Some(pre_name) = file.strip_prefix("prelude:") {
            if let Some(pre) = plan.preludes.get(pre_name) {
                if pre.span.start >= allow.target_span.start
                    && pre.span.end <= allow.target_span.end
                {
                    return true;
                }
            }
        }
        for stmt in &program.statements {
            if let klx_syntax::Stmt::Target(tb) = stmt {
                if tb.kind == klx_syntax::TargetKind::Paper
                    && tb.span.start >= allow.target_span.start
                    && tb.span.end <= allow.target_span.end
                {
                    if let Some(TargetIr::Paper(p)) = plan
                        .targets
                        .iter()
                        .find(|t| matches!(t, TargetIr::Paper(p) if p.name == tb.name))
                    {
                        let matches_input = p
                            .inputs
                            .iter()
                            .any(|inp| normalize_rel_path(inp) == norm_file)
                            || p.variants.iter().any(|v| {
                                v.inputs.as_ref().is_some_and(|inps| {
                                    inps.iter().any(|inp| normalize_rel_path(inp) == norm_file)
                                })
                            });
                        if matches_input {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

pub fn filter_allowed_diagnostics(
    diagnostics: &mut Vec<Diagnostic>,
    program: &klx_syntax::Program,
    plan: &BuildPlan,
    klx_file: &str,
    cli_allowed: &BTreeSet<String>,
    file_sources: Option<&BTreeMap<String, String>>,
) {
    if cli_allowed.is_empty() && program.allows.is_empty() && file_sources.is_none() {
        return;
    }
    diagnostics.retain(|d| {
        if d.severity != Severity::Warning {
            return true;
        }
        !is_warning_suppressed(
            d.code,
            &d.file,
            d.span,
            program,
            plan,
            klx_file,
            cli_allowed,
            file_sources,
        )
    });
}

pub type ItemId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathKind {
    Theorem,
    Lemma,
    Definition,
    Corollary,
    Proposition,
    Equation,
}

impl MathKind {
    pub fn from_env(env: &str) -> Option<Self> {
        match env {
            "theorem" => Some(Self::Theorem),
            "lemma" => Some(Self::Lemma),
            "definition" => Some(Self::Definition),
            "corollary" => Some(Self::Corollary),
            "proposition" => Some(Self::Proposition),
            "equation" | "align" => Some(Self::Equation),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Theorem => "Theorem",
            Self::Lemma => "Lemma",
            Self::Definition => "Definition",
            Self::Corollary => "Corollary",
            Self::Proposition => "Proposition",
            Self::Equation => "Equation",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocatedToken {
    pub value: String,
    pub file: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathItem {
    pub id: ItemId,
    pub kind: MathKind,
    pub env_name: String,
    pub title: Option<String>,
    pub label: Option<String>,
    pub label_span: Span,
    pub statement_tex: String,
    pub proof_tex: Option<String>,
    pub proof_refs: Vec<String>,
    pub proof_ref_tokens: Vec<LocatedToken>,
    pub formal_decl: Option<String>,
    pub formal_binding: Option<FormalBinding>,
    pub file: String,
}

#[derive(Debug, Clone, Default)]
pub struct FormalCoverageReport {
    pub total_deductive_items: usize,
    pub formalized_items: usize,
    pub verified_count: usize,
    pub incomplete_count: usize,
    pub axiom_dependent_count: usize,
    pub coverage_pct: usize,
    pub provers_used: Vec<String>,
    pub bindings_list: Vec<FormalBinding>,
}

impl FormalCoverageReport {
    pub fn ascii_bar(&self, width: usize) -> String {
        let filled = ((self.coverage_pct * width) + 50) / 100;
        let filled = filled.min(width);
        let empty = width.saturating_sub(filled);
        format!(
            "[{}{}] {}%",
            "█".repeat(filled),
            "░".repeat(empty),
            self.coverage_pct
        )
    }

    pub fn summary_line(&self) -> String {
        format!(
            "Formalization Coverage: {} ({} verified, {} axiom-dependent, {} contains sorry/Admitted)",
            self.ascii_bar(20),
            self.verified_count,
            self.axiom_dependent_count,
            self.incomplete_count
        )
    }

    /// Collects the deduplicated, sorted list of all axioms referenced across linked claims.
    pub fn all_axioms(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for b in &self.bindings_list {
            for ax in &b.axioms {
                set.insert(ax.clone());
            }
        }
        set.into_iter().collect()
    }

    /// Renders a Markdown verification report linking each formal claim to its theorem, kernel, and axioms.
    pub fn render_formal_report_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("# Formal Verification Report\n\n");
        out.push_str(&format!(
            "- **Coverage**: {}% ({}/{} deductive items linked)\n",
            self.coverage_pct, self.formalized_items, self.total_deductive_items
        ));
        out.push_str(&format!(
            "- **Status Breakdown**: {} verified, {} axiom-dependent, {} incomplete\n",
            self.verified_count, self.axiom_dependent_count, self.incomplete_count
        ));
        let kernels = if self.provers_used.is_empty() {
            "none".to_string()
        } else {
            self.provers_used.join(", ")
        };
        out.push_str(&format!("- **Kernels**: {}\n", kernels));
        let all_ax = self.all_axioms();
        out.push_str(&format!(
            "- **Axioms Used**: {}\n\n",
            if all_ax.is_empty() {
                "none (axiom-free)".to_string()
            } else {
                all_ax.join(", ")
            }
        ));

        if self.bindings_list.is_empty() {
            out.push_str("_No `@formal` claims were linked in this document._\n");
            return out;
        }

        out.push_str("| Claim | Theorem | Kernel | Status | Axioms | Source |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- |\n");
        for fb in &self.bindings_list {
            let axioms = if fb.axioms.is_empty() {
                "none".to_string()
            } else {
                fb.axioms.join(", ")
            };
            let src = fb.source_file.as_deref().unwrap_or("-");
            out.push_str(&format!(
                "| `{}` | `{}` | {} | {} {} | {} | `{}` |\n",
                fb.label,
                fb.decl,
                fb.prover.display_name(),
                fb.status.badge_icon(),
                fb.status.as_str(),
                axioms,
                src
            ));
        }
        out
    }

    /// Renders a structured JSON verification report linking each formal claim to its theorem, kernel, and axioms.
    pub fn render_formal_report_json(&self) -> String {
        fn esc(s: &str) -> String {
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
        }
        let kernels_json: Vec<String> = self
            .provers_used
            .iter()
            .map(|k| format!("\"{}\"", esc(k)))
            .collect();
        let axioms_json: Vec<String> = self
            .all_axioms()
            .iter()
            .map(|a| format!("\"{}\"", esc(a)))
            .collect();
        let claims_json: Vec<String> = self
            .bindings_list
            .iter()
            .map(|fb| {
                let ax: Vec<String> = fb
                    .axioms
                    .iter()
                    .map(|a| format!("\"{}\"", esc(a)))
                    .collect();
                let src = fb
                    .source_file
                    .as_ref()
                    .map(|s| format!("\"{}\"", esc(s)))
                    .unwrap_or_else(|| "null".to_string());
                format!(
                    "{{\"claim\":\"{}\",\"theorem\":\"{}\",\"kernel\":\"{}\",\"status\":\"{}\",\"axioms\":[{}],\"source_file\":{}}}",
                    esc(&fb.label),
                    esc(&fb.decl),
                    esc(fb.prover.display_name()),
                    esc(fb.status.as_str()),
                    ax.join(","),
                    src
                )
            })
            .collect();
        format!(
            "{{\"total_deductive_items\":{},\"formalized_items\":{},\"verified_count\":{},\"axiom_dependent_count\":{},\"incomplete_count\":{},\"coverage_pct\":{},\"kernels\":[{}],\"axioms_used\":[{}],\"claims\":[{}]}}\n",
            self.total_deductive_items,
            self.formalized_items,
            self.verified_count,
            self.axiom_dependent_count,
            self.incomplete_count,
            self.coverage_pct,
            kernels_json.join(","),
            axioms_json.join(","),
            claims_json.join(",")
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolEntry {
    pub macro_name: String,
    pub expansion: String,
    pub description: Option<String>,
    pub origin_file: String,
    pub span: Span,
}

#[derive(Debug, Clone, Default)]
pub struct DocumentIndex {
    pub items: Vec<MathItem>,
    pub label_to_id: BTreeMap<String, ItemId>,
    pub proof_deps: Vec<(ItemId, ItemId)>, // (theorem_id, depended_on_id)
    pub citations: BTreeSet<String>,
    pub citation_occurrences: Vec<LocatedToken>,
    pub general_refs: BTreeSet<String>,
    pub ref_occurrences: Vec<LocatedToken>,
    pub eq_refs: BTreeSet<String>,
    pub eqref_occurrences: Vec<LocatedToken>,
    pub urls: Vec<LocatedToken>,
    pub symbols: BTreeMap<String, Vec<SymbolEntry>>,
    pub file_sources: BTreeMap<String, String>,
    pub cas_report: CasVerificationReport,
    pub formal_coverage: FormalCoverageReport,
}

impl DocumentIndex {
    /// Returns the labels of in-document theorems/lemmas that `label`'s proof depends on.
    pub fn theorem_dependencies(&self, label: &str) -> Vec<String> {
        let Some(&id) = self.label_to_id.get(label) else {
            return Vec::new();
        };
        let mut deps = BTreeSet::new();
        for &(from, to) in &self.proof_deps {
            if from == id
                && let Some(item) = self.items.iter().find(|it| it.id == to)
                && let Some(dep_lbl) = &item.label
            {
                deps.insert(dep_lbl.clone());
            }
        }
        deps.into_iter().collect()
    }

    /// Renders an article verification report in Markdown linking each theorem to its proof,
    /// kernel, axioms, in-document dependencies, stdlib fingerprint, and package dependencies.
    pub fn render_article_report_markdown(&self, plan: &BuildPlan) -> String {
        let mut out = String::new();
        let cov = &self.formal_coverage;
        let (stdlib_ver, stdlib_hash) = klx_eval::stdlib_fingerprint();

        out.push_str("# Article Verification Report\n\n");
        out.push_str(&format!(
            "- **Formalization Coverage**: {}% ({}/{} deductive items linked)\n",
            cov.coverage_pct, cov.formalized_items, cov.total_deductive_items
        ));
        out.push_str(&format!(
            "- **Status Breakdown**: {} verified, {} axiom-dependent, {} incomplete\n",
            cov.verified_count, cov.axiom_dependent_count, cov.incomplete_count
        ));
        let kernels = if cov.provers_used.is_empty() {
            "none".to_string()
        } else {
            cov.provers_used.join(", ")
        };
        out.push_str(&format!("- **Kernels**: {}\n", kernels));
        let all_ax = cov.all_axioms();
        out.push_str(&format!(
            "- **Axioms Used**: {}\n",
            if all_ax.is_empty() {
                "none (axiom-free)".to_string()
            } else {
                all_ax.join(", ")
            }
        ));
        out.push_str(&format!(
            "- **Stdlib**: `v{}` (`blake3:{}`)\n",
            stdlib_ver,
            &stdlib_hash[..stdlib_hash.len().min(16)]
        ));

        if !plan.dependencies.is_empty() {
            let pkgs: Vec<String> = plan
                .dependencies
                .iter()
                .map(|d| format!("`{} {}`", d.name, d.version_req))
                .collect();
            out.push_str(&format!(
                "- **Package Dependencies**: {}\n",
                pkgs.join(", ")
            ));
        }
        if !plan.formal_sets.is_empty() {
            let sets: Vec<String> = plan
                .formal_sets
                .values()
                .map(|fs| format!("`{}` ({})", fs.name, fs.prover.display_name()))
                .collect();
            out.push_str(&format!("- **Formal Proof Sets**: {}\n", sets.join(", ")));
        }
        out.push('\n');

        if cov.bindings_list.is_empty() {
            out.push_str("_No `@formal` theorems were linked in this article._\n");
            return out;
        }

        out.push_str("## Linked Theorems\n\n");
        out.push_str("| Theorem / Claim | Linked Proof | Kernel | Status | Axioms | Document Dependencies | Source |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- | --- |\n");
        for fb in &cov.bindings_list {
            let axioms = if fb.axioms.is_empty() {
                "none".to_string()
            } else {
                fb.axioms.join(", ")
            };
            let doc_deps = self.theorem_dependencies(&fb.label);
            let deps_col = if doc_deps.is_empty() {
                "-".to_string()
            } else {
                doc_deps.join(", ")
            };
            let src = fb.source_file.as_deref().unwrap_or("-");
            out.push_str(&format!(
                "| `{}` | `{}` | {} | {} {} | {} | {} | `{}` |\n",
                fb.label,
                fb.decl,
                fb.prover.display_name(),
                fb.status.badge_icon(),
                fb.status.as_str(),
                axioms,
                deps_col,
                src
            ));
        }
        out
    }

    /// Renders an article verification report in structured JSON.
    pub fn render_article_report_json(&self, plan: &BuildPlan) -> String {
        fn esc(s: &str) -> String {
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
        }
        let cov = &self.formal_coverage;
        let (stdlib_ver, stdlib_hash) = klx_eval::stdlib_fingerprint();

        let kernels_json: Vec<String> = cov
            .provers_used
            .iter()
            .map(|k| format!("\"{}\"", esc(k)))
            .collect();
        let axioms_json: Vec<String> = cov
            .all_axioms()
            .iter()
            .map(|a| format!("\"{}\"", esc(a)))
            .collect();
        let pkgs_json: Vec<String> = plan
            .dependencies
            .iter()
            .map(|d| {
                format!(
                    "{{\"name\":\"{}\",\"req\":\"{}\"}}",
                    esc(&d.name),
                    esc(&d.version_req)
                )
            })
            .collect();
        let sets_json: Vec<String> = plan
            .formal_sets
            .values()
            .map(|fs| {
                format!(
                    "{{\"name\":\"{}\",\"kernel\":\"{}\",\"toolchain\":\"{}\",\"repo\":\"{}\",\"rev\":\"{}\"}}",
                    esc(&fs.name),
                    esc(fs.prover.display_name()),
                    esc(&fs.toolchain),
                    esc(&fs.repo),
                    esc(&fs.rev)
                )
            })
            .collect();
        let claims_json: Vec<String> = cov
            .bindings_list
            .iter()
            .map(|fb| {
                let ax: Vec<String> = fb.axioms.iter().map(|a| format!("\"{}\"", esc(a))).collect();
                let deps: Vec<String> = self
                    .theorem_dependencies(&fb.label)
                    .iter()
                    .map(|d| format!("\"{}\"", esc(d)))
                    .collect();
                let src = fb
                    .source_file
                    .as_ref()
                    .map(|s| format!("\"{}\"", esc(s)))
                    .unwrap_or_else(|| "null".to_string());
                format!(
                    "{{\"claim\":\"{}\",\"theorem\":\"{}\",\"kernel\":\"{}\",\"status\":\"{}\",\"axioms\":[{}],\"document_dependencies\":[{}],\"source_file\":{}}}",
                    esc(&fb.label),
                    esc(&fb.decl),
                    esc(fb.prover.display_name()),
                    esc(fb.status.as_str()),
                    ax.join(","),
                    deps.join(","),
                    src
                )
            })
            .collect();

        format!(
            "{{\"total_deductive_items\":{},\"formalized_items\":{},\"verified_count\":{},\"axiom_dependent_count\":{},\"incomplete_count\":{},\"coverage_pct\":{},\"stdlib\":{{\"version\":\"{}\",\"blake3\":\"{}\"}},\"kernels\":[{}],\"axioms_used\":[{}],\"package_dependencies\":[{}],\"formal_sets\":[{}],\"claims\":[{}]}}\n",
            cov.total_deductive_items,
            cov.formalized_items,
            cov.verified_count,
            cov.axiom_dependent_count,
            cov.incomplete_count,
            cov.coverage_pct,
            esc(stdlib_ver),
            esc(&stdlib_hash),
            kernels_json.join(","),
            axioms_json.join(","),
            pkgs_json.join(","),
            sets_json.join(","),
            claims_json.join(",")
        )
    }

    pub fn to_dot(&self) -> String {
        let mut out = String::from(
            "digraph TheoremDAG {\n  rankdir=LR;\n  node [shape=box, style=\"rounded,filled\", fillcolor=\"#f8fafc\", fontname=\"Inter\"];\n",
        );
        for item in &self.items {
            if item.kind == MathKind::Equation {
                continue;
            }
            let lbl = item.label.as_deref().unwrap_or("unlabeled");
            let formal_badge = match &item.formal_binding {
                Some(fb) => format!(
                    " [{} {} {}]",
                    fb.prover.display_name(),
                    fb.status.badge_icon(),
                    fb.status.as_str()
                ),
                None => String::new(),
            };
            let title_part = item
                .title
                .as_ref()
                .map(|t| format!(" ({})", t))
                .unwrap_or_default();
            out.push_str(&format!(
                "  n{} [label=\"{}: {}{}{}\"];\n",
                item.id,
                item.kind.as_str(),
                lbl,
                title_part,
                formal_badge
            ));
        }
        for (from, to) in &self.proof_deps {
            out.push_str(&format!("  n{} -> n{};\n", from, to));
        }
        out.push_str("}\n");
        out
    }

    pub fn to_mermaid(&self) -> String {
        let mut out = String::from("flowchart LR\n");
        for item in &self.items {
            if item.kind == MathKind::Equation {
                continue;
            }
            let lbl = item.label.as_deref().unwrap_or("unlabeled");
            let badge = match &item.formal_binding {
                Some(fb) => format!(" {}{}", fb.status.badge_icon(), fb.prover.display_name()),
                None => String::new(),
            };
            out.push_str(&format!(
                "  n{}[\"{}: {}{}\"]\n",
                item.id,
                item.kind.as_str(),
                lbl,
                badge
            ));
        }
        for (from, to) in &self.proof_deps {
            out.push_str(&format!("  n{} --> n{}\n", from, to));
        }
        out
    }

    pub fn to_json(&self) -> String {
        let mut nodes = Vec::new();
        for item in &self.items {
            if item.kind == MathKind::Equation {
                continue;
            }
            let lbl = item.label.as_deref().unwrap_or("");
            let formal = item.formal_decl.as_deref().unwrap_or("");
            nodes.push(format!(
                "    {{\"id\": {}, \"kind\": \"{}\", \"label\": \"{}\", \"formal\": \"{}\"}}",
                item.id,
                item.kind.as_str(),
                lbl,
                formal
            ));
        }
        let mut edges = Vec::new();
        for (from, to) in &self.proof_deps {
            edges.push(format!("    {{\"from\": {}, \"to\": {}}}", from, to));
        }
        format!(
            "{{\n  \"nodes\": [\n{}\n  ],\n  \"edges\": [\n{}\n  ]\n}}\n",
            nodes.join(",\n"),
            edges.join(",\n")
        )
    }
}

pub fn analyze_plan(
    plan: &BuildPlan,
    base_dir: &Path,
) -> Result<(DocumentIndex, Vec<Diagnostic>), Diagnostic> {
    let mut index = DocumentIndex::default();
    let mut diagnostics = Vec::new();

    // 1. Index all prelude macros for symbol glossary & conflict detection + compile-time LaTeX syntax check
    for (name, prelude) in &plan.preludes {
        let origin = format!("prelude:{}", name);
        index
            .file_sources
            .insert(origin.clone(), prelude.raw_tex.clone());
        diagnostics.extend(check_latex_syntax(&prelude.raw_tex, &origin));
        scan_macros(&prelude.raw_tex, &origin, &mut index.symbols);
    }

    // Collect formal bindings across all multi-prover @formal blocks in the plan
    let mut formal_bindings = BTreeMap::new();
    let mut rich_formal_bindings = BTreeMap::new();
    for fspec in plan.formal_sets.values() {
        for (k, v) in &fspec.bindings {
            formal_bindings.insert(k.clone(), v.clone());
        }
        for (k, fb) in &fspec.rich_bindings {
            rich_formal_bindings.insert(k.clone(), fb.clone());
        }
    }

    // 2. Scan all input files referenced by Paper and Exam targets + compile-time LaTeX/Math syntax check
    let mut scanned_files = BTreeSet::new();
    for target in &plan.targets {
        match target {
            TargetIr::Paper(paper) => {
                for input_rel in &paper.inputs {
                    if !scanned_files.insert(input_rel.clone()) {
                        continue;
                    }
                    let resolved_path = klx_syntax::resolve_contained_path(base_dir, input_rel)
                        .or_else(|_| klx_syntax::resolve_contained_path(Path::new("."), input_rel));
                    match resolved_path {
                        Ok(full_path) => match fs::read_to_string(&full_path) {
                            Ok(content) => {
                                index
                                    .file_sources
                                    .insert(input_rel.clone(), content.clone());
                                diagnostics.extend(check_latex_syntax(&content, input_rel));
                                scan_document(&content, input_rel, &formal_bindings, &mut index);
                            }
                            Err(err) => {
                                diagnostics.push(
                                    Diagnostic::file_error("E0400", &full_path, &err)
                                        .with_note(format!(
                                            "referenced by target `paper {}` in `inputs`",
                                            paper.name
                                        ))
                                        .with_hint(format!(
                                            "create `{}` or remove it from `inputs: [...]`",
                                            input_rel
                                        )),
                                );
                            }
                        },
                        Err(reason) => {
                            diagnostics.push(
                                Diagnostic::error(
                                    "E0400",
                                    input_rel,
                                    Span::NONE,
                                    format!("invalid input path `{}`: {}", input_rel, reason),
                                )
                                .with_note(format!(
                                    "referenced by target `paper {}` in `inputs`",
                                    paper.name
                                )),
                            );
                        }
                    }
                }
            }
            TargetIr::Exam(exam) => {
                if !exam.bank.is_empty() && scanned_files.insert(exam.bank.clone()) {
                    if let Ok(full_path) = klx_syntax::resolve_contained_path(base_dir, &exam.bank)
                        .or_else(|_| klx_syntax::resolve_contained_path(Path::new("."), &exam.bank))
                        && let Ok(content) = fs::read_to_string(&full_path)
                    {
                        index
                            .file_sources
                            .insert(exam.bank.clone(), content.clone());
                        diagnostics.extend(check_latex_syntax(&content, &exam.bank));
                    }
                }
            }
            TargetIr::Atlas(atlas) => {
                for rel in &atlas.styles {
                    if rel.starts_with("https://") || rel.starts_with("http://") {
                        continue;
                    }
                    let rel_path = Path::new(rel);
                    let escapes = rel_path.is_absolute()
                        || rel_path.components().any(|c| {
                            matches!(
                                c,
                                std::path::Component::ParentDir | std::path::Component::Prefix(_)
                            )
                        });
                    if !escapes && !base_dir.join(rel).exists() {
                        let atlas_file = plan
                            .item_docs
                            .iter()
                            .find(|d| d.kind == "atlas" && d.name == atlas.name)
                            .map(|d| d.file.as_str())
                            .unwrap_or("kollyx.klx");
                        diagnostics.push(
                            Diagnostic::warning(
                                "W0322",
                                atlas_file,
                                Span::NONE,
                                format!("atlas `{}` could not find style `{}`", atlas.name, rel),
                            )
                            .with_hint(
                                "check the `styles` path or remove it if not using `theme: \"custom\"`",
                            ),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    // 2b. Template fragments: `\klxuse{name}` must name a fragment, and each fragment is scanned
    //     like an input file so its labels, theorems and proofs join the dependency graph.
    let input_files: Vec<(String, String)> = index
        .file_sources
        .iter()
        .filter(|(f, _)| !f.starts_with("prelude:"))
        .map(|(f, s)| (f.clone(), s.clone()))
        .collect();
    for (file, src) in &input_files {
        let mut from = 0;
        while let Some(rel) = src[from..].find("\\klxuse{") {
            let start = from + rel;
            let name_start = start + "\\klxuse{".len();
            let Some(close) = src[name_start..].find('}') else {
                break;
            };
            let name = src[name_start..name_start + close].trim();
            if !plan.fragments.contains_key(name) {
                let mut diag = Diagnostic::error(
                    "E0402",
                    file,
                    Span::new(start, name_start + close + 1),
                    format!("`\\klxuse{{{}}}` names an undefined fragment", name),
                )
                .with_label("no `@name = template(...)` with this name")
                .with_source(src.clone());
                diag = match suggest_closest(name, plan.fragments.keys().map(String::as_str)) {
                    Some(c) => diag.with_hint(format!("did you mean `\\klxuse{{{}}}`?", c)),
                    None => {
                        diag.with_hint("declare it in the `.klx` file: `@name = my_template(...);`")
                    }
                };
                diagnostics.push(diag);
            }
            from = name_start + close + 1;
        }
    }
    for frag in plan.fragments.values() {
        let virt = format!("fragment:{}", frag.name);
        index.file_sources.insert(virt.clone(), frag.tex.clone());
        diagnostics.extend(check_latex_syntax(&frag.tex, &virt));
        scan_document(&frag.tex, &virt, &formal_bindings, &mut index);
    }

    // 3. Build theorem dependency edges from `proof_refs`
    let item_count = index.items.len();
    for i in 0..item_count {
        let ref_tokens = index.items[i].proof_ref_tokens.clone();
        for tok in ref_tokens {
            if let Some(&target_id) = index.label_to_id.get(&tok.value) {
                if !index.proof_deps.contains(&(i, target_id)) {
                    index.proof_deps.push((i, target_id));
                }
            } else {
                let mut diag = Diagnostic::error(
                    "E0401",
                    &tok.file,
                    tok.span,
                    format!("proof references undefined label `\\ref{{{}}}`", tok.value),
                )
                .with_label("undefined theorem/lemma label in proof");
                if let Some(src) = index.file_sources.get(&tok.file) {
                    diag = diag.with_source(src.clone());
                }
                if let Some(closest) =
                    suggest_closest(&tok.value, index.label_to_id.keys().map(String::as_str))
                {
                    diag = diag.with_hint(format!("did you mean `\\ref{{{}}}`?", closest));
                }
                diagnostics.push(diag);
            }
        }
    }

    // 4. Populate rich multi-prover formal bindings & compute Formalization Coverage report
    let mut total_deductive = 0usize;
    let mut formalized_count = 0usize;
    let mut verified_count = 0usize;
    let mut incomplete_count = 0usize;
    let mut axiom_dep_count = 0usize;
    let mut weighted_points = 0usize;
    let mut provers_set = BTreeSet::new();
    let mut bindings_list = Vec::new();

    for item in &mut index.items {
        if item.kind != MathKind::Equation {
            total_deductive += 1;
            if let Some(lbl) = &item.label {
                let fb_opt = rich_formal_bindings.get(lbl).cloned().or_else(|| {
                    formal_bindings.get(lbl).map(|decl| FormalBinding {
                        label: lbl.clone(),
                        decl: decl.clone(),
                        prover: ProverKind::Lean4,
                        status: FormalStatus::Verified,
                        axioms: Vec::new(),
                        source_file: None,
                    })
                });
                if let Some(fb) = fb_opt {
                    formalized_count += 1;
                    provers_set.insert(fb.prover.display_name().to_string());
                    match fb.status {
                        FormalStatus::Verified => {
                            verified_count += 1;
                            weighted_points += 100;
                        }
                        FormalStatus::AxiomDependent => {
                            axiom_dep_count += 1;
                            weighted_points += 70;
                        }
                        FormalStatus::Incomplete => {
                            incomplete_count += 1;
                            weighted_points += 40;
                        }
                    }
                    bindings_list.push(fb.clone());
                    item.formal_binding = Some(fb);
                }
            }
        }
    }

    let coverage_pct = if total_deductive == 0 {
        if !rich_formal_bindings.is_empty() {
            100
        } else {
            0
        }
    } else {
        (weighted_points + (total_deductive / 2)) / total_deductive
    };

    index.formal_coverage = FormalCoverageReport {
        total_deductive_items: total_deductive,
        formalized_items: formalized_count,
        verified_count,
        incomplete_count,
        axiom_dependent_count: axiom_dep_count,
        coverage_pct: coverage_pct.min(100),
        provers_used: provers_set.into_iter().collect(),
        bindings_list,
    };

    // 5. Run compile-time symbolic CAS verifications (@verify / @check_eq)
    let cas_report = run_symbolic_verifications(plan, "kollyx.klx");
    diagnostics.extend(cas_report.diagnostics.clone());
    index.cas_report = cas_report;

    // 6. Run `kollyx check` validations
    run_static_checks(plan, &index, &formal_bindings, &mut diagnostics);

    Ok((index, diagnostics))
}

pub fn scan_document(
    raw_content: &str,
    file_name: &str,
    formal_bindings: &BTreeMap<String, String>,
    index: &mut DocumentIndex,
) {
    scan_macros(raw_content, file_name, &mut index.symbols);
    let stripped = blank_out_comments_preserving_spans(raw_content);
    let content = stripped.as_str();

    for cmd in [
        "\\cite{",
        "\\textcite{",
        "\\parencite{",
        "\\autocite{",
        "\\citeauthor{",
        "\\citeyear{",
    ] {
        for tok in scan_located_args(content, cmd, file_name, true, 0) {
            index.citations.insert(tok.value.clone());
            index.citation_occurrences.push(tok);
        }
    }
    for cmd in ["\\ref{", "\\cref{", "\\Cref{"] {
        for tok in scan_located_args(content, cmd, file_name, true, 0) {
            index.general_refs.insert(tok.value.clone());
            index.ref_occurrences.push(tok);
        }
    }
    for tok in scan_located_args(content, "\\eqref{", file_name, false, 0) {
        index.eq_refs.insert(tok.value.clone());
        index.eqref_occurrences.push(tok);
    }
    for tok in scan_located_args(content, "\\url{", file_name, false, 0) {
        index.urls.push(tok);
    }
    for tok in scan_located_args(content, "\\href{", file_name, false, 0) {
        index.urls.push(tok);
    }

    let envs = [
        "theorem",
        "lemma",
        "definition",
        "corollary",
        "proposition",
        "equation",
        "align",
    ];

    let mut cursor = 0;
    while cursor < content.len() {
        let rest = &content[cursor..];
        let mut earliest: Option<(usize, &str, MathKind)> = None;

        for env in &envs {
            let begin_tag = format!("\\begin{{{}}}", env);
            if let Some(pos) = rest.find(&begin_tag) {
                let kind = MathKind::from_env(env).unwrap();
                if earliest.is_none() || pos < earliest.unwrap().0 {
                    earliest = Some((pos, env, kind));
                }
            }
        }

        let Some((rel_start, env_name, kind)) = earliest else {
            break;
        };

        let begin_tag = format!("\\begin{{{}}}", env_name);
        let end_tag = format!("\\end{{{}}}", env_name);
        let body_start = cursor + rel_start + begin_tag.len();

        let Some(rel_end) = content[body_start..].find(&end_tag) else {
            break;
        };
        let body_end = body_start + rel_end;
        let raw_body_slice = &content[body_start..body_end];
        let trim_offset = raw_body_slice.len() - raw_body_slice.trim_start().len();
        let raw_body = raw_body_slice.trim();
        let raw_body_abs_start = body_start + trim_offset;

        // Parse optional [Title]
        let (title, body_after_title, after_title_abs_start) = if raw_body.starts_with('[') {
            if let Some(close_bracket) = raw_body.find(']') {
                let rest_slice = &raw_body[close_bracket + 1..];
                let rest_trim_offset = rest_slice.len() - rest_slice.trim_start().len();
                (
                    Some(raw_body[1..close_bracket].trim().to_string()),
                    rest_slice.trim(),
                    raw_body_abs_start + close_bracket + 1 + rest_trim_offset,
                )
            } else {
                (None, raw_body, raw_body_abs_start)
            }
        } else {
            (None, raw_body, raw_body_abs_start)
        };

        let label_tok = scan_located_args(
            body_after_title,
            "\\label{",
            file_name,
            false,
            after_title_abs_start,
        )
        .into_iter()
        .next();
        let label = label_tok.as_ref().map(|t| t.value.clone());
        let label_span = label_tok.as_ref().map(|t| t.span).unwrap_or(Span::NONE);
        let statement_tex = strip_label_commands(body_after_title);

        let after_env = body_end + end_tag.len();
        let trailing = content[after_env..].trim_start();
        let (proof_tex, proof_refs, proof_ref_tokens, next_cursor) =
            if trailing.starts_with("\\begin{proof}") {
                let ws_skipped = content.len() - after_env - trailing.len();
                let p_start = after_env + ws_skipped + "\\begin{proof}".len();
                if let Some(p_rel_end) = content[p_start..].find("\\end{proof}") {
                    let p_slice = &content[p_start..p_start + p_rel_end];
                    let p_trim_off = p_slice.len() - p_slice.trim_start().len();
                    let p_body = p_slice.trim().to_string();
                    let mut p_tokens = Vec::new();
                    for cmd in ["\\ref{", "\\cref{", "\\Cref{"] {
                        p_tokens.extend(scan_located_args(
                            &p_body,
                            cmd,
                            file_name,
                            true,
                            p_start + p_trim_off,
                        ));
                    }
                    let mut prefs = Vec::new();
                    for t in &p_tokens {
                        if !prefs.contains(&t.value) {
                            prefs.push(t.value.clone());
                        }
                    }
                    (
                        Some(p_body),
                        prefs,
                        p_tokens,
                        p_start + p_rel_end + "\\end{proof}".len(),
                    )
                } else {
                    (None, Vec::new(), Vec::new(), after_env)
                }
            } else {
                (None, Vec::new(), Vec::new(), after_env)
            };

        let id = index.items.len();
        let formal_decl = label.as_ref().and_then(|l| formal_bindings.get(l).cloned());
        let formal_binding = formal_decl.as_ref().map(|d| FormalBinding {
            label: label.clone().unwrap_or_default(),
            decl: d.clone(),
            prover: ProverKind::Lean4,
            status: FormalStatus::Verified,
            axioms: Vec::new(),
            source_file: None,
        });
        if let Some(lbl) = &label {
            index.label_to_id.insert(lbl.clone(), id);
        }

        index.items.push(MathItem {
            id,
            kind,
            env_name: env_name.to_string(),
            title,
            label,
            label_span,
            statement_tex,
            proof_tex,
            proof_refs,
            proof_ref_tokens,
            formal_decl,
            formal_binding,
            file: file_name.to_string(),
        });

        cursor = next_cursor;
    }
}

fn run_static_checks(
    plan: &BuildPlan,
    index: &DocumentIndex,
    formal_bindings: &BTreeMap<String, String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    // 1. Citation vs Sources / BibTeX check (with exact source span & fuzzy suggestions!)
    let mut defined_bib_keys = BTreeMap::new();
    for entries in plan.source_blocks.values() {
        for e in entries {
            defined_bib_keys.insert(e.id.clone(), e.span);
        }
    }

    for tok in &index.citation_occurrences {
        if !defined_bib_keys.contains_key(&tok.value) {
            let mut diag = Diagnostic::error(
                "E0402",
                &tok.file,
                tok.span,
                format!(
                    "citation `\\cite{{{}}}` is missing from `sources` / `.bib`",
                    tok.value
                ),
            )
            .with_label("undefined citation key");
            if let Some(src) = index.file_sources.get(&tok.file) {
                diag = diag.with_source(src.clone());
            }
            if let Some(closest) =
                suggest_closest(&tok.value, defined_bib_keys.keys().map(String::as_str))
            {
                diag = diag.with_hint(format!(
                    "did you mean `\\cite{{{}}}`? Or add `{}` to your `sources` block in `kollyx.klx`",
                    closest, tok.value
                ));
            } else {
                diag = diag.with_hint(format!(
                    "add `{} = arxiv:... !bib;` to your `sources` block in `kollyx.klx`",
                    tok.value
                ));
            }
            diagnostics.push(diag);
        }
    }

    for (defined, &span) in &defined_bib_keys {
        if !index.citations.contains(defined) {
            diagnostics.push(
                Diagnostic::warning(
                    "W0401",
                    "kollyx.klx",
                    span,
                    format!(
                        "bibliography source `{}` is declared in `sources` but never cited via `\\cite{{{}}}`",
                        defined, defined
                    ),
                )
                .with_label("unused bibliography entry")
                .with_hint(format!("cite it with `\\cite{{{}}}` or remove it from `sources`", defined)),
            );
        }
    }

    // 2. Unreferenced \eqref check (with exact equation \label span)
    for item in &index.items {
        if item.kind == MathKind::Equation {
            if let Some(lbl) = &item.label {
                if !index.eq_refs.contains(lbl) && !index.general_refs.contains(lbl) {
                    let mut diag = Diagnostic::warning(
                        "W0402",
                        &item.file,
                        item.label_span,
                        format!(
                            "unreferenced equation label `\\label{{{}}}` (no matching `\\eqref{{{}}}` found)",
                            lbl, lbl
                        ),
                    )
                    .with_label("equation is numbered and labeled but never referenced")
                    .with_hint(format!("reference it via `\\eqref{{{}}}` or use `equation*` / `\\notag`", lbl));
                    if let Some(src) = index.file_sources.get(&item.file) {
                        diag = diag.with_source(src.clone());
                    }
                    diagnostics.push(diag);
                }
            }
        }
    }

    // 3. Dead \ref / \eqref check (with exact span & fuzzy suggestions!)
    for tok in index
        .ref_occurrences
        .iter()
        .chain(index.eqref_occurrences.iter())
    {
        if !index.label_to_id.contains_key(&tok.value) {
            let mut diag = Diagnostic::error(
                "E0403",
                &tok.file,
                tok.span,
                format!("dangling reference to undefined label `{}`", tok.value),
            )
            .with_label("target `\\label{...}` not found in manuscript");
            if let Some(src) = index.file_sources.get(&tok.file) {
                diag = diag.with_source(src.clone());
            }
            if let Some(closest) =
                suggest_closest(&tok.value, index.label_to_id.keys().map(String::as_str))
            {
                diag = diag.with_hint(format!("did you mean `{}`?", closest));
            }
            diagnostics.push(diag);
        }
    }

    // 4. Notation conflict check across preludes and files
    for (macro_name, defs) in &index.symbols {
        if defs.len() > 1 {
            let first_exp = &defs[0].expansion;
            if let Some(conflict) = defs.iter().find(|d| &d.expansion != first_exp) {
                let origins: Vec<String> = defs
                    .iter()
                    .map(|d| format!("`{}` (`{}`)", d.origin_file, d.expansion))
                    .collect();
                let mut diag = Diagnostic::error(
                    "E0404",
                    &conflict.origin_file,
                    conflict.span,
                    format!(
                        "notation conflict for macro `{}`: conflicting expansions across {}",
                        macro_name,
                        origins.join(" vs ")
                    ),
                )
                .with_label("conflicting LaTeX macro redefinition")
                .with_hint(
                    "unify the macro definition in `prelude global` or rename one of the operators",
                );
                if let Some(src) = index.file_sources.get(&conflict.origin_file) {
                    diag = diag.with_source(src.clone());
                }
                diagnostics.push(diag);
            }
        }
    }

    // 5. Broken link / malformed URL check
    for tok in &index.urls {
        if tok.value.contains(' ')
            || (!tok.value.starts_with("https://")
                && !tok.value.starts_with("http://")
                && !tok.value.starts_with("mailto:"))
        {
            let mut diag = Diagnostic::error(
                "E0405",
                &tok.file,
                tok.span,
                format!("malformed or broken URL `{}`", tok.value),
            )
            .with_label("invalid URL scheme or unescaped spaces")
            .with_hint("use a full `https://...` or `mailto:...` URI without spaces");
            if let Some(src) = index.file_sources.get(&tok.file) {
                diag = diag.with_source(src.clone());
            }
            diagnostics.push(diag);
        }
    }

    // 6. Lean 4 @formal binding check
    for (lbl, decl) in formal_bindings {
        if !index.label_to_id.contains_key(lbl) {
            let mut diag = Diagnostic::error(
                "E0406",
                "kollyx.klx",
                Span::NONE,
                format!(
                    "`@formal` binding `{}` -> `{}` does not match any `\\label{{{}}}` in the manuscript",
                    lbl, decl, lbl
                ),
            );
            if let Some(closest) =
                suggest_closest(lbl, index.label_to_id.keys().map(String::as_str))
            {
                diag = diag.with_hint(format!("did you mean label `{}`?", closest));
            } else {
                diag = diag.with_hint(format!(
                    "add `\\label{{{}}}` to the corresponding theorem in your `.tex`/`.md` file",
                    lbl
                ));
            }
            diagnostics.push(diag);
        }
    }

    // 7. Cycle check in theorem dependency graph
    if let Some(cycle) = detect_cycle(index.items.len(), &index.proof_deps) {
        let cycle_labels: Vec<String> = cycle
            .into_iter()
            .map(|id| {
                index.items[id]
                    .label
                    .clone()
                    .unwrap_or_else(|| format!("item#{}", id))
            })
            .collect();
        diagnostics.push(
            Diagnostic::error(
                "E0407",
                "kollyx graph",
                Span::NONE,
                format!(
                    "circular logical dependency detected in theorem proofs: {}",
                    cycle_labels.join(" -> ")
                ),
            )
            .with_hint("break the proof cycle so the theorem dependency graph forms a valid DAG"),
        );
    }
}

fn detect_cycle(num_nodes: usize, edges: &[(ItemId, ItemId)]) -> Option<Vec<ItemId>> {
    let mut adj = vec![Vec::new(); num_nodes];
    for &(u, v) in edges {
        if u < num_nodes && v < num_nodes {
            adj[u].push(v);
        }
    }
    let mut state = vec![0u8; num_nodes];
    let mut stack = Vec::new();

    fn dfs(
        u: usize,
        adj: &[Vec<usize>],
        state: &mut [u8],
        stack: &mut Vec<usize>,
    ) -> Option<Vec<usize>> {
        state[u] = 1;
        stack.push(u);
        for &v in &adj[u] {
            if state[v] == 1 {
                let pos = stack.iter().position(|&x| x == v).unwrap_or(0);
                let mut cycle = stack[pos..].to_vec();
                cycle.push(v);
                return Some(cycle);
            } else if state[v] == 0 {
                if let Some(c) = dfs(v, adj, state, stack) {
                    return Some(c);
                }
            }
        }
        stack.pop();
        state[u] = 2;
        None
    }

    for i in 0..num_nodes {
        if state[i] == 0 {
            if let Some(cycle) = dfs(i, &adj, &mut state, &mut stack) {
                return Some(cycle);
            }
        }
    }
    None
}

pub fn scan_macros(
    content: &str,
    origin_file: &str,
    symbols: &mut BTreeMap<String, Vec<SymbolEntry>>,
) {
    let mut line_offset = 0usize;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim();
        let trim_start_off = line.len() - line.trim_start().len();
        for cmd in [
            "\\newcommand{",
            "\\renewcommand{",
            "\\DeclareMathOperator{",
            "\\NewDocumentCommand{",
            "\\RenewDocumentCommand{",
            "\\DeclarePairedDelimiter{",
        ] {
            if let Some(pos) = trimmed.find(cmd) {
                let after = &trimmed[pos + cmd.len()..];
                if let Some(end_name) = after.find('}') {
                    let macro_name = after[..end_name].trim().to_string();
                    let rest = &after[end_name + 1..];
                    let expansion = extract_balanced_braces(rest).unwrap_or_default();
                    let description = trimmed
                        .find('%')
                        .map(|idx| trimmed[idx + 1..].trim().to_string());
                    let span_start = line_offset + trim_start_off + pos;
                    let span_end = span_start + cmd.len() + end_name + 1;
                    symbols
                        .entry(macro_name.clone())
                        .or_default()
                        .push(SymbolEntry {
                            macro_name,
                            expansion,
                            description,
                            origin_file: origin_file.to_string(),
                            span: Span::new(span_start, span_end),
                        });
                }
            }
        }
        line_offset += line.len();
    }
}

fn extract_balanced_braces(s: &str) -> Option<String> {
    let open = s.find('{')?;
    let mut depth = 0usize;
    for (idx, ch) in s[open..].char_indices() {
        if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return Some(s[open + 1..open + idx].to_string());
            }
        }
    }
    None
}

fn scan_located_args(
    content: &str,
    prefix: &str,
    file: &str,
    split_commas: bool,
    base_offset: usize,
) -> Vec<LocatedToken> {
    let mut out = Vec::new();
    let mut cursor = 0;
    while let Some(pos) = content[cursor..].find(prefix) {
        let cmd_start = cursor + pos;
        let arg_start = cmd_start + prefix.len();
        if let Some(end) = content[arg_start..].find('}') {
            let cmd_end = arg_start + end + 1;
            let arg = &content[arg_start..arg_start + end];
            if split_commas {
                let mut sub_off = 0usize;
                for part in arg.split(',') {
                    let trim_left = part.len() - part.trim_start().len();
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        let s = base_offset + arg_start + sub_off + trim_left;
                        let e = s + trimmed.len();
                        out.push(LocatedToken {
                            value: trimmed.to_string(),
                            file: file.to_string(),
                            span: Span::new(s, e),
                        });
                    }
                    sub_off += part.len() + 1;
                }
            } else {
                let trimmed = arg.trim();
                if !trimmed.is_empty() {
                    out.push(LocatedToken {
                        value: trimmed.to_string(),
                        file: file.to_string(),
                        span: Span::new(base_offset + cmd_start, base_offset + cmd_end),
                    });
                }
            }
            cursor = cmd_end;
        } else {
            break;
        }
    }
    out
}

fn strip_label_commands(content: &str) -> String {
    let mut out = content.to_string();
    while let Some(pos) = out.find("\\label{") {
        if let Some(end) = out[pos..].find('}') {
            out.replace_range(pos..pos + end + 1, "");
        } else {
            break;
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_theorem_dag_and_detects_notation_conflicts() {
        let mut index = DocumentIndex::default();
        let mut formal = BTreeMap::new();
        formal.insert("thm:descent".to_string(), "Adic.etale_descent".to_string());

        let doc = r#"
            \newcommand{\Spec}{\operatorname{Spec}} % Spectrum of a ring
            \begin{lemma}[Adic Flatness]\label{lem:flat}
            Every adic stalk is flat.
            \end{lemma}
            \begin{proof}
            Direct localization.
            \end{proof}

            \begin{theorem}[Etale Descent]\label{thm:descent}
            Etale descent holds for perfectoid covers.
            \end{theorem}
            \begin{proof}
            By \ref{lem:flat}, flatness is preserved.
            \end{proof}
        "#;

        scan_document(doc, "01_descent.tex", &formal, &mut index);
        assert_eq!(index.items.len(), 2);
        assert_eq!(index.items[1].proof_refs, vec!["lem:flat".to_string()]);
        assert_eq!(
            index.items[1].formal_decl.as_deref(),
            Some("Adic.etale_descent")
        );
    }

    #[test]
    fn inline_allow_suppresses_warnings_on_klx_blocks_and_paper_inputs() {
        let tmp_root = fs::canonicalize(std::env::temp_dir()).unwrap();
        let dir = tmp_root.join(format!(
            "klx_allow_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(dir.starts_with(&tmp_root));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("intro.tex"),
            "\\begin{equation}\\label{eq:unused}\nx = 1\n\\end{equation}\n",
        )
        .unwrap();

        let src = r#"
            @allow(W0401)
            sources {
                unused_ref = arxiv:2401.00001 !bib;
            }

            @allow(L106)
            @unused_frag = ```tex
            helper
            ```;

            @allow(W0402)
            paper main {
                title: "Test";
                authors: ["A"];
                inputs: ["intro.tex"];
            }
        "#;

        let tokens = klx_syntax::Lexer::new(src, "kollyx.klx")
            .tokenize()
            .unwrap();
        let program = klx_syntax::Parser::new(tokens, "kollyx.klx")
            .with_source(src)
            .parse_program()
            .unwrap();
        let plan = klx_eval::Evaluator::new(klx_eval::EvalContext::default(), &dir, "kollyx.klx")
            .eval_program(&program)
            .unwrap();
        let (index, mut diags) = analyze_plan(&plan, &dir).unwrap();

        assert!(diags.iter().any(|d| d.code == "W0401"));
        assert!(diags.iter().any(|d| d.code == "W0402"));

        let empty_cli = BTreeSet::new();
        filter_allowed_diagnostics(
            &mut diags,
            &program,
            &plan,
            "kollyx.klx",
            &empty_cli,
            Some(&index.file_sources),
        );
        assert!(
            !diags.iter().any(|d| d.code == "W0401" || d.code == "W0402"),
            "expected W0401 and W0402 to be suppressed, got: {:?}",
            diags
        );

        let lint_report = run_linter(&program, &plan, &index, "kollyx.klx", src, &empty_cli);
        assert!(
            !lint_report.diagnostics.iter().any(|d| d.code == "L106"),
            "expected L106 to be suppressed, got: {:?}",
            lint_report.diagnostics
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tex_comment_allow_suppresses_block_and_file_warnings() {
        let tmp_root = fs::canonicalize(std::env::temp_dir()).unwrap();
        let dir = tmp_root.join(format!(
            "klx_tex_allow_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(dir.starts_with(&tmp_root));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("body.tex"),
            "% @allow(L201)\n$$x = 1$$\n\n% @allow(W0402)\n\\begin{equation}\\label{eq:ignored}\ny = 2\n\\end{equation}\n\n$$z = 3$$\n",
        )
        .unwrap();

        let src = r#"
            paper main {
                title: "Test";
                authors: ["A"];
                inputs: ["body.tex"];
            }
        "#;
        let tokens = klx_syntax::Lexer::new(src, "kollyx.klx")
            .tokenize()
            .unwrap();
        let program = klx_syntax::Parser::new(tokens, "kollyx.klx")
            .with_source(src)
            .parse_program()
            .unwrap();
        let plan = klx_eval::Evaluator::new(klx_eval::EvalContext::default(), &dir, "kollyx.klx")
            .eval_program(&program)
            .unwrap();
        let (index, mut diags) = analyze_plan(&plan, &dir).unwrap();
        let empty = BTreeSet::new();

        filter_allowed_diagnostics(
            &mut diags,
            &program,
            &plan,
            "kollyx.klx",
            &empty,
            Some(&index.file_sources),
        );
        assert!(!diags.iter().any(|d| d.code == "W0402"), "{:?}", diags);

        let lint = run_linter(&program, &plan, &index, "kollyx.klx", src, &empty);
        let l201_count = lint.diagnostics.iter().filter(|d| d.code == "L201").count();
        assert_eq!(
            l201_count, 1,
            "expected first $$ suppressed and second $$ reported: {:?}",
            lint.diagnostics
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn formal_report_renders_markdown_and_json_with_kernel_and_axioms() {
        let rep = FormalCoverageReport {
            total_deductive_items: 2,
            formalized_items: 2,
            verified_count: 1,
            incomplete_count: 0,
            axiom_dependent_count: 1,
            coverage_pct: 100,
            provers_used: vec!["Kollyx".to_string()],
            bindings_list: vec![
                FormalBinding {
                    label: "thm:zero_add".to_string(),
                    decl: "Nat.zero_add".to_string(),
                    prover: klx_eval::ProverKind::Kollyx,
                    status: klx_eval::FormalStatus::Verified,
                    axioms: Vec::new(),
                    source_file: Some("proofs/nat.kxp".to_string()),
                },
                FormalBinding {
                    label: "thm:dne".to_string(),
                    decl: "Classical.dne".to_string(),
                    prover: klx_eval::ProverKind::Kollyx,
                    status: klx_eval::FormalStatus::AxiomDependent,
                    axioms: vec!["Classical.em".to_string()],
                    source_file: Some("proofs/logic.kxp".to_string()),
                },
            ],
        };
        let md = rep.render_formal_report_markdown();
        assert!(
            md.contains("thm:zero_add") && md.contains("Nat.zero_add"),
            "{md}"
        );
        assert!(md.contains("Classical.em") && md.contains("Kollyx"), "{md}");

        let json = rep.render_formal_report_json();
        assert!(json.contains("\"claim\":\"thm:dne\""), "{json}");
        assert!(json.contains("\"theorem\":\"Classical.dne\""), "{json}");
        assert!(json.contains("\"kernel\":\"Kollyx\""), "{json}");
        assert!(
            json.contains("\"axioms_used\":[\"Classical.em\"]"),
            "{json}"
        );

        let mut idx = DocumentIndex::default();
        idx.formal_coverage = rep;
        let mut plan = BuildPlan::default();
        plan.dependencies.push(klx_eval::DependencySpec {
            name: "comm-alg".to_string(),
            version_req: "^0.2.0".to_string(),
            span: Span::NONE,
        });
        let art_md = idx.render_article_report_markdown(&plan);
        assert!(art_md.contains("# Article Verification Report"), "{art_md}");
        assert!(
            art_md.contains("comm-alg ^0.2.0") && art_md.contains("Stdlib"),
            "{art_md}"
        );
        let art_json = idx.render_article_report_json(&plan);
        assert!(
            art_json
                .contains("\"package_dependencies\":[{\"name\":\"comm-alg\",\"req\":\"^0.2.0\"}]"),
            "{art_json}"
        );
        assert!(art_json.contains("\"stdlib\":{\"version\":"), "{art_json}");
    }
}
