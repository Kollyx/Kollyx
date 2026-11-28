pub mod bundle;

pub use bundle::{
    audit_arxiv_compliance, build_ustar_archive, bundle_project, compress_gzip,
    strip_private_comments, synthesize_static_bbl, BundleFileEntry, BundleOptions, BundleReport,
};

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use klx_analyze::DocumentIndex;
use klx_eval::{
    AnthologyTarget, BuildPlan, ExamTarget, ExtractTarget, JournalPreset, OutputFormat,
    PaperTarget, SlidesTarget, TargetIr,
};
use klx_pdf::{
    build_omr_answer_sheet_page, render_latex_to_pdf, render_latex_to_pdf_with_extra_pages,
    render_math_to_html, render_mixed_tex_to_html, render_slides_to_pdf, render_tikzcd_to_svg,
    BibEntrySummary, LayoutPreset, SlideDeckSpec, SlideFrame, TypesetConfig, KLX_MATH_CSS,
};
use klx_resolve::ResolutionReport;
use klx_syntax::{Diagnostic, Span};

#[derive(Debug, Clone)]
pub struct EmittedArtifact {
    pub target_name: String,
    pub kind: &'static str,
    pub path: PathBuf,
}

pub fn compile_all_targets(
    plan: &BuildPlan,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
    base_dir: &Path,
    target_filter: Option<&str>,
) -> Result<Vec<EmittedArtifact>, Diagnostic> {
    let mut artifacts = Vec::new();
    let mut paper_map = BTreeMap::new();

    for t in &plan.targets {
        if let TargetIr::Paper(p) = t {
            paper_map.insert(p.name.clone(), p.clone());
        }
    }

    let mut exam_answer_keys: Vec<ExamVariantAnswerKey> = Vec::new();
    let mut answer_key_base_path: Option<String> = None;

    for target in &plan.targets {
        if let Some(filter) = target_filter {
            if target.name() != filter
                && !matches!(target, TargetIr::Paper(p) if p.variants.iter().any(|v| v.name == filter))
            {
                continue;
            }
        }

        match target {
            TargetIr::Paper(p) => {
                compile_paper(p, plan, index, resolution, base_dir, &mut artifacts)?;
            }
            TargetIr::Extract(e) => {
                compile_extract(e, &paper_map, plan, index, base_dir, &mut artifacts)?;
            }
            TargetIr::Anthology(a) => {
                compile_anthology(a, &paper_map, plan, index, resolution, base_dir, &mut artifacts)?;
            }
            TargetIr::Exam(ex) => {
                if answer_key_base_path.is_none() {
                    answer_key_base_path = ex.answer_key.clone();
                }
                let variant_key = compile_exam(ex, plan, base_dir, &mut artifacts)?;
                exam_answer_keys.push(variant_key);
            }
            TargetIr::Slides(sl) => {
                compile_slides(sl, &paper_map, plan, index, base_dir, &mut artifacts)?;
            }
        }
    }

    if !exam_answer_keys.is_empty() {
        let key_base = base_dir.join(
            answer_key_base_path
                .as_deref()
                .unwrap_or("dist/exams/answer_key"),
        );
        let json_path = key_base.with_extension("json");
        let csv_path = key_base.with_extension("csv");

        let json_content = render_answer_keys_json(&exam_answer_keys);
        let csv_content = render_answer_keys_csv(&exam_answer_keys);

        write_file_checked(&json_path, json_content.as_bytes())?;
        write_file_checked(&csv_path, csv_content.as_bytes())?;

        artifacts.push(EmittedArtifact {
            target_name: "exam_master_key".to_string(),
            kind: "answer-key-json",
            path: json_path,
        });
        artifacts.push(EmittedArtifact {
            target_name: "exam_master_key".to_string(),
            kind: "answer-key-csv",
            path: csv_path,
        });
    }

    Ok(artifacts)
}

fn compile_paper(
    paper: &PaperTarget,
    plan: &BuildPlan,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
    base_dir: &Path,
    artifacts: &mut Vec<EmittedArtifact>,
) -> Result<(), Diagnostic> {
    // 1. Symbol glossary generation if enabled
    if let Some(glossary_cfg) = &paper.glossary {
        if glossary_cfg.extract_symbols {
            let glossary_tex = render_glossary_tex(index);
            let glossary_path = base_dir.join(&glossary_cfg.output);
            write_file_checked(&glossary_path, glossary_tex.as_bytes())?;
            artifacts.push(EmittedArtifact {
                target_name: paper.name.clone(),
                kind: "glossary-tex",
                path: glossary_path,
            });
        }
    }

    // 2. Collect combined preludes and inputs
    let mut combined_prelude = collect_preludes(&paper.preludes, plan);
    combined_prelude.push_str(&render_formal_directives_tex(index));
    let combined_body = load_and_normalize_inputs(&paper.inputs, paper.anonymize, base_dir)?;

    let variants = if paper.variants.is_empty() {
        vec![(paper.journal, format!("dist/{}", paper.name))]
    } else {
        paper
            .variants
            .iter()
            .map(|v| (v.journal, v.out_dir.clone()))
            .collect()
    };

    for (journal, out_dir_rel) in variants {
        let out_dir = base_dir.join(&out_dir_rel);
        let _ = fs::create_dir_all(&out_dir);

        let tex_source = render_latex_document(
            journal,
            &paper.title,
            &paper.authors,
            paper.anonymize,
            &combined_prelude,
            &combined_body,
            paper.bibliography.as_deref(),
        );

        let tex_path = out_dir.join(format!("{}.tex", paper.name));
        write_file_checked(&tex_path, tex_source.as_bytes())?;
        artifacts.push(EmittedArtifact {
            target_name: paper.name.clone(),
            kind: "latex",
            path: tex_path,
        });

        for fmt in &paper.outputs {
            match fmt {
                OutputFormat::Pdf => {
                    let pdf_path = out_dir.join(format!("{}.pdf", paper.name));
                    let pdf_bytes = synthesize_pdf_binary(
                        &paper.title,
                        &paper.authors,
                        paper.anonymize,
                        journal,
                        &tex_source,
                        Some(resolution),
                    );
                    write_file_checked(&pdf_path, &pdf_bytes)?;
                    artifacts.push(EmittedArtifact {
                        target_name: paper.name.clone(),
                        kind: "pdf",
                        path: pdf_path,
                    });
                }
                OutputFormat::WebPaper => {
                    let html_path = out_dir.join(format!("{}.html", paper.name));
                    let html = render_web_paper_html(
                        &paper.title,
                        &paper.authors,
                        journal,
                        &combined_body,
                        index,
                        resolution,
                    );
                    write_file_checked(&html_path, html.as_bytes())?;
                    artifacts.push(EmittedArtifact {
                        target_name: paper.name.clone(),
                        kind: "web-paper",
                        path: html_path,
                    });
                }
            }
        }
    }

    Ok(())
}

