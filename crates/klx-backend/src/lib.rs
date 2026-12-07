#![allow(clippy::result_large_err)]

pub mod atlas_assets;
pub mod bundle;
pub mod capsule;
pub mod credentials;
pub mod depman;
pub mod docgen;
pub mod init;
pub mod pm;
pub mod vlypkg;
pub mod watch;

pub use bundle::{
    BundleFileEntry, BundleOptions, BundleReport, audit_arxiv_compliance, build_ustar_archive,
    bundle_project, compress_gzip, strip_private_comments, synthesize_static_bbl,
};
pub use capsule::{
    CapsuleFileEntry, CapsuleOptions, CapsuleReport, build_reproducibility_capsule,
    verify_capsule_manifest_sig,
};
pub use depman::{
    DependencyManifest, DependencySource, MANIFEST_FILE, add_dependency_to_manifest,
    install_external_package, install_git_package, install_manifest_dependencies,
};
pub use docgen::{
    DoctestCase, DoctestOutcome, DoctestReport, DoctestResult, extract_doctests,
    generate_package_docs_markdown, render_project_docs_markdown, run_doctests,
};
pub use init::{
    InitOptions, InitReport, InitTemplate, ScaffoldedFile, parse_journal_checked,
    parse_template_checked, scaffold_project,
};
pub use pm::{
    AuditFinding, AuditReport, AuditSeverity, DEFAULT_REMOTE_REGISTRY, InstallOptions,
    InstallReport, InstallWarning, KemRecipientSlot, KpmEntry, KpmRegistry, LOCKFILE,
    LockedPackage, OutdatedPackage, OutdatedReport, PackageInfoReport, PublishOptions,
    PublishReport, SyncReport, TrustStore, TrustedKeyEntry, UpdateChange, UpdateReport,
    YankOptions, YankReport, audit_lockfile, build_registry_chain, check_outdated_packages,
    decrypt_package_with_kem_key, default_local_registry, default_pqc_key_dir, default_registry,
    default_trust_store_path, encrypt_package_for_recipients, enforce_trust_store,
    generate_and_save_ml_kem_keypair, generate_and_save_pqc_keypair, inspect_package_info,
    install_packages, install_packages_with_kem, install_packages_with_mirrors,
    install_packages_with_options, kpm_signing_payload, load_ml_kem_public_key,
    load_ml_kem_secret_key, load_pqc_public_key, load_pqc_secret_key, load_trust_store,
    pin_trusted_key, publish_project, read_lockfile, remove_trusted_key, save_trust_store,
    search_registry, search_registry_with_mirrors, serve_kpm_registry, sign_kpm_entry,
    split_pkg_name_and_req, sync_registry, update_packages, verify_kpm_entry_pqc, yank_package,
};
pub use vlypkg::{
    DecodedVlyPkg, HEADER_LEN, MAGIC_BYTES, MAX_MANIFEST_BYTES, MAX_PAYLOAD_BYTES, PackageHeader,
    VlyPkgError, encode_vlypkg_container, has_vlypkg_magic, read_and_verify_stream,
    read_manifest_only,
};
pub use watch::{
    IncrementalBuildResult, LiveServerState, WatchConfig, collect_watched_files,
    compute_affected_targets, execute_incremental_cycle, format_status_json,
    inject_hot_reload_client, run_watch_loop, snapshot_file_hashes,
};

use klx_analyze::DocumentIndex;
use klx_eval::{
    AnthologyTarget, AtlasTarget, BuildPlan, ExamTarget, ExtractTarget, FragmentIr, JournalPreset,
    OutputFormat, PaperTarget, SlidesTarget, TargetIr,
};
use klx_pdf::{
    BibEntrySummary, KLX_MATH_CSS, LayoutPreset, SlideDeckSpec, SlideFrame, TypesetConfig,
    build_omr_answer_sheet_page, render_latex_to_pdf, render_latex_to_pdf_with_extra_pages,
    render_math_to_html, render_mixed_tex_to_html, render_slides_to_pdf, render_tikzcd_to_svg,
};
use klx_resolve::ResolutionReport;
use klx_syntax::{Diagnostic, Span};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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
        if let Some(filter) = target_filter
            && target.name() != filter
            && !matches!(target, TargetIr::Paper(p) if p.variants.iter().any(|v| v.name == filter))
        {
            continue;
        }

        match target {
            TargetIr::Paper(p) => {
                compile_paper(
                    p,
                    plan,
                    index,
                    resolution,
                    base_dir,
                    target_filter,
                    &mut artifacts,
                )?;
            }
            TargetIr::Extract(e) => {
                compile_extract(e, &paper_map, plan, index, base_dir, &mut artifacts)?;
            }
            TargetIr::Anthology(a) => {
                compile_anthology(
                    a,
                    &paper_map,
                    plan,
                    index,
                    resolution,
                    base_dir,
                    &mut artifacts,
                )?;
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
            TargetIr::Atlas(at) => {
                compile_atlas(
                    at,
                    plan,
                    index,
                    resolution,
                    base_dir,
                    target_filter,
                    &mut artifacts,
                )?;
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
    target_filter: Option<&str>,
    artifacts: &mut Vec<EmittedArtifact>,
) -> Result<(), Diagnostic> {
    // 1. Symbol glossary generation if enabled
    if let Some(glossary_cfg) = &paper.glossary
        && glossary_cfg.extract_symbols
    {
        let glossary_tex = render_glossary_tex(index);
        let glossary_path = base_dir.join(&glossary_cfg.output);
        write_file_checked(&glossary_path, glossary_tex.as_bytes())?;
        artifacts.push(EmittedArtifact {
            target_name: paper.name.clone(),
            kind: "glossary-tex",
            path: glossary_path,
        });
    }

    // 2. Resolve variants and compile per-variant preludes, inputs, and metadata
    let variants = if paper.variants.is_empty() {
        vec![(
            paper.journal,
            format!("dist/{}", paper.name),
            paper.title.as_str(),
            paper.authors.as_slice(),
            paper.inputs.as_slice(),
            paper.preludes.as_slice(),
        )]
    } else if let Some(vf) = target_filter.filter(|f| paper.variants.iter().any(|v| v.name == *f)) {
        paper
            .variants
            .iter()
            .filter(|v| v.name == vf)
            .map(|v| {
                (
                    v.journal,
                    v.out_dir.clone(),
                    v.title.as_deref().unwrap_or(paper.title.as_str()),
                    v.authors.as_deref().unwrap_or(paper.authors.as_slice()),
                    v.inputs.as_deref().unwrap_or(paper.inputs.as_slice()),
                    v.preludes.as_deref().unwrap_or(paper.preludes.as_slice()),
                )
            })
            .collect()
    } else {
        paper
            .variants
            .iter()
            .map(|v| {
                (
                    v.journal,
                    v.out_dir.clone(),
                    v.title.as_deref().unwrap_or(paper.title.as_str()),
                    v.authors.as_deref().unwrap_or(paper.authors.as_slice()),
                    v.inputs.as_deref().unwrap_or(paper.inputs.as_slice()),
                    v.preludes.as_deref().unwrap_or(paper.preludes.as_slice()),
                )
            })
            .collect()
    };

    for (journal, out_dir_rel, title, authors, inputs, preludes) in variants {
        let mut combined_prelude = collect_preludes(preludes, plan);
        combined_prelude.push_str(&render_formal_directives_tex(index));
        let combined_body =
            load_and_normalize_inputs(inputs, paper.anonymize, base_dir, &plan.fragments)?;

        let out_dir = base_dir.join(&out_dir_rel);
        let _ = fs::create_dir_all(&out_dir);

        let tex_source = render_latex_document(
            journal,
            title,
            authors,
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
                        title,
                        authors,
                        paper.anonymize,
                        paper.dark_mode,
                        journal,
                        &tex_source,
                        Some(resolution),
                        paper.style_source.as_deref(),
                        Some(plan),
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
                        title,
                        authors,
                        journal,
                        &combined_prelude,
                        &combined_body,
                        index,
                        resolution,
                    );
                    let html = expand_klx_plots_in_html(&html, plan, paper.dark_mode);
                    write_file_checked(&html_path, html.as_bytes())?;
                    artifacts.push(EmittedArtifact {
                        target_name: paper.name.clone(),
                        kind: "web-paper",
                        path: html_path,
                    });
                }
                OutputFormat::TexFile => {}
            }
        }
        if index.formal_coverage.formalized_items > 0 || !plan.formal_sets.is_empty() {
            let md_path = out_dir.join("verification-report.md");
            let json_path = out_dir.join("verification-report.json");
            let md = index.render_article_report_markdown(plan);
            let json = index.render_article_report_json(plan);
            write_file_checked(&md_path, md.as_bytes())?;
            write_file_checked(&json_path, json.as_bytes())?;
            artifacts.push(EmittedArtifact {
                target_name: paper.name.clone(),
                kind: "verification-report-md",
                path: md_path,
            });
            artifacts.push(EmittedArtifact {
                target_name: paper.name.clone(),
                kind: "verification-report-json",
                path: json_path,
            });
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
                let pdf_bytes = synthesize_pdf_binary(
                    &title,
                    &authors,
                    false,
                    false,
                    JournalPreset::Ams,
                    &full_tex,
                    None,
                    None,
                    None,
                );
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
                        stdlib_version: "0.1.0".to_string(),
                        stdlib_blake3: String::new(),
                        dsl_blake3: String::new(),
                        sources: Vec::new(),
                        formal_sets: Vec::new(),
                    },
                    diagnostics: Vec::new(),
                    generated_bib_files: BTreeMap::new(),
                };
                let html = render_web_paper_html(
                    &title,
                    &authors,
                    JournalPreset::Ams,
                    &preludes,
                    &extracted_tex,
                    index,
                    &empty_res,
                );
                write_file_checked(&html_path, html.as_bytes())?;
                artifacts.push(EmittedArtifact {
                    target_name: extract.name.clone(),
                    kind: "extract-web-paper",
                    path: html_path,
                });
            }
            OutputFormat::TexFile => {}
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
            let body =
                load_and_normalize_inputs(&p.inputs, p.anonymize, base_dir, &plan.fragments)?;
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
                    false,
                    anthology.journal,
                    &full_tex,
                    Some(resolution),
                    None,
                    None,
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
                    &combined_prelude,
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
            OutputFormat::TexFile => {}
        }
    }

    Ok(())
}

