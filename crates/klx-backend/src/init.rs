use std::fs;
use std::path::PathBuf;

use klx_eval::JournalPreset;
use klx_syntax::{Diagnostic, Span, suggest_closest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitTemplate {
    Paper,
    Thesis,
    Exam,
    Slides,
}

impl InitTemplate {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "paper" | "article" | "manuscript" => Some(Self::Paper),
            "thesis" | "monograph" | "dissertation" | "tcc" => Some(Self::Thesis),
            "exam" | "assessment" | "quiz" => Some(Self::Exam),
            "slides" | "talk" | "beamer" | "presentation" => Some(Self::Slides),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Thesis => "thesis",
            Self::Exam => "exam",
            Self::Slides => "slides",
        }
    }

    pub fn default_journal(self) -> JournalPreset {
        match self {
            Self::Paper | Self::Slides => JournalPreset::Ams,
            Self::Thesis | Self::Exam => JournalPreset::Abnt,
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Paper => {
                "Scientific research article with multi-prover @formal, @verify CAS, and PDF/HTML output"
            }
            Self::Thesis => {
                "Multi-chapter thesis / monograph with anthology, symbol glossary, and ABNT/institutional layout"
            }
            Self::Exam => {
                "Deterministic multi-variant assessment with SplitMix64 seed, OMR bubble sheet, and JSON/CSV answer key"
            }
            Self::Slides => {
                "16:9 Beamer PDF & interactive HTML presentation deck extracted from a mathematical manuscript"
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct InitOptions {
    pub template: InitTemplate,
    pub journal: JournalPreset,
    pub target_dir: PathBuf,
    pub title: Option<String>,
    pub author: Option<String>,
    pub force: bool,
}

#[derive(Debug, Clone)]
pub struct ScaffoldedFile {
    pub rel_path: String,
    pub full_path: PathBuf,
    pub size_bytes: usize,
    pub role: &'static str,
}

#[derive(Debug, Clone)]
pub struct InitReport {
    pub template: InitTemplate,
    pub journal: JournalPreset,
    pub target_dir: PathBuf,
    pub files: Vec<ScaffoldedFile>,
}

pub fn parse_template_checked(raw: &str) -> Result<InitTemplate, Diagnostic> {
    if let Some(t) = InitTemplate::parse(raw) {
        Ok(t)
    } else {
        let valid = ["paper", "thesis", "exam", "slides"];
        let mut diag = Diagnostic::error(
            "E0950",
            "kollyx init",
            Span::NONE,
            format!("unknown project template `{}`", raw),
        );
        if let Some(c) = suggest_closest(raw, valid) {
            diag = diag.with_hint(format!("did you mean `kollyx init {}`?", c));
        } else {
            diag = diag.with_hint("available templates: `paper`, `thesis`, `exam`, `slides`");
        }
        Err(diag)
    }
}

pub fn parse_journal_checked(raw: &str) -> Result<JournalPreset, Diagnostic> {
    if let Some(j) = JournalPreset::parse(&raw.trim().to_ascii_lowercase()) {
        Ok(j)
    } else {
        let valid = ["ams", "arxiv", "ieee", "abnt", "llncs", "institutional"];
        let mut diag = Diagnostic::error(
            "E0951",
            "kollyx init",
            Span::NONE,
            format!("invalid `--journal` preset `{}`", raw),
        );
        if let Some(c) = suggest_closest(raw, valid) {
            diag = diag.with_hint(format!("did you mean `--journal {}`?", c));
        } else {
            diag = diag.with_hint(
                "valid journal presets: `ams`, `arxiv`, `ieee`, `abnt`, `llncs`, `institutional`",
            );
        }
        Err(diag)
    }
}

pub fn scaffold_project(opts: &InitOptions) -> Result<InitReport, Diagnostic> {
    let klx_target = opts.target_dir.join("kollyx.klx");
    if klx_target.exists() && !opts.force {
        return Err(Diagnostic::error(
            "E0952",
            klx_target.to_string_lossy(),
            Span::NONE,
            format!(
                "`{}` already exists in `{}`",
                "kollyx.klx",
                opts.target_dir.display()
            ),
        )
        .with_hint(
            "pass a new target directory (e.g. `kollyx init paper my_project --journal ams`) or `--force` to overwrite",
        ));
    }

    fs::create_dir_all(&opts.target_dir)
        .map_err(|e| Diagnostic::file_error("E0953", &opts.target_dir, &e))?;

    let author = opts
        .author
        .clone()
        .unwrap_or_else(|| "A. Researcher".to_string());

    let specs: Vec<(String, String, &'static str)> = match opts.template {
        InitTemplate::Paper => build_paper_template(opts.journal, opts.title.as_deref(), &author),
        InitTemplate::Thesis => build_thesis_template(opts.journal, opts.title.as_deref(), &author),
        InitTemplate::Exam => build_exam_template(opts.journal, opts.title.as_deref(), &author),
        InitTemplate::Slides => build_slides_template(opts.journal, opts.title.as_deref(), &author),
    };

    let mut files = Vec::with_capacity(specs.len());
    for (rel_path, content, role) in specs {
        let full_path = opts.target_dir.join(&rel_path);
        if let Some(parent) = full_path.parent() {
            fs::create_dir_all(parent).map_err(|e| Diagnostic::file_error("E0953", parent, &e))?;
        }
        let content = if rel_path == ".gitignore" {
            merge_gitignore(fs::read_to_string(&full_path).ok().as_deref(), &content)
        } else {
            content
        };
        fs::write(&full_path, content.as_bytes())
            .map_err(|e| Diagnostic::file_error("E0953", &full_path, &e))?;
        files.push(ScaffoldedFile {
            rel_path,
            full_path,
            size_bytes: content.len(),
            role,
        });
    }

    Ok(InitReport {
        template: opts.template,
        journal: opts.journal,
        target_dir: opts.target_dir.clone(),
        files,
    })
}

fn default_gitignore() -> String {
    "# Kollyx local state: installed packages and caches\n.kollyx/\n\n/target\n/dist\n/generated\n/src/generated\n*.pdb\n"
        .to_string()
}

/// Keeps an existing `.gitignore` intact and appends only the template rules it lacks,
/// so `kollyx init` inside an existing repository (or with `--force`) never drops user rules.
fn merge_gitignore(existing: Option<&str>, template: &str) -> String {
    let Some(existing) = existing else {
        return template.to_string();
    };
    let present: std::collections::HashSet<&str> = existing.lines().map(str::trim).collect();
    let missing: Vec<&str> = template
        .lines()
        .filter(|l| !l.trim().is_empty() && !present.contains(l.trim()))
        .collect();
    if missing.is_empty() {
        return existing.to_string();
    }
    let mut out = existing.to_string();
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    for line in missing {
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn shared_macros_klx() -> String {
    r#"prelude comm_alg ```tex
\newcommand{\Ext}{\operatorname{Ext}} % Derived Ext functor
\newcommand{\Tor}{\operatorname{Tor}} % Derived Tor functor
\newcommand{\Gal}{\operatorname{Gal}} % Galois group
```
"#
    .to_string()
}

fn build_paper_template(
    journal: JournalPreset,
    custom_title: Option<&str>,
    author: &str,
) -> Vec<(String, String, &'static str)> {
    let title = custom_title.unwrap_or("Cohomological Descent and Formal Verification");
    let j_str = journal.as_str();

    let klx = format!(
        r#"import "./shared/macros.klx" as shared;

@project_year = 2026;
@authors = ["{author}"];

prelude global ```tex
\newcommand{{\Spec}}{{\operatorname{{Spec}}}} % Prime spectrum of a ring
\newcommand{{\Hom}}{{\operatorname{{Hom}}}} % Module of homomorphisms
\newcommand{{\Z}}{{\mathbb{{Z}}}} % Ring of integers
\newcommand{{\Q}}{{\mathbb{{Q}}}} % Field of rationals
\DeclarePairedDelimiter{{\norm}}{{\lVert}}{{\rVert}} % Banach norm
```

@formal formal_proofs {{
    prover: "lean4";
    toolchain: "leanprover/lean4:v4.14.0";
    repo: "https://github.com/leanprover-community/mathlib4";
    rev: "main";
    bindings: {{
        "def:ring-spec": {{
            decl: "AlgebraicGeometry.Spec.Top";
            prover: "lean4";
            status: "verified";
        }};
        "thm:main-descent": {{
            decl: "Cohomology.Descent.etale_exact";
            prover: "lean4";
            status: "verified";
        }};
    }};
}}

@verify symbolic_checks {{
    identity gauss_sum {{
        lhs: "sum(k, k, 1, n)";
        rhs: "n * (n + 1) / 2";
        vars: ["n"];
        domain: 1..=10;
    }}
    series catalan_check {{
        formula: "binomial(2 * n, n) / (n + 1)";
        var: "n";
        oeis: oeis:A000108;
        terms: 8;
    }}
}}

sources refs {{
    scholze12 = arxiv:1111.4914v1 || "https://arxiv.org/abs/1111.4914v1"
                !retry(3)
                !pin
                !bib("generated/refs.bib");
}}

paper main_manuscript {{
    title: "{title}";
    inputs: ["src/01_intro.tex", "src/02_results.tex"];
    prelude: [global, shared.comm_alg];
    bibliography: refs;
    formal: formal_proofs;
    journal: {j_str};
    outputs: [pdf, web-paper];

    if cli.anonymize {{
        authors: ["Anonymous Submission"];
        acknowledgments: false;
        strip_git_metadata: true;
    }} else {{
        authors: @authors;
    }}

    glossary {{
        extract_symbols: true;
        detect_conflicts: true;
        output: "src/generated/glossary.tex";
    }}
}}
"#
    );

    let intro_tex = r#"\section{Introduction}

This article investigates descent along covers of $\Spec(A)$ following~\cite{scholze12}.

\begin{definition}[Affine Spectrum]\label{def:ring-spec}
For any commutative ring $A$ over $\Z$, the prime spectrum $\Spec(A)$ carries the Zariski topology with norm $\norm*{f} \le 1$.
\end{definition}
"#
    .to_string();

    let results_tex = r#"\section{Main Results}

\begin{theorem}[Cohomological Descent]\label{thm:main-descent}
For every faithfully flat morphism $\Spec(B) \to \Spec(A)$, the Cech complex is exact.
\end{theorem}
\begin{proof}
By~\cref{def:ring-spec} and standard faithfully flat descent~\cite{scholze12}, exactness holds after base change.
\end{proof}
"#
    .to_string();

    vec![
        (
            "kollyx.klx".to_string(),
            klx,
            "declarative Kollyx project specification",
        ),
        (
            "shared/macros.klx".to_string(),
            shared_macros_klx(),
            "shared LaTeX operator prelude",
        ),
        (
            "src/01_intro.tex".to_string(),
            intro_tex,
            "introduction & definitions",
        ),
        (
            "src/02_results.tex".to_string(),
            results_tex,
            "main theorems & proofs",
        ),
        (
            ".gitignore".to_string(),
            default_gitignore(),
            "Git ignore rules",
        ),
    ]
}

fn build_thesis_template(
    journal: JournalPreset,
    custom_title: Option<&str>,
    author: &str,
) -> Vec<(String, String, &'static str)> {
    let title = custom_title.unwrap_or("Doctoral Thesis in Algebraic Geometry and Formal Methods");
    let j_str = journal.as_str();

    let klx = format!(
        r#"import "./shared/macros.klx" as shared;

@project_year = 2026;
@authors = ["{author}"];

prelude global ```tex
\newcommand{{\Spec}}{{\operatorname{{Spec}}}} % Prime spectrum of a ring
\newcommand{{\Hom}}{{\operatorname{{Hom}}}} % Homomorphism module
\newcommand{{\Z}}{{\mathbb{{Z}}}} % Ring of integers
\newcommand{{\Q}}{{\mathbb{{Q}}}} % Field of rationals
\DeclarePairedDelimiter{{\norm}}{{\lVert}}{{\rVert}} % Non-Archimedean valuation norm
```

@formal thesis_proofs {{
    prover: "lean4";
    toolchain: "leanprover/lean4:v4.14.0";
    repo: "https://github.com/leanprover-community/mathlib4";
    rev: "main";
    bindings: {{
        "def:huber-ring": {{
            decl: "HuberRing.Basic";
            prover: "lean4";
            status: "verified";
        }};
        "thm:thesis-main": {{
            decl: "Thesis.MainTheorem.vanishing";
            prover: "coq";
            status: "verified";
        }};
    }};
}}

@verify thesis_cas {{
    identity catalan_recurrence {{
        lhs: "(n + 2) * C(n + 1)";
        rhs: "(4 * n + 2) * C(n)";
        vars: ["n"];
        domain: 0..=8;
    }}
}}

sources refs {{
    scholze12      = arxiv:1111.4914v1 || "https://arxiv.org/abs/1111.4914v1"
                     !retry(3)
                     !pin
                     !bib("generated/refs.bib");
    grothendieck67 = doi:10.1007/BF02684747 || hal:hal-00923419 !retry(3) !pin !bib("generated/refs.bib");
}}

paper thesis_chapters {{
    title: "{title}";
    authors: @authors;
    inputs: ["src/ch01_foundations.tex", "src/ch02_cohomology.tex"];
    prelude: [global, shared.comm_alg];
    bibliography: refs;
    formal: thesis_proofs;
    journal: {j_str};
    outputs: [pdf, web-paper];

    glossary {{
        extract_symbols: true;
        detect_conflicts: true;
        output: "src/generated/glossary.tex";
    }}
}}

anthology complete_thesis {{
    title: "{title} (" + @project_year + ")";
    members: [thesis_chapters];
    auto_toc: true;
    merge_bibliography: true;
    unify_glossary: true;
    journal: {j_str};
    outputs: [pdf, web-paper];
    out_file: "dist/complete_thesis";
}}
"#
    );

    let ch1 = r#"\section{Foundations and Preliminaries}

This chapter establishes the topological ring foundations following~\cite{grothendieck67, scholze12}.

\begin{definition}[Huber Ring]\label{def:huber-ring}
A topological ring $A$ over $\Z$ is a Huber ring if it contains an open subring $A_0 \subset A$ carrying the $I$-adic topology.
\end{definition}
"#
    .to_string();

    let ch2 = r#"\section{Cohomological Vanishing}

\begin{theorem}[Main Vanishing Theorem]\label{thm:thesis-main}
For any affinoid space over $\Spec(A)$ with $\norm*{f} \le 1$, higher sheaf cohomology vanishes\index{Cohomological vanishing}.
\end{theorem}
\begin{proof}
Immediate from~\cref{def:huber-ring} and the spectral comparison in~\cite{scholze12}.
\end{proof}

\printindex
"#
    .to_string();

    vec![
        (
            "kollyx.klx".to_string(),
            klx,
            "thesis & anthology pipeline specification",
        ),
        (
            "shared/macros.klx".to_string(),
            shared_macros_klx(),
            "shared algebraic macros",
        ),
        (
            "src/ch01_foundations.tex".to_string(),
            ch1,
            "Chapter 1: Foundations",
        ),
        (
            "src/ch02_cohomology.tex".to_string(),
            ch2,
            "Chapter 2: Main Theorem & Index",
        ),
        (
            ".gitignore".to_string(),
            default_gitignore(),
            "Git ignore rules",
        ),
    ]
}

fn build_exam_template(
    journal: JournalPreset,
    custom_title: Option<&str>,
    _author: &str,
) -> Vec<(String, String, &'static str)> {
    let _title = custom_title.unwrap_or("Algebraic Geometry Midterm Exam");
    let j_str = journal.as_str();

    let klx = format!(
        r#"prelude global ```tex
\newcommand{{\Spec}}{{\operatorname{{Spec}}}} % Prime spectrum
\newcommand{{\Z}}{{\mathbb{{Z}}}} % Integers
\newcommand{{\Q}}{{\mathbb{{Q}}}} % Rationals
```

for variant_id in 1..=4 {{
    exam midterm_v {{
        seed: 20261128 + variant_id;
        bank: "exams/question_bank.tex";
        pick: 3;
        shuffle_questions: true;
        shuffle_choices: true;
        include_solutions: cli.solutions;
        omr_sheet: true;
        answer_key: "dist/exams/answer_key";
        journal: {j_str};
        out_file: "dist/exams/midterm_variant_" + variant_id + ".pdf";
    }}
}}
"#
    );

    let bank_tex = r#"\begin{question}
Prove that the affine scheme $\Spec(\Z)$ is connected in the Zariski topology.
\begin{choices}
  \item[correct] Any idempotent $e \in \Z$ satisfies $e^2 = e$, so $e \in \{0, 1\}$.
  \item Every prime ideal of $\Z$ is maximal.
  \item The field of fractions $\Q$ is algebraically closed.
  \item The Krull dimension of $\Z$ is zero.
\end{choices}
\begin{solution}
Connectedness of $\Spec(R)$ is equivalent to $R$ having no non-trivial idempotents $e^2 = e$.
\end{solution}
\end{question}

\begin{question}
Which universal property characterizes the localization $S^{-1}A$ of a commutative ring $A$?
\begin{choices}
  \item[correct] Every ring homomorphism $A \to B$ mapping $S$ into $B^\times$ factors uniquely through $S^{-1}A$.
  \item Every ideal of $S^{-1}A$ is principal.
  \item $S^{-1}A$ is always a complete local Noetherian ring.
  \item Localization commutes with arbitrary infinite direct products.
\end{choices}
\begin{solution}
By construction of fractions $a/s$, inverting $S$ is left-adjoint to the inclusion of rings where $S$ maps to units.
\end{solution}
\end{question}

\begin{question}
What is the Krull dimension of the polynomial ring $k[x_1, x_2, x_3]$ over a field $k$?
\begin{choices}
  \item[correct] $\dim k[x_1, x_2, x_3] = 3$, witnessed by the chain $(0) \subsetneq (x_1) \subsetneq (x_1, x_2) \subsetneq (x_1, x_2, x_3)$.
  \item $\dim k[x_1, x_2, x_3] = 1$.
  \item $\dim k[x_1, x_2, x_3] = \infty$.
  \item $\dim k[x_1, x_2, x_3] = 0$.
\end{choices}
\begin{solution}
For any field $k$, $\dim k[x_1, \dots, x_n] = n$ by Noether normalization.
\end{solution}
\end{question}
"#
    .to_string();

    vec![
        (
            "kollyx.klx".to_string(),
            klx,
            "multi-variant exam & OMR pipeline specification",
        ),
        (
            "exams/question_bank.tex".to_string(),
            bank_tex,
            "question bank with choices and solutions",
        ),
        (
            ".gitignore".to_string(),
            default_gitignore(),
            "Git ignore rules",
        ),
    ]
}

fn build_slides_template(
    journal: JournalPreset,
    custom_title: Option<&str>,
    author: &str,
) -> Vec<(String, String, &'static str)> {
    let title = custom_title.unwrap_or("Seminar Talk on Sheaf Cohomology");
    let mut files = build_paper_template(journal, Some(title), author);
    let slides_block = format!(
        r#"
slides seminar_talk {{
    from: main_manuscript;
    title: "{title}";
    theme: "metropolis";
    aspect_ratio: "16:9";
    include_envs: ["definition", "theorem", "equation"];
    outputs: [pdf, web-paper];
    out_file: "dist/slides/seminar_talk";
}}
"#
    );
    files[0].1.push_str(&slides_block);
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile_all_targets;
    use klx_analyze::analyze_plan;
    use klx_eval::{EvalContext, Evaluator};
    use klx_resolve::resolve_plan;
    use klx_syntax::parse_str;
    use std::env;

    #[test]
    fn gitignore_ignores_the_kollyx_folder_and_keeps_existing_rules() {
        assert!(default_gitignore().lines().any(|l| l == ".kollyx/"));

        let tmp_dir = env::temp_dir().join("klx_test_init_gitignore");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        fs::write(tmp_dir.join(".gitignore"), "node_modules\n/dist").unwrap();

        let opts = InitOptions {
            template: InitTemplate::Paper,
            journal: JournalPreset::Ams,
            target_dir: tmp_dir.clone(),
            title: None,
            author: None,
            force: false,
        };
        scaffold_project(&opts).expect("scaffolding should succeed");
        let merged = fs::read_to_string(tmp_dir.join(".gitignore")).unwrap();
        let lines: Vec<&str> = merged.lines().collect();
        assert!(lines.contains(&"node_modules"), "{merged}");
        assert!(lines.contains(&".kollyx/"), "{merged}");
        assert_eq!(
            lines.iter().filter(|l| **l == "/dist").count(),
            1,
            "{merged}"
        );

        // Running it again adds nothing.
        assert_eq!(merge_gitignore(Some(&merged), &default_gitignore()), merged);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn scaffolds_paper_thesis_and_exam_templates_and_builds_cleanly() {
        let cases = [
            (
                InitTemplate::Paper,
                JournalPreset::Ams,
                "klx_test_init_paper",
            ),
            (
                InitTemplate::Thesis,
                JournalPreset::Abnt,
                "klx_test_init_thesis",
            ),
            (
                InitTemplate::Exam,
                JournalPreset::Abnt,
                "klx_test_init_exam",
            ),
        ];

        for (tmpl, journal, folder_name) in cases {
            let tmp_dir = env::temp_dir().join(folder_name);
            let _ = fs::remove_dir_all(&tmp_dir);

            let opts = InitOptions {
                template: tmpl,
                journal,
                target_dir: tmp_dir.clone(),
                title: None,
                author: Some("E. Noether".to_string()),
                force: true,
            };

            let report = scaffold_project(&opts).expect("scaffolding should succeed");
            assert!(!report.files.is_empty());

            let klx_path = tmp_dir.join("kollyx.klx");
            let dsl = fs::read_to_string(&klx_path).unwrap();
            let prog = parse_str(&dsl, "kollyx.klx").expect("scaffolded .klx must parse");
            let plan = Evaluator::new(EvalContext::default(), &tmp_dir, "kollyx.klx")
                .eval_program(&prog)
                .expect("scaffolded .klx must evaluate");
            let res = resolve_plan(&plan, &dsl, "kollyx.klx", &tmp_dir, false)
                .expect("scaffolded sources must resolve");
            let (index, diags) =
                analyze_plan(&plan, &tmp_dir).expect("scaffolded manuscript must analyze");
            let err_count = diags
                .iter()
                .filter(|d| d.severity == klx_syntax::Severity::Error)
                .count();
            assert_eq!(
                err_count, 0,
                "scaffolded template {:?} had errors: {:?}",
                tmpl, diags
            );

            let artifacts = compile_all_targets(&plan, &index, &res, &tmp_dir, None)
                .expect("scaffolded template must compile to PDF/HTML");
            assert!(!artifacts.is_empty());

            let _ = fs::remove_dir_all(&tmp_dir);
        }
    }
}