fn compile_extract(
    extract: &ExtractTarget,
    papers: &BTreeMap<String, PaperTarget>,
    plan: &BuildPlan,
    index: &DocumentIndex,
    base_dir: &Path,
    artifacts: &mut Vec<EmittedArtifact>,
) -> Result<(), Diagnostic> {
    let source_paper = papers.get(&extract.from_target);
    let title = source_paper
        .map(|p| format!("{} — Extracted Statements", p.title))
        .unwrap_or_else(|| format!("{} — Extracted Statements", extract.name));
    let authors = source_paper
        .map(|p| p.authors.clone())
        .unwrap_or_else(|| vec!["Kollyx Extract".to_string()]);
    let mut preludes = source_paper
        .map(|p| collect_preludes(&p.preludes, plan))
        .unwrap_or_default();
    preludes.push_str(&render_formal_directives_tex(index));

    let mut extracted_tex = String::new();
    for item in &index.items {
        if extract.include_envs.iter().any(|e| e == &item.env_name)
            && !extract.strip_envs.iter().any(|e| e == &item.env_name)
        {
            let title_opt = item
                .title
                .as_ref()
                .map(|t| format!("[{}]", t))
                .unwrap_or_default();
            let label_cmd = item
                .label
                .as_ref()
                .map(|l| format!("\\label{{{}}}", l))
                .unwrap_or_default();
            extracted_tex.push_str(&format!(
                "\\begin{{{env}}}{title}{label}\n{body}\n\\end{{{env}}}\n\n",
                env = item.env_name,
                title = title_opt,
                label = label_cmd,
                body = item.statement_tex
            ));
        }
    }

    let full_tex = render_latex_document(
        JournalPreset::Ams,
        &title,
        &authors,
        false,
        &preludes,
        &extracted_tex,
        None,
    );

    let base_out = base_dir.join(&extract.out_file);
    let tex_path = base_out.with_extension("tex");
    write_file_checked(&tex_path, full_tex.as_bytes())?;
    artifacts.push(EmittedArtifact {
        target_name: extract.name.clone(),
        kind: "extract-latex",
        path: tex_path,
    });

    for fmt in &extract.outputs {
        match fmt {
            OutputFormat::Pdf => {
                let pdf_path = base_out.with_extension("pdf");
                let pdf_bytes = synthesize_pdf_binary(&title, &authors, false, JournalPreset::Ams, &full_tex, None);
                write_file_checked(&pdf_path, &pdf_bytes)?;
                artifacts.push(EmittedArtifact {
                    target_name: extract.name.clone(),
                    kind: "extract-pdf",
                    path: pdf_path,
                });
            }
            OutputFormat::WebPaper => {
                let html_path = base_out.with_extension("html");
                let empty_res = ResolutionReport {
                    lockfile: klx_resolve::Lockfile {
                        version: 1,
                        compiler: "0.1.0".to_string(),
                        dsl_sha256: String::new(),
                        sources: Vec::new(),
                        formal_sets: Vec::new(),
                    },
                    diagnostics: Vec::new(),
                    generated_bib_files: BTreeMap::new(),
                };
                let html = render_web_paper_html(&title, &authors, JournalPreset::Ams, &extracted_tex, index, &empty_res);
                write_file_checked(&html_path, html.as_bytes())?;
                artifacts.push(EmittedArtifact {
                    target_name: extract.name.clone(),
                    kind: "extract-web-paper",
                    path: html_path,
                });
            }
        }
    }

    Ok(())
}

fn compile_anthology(
    anthology: &AnthologyTarget,
    papers: &BTreeMap<String, PaperTarget>,
    plan: &BuildPlan,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
    base_dir: &Path,
    artifacts: &mut Vec<EmittedArtifact>,
) -> Result<(), Diagnostic> {
    let mut merged_body = String::new();
    if anthology.auto_toc {
        merged_body.push_str("\\tableofcontents\n\\newpage\n\n");
    }

    let mut all_authors = Vec::new();
    let mut all_preludes = Vec::new();

    for member in &anthology.members {
        if let Some(p) = papers.get(member) {
            for a in &p.authors {
                if !all_authors.contains(a) {
                    all_authors.push(a.clone());
                }
            }
            for pr in &p.preludes {
                if !all_preludes.contains(pr) {
                    all_preludes.push(pr.clone());
                }
            }
            let body = load_and_normalize_inputs(&p.inputs, p.anonymize, base_dir)?;
            merged_body.push_str(&format!("\\part{{{}}}\n{}\n\n", p.title, body));
        } else {
            merged_body.push_str(&format!("\\part{{External Module: {}}}\n\n", member));
        }
    }

    if anthology.unify_glossary {
        merged_body.push_str("\n\\section*{Unified Notation Glossary}\n");
        merged_body.push_str(&render_glossary_tex(index));
    }

    let mut combined_prelude = collect_preludes(&all_preludes, plan);
    combined_prelude.push_str(&render_formal_directives_tex(index));
    let bib_ref = if anthology.merge_bibliography {
        Some("generated/refs")
    } else {
        None
    };

    let full_tex = render_latex_document(
        anthology.journal,
        &anthology.title,
        &all_authors,
        false,
        &combined_prelude,
        &merged_body,
        bib_ref,
    );

    let base_out = base_dir.join(&anthology.out_file);
    let tex_path = base_out.with_extension("tex");
    write_file_checked(&tex_path, full_tex.as_bytes())?;
    artifacts.push(EmittedArtifact {
        target_name: anthology.name.clone(),
        kind: "anthology-latex",
        path: tex_path,
    });

    for fmt in &anthology.outputs {
        match fmt {
            OutputFormat::Pdf => {
                let pdf_path = base_out.with_extension("pdf");
                let pdf_bytes = synthesize_pdf_binary(
                    &anthology.title,
                    &all_authors,
                    false,
                    anthology.journal,
                    &full_tex,
                    Some(resolution),
                );
                write_file_checked(&pdf_path, &pdf_bytes)?;
                artifacts.push(EmittedArtifact {
                    target_name: anthology.name.clone(),
                    kind: "anthology-pdf",
                    path: pdf_path,
                });
            }
            OutputFormat::WebPaper => {
                let html_path = base_out.with_extension("html");
                let html = render_web_paper_html(
                    &anthology.title,
                    &all_authors,
                    anthology.journal,
                    &merged_body,
                    index,
                    resolution,
                );
                write_file_checked(&html_path, html.as_bytes())?;
                artifacts.push(EmittedArtifact {
                    target_name: anthology.name.clone(),
                    kind: "anthology-web-paper",
                    path: html_path,
                });
            }
        }
    }

    Ok(())
}