fn compile_atlas(
    atlas: &AtlasTarget,
    plan: &BuildPlan,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
    base_dir: &Path,
    target_filter: Option<&str>,
    artifacts: &mut Vec<EmittedArtifact>,
) -> Result<(), Diagnostic> {
    if let Some(filter) = target_filter {
        let j_str = atlas.journal.as_str();
        if filter != atlas.name && filter != j_str {
            return Ok(());
        }
    }

    // Both folders come from the project file, which may be untrusted: confine them to the project.
    docgen::confine_atlas_dir(base_dir, &atlas.input_dir, "input_dir")?;
    let out_dir = docgen::confine_atlas_dir(base_dir, &atlas.out_dir, "out_dir")?;
    fs::create_dir_all(&out_dir).map_err(|e| Diagnostic::file_error("E0500", &out_dir, &e))?;
    let out_real =
        fs::canonicalize(&out_dir).map_err(|e| Diagnostic::file_error("E0500", &out_dir, &e))?;
    let write_file_checked = |path: &Path, bytes: &[u8]| write_atlas_file(&out_real, path, bytes);
    let md_path = out_dir.join("README.md");
    let md = docgen::render_atlas_markdown(atlas, plan, base_dir);
    write_file_checked(&md_path, md.as_bytes())?;
    artifacts.push(EmittedArtifact {
        target_name: atlas.name.clone(),
        kind: "atlas-markdown",
        path: md_path,
    });

    let body = docgen::render_atlas_latex_body(atlas, plan, index, base_dir);
    let mut combined_prelude = render_formal_directives_tex(index);
    combined_prelude.push_str("\\sloppy\n\\emergencystretch 3em\n");
    let has_bib_sources = atlas.merge_bibliography && !resolution.lockfile.sources.is_empty();
    let root_has_cites = body.contains("\\cite");
    if has_bib_sources
        && (root_has_cites
            || docgen::collect_atlas_input_pages(atlas, base_dir)
                .iter()
                .any(|p| p.latex_body.contains("\\cite")))
    {
        let bib_dir = out_dir.join("generated");
        let bib_content: String = resolution
            .lockfile
            .sources
            .iter()
            .map(|s| s.bibtex.trim())
            .filter(|b| !b.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        if !bib_content.is_empty() {
            write_file_checked(&bib_dir.join("refs.bib"), bib_content.as_bytes())?;
        }
    }
    let bib_ref = if has_bib_sources && root_has_cites {
        Some("generated/refs")
    } else {
        None
    };
    let needs_tex = atlas.outputs.contains(&OutputFormat::Pdf)
        || atlas.outputs.contains(&OutputFormat::TexFile);
    let full_tex = if needs_tex {
        render_latex_document(
            atlas.journal,
            &atlas.title,
            &[],
            false,
            &combined_prelude,
            &body,
            bib_ref,
        )
    } else {
        String::new()
    };

    for fmt in &atlas.outputs {
        match fmt {
            OutputFormat::TexFile => {
                let tex_path = out_dir.join(format!("{}.tex", atlas.name));
                write_file_checked(&tex_path, full_tex.as_bytes())?;
                artifacts.push(EmittedArtifact {
                    target_name: atlas.name.clone(),
                    kind: "atlas-latex",
                    path: tex_path,
                });
            }
            OutputFormat::Pdf => {
                let pdf_path = out_dir.join(format!("{}.pdf", atlas.name));
                let pdf_bytes = synthesize_pdf_binary(
                    &atlas.title,
                    &[],
                    false,
                    false,
                    atlas.journal,
                    &full_tex,
                    Some(resolution),
                    None,
                    None,
                );
                write_file_checked(&pdf_path, &pdf_bytes)?;
                artifacts.push(EmittedArtifact {
                    target_name: atlas.name.clone(),
                    kind: "atlas-pdf",
                    path: pdf_path,
                });
            }
            OutputFormat::WebPaper => {
                let html_path = out_dir.join("index.html");
                let html = docgen::render_atlas_html(atlas, plan, index, resolution, base_dir)?;
                write_file_checked(&html_path, html.as_bytes())?;
                artifacts.push(EmittedArtifact {
                    target_name: atlas.name.clone(),
                    kind: "atlas-web-paper",
                    path: html_path,
                });
            }
        }
    }

    // Emit dedicated per-file outputs for each file discovered in `atlas.input_dir`.
    let input_pages = docgen::collect_atlas_input_pages(atlas, base_dir);
    for page in &input_pages {
        let page_md_path = out_dir.join(format!("{}.md", page.rel_stem));
        write_file_checked(&page_md_path, page.markdown.as_bytes())?;
        artifacts.push(EmittedArtifact {
            target_name: atlas.name.clone(),
            kind: "atlas-markdown",
            path: page_md_path,
        });

        let page_bib_ref = if has_bib_sources && page.latex_body.contains("\\cite") {
            Some("generated/refs")
        } else {
            None
        };
        let page_tex = if needs_tex {
            render_latex_document(
                atlas.journal,
                &page.title,
                &[],
                false,
                &combined_prelude,
                &page.latex_body,
                page_bib_ref,
            )
        } else {
            String::new()
        };

        for fmt in &atlas.outputs {
            match fmt {
                OutputFormat::TexFile => {
                    let page_tex_path = out_dir.join(format!("{}.tex", page.rel_stem));
                    write_file_checked(&page_tex_path, page_tex.as_bytes())?;
                    artifacts.push(EmittedArtifact {
                        target_name: atlas.name.clone(),
                        kind: "atlas-latex",
                        path: page_tex_path,
                    });
                }
                OutputFormat::Pdf => {
                    let page_pdf_path = out_dir.join(format!("{}.pdf", page.rel_stem));
                    let pdf_bytes = synthesize_pdf_binary(
                        &page.title,
                        &[],
                        false,
                        false,
                        atlas.journal,
                        &page_tex,
                        Some(resolution),
                        None,
                        None,
                    );
                    write_file_checked(&page_pdf_path, &pdf_bytes)?;
                    artifacts.push(EmittedArtifact {
                        target_name: atlas.name.clone(),
                        kind: "atlas-pdf",
                        path: page_pdf_path,
                    });
                }
                OutputFormat::WebPaper => {
                    let page_html_path = out_dir.join(format!("{}.html", page.rel_stem));
                    let html = docgen::render_atlas_page_html_with_plan(
                        atlas,
                        page,
                        &input_pages,
                        Some(plan),
                        base_dir,
                    )?;
                    write_file_checked(&page_html_path, html.as_bytes())?;
                    artifacts.push(EmittedArtifact {
                        target_name: atlas.name.clone(),
                        kind: "atlas-web-paper",
                        path: page_html_path,
                    });
                }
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
    let raw_bank = klx_syntax::resolve_contained_path(base_dir, &exam.bank)
        .or_else(|_| klx_syntax::resolve_contained_path(Path::new("."), &exam.bank))
        .ok()
        .and_then(|p| fs::read_to_string(&p).ok())
        .unwrap_or_else(|| {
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
        if exam.include_solutions
            && let Some(sol) = &q.solution
        {
            exam_body.push_str(&format!(
                "  \\par\\noindent\\textbf{{Solution (Answer: {}):}} \\emph{{{}}}\n",
                correct_letter, sol
            ));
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
        dark_mode: false,
        bib_entries: Vec::new(),
        style: None,
        plots: BTreeMap::new(),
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
                v.variant_name,
                v.seed,
                item.question_no,
                item.original_bank_id,
                item.correct_letter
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
                formal_prover: item
                    .formal_binding
                    .as_ref()
                    .map(|fb| fb.prover.display_name().to_string()),
                formal_status: item
                    .formal_binding
                    .as_ref()
                    .map(|fb| fb.status.as_str().to_string()),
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
                let mut html = render_slides_html(&deck_spec);
                let dark = slides.theme.eq_ignore_ascii_case("dark");
                if let Some(style_src) = &slides.style_source
                    && let Ok(sheet) = klx_pdf::StyleSheet::parse(style_src)
                {
                    let extra_css = sheet.to_css(dark);
                    html = html.replacen("</style>", &format!("{extra_css}\n  </style>"), 1);
                }
                html = expand_klx_plots_in_html(&html, plan, dark);
                write_file_checked(&html_path, html.as_bytes())?;
                artifacts.push(EmittedArtifact {
                    target_name: slides.name.clone(),
                    kind: "slides-web-deck",
                    path: html_path,
                });
            }
            OutputFormat::TexFile => {}
        }
    }

    Ok(())
}

fn render_beamer_latex(spec: &SlideDeckSpec) -> String {
    let ar = if spec.aspect_ratio == "4:3" {
        "43"
    } else {
        "169"
    };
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
        let sum = spec
            .formal_summary
            .as_deref()
            .unwrap_or("Multi-Prover Verified");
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
            let extracted = block[content_start..content_start + e_rel]
                .trim()
                .to_string();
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

/// Replaces every `\klxuse{name}` with the TeX of the fragment `name` (a template expansion bound
/// with `@name = template(...);`). Unknown names are reported against the original input file.
pub fn expand_fragment_uses(
    raw: &str,
    normalized: &str,
    file: &str,
    fragments: &BTreeMap<String, FragmentIr>,
) -> Result<String, Diagnostic> {
    const NEEDLE: &str = "\\klxuse{";
    let mut from = 0;
    while let Some(rel) = raw[from..].find(NEEDLE) {
        let start = from + rel;
        let name_start = start + NEEDLE.len();
        let Some(close) = raw[name_start..].find('}') else {
            break;
        };
        let name = raw[name_start..name_start + close].trim();
        if !fragments.contains_key(name) {
            let mut d = Diagnostic::error(
                "E0502",
                file,
                Span::new(start, name_start + close + 1),
                format!("`\\klxuse{{{}}}` names an undefined fragment", name),
            )
            .with_source(raw.to_string());
            if let Some(c) = klx_syntax::suggest_closest(name, fragments.keys().map(String::as_str))
            {
                d = d.with_hint(format!("did you mean `\\klxuse{{{}}}`?", c));
            }
            return Err(d);
        }
        from = name_start + close + 1;
    }
    let mut out = String::with_capacity(normalized.len());
    let mut rest = normalized;
    while let Some(pos) = rest.find(NEEDLE) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + NEEDLE.len()..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[pos..]);
            rest = "";
            break;
        };
        let name = after[..close].trim();
        match fragments.get(name) {
            Some(f) => {
                out.push_str(&format!(
                    "% --- Fragment: {} ---\n{}\n% --- End fragment: {} ---",
                    name, f.tex, name
                ));
            }
            None => out.push_str(&rest[pos..pos + NEEDLE.len() + close + 1]),
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn load_and_normalize_inputs(
    inputs: &[String],
    anonymize: bool,
    base_dir: &Path,
    fragments: &BTreeMap<String, FragmentIr>,
) -> Result<String, Diagnostic> {
    let mut out = String::new();
    for input_rel in inputs {
        let full = klx_syntax::resolve_contained_path(base_dir, input_rel)
            .or_else(|_| klx_syntax::resolve_contained_path(Path::new("."), input_rel))
            .map_err(|e| {
                Diagnostic::error(
                    "E0501",
                    input_rel,
                    klx_syntax::Span::NONE,
                    format!("invalid input path `{}`: {}", input_rel, e),
                )
            })?;
        let raw = fs::read_to_string(&full).map_err(|e| {
            Diagnostic::file_error("E0501", &full, &e)
                .with_hint(format!("check that `{}` exists in your project", input_rel))
        })?;
        let normalized = if input_rel.ends_with(".md") {
            scientific_markdown_to_latex(&raw)
        } else {
            raw.clone()
        };
        let normalized = expand_fragment_uses(&raw, &normalized, input_rel, fragments)?;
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
        if line.contains("\\section*{Acknowledgments}") || line.contains("\\begin{acknowledgments}")
        {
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
    let mut out =
        String::from("% Automatically extracted Symbol Glossary (Kollyx)\n\\begin{description}\n");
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
        let axioms = if fb.axioms.is_empty() {
            String::new()
        } else {
            format!(" · Axioms: {}", html_escape(&fb.axioms.join(", ")))
        };
        format!(
            "<div class=\"{cls}\">{icon} {prover} ({status}): <code>{decl}</code>{axioms}</div>",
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

pub(crate) fn convert_plots(
    plan: &BuildPlan,
    dark_mode: bool,
) -> BTreeMap<String, klx_pdf::PlotSpec> {
    let mut out = BTreeMap::new();
    for (id, p) in &plan.plots {
        let kind = match p.kind {
            klx_eval::PlotKindIr::Line => klx_pdf::PlotKind::Line,
            klx_eval::PlotKindIr::Scatter => klx_pdf::PlotKind::Scatter,
            klx_eval::PlotKindIr::Bar => klx_pdf::PlotKind::Bar,
        };
        let series = p
            .series
            .iter()
            .map(|s| klx_pdf::PlotSeries {
                label: s.label.clone(),
                points: s.points.clone(),
                color: None,
            })
            .collect();
        out.insert(
            id.clone(),
            klx_pdf::PlotSpec {
                title: p.title.clone(),
                x_label: p.x_label.clone(),
                y_label: p.y_label.clone(),
                kind,
                width_pt: 380.0,
                height_pt: 210.0,
                series,
                grid: p.grid,
                dark_mode,
            },
        );
    }
    out
}

fn expand_klx_plots_in_html(html: &str, plan: &BuildPlan, dark_mode: bool) -> String {
    if plan.plots.is_empty() {
        return html.to_string();
    }
    let plots = convert_plots(plan, dark_mode);
    let mut out = html.to_string();
    for (id, spec) in &plots {
        let token = format!("\\klxplot{{{}}}", id);
        if out.contains(&token) {
            let svg = klx_pdf::render_plot_to_svg(spec);
            let fig = format!(r#"<figure class="klx-plot">{}</figure>"#, svg);
            out = out.replace(&token, &fig);
        }
    }
    out
}

/// Invokes Kollyx's native LaTeX and 2D mathematical formula typesetting engine (`klx-pdf`).
#[allow(clippy::too_many_arguments)]
fn synthesize_pdf_binary(
    title: &str,
    authors: &[String],
    anonymize: bool,
    dark_mode: bool,
    journal: JournalPreset,
    tex_source: &str,
    resolution: Option<&ResolutionReport>,
    style_src: Option<&str>,
    plan: Option<&BuildPlan>,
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

    let style = style_src.and_then(|s| klx_pdf::StyleSheet::parse(s).ok());
    let plots = plan
        .map(|p| convert_plots(p, dark_mode))
        .unwrap_or_default();
    let cfg = TypesetConfig {
        preset: LayoutPreset::from_str(journal.as_str()),
        title: title.to_string(),
        authors: authors.to_vec(),
        anonymize,
        dark_mode,
        bib_entries,
        style,
        plots,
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
    preludes_tex: &str,
    body_tex: &str,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
) -> String {
    // 1. Build <template id="popover-..."> nodes for every labeled theorem/equation and bibliography entry
    let mut templates = String::new();
    for item in &index.items {
        if let Some(lbl) = &item.label {
            let formal_badge = render_formal_badge_html(item);
            let title_str = item
                .title
                .as_ref()
                .map(|t| format!(" — {}", html_escape(t)))
                .unwrap_or_default();
            let rendered_stmt = if item.kind == klx_analyze::MathKind::Equation {
                render_math_to_html(&item.statement_tex, preludes_tex, true)
            } else {
                render_mixed_tex_to_html(&item.statement_tex, preludes_tex)
            };
            templates.push_str(&format!(
                "<template id=\"popover-{id}\">\n  <div class=\"klx-popover-header\"><span class=\"klx-pop-kind\">{kind}</span><strong>{title}</strong> <code>[{id}]</code></div>\n  <div class=\"klx-popover-body\">{stmt}</div>\n  {formal}\n</template>\n",
                id = html_escape(lbl),
                kind = item.kind.as_str(),
                title = title_str,
                stmt = rendered_stmt,
                formal = formal_badge
            ));
        }
    }

    for src in &resolution.lockfile.sources {
        let (author, btitle, year) = extract_bib_fields(&src.bibtex, &src.id);
        templates.push_str(&format!(
            "<template id=\"popover-cite-{id}\">\n  <div class=\"klx-popover-header\"><span class=\"klx-pop-kind\">{prov}</span> <strong>[{id}] ({year})</strong></div>\n  <div class=\"klx-popover-body\"><strong>{author}</strong>, <em>{btitle}</em></div>\n  <div style=\"margin-top:0.4rem;font-size:0.78rem;color:#64748b;font-family:monospace;\">{req} &bull; SHA-256 verified</div>\n</template>\n",
            id = html_escape(&src.id),
            prov = html_escape(&src.provider.to_uppercase()),
            year = html_escape(&year),
            author = html_escape(&author),
            btitle = html_escape(&btitle),
            req = html_escape(&src.requested)
        ));
    }

    // 2. Parse and render the entire LaTeX manuscript into structured semantic HTML5 + TOC entries
    let (interactive_body, toc_html) =
        transform_tex_to_interactive_html(body_tex, preludes_tex, index, resolution);

    let cov = &index.formal_coverage;
    let coverage_banner_html = if cov.formalized_items > 0 {
        let provers_str = cov.provers_used.join(" &bull; ");
        format!(
            r#"<div class="klx-cov-banner">
      <div class="klx-cov-top">
        <div class="klx-cov-title">
          <span class="klx-cov-pill">{pct}% Formalized</span>
          <strong>Multi-Prover Verification Coverage</strong>
        </div>
        <span class="klx-cov-stats"><span class="st-ok">✓ {v} verified</span> &bull; <span class="st-ax">◈ {ax} axiom</span> &bull; <span class="st-inc">⚠ {inc} sorry/Admitted</span> ({provers})</span>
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

    let cas_sidebar_html = if index.cas_report.total_checks() > 0 {
        let mut items_html = String::new();
        for r in &index.cas_report.results {
            items_html.push_str(&format!(
                "<div class=\"klx-side-cas-item\"><span>✓ <code>{}</code></span><span class=\"klx-cas-tag\">{}</span></div>",
                html_escape(&r.check_name),
                html_escape(r.category)
            ));
        }
        format!(
            r#"<div class="klx-side-card">
        <div class="klx-side-title">Symbolic CAS (@verify)</div>
        <div class="klx-side-sub">{passed}/{total} Compile-Time Checks Passed</div>
        {items_html}
      </div>"#,
            passed = index.cas_report.passed_checks(),
            total = index.cas_report.total_checks(),
            items_html = items_html
        )
    } else {
        String::new()
    };

    let author_chips: Vec<String> = authors
        .iter()
        .map(|a| format!("<span class=\"klx-author-chip\">{}</span>", html_escape(a)))
        .collect();

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title} — Kollyx Web-Paper ({preset})</title>
  <style>
    :root {{
      --bg: #f8fafc;
      --paper-bg: #ffffff;
      --fg: #0f172a;
      --muted: #475569;
      --accent: #2563eb;
      --accent-soft: #eff6ff;
      --card: #f8fafc;
      --border: #e2e8f0;
      --def-accent: #0d9488;
      --def-bg: #f0fdfa;
      --thm-accent: #2563eb;
      --thm-bg: #f8fafc;
      --cor-accent: #7c3aed;
      --cor-bg: #faf5ff;
    }}
    body.dark-mode {{
      --bg: #0b1120;
      --paper-bg: #111827;
      --fg: #f1f5f9;
      --muted: #94a3b8;
      --accent: #60a5fa;
      --accent-soft: #1e293b;
      --card: #1e293b;
      --border: #1f2937;
      --def-bg: rgba(13, 148, 136, 0.12);
      --thm-bg: rgba(37, 99, 235, 0.12);
      --cor-bg: rgba(124, 58, 237, 0.12);
    }}
    * {{ box-sizing: border-box; }}
    body {{
      font-family: "Charter", "Bitstream Charter", "Sitka Text", "Georgia", serif;
      background: var(--bg);
      color: var(--fg);
      margin: 0;
      padding: 0;
      line-height: 1.75;
      font-size: 1.08rem;
      -webkit-font-smoothing: antialiased;
    }}
    a {{ color: var(--accent); }}
    /* Top Navbar */
    .klx-topbar {{
      position: sticky;
      top: 0;
      z-index: 200;
      background: rgba(15, 23, 42, 0.92);
      backdrop-filter: blur(10px);
      color: #f8fafc;
      padding: 0.65rem 2rem;
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-family: "Inter", system-ui, -apple-system, sans-serif;
      font-size: 0.85rem;
      border-bottom: 1px solid rgba(255,255,255,0.1);
    }}
    .klx-brand {{ display: flex; align-items: center; gap: 0.65rem; font-weight: 700; letter-spacing: 0.02em; }}
    .klx-brand-logo {{ background: linear-gradient(135deg, #3b82f6, #10b981); color: #fff; padding: 0.18rem 0.5rem; border-radius: 5px; font-size: 0.78rem; font-family: monospace; }}
    .klx-preset-tag {{ background: rgba(255,255,255,0.12); color: #93c5fd; padding: 0.15rem 0.55rem; border-radius: 4px; font-family: monospace; font-size: 0.78rem; text-transform: uppercase; }}
    .klx-nav-actions {{ display: flex; align-items: center; gap: 0.6rem; }}
    .klx-nav-btn {{
      background: rgba(255,255,255,0.1);
      color: #f8fafc;
      text-decoration: none;
      padding: 0.35rem 0.75rem;
      border-radius: 6px;
      font-weight: 500;
      border: 1px solid rgba(255,255,255,0.14);
      cursor: pointer;
      transition: background 0.15s;
      font-size: 0.82rem;
    }}
    .klx-nav-btn:hover {{ background: rgba(255,255,255,0.2); }}
    /* Layout Grid */
    .klx-layout {{
      max-width: 1240px;
      margin: 2rem auto 4rem;
      padding: 0 1.5rem;
      display: grid;
      grid-template-columns: 270px minmax(0, 860px);
      gap: 2.25rem;
      align-items: start;
    }}
    @media (max-width: 980px) {{
      .klx-layout {{ grid-template-columns: 1fr; }}
      .klx-sidebar {{ display: none; }}
    }}
    /* Sticky Sidebar */
    .klx-sidebar {{
      position: sticky;
      top: 4.5rem;
      font-family: "Inter", system-ui, -apple-system, sans-serif;
      display: flex;
      flex-direction: column;
      gap: 1rem;
    }}
    .klx-side-card {{
      background: var(--paper-bg);
      border: 1px solid var(--border);
      border-radius: 10px;
      padding: 1rem 1.1rem;
      box-shadow: 0 1px 3px rgba(15,23,42,0.03);
    }}
    .klx-side-title {{
      font-size: 0.75rem;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.07em;
      color: var(--muted);
      margin-bottom: 0.6rem;
    }}
    .klx-side-sub {{ font-size: 0.8rem; color: #16a34a; font-weight: 600; margin-bottom: 0.55rem; }}
    .klx-toc-list {{ list-style: none; padding: 0; margin: 0; font-size: 0.86rem; line-height: 1.5; }}
    .klx-toc-list li {{ margin: 0.32rem 0; }}
    .klx-toc-list li.toc-l2 {{ padding-left: 0.9rem; font-size: 0.82rem; }}
    .klx-toc-list a {{ color: var(--fg); text-decoration: none; display: flex; gap: 0.45rem; transition: color 0.15s; }}
    .klx-toc-list a:hover {{ color: var(--accent); }}
    .klx-toc-num {{ color: var(--accent); font-weight: 600; font-family: monospace; min-width: 1.6rem; }}
    .klx-side-cas-item {{ display: flex; justify-content: space-between; align-items: center; font-size: 0.78rem; padding: 0.25rem 0; border-top: 1px dashed var(--border); color: var(--fg); }}
    .klx-cas-tag {{ background: var(--accent-soft); color: var(--accent); padding: 0.08rem 0.4rem; border-radius: 4px; font-size: 0.7rem; font-weight: 600; }}
    /* Paper Surface */
    .klx-paper-surface {{
      background: var(--paper-bg);
      border: 1px solid var(--border);
      border-radius: 14px;
      padding: 3.2rem 3.8rem;
      box-shadow: 0 12px 36px -8px rgba(15, 23, 42, 0.06);
    }}
    @media (max-width: 640px) {{
      .klx-paper-surface {{ padding: 1.75rem 1.25rem; }}
    }}
    /* Paper Header */
    header.klx-paper-header {{
      border-bottom: 2px solid var(--border);
      padding-bottom: 1.75rem;
      margin-bottom: 2.25rem;
    }}
    .klx-paper-kicker {{
      font-family: "Inter", system-ui, sans-serif;
      font-size: 0.78rem;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.09em;
      color: var(--accent);
      margin-bottom: 0.55rem;
    }}
    header.klx-paper-header h1 {{
      font-size: 2.35rem;
      line-height: 1.2;
      margin: 0 0 1rem 0;
      letter-spacing: -0.015em;
    }}
    .klx-authors-row {{
      display: flex;
      flex-wrap: wrap;
      gap: 0.5rem;
      align-items: center;
      font-family: "Inter", system-ui, sans-serif;
      font-size: 0.92rem;
    }}
    .klx-author-chip {{
      background: var(--card);
      border: 1px solid var(--border);
      padding: 0.22rem 0.75rem;
      border-radius: 999px;
      font-weight: 600;
      color: var(--fg);
    }}
    /* Coverage Banner */
    .klx-cov-banner {{
      margin-top: 1.35rem;
      padding: 0.9rem 1.15rem;
      background: var(--card);
      border: 1px solid var(--border);
      border-radius: 10px;
      font-family: "Inter", system-ui, sans-serif;
      font-size: 0.84rem;
    }}
    .klx-cov-top {{ display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 0.5rem; margin-bottom: 0.55rem; }}
    .klx-cov-title {{ display: flex; align-items: center; gap: 0.55rem; }}
    .klx-cov-pill {{ background: #dcfce7; color: #15803d; font-weight: 700; padding: 0.15rem 0.55rem; border-radius: 999px; font-size: 0.76rem; }}
    .klx-cov-stats {{ color: var(--muted); font-size: 0.8rem; }}
    .st-ok {{ color: #16a34a; font-weight: 600; }}
    .st-ax {{ color: #4f46e5; font-weight: 600; }}
    .st-inc {{ color: #d97706; font-weight: 600; }}
    .klx-cov-track {{ height: 8px; background: var(--border); border-radius: 99px; overflow: hidden; }}
    .klx-cov-fill {{ height: 100%; background: linear-gradient(90deg, #10b981 0%, #2563eb 100%); border-radius: 99px; }}
    /* Section Headings */
    .klx-part-banner {{
      margin: 2.8rem 0 1.5rem;
      padding: 0.7rem 1.1rem;
      background: var(--accent-soft);
      border-left: 4px solid var(--accent);
      font-family: "Inter", system-ui, sans-serif;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.06em;
      font-size: 0.9rem;
      color: var(--accent);
      border-radius: 0 8px 8px 0;
    }}
    .klx-h2 {{
      font-family: "Inter", system-ui, sans-serif;
      font-size: 1.5rem;
      font-weight: 700;
      margin: 2.4rem 0 1rem;
      padding-bottom: 0.45rem;
      border-bottom: 1px solid var(--border);
      display: flex;
      align-items: baseline;
      gap: 0.65rem;
      letter-spacing: -0.01em;
    }}
    .klx-h3 {{
      font-family: "Inter", system-ui, sans-serif;
      font-size: 1.2rem;
      font-weight: 600;
      margin: 1.8rem 0 0.75rem;
      display: flex;
      align-items: baseline;
      gap: 0.55rem;
    }}
    .klx-sec-num {{
      color: var(--accent);
      font-family: monospace;
      font-size: 0.92em;
      font-weight: 700;
    }}
    .klx-para {{
      margin: 0.95rem 0;
      text-align: justify;
      hyphens: auto;
    }}
    /* Theorem / Definition / Corollary Cards */
    .klx-thm-card {{
      margin: 1.5rem 0;
      padding: 1.2rem 1.45rem;
      border-radius: 10px;
      border: 1px solid var(--border);
      border-left-width: 5px;
      background: var(--thm-bg);
      border-left-color: var(--thm-accent);
      box-shadow: 0 2px 6px rgba(15,23,42,0.025);
    }}
    .klx-thm-card.kind-definition {{
      background: var(--def-bg);
      border-left-color: var(--def-accent);
    }}
    .klx-thm-card.kind-corollary {{
      background: var(--cor-bg);
      border-left-color: var(--cor-accent);
    }}
    .klx-thm-header {{
      display: flex;
      flex-wrap: wrap;
      justify-content: space-between;
      align-items: center;
      gap: 0.5rem;
      margin-bottom: 0.65rem;
      font-family: "Inter", system-ui, sans-serif;
    }}
    .klx-thm-title-group {{ display: flex; align-items: center; gap: 0.55rem; flex-wrap: wrap; }}
    .klx-thm-pill {{
      font-size: 0.74rem;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.06em;
      padding: 0.18rem 0.6rem;
      border-radius: 5px;
      background: var(--thm-accent);
      color: #fff;
    }}
    .kind-definition .klx-thm-pill {{ background: var(--def-accent); }}
    .kind-corollary .klx-thm-pill {{ background: var(--cor-accent); }}
    .klx-thm-name {{ font-weight: 700; font-size: 0.98rem; color: var(--fg); }}
    .klx-thm-anchor {{ font-family: monospace; font-size: 0.76rem; color: var(--muted); text-decoration: none; }}
    .klx-thm-anchor:hover {{ color: var(--accent); }}
    .klx-thm-body {{ font-style: italic; line-height: 1.75; }}
    .kind-definition .klx-thm-body {{ font-style: normal; }}
    /* Proof Blocks */
    .klx-proof-block {{
      margin: -0.6rem 0 1.6rem 0.75rem;
      padding: 0.85rem 1.25rem;
      border-left: 2.5px solid #94a3b8;
      background: rgba(148, 163, 184, 0.06);
      border-radius: 0 8px 8px 0;
      position: relative;
    }}
    .klx-proof-lead {{
      font-style: italic;
      font-weight: 700;
      color: var(--fg);
      margin-right: 0.45rem;
    }}
    .klx-qed {{
      float: right;
      color: var(--accent);
      font-size: 1.05rem;
      line-height: 1;
      margin-left: 0.75rem;
      user-select: none;
    }}
    /* Numbered Equations */
    .klx-eq-row {{
      display: flex;
      align-items: center;
      justify-content: space-between;
      margin: 1.25rem 0;
      padding: 0.65rem 1.1rem;
      background: var(--card);
      border: 1px solid var(--border);
      border-radius: 8px;
      overflow-x: auto;
    }}
    .klx-eq-math {{ flex: 1; display: flex; justify-content: center; }}
    .klx-eq-num {{
      font-family: "Inter", system-ui, sans-serif;
      font-size: 0.86rem;
      font-weight: 600;
      color: var(--muted);
      margin-left: 1rem;
      white-space: nowrap;
    }}
    /* Commutative Diagram Card */
    .klx-cd-card {{
      margin: 1.6rem 0;
      padding: 1.25rem;
      background: var(--card);
      border: 1px solid var(--border);
      border-radius: 10px;
      text-align: center;
    }}
    .klx-cd-caption {{
      margin-top: 0.5rem;
      font-family: "Inter", system-ui, sans-serif;
      font-size: 0.82rem;
      color: var(--muted);
      font-weight: 500;
    }}
    /* Prover Badges */
    .klx-lean-badge, .klx-axiom-badge, .klx-sorry-badge {{
      display: inline-flex;
      align-items: center;
      gap: 0.35rem;
      padding: 0.2rem 0.6rem;
      font-family: "JetBrains Mono", monospace;
      font-size: 0.75rem;
      font-weight: 600;
      border-radius: 6px;
    }}
    .klx-lean-badge {{ background: #dcfce7; color: #166534; border: 1px solid #bbf7d0; }}
    .klx-axiom-badge {{ background: #e0e7ff; color: #3730a3; border: 1px solid #c7d2fe; }}
    .klx-sorry-badge {{ background: #fef3c7; color: #92400e; border: 1px solid #fde68a; }}
    body.dark-mode .klx-lean-badge {{ background: rgba(22, 163, 74, 0.2); color: #86efac; border-color: rgba(134, 239, 172, 0.35); }}
    body.dark-mode .klx-axiom-badge {{ background: rgba(99, 102, 241, 0.22); color: #c7d2fe; border-color: rgba(165, 180, 252, 0.35); }}
    body.dark-mode .klx-sorry-badge {{ background: rgba(217, 119, 6, 0.22); color: #fde68a; border-color: rgba(253, 230, 138, 0.35); }}
    body.dark-mode .klx-cov-pill {{ background: rgba(22, 163, 74, 0.25); color: #86efac; }}
    /* Interactive Reference & Citation Pills */
    .klx-ref-pill, .klx-eqref-pill, .klx-cite-pill {{
      color: var(--accent);
      text-decoration: none;
      background: var(--accent-soft);
      padding: 0.08rem 0.42rem;
      border-radius: 5px;
      font-family: "Inter", system-ui, sans-serif;
      font-size: 0.86em;
      font-weight: 600;
      border: 1px solid rgba(37, 99, 235, 0.2);
      transition: all 0.15s;
      cursor: pointer;
    }}
    .klx-ref-pill:hover, .klx-eqref-pill:hover, .klx-cite-pill:hover {{
      background: var(--accent);
      color: #fff;
    }}
    /* Bibliography Section */
    .klx-bib-section {{
      margin-top: 3rem;
      padding-top: 1.75rem;
      border-top: 2px solid var(--border);
    }}
    .klx-bib-list {{ display: flex; flex-direction: column; gap: 0.75rem; }}
    .klx-bib-card {{
      padding: 0.85rem 1.1rem;
      background: var(--card);
      border: 1px solid var(--border);
      border-radius: 8px;
      font-size: 0.94rem;
      display: flex;
      justify-content: space-between;
      align-items: baseline;
      gap: 1rem;
      flex-wrap: wrap;
    }}
    .klx-bib-key {{
      font-family: monospace;
      font-weight: 700;
      color: var(--accent);
      margin-right: 0.5rem;
    }}
    .klx-bib-prov {{
      font-family: "Inter", system-ui, sans-serif;
      font-size: 0.75rem;
      font-weight: 600;
      background: var(--accent-soft);
      color: var(--accent);
      padding: 0.15rem 0.55rem;
      border-radius: 99px;
      text-decoration: none;
    }}
    /* Hover Popover Tooltip */
    #klx-hover-card {{
      position: fixed;
      display: none;
      z-index: 1000;
      max-width: 480px;
      background: var(--paper-bg);
      color: var(--fg);
      border: 1px solid var(--border);
      box-shadow: 0 20px 40px -10px rgba(15,23,42,0.22);
      padding: 1rem 1.15rem;
      border-radius: 10px;
      font-size: 0.92rem;
    }}
    .klx-popover-header {{
      font-family: "Inter", system-ui, sans-serif;
      font-size: 0.82rem;
      margin-bottom: 0.5rem;
      padding-bottom: 0.4rem;
      border-bottom: 1px solid var(--border);
      display: flex;
      align-items: center;
      gap: 0.45rem;
      flex-wrap: wrap;
    }}
    .klx-pop-kind {{
      background: var(--accent);
      color: #fff;
      font-size: 0.7rem;
      font-weight: 700;
      text-transform: uppercase;
      padding: 0.1rem 0.45rem;
      border-radius: 4px;
    }}
    {math_css}
  </style>
</head>
<body>
  <nav class="klx-topbar">
    <div class="klx-brand">
      <span class="klx-brand-logo">KLX</span>
      <span>Kollyx Interactive Web-Paper</span>
      <span class="klx-preset-tag">{preset}</span>
    </div>
    <div class="klx-nav-actions">
      <a class="klx-nav-btn" href="/pdf" target="_blank">📄 Native PDF</a>
      <a class="klx-nav-btn" href="/slides" target="_blank">🖥️ 16:9 Slides</a>
      <button class="klx-nav-btn" onclick="document.body.classList.toggle('dark-mode')">🌗 Theme</button>
    </div>
  </nav>

  <div class="klx-layout">
    <aside class="klx-sidebar">
      <div class="klx-side-card">
        <div class="klx-side-title">Contents</div>
        {toc_html}
      </div>
      {cas_sidebar_html}
    </aside>

    <div class="klx-paper-surface">
      <header class="klx-paper-header">
        <div class="klx-paper-kicker">Kollyx Academic Manuscript &bull; {preset} class</div>
        <h1>{title}</h1>
        <div class="klx-authors-row">
          {author_chips}
        </div>
        {coverage_banner_html}
      </header>
      <main>
{interactive_body}
      </main>
    </div>
  </div>

  <div id="klx-hover-card" role="tooltip"></div>
{templates}
  <script>
    const card = document.getElementById('klx-hover-card');
    function bindPopovers() {{
      document.querySelectorAll('[data-klx-popover]').forEach(el => {{
        el.addEventListener('mouseenter', () => {{
          const tpl = document.getElementById('popover-' + el.dataset.klxPopover);
          if (!tpl) return;
          card.innerHTML = tpl.innerHTML;
          card.style.display = 'block';
          const rect = el.getBoundingClientRect();
          card.style.left = Math.max(12, Math.min(rect.left, window.innerWidth - 495)) + 'px';
          card.style.top = (rect.bottom + 8) + 'px';
        }});
        el.addEventListener('mouseleave', () => {{ card.style.display = 'none'; }});
      }});
    }}
    bindPopovers();
    new MutationObserver(bindPopovers).observe(document.querySelector('main'), {{ childList: true, subtree: true }});
  </script>
</body>
</html>
"#,
        title = html_escape(title),
        preset = journal.as_str(),
        author_chips = author_chips.join("\n          "),
        coverage_banner_html = coverage_banner_html,
        toc_html = toc_html,
        cas_sidebar_html = cas_sidebar_html,
        interactive_body = interactive_body,
        templates = templates,
        math_css = KLX_MATH_CSS
    )
}

/// Parses the manuscript LaTeX body into structured, publication-grade HTML5 sections, theorem cards,
/// proof blocks, numbered equations, SVG commutative diagrams, bibliography, and sidebar TOC.
fn transform_tex_to_interactive_html(
    body_tex: &str,
    preludes_tex: &str,
    index: &DocumentIndex,
    resolution: &ResolutionReport,
) -> (String, String) {
    // 1. Strip all LaTeX `%` comments (including `% --- Input: ...` and `% TODO: ...`)
    let (cleaned_tex, _, _) = crate::bundle::strip_private_comments(body_tex);

    let mut html_out = String::with_capacity(cleaned_tex.len() * 2);
    let mut toc_items = Vec::new();

    let mut sec_no = 0usize;
    let mut subsec_no = 0usize;
    let mut thm_no = 0usize;
    let mut eq_no = 0usize;
    let mut para_buf = String::new();

    let flush_paragraph = |buf: &mut String, out: &mut String| {
        let trimmed = buf.trim();
        if !trimmed.is_empty() {
            let rendered = render_mixed_tex_to_html(trimmed, preludes_tex);
            if !rendered.trim().is_empty() {
                out.push_str(&format!("        <p class=\"klx-para\">{}</p>\n", rendered));
            }
        }
        buf.clear();
    };

    let lines: Vec<&str> = cleaned_tex.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim();

        if trimmed.is_empty() {
            flush_paragraph(&mut para_buf, &mut html_out);
            i += 1;
            continue;
        }

        if trimmed == "\\tableofcontents" || trimmed == "\\newpage" || trimmed == "\\printindex" {
            flush_paragraph(&mut para_buf, &mut html_out);
            i += 1;
            continue;
        }

        // \part{...}
        if let Some(rest) = trimmed.strip_prefix("\\part{") {
            flush_paragraph(&mut para_buf, &mut html_out);
            if let Some(end) = rest.rfind('}') {
                let ptitle = render_mixed_tex_to_html(&rest[..end], preludes_tex);
                html_out.push_str(&format!(
                    "        <div class=\"klx-part-banner\">{}</div>\n",
                    ptitle
                ));
            }
            i += 1;
            continue;
        }

        // \section*{...}
        if let Some(rest) = trimmed.strip_prefix("\\section*{") {
            flush_paragraph(&mut para_buf, &mut html_out);
            if let Some(end) = rest.rfind('}') {
                let stitle = render_mixed_tex_to_html(&rest[..end], preludes_tex);
                html_out.push_str(&format!("        <h2 class=\"klx-h2\">{}</h2>\n", stitle));
            }
            i += 1;
            continue;
        }

        // \section{...}
        if let Some(rest) = trimmed.strip_prefix("\\section{") {
            flush_paragraph(&mut para_buf, &mut html_out);
            if let Some(end) = rest.rfind('}') {
                sec_no += 1;
                subsec_no = 0;
                thm_no = 0;
                eq_no = 0;
                let stitle = render_mixed_tex_to_html(&rest[..end], preludes_tex);
                let sec_id = format!("sec-{}", sec_no);
                html_out.push_str(&format!(
                    "        <h2 id=\"{id}\" class=\"klx-h2\"><span class=\"klx-sec-num\">{num}</span> {title}</h2>\n",
                    id = sec_id,
                    num = sec_no,
                    title = stitle
                ));
                toc_items.push(format!(
                    "<li class=\"toc-l1\"><a href=\"#{id}\"><span class=\"klx-toc-num\">{num}</span><span>{title}</span></a></li>",
                    id = sec_id,
                    num = sec_no,
                    title = stitle
                ));
            }
            i += 1;
            continue;
        }

        // \subsection{...}
        if let Some(rest) = trimmed.strip_prefix("\\subsection{") {
            flush_paragraph(&mut para_buf, &mut html_out);
            if let Some(end) = rest.rfind('}') {
                subsec_no += 1;
                let stitle = render_mixed_tex_to_html(&rest[..end], preludes_tex);
                let num_str = format!("{}.{}", sec_no.max(1), subsec_no);
                let sub_id = format!("sec-{}-{}", sec_no.max(1), subsec_no);
                html_out.push_str(&format!(
                    "        <h3 id=\"{id}\" class=\"klx-h3\"><span class=\"klx-sec-num\">{num}</span> {title}</h3>\n",
                    id = sub_id,
                    num = num_str,
                    title = stitle
                ));
                toc_items.push(format!(
                    "<li class=\"toc-l2\"><a href=\"#{id}\"><span class=\"klx-toc-num\">{num}</span><span>{title}</span></a></li>",
                    id = sub_id,
                    num = num_str,
                    title = stitle
                ));
            }
            i += 1;
            continue;
        }

        // Theorem-like environments: definition, lemma, theorem, corollary, proposition
        if let Some((env_name, after_begin)) = match_env_start(
            trimmed,
            &["definition", "lemma", "theorem", "corollary", "proposition"],
        ) {
            flush_paragraph(&mut para_buf, &mut html_out);
            let end_tag = format!("\\end{{{}}}", env_name);
            let mut block_lines = Vec::new();
            if !after_begin.is_empty() {
                block_lines.push(after_begin);
            }
            i += 1;
            while i < lines.len() {
                let l = lines[i].trim();
                if let Some(before_end) = l.strip_suffix(&end_tag) {
                    if !before_end.trim().is_empty() {
                        block_lines.push(before_end.trim());
                    }
                    i += 1;
                    break;
                }
                block_lines.push(l);
                i += 1;
            }

            thm_no += 1;
            let thm_num = format!("{}.{}", sec_no.max(1), thm_no);
            let raw_block = block_lines.join(" ");
            let (opt_title, opt_label, body_content) = parse_thm_header_and_label(&raw_block);
            let id_attr = opt_label
                .clone()
                .unwrap_or_else(|| format!("thm-{}-{}", sec_no.max(1), thm_no));

            let formal_badge = opt_label
                .as_ref()
                .and_then(|l| index.label_to_id.get(l))
                .and_then(|&id| index.items.get(id))
                .map(render_formal_badge_html)
                .unwrap_or_default();

            let kind_upper = env_name.to_uppercase();
            let title_span = opt_title
                .map(|t| {
                    format!(
                        "<span class=\"klx-thm-name\">{}</span>",
                        render_mixed_tex_to_html(&t, preludes_tex)
                    )
                })
                .unwrap_or_default();
            let anchor_span = opt_label
                .as_ref()
                .map(|l| {
                    format!(
                        "<a class=\"klx-thm-anchor\" href=\"#{id}\">[{id}]</a>",
                        id = html_escape(l)
                    )
                })
                .unwrap_or_default();

            let rendered_body = render_mixed_tex_to_html(&body_content, preludes_tex);
            html_out.push_str(&format!(
                r#"        <section id="{id}" class="klx-thm-card kind-{env}">
          <div class="klx-thm-header">
            <div class="klx-thm-title-group">
              <span class="klx-thm-pill">{kind_upper} {num}</span>
              {title_span}
              {anchor_span}
            </div>
            {formal_badge}
          </div>
          <div class="klx-thm-body">{body}</div>
        </section>
"#,
                id = html_escape(&id_attr),
                env = env_name,
                kind_upper = kind_upper,
                num = thm_num,
                title_span = title_span,
                anchor_span = anchor_span,
                formal_badge = formal_badge,
                body = rendered_body
            ));
            continue;
        }

        // \begin{proof} ... \end{proof}
        if let Some((_, after_begin)) = match_env_start(trimmed, &["proof"]) {
            flush_paragraph(&mut para_buf, &mut html_out);
            let mut proof_lines = Vec::new();
            if !after_begin.is_empty() {
                proof_lines.push(after_begin);
            }
            i += 1;
            while i < lines.len() {
                let l = lines[i].trim();
                if let Some(before_end) = l.strip_suffix("\\end{proof}") {
                    if !before_end.trim().is_empty() {
                        proof_lines.push(before_end.trim());
                    }
                    i += 1;
                    break;
                }
                proof_lines.push(l);
                i += 1;
            }
            let proof_rendered = render_mixed_tex_to_html(&proof_lines.join(" "), preludes_tex);
            html_out.push_str(&format!(
                "        <div class=\"klx-proof-block\"><span class=\"klx-proof-lead\">Proof.</span>{}<span class=\"klx-qed\" title=\"Q.E.D.\">&#8718;</span></div>\n",
                proof_rendered
            ));
            continue;
        }

        // \begin{equation} or \begin{align}
        if let Some((env_name, after_begin)) = match_env_start(trimmed, &["equation", "align"]) {
            flush_paragraph(&mut para_buf, &mut html_out);
            let end_tag = format!("\\end{{{}}}", env_name);
            let mut eq_lines = Vec::new();
            if !after_begin.is_empty() {
                eq_lines.push(after_begin);
            }
            i += 1;
            while i < lines.len() {
                let l = lines[i].trim();
                if let Some(before_end) = l.strip_suffix(&end_tag) {
                    if !before_end.trim().is_empty() {
                        eq_lines.push(before_end.trim());
                    }
                    i += 1;
                    break;
                }
                eq_lines.push(l);
                i += 1;
            }
            eq_no += 1;
            let eq_num_str = format!("{}.{}", sec_no.max(1), eq_no);
            let raw_eq = eq_lines.join(" ");
            let (_, opt_label, clean_formula) = parse_thm_header_and_label(&raw_eq);
            let id_attr = opt_label
                .clone()
                .unwrap_or_else(|| format!("eq-{}-{}", sec_no.max(1), eq_no));
            let math_html = render_math_to_html(&clean_formula, preludes_tex, true);
            html_out.push_str(&format!(
                "        <div id=\"{id}\" class=\"klx-eq-row\"><div class=\"klx-eq-math\">{math}</div><span class=\"klx-eq-num\">({num})</span></div>\n",
                id = html_escape(&id_attr),
                math = math_html,
                num = eq_num_str
            ));
            continue;
        }

        // Standalone display math \[ ... \]
        if trimmed.starts_with("\\[") {
            flush_paragraph(&mut para_buf, &mut html_out);
            let mut dm_lines = Vec::new();
            let first = trimmed.trim_start_matches("\\[");
            if let Some(before_close) = first.strip_suffix("\\]") {
                dm_lines.push(before_close.trim());
                i += 1;
            } else {
                dm_lines.push(first.trim());
                i += 1;
                while i < lines.len() {
                    let l = lines[i].trim();
                    if let Some(before_close) = l.strip_suffix("\\]") {
                        dm_lines.push(before_close.trim());
                        i += 1;
                        break;
                    }
                    dm_lines.push(l);
                    i += 1;
                }
            }
            let math_html = render_math_to_html(&dm_lines.join(" "), preludes_tex, true);
            html_out.push_str(&format!(
                "        <div class=\"klx-eq-row\"><div class=\"klx-eq-math\">{}</div></div>\n",
                math_html
            ));
            continue;
        }

        // \begin{tikzcd} ... \end{tikzcd}
        if let Some((_, after_begin)) = match_env_start(trimmed, &["tikzcd"]) {
            flush_paragraph(&mut para_buf, &mut html_out);
            let mut cd_lines = Vec::new();
            if !after_begin.is_empty() {
                cd_lines.push(after_begin);
            }
            i += 1;
            while i < lines.len() {
                let l = lines[i].trim();
                if let Some(before_end) = l.strip_suffix("\\end{tikzcd}") {
                    if !before_end.trim().is_empty() {
                        cd_lines.push(before_end.trim());
                    }
                    i += 1;
                    break;
                }
                cd_lines.push(l);
                i += 1;
            }
            let svg = render_tikzcd_to_svg(&cd_lines.join("\n"), preludes_tex);
            html_out.push_str(&format!(
                "        <figure class=\"klx-cd-card\">{svg}<figcaption class=\"klx-cd-caption\">Commutative Diagram — Categorical Pullback &amp; Descent Square</figcaption></figure>\n",
                svg = svg
            ));
            continue;
        }

        if !para_buf.is_empty() {
            para_buf.push(' ');
        }
        para_buf.push_str(trimmed);
        i += 1;
    }

    flush_paragraph(&mut para_buf, &mut html_out);

    // 3. Append Interactive References / Bibliography section if sources exist
    if !resolution.lockfile.sources.is_empty() {
        html_out.push_str("        <section id=\"references\" class=\"klx-bib-section\">\n");
        html_out.push_str("          <h2 class=\"klx-h2\"><span class=\"klx-sec-num\">Ref</span> References &amp; Verified Sources</h2>\n");
        html_out.push_str("          <div class=\"klx-bib-list\">\n");
        for src in &resolution.lockfile.sources {
            let (author, btitle, year) = extract_bib_fields(&src.bibtex, &src.id);
            html_out.push_str(&format!(
                "            <div id=\"cite-{id}\" class=\"klx-bib-card\"><div><span class=\"klx-bib-key\">[{id}]</span> <strong>{author}</strong>, <em>{btitle}</em> ({year}).</div><a class=\"klx-bib-prov\" href=\"{url}\" target=\"_blank\" rel=\"noopener\">{prov}:{req} &nearr;</a></div>\n",
                id = html_escape(&src.id),
                author = html_escape(&author),
                btitle = html_escape(&btitle),
                year = html_escape(&year),
                url = html_escape(&src.resolved_url),
                prov = html_escape(&src.provider),
                req = html_escape(&src.requested)
            ));
        }
        html_out.push_str("          </div>\n        </section>\n");
        toc_items.push(
            "<li class=\"toc-l1\"><a href=\"#references\"><span class=\"klx-toc-num\">Ref</span><span>References</span></a></li>"
                .to_string(),
        );
    }

    let toc_html = format!("<ul class=\"klx-toc-list\">{}</ul>", toc_items.join("\n"));
    (html_out, toc_html)
}

fn match_env_start<'a>(trimmed: &'a str, envs: &[&'static str]) -> Option<(&'static str, &'a str)> {
    for &env in envs {
        let tag = format!("\\begin{{{}}}", env);
        if let Some(rest) = trimmed.strip_prefix(&tag) {
            return Some((env, rest.trim()));
        }
    }
    None
}

fn parse_thm_header_and_label(raw: &str) -> (Option<String>, Option<String>, String) {
    let mut rest = raw.trim();
    let opt_title = if rest.starts_with('[') {
        if let Some(close_b) = rest.find(']') {
            let t = rest[1..close_b].trim().to_string();
            rest = rest[close_b + 1..].trim();
            Some(t)
        } else {
            None
        }
    } else {
        None
    };

    let mut opt_label = None;
    let mut cleaned = rest.to_string();
    while let Some(pos) = cleaned.find("\\label{") {
        if let Some(end_rel) = cleaned[pos + 7..].find('}') {
            let lbl = cleaned[pos + 7..pos + 7 + end_rel].trim().to_string();
            if opt_label.is_none() {
                opt_label = Some(lbl);
            }
            cleaned.replace_range(pos..pos + 7 + end_rel + 1, "");
        } else {
            break;
        }
    }

    (opt_title, opt_label, cleaned.trim().to_string())
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Writes one Atlas output file, refusing to write through a symbolic link or into a folder
/// that resolves outside `out_real` (the canonical `out_dir`). An untrusted project could ship
/// `docs/atlas/x/index.html -> ~/.bashrc`; this keeps every write inside the output folder.
fn write_atlas_file(out_real: &Path, path: &Path, bytes: &[u8]) -> Result<(), Diagnostic> {
    let escape = |why: &str| {
        Diagnostic::error(
            "E0511",
            path.to_string_lossy(),
            Span::NONE,
            format!(
                "refusing to write Atlas output '{}': {}",
                path.display(),
                why
            ),
        )
        .with_hint("remove the symbolic link from the Atlas output folder and build again")
    };
    let parent = path
        .parent()
        .ok_or_else(|| escape("it has no parent folder"))?;
    fs::create_dir_all(parent).map_err(|e| Diagnostic::file_error("E0500", parent, &e))?;
    let parent_real =
        fs::canonicalize(parent).map_err(|e| Diagnostic::file_error("E0500", parent, &e))?;
    if !parent_real.starts_with(out_real) {
        return Err(escape("its folder resolves outside the Atlas `out_dir`"));
    }
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(escape("the existing file is a symbolic link"));
    }
    write_file_checked(path, bytes)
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
            format!(
                "failed to write output artifact '{}': {}",
                path.display(),
                e
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use klx_analyze::analyze_plan;
    use klx_eval::{EvalContext, Evaluator};
    use klx_resolve::resolve_plan;
    use klx_syntax::parse_str;

    #[test]
    fn atlas_writes_refuse_symlinked_files_and_folders() {
        let root = std::env::temp_dir().join("klx_atlas_write_confined");
        let _ = fs::remove_dir_all(&root);
        let out = root.join("out");
        let outside = root.join("outside");
        fs::create_dir_all(&out).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let out_real = fs::canonicalize(&out).unwrap();

        write_atlas_file(&out_real, &out.join("pages/ok.md"), b"ok").unwrap();
        assert_eq!(fs::read_to_string(out.join("pages/ok.md")).unwrap(), "ok");

        if docgen::tests::try_symlink_dir(&outside, &out.join("escape")) {
            assert!(write_atlas_file(&out_real, &out.join("escape/x.md"), b"x").is_err());
            assert!(!outside.join("x.md").exists());
        }
        let victim = outside.join("victim.txt");
        fs::write(&victim, "keep").unwrap();
        #[cfg(unix)]
        let file_link = std::os::unix::fs::symlink(&victim, out.join("index.html")).is_ok();
        #[cfg(windows)]
        let file_link = std::os::windows::fs::symlink_file(&victim, out.join("index.html")).is_ok();
        if file_link {
            assert!(write_atlas_file(&out_real, &out.join("index.html"), b"pwned").is_err());
            assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn renders_publication_grade_web_paper_html_without_raw_latex_pre_dump() {
        // Self-contained fixture: the reference project's manuscripts (`src/*.tex`, `*.md`) are
        // gitignored, so the test must not depend on them (they do not exist on CI runners).
        let root = std::env::temp_dir().join("klx_web_paper_html_test");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).unwrap();
        let dsl = r#"
sources refs {
    scholze12 = arxiv:1111.4914v1 !pin;
}

paper main_manuscript {
    title: "Adic Descent";
    inputs: ["src/main.tex"];
    bibliography: refs;
    outputs: [pdf, web-paper];
    variant ams {
        journal: ams;
        out_dir: "dist/ams";
    }
}
"#;
        fs::write(root.join("kollyx.klx"), dsl).unwrap();
        fs::write(
            root.join("src/main.tex"),
            r"\section{Introduction}
We follow~\cite{scholze12}.

\begin{definition}[Huber Pair]\label{def:huber-pair}
An affinoid Huber pair consists of a Huber ring $A$ and a subring $A^+$.
\end{definition}

\begin{equation}\label{eq:adic-completion}
\widehat{A} \cong \varprojlim_{n} A / I^n
\end{equation}

\begin{theorem}[Descent]\label{thm:descent}
Every v-cover satisfies descent.
\end{theorem}
\begin{proof}
By \ref{def:huber-pair} and \eqref{eq:adic-completion}.
\end{proof}
",
        )
        .unwrap();

        let prog = parse_str(dsl, "kollyx.klx").unwrap();
        let plan = Evaluator::new(EvalContext::default(), &root, "kollyx.klx")
            .eval_program(&prog)
            .unwrap();
        let res = resolve_plan(&plan, dsl, "kollyx.klx", &root, false).unwrap();
        let (index, _) = analyze_plan(&plan, &root).unwrap();

        let _ = compile_all_targets(&plan, &index, &res, &root, None).unwrap();

        let html_path = root.join("dist/ams/main_manuscript.html");
        let html = fs::read_to_string(&html_path).unwrap();
        let _ = fs::remove_dir_all(&root);

        assert!(html.contains("class=\"klx-topbar\""));
        assert!(html.contains("class=\"klx-sidebar\""));
        assert!(html.contains("class=\"klx-thm-card kind-definition\""));
        assert!(html.contains("class=\"klx-thm-card kind-theorem\""));
        assert!(html.contains("class=\"klx-proof-block\""));
        assert!(html.contains("class=\"klx-eq-row\""));
        assert!(html.contains("class=\"klx-bib-section\""));
        assert!(!html.contains("% --- Input:"));
        assert!(!html.contains("\\begin{definition}"));
    }
}