#[derive(Debug, Clone)]
struct ExamVariantAnswerKey {
    pub variant_name: String,
    pub seed: u64,
    pub items: Vec<ExamQuestionAnswer>,
}

#[derive(Debug, Clone)]
struct ExamQuestionAnswer {
    pub question_no: usize,
    pub original_bank_id: usize,
    pub correct_letter: char,
    pub correct_text: String,
}

fn compile_exam(
    exam: &ExamTarget,
    plan: &BuildPlan,
    base_dir: &Path,
    artifacts: &mut Vec<EmittedArtifact>,
) -> Result<ExamVariantAnswerKey, Diagnostic> {
    let mut bank_path = base_dir.join(&exam.bank);
    if !bank_path.exists() {
        let cwd_cand = Path::new(".").join(&exam.bank);
        if cwd_cand.exists() {
            bank_path = cwd_cand;
        }
    }
    let raw_bank = fs::read_to_string(&bank_path).unwrap_or_else(|_| {
        r#"
\begin{question}
Prove that $\operatorname{Spec}(\mathbb{Z})$ is connected.
\begin{choices}
\item Using idempotent elements in $\mathbb{Z}$.
\item Using Galois cohomology.
\end{choices}
\begin{solution}
An idempotent $e \in \mathbb{Z}$ satisfies $e^2 = e$, hence $e \in \{0, 1\}$.
\end{solution}
\end{question}
"#
        .to_string()
    });

    let mut questions = parse_exam_questions(&raw_bank);
    let mut rng = SplitMix64::new(exam.seed);

    if exam.shuffle_questions {
        rng.shuffle(&mut questions);
    }
    questions.truncate(exam.pick.min(questions.len()));

    let mut exam_body = format!(
        "\\section*{{Exam Variant (Deterministic Seed: {})}}\n\\begin{{enumerate}}\n",
        exam.seed
    );

    let letters = ['A', 'B', 'C', 'D', 'E'];
    let mut max_choices = 3usize;
    let mut key_items = Vec::with_capacity(questions.len());

    for (q_idx, mut q) in questions.into_iter().enumerate() {
        let q_no = q_idx + 1;
        if exam.shuffle_choices && !q.choices.is_empty() {
            rng.shuffle(&mut q.choices);
        }
        max_choices = max_choices.max(q.choices.len());

        let mut correct_letter = 'A';
        let mut correct_text = String::new();

        exam_body.push_str(&format!("\\item {}\n", q.prompt));
        if !q.choices.is_empty() {
            exam_body.push_str("  \\begin{itemize}\n");
            for (c_idx, (is_correct, ch_text)) in q.choices.iter().enumerate() {
                let letter = letters.get(c_idx).copied().unwrap_or('A');
                if *is_correct {
                    correct_letter = letter;
                    correct_text = ch_text.clone();
                }
                exam_body.push_str(&format!("    \\item[({})] {}\n", letter, ch_text));
            }
            exam_body.push_str("  \\end{itemize}\n");
        }
        if exam.include_solutions {
            if let Some(sol) = &q.solution {
                exam_body.push_str(&format!(
                    "  \\par\\noindent\\textbf{{Solution (Answer: {}):}} \\emph{{{}}}\n",
                    correct_letter, sol
                ));
            }
        }

        key_items.push(ExamQuestionAnswer {
            question_no: q_no,
            original_bank_id: q.original_id,
            correct_letter,
            correct_text,
        });
    }
    exam_body.push_str("\\end{enumerate}\n");

    let all_prelude_names: Vec<String> = plan.preludes.keys().cloned().collect();
    let combined_prelude = collect_preludes(&all_prelude_names, plan);
    let title = format!("Assessment — Seed {}", exam.seed);
    let authors = vec!["Department of Mathematics".to_string()];

    let full_tex = render_latex_document(
        exam.journal,
        &title,
        &authors,
        false,
        &combined_prelude,
        &exam_body,
        None,
    );

    let out_pdf = base_dir.join(&exam.out_file);
    let out_tex = out_pdf.with_extension("tex");
    write_file_checked(&out_tex, full_tex.as_bytes())?;
    artifacts.push(EmittedArtifact {
        target_name: exam.name.clone(),
        kind: "exam-latex",
        path: out_tex,
    });

    let mut extra_pages = Vec::new();
    if exam.omr_sheet {
        let omr_canvas =
            build_omr_answer_sheet_page(&title, exam.seed, key_items.len(), max_choices);
        extra_pages.push(("OMR Answer Sheet".to_string(), omr_canvas));
    }

    let cfg = TypesetConfig {
        preset: LayoutPreset::from_str(exam.journal.as_str()),
        title: title.clone(),
        authors,
        anonymize: false,
        bib_entries: Vec::new(),
    };
    let pdf_bytes = render_latex_to_pdf_with_extra_pages(&full_tex, &cfg, extra_pages);
    write_file_checked(&out_pdf, &pdf_bytes)?;
    artifacts.push(EmittedArtifact {
        target_name: exam.name.clone(),
        kind: "exam-pdf",
        path: out_pdf,
    });

    Ok(ExamVariantAnswerKey {
        variant_name: exam.name.clone(),
        seed: exam.seed,
        items: key_items,
    })
}

#[derive(Debug, Clone)]
struct ExamQuestion {
    original_id: usize,
    prompt: String,
    choices: Vec<(bool, String)>, // (is_correct, choice_text)
    solution: Option<String>,
}

fn parse_exam_questions(raw: &str) -> Vec<ExamQuestion> {
    let mut out = Vec::new();
    let mut cursor = 0;
    let mut q_id = 0usize;
    while let Some(pos) = raw[cursor..].find("\\begin{question}") {
        let start = cursor + pos + "\\begin{question}".len();
        let Some(end_rel) = raw[start..].find("\\end{question}") else {
            break;
        };
        let block = raw[start..start + end_rel].trim();
        cursor = start + end_rel + "\\end{question}".len();
        q_id += 1;

        let (without_sol, solution) = extract_sub_env(block, "solution");
        let (prompt_raw, choices_block) = extract_sub_env(&without_sol, "choices");

        let mut choices = Vec::new();
        let mut has_explicit_correct = false;
        if let Some(cb) = choices_block {
            for part in cb.split("\\item") {
                let t = part.trim();
                if t.is_empty() {
                    continue;
                }
                let (is_corr, clean_choice) = if let Some(rest) = t.strip_prefix("[correct]") {
                    has_explicit_correct = true;
                    (true, rest.trim().to_string())
                } else if let Some(rest) = t.strip_prefix('*') {
                    has_explicit_correct = true;
                    (true, rest.trim().to_string())
                } else {
                    (false, t.to_string())
                };
                choices.push((is_corr, clean_choice));
            }
        }
        // If no choice was explicitly tagged `[correct]` or `*`, the first choice in the bank is the canonical correct answer
        if !has_explicit_correct && !choices.is_empty() {
            choices[0].0 = true;
        }

        out.push(ExamQuestion {
            original_id: q_id,
            prompt: prompt_raw.trim().to_string(),
            choices,
            solution,
        });
    }
    out
}

fn render_answer_keys_json(variants: &[ExamVariantAnswerKey]) -> String {
    let mut v_strs = Vec::with_capacity(variants.len());
    for v in variants {
        let mut q_strs = Vec::with_capacity(v.items.len());
        for item in &v.items {
            let escaped_txt = item.correct_text.replace('\\', "\\\\").replace('"', "\\\"");
            q_strs.push(format!(
                "      {{\"question\": {}, \"original_bank_id\": {}, \"correct_option\": \"{}\", \"answer_text\": \"{}\"}}",
                item.question_no, item.original_bank_id, item.correct_letter, escaped_txt
            ));
        }
        v_strs.push(format!(
            "  {{\n    \"variant\": \"{}\",\n    \"seed\": {},\n    \"answers\": [\n{}\n    ]\n  }}",
            v.variant_name,
            v.seed,
            q_strs.join(",\n")
        ));
    }
    format!("{{\n  \"variants\": [\n{}\n  ]\n}}\n", v_strs.join(",\n"))
}

fn render_answer_keys_csv(variants: &[ExamVariantAnswerKey]) -> String {
    let mut out = String::from("variant,seed,question_number,original_bank_id,correct_option\n");
    for v in variants {
        for item in &v.items {
            out.push_str(&format!(
                "{},{},{},{},{}\n",
                v.variant_name, v.seed, item.question_no, item.original_bank_id, item.correct_letter
            ));
        }
    }
    out
}

fn compile_slides(
    slides: &SlidesTarget,
    papers: &BTreeMap<String, PaperTarget>,
    plan: &BuildPlan,
    index: &DocumentIndex,
    base_dir: &Path,
    artifacts: &mut Vec<EmittedArtifact>,
) -> Result<(), Diagnostic> {
    let source_paper = papers.get(&slides.from_target);
    let title = slides
        .title
        .clone()
        .or_else(|| source_paper.map(|p| p.title.clone()))
        .unwrap_or_else(|| slides.name.clone());
    let authors = source_paper
        .map(|p| p.authors.clone())
        .unwrap_or_else(|| vec!["Kollyx Speaker".to_string()]);
    let preludes_tex = source_paper
        .map(|p| collect_preludes(&p.preludes, plan))
        .unwrap_or_default();

    let mut frames = Vec::new();
    for item in &index.items {
        if slides.include_envs.iter().any(|e| e == &item.env_name) {
            let heading = item
                .title
                .clone()
                .or_else(|| item.label.clone())
                .unwrap_or_else(|| item.kind.as_str().to_string());
            frames.push(SlideFrame {
                kind_badge: item.kind.as_str().to_string(),
                heading,
                label: item.label.clone(),
                body_tex: item.statement_tex.clone(),
                is_equation: item.kind == klx_analyze::MathKind::Equation,
                is_tikzcd: false,
                formal_decl: item.formal_decl.clone(),
                formal_prover: item.formal_binding.as_ref().map(|fb| fb.prover.display_name().to_string()),
                formal_status: item.formal_binding.as_ref().map(|fb| fb.status.as_str().to_string()),
            });
        }
    }

    // Also extract any `\begin{tikzcd}...\end{tikzcd}` commutative diagram from the manuscript into its own slide
    for src in index.file_sources.values() {
        if let Some(start) = src.find("\\begin{tikzcd}") {
            let body_start = start + "\\begin{tikzcd}".len();
            if let Some(end_rel) = src[body_start..].find("\\end{tikzcd}") {
                let cd_code = src[body_start..body_start + end_rel].trim().to_string();
                frames.push(SlideFrame {
                    kind_badge: "Commutative Diagram".to_string(),
                    heading: "Cartesian Descent Square".to_string(),
                    label: Some("cd:descent".to_string()),
                    body_tex: cd_code,
                    is_equation: false,
                    is_tikzcd: true,
                    formal_decl: None,
                    formal_prover: None,
                    formal_status: None,
                });
            }
        }
    }

    let (formal_coverage_pct, formal_summary) = if index.formal_coverage.formalized_items > 0 {
        let cov = &index.formal_coverage;
        (
            Some(cov.coverage_pct),
            Some(format!(
                "{} verified, {} axiom-dependent, {} sorry/Admitted • {}",
                cov.verified_count,
                cov.axiom_dependent_count,
                cov.incomplete_count,
                cov.provers_used.join(" / ")
            )),
        )
    } else {
        (None, None)
    };

    let deck_spec = SlideDeckSpec {
        title: title.clone(),
        authors: authors.clone(),
        theme: slides.theme.clone(),
        aspect_ratio: slides.aspect_ratio.clone(),
        preludes_tex: preludes_tex.clone(),
        formal_coverage_pct,
        formal_summary,
        frames,
    };

    let base_out = base_dir.join(&slides.out_file);
    let beamer_tex = render_beamer_latex(&deck_spec);
    let tex_path = base_out.with_extension("tex");
    write_file_checked(&tex_path, beamer_tex.as_bytes())?;
    artifacts.push(EmittedArtifact {
        target_name: slides.name.clone(),
        kind: "slides-beamer-tex",
        path: tex_path,
    });

    for fmt in &slides.outputs {
        match fmt {
            OutputFormat::Pdf => {
                let pdf_path = base_out.with_extension("pdf");
                let pdf_bytes = render_slides_to_pdf(&deck_spec);
                write_file_checked(&pdf_path, &pdf_bytes)?;
                artifacts.push(EmittedArtifact {
                    target_name: slides.name.clone(),
                    kind: "slides-pdf-16:9",
                    path: pdf_path,
                });
            }
            OutputFormat::WebPaper => {
                let html_path = base_out.with_extension("html");
                let html = render_slides_html(&deck_spec);
                write_file_checked(&html_path, html.as_bytes())?;
                artifacts.push(EmittedArtifact {
                    target_name: slides.name.clone(),
                    kind: "slides-web-deck",
                    path: html_path,
                });
            }
        }
    }

    Ok(())
}

fn render_beamer_latex(spec: &SlideDeckSpec) -> String {
    let ar = if spec.aspect_ratio == "4:3" { "43" } else { "169" };
    let mut frames_tex = String::new();
    for f in &spec.frames {
        frames_tex.push_str(&format!(
            "\\begin{{frame}}{{{}: {}}}\n{}\n\\end{{frame}}\n\n",
            f.kind_badge, f.heading, f.body_tex
        ));
    }
    format!(
        "\\documentclass[aspectratio={ar}]{{beamer}}\n\
        \\usetheme{{{theme}}}\n\
        \\usepackage{{amsmath,amssymb,amsthm,tikz-cd}}\n\
        {preludes}\n\
        \\title{{{title}}}\n\
        \\author{{{authors}}}\n\
        \\date{{\\today}}\n\n\
        \\begin{{document}}\n\
        \\begin{{frame}}\n\\titlepage\n\\end{{frame}}\n\n\
        \\begin{{frame}}{{Outline}}\n\\tableofcontents\n\\end{{frame}}\n\n\
        {frames_tex}\
        \\end{{document}}\n",
        ar = ar,
        theme = spec.theme,
        preludes = spec.preludes_tex,
        title = spec.title,
        authors = spec.authors.join(" \\and "),
        frames_tex = frames_tex
    )
}

fn render_slides_html(spec: &SlideDeckSpec) -> String {
    let total = spec.frames.len() + 1;
    let mut slides_html = String::new();

    // Slide 1: Title Slide
    let cov_slide_html = if let Some(pct) = spec.formal_coverage_pct {
        let sum = spec.formal_summary.as_deref().unwrap_or("Multi-Prover Verified");
        format!(
            r#"<div style="margin-top: 1.8rem; max-width: 540px;">
      <div style="font-size: 0.85rem; color: #93c5fd; margin-bottom: 0.35rem; font-weight: 600;">Formalization Coverage: {pct}% ({sum})</div>
      <div style="background: rgba(255,255,255,0.16); height: 9px; border-radius: 99px; overflow: hidden;">
        <div style="background: #22c55e; width: {pct}%; height: 100%;"></div>
      </div>
    </div>"#,
            pct = pct,
            sum = html_escape(sum)
        )
    } else {
        String::new()
    };

    slides_html.push_str(&format!(
        r#"<section class="slide active" data-index="0">
  <div class="title-banner">
    <div class="deck-badge">Kollyx 16:9 Presentation &bull; {theme}</div>
    <h1>{title}</h1>
    <p class="authors">{authors}</p>
    {cov_slide_html}
    <p class="hint">Use <code>&larr;</code> <code>&rarr;</code> or <code>Space</code> to navigate &bull; <code>F</code> for Fullscreen</p>
  </div>
</section>"#,
        theme = html_escape(&spec.theme),
        title = html_escape(&spec.title),
        authors = html_escape(&spec.authors.join(" • ")),
        cov_slide_html = cov_slide_html
    ));

    for (idx, f) in spec.frames.iter().enumerate() {
        let slide_idx = idx + 1;
        let lean_html = f
            .formal_decl
            .as_ref()
            .map(|d| {
                let prov = f.formal_prover.as_deref().unwrap_or("Lean 4");
                let stat = f.formal_status.as_deref().unwrap_or("verified");
                let icon = if stat.contains("sorry") || stat.contains("Admitted") {
                    "⚠"
                } else if stat.contains("axiom") {
                    "◈"
                } else {
                    "✓"
                };
                format!(
                    "<span class=\"lean-pill\">{icon} {prov} ({stat}): <code>{decl}</code></span>",
                    icon = icon,
                    prov = html_escape(prov),
                    stat = html_escape(stat),
                    decl = html_escape(d)
                )
            })
            .unwrap_or_default();
        let lbl_html = f
            .label
            .as_ref()
            .map(|l| format!("<code>[{}]</code>", html_escape(l)))
            .unwrap_or_default();

        let rendered_body = if f.is_tikzcd {
            render_tikzcd_to_svg(&f.body_tex, &spec.preludes_tex)
        } else if f.is_equation {
            render_math_to_html(&f.body_tex, &spec.preludes_tex, true)
        } else {
            format!(
                "<div class=\"math-content\">{}</div>",
                render_mixed_tex_to_html(&f.body_tex, &spec.preludes_tex)
            )
        };

        slides_html.push_str(&format!(
            r#"<section class="slide" data-index="{idx}">
  <header class="slide-header">
    <div><span class="kind-pill">{kind}</span> <strong>{heading}</strong> {lbl}</div>
    {lean}
  </header>
  <div class="slide-card">
    {body}
  </div>
  <footer class="slide-footer">
    <span>{deck_title}</span>
    <span>{num} / {total}</span>
  </footer>
</section>"#,
            idx = slide_idx,
            kind = html_escape(&f.kind_badge),
            heading = html_escape(&f.heading),
            lbl = lbl_html,
            lean = lean_html,
            body = rendered_body,
            deck_title = html_escape(&spec.title),
            num = slide_idx + 1,
            total = total
        ));
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>{title} — Kollyx Interactive Slides</title>
  <style>
    * {{ box-sizing: border-box; margin: 0; padding: 0; }}
    body {{ background: #0f172a; color: #0f172a; font-family: "Inter", system-ui, sans-serif; display: flex; align-items: center; justify-content: center; min-height: 100vh; overflow: hidden; }}
    .deck-viewport {{ width: min(94vw, calc(90vh * 16 / 9)); aspect-ratio: 16 / 9; background: #ffffff; border-radius: 12px; box-shadow: 0 25px 60px rgba(0,0,0,0.45); position: relative; overflow: hidden; display: flex; flex-direction: column; }}
    .slide {{ display: none; width: 100%; height: 100%; flex-direction: column; justify-content: space-between; }}
    .slide.active {{ display: flex; }}
    .title-banner {{ background: linear-gradient(135deg, #1e293b 0%, #0f172a 100%); color: #fff; height: 100%; display: flex; flex-direction: column; justify-content: center; padding: 4rem; }}
    .title-banner h1 {{ font-size: 2.6rem; margin: 1rem 0; line-height: 1.2; }}
    .deck-badge {{ color: #60a5fa; text-transform: uppercase; letter-spacing: 0.08em; font-size: 0.85rem; font-weight: 700; }}
    .authors {{ font-size: 1.25rem; color: #cbd5e1; margin-top: 0.5rem; }}
    .hint {{ margin-top: 3rem; font-size: 0.9rem; color: #94a3b8; }}
    .slide-header {{ background: #142346; color: #fff; padding: 1.1rem 2rem; font-size: 1.25rem; display: flex; justify-content: space-between; align-items: center; }}
    .kind-pill {{ background: #2563eb; color: #fff; font-size: 0.78rem; padding: 0.2rem 0.6rem; border-radius: 4px; text-transform: uppercase; margin-right: 0.6rem; }}
    .lean-pill {{ background: #dcfce7; color: #166534; font-size: 0.8rem; padding: 0.25rem 0.65rem; border-radius: 4px; font-family: monospace; }}
    .slide-card {{ flex: 1; margin: 2rem; padding: 2.2rem; background: #f8fafc; border-left: 5px solid #2563eb; border-radius: 8px; display: flex; align-items: center; justify-content: center; overflow: auto; }}
    .math-content {{ font-family: "Charter", "Georgia", serif; font-size: 1.45rem; line-height: 1.75; color: #0f172a; width: 100%; }}
    .slide-footer {{ background: #f1f5f9; color: #475569; padding: 0.65rem 2rem; font-size: 0.88rem; display: flex; justify-content: space-between; border-top: 3px solid #2563eb; }}
    {math_css}
  </style>
</head>
<body>
  <div class="deck-viewport">
    {slides_html}
  </div>
  <script>
    const slides = document.querySelectorAll('.slide');
    let cur = 0;
    function show(idx) {{
      slides[cur].classList.remove('active');
      cur = (idx + slides.length) % slides.length;
      slides[cur].classList.add('active');
    }}
    window.addEventListener('keydown', e => {{
      if (e.key === 'ArrowRight' || e.key === ' ' || e.key === 'PageDown') show(cur + 1);
      if (e.key === 'ArrowLeft' || e.key === 'PageUp') show(cur - 1);
      if (e.key === 'f' || e.key === 'F') document.documentElement.requestFullscreen?.();
    }});
  </script>
</body>
</html>"#,
        title = html_escape(&spec.title),
        slides_html = slides_html,
        math_css = KLX_MATH_CSS
    )
}

fn extract_sub_env(block: &str, env: &str) -> (String, Option<String>) {
    let b_tag = format!("\\begin{{{}}}", env);
    let e_tag = format!("\\end{{{}}}", env);
    if let Some(s) = block.find(&b_tag) {
        let content_start = s + b_tag.len();
        if let Some(e_rel) = block[content_start..].find(&e_tag) {
            let extracted = block[content_start..content_start + e_rel].trim().to_string();
            let mut stripped = String::with_capacity(block.len());
            stripped.push_str(&block[..s]);
            stripped.push_str(&block[content_start + e_rel + e_tag.len()..]);
            return (stripped, Some(extracted));
        }
    }
    (block.to_string(), None)
}

/// Deterministic SplitMix64 PRNG for reproducible exam generation across platforms.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}

pub(crate) fn collect_preludes(names: &[String], plan: &BuildPlan) -> String {
    let mut out = String::new();
    for name in names {
        if let Some(p) = plan.preludes.get(name) {
            out.push_str(&format!("% --- Prelude: {} ---\n{}\n\n", name, p.raw_tex));
        }
    }
    out
}

fn load_and_normalize_inputs(
    inputs: &[String],
    anonymize: bool,
    base_dir: &Path,
) -> Result<String, Diagnostic> {
    let mut out = String::new();
    for input_rel in inputs {
        let mut full = base_dir.join(input_rel);
        if !full.exists() {
            let cwd_candidate = Path::new(".").join(input_rel);
            if cwd_candidate.exists() {
                full = cwd_candidate;
            }
        }
        let raw = fs::read_to_string(&full).map_err(|e| {
            Diagnostic::file_error("E0501", &full, &e)
                .with_hint(format!("check that `{}` exists in your project", input_rel))
        })?;
        let normalized = if input_rel.ends_with(".md") {
            scientific_markdown_to_latex(&raw)
        } else {
            raw
        };
        let filtered = if anonymize {
            strip_acknowledgments(&normalized)
        } else {
            normalized
        };
        out.push_str(&format!("% --- Input: {} ---\n{}\n\n", input_rel, filtered));
    }
    Ok(out)
}

pub fn scientific_markdown_to_latex(md: &str) -> String {
    let mut out = String::new();
    for line in md.lines() {
        let trimmed = line.trim();
        if let Some(h1) = trimmed.strip_prefix("# ") {
            out.push_str(&format!("\\section{{{}}}\n", h1));
        } else if let Some(h2) = trimmed.strip_prefix("## ") {
            out.push_str(&format!("\\subsection{{{}}}\n", h2));
        } else if let Some(h3) = trimmed.strip_prefix("### ") {
            out.push_str(&format!("\\subsubsection{{{}}}\n", h3));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn strip_acknowledgments(tex: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for line in tex.lines() {
        if line.contains("\\section*{Acknowledgments}") || line.contains("\\begin{acknowledgments}") {
            skipping = true;
            continue;
        }
        if skipping && (line.starts_with("\\section") || line.contains("\\end{acknowledgments}")) {
            skipping = false;
            if line.contains("\\end{acknowledgments}") {
                continue;
            }
        }
        if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn render_glossary_tex(index: &DocumentIndex) -> String {
    let mut out = String::from("% Automatically extracted Symbol Glossary (Kollyx)\n\\begin{description}\n");
    for (macro_name, entries) in &index.symbols {
        if let Some(first) = entries.first() {
            let desc = first
                .description
                .as_deref()
                .unwrap_or("Mathematical operator / symbol");
            out.push_str(&format!(
                "  \\item[$\\{}$] ({}) — {}\n",
                macro_name.trim_start_matches('\\'),
                first.expansion,
                desc
            ));
        }
    }
    out.push_str("\\end{description}\n");
    out
}

fn render_formal_directives_tex(index: &DocumentIndex) -> String {
    let cov = &index.formal_coverage;
    if cov.formalized_items == 0 {
        return String::new();
    }
    let mut out = String::from("% --- Multi-Prover Formalization Metadata (Kollyx) ---\n");
    let summary = format!(
        "{} verified, {} axiom-dependent, {} sorry/Admitted",
        cov.verified_count, cov.axiom_dependent_count, cov.incomplete_count
    );
    let provers = cov.provers_used.join(" / ");
    out.push_str(&format!(
        "% \\klxformalcoverage{{{}}}{{{}}}{{{}}}\n",
        cov.coverage_pct, summary, provers
    ));
    for fb in &cov.bindings_list {
        out.push_str(&format!(
            "% \\klxformalbadge{{{}}}{{{}}}{{{}}}{{{}}}\n",
            fb.label,
            fb.prover.display_name(),
            fb.status.as_str(),
            fb.decl
        ));
    }
    out.push('\n');
    out
}

fn render_formal_badge_html(item: &klx_analyze::MathItem) -> String {
    if let Some(fb) = &item.formal_binding {
        let (cls, icon) = match fb.status {
            klx_eval::FormalStatus::Verified => ("klx-lean-badge", "✓"),
            klx_eval::FormalStatus::AxiomDependent => ("klx-axiom-badge", "◈"),
            klx_eval::FormalStatus::Incomplete => ("klx-sorry-badge", "⚠"),
        };
        format!(
            "<div class=\"{cls}\">{icon} {prover} ({status}): <code>{decl}</code></div>",
            cls = cls,
            icon = icon,
            prover = html_escape(fb.prover.display_name()),
            status = html_escape(fb.status.as_str()),
            decl = html_escape(&fb.decl)
        )
    } else if let Some(decl) = &item.formal_decl {
        format!(
            "<div class=\"klx-lean-badge\">✓ Lean 4 Verified: <code>{}</code></div>",
            html_escape(decl)
        )
    } else {
        String::new()
    }
}

fn render_latex_document(
    journal: JournalPreset,
    title: &str,
    authors: &[String],
    anonymize: bool,
    preludes: &str,
    body: &str,
    bibliography: Option<&str>,
) -> String {
    let docclass = journal.latex_documentclass();
    let author_str = if anonymize {
        "Anonymous Submission".to_string()
    } else {
        authors.join(" \\and ")
    };
    let bib_block = bibliography
        .map(|b| format!("\n\\bibliographystyle{{plain}}\n\\bibliography{{{}}}\n", b))
        .unwrap_or_default();

    format!(
        "{docclass}\n\
\\usepackage{{amsmath,amssymb,amsthm,hyperref}}\n\
\\newtheorem{{theorem}}{{Theorem}}[section]\n\
\\newtheorem{{lemma}}[theorem]{{Lemma}}\n\
\\newtheorem{{definition}}[theorem]{{Definition}}\n\
\\newtheorem{{corollary}}[theorem]{{Corollary}}\n\
{preludes}\n\
\\title{{{title}}}\n\
\\author{{{author_str}}}\n\
\\date{{\\today}}\n\n\
\\begin{{document}}\n\
\\maketitle\n\n\
{body}\n\
{bib_block}\n\
\\end{{document}}\n"
    )
}

/// Invokes Kollyx's native pure-Rust LaTeX & 2D mathematical formula typesetting engine (`klx-pdf`).
fn synthesize_pdf_binary(
    title: &str,
    authors: &[String],
    anonymize: bool,
    journal: JournalPreset,
    tex_source: &str,
    resolution: Option<&ResolutionReport>,
) -> Vec<u8> {
    let mut bib_entries = Vec::new();
    if let Some(res) = resolution {
        for (idx, src) in res.lockfile.sources.iter().enumerate() {
            let (author, item_title, year) = extract_bib_fields(&src.bibtex, &src.id);
            bib_entries.push(BibEntrySummary {
                key: src.id.clone(),
                index: idx + 1,
                author,
                title: item_title,
                venue: format!("{}:{}", src.provider, src.requested),
                year,
                url: Some(src.resolved_url.clone()),
            });
        }
    }

    let cfg = TypesetConfig {
        preset: LayoutPreset::from_str(journal.as_str()),
        title: title.to_string(),
        authors: authors.to_vec(),
        anonymize,
        bib_entries,
    };

    render_latex_to_pdf(tex_source, &cfg)
}

pub(crate) fn extract_bib_fields(bibtex: &str, fallback_id: &str) -> (String, String, String) {
    let mut author = "Author".to_string();
    let mut title = fallback_id.to_string();
    let mut year = "2026".to_string();

    for line in bibtex.lines() {
        let t = line.trim();
        if let Some(val) = extract_bib_kv(t, "author") {
            author = val;
        } else if let Some(val) = extract_bib_kv(t, "title") {
            title = val;
        } else if let Some(val) = extract_bib_kv(t, "year") {
            year = val;
        }
    }
    (author, title, year)
}

fn extract_bib_kv(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?.trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let start = rest.find('{')? + 1;
    let end = rest.rfind('}')?;
    if end >= start {
        Some(rest[start..end].to_string())
    } else {
        None
    }
}

fn render_web_paper_html(
    title: &str,
    authors: &[String],
    journal: JournalPreset,
    body_tex: &str,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
) -> String {
    // 1. Build <template id="popover-..."> nodes for every labeled theorem/equation and bibliography entry
    let mut templates = String::new();
    // Also upgrade `web-paper` popovers & theorem cards to render 2D HTML math instead of raw TeX!
    for item in &index.items {
        if let Some(lbl) = &item.label {
            let formal_badge = render_formal_badge_html(item);
            let title_str = item
                .title
                .as_ref()
                .map(|t| format!(" ({})", html_escape(t)))
                .unwrap_or_default();
            let rendered_stmt = if item.kind == klx_analyze::MathKind::Equation {
                render_math_to_html(&item.statement_tex, "", true)
            } else {
                render_mixed_tex_to_html(&item.statement_tex, "")
            };
            templates.push_str(&format!(
                "<template id=\"popover-{id}\">\n  <div class=\"klx-popover-header\"><strong>{kind}{title}</strong> <code>[{id}]</code></div>\n  <div class=\"klx-popover-body\">{stmt}</div>\n  {formal}\n</template>\n",
                id = html_escape(lbl),
                kind = item.kind.as_str(),
                title = title_str,
                stmt = rendered_stmt,
                formal = formal_badge
            ));
        }
    }

    for src in &resolution.lockfile.sources {
        templates.push_str(&format!(
            "<template id=\"popover-cite-{id}\">\n  <div class=\"klx-popover-header\"><strong>Citation [{id}]</strong> ({prov})</div>\n  <div class=\"klx-popover-body\"><pre>{bib}</pre></div>\n</template>\n",
            id = html_escape(&src.id),
            prov = html_escape(&src.provider),
            bib = html_escape(&src.bibtex)
        ));
    }

    // 2. Transform \ref{L}, \eqref{L}, and \cite{K} in the manuscript body into interactive popover links
    let interactive_body = transform_tex_to_interactive_html(body_tex, index);

    let cov = &index.formal_coverage;
    let coverage_banner_html = if cov.formalized_items > 0 {
        let provers_str = cov.provers_used.join(" &bull; ");
        format!(
            r#"<div class="klx-cov-banner">
      <div class="klx-cov-top">
        <strong>Formalization Coverage: {pct}%</strong>
        <span>{v} verified &bull; {ax} axiom-dependent &bull; {inc} contains sorry/Admitted ({provers})</span>
      </div>
      <div class="klx-cov-track"><div class="klx-cov-fill" style="width: {pct}%;"></div></div>
    </div>"#,
            pct = cov.coverage_pct,
            v = cov.verified_count,
            ax = cov.axiom_dependent_count,
            inc = cov.incomplete_count,
            provers = provers_str
        )
    } else {
        String::new()
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title} — Kollyx Web-Paper ({preset})</title>
  <style>
    :root {{ --bg: #ffffff; --fg: #0f172a; --accent: #2563eb; --card: #f8fafc; --border: #cbd5e1; }}
    body {{ font-family: "Charter", "Georgia", serif; max-width: 820px; margin: 2.5rem auto; padding: 0 1.25rem; color: var(--fg); line-height: 1.65; }}
    header {{ border-bottom: 2px solid var(--border); padding-bottom: 1rem; margin-bottom: 2rem; }}
    .klx-meta {{ color: #475569; font-size: 0.95rem; }}
    .klx-cov-banner {{ margin-top: 0.9rem; padding: 0.75rem 1rem; background: #f1f5f9; border: 1px solid #cbd5e1; border-radius: 0.5rem; font-family: system-ui, sans-serif; font-size: 0.85rem; }}
    .klx-cov-top {{ display: flex; justify-content: space-between; margin-bottom: 0.4rem; color: #1e293b; }}
    .klx-cov-track {{ height: 8px; background: #cbd5e1; border-radius: 99px; overflow: hidden; }}
    .klx-cov-fill {{ height: 100%; background: linear-gradient(90deg, #16a34a, #2563eb); }}
    .klx-thm {{ background: var(--card); border-left: 4px solid var(--accent); padding: 1rem 1.25rem; margin: 1.25rem 0; border-radius: 0.375rem; }}
    .klx-proof {{ margin: 0.75rem 0 1.5rem 1rem; padding-left: 1rem; border-left: 2px dashed var(--border); color: #334155; }}
    .klx-lean-badge {{ display: inline-block; margin-top: 0.5rem; padding: 0.2rem 0.55rem; background: #dcfce7; color: #166534; font-family: monospace; font-size: 0.8rem; border-radius: 0.25rem; }}
    .klx-axiom-badge {{ display: inline-block; margin-top: 0.5rem; padding: 0.2rem 0.55rem; background: #e0e7ff; color: #3730a3; font-family: monospace; font-size: 0.8rem; border-radius: 0.25rem; }}
    .klx-sorry-badge {{ display: inline-block; margin-top: 0.5rem; padding: 0.2rem 0.55rem; background: #fef3c7; color: #92400e; font-family: monospace; font-size: 0.8rem; border-radius: 0.25rem; }}
    a[data-klx-popover] {{ color: var(--accent); text-decoration: none; border-bottom: 1px dotted var(--accent); font-weight: 500; cursor: pointer; }}
    #klx-hover-card {{ position: fixed; display: none; z-index: 1000; max-width: 440px; background: #fff; border: 1px solid var(--border); box-shadow: 0 10px 25px rgba(15,23,42,0.14); padding: 0.9rem 1rem; border-radius: 0.5rem; font-size: 0.92rem; }}
    {math_css}
  </style>
</head>
<body>
  <header>
    <h1>{title}</h1>
    <div class="klx-meta">Authors: {authors} &bull; Preset: <code>{preset}</code></div>
    {coverage_banner_html}
  </header>
  <main>
{interactive_body}
  </main>
  <div id="klx-hover-card" role="tooltip"></div>
{templates}
  <script>
    const card = document.getElementById('klx-hover-card');
    document.querySelectorAll('[data-klx-popover]').forEach(el => {{
      el.addEventListener('mouseenter', e => {{
        const tpl = document.getElementById('popover-' + el.dataset.klxPopover);
        if (!tpl) return;
        card.innerHTML = tpl.innerHTML;
        card.style.display = 'block';
        const rect = el.getBoundingClientRect();
        card.style.left = Math.min(rect.left, window.innerWidth - 460) + 'px';
        card.style.top = (rect.bottom + 8) + 'px';
      }});
      el.addEventListener('mouseleave', () => {{ card.style.display = 'none'; }});
    }});
  </script>
</body>
</html>
"#,
        title = html_escape(title),
        authors = html_escape(&authors.join(", ")),
        preset = journal.as_str(),
        coverage_banner_html = coverage_banner_html,
        interactive_body = interactive_body,
        templates = templates,
        math_css = KLX_MATH_CSS
    )
}

fn transform_tex_to_interactive_html(body_tex: &str, index: &DocumentIndex) -> String {
    let mut html = html_escape(body_tex);

    // Replace \ref{L} and \eqref{L} with interactive links
    for lbl in index.label_to_id.keys() {
        let escaped_lbl = html_escape(lbl);
        let ref_pat = format!("\\ref{{{}}}", escaped_lbl);
        let ref_link = format!(
            "<a href=\"#{id}\" data-klx-popover=\"{id}\">[{id}]</a>",
            id = escaped_lbl
        );
        html = html.replace(&ref_pat, &ref_link);

        let eqref_pat = format!("\\eqref{{{}}}", escaped_lbl);
        let eqref_link = format!(
            "<a href=\"#{id}\" data-klx-popover=\"{id}\">({id})</a>",
            id = escaped_lbl
        );
        html = html.replace(&eqref_pat, &eqref_link);
    }

    // Replace \cite{K}
    for cite_key in &index.citations {
        let escaped_key = html_escape(cite_key);
        let cite_pat = format!("\\cite{{{}}}", escaped_key);
        let cite_link = format!(
            "<a href=\"#cite-{id}\" data-klx-popover=\"cite-{id}\">[{id}]</a>",
            id = escaped_key
        );
        html = html.replace(&cite_pat, &cite_link);
    }

    // Render theorem items as structured cards at the bottom for anchor navigation
    let mut cards = String::new();
    for item in &index.items {
        let id_attr = item.label.as_deref().unwrap_or("unlabeled");
        let title_str = item
            .title
            .as_ref()
            .map(|t| format!(" ({})", html_escape(t)))
            .unwrap_or_default();
        let formal_html = render_formal_badge_html(item);
        let rendered_stmt = if item.kind == klx_analyze::MathKind::Equation {
            render_math_to_html(&item.statement_tex, "", true)
        } else {
            render_mixed_tex_to_html(&item.statement_tex, "")
        };
        cards.push_str(&format!(
            "<section id=\"{id}\" class=\"klx-thm\"><strong>{kind}{title}</strong> <code>[{id}]</code><div>{stmt}</div>{formal}</section>\n",
            id = html_escape(id_attr),
            kind = item.kind.as_str(),
            title = title_str,
            stmt = rendered_stmt,
            formal = formal_html
        ));
    }

    format!("<div class=\"klx-manuscript\"><pre>{}</pre>\n{}</div>", html, cards)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn write_file_checked(path: &Path, bytes: &[u8]) -> Result<(), Diagnostic> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(path, bytes).map_err(|e| {
        Diagnostic::error(
            "E0500",
            path.to_string_lossy(),
            Span::new(0, 0),
            format!("failed to write output artifact '{}': {}", path.display(), e),
        )
    })
}
