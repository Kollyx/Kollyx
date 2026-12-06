use crate::fonts::{FontId, encode_win_ansi, str_width_pt};
use crate::macro_expand::{extract_and_expand_macros, read_braced};
use crate::math::{MathBox, MathStyle, clean_tex_text, layout_math_formula};
use crate::packages::{PackageContext, TheoremStyleKind, preprocess_packages};
use crate::tikzcd::{parse_and_layout_tikzcd, render_tikzcd_to_canvas};
use crate::writer::{PdfCanvas, PdfDocument, PdfLinkTarget, PdfOutlineEntry};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutPreset {
    Ams,
    Arxiv,
    Ieee,
    Abnt,
    Llncs,
    Institutional,
}

impl LayoutPreset {
    pub fn from_str(s: &str) -> Self {
        match s {
            "arxiv" => Self::Arxiv,
            "ieee" => Self::Ieee,
            "abnt" => Self::Abnt,
            "llncs" => Self::Llncs,
            "institutional" => Self::Institutional,
            _ => Self::Ams,
        }
    }

    pub fn margins(self) -> (f64, f64, f64, f64) {
        match self {
            Self::Ams => (68.0, 68.0, 68.0, 64.0),
            Self::Arxiv => (62.0, 62.0, 64.0, 60.0),
            Self::Ieee => (50.0, 50.0, 56.0, 54.0),
            Self::Abnt | Self::Institutional => (85.0, 56.0, 85.0, 56.0),
            Self::Llncs => (74.0, 74.0, 72.0, 68.0),
        }
    }

    pub fn base_font_size(self) -> f64 {
        match self {
            Self::Ieee | Self::Llncs => 10.0,
            Self::Ams | Self::Arxiv => 10.8,
            Self::Abnt | Self::Institutional => 11.2,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BibEntrySummary {
    pub key: String,
    pub index: usize,
    pub author: String,
    pub title: String,
    pub venue: String,
    pub year: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LabelMetadata {
    pub kind_word: String,
    pub number: String,
    pub name: String,
    pub page: usize,
    pub y_pt: f64,
}

#[derive(Debug, Clone)]
enum DocBlock {
    MakeTitle,
    TableOfContents,
    PrintIndex,
    PageBreak,
    ColumnMode(usize), // 1 or 2..N columns
    VSpace(f64),
    HRule {
        width_pt: Option<f64>,
        height_pt: f64,
    },
    Abstract(String),
    Part {
        number: usize,
        title: String,
    },
    Section {
        number: Option<String>,
        title: String,
        level: u8, // 0=chapter, 1=section, 2=subsection, 3=subsubsection, 4=paragraph
        label: Option<String>,
    },
    Theorem {
        kind_label: String,
        style: TheoremStyleKind,
        title: Option<String>,
        label: Option<String>,
        body: String,
    },
    Proof {
        body: String,
    },
    TColorBox {
        title: Option<String>,
        body: String,
    },
    DisplayMath {
        formula: String,
        eq_number: Option<String>,
        label: Option<String>,
    },
    List {
        ordered: bool,
        description: bool,
        label_template: Option<String>,
        items: Vec<(Option<String>, String)>,
    },
    Table {
        caption: Option<String>,
        label: Option<String>,
        alignments: Vec<char>,
        rows: Vec<Vec<String>>,
    },
    Figure {
        image_path: Option<String>,
        caption: Option<String>,
        label: Option<String>,
        inner_kind: FigureInner,
    },
    CodeBlock {
        language: Option<String>,
        code: String,
    },
    Paragraph(String),
}

#[derive(Debug, Clone)]
enum FigureInner {
    Image,
    Tikz(String),
    TikzCd(String),
    PgfPlots(String),
    Mermaid(String),
    KlxPlot(String),
}

#[derive(Debug, Clone)]
struct TocEntry {
    number: String,
    title: String,
    level: u8,
    page: usize,
    y_pt: f64,
}

#[derive(Debug, Clone)]
enum InlineAtom {
    Word {
        text: String,
        font: FontId,
        size_scale: f64,
        color: Option<(f64, f64, f64)>,
        underline: bool,
        strikethrough: bool,
        raise_pt: f64,
        width: f64,
        link: Option<PdfLinkTarget>,
    },
    Space(f64),
    LineBreak,
    Rule {
        width: f64,
        height: f64,
    },
    FootnoteMark {
        num: usize,
        text: Option<String>,
        width: f64,
    },
    IndexEntry(String),
    Math(MathBox),
}

pub struct TypesetConfig {
    pub preset: LayoutPreset,
    pub title: String,
    pub authors: Vec<String>,
    pub anonymize: bool,
    pub dark_mode: bool,
    pub bib_entries: Vec<BibEntrySummary>,
    pub style: Option<crate::style::StyleSheet>,
    pub plots: BTreeMap<String, crate::plot::PlotSpec>,
}

pub fn render_latex_to_pdf(raw_tex: &str, cfg: &TypesetConfig) -> Vec<u8> {
    render_latex_to_pdf_with_extra_pages(raw_tex, cfg, Vec::new())
}

pub fn render_latex_to_pdf_with_extra_pages(
    raw_tex: &str,
    cfg: &TypesetConfig,
    extra_pages: Vec<(String, PdfCanvas)>,
) -> Vec<u8> {
    // 1. Expand user macros (\newcommand, \DeclareMathOperator)
    let macro_expanded = extract_and_expand_macros(raw_tex);

    // 2. Preprocess bundled packages (physics, siunitx, mhchem, acronyms, fancyhdr, colors, custom \newtheorem)
    let mut pkg_ctx = PackageContext::new();
    let expanded = preprocess_packages(&macro_expanded, &mut pkg_ctx);

    // 3. Extract document body
    let body_slice = extract_document_body(&expanded);

    // 4. Pass 1: Parse blocks, assign section/theorem/equation/figure/table numbers, and collect manual \bibitem
    let mut labels: BTreeMap<String, LabelMetadata> = BTreeMap::new();
    let mut toc_entries = Vec::new();
    let mut cite_map = BTreeMap::new();
    let mut all_bib = cfg.bib_entries.clone();
    for (idx, b) in all_bib.iter().enumerate() {
        cite_map.insert(b.key.clone(), idx + 1);
    }

    let blocks = parse_document_blocks(
        body_slice,
        &pkg_ctx,
        &mut labels,
        &mut toc_entries,
        &mut cite_map,
        &mut all_bib,
    );

    // 5. Pass 2 (Trial layout to determine exact page numbers & vertical coordinates for \pageref, \ref, \cref, \cite, \index, and \tableofcontents)
    let mut trial_engine = PageEngine::new(
        cfg,
        &pkg_ctx,
        labels.clone(),
        toc_entries.clone(),
        cite_map.clone(),
        all_bib.clone(),
        BTreeMap::new(),
        BTreeMap::new(),
    );
    trial_engine.typeset_all(&blocks);
    let resolved_labels = trial_engine.labels;
    let resolved_toc = trial_engine.toc;
    let resolved_bib_locs = trial_engine.bib_locations;
    let resolved_index_entries = trial_engine.index_entries;

    // 6. Pass 3 (Final layout with real printed page numbers and clickable PDF link annotations)
    let mut final_engine = PageEngine::new(
        cfg,
        &pkg_ctx,
        resolved_labels,
        resolved_toc,
        cite_map,
        all_bib,
        resolved_bib_locs,
        resolved_index_entries,
    );
    final_engine.typeset_all(&blocks);
    for (outline_title, canvas) in extra_pages {
        let p_idx = final_engine.pages.len();
        let h = canvas.height_pt;
        final_engine.pages.push(canvas);
        final_engine.toc.push(TocEntry {
            number: String::new(),
            title: outline_title,
            level: 1,
            page: p_idx + 1,
            y_pt: h,
        });
    }
    final_engine.finish()
}

fn extract_document_body(tex: &str) -> &str {
    let start = tex
        .find("\\begin{document}")
        .map(|i| i + "\\begin{document}".len())
        .unwrap_or(0);
    let end = tex[start..]
        .find("\\end{document}")
        .map(|i| start + i)
        .unwrap_or(tex.len());
    tex[start..end].trim()
}

fn parse_document_blocks(
    body: &str,
    pkg_ctx: &PackageContext,
    labels: &mut BTreeMap<String, LabelMetadata>,
    toc: &mut Vec<TocEntry>,
    cite_map: &mut BTreeMap<String, usize>,
    all_bib: &mut Vec<BibEntrySummary>,
) -> Vec<DocBlock> {
    let mut blocks = Vec::new();
    if pkg_ctx.twocolumn {
        blocks.push(DocBlock::ColumnMode(2));
    }

    let mut part_no = 0usize;
    let mut chap_no = 0usize;
    let mut sec_no = 0usize;
    let mut subsec_no = 0usize;
    let mut subsub_no = 0usize;
    let mut thm_no = 0usize;
    let mut eq_no = 0usize;
    let mut fig_no = 0usize;
    let mut tab_no = 0usize;

    let mut pos = 0usize;
    let mut para_buf = String::new();

    let flush_para = |buf: &mut String, out: &mut Vec<DocBlock>| {
        let t = buf.trim();
        if !t.is_empty() {
            out.push(DocBlock::Paragraph(t.to_string()));
        }
        buf.clear();
    };

    while pos < body.len() {
        let rest = &body[pos..];

        if rest.starts_with("\n\n") || rest.starts_with("\r\n\r\n") {
            flush_para(&mut para_buf, &mut blocks);
            while pos < body.len() && body.as_bytes()[pos].is_ascii_whitespace() {
                pos += 1;
            }
            continue;
        }

        if rest.starts_with("\\maketitle") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(DocBlock::MakeTitle);
            pos += "\\maketitle".len();
            continue;
        }

        if rest.starts_with("\\tableofcontents") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(DocBlock::TableOfContents);
            pos += "\\tableofcontents".len();
            continue;
        }

        if rest.starts_with("\\printindex") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(DocBlock::PrintIndex);
            pos += "\\printindex".len();
            continue;
        }

        if let Some(after_acl) = rest.strip_prefix("\\addcontentsline") {
            if let Some((_, a1)) = read_braced(after_acl.trim_start()) {
                if let Some((lvl_str, a2)) = read_braced(a1.trim_start()) {
                    if let Some((title, a3)) = read_braced(a2.trim_start()) {
                        let lvl = match lvl_str.trim() {
                            "chapter" | "part" => 0,
                            "section" => 1,
                            "subsection" => 2,
                            _ => 3,
                        };
                        toc.push(TocEntry {
                            number: String::new(),
                            title: clean_tex_text(&title),
                            level: lvl,
                            page: 1,
                            y_pt: 750.0,
                        });
                        pos = body.len() - a3.len();
                        continue;
                    }
                }
            }
        }

        if rest.starts_with("\\newpage") || rest.starts_with("\\clearpage") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(DocBlock::PageBreak);
            pos += if rest.starts_with("\\newpage") { 8 } else { 10 };
            continue;
        }

        if rest.starts_with("\\bigskip")
            || rest.starts_with("\\medskip")
            || rest.starts_with("\\smallskip")
        {
            flush_para(&mut para_buf, &mut blocks);
            let (pts, len) = if rest.starts_with("\\bigskip") {
                (14.0, 8)
            } else if rest.starts_with("\\medskip") {
                (8.0, 8)
            } else {
                (4.0, 10)
            };
            blocks.push(DocBlock::VSpace(pts));
            pos += len;
            continue;
        }

        if let Some(after_vs) = rest.strip_prefix("\\vspace") {
            let after_vs = after_vs.trim_start().trim_start_matches('*').trim_start();
            if let Some((dim, after)) = read_braced(after_vs) {
                flush_para(&mut para_buf, &mut blocks);
                blocks.push(DocBlock::VSpace(parse_tex_dimension(&dim, 10.0)));
                pos = body.len() - after.len();
                continue;
            }
        }

        if rest.starts_with("\\hrule") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(DocBlock::HRule {
                width_pt: None,
                height_pt: 0.6,
            });
            pos += 6;
            continue;
        }

        if rest.starts_with("\\phantomsection") || rest.starts_with("\\noindent") {
            pos += if rest.starts_with("\\phantomsection") {
                15
            } else {
                9
            };
            continue;
        }

        for skip_cmd in [
            "\\bibliographystyle",
            "\\bibliography",
            "\\addbibresource",
            "\\nocite",
            "\\linespread",
            "\\setlength",
        ] {
            if let Some(after_s) = rest.strip_prefix(skip_cmd) {
                pos += skip_cmd.len();
                let mut cur = after_s.trim_start();
                while let Some((_, next)) = read_braced(cur) {
                    pos = body.len() - next.len();
                    cur = next.trim_start();
                }
                break;
            }
        }
        if body.len() - pos != rest.len() {
            continue;
        }

        // \part{...}
        if let Some(after_cmd) = rest.strip_prefix("\\part") {
            let starred = after_cmd.starts_with('*');
            let after_cmd = after_cmd.trim_start_matches('*').trim_start();
            if let Some((title, after)) = read_braced(after_cmd) {
                flush_para(&mut para_buf, &mut blocks);
                if !starred {
                    part_no += 1;
                }
                let clean_t = clean_tex_text(&title);
                toc.push(TocEntry {
                    number: if starred {
                        String::new()
                    } else {
                        format!("Part {}", part_no)
                    },
                    title: clean_t.clone(),
                    level: 0,
                    page: 1,
                    y_pt: 750.0,
                });
                blocks.push(DocBlock::Part {
                    number: part_no.max(1),
                    title: clean_t,
                });
                pos = body.len() - after.len();
                continue;
            }
        }

        // \chapter, \section, \subsection, \subsubsection, \paragraph
        if let Some((level, starred, cmd_len)) = match_section_heading(rest) {
            let after_cmd = &rest[cmd_len..];
            if let Some((title, after)) = read_braced(after_cmd.trim_start()) {
                flush_para(&mut para_buf, &mut blocks);
                let clean_t = clean_tex_text(&title);
                let number = if starred || level == 4 {
                    None
                } else {
                    match level {
                        0 => {
                            chap_no += 1;
                            sec_no = 0;
                            subsec_no = 0;
                            Some(format!("Chapter {}", chap_no))
                        }
                        1 => {
                            sec_no += 1;
                            subsec_no = 0;
                            subsub_no = 0;
                            thm_no = 0;
                            eq_no = 0;
                            Some(format!("{}", sec_no))
                        }
                        2 => {
                            subsec_no += 1;
                            subsub_no = 0;
                            Some(format!("{}.{}", sec_no.max(1), subsec_no))
                        }
                        _ => {
                            subsub_no += 1;
                            Some(format!(
                                "{}.{}.{}",
                                sec_no.max(1),
                                subsec_no.max(1),
                                subsub_no
                            ))
                        }
                    }
                };

                // Check if immediately followed by \label{...}
                let mut trailing = after.trim_start();
                let mut sec_label = None;
                if let Some(after_lbl) = trailing.strip_prefix("\\label") {
                    if let Some((lbl_name, after_l)) = read_braced(after_lbl.trim_start()) {
                        let l_clean = lbl_name.trim().to_string();
                        labels.insert(
                            l_clean.clone(),
                            LabelMetadata {
                                kind_word: if level == 0 {
                                    "Chapter".to_string()
                                } else {
                                    "Section".to_string()
                                },
                                number: number.clone().unwrap_or_else(|| "1".to_string()),
                                name: clean_t.clone(),
                                page: 1,
                                y_pt: 750.0,
                            },
                        );
                        sec_label = Some(l_clean);
                        trailing = after_l;
                    }
                }

                if let Some(num) = &number {
                    toc.push(TocEntry {
                        number: num.clone(),
                        title: clean_t.clone(),
                        level,
                        page: 1,
                        y_pt: 750.0,
                    });
                }
                blocks.push(DocBlock::Section {
                    number,
                    title: clean_t,
                    level,
                    label: sec_label,
                });
                pos = body.len() - trailing.len();
                continue;
            }
        }

        // Display math $$ ... $$ or \[ ... \]
        if rest.starts_with("$$") {
            flush_para(&mut para_buf, &mut blocks);
            if let Some(end_idx) = rest[2..].find("$$") {
                let formula = rest[2..2 + end_idx].trim();
                if let Some(cd_body) = extract_inner_env(formula, "tikzcd") {
                    blocks.push(DocBlock::Figure {
                        image_path: None,
                        caption: None,
                        label: None,
                        inner_kind: FigureInner::TikzCd(cd_body.to_string()),
                    });
                } else {
                    blocks.push(DocBlock::DisplayMath {
                        formula: formula.to_string(),
                        eq_number: None,
                        label: None,
                    });
                }
                pos += 2 + end_idx + 2;
                continue;
            }
        }
        if rest.starts_with("\\[") {
            flush_para(&mut para_buf, &mut blocks);
            if let Some(end_idx) = rest[2..].find("\\]") {
                let formula = rest[2..2 + end_idx].trim();
                if let Some(cd_body) = extract_inner_env(formula, "tikzcd") {
                    blocks.push(DocBlock::Figure {
                        image_path: None,
                        caption: None,
                        label: None,
                        inner_kind: FigureInner::TikzCd(cd_body.to_string()),
                    });
                } else {
                    blocks.push(DocBlock::DisplayMath {
                        formula: formula.to_string(),
                        eq_number: None,
                        label: None,
                    });
                }
                pos += 2 + end_idx + 2;
                continue;
            }
        }

        // Standalone \includegraphics[...]{path}
        if let Some(after_ig) = rest.strip_prefix("\\includegraphics") {
            let (_, after_opt) = extract_optional_bracket(after_ig);
            if let Some((img_path, after)) = read_braced(after_opt.trim_start()) {
                flush_para(&mut para_buf, &mut blocks);
                blocks.push(DocBlock::Figure {
                    image_path: Some(img_path.trim().to_string()),
                    caption: None,
                    label: None,
                    inner_kind: FigureInner::Image,
                });
                pos = body.len() - after.len();
                continue;
            }
        }

        // Environments \begin{...}
        if let Some(after_begin) = rest.strip_prefix("\\begin") {
            if let Some((env_name, after_env_header)) = read_braced(after_begin.trim_start()) {
                let end_tag = format!("\\end{{{}}}", env_name);
                let content_start_offset = body.len() - after_env_header.len();
                if let Some(rel_end) = body[content_start_offset..].find(&end_tag) {
                    let env_body =
                        body[content_start_offset..content_start_offset + rel_end].trim();
                    let next_pos = content_start_offset + rel_end + end_tag.len();

                    // Check built-in or user-declared \newtheorem / \declaretheorem environments
                    let base_env = env_name.trim_end_matches('*');
                    let builtin_thm: Option<(String, TheoremStyleKind)> = match base_env {
                        "theorem" => Some(("Theorem".to_string(), TheoremStyleKind::Plain)),
                        "lemma" => Some(("Lemma".to_string(), TheoremStyleKind::Plain)),
                        "proposition" => Some(("Proposition".to_string(), TheoremStyleKind::Plain)),
                        "corollary" => Some(("Corollary".to_string(), TheoremStyleKind::Plain)),
                        "definition" => {
                            Some(("Definition".to_string(), TheoremStyleKind::Definition))
                        }
                        "example" => Some(("Example".to_string(), TheoremStyleKind::Definition)),
                        "remark" => Some(("Remark".to_string(), TheoremStyleKind::Remark)),
                        "claim" => Some(("Claim".to_string(), TheoremStyleKind::Remark)),
                        _ => pkg_ctx
                            .custom_theorems
                            .get(base_env)
                            .map(|spec| (spec.display_name.clone(), spec.style)),
                    };

                    if let Some((kind_word, style)) = builtin_thm {
                        flush_para(&mut para_buf, &mut blocks);
                        thm_no += 1;
                        let num_str = format!("{}.{}", sec_no.max(1), thm_no);
                        let (opt_title, after_title) = extract_optional_bracket(env_body);
                        let (lbl, clean_body) = extract_and_strip_label(after_title);
                        let title_clean = opt_title.map(|t| clean_tex_text(&t));
                        if let Some(l) = &lbl {
                            labels.insert(
                                l.clone(),
                                LabelMetadata {
                                    kind_word: kind_word.clone(),
                                    number: num_str.clone(),
                                    name: title_clean
                                        .clone()
                                        .unwrap_or_else(|| format!("{} {}", kind_word, num_str)),
                                    page: 1,
                                    y_pt: 750.0,
                                },
                            );
                        }
                        blocks.push(DocBlock::Theorem {
                            kind_label: format!("{} {}", kind_word, num_str),
                            style,
                            title: title_clean,
                            label: lbl,
                            body: clean_body,
                        });
                        pos = next_pos;
                        continue;
                    }

                    match env_name.as_str() {
                        "abstract" => {
                            flush_para(&mut para_buf, &mut blocks);
                            blocks.push(DocBlock::Abstract(env_body.to_string()));
                            pos = next_pos;
                            continue;
                        }
                        "proof" => {
                            flush_para(&mut para_buf, &mut blocks);
                            let (_, clean_body) = extract_and_strip_label(env_body);
                            blocks.push(DocBlock::Proof { body: clean_body });
                            pos = next_pos;
                            continue;
                        }
                        "tcolorbox" => {
                            flush_para(&mut para_buf, &mut blocks);
                            let (opt_kv, clean_body) = extract_optional_bracket(env_body);
                            let title = opt_kv.and_then(|kv| extract_kv_option(&kv, "title"));
                            blocks.push(DocBlock::TColorBox {
                                title,
                                body: clean_body.to_string(),
                            });
                            pos = next_pos;
                            continue;
                        }
                        "multicols" | "multicols*" => {
                            flush_para(&mut para_buf, &mut blocks);
                            if let Some((col_str, after_cols)) = read_braced(env_body) {
                                let n_cols = col_str.trim().parse::<usize>().unwrap_or(2).max(1);
                                let (preface, inner_col_body) =
                                    extract_optional_bracket(after_cols);
                                if let Some(pref) = preface {
                                    blocks.push(DocBlock::Paragraph(pref));
                                }
                                blocks.push(DocBlock::ColumnMode(n_cols));
                                let sub_blocks = parse_document_blocks(
                                    inner_col_body,
                                    pkg_ctx,
                                    labels,
                                    toc,
                                    cite_map,
                                    all_bib,
                                );
                                blocks.extend(sub_blocks);
                                blocks.push(DocBlock::ColumnMode(1));
                            }
                            pos = next_pos;
                            continue;
                        }
                        "equation" | "equation*" | "align" | "align*" => {
                            flush_para(&mut para_buf, &mut blocks);
                            let starred = env_name.ends_with('*');
                            let (lbl, clean_eq) = extract_and_strip_label(env_body);
                            let eq_number = if !starred {
                                eq_no += 1;
                                let n = format!("{}.{}", sec_no.max(1), eq_no);
                                if let Some(l) = &lbl {
                                    labels.insert(
                                        l.clone(),
                                        LabelMetadata {
                                            kind_word: "Equation".to_string(),
                                            number: n.clone(),
                                            name: format!("Equation ({})", n),
                                            page: 1,
                                            y_pt: 750.0,
                                        },
                                    );
                                }
                                Some(n)
                            } else {
                                None
                            };
                            blocks.push(DocBlock::DisplayMath {
                                formula: clean_eq,
                                eq_number,
                                label: lbl,
                            });
                            pos = next_pos;
                            continue;
                        }
                        "enumerate" | "itemize" | "description" => {
                            flush_para(&mut para_buf, &mut blocks);
                            let ordered = env_name == "enumerate";
                            let description = env_name == "description";
                            let (opt_cfg, list_body) = extract_optional_bracket(env_body);
                            let label_template =
                                opt_cfg.and_then(|kv| extract_kv_option(&kv, "label"));
                            let items = parse_list_items(list_body);
                            blocks.push(DocBlock::List {
                                ordered,
                                description,
                                label_template,
                                items,
                            });
                            pos = next_pos;
                            continue;
                        }
                        "tabular" | "tabular*" => {
                            flush_para(&mut para_buf, &mut blocks);
                            let (alignments, rows) =
                                parse_tabular_body(env_body, env_name == "tabular*");
                            blocks.push(DocBlock::Table {
                                caption: None,
                                label: None,
                                alignments,
                                rows,
                            });
                            pos = next_pos;
                            continue;
                        }
                        "table" | "table*" => {
                            flush_para(&mut para_buf, &mut blocks);
                            tab_no += 1;
                            let (caption, lbl) = extract_caption_and_label(env_body);
                            let num_str = format!("{}", tab_no);
                            let full_cap = caption.map(|c| format!("Table {}: {}", num_str, c));
                            if let Some(l) = &lbl {
                                labels.insert(
                                    l.clone(),
                                    LabelMetadata {
                                        kind_word: "Table".to_string(),
                                        number: num_str,
                                        name: full_cap
                                            .clone()
                                            .unwrap_or_else(|| "Table".to_string()),
                                        page: 1,
                                        y_pt: 750.0,
                                    },
                                );
                            }
                            let inner_tab = extract_inner_env(env_body, "tabular")
                                .or_else(|| extract_inner_env(env_body, "tabular*"))
                                .unwrap_or(env_body);
                            let (alignments, rows) = parse_tabular_body(inner_tab, false);
                            blocks.push(DocBlock::Table {
                                caption: full_cap,
                                label: lbl,
                                alignments,
                                rows,
                            });
                            pos = next_pos;
                            continue;
                        }
                        "figure" | "figure*" => {
                            flush_para(&mut para_buf, &mut blocks);
                            fig_no += 1;
                            let (caption, lbl) = extract_caption_and_label(env_body);
                            let num_str = format!("{}", fig_no);
                            let full_cap = caption.map(|c| format!("Figure {}: {}", num_str, c));
                            if let Some(l) = &lbl {
                                labels.insert(
                                    l.clone(),
                                    LabelMetadata {
                                        kind_word: "Figure".to_string(),
                                        number: num_str,
                                        name: full_cap
                                            .clone()
                                            .unwrap_or_else(|| "Figure".to_string()),
                                        page: 1,
                                        y_pt: 750.0,
                                    },
                                );
                            }
                            let (img_path, inner_kind) = if let Some(cd) =
                                extract_inner_env(env_body, "tikzcd")
                            {
                                (None, FigureInner::TikzCd(cd.to_string()))
                            } else if let Some(tikz) = extract_inner_env(env_body, "tikzpicture") {
                                if let Some(axis) = extract_inner_env(tikz, "axis") {
                                    (None, FigureInner::PgfPlots(axis.to_string()))
                                } else {
                                    (None, FigureInner::Tikz(tikz.to_string()))
                                }
                            } else if let Some(mmd) = extract_inner_env(env_body, "mermaid") {
                                (None, FigureInner::Mermaid(mmd.to_string()))
                            } else {
                                let p = extract_includegraphics_path(env_body);
                                (p, FigureInner::Image)
                            };
                            blocks.push(DocBlock::Figure {
                                image_path: img_path,
                                caption: full_cap,
                                label: lbl,
                                inner_kind,
                            });
                            pos = next_pos;
                            continue;
                        }
                        "tikzcd" => {
                            flush_para(&mut para_buf, &mut blocks);
                            blocks.push(DocBlock::Figure {
                                image_path: None,
                                caption: None,
                                label: None,
                                inner_kind: FigureInner::TikzCd(env_body.to_string()),
                            });
                            pos = next_pos;
                            continue;
                        }
                        "tikzpicture" => {
                            flush_para(&mut para_buf, &mut blocks);
                            let inner_kind = if let Some(axis) = extract_inner_env(env_body, "axis")
                            {
                                FigureInner::PgfPlots(axis.to_string())
                            } else {
                                FigureInner::Tikz(env_body.to_string())
                            };
                            blocks.push(DocBlock::Figure {
                                image_path: None,
                                caption: None,
                                label: None,
                                inner_kind,
                            });
                            pos = next_pos;
                            continue;
                        }
                        "axis" => {
                            flush_para(&mut para_buf, &mut blocks);
                            blocks.push(DocBlock::Figure {
                                image_path: None,
                                caption: None,
                                label: None,
                                inner_kind: FigureInner::PgfPlots(env_body.to_string()),
                            });
                            pos = next_pos;
                            continue;
                        }
                        "mermaid" => {
                            flush_para(&mut para_buf, &mut blocks);
                            blocks.push(DocBlock::Figure {
                                image_path: None,
                                caption: None,
                                label: None,
                                inner_kind: FigureInner::Mermaid(env_body.to_string()),
                            });
                            pos = next_pos;
                            continue;
                        }
                        "verbatim" | "lstlisting" | "minted" => {
                            flush_para(&mut para_buf, &mut blocks);
                            let (opt_cfg, code_body) = extract_optional_bracket(env_body);
                            let language =
                                opt_cfg.and_then(|kv| extract_kv_option(&kv, "language"));
                            blocks.push(DocBlock::CodeBlock {
                                language,
                                code: code_body.to_string(),
                            });
                            pos = next_pos;
                            continue;
                        }
                        "thebibliography" => {
                            flush_para(&mut para_buf, &mut blocks);
                            parse_thebibliography(env_body, cite_map, all_bib);
                            pos = next_pos;
                            continue;
                        }
                        _ => {}
                    }
                }
            }
        }

        if let Some(after_plot) = rest.strip_prefix("\\klxplot") {
            if let Some((plot_id, after)) = read_braced(after_plot.trim_start()) {
                flush_para(&mut para_buf, &mut blocks);
                blocks.push(DocBlock::Figure {
                    image_path: None,
                    caption: None,
                    label: None,
                    inner_kind: FigureInner::KlxPlot(plot_id.trim().to_string()),
                });
                pos = body.len() - after.len();
                continue;
            }
        }

        if let Some(after_cite) = rest.strip_prefix("\\cite") {
            if let Some((keys, _)) = read_braced(after_cite.trim_start()) {
                for k in keys.split(',') {
                    let kt = k.trim();
                    if !kt.is_empty() && !cite_map.contains_key(kt) {
                        let next_idx = cite_map.len() + 1;
                        cite_map.insert(kt.to_string(), next_idx);
                    }
                }
            }
        }

        let ch = rest.chars().next().unwrap();
        para_buf.push(ch);
        pos += ch.len_utf8();
    }

    flush_para(&mut para_buf, &mut blocks);
    blocks
}

fn parse_tex_dimension(dim: &str, em_pt: f64) -> f64 {
    let t = dim.trim();
    if let Some(v) = t.strip_suffix("pt") {
        v.trim().parse::<f64>().unwrap_or(8.0)
    } else if let Some(v) = t.strip_suffix("mm") {
        v.trim().parse::<f64>().unwrap_or(3.0) * 2.8346
    } else if let Some(v) = t.strip_suffix("cm") {
        v.trim().parse::<f64>().unwrap_or(0.5) * 28.346
    } else if let Some(v) = t.strip_suffix("in") {
        v.trim().parse::<f64>().unwrap_or(0.25) * 72.0
    } else if let Some(v) = t.strip_suffix("em") {
        v.trim().parse::<f64>().unwrap_or(1.0) * em_pt
    } else if let Some(v) = t.strip_suffix("ex") {
        v.trim().parse::<f64>().unwrap_or(1.0) * (em_pt * 0.5)
    } else {
        t.parse::<f64>().unwrap_or(8.0)
    }
}

fn extract_kv_option(kv_str: &str, key: &str) -> Option<String> {
    for part in kv_str.split(',') {
        if let Some((k, v)) = part.split_once('=') {
            if k.trim() == key {
                return Some(v.trim().trim_matches('{').trim_matches('}').to_string());
            }
        }
    }
    None
}

fn parse_tabular_body(body: &str, is_starred: bool) -> (Vec<char>, Vec<Vec<String>>) {
    let mut cursor = body.trim_start();
    if is_starred {
        if let Some((_, after_w)) = read_braced(cursor) {
            cursor = after_w.trim_start();
        }
    }
    let mut alignments = Vec::new();
    if let Some((align_spec, after_align)) = read_braced(cursor) {
        for ch in align_spec.chars() {
            if matches!(ch, 'l' | 'c' | 'r') {
                alignments.push(ch);
            }
        }
        cursor = after_align;
    }

    let mut rows = Vec::new();
    for raw_row in cursor.split("\\\\") {
        let cleaned = raw_row
            .replace("\\hline", "")
            .replace("\\toprule", "")
            .replace("\\midrule", "")
            .replace("\\bottomrule", "");
        let t = cleaned.trim();
        if t.is_empty() {
            continue;
        }
        let cells: Vec<String> = t.split('&').map(|c| clean_tex_text(c.trim())).collect();
        rows.push(cells);
    }

    (alignments, rows)
}

fn extract_caption_and_label(env_body: &str) -> (Option<String>, Option<String>) {
    let mut caption = None;
    for cmd in ["\\caption*", "\\caption"] {
        if let Some(pos) = env_body.find(cmd) {
            let after = &env_body[pos + cmd.len()..];
            if let Some((cap, _)) = read_braced(after.trim_start()) {
                caption = Some(clean_tex_text(&cap));
                break;
            }
        }
    }
    let (label, _) = extract_and_strip_label(env_body);
    (caption, label)
}

fn extract_inner_env<'a>(body: &'a str, env: &str) -> Option<&'a str> {
    let b_tag = format!("\\begin{{{}}}", env);
    let e_tag = format!("\\end{{{}}}", env);
    let start = body.find(&b_tag)? + b_tag.len();
    let end = body[start..].find(&e_tag)?;
    Some(body[start..start + end].trim())
}

fn extract_includegraphics_path(body: &str) -> Option<String> {
    let pos = body.find("\\includegraphics")?;
    let after = &body[pos + "\\includegraphics".len()..];
    let (_, after_opt) = extract_optional_bracket(after);
    let (path, _) = read_braced(after_opt.trim_start())?;
    Some(path.trim().to_string())
}

fn parse_thebibliography(
    body: &str,
    cite_map: &mut BTreeMap<String, usize>,
    all_bib: &mut Vec<BibEntrySummary>,
) {
    let mut cursor = body.trim_start();
    if let Some((_, after_w)) = read_braced(cursor) {
        cursor = after_w;
    }
    for part in cursor.split("\\bibitem") {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        let (_, after_opt) = extract_optional_bracket(t);
        if let Some((key, rest)) = read_braced(after_opt.trim_start()) {
            let k = key.trim().to_string();
            let idx = *cite_map
                .entry(k.clone())
                .or_insert_with(|| all_bib.len() + 1);
            if !all_bib.iter().any(|b| b.key == k) {
                all_bib.push(BibEntrySummary {
                    key: k,
                    index: idx,
                    author: clean_tex_text(rest.trim()),
                    title: String::new(),
                    venue: String::new(),
                    year: String::new(),
                    url: None,
                });
            }
        }
    }
}

fn match_section_heading(s: &str) -> Option<(u8, bool, usize)> {
    for (prefix, lvl) in [
        ("\\chapter*", (0, true)),
        ("\\chapter", (0, false)),
        ("\\subsubsection*", (3, true)),
        ("\\subsubsection", (3, false)),
        ("\\subsection*", (2, true)),
        ("\\subsection", (2, false)),
        ("\\section*", (1, true)),
        ("\\section", (1, false)),
        ("\\paragraph*", (4, true)),
        ("\\paragraph", (4, false)),
    ] {
        if s.starts_with(prefix) {
            return Some((lvl.0, lvl.1, prefix.len()));
        }
    }
    None
}

fn extract_optional_bracket(s: &str) -> (Option<String>, &str) {
    let trimmed = s.trim_start();
    if trimmed.starts_with('[') {
        if let Some(close) = trimmed.find(']') {
            return (
                Some(trimmed[1..close].trim().to_string()),
                trimmed[close + 1..].trim_start(),
            );
        }
    }
    (None, trimmed)
}

fn extract_and_strip_label(s: &str) -> (Option<String>, String) {
    let mut label = None;
    let mut out = s.to_string();
    while let Some(pos) = out.find("\\label") {
        let after = &out[pos + "\\label".len()..];
        if let Some((lbl, rest)) = read_braced(after.trim_start()) {
            if label.is_none() {
                label = Some(lbl.trim().to_string());
            }
            let end_idx = out.len() - rest.len();
            out.replace_range(pos..end_idx, "");
        } else {
            break;
        }
    }
    (label, out.trim().to_string())
}

fn parse_list_items(body: &str) -> Vec<(Option<String>, String)> {
    let mut items = Vec::new();
    let mut cursor = 0usize;
    let mut item_positions = Vec::new();
    let mut depth = 0i32;
    let bytes = body.as_bytes();

    while cursor < bytes.len() {
        if bytes[cursor] == b'\\' {
            if body[cursor..].starts_with("\\begin{") {
                depth += 1;
                cursor += 7;
                continue;
            }
            if body[cursor..].starts_with("\\end{") {
                depth = (depth - 1).max(0);
                cursor += 5;
                continue;
            }
            if depth == 0 && body[cursor..].starts_with("\\item") {
                let after_item = cursor + 5;
                if after_item >= bytes.len() || !bytes[after_item].is_ascii_alphabetic() {
                    item_positions.push(cursor);
                    cursor = after_item;
                    continue;
                }
            }
        }
        cursor += 1;
    }

    for (idx, &start_pos) in item_positions.iter().enumerate() {
        let end_pos = item_positions.get(idx + 1).copied().unwrap_or(body.len());
        let raw_item = body[start_pos + 5..end_pos].trim();
        let (opt_tag, rest) = extract_optional_bracket(raw_item);
        let cleaned = flatten_nested_lists(rest);
        items.push((opt_tag, cleaned));
    }

    items
}

fn flatten_nested_lists(s: &str) -> String {
    let out = s
        .replace("\\begin{itemize}", "")
        .replace("\\end{itemize}", "")
        .replace("\\begin{enumerate}", "")
        .replace("\\end{enumerate}", "")
        .replace("\\par\\noindent", " — ");
    let mut parts = Vec::new();
    for (i, seg) in out.split("\\item").enumerate() {
        let t = seg.trim();
        if t.is_empty() {
            continue;
        }
        if i == 0 {
            parts.push(t.to_string());
        } else {
            parts.push(format!("  • {}", t));
        }
    }
    parts.join("   ")
}

struct PageEngine<'a> {
    cfg: &'a TypesetConfig,
    pkg_ctx: &'a PackageContext,
    pub labels: BTreeMap<String, LabelMetadata>,
    pub toc: Vec<TocEntry>,
    cite_map: BTreeMap<String, usize>,
    bib_entries: Vec<BibEntrySummary>,
    pub bib_locations: BTreeMap<String, (usize, f64)>,
    pub index_entries: BTreeMap<String, Vec<(usize, f64)>>,
    pages: Vec<PdfCanvas>,
    page_w: f64,
    page_h: f64,
    margin_l: f64,
    margin_r: f64,
    margin_t: f64,
    margin_b: f64,
    cursor_y: f64,
    col_top_y: f64,
    num_cols: usize,
    cur_col: usize,
    col_gap: f64,
    base_size: f64,
    current_section: String,
    footnote_counter: usize,
    page_footnotes: Vec<(usize, String)>,
    pending_footnotetext: Option<String>,
}

impl<'a> PageEngine<'a> {
    fn new(
        cfg: &'a TypesetConfig,
        pkg_ctx: &'a PackageContext,
        labels: BTreeMap<String, LabelMetadata>,
        toc: Vec<TocEntry>,
        cite_map: BTreeMap<String, usize>,
        bib_entries: Vec<BibEntrySummary>,
        bib_locations: BTreeMap<String, (usize, f64)>,
        index_entries: BTreeMap<String, Vec<(usize, f64)>>,
    ) -> Self {
        let page_w = 595.28;
        let page_h = 841.89;
        let (margin_l, margin_r, margin_t, margin_b) = cfg.preset.margins();
        let base_size = cfg.preset.base_font_size();
        let mut engine = Self {
            cfg,
            pkg_ctx,
            labels,
            toc,
            cite_map,
            bib_entries,
            bib_locations,
            index_entries,
            pages: Vec::new(),
            page_w,
            page_h,
            margin_l,
            margin_r,
            margin_t,
            margin_b,
            cursor_y: page_h - margin_t,
            col_top_y: page_h - margin_t,
            num_cols: 1,
            cur_col: 0,
            col_gap: 18.0,
            base_size,
            current_section: String::new(),
            footnote_counter: 0,
            page_footnotes: Vec::new(),
            pending_footnotetext: None,
        };
        engine.new_page();
        engine
    }

    fn current_page_no(&self) -> usize {
        self.pages.len()
    }

    fn full_content_width(&self) -> f64 {
        self.page_w - self.margin_l - self.margin_r
    }

    fn active_col_width(&self) -> f64 {
        if self.num_cols <= 1 {
            self.full_content_width()
        } else {
            let total_gaps = self.col_gap * ((self.num_cols - 1) as f64);
            (self.full_content_width() - total_gaps) / (self.num_cols as f64)
        }
    }

    fn active_col_x(&self) -> f64 {
        self.margin_l + (self.cur_col as f64) * (self.active_col_width() + self.col_gap)
    }

    fn current_canvas(&mut self) -> &mut PdfCanvas {
        self.pages.last_mut().unwrap()
    }

    fn record_label_page(&mut self, lbl: &Option<String>) {
        if let Some(l) = lbl {
            let pno = self.current_page_no();
            let target_y = (self.cursor_y + 22.0).min(self.page_h - 36.0);
            if let Some(meta) = self.labels.get_mut(l) {
                meta.page = pno;
                meta.y_pt = target_y;
            }
        }
    }

    fn flush_page_footnotes(&mut self) {
        if self.page_footnotes.is_empty() {
            return;
        }
        let notes = std::mem::take(&mut self.page_footnotes);
        let fn_size = 8.2;
        let line_h = fn_size * 1.28;
        let mut fn_y = self.margin_b + (notes.len() as f64) * line_h + 4.0;
        let ml = self.margin_l;

        {
            let canvas = self.current_canvas();
            canvas.set_stroke_rgb(0.65, 0.70, 0.78);
            canvas.draw_line(ml, fn_y + 4.0, ml + 140.0, fn_y + 4.0, 0.45);
            canvas.set_stroke_rgb(0.05, 0.07, 0.12);
        }

        for (num, text) in notes {
            let clean = clean_tex_text(&text);
            let line = format!("[{}] {}", num, clean);
            self.current_canvas()
                .draw_text(ml, fn_y - line_h + 3.0, FontId::Roman, fn_size, &line);
            fn_y -= line_h;
        }
    }

    fn new_page(&mut self) {
        if !self.pages.is_empty() {
            self.flush_page_footnotes();
        }

        let page_no = self.pages.len() + 1;
        let mut canvas = PdfCanvas::new(self.page_w, self.page_h);
        if self.cfg.dark_mode {
            canvas.enable_dark_mode();
        }
        if let Some(sheet) = &self.cfg.style {
            let theme = sheet.resolved_pdf_theme(self.cfg.dark_mode);
            canvas.apply_page_theme(theme.page_bg, theme.page_fg);
        }
        let expand_thepage =
            |s: &str| clean_tex_text(&s.replace("\\thepage", &page_no.to_string()));

        // Running Header (fancyhdr or default on page >= 2)
        let has_custom_head = self.pkg_ctx.lhead.is_some()
            || self.pkg_ctx.chead.is_some()
            || self.pkg_ctx.rhead.is_some();
        if page_no >= 2 || has_custom_head {
            let header_y = self.page_h - self.margin_t + 22.0;
            canvas.set_fill_rgb(0.35, 0.40, 0.48);

            let lh = self
                .pkg_ctx
                .lhead
                .as_deref()
                .map(expand_thepage)
                .unwrap_or_else(|| self.cfg.title.clone());
            canvas.draw_text(self.margin_l, header_y, FontId::Italic, 8.5, &lh);

            if let Some(ch_raw) = &self.pkg_ctx.chead {
                let ch = expand_thepage(ch_raw);
                let cb = encode_win_ansi(&ch);
                let cw = str_width_pt(&cb, FontId::Roman, 8.5);
                canvas.draw_raw_bytes((self.page_w - cw) * 0.5, header_y, FontId::Roman, 8.5, &cb);
            }

            let rh = self
                .pkg_ctx
                .rhead
                .as_deref()
                .map(expand_thepage)
                .unwrap_or_else(|| self.current_section.clone());
            if !rh.is_empty() {
                let sec_bytes = encode_win_ansi(&rh);
                let sw = str_width_pt(&sec_bytes, FontId::Roman, 8.5);
                canvas.draw_raw_bytes(
                    self.page_w - self.margin_r - sw,
                    header_y,
                    FontId::Roman,
                    8.5,
                    &sec_bytes,
                );
            }
            canvas.set_stroke_rgb(0.78, 0.82, 0.87);
            canvas.draw_line(
                self.margin_l,
                header_y - 5.0,
                self.page_w - self.margin_r,
                header_y - 5.0,
                0.4,
            );
        }

        // Running Footer (fancyhdr or default page number)
        let footer_y = self.margin_b - 24.0;
        canvas.set_fill_rgb(0.30, 0.35, 0.42);
        if let Some(lf_raw) = &self.pkg_ctx.lfoot {
            let lf = expand_thepage(lf_raw);
            canvas.draw_text(self.margin_l, footer_y, FontId::Roman, 8.5, &lf);
        }
        let cf = self
            .pkg_ctx
            .cfoot
            .as_deref()
            .map(expand_thepage)
            .unwrap_or_else(|| format!("— {} —", page_no));
        let p_bytes = encode_win_ansi(&cf);
        let pw = str_width_pt(&p_bytes, FontId::Roman, 9.0);
        canvas.draw_raw_bytes(
            (self.page_w - pw) * 0.5,
            footer_y,
            FontId::Roman,
            9.0,
            &p_bytes,
        );

        if let Some(rf_raw) = &self.pkg_ctx.rfoot {
            let rf = expand_thepage(rf_raw);
            let rb = encode_win_ansi(&rf);
            let rw = str_width_pt(&rb, FontId::Roman, 8.5);
            canvas.draw_raw_bytes(
                self.page_w - self.margin_r - rw,
                footer_y,
                FontId::Roman,
                8.5,
                &rb,
            );
        }

        canvas.set_fill_rgb(0.05, 0.07, 0.12);
        canvas.set_stroke_rgb(0.05, 0.07, 0.12);

        self.pages.push(canvas);
        self.cursor_y = self.page_h - self.margin_t;
        self.col_top_y = self.cursor_y;
        self.cur_col = 0;
    }

    fn effective_bottom_limit(&self) -> f64 {
        let fn_reserve = if self.page_footnotes.is_empty() {
            0.0
        } else {
            (self.page_footnotes.len() as f64) * 11.5 + 14.0
        };
        self.margin_b + fn_reserve
    }

    fn ensure_space(&mut self, needed_pt: f64) {
        if self.cursor_y - needed_pt < self.effective_bottom_limit() {
            if self.num_cols > 1 && self.cur_col + 1 < self.num_cols {
                self.cur_col += 1;
                self.cursor_y = self.col_top_y;
            } else {
                self.new_page();
            }
        }
    }

    fn typeset_all(&mut self, blocks: &[DocBlock]) {
        let has_maketitle = blocks.iter().any(|b| matches!(b, DocBlock::MakeTitle));
        if !has_maketitle {
            self.render_title_banner();
        }

        let mut toc_cursor = 0usize;
        let mut explicit_printindex = false;

        for block in blocks {
            match block {
                DocBlock::MakeTitle => self.render_title_banner(),
                DocBlock::TableOfContents => self.render_toc(),
                DocBlock::PrintIndex => {
                    explicit_printindex = true;
                    self.render_subject_index();
                }
                DocBlock::PageBreak => self.new_page(),
                DocBlock::ColumnMode(cols) => {
                    self.num_cols = (*cols).max(1);
                    self.cur_col = 0;
                    self.col_top_y = self.cursor_y;
                }
                DocBlock::VSpace(pts) => {
                    self.cursor_y -= *pts;
                }
                DocBlock::HRule {
                    width_pt,
                    height_pt,
                } => {
                    self.ensure_space(*height_pt + 8.0);
                    let w = width_pt.unwrap_or_else(|| self.active_col_width());
                    let x = self.active_col_x();
                    let y = self.cursor_y;
                    self.current_canvas().fill_rect(x, y, w, *height_pt);
                    self.cursor_y -= *height_pt + 8.0;
                }
                DocBlock::Abstract(text) => {
                    self.render_abstract(text);
                }
                DocBlock::Part { number, title } => {
                    self.ensure_space(52.0);
                    let pno = self.current_page_no();
                    let target_y = (self.cursor_y + 18.0).min(self.page_h - 36.0);
                    if let Some(entry) = self.toc.get_mut(toc_cursor) {
                        entry.page = pno;
                        entry.y_pt = target_y;
                        toc_cursor += 1;
                    }
                    self.cursor_y -= 18.0;
                    let label = format!("PART {} — {}", number, title.to_uppercase());
                    self.current_canvas().set_fill_rgb(0.12, 0.25, 0.55);
                    self.draw_centered_line(&label, FontId::Bold, self.base_size + 4.0);
                    self.current_canvas().set_fill_rgb(0.05, 0.07, 0.12);
                    self.cursor_y -= 12.0;
                }
                DocBlock::Section {
                    number,
                    title,
                    level,
                    label,
                } => {
                    self.ensure_space(36.0);
                    self.record_label_page(label);
                    if number.is_some() {
                        let pno = self.current_page_no();
                        let target_y = (self.cursor_y + 18.0).min(self.page_h - 36.0);
                        if let Some(entry) = self.toc.get_mut(toc_cursor) {
                            entry.page = pno;
                            entry.y_pt = target_y;
                            toc_cursor += 1;
                        }
                    }
                    self.cursor_y -= match level {
                        0 => 18.0,
                        1 => 14.0,
                        2 => 10.0,
                        _ => 7.0,
                    };
                    let heading_size = match level {
                        0 => self.base_size + 5.0,
                        1 => self.base_size + 3.2,
                        2 => self.base_size + 1.6,
                        3 => self.base_size + 0.6,
                        _ => self.base_size,
                    };
                    let full_heading = match number {
                        Some(n) if *level == 0 => format!("{} — {}", n, title),
                        Some(n) => format!("{}.  {}", n, title),
                        None => title.clone(),
                    };
                    if *level <= 1 {
                        self.current_section = full_heading.clone();
                    }
                    let x = self.active_col_x();
                    let y = self.cursor_y;
                    let cw = self.active_col_width();
                    self.current_canvas().draw_text(
                        x,
                        y,
                        FontId::Bold,
                        heading_size,
                        &full_heading,
                    );
                    if *level <= 1 {
                        let line_y = y - 4.5;
                        self.current_canvas().set_stroke_rgb(0.82, 0.85, 0.90);
                        self.current_canvas()
                            .draw_line(x, line_y, x + cw, line_y, 0.5);
                        self.current_canvas().set_stroke_rgb(0.05, 0.07, 0.12);
                    }
                    self.cursor_y -= heading_size * 1.45;
                }
                DocBlock::Theorem {
                    kind_label,
                    style,
                    title,
                    label,
                    body,
                } => {
                    self.record_label_page(label);
                    self.render_theorem_box(
                        kind_label,
                        *style,
                        title.as_deref(),
                        label.as_deref(),
                        body,
                    );
                }
                DocBlock::Proof { body } => {
                    self.render_proof_block(body);
                }
                DocBlock::TColorBox { title, body } => {
                    self.render_tcolorbox(title.as_deref(), body);
                }
                DocBlock::DisplayMath {
                    formula,
                    eq_number,
                    label,
                } => {
                    self.record_label_page(label);
                    self.render_display_math(formula, eq_number.as_deref());
                }
                DocBlock::List {
                    ordered,
                    description,
                    label_template,
                    items,
                } => {
                    self.render_list(*ordered, *description, label_template.as_deref(), items);
                }
                DocBlock::Table {
                    caption,
                    label,
                    alignments,
                    rows,
                } => {
                    self.record_label_page(label);
                    self.render_table(caption.as_deref(), alignments, rows);
                }
                DocBlock::Figure {
                    image_path,
                    caption,
                    label,
                    inner_kind,
                } => {
                    self.record_label_page(label);
                    self.render_figure(image_path.as_deref(), caption.as_deref(), inner_kind);
                }
                DocBlock::CodeBlock { language, code } => {
                    self.render_code_block(language.as_deref(), code);
                }
                DocBlock::Paragraph(text) => {
                    let atoms = self.tokenize_inline_atoms(text, FontId::Roman, self.base_size);
                    let x = self.active_col_x();
                    let w = self.active_col_width();
                    self.typeset_inline_atoms(&atoms, x, w, self.base_size * 1.42);
                    self.cursor_y -= 6.0;
                }
            }
        }

        if !self.bib_entries.is_empty() {
            self.render_bibliography();
        }
        if !explicit_printindex && !self.index_entries.is_empty() {
            self.render_subject_index();
        }
        self.flush_page_footnotes();
    }

    fn render_title_banner(&mut self) {
        self.cursor_y -= 6.0;
        let title_size = self.base_size + 5.5;
        self.draw_centered_line(&self.cfg.title, FontId::Bold, title_size);
        self.cursor_y -= 6.0;

        let author_line = if self.cfg.anonymize {
            "Anonymous Submission (Double-Blind Review)".to_string()
        } else {
            self.cfg.authors.join("   •   ")
        };
        self.current_canvas().set_fill_rgb(0.22, 0.27, 0.35);
        self.draw_centered_line(&author_line, FontId::Roman, self.base_size + 0.5);

        self.cursor_y -= 6.0;
        let rule_y = self.cursor_y;
        let margin_l = self.margin_l;
        let rule_x2 = self.page_w - self.margin_r;
        let canvas = self.current_canvas();
        canvas.set_stroke_rgb(0.20, 0.35, 0.65);
        canvas.draw_line(margin_l + 40.0, rule_y, rule_x2 - 40.0, rule_y, 0.8);
        canvas.set_fill_rgb(0.05, 0.07, 0.12);
        canvas.set_stroke_rgb(0.05, 0.07, 0.12);
        self.cursor_y -= 14.0;

        // Render Multi-Prover Formalization Coverage Progress Bar if present
        if !self.cfg.anonymize {
            if let Some(cov) = &self.pkg_ctx.formal_coverage {
                let bar_box_w = self.full_content_width() - 32.0;
                let bar_box_x = self.margin_l + 16.0;
                let bar_box_h = 22.0;
                let bar_box_y = self.cursor_y - bar_box_h + 6.0;

                let canvas = self.current_canvas();
                canvas.set_fill_rgb(0.955, 0.972, 0.992);
                canvas.fill_rect(bar_box_x, bar_box_y, bar_box_w, bar_box_h);
                canvas.set_stroke_rgb(0.75, 0.82, 0.92);
                canvas.stroke_rect(bar_box_x, bar_box_y, bar_box_w, bar_box_h, 0.5);

                // Progress bar track
                let track_x = bar_box_x + 8.0;
                let track_y = bar_box_y + 7.0;
                let track_w = 88.0;
                let track_h = 8.0;
                canvas.set_fill_rgb(0.84, 0.88, 0.94);
                canvas.fill_rect(track_x, track_y, track_w, track_h);

                // Progress fill
                let fill_w = track_w * ((cov.pct.min(100) as f64) / 100.0);
                if cov.pct >= 80 {
                    canvas.set_fill_rgb(0.08, 0.58, 0.32);
                } else {
                    canvas.set_fill_rgb(0.18, 0.44, 0.88);
                }
                canvas.fill_rect(track_x, track_y, fill_w, track_h);

                let label_txt = if cov.provers.is_empty() {
                    format!("Formalization Coverage: {}% ({})", cov.pct, cov.summary)
                } else {
                    format!(
                        "Formalization Coverage: {}% ({})  |  Provers: {}",
                        cov.pct, cov.summary, cov.provers
                    )
                };
                canvas.set_fill_rgb(0.10, 0.18, 0.34);
                canvas.draw_text(
                    track_x + track_w + 10.0,
                    bar_box_y + 7.5,
                    FontId::Bold,
                    7.8,
                    &label_txt,
                );
                canvas.set_fill_rgb(0.05, 0.07, 0.12);
                canvas.set_stroke_rgb(0.05, 0.07, 0.12);

                self.cursor_y -= bar_box_h + 8.0;
            }
        }

        self.cursor_y -= 4.0;
        self.col_top_y = self.cursor_y;
    }

    fn render_abstract(&mut self, text: &str) {
        self.ensure_space(48.0);
        self.draw_centered_line("Abstract", FontId::Bold, self.base_size);
        self.cursor_y -= 2.0;
        let indent = 24.0;
        let abs_size = self.base_size - 0.8;
        let atoms = self.tokenize_inline_atoms(text, FontId::Roman, abs_size);
        let x = self.active_col_x() + indent;
        let w = (self.active_col_width() - indent * 2.0).max(120.0);
        self.typeset_inline_atoms(&atoms, x, w, abs_size * 1.35);
        self.cursor_y -= 12.0;
    }

    fn draw_centered_line(&mut self, text: &str, font: FontId, size_pt: f64) {
        let max_w = self.active_col_width();
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut current_line = String::new();

        for w in words {
            let candidate = if current_line.is_empty() {
                w.to_string()
            } else {
                format!("{} {}", current_line, w)
            };
            let cw = str_width_pt(&encode_win_ansi(&candidate), font, size_pt);
            if cw > max_w && !current_line.is_empty() {
                self.emit_single_centered(&current_line, font, size_pt);
                current_line = w.to_string();
            } else {
                current_line = candidate;
            }
        }
        if !current_line.is_empty() {
            self.emit_single_centered(&current_line, font, size_pt);
        }
    }

    fn emit_single_centered(&mut self, line: &str, font: FontId, size_pt: f64) {
        self.ensure_space(size_pt * 1.4);
        let bytes = encode_win_ansi(line);
        let lw = str_width_pt(&bytes, font, size_pt);
        let x = self.active_col_x() + ((self.active_col_width() - lw) * 0.5).max(0.0);
        let y = self.cursor_y;
        self.current_canvas()
            .draw_raw_bytes(x, y, font, size_pt, &bytes);
        self.cursor_y -= size_pt * 1.38;
    }

    fn render_toc(&mut self) {
        if self.toc.is_empty() {
            return;
        }
        self.ensure_space(48.0);
        let x = self.active_col_x();
        let y = self.cursor_y;
        let sz = self.base_size + 2.5;
        self.current_canvas()
            .draw_text(x, y, FontId::Bold, sz, "Contents");
        self.cursor_y -= sz * 1.5;

        let entries = self.toc.clone();
        for entry in entries {
            self.ensure_space(self.base_size * 1.4);
            let indent = (entry.level.saturating_sub(1) as f64) * 14.0;
            let font = if entry.level <= 1 {
                FontId::Bold
            } else {
                FontId::Roman
            };
            let prefix = if entry.number.is_empty() {
                entry.title.clone()
            } else {
                format!("{}   {}", entry.number, entry.title)
            };
            let lx = self.active_col_x() + indent;
            let ly = self.cursor_y;
            let bs = self.base_size;
            let cw = self.active_col_width();
            let page_str = entry.page.to_string();
            let pw = str_width_pt(&encode_win_ansi(&page_str), font, bs);
            let right_x = self.active_col_x() + cw - pw;

            let canvas = self.current_canvas();
            canvas.draw_text(lx, ly, font, bs, &prefix);
            canvas.draw_text(right_x, ly, font, bs, &page_str);
            canvas.add_link(
                lx,
                ly - 2.5,
                right_x + pw,
                ly + bs * 0.90,
                PdfLinkTarget::InternalPage {
                    page_idx: entry.page.saturating_sub(1),
                    y_pt: entry.y_pt,
                },
            );
            self.cursor_y -= bs * 1.35;
        }
        self.cursor_y -= 10.0;
    }

    fn render_theorem_box(
        &mut self,
        kind_label: &str,
        style: TheoremStyleKind,
        title: Option<&str>,
        label: Option<&str>,
        body: &str,
    ) {
        let header_prefix = match title {
            Some(t) => format!("{} ({}). ", kind_label, t),
            None => format!("{}. ", kind_label),
        };

        let (header_font, body_font, bg_rgb, accent_rgb) = match style {
            TheoremStyleKind::Plain => (
                FontId::Bold,
                FontId::Italic,
                (0.973, 0.980, 0.988),
                (0.145, 0.388, 0.922),
            ),
            TheoremStyleKind::Definition => (
                FontId::Bold,
                FontId::Roman,
                (0.965, 0.988, 0.978),
                (0.055, 0.580, 0.450),
            ),
            TheoremStyleKind::Remark => (
                FontId::Italic,
                FontId::Roman,
                (0.982, 0.984, 0.988),
                (0.520, 0.580, 0.680),
            ),
        };

        let formal_badge = label
            .and_then(|l| self.pkg_ctx.formal_badges.get(l))
            .cloned();
        let badge_extra_h = if formal_badge.is_some() { 16.0 } else { 0.0 };

        let mut atoms = self.tokenize_inline_atoms(&header_prefix, header_font, self.base_size);
        atoms.extend(self.tokenize_inline_atoms(body, body_font, self.base_size));

        let cw = self.active_col_width();
        let inner_w = cw - 20.0;
        let lines = self.break_atoms_into_lines(&atoms, inner_w);
        let box_h: f64 = lines.iter().map(|l| l.height).sum::<f64>() + 14.0 + badge_extra_h;

        self.ensure_space(box_h + 10.0);
        let box_top = self.cursor_y + self.base_size * 0.85;
        let box_bottom = box_top - box_h;
        let col_x = self.active_col_x();

        {
            let canvas = self.current_canvas();
            canvas.set_fill_rgb(bg_rgb.0, bg_rgb.1, bg_rgb.2);
            canvas.fill_rect(col_x, box_bottom, cw, box_h);
            canvas.set_fill_rgb(accent_rgb.0, accent_rgb.1, accent_rgb.2);
            canvas.fill_rect(col_x, box_bottom, 2.6, box_h);

            if let Some(fb) = &formal_badge {
                let (pill_bg, pill_fg) =
                    if fb.status.contains("sorry") || fb.status.contains("Admitted") {
                        ((0.99, 0.93, 0.82), (0.62, 0.30, 0.04))
                    } else if fb.status.contains("axiom") {
                        ((0.91, 0.92, 0.99), (0.24, 0.22, 0.68))
                    } else {
                        ((0.86, 0.96, 0.90), (0.06, 0.42, 0.20))
                    };
                let pill_text = format!("[{} | {}] {}", fb.prover, fb.status, fb.decl);
                let pw = (str_width_pt(&encode_win_ansi(&pill_text), FontId::Mono, 7.2) + 12.0)
                    .min(cw - 16.0);
                let px = col_x + cw - pw - 6.0;
                let py = box_bottom + 4.0;
                canvas.set_fill_rgb(pill_bg.0, pill_bg.1, pill_bg.2);
                canvas.fill_rect(px, py, pw, 12.5);
                canvas.set_fill_rgb(pill_fg.0, pill_fg.1, pill_fg.2);
                canvas.draw_text(px + 5.0, py + 3.5, FontId::Mono, 7.2, &pill_text);
            }

            canvas.set_fill_rgb(0.05, 0.07, 0.12);
        }

        let inner_x = col_x + 11.0;
        self.render_broken_lines(&lines, inner_x, inner_w);
        self.cursor_y = box_bottom - 10.0;
    }

    fn render_tcolorbox(&mut self, title: Option<&str>, body: &str) {
        let atoms = self.tokenize_inline_atoms(body, FontId::Roman, self.base_size);
        let cw = self.active_col_width();
        let inner_w = cw - 22.0;
        let lines = self.break_atoms_into_lines(&atoms, inner_w);
        let title_h = if title.is_some() { 20.0 } else { 0.0 };
        let body_h: f64 = lines.iter().map(|l| l.height).sum::<f64>() + 14.0;
        let total_h = title_h + body_h;

        self.ensure_space(total_h + 12.0);
        let col_x = self.active_col_x();
        let box_top = self.cursor_y + self.base_size * 0.85;
        let box_bottom = box_top - total_h;
        let bs = self.base_size;

        {
            let canvas = self.current_canvas();
            canvas.set_fill_rgb(0.965, 0.976, 0.992);
            canvas.fill_rect(col_x, box_bottom, cw, total_h);
            canvas.set_stroke_rgb(0.18, 0.36, 0.68);
            canvas.stroke_rect(col_x, box_bottom, cw, total_h, 0.9);
            if let Some(t) = title {
                canvas.set_fill_rgb(0.18, 0.36, 0.68);
                canvas.fill_rect(col_x, box_top - title_h, cw, title_h);
                canvas.set_fill_rgb(1.0, 1.0, 1.0);
                canvas.draw_text(
                    col_x + 9.0,
                    box_top - title_h + 5.5,
                    FontId::Bold,
                    bs,
                    &clean_tex_text(t),
                );
            }
            canvas.set_fill_rgb(0.05, 0.07, 0.12);
            canvas.set_stroke_rgb(0.05, 0.07, 0.12);
        }

        self.cursor_y -= title_h;
        self.render_broken_lines(&lines, col_x + 11.0, inner_w);
        self.cursor_y = box_bottom - 10.0;
    }

    fn render_proof_block(&mut self, body: &str) {
        let mut atoms = self.tokenize_inline_atoms("Proof. ", FontId::Italic, self.base_size);
        atoms.extend(self.tokenize_inline_atoms(body, FontId::Roman, self.base_size));

        let col_x = self.active_col_x();
        let cw = self.active_col_width();
        let lines = self.break_atoms_into_lines(&atoms, cw);
        self.render_broken_lines(&lines, col_x, cw);

        let qed_size = 5.5;
        let qed_x = self.active_col_x() + self.active_col_width() - qed_size;
        let qed_y = self.cursor_y + self.base_size * 1.15;
        self.current_canvas()
            .stroke_rect(qed_x, qed_y, qed_size, qed_size, 0.75);
        self.cursor_y -= 6.0;
    }

    fn render_display_math(&mut self, formula: &str, eq_number: Option<&str>) {
        let rows: Vec<&str> = formula
            .split("\\\\")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();

        self.cursor_y -= 4.0;
        for (idx, row) in rows.iter().enumerate() {
            let cleaned_row = row.replace('&', " ");
            let mbox = layout_math_formula(&cleaned_row, self.base_size + 0.6, MathStyle::Display);
            let total_h = mbox.height() + 10.0;
            self.ensure_space(total_h);

            let baseline_y = self.cursor_y - (mbox.ascent - self.base_size * 0.7).max(0.0);
            let col_x = self.active_col_x();
            let cw = self.active_col_width();
            let center_x = col_x + ((cw - mbox.width) * 0.5).max(0.0);

            mbox.render_to(self.current_canvas(), center_x, baseline_y);

            if idx + 1 == rows.len() {
                if let Some(num) = eq_number {
                    let num_label = format!("({})", num);
                    let n_bytes = encode_win_ansi(&num_label);
                    let nw = str_width_pt(&n_bytes, FontId::Roman, self.base_size);
                    let nx = col_x + cw - nw;
                    let bs = self.base_size;
                    self.current_canvas().draw_raw_bytes(
                        nx,
                        baseline_y,
                        FontId::Roman,
                        bs,
                        &n_bytes,
                    );
                }
            }

            self.cursor_y = baseline_y - mbox.descent - 10.0;
        }
        self.cursor_y -= 2.0;
    }

    fn render_list(
        &mut self,
        ordered: bool,
        description: bool,
        label_template: Option<&str>,
        items: &[(Option<String>, String)],
    ) {
        let indent = 18.0;
        for (idx, (tag, body)) in items.iter().enumerate() {
            self.ensure_space(self.base_size * 1.5);
            let mut line_atoms = Vec::new();
            if description {
                if let Some(t) = tag {
                    line_atoms.extend(self.tokenize_inline_atoms(
                        &format!("{}  ", t),
                        FontId::Bold,
                        self.base_size,
                    ));
                }
            } else {
                let marker = match tag {
                    Some(t) => format!("{} ", t),
                    None if ordered => format!("{} ", format_enum_label(idx + 1, label_template)),
                    None => "• ".to_string(),
                };
                line_atoms.extend(self.tokenize_inline_atoms(
                    &marker,
                    FontId::Bold,
                    self.base_size,
                ));
            }
            line_atoms.extend(self.tokenize_inline_atoms(body, FontId::Roman, self.base_size));
            let x = self.active_col_x() + indent;
            let w = self.active_col_width() - indent;
            self.typeset_inline_atoms(&line_atoms, x, w, self.base_size * 1.38);
            self.cursor_y -= 3.5;
        }
        self.cursor_y -= 4.0;
    }

    fn render_table(&mut self, caption: Option<&str>, alignments: &[char], rows: &[Vec<String>]) {
        if rows.is_empty() {
            return;
        }
        let num_cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
        let mut col_widths = vec![36.0f64; num_cols];
        let cell_font_sz = self.base_size - 0.6;

        for row in rows {
            for (c_idx, cell) in row.iter().enumerate() {
                let w = str_width_pt(&encode_win_ansi(cell), FontId::Roman, cell_font_sz) + 14.0;
                col_widths[c_idx] = col_widths[c_idx].max(w);
            }
        }

        let row_h = cell_font_sz * 1.75;
        let table_w: f64 = col_widths.iter().sum();
        let table_h = (rows.len() as f64) * row_h;

        self.ensure_space(table_h + 36.0);
        if let Some(cap) = caption {
            self.draw_centered_line(cap, FontId::Bold, cell_font_sz);
            self.cursor_y -= 4.0;
        }

        let start_x = self.active_col_x() + ((self.active_col_width() - table_w) * 0.5).max(0.0);
        let top_y = self.cursor_y;

        {
            let canvas = self.current_canvas();
            // Header row background
            canvas.set_fill_rgb(0.94, 0.96, 0.98);
            canvas.fill_rect(start_x, top_y - row_h, table_w, row_h);
            canvas.set_fill_rgb(0.05, 0.07, 0.12);
            canvas.set_stroke_rgb(0.65, 0.70, 0.78);
            canvas.draw_line(start_x, top_y, start_x + table_w, top_y, 0.8);
            canvas.draw_line(
                start_x,
                top_y - row_h,
                start_x + table_w,
                top_y - row_h,
                0.6,
            );
            canvas.draw_line(
                start_x,
                top_y - table_h,
                start_x + table_w,
                top_y - table_h,
                0.8,
            );
            canvas.set_stroke_rgb(0.05, 0.07, 0.12);
        }

        for (r_idx, row) in rows.iter().enumerate() {
            let row_y = top_y - (r_idx as f64 + 0.72) * row_h;
            let font = if r_idx == 0 {
                FontId::Bold
            } else {
                FontId::Roman
            };
            let mut cx = start_x;
            for (c_idx, cell) in row.iter().enumerate() {
                let cw = col_widths[c_idx];
                let align = alignments.get(c_idx).copied().unwrap_or('l');
                let text_w = str_width_pt(&encode_win_ansi(cell), font, cell_font_sz);
                let tx = match align {
                    'c' => cx + (cw - text_w) * 0.5,
                    'r' => cx + cw - text_w - 7.0,
                    _ => cx + 7.0,
                };
                self.current_canvas()
                    .draw_text(tx, row_y, font, cell_font_sz, cell);
                cx += cw;
            }
        }

        self.cursor_y = top_y - table_h - 14.0;
    }

    fn render_figure(
        &mut self,
        image_path: Option<&str>,
        caption: Option<&str>,
        inner_kind: &FigureInner,
    ) {
        let (box_w, box_h, cd_opt) = match inner_kind {
            FigureInner::TikzCd(code) => {
                let diag = parse_and_layout_tikzcd(code, self.base_size);
                let w = diag.total_width.clamp(160.0, self.active_col_width());
                let h = diag.total_height.clamp(70.0, 260.0);
                (w, h, Some(diag))
            }
            FigureInner::KlxPlot(id) => {
                if let Some(spec) = self.cfg.plots.get(id) {
                    let w = spec.width_pt.clamp(180.0, self.active_col_width());
                    let h = spec.height_pt.clamp(110.0, 280.0);
                    (w, h, None)
                } else {
                    ((self.active_col_width() * 0.85).min(360.0), 180.0, None)
                }
            }
            _ => ((self.active_col_width() * 0.82).min(340.0), 125.0, None),
        };
        self.ensure_space(box_h + 36.0);

        let start_x = self.active_col_x() + (self.active_col_width() - box_w) * 0.5;
        let top_y = self.cursor_y;
        let bot_y = top_y - box_h;

        match inner_kind {
            FigureInner::Image => {
                let label = image_path.unwrap_or("figure.png");
                let canvas = self.current_canvas();
                canvas.set_fill_rgb(0.96, 0.97, 0.99);
                canvas.fill_rect(start_x, bot_y, box_w, box_h);
                canvas.set_stroke_rgb(0.45, 0.55, 0.72);
                canvas.stroke_rect(start_x, bot_y, box_w, box_h, 0.8);
                canvas.set_fill_rgb(0.20, 0.30, 0.48);
                canvas.draw_text(
                    start_x + 16.0,
                    bot_y + box_h * 0.5,
                    FontId::Mono,
                    9.5,
                    &format!("[Embedded Graphic: {}]", label),
                );
                canvas.set_fill_rgb(0.05, 0.07, 0.12);
                canvas.set_stroke_rgb(0.05, 0.07, 0.12);
            }
            FigureInner::Tikz(code) => {
                self.render_tikz_canvas(start_x, bot_y, box_w, box_h, code);
            }
            FigureInner::TikzCd(_) => {
                if let Some(diag) = &cd_opt {
                    let bs = self.base_size;
                    render_tikzcd_to_canvas(
                        diag,
                        self.current_canvas(),
                        start_x,
                        bot_y,
                        box_w,
                        box_h,
                        bs,
                    );
                }
            }
            FigureInner::PgfPlots(code) => {
                self.render_pgfplots_canvas(start_x, bot_y, box_w, box_h, code);
            }
            FigureInner::Mermaid(code) => {
                self.render_mermaid_canvas(start_x, bot_y, box_w, box_h, code);
            }
            FigureInner::KlxPlot(id) => {
                if let Some(spec) = self.cfg.plots.get(id).cloned() {
                    crate::plot::render_plot_to_canvas(
                        &spec,
                        self.current_canvas(),
                        start_x,
                        bot_y,
                        box_w,
                        box_h,
                    );
                }
            }
        }

        self.cursor_y = bot_y - 12.0;
        if let Some(cap) = caption {
            self.draw_centered_line(cap, FontId::Italic, self.base_size - 0.6);
            self.cursor_y -= 6.0;
        }
    }

    fn render_tikz_canvas(&mut self, x: f64, y: f64, w: f64, h: f64, tikz: &str) {
        let canvas = self.current_canvas();
        canvas.set_fill_rgb(0.985, 0.99, 1.0);
        canvas.fill_rect(x, y, w, h);
        canvas.set_stroke_rgb(0.75, 0.80, 0.88);
        canvas.stroke_rect(x, y, w, h, 0.5);
        canvas.set_stroke_rgb(0.15, 0.32, 0.68);

        let ox = x + 30.0;
        let oy = y + 25.0;
        let scale = 28.0;

        for stmt in tikz.split(';') {
            let s = stmt.trim();
            if s.is_empty() {
                continue;
            }
            // Extract all (px, py) coordinates in statement
            let coords = parse_tikz_coords(s, ox, oy, scale);
            if coords.len() >= 2 {
                canvas.draw_polyline(&coords, 1.0);
            }
            // Check for \node ... {label}
            if s.contains("node") {
                if let Some((lbl, _)) = s.find('{').and_then(|i| read_braced(&s[i..])) {
                    let &(nx, ny) = coords.last().unwrap_or(&(ox + 40.0, oy + 40.0));
                    canvas.draw_text(
                        nx + 4.0,
                        ny + 3.0,
                        FontId::Roman,
                        9.0,
                        &clean_tex_text(&lbl),
                    );
                }
            }
        }
        canvas.set_fill_rgb(0.05, 0.07, 0.12);
        canvas.set_stroke_rgb(0.05, 0.07, 0.12);
    }

    fn render_pgfplots_canvas(&mut self, x: f64, y: f64, w: f64, h: f64, axis_code: &str) {
        let canvas = self.current_canvas();
        canvas.set_fill_rgb(0.99, 0.995, 1.0);
        canvas.fill_rect(x, y, w, h);

        let plot_x = x + 38.0;
        let plot_y = y + 24.0;
        let plot_w = w - 54.0;
        let plot_h = h - 42.0;

        let opt_str = extract_optional_bracket(axis_code).0.unwrap_or_default();
        let is_log = opt_str.contains("ymode=log");
        let is_ybar = axis_code.contains("ybar");

        // Draw axes + grid
        canvas.set_stroke_rgb(0.85, 0.88, 0.92);
        for i in 1..4 {
            let gy = plot_y + (i as f64 / 4.0) * plot_h;
            canvas.draw_line(plot_x, gy, plot_x + plot_w, gy, 0.35);
        }
        canvas.set_stroke_rgb(0.20, 0.25, 0.32);
        canvas.stroke_rect(plot_x, plot_y, plot_w, plot_h, 0.8);

        // Parse explicit `coordinates { (x,y) ... }` if present, else sample mathematical function
        let explicit_coords = parse_pgfplots_coordinates(axis_code);

        if is_ybar && !explicit_coords.is_empty() {
            // Render histogram bars
            let n_bars = explicit_coords.len();
            let bar_step = plot_w / (n_bars as f64);
            let bar_w = (bar_step * 0.62).min(28.0);
            let max_y = explicit_coords
                .iter()
                .map(|p| p.1)
                .fold(1.0f64, f64::max)
                .max(1e-6);

            canvas.set_fill_rgb(0.22, 0.48, 0.92);
            for (idx, &(_xv, yv)) in explicit_coords.iter().enumerate() {
                let norm = (yv / max_y).clamp(0.04, 0.96);
                let bh = norm * plot_h;
                let bx = plot_x + (idx as f64 + 0.2) * bar_step;
                canvas.fill_rect(bx, plot_y, bar_w, bh);
            }
        } else if explicit_coords.len() >= 2 {
            // Plot explicit coordinate series (supporting logarithmic y-axis `ymode=log`)
            let min_x = explicit_coords
                .iter()
                .map(|p| p.0)
                .fold(f64::INFINITY, f64::min);
            let max_x = explicit_coords
                .iter()
                .map(|p| p.0)
                .fold(f64::NEG_INFINITY, f64::max);
            let transform_y = |v: f64| if is_log { v.max(1e-6).ln() } else { v };
            let min_y = explicit_coords
                .iter()
                .map(|p| transform_y(p.1))
                .fold(f64::INFINITY, f64::min);
            let max_y = explicit_coords
                .iter()
                .map(|p| transform_y(p.1))
                .fold(f64::NEG_INFINITY, f64::max);

            let dx = (max_x - min_x).abs().max(1e-6);
            let dy = (max_y - min_y).abs().max(1e-6);

            let pts: Vec<(f64, f64)> = explicit_coords
                .iter()
                .map(|&(xv, yv)| {
                    let nx = (xv - min_x) / dx;
                    let ny = (transform_y(yv) - min_y) / dy;
                    (
                        plot_x + nx.clamp(0.03, 0.97) * plot_w,
                        plot_y + ny.clamp(0.05, 0.95) * plot_h,
                    )
                })
                .collect();

            canvas.set_stroke_rgb(0.15, 0.38, 0.88);
            canvas.draw_polyline(&pts, 1.35);
            canvas.set_fill_rgb(0.15, 0.38, 0.88);
            for &(px, py) in &pts {
                canvas.fill_rect(px - 1.8, py - 1.8, 3.6, 3.6);
            }
        } else {
            // Smooth analytic function curve (`sin`, `exp`, polynomial)
            canvas.set_stroke_rgb(0.15, 0.38, 0.88);
            let mut pts = Vec::with_capacity(32);
            let is_sin = axis_code.contains("sin");
            let is_exp = axis_code.contains("exp");
            for step in 0..=30 {
                let t = step as f64 / 30.0;
                let px = plot_x + t * plot_w;
                let val = if is_sin {
                    0.5 + 0.42 * (t * std::f64::consts::TAU).sin()
                } else if is_exp {
                    0.08 + 0.85 * (-3.0 * t).exp()
                } else {
                    t * t * 0.85 + 0.08
                };
                let py = plot_y + val.clamp(0.05, 0.95) * plot_h;
                pts.push((px, py));
            }
            canvas.draw_polyline(&pts, 1.35);
        }

        // Title, xlabel, ylabel, and legend box
        canvas.set_fill_rgb(0.08, 0.12, 0.20);
        if let Some(title) = extract_kv_option(&opt_str, "title") {
            canvas.draw_text(
                plot_x + 6.0,
                plot_y + plot_h + 5.0,
                FontId::Bold,
                8.8,
                &title,
            );
        }
        if let Some(xlabel) = extract_kv_option(&opt_str, "xlabel") {
            canvas.draw_text(
                plot_x + plot_w * 0.42,
                y + 6.0,
                FontId::Italic,
                8.0,
                &clean_tex_text(&xlabel),
            );
        }
        if let Some(ylabel) = extract_kv_option(&opt_str, "ylabel") {
            canvas.draw_text(
                x + 4.0,
                plot_y + plot_h * 0.5,
                FontId::Italic,
                7.8,
                &clean_tex_text(&ylabel),
            );
        }
        if let Some(legend) = extract_kv_option(&opt_str, "legend entries") {
            let lx = plot_x + plot_w - 86.0;
            let ly = plot_y + plot_h - 22.0;
            canvas.set_fill_rgb(1.0, 1.0, 1.0);
            canvas.fill_rect(lx, ly, 80.0, 16.0);
            canvas.set_stroke_rgb(0.70, 0.75, 0.82);
            canvas.stroke_rect(lx, ly, 80.0, 16.0, 0.5);
            canvas.set_fill_rgb(0.10, 0.14, 0.22);
            canvas.draw_text(
                lx + 6.0,
                ly + 4.5,
                FontId::Roman,
                7.2,
                &clean_tex_text(&legend),
            );
        }

        canvas.set_fill_rgb(0.05, 0.07, 0.12);
        canvas.set_stroke_rgb(0.05, 0.07, 0.12);
    }

    fn render_mermaid_canvas(&mut self, x: f64, y: f64, w: f64, h: f64, mmd: &str) {
        let canvas = self.current_canvas();
        canvas.set_fill_rgb(0.98, 0.99, 1.0);
        canvas.fill_rect(x, y, w, h);
        canvas.set_stroke_rgb(0.75, 0.82, 0.90);
        canvas.stroke_rect(x, y, w, h, 0.6);

        let mut nodes = Vec::new();
        for line in mmd.lines() {
            let t = line.trim();
            if t.starts_with("flowchart") || t.starts_with("graph") || t.is_empty() {
                continue;
            }
            for part in t.split("-->") {
                let p = part.trim();
                if !p.is_empty() && !nodes.contains(&p.to_string()) {
                    nodes.push(p.to_string());
                }
            }
        }
        let step = (w - 30.0) / (nodes.len().max(1) as f64);
        let cy = y + h * 0.5 - 12.0;
        for (idx, n) in nodes.iter().take(4).enumerate() {
            let nx = x + 15.0 + (idx as f64) * step;
            let nw = (step - 16.0).min(85.0);
            canvas.set_fill_rgb(0.92, 0.95, 1.0);
            canvas.fill_rect(nx, cy, nw, 24.0);
            canvas.set_stroke_rgb(0.22, 0.42, 0.78);
            canvas.stroke_rect(nx, cy, nw, 24.0, 0.75);
            canvas.set_fill_rgb(0.05, 0.07, 0.12);
            canvas.draw_text(nx + 6.0, cy + 8.0, FontId::Mono, 7.8, n);
            if idx > 0 {
                let prev_right = nx - 16.0;
                canvas.draw_line(prev_right, cy + 12.0, nx, cy + 12.0, 0.9);
            }
        }
        canvas.set_stroke_rgb(0.05, 0.07, 0.12);
    }

    fn render_code_block(&mut self, language: Option<&str>, code: &str) {
        let code_lines: Vec<&str> = code.lines().collect();
        let code_sz = self.base_size - 1.2;
        let line_h = code_sz * 1.38;
        let box_h = (code_lines.len() as f64) * line_h + 14.0;

        self.ensure_space(box_h + 10.0);
        let col_x = self.active_col_x();
        let cw = self.active_col_width();
        let top_y = self.cursor_y + code_sz * 0.8;
        let bot_y = top_y - box_h;

        {
            let canvas = self.current_canvas();
            canvas.set_fill_rgb(0.955, 0.965, 0.980);
            canvas.fill_rect(col_x, bot_y, cw, box_h);
            canvas.set_stroke_rgb(0.78, 0.82, 0.88);
            canvas.stroke_rect(col_x, bot_y, cw, box_h, 0.6);
            if let Some(lang) = language {
                canvas.set_fill_rgb(0.35, 0.42, 0.55);
                canvas.draw_text(col_x + cw - 54.0, top_y - 11.0, FontId::Bold, 7.5, lang);
            }
            canvas.set_fill_rgb(0.10, 0.14, 0.22);
            for (idx, line) in code_lines.iter().enumerate() {
                let ly = top_y - 12.0 - (idx as f64) * line_h;
                canvas.draw_text(col_x + 8.0, ly, FontId::Mono, code_sz, line);
            }
            canvas.set_fill_rgb(0.05, 0.07, 0.12);
            canvas.set_stroke_rgb(0.05, 0.07, 0.12);
        }

        self.cursor_y = bot_y - 10.0;
    }

    fn render_bibliography(&mut self) {
        self.ensure_space(48.0);
        self.cursor_y -= 12.0;
        let x = self.active_col_x();
        let y = self.cursor_y;
        let h_size = self.base_size + 2.8;
        let cw = self.active_col_width();
        {
            let canvas = self.current_canvas();
            canvas.draw_text(x, y, FontId::Bold, h_size, "References");
            canvas.set_stroke_rgb(0.82, 0.85, 0.90);
            canvas.draw_line(x, y - 4.5, x + cw, y - 4.5, 0.5);
            canvas.set_stroke_rgb(0.05, 0.07, 0.12);
        }
        self.cursor_y -= h_size * 1.5;

        let bib_size = self.base_size - 0.6;
        let entries = self.bib_entries.clone();
        for entry in &entries {
            self.ensure_space(bib_size * 2.4);
            let pno = self.current_page_no();
            let target_y = (self.cursor_y + 16.0).min(self.page_h - 36.0);
            self.bib_locations
                .insert(entry.key.clone(), (pno, target_y));

            let mut atoms = Vec::new();
            atoms.extend(self.tokenize_inline_atoms(
                &format!("[{}] ", entry.index),
                FontId::Bold,
                bib_size,
            ));
            atoms.extend(self.tokenize_inline_atoms(
                &format!("{} ", entry.author),
                FontId::Roman,
                bib_size,
            ));
            if !entry.title.is_empty() {
                atoms.extend(self.tokenize_inline_atoms(
                    &format!("“{}”, ", entry.title),
                    FontId::Italic,
                    bib_size,
                ));
            }
            if !entry.venue.is_empty() {
                let mut venue_atoms = self.tokenize_inline_atoms(
                    &format!("{} ({}).", entry.venue, entry.year),
                    FontId::Roman,
                    bib_size,
                );
                if let Some(u) = &entry.url {
                    for a in &mut venue_atoms {
                        if let InlineAtom::Word {
                            color,
                            underline,
                            link,
                            ..
                        } = a
                        {
                            *color = Some((0.15, 0.38, 0.88));
                            *underline = true;
                            *link = Some(PdfLinkTarget::Uri(u.clone()));
                        }
                    }
                }
                atoms.extend(venue_atoms);
            }
            let bx = self.active_col_x() + 8.0;
            let bw = self.active_col_width() - 8.0;
            self.typeset_inline_atoms(&atoms, bx, bw, bib_size * 1.35);
            self.cursor_y -= 3.0;
        }
    }

    fn render_subject_index(&mut self) {
        if self.index_entries.is_empty() {
            return;
        }
        self.ensure_space(56.0);
        self.cursor_y -= 12.0;
        let pno = self.current_page_no();
        let target_y = (self.cursor_y + 18.0).min(self.page_h - 36.0);
        if !self.toc.iter().any(|t| t.title == "Subject Index") {
            self.toc.push(TocEntry {
                number: String::new(),
                title: "Subject Index".to_string(),
                level: 1,
                page: pno,
                y_pt: target_y,
            });
        }

        let x = self.active_col_x();
        let y = self.cursor_y;
        let h_size = self.base_size + 2.8;
        let cw = self.active_col_width();
        {
            let canvas = self.current_canvas();
            canvas.draw_text(x, y, FontId::Bold, h_size, "Subject Index");
            canvas.set_stroke_rgb(0.82, 0.85, 0.90);
            canvas.draw_line(x, y - 4.5, x + cw, y - 4.5, 0.5);
            canvas.set_stroke_rgb(0.05, 0.07, 0.12);
        }
        self.cursor_y -= h_size * 1.5;

        let idx_size = self.base_size - 0.5;
        let entries_snapshot = self.index_entries.clone();
        let mut current_initial: Option<char> = None;

        for (term, locs) in entries_snapshot {
            let first_ch = term.chars().next().unwrap_or('A').to_ascii_uppercase();
            if current_initial != Some(first_ch) {
                current_initial = Some(first_ch);
                self.ensure_space(idx_size * 2.2);
                self.cursor_y -= 4.0;
                let gx = self.active_col_x();
                let gy = self.cursor_y;
                self.current_canvas().set_fill_rgb(0.15, 0.38, 0.88);
                self.current_canvas().draw_text(
                    gx,
                    gy,
                    FontId::Bold,
                    idx_size + 1.0,
                    &first_ch.to_string(),
                );
                self.current_canvas().set_fill_rgb(0.05, 0.07, 0.12);
                self.cursor_y -= idx_size * 1.35;
            }

            self.ensure_space(idx_size * 1.5);
            let mut row_atoms = self.tokenize_inline_atoms(
                &format!("{}  ", term.replace('!', " — ")),
                FontId::Roman,
                idx_size,
            );

            // Deduplicate page numbers while keeping first y_pt
            let mut seen_pages = Vec::new();
            for (p, y_coord) in locs {
                if !seen_pages.iter().any(|&(sp, _)| sp == p) {
                    seen_pages.push((p, y_coord));
                }
            }

            for (i, (p, y_coord)) in seen_pages.iter().enumerate() {
                let p_txt = if i + 1 < seen_pages.len() {
                    format!("{}, ", p)
                } else {
                    format!("{}", p)
                };
                let pw = str_width_pt(&encode_win_ansi(&p_txt), FontId::Bold, idx_size);
                row_atoms.push(InlineAtom::Word {
                    text: p_txt,
                    font: FontId::Bold,
                    size_scale: idx_size / self.base_size,
                    color: Some((0.12, 0.34, 0.78)),
                    underline: false,
                    strikethrough: false,
                    raise_pt: 0.0,
                    width: pw,
                    link: Some(PdfLinkTarget::InternalPage {
                        page_idx: p.saturating_sub(1),
                        y_pt: *y_coord,
                    }),
                });
            }

            let ix = self.active_col_x() + 10.0;
            let iw = self.active_col_width() - 10.0;
            self.typeset_inline_atoms(&row_atoms, ix, iw, idx_size * 1.35);
            self.cursor_y -= 2.0;
        }
    }

    fn tokenize_inline_atoms(
        &self,
        text: &str,
        default_font: FontId,
        size_pt: f64,
    ) -> Vec<InlineAtom> {
        let mut atoms = Vec::new();
        let mut pos = 0usize;
        let bytes = text.as_bytes();
        let mut active_scale = 1.0f64;
        let mut active_color: Option<(f64, f64, f64)> = None;

        while pos < bytes.len() {
            if bytes[pos] == b'~' {
                atoms.push(InlineAtom::Space(size_pt * 0.25));
                pos += 1;
                continue;
            }

            if bytes[pos] == b'$' {
                if let Some(end_rel) = text[pos + 1..].find('$') {
                    let math_src = &text[pos + 1..pos + 1 + end_rel];
                    let mbox =
                        layout_math_formula(math_src, size_pt * active_scale, MathStyle::Inline);
                    atoms.push(InlineAtom::Math(mbox));
                    pos += 1 + end_rel + 1;
                    continue;
                }
            }

            if text[pos..].starts_with("\\\\") {
                atoms.push(InlineAtom::LineBreak);
                pos += 2;
                continue;
            }

            if bytes[pos] == b'\\' {
                let rest = &text[pos..];
                if let Some((scale, consumed)) = match_fontsize_switch(rest) {
                    active_scale = scale;
                    pos += consumed;
                    continue;
                }
                if let Some(after_col) = rest.strip_prefix("\\color") {
                    if !after_col.starts_with("let") {
                        if let Some((cname, after)) = read_braced(after_col.trim_start()) {
                            active_color = self.pkg_ctx.custom_colors.get(cname.trim()).copied();
                            pos = text.len() - after.len();
                            continue;
                        }
                    }
                }
                if let Some((cmd_atoms, next_pos)) = self.try_parse_inline_command(
                    rest,
                    pos,
                    default_font,
                    size_pt,
                    active_scale,
                    active_color,
                ) {
                    atoms.extend(cmd_atoms);
                    pos = next_pos;
                    continue;
                }
                // Advance past unrecognized backslash/escape sequences (e.g. `\#`, `\_`, `\&`)
                // so `pos` always makes progress.
                pos += 1;
                if pos < bytes.len() && !bytes[pos].is_ascii_alphabetic() {
                    let ch = text[pos..].chars().next().unwrap();
                    let s = ch.to_string();
                    let w =
                        str_width_pt(&encode_win_ansi(&s), default_font, size_pt * active_scale);
                    atoms.push(InlineAtom::Word {
                        text: s,
                        font: default_font,
                        size_scale: active_scale,
                        color: active_color,
                        underline: false,
                        strikethrough: false,
                        raise_pt: 0.0,
                        width: w,
                        link: None,
                    });
                    pos += ch.len_utf8();
                }
                continue;
            }

            if bytes[pos].is_ascii_whitespace() {
                while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                atoms.push(InlineAtom::Space(size_pt * active_scale * 0.26));
                continue;
            }

            let start = pos;
            while pos < bytes.len()
                && !bytes[pos].is_ascii_whitespace()
                && bytes[pos] != b'$'
                && bytes[pos] != b'\\'
                && bytes[pos] != b'~'
            {
                pos += 1;
            }
            let word = clean_tex_text(&text[start..pos]);
            if !word.is_empty() {
                let w = str_width_pt(
                    &encode_win_ansi(&word),
                    default_font,
                    size_pt * active_scale,
                );
                let auto_link = if word.starts_with("https://") || word.starts_with("http://") {
                    let clean_uri =
                        word.trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ')'));
                    Some(PdfLinkTarget::Uri(clean_uri.to_string()))
                } else {
                    None
                };
                atoms.push(InlineAtom::Word {
                    text: word,
                    font: default_font,
                    size_scale: active_scale,
                    color: if auto_link.is_some() {
                        Some((0.15, 0.38, 0.88))
                    } else {
                        active_color
                    },
                    underline: auto_link.is_some(),
                    strikethrough: false,
                    raise_pt: 0.0,
                    width: w,
                    link: auto_link,
                });
            }
        }

        atoms
    }

    fn try_parse_inline_command(
        &self,
        rest: &str,
        abs_pos: usize,
        default_font: FontId,
        size_pt: f64,
        active_scale: f64,
        active_color: Option<(f64, f64, f64)>,
    ) -> Option<(Vec<InlineAtom>, usize)> {
        if rest.starts_with("\\'") && rest.len() >= 3 {
            let ch = rest[2..].chars().next()?;
            let accented = match ch {
                'e' => "é",
                'a' => "á",
                'i' => "í",
                'o' => "ó",
                'u' => "ú",
                _ => "é",
            };
            let w = str_width_pt(
                &encode_win_ansi(accented),
                default_font,
                size_pt * active_scale,
            );
            return Some((
                vec![InlineAtom::Word {
                    text: accented.to_string(),
                    font: default_font,
                    size_scale: active_scale,
                    color: active_color,
                    underline: false,
                    strikethrough: false,
                    raise_pt: 0.0,
                    width: w,
                    link: None,
                }],
                abs_pos + 2 + ch.len_utf8(),
            ));
        }

        let mut cmd_end = 1;
        while cmd_end < rest.len() && rest.as_bytes()[cmd_end].is_ascii_alphabetic() {
            cmd_end += 1;
        }
        if cmd_end == 1 {
            return None;
        }
        let cmd = &rest[1..cmd_end];
        let after_cmd = &rest[cmd_end..];

        match cmd {
            "textbf" => {
                let (arg, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                Some((
                    self.tokenize_inline_atoms(&arg, FontId::Bold, size_pt),
                    abs_pos + consumed,
                ))
            }
            "emph" | "textit" => {
                let next_f = if default_font == FontId::Italic {
                    FontId::Roman
                } else {
                    FontId::Italic
                };
                let (arg, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                Some((
                    self.tokenize_inline_atoms(&arg, next_f, size_pt),
                    abs_pos + consumed,
                ))
            }
            "underline" => {
                let (arg, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let mut inner = self.tokenize_inline_atoms(&arg, default_font, size_pt);
                for a in &mut inner {
                    if let InlineAtom::Word { underline, .. } = a {
                        *underline = true;
                    }
                }
                Some((inner, abs_pos + consumed))
            }
            "sout" => {
                let (arg, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let mut inner = self.tokenize_inline_atoms(&arg, default_font, size_pt);
                for a in &mut inner {
                    if let InlineAtom::Word { strikethrough, .. } = a {
                        *strikethrough = true;
                    }
                }
                Some((inner, abs_pos + consumed))
            }
            "textsc" => {
                let (arg, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let upper = clean_tex_text(&arg).to_uppercase();
                let sc_scale = active_scale * 0.86;
                let w = str_width_pt(&encode_win_ansi(&upper), default_font, size_pt * sc_scale);
                Some((
                    vec![InlineAtom::Word {
                        text: upper,
                        font: default_font,
                        size_scale: sc_scale,
                        color: active_color,
                        underline: false,
                        strikethrough: false,
                        raise_pt: 0.0,
                        width: w,
                        link: None,
                    }],
                    abs_pos + consumed,
                ))
            }
            "textcolor" => {
                let (col_name, a1) = read_braced(after_cmd.trim_start())?;
                let (arg, after) = read_braced(a1.trim_start())?;
                let consumed = rest.len() - after.len();
                let rgb = self.pkg_ctx.custom_colors.get(col_name.trim()).copied();
                let mut inner = self.tokenize_inline_atoms(&arg, default_font, size_pt);
                for a in &mut inner {
                    if let InlineAtom::Word { color, .. } = a {
                        *color = rgb;
                    }
                }
                Some((inner, abs_pos + consumed))
            }
            "texttt" | "url" => {
                let (arg, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let clean_arg = if cmd == "texttt" {
                    arg.trim()
                        .replace("\\textbackslash{}", "\\")
                        .replace("\\textbackslash ", "\\")
                        .replace("\\$", "$")
                        .replace("\\_", "_")
                        .replace("\\#", "#")
                        .replace("\\&", "&")
                        .replace("\\%", "%")
                        .replace("\\{", "{")
                        .replace("\\}", "}")
                } else {
                    arg.trim().to_string()
                };
                let w = str_width_pt(&encode_win_ansi(&clean_arg), FontId::Mono, size_pt * 0.92);
                let link_target = if cmd == "url" {
                    Some(PdfLinkTarget::Uri(clean_arg.clone()))
                } else {
                    None
                };
                Some((
                    vec![InlineAtom::Word {
                        text: clean_arg,
                        font: FontId::Mono,
                        size_scale: 0.92,
                        color: if cmd == "url" {
                            Some((0.15, 0.38, 0.88))
                        } else {
                            active_color
                        },
                        underline: cmd == "url",
                        strikethrough: false,
                        raise_pt: 0.0,
                        width: w,
                        link: link_target,
                    }],
                    abs_pos + consumed,
                ))
            }
            "href" | "hyperlink" => {
                let (target_raw, a1) = read_braced(after_cmd.trim_start())?;
                let (label_txt, after) = read_braced(a1.trim_start())?;
                let consumed = rest.len() - after.len();
                let target_trimmed = target_raw.trim();
                let link_target = if target_trimmed.starts_with("http://")
                    || target_trimmed.starts_with("https://")
                    || target_trimmed.starts_with("mailto:")
                {
                    Some(PdfLinkTarget::Uri(target_trimmed.to_string()))
                } else {
                    self.labels
                        .get(target_trimmed.trim_start_matches('#'))
                        .map(|m| PdfLinkTarget::InternalPage {
                            page_idx: m.page.saturating_sub(1),
                            y_pt: m.y_pt,
                        })
                        .or_else(|| Some(PdfLinkTarget::Uri(target_trimmed.to_string())))
                };
                let mut inner = self.tokenize_inline_atoms(&label_txt, default_font, size_pt);
                for a in &mut inner {
                    if let InlineAtom::Word {
                        color,
                        underline,
                        link,
                        ..
                    } = a
                    {
                        *color = Some((0.15, 0.38, 0.88));
                        *underline = true;
                        *link = link_target.clone();
                    }
                }
                Some((inner, abs_pos + consumed))
            }
            "hypertarget" => {
                let (_id, a1) = read_braced(after_cmd.trim_start())?;
                let (label_txt, after) = read_braced(a1.trim_start())?;
                let consumed = rest.len() - after.len();
                Some((
                    self.tokenize_inline_atoms(&label_txt, default_font, size_pt),
                    abs_pos + consumed,
                ))
            }
            "hyperref" => {
                let (opt_lbl, a1) = extract_optional_bracket(after_cmd);
                let (label_txt, after) = read_braced(a1.trim_start())?;
                let consumed = rest.len() - after.len();
                let link_target = opt_lbl
                    .as_deref()
                    .and_then(|l| self.labels.get(l.trim()))
                    .map(|m| PdfLinkTarget::InternalPage {
                        page_idx: m.page.saturating_sub(1),
                        y_pt: m.y_pt,
                    });
                let mut inner = self.tokenize_inline_atoms(&label_txt, default_font, size_pt);
                for a in &mut inner {
                    if let InlineAtom::Word { color, link, .. } = a {
                        *color = Some((0.12, 0.34, 0.78));
                        *link = link_target.clone();
                    }
                }
                Some((inner, abs_pos + consumed))
            }
            "hspace" => {
                let a = after_cmd.trim_start().trim_start_matches('*').trim_start();
                let (dim, after) = read_braced(a)?;
                let consumed = rest.len() - after.len();
                Some((
                    vec![InlineAtom::Space(parse_tex_dimension(&dim, size_pt))],
                    abs_pos + consumed,
                ))
            }
            "phantom" | "hphantom" | "vphantom" => {
                let (arg, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let w = if cmd == "vphantom" {
                    0.0
                } else {
                    str_width_pt(&encode_win_ansi(&arg), default_font, size_pt)
                };
                Some((vec![InlineAtom::Space(w)], abs_pos + consumed))
            }
            "parbox" => {
                let (_, a0) = extract_optional_bracket(after_cmd);
                let (_w_dim, a1) = read_braced(a0.trim_start())?;
                let (content, after) = read_braced(a1.trim_start())?;
                let consumed = rest.len() - after.len();
                Some((
                    self.tokenize_inline_atoms(&content, default_font, size_pt),
                    abs_pos + consumed,
                ))
            }
            "raisebox" => {
                let (dy_str, a1) = read_braced(after_cmd.trim_start())?;
                let (content, after) = read_braced(a1.trim_start())?;
                let consumed = rest.len() - after.len();
                let dy = parse_tex_dimension(&dy_str, size_pt);
                let mut inner = self.tokenize_inline_atoms(&content, default_font, size_pt);
                for a in &mut inner {
                    if let InlineAtom::Word { raise_pt, .. } = a {
                        *raise_pt = dy;
                    }
                }
                Some((inner, abs_pos + consumed))
            }
            "rule" => {
                let (_, a0) = extract_optional_bracket(after_cmd);
                let (w_str, a1) = read_braced(a0.trim_start())?;
                let (h_str, after) = read_braced(a1.trim_start())?;
                let consumed = rest.len() - after.len();
                let w = parse_tex_dimension(&w_str, size_pt);
                let h = parse_tex_dimension(&h_str, size_pt);
                Some((
                    vec![InlineAtom::Rule {
                        width: w,
                        height: h,
                    }],
                    abs_pos + consumed,
                ))
            }
            "footnote" => {
                let (fn_text, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                Some((
                    vec![InlineAtom::FootnoteMark {
                        num: 0,
                        text: Some(fn_text),
                        width: size_pt * 0.45,
                    }],
                    abs_pos + consumed,
                ))
            }
            "footnotemark" => Some((
                vec![InlineAtom::FootnoteMark {
                    num: 0,
                    text: None,
                    width: size_pt * 0.45,
                }],
                abs_pos + cmd_end,
            )),
            "footnotetext" => {
                let (fn_text, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                Some((
                    vec![InlineAtom::FootnoteMark {
                        num: usize::MAX,
                        text: Some(fn_text),
                        width: 0.0,
                    }],
                    abs_pos + consumed,
                ))
            }
            "index" => {
                let (term, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                Some((
                    vec![InlineAtom::IndexEntry(clean_tex_text(term.trim()))],
                    abs_pos + consumed,
                ))
            }
            "cref" | "Cref" => {
                let (lbl_list, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let keys: Vec<&str> = lbl_list
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                let mut out_atoms = Vec::new();

                if keys.len() == 1 {
                    let k = keys[0];
                    let meta = self.labels.get(k);
                    let kind_w = meta.map(|m| m.kind_word.as_str()).unwrap_or("Ref.");
                    let num_s = meta.map(|m| m.number.as_str()).unwrap_or(k);
                    let formatted = if kind_w == "Equation" {
                        format!("Equation ({})", num_s)
                    } else {
                        format!("{} {}", kind_w, num_s)
                    };
                    let link_target = meta.map(|m| PdfLinkTarget::InternalPage {
                        page_idx: m.page.saturating_sub(1),
                        y_pt: m.y_pt,
                    });
                    let w = str_width_pt(&encode_win_ansi(&formatted), FontId::Bold, size_pt);
                    out_atoms.push(InlineAtom::Word {
                        text: formatted,
                        font: FontId::Bold,
                        size_scale: active_scale,
                        color: Some((0.12, 0.34, 0.78)),
                        underline: false,
                        strikethrough: false,
                        raise_pt: 0.0,
                        width: w,
                        link: link_target,
                    });
                } else if keys.len() > 1 {
                    let first_kind = self
                        .labels
                        .get(keys[0])
                        .map(|m| m.kind_word.as_str())
                        .unwrap_or("Theorem");
                    let plural_prefix = format!("{}s ", first_kind);
                    let pw = str_width_pt(&encode_win_ansi(&plural_prefix), FontId::Bold, size_pt);
                    out_atoms.push(InlineAtom::Word {
                        text: plural_prefix,
                        font: FontId::Bold,
                        size_scale: active_scale,
                        color: Some((0.12, 0.34, 0.78)),
                        underline: false,
                        strikethrough: false,
                        raise_pt: 0.0,
                        width: pw,
                        link: None,
                    });

                    for (idx, k) in keys.iter().enumerate() {
                        let meta = self.labels.get(*k);
                        let num_s = meta.map(|m| m.number.as_str()).unwrap_or(*k);
                        let sep = if idx + 1 == keys.len() {
                            ""
                        } else if idx + 2 == keys.len() {
                            " and "
                        } else {
                            ", "
                        };
                        let seg = format!("{}{}", num_s, sep);
                        let sw = str_width_pt(&encode_win_ansi(&seg), FontId::Bold, size_pt);
                        let link_target = meta.map(|m| PdfLinkTarget::InternalPage {
                            page_idx: m.page.saturating_sub(1),
                            y_pt: m.y_pt,
                        });
                        out_atoms.push(InlineAtom::Word {
                            text: seg,
                            font: FontId::Bold,
                            size_scale: active_scale,
                            color: Some((0.12, 0.34, 0.78)),
                            underline: false,
                            strikethrough: false,
                            raise_pt: 0.0,
                            width: sw,
                            link: link_target,
                        });
                    }
                }
                Some((out_atoms, abs_pos + consumed))
            }
            "textcite" | "citeauthor" | "citeyear" | "parencite" | "autocite" => {
                let (keys, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let first_key = keys.split(',').next().map(str::trim).unwrap_or("");
                let bib_opt = self.bib_entries.iter().find(|b| b.key == first_key);
                let surname = bib_opt
                    .map(|b| {
                        b.author
                            .split_whitespace()
                            .last()
                            .unwrap_or(&b.author)
                            .to_string()
                    })
                    .unwrap_or_else(|| first_key.to_string());
                let year = bib_opt
                    .map(|b| b.year.clone())
                    .filter(|y| !y.is_empty())
                    .unwrap_or_else(|| "2026".to_string());
                let num = self.cite_map.get(first_key).copied().unwrap_or(1);

                let formatted = match cmd {
                    "citeauthor" => surname,
                    "citeyear" => year,
                    "textcite" => {
                        if self.pkg_ctx.bib_style == "authoryear" {
                            format!("{} ({})", surname, year)
                        } else {
                            format!("{} [{}]", surname, num)
                        }
                    }
                    _ => {
                        if self.pkg_ctx.bib_style == "authoryear" {
                            format!("({}, {})", surname, year)
                        } else {
                            format!("[{}]", num)
                        }
                    }
                };

                let link_target = self
                    .bib_locations
                    .get(first_key)
                    .map(|&(pno, y_pt)| PdfLinkTarget::InternalPage {
                        page_idx: pno.saturating_sub(1),
                        y_pt,
                    })
                    .or_else(|| {
                        bib_opt
                            .and_then(|b| b.url.as_ref())
                            .map(|u| PdfLinkTarget::Uri(u.clone()))
                    });

                let w = str_width_pt(&encode_win_ansi(&formatted), FontId::Bold, size_pt);
                Some((
                    vec![InlineAtom::Word {
                        text: formatted,
                        font: FontId::Bold,
                        size_scale: active_scale,
                        color: Some((0.12, 0.34, 0.78)),
                        underline: false,
                        strikethrough: false,
                        raise_pt: 0.0,
                        width: w,
                        link: link_target,
                    }],
                    abs_pos + consumed,
                ))
            }
            "ref" | "pageref" | "nameref" => {
                let (lbl, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let meta = self.labels.get(lbl.trim());
                let resolved = match cmd {
                    "pageref" => meta
                        .map(|m| m.page.to_string())
                        .unwrap_or_else(|| "1".to_string()),
                    "nameref" => meta
                        .map(|m| m.name.clone())
                        .unwrap_or_else(|| lbl.trim().to_string()),
                    _ => meta
                        .map(|m| m.number.clone())
                        .unwrap_or_else(|| lbl.trim().to_string()),
                };
                let link_target = meta.map(|m| PdfLinkTarget::InternalPage {
                    page_idx: m.page.saturating_sub(1),
                    y_pt: m.y_pt,
                });
                let w = str_width_pt(&encode_win_ansi(&resolved), FontId::Bold, size_pt);
                Some((
                    vec![InlineAtom::Word {
                        text: resolved,
                        font: FontId::Bold,
                        size_scale: active_scale,
                        color: Some((0.12, 0.34, 0.78)),
                        underline: false,
                        strikethrough: false,
                        raise_pt: 0.0,
                        width: w,
                        link: link_target,
                    }],
                    abs_pos + consumed,
                ))
            }
            "eqref" => {
                let (lbl, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let meta = self.labels.get(lbl.trim());
                let num = meta
                    .map(|m| m.number.clone())
                    .unwrap_or_else(|| lbl.trim().to_string());
                let link_target = meta.map(|m| PdfLinkTarget::InternalPage {
                    page_idx: m.page.saturating_sub(1),
                    y_pt: m.y_pt,
                });
                let resolved = format!("({})", num);
                let w = str_width_pt(&encode_win_ansi(&resolved), FontId::Roman, size_pt);
                Some((
                    vec![InlineAtom::Word {
                        text: resolved,
                        font: FontId::Roman,
                        size_scale: active_scale,
                        color: Some((0.12, 0.34, 0.78)),
                        underline: false,
                        strikethrough: false,
                        raise_pt: 0.0,
                        width: w,
                        link: link_target,
                    }],
                    abs_pos + consumed,
                ))
            }
            "cite" => {
                let (keys, after) = read_braced(after_cmd.trim_start())?;
                let consumed = rest.len() - after.len();
                let first_key = keys.split(',').next().map(str::trim).unwrap_or("");
                let link_target = self
                    .bib_locations
                    .get(first_key)
                    .map(|&(pno, y_pt)| PdfLinkTarget::InternalPage {
                        page_idx: pno.saturating_sub(1),
                        y_pt,
                    })
                    .or_else(|| {
                        self.bib_entries
                            .iter()
                            .find(|b| b.key == first_key)
                            .and_then(|b| b.url.as_ref())
                            .map(|u| PdfLinkTarget::Uri(u.clone()))
                    });
                let nums: Vec<String> = keys
                    .split(',')
                    .map(|k| {
                        let kt = k.trim();
                        self.cite_map
                            .get(kt)
                            .map(|n| n.to_string())
                            .unwrap_or_else(|| kt.to_string())
                    })
                    .collect();
                let badge = format!("[{}]", nums.join(", "));
                let w = str_width_pt(&encode_win_ansi(&badge), FontId::Bold, size_pt);
                Some((
                    vec![InlineAtom::Word {
                        text: badge,
                        font: FontId::Bold,
                        size_scale: active_scale,
                        color: Some((0.12, 0.34, 0.78)),
                        underline: false,
                        strikethrough: false,
                        raise_pt: 0.0,
                        width: w,
                        link: link_target,
                    }],
                    abs_pos + consumed,
                ))
            }
            _ => {
                let mbox = layout_math_formula(
                    &format!("\\{}", cmd),
                    size_pt * active_scale,
                    MathStyle::Inline,
                );
                Some((vec![InlineAtom::Math(mbox)], abs_pos + cmd_end))
            }
        }
    }

    fn break_atoms_into_lines(&self, atoms: &[InlineAtom], max_width: f64) -> Vec<BrokenLine> {
        let mut lines = Vec::new();
        let mut cur_atoms = Vec::new();
        let mut cur_w = 0.0f64;
        let mut cur_asc = self.base_size * 0.78;
        let mut cur_desc = self.base_size * 0.25;

        for atom in atoms {
            match atom {
                InlineAtom::LineBreak => {
                    lines.push(BrokenLine {
                        atoms: std::mem::take(&mut cur_atoms),
                        ascent: cur_asc,
                        descent: cur_desc,
                        height: cur_asc + cur_desc + 3.0,
                        is_last_in_para: true,
                    });
                    cur_w = 0.0;
                    cur_asc = self.base_size * 0.78;
                    cur_desc = self.base_size * 0.25;
                }
                InlineAtom::Space(sw) => {
                    if !cur_atoms.is_empty() {
                        cur_w += *sw;
                        cur_atoms.push(atom.clone());
                    }
                }
                InlineAtom::Word {
                    width, size_scale, ..
                } => {
                    if cur_w + *width > max_width && !cur_atoms.is_empty() {
                        lines.push(BrokenLine {
                            atoms: std::mem::take(&mut cur_atoms),
                            ascent: cur_asc,
                            descent: cur_desc,
                            height: cur_asc + cur_desc + 3.0,
                            is_last_in_para: false,
                        });
                        cur_w = 0.0;
                        cur_asc = self.base_size * 0.78;
                        cur_desc = self.base_size * 0.25;
                    }
                    cur_w += *width;
                    cur_asc = cur_asc.max(self.base_size * *size_scale * 0.78);
                    cur_atoms.push(atom.clone());
                }
                InlineAtom::Rule { width, height } => {
                    cur_w += *width;
                    cur_asc = cur_asc.max(*height);
                    cur_atoms.push(atom.clone());
                }
                InlineAtom::FootnoteMark { width, .. } => {
                    cur_w += *width;
                    cur_atoms.push(atom.clone());
                }
                InlineAtom::IndexEntry(_) => {
                    cur_atoms.push(atom.clone());
                }
                InlineAtom::Math(mbox) => {
                    if cur_w + mbox.width > max_width && !cur_atoms.is_empty() {
                        lines.push(BrokenLine {
                            atoms: std::mem::take(&mut cur_atoms),
                            ascent: cur_asc,
                            descent: cur_desc,
                            height: cur_asc + cur_desc + 3.0,
                            is_last_in_para: false,
                        });
                        cur_w = 0.0;
                        cur_asc = self.base_size * 0.78;
                        cur_desc = self.base_size * 0.25;
                    }
                    cur_w += mbox.width;
                    cur_asc = cur_asc.max(mbox.ascent);
                    cur_desc = cur_desc.max(mbox.descent);
                    cur_atoms.push(atom.clone());
                }
            }
        }

        if !cur_atoms.is_empty() {
            lines.push(BrokenLine {
                atoms: cur_atoms,
                ascent: cur_asc,
                descent: cur_desc,
                height: cur_asc + cur_desc + 3.0,
                is_last_in_para: true,
            });
        }

        lines
    }

    fn typeset_inline_atoms(
        &mut self,
        atoms: &[InlineAtom],
        start_x: f64,
        max_width: f64,
        _min_leading: f64,
    ) {
        let lines = self.break_atoms_into_lines(atoms, max_width);
        self.render_broken_lines(&lines, start_x, max_width);
    }

    fn render_broken_lines(&mut self, lines: &[BrokenLine], start_x: f64, max_width: f64) {
        for line in lines {
            self.ensure_space(line.height);
            let extra_top = (line.ascent - self.base_size * 0.78).max(0.0);
            self.cursor_y -= extra_top;
            let baseline_y = self.cursor_y;

            // Trim trailing spaces on line before calculating microtype justification slack
            let mut active_atoms = line.atoms.as_slice();
            while let Some(InlineAtom::Space(_)) = active_atoms.last() {
                active_atoms = &active_atoms[..active_atoms.len() - 1];
            }

            let mut total_line_w = 0.0f64;
            let mut space_count = 0usize;
            for a in active_atoms {
                match a {
                    InlineAtom::Space(sw) => {
                        total_line_w += *sw;
                        space_count += 1;
                    }
                    InlineAtom::Word { width, .. }
                    | InlineAtom::Rule { width, .. }
                    | InlineAtom::FootnoteMark { width, .. } => {
                        total_line_w += *width;
                    }
                    InlineAtom::Math(m) => {
                        total_line_w += m.width;
                    }
                    _ => {}
                }
            }

            // Microtype full justification: distribute horizontal slack across spaces on non-final lines
            let extra_per_space = if !line.is_last_in_para
                && space_count > 0
                && total_line_w >= max_width * 0.65
                && total_line_w < max_width
            {
                ((max_width - total_line_w) / (space_count as f64)).min(self.base_size * 0.45)
            } else {
                0.0
            };

            let mut x = start_x;
            for atom in active_atoms {
                match atom {
                    InlineAtom::LineBreak => {}
                    InlineAtom::Space(sw) => {
                        x += *sw + extra_per_space;
                    }
                    InlineAtom::Word {
                        text,
                        font,
                        size_scale,
                        color,
                        underline,
                        strikethrough,
                        raise_pt,
                        width,
                        link,
                    } => {
                        let draw_sz = self.base_size * *size_scale;
                        let y_pos = baseline_y + *raise_pt;
                        let canvas = self.current_canvas();
                        if let Some((r, g, b)) = color {
                            canvas.set_fill_rgb(*r, *g, *b);
                            canvas.set_stroke_rgb(*r, *g, *b);
                        }
                        canvas.draw_text(x, y_pos, *font, draw_sz, text);
                        if *underline {
                            canvas.draw_line(x, y_pos - 1.8, x + *width, y_pos - 1.8, 0.5);
                        }
                        if *strikethrough {
                            let mid_y = y_pos + draw_sz * 0.28;
                            canvas.draw_line(x, mid_y, x + *width, mid_y, 0.55);
                        }
                        if color.is_some() {
                            canvas.set_fill_rgb(0.05, 0.07, 0.12);
                            canvas.set_stroke_rgb(0.05, 0.07, 0.12);
                        }
                        if let Some(target) = link {
                            canvas.add_link(
                                x,
                                y_pos - 2.5,
                                x + *width,
                                y_pos + draw_sz * 0.90,
                                target.clone(),
                            );
                        }
                        x += *width;
                    }
                    InlineAtom::Rule { width, height } => {
                        self.current_canvas()
                            .fill_rect(x, baseline_y, *width, *height);
                        x += *width;
                    }
                    InlineAtom::FootnoteMark { num, text, width } => {
                        if *num == usize::MAX {
                            if let Some(t) = text {
                                let fn_no = self.footnote_counter.max(1);
                                self.page_footnotes.push((fn_no, t.clone()));
                            }
                        } else {
                            self.footnote_counter += 1;
                            let fn_no = self.footnote_counter;
                            if let Some(t) = text {
                                self.page_footnotes.push((fn_no, t.clone()));
                            } else if let Some(pending) = self.pending_footnotetext.take() {
                                self.page_footnotes.push((fn_no, pending));
                            }
                            let mark = fn_no.to_string();
                            let sz = self.base_size * 0.68;
                            let sup_y = baseline_y + self.base_size * 0.36;
                            self.current_canvas()
                                .draw_text(x, sup_y, FontId::Bold, sz, &mark);
                            x += *width;
                        }
                    }
                    InlineAtom::IndexEntry(term) => {
                        let pno = self.current_page_no();
                        let target_y = (baseline_y + 18.0).min(self.page_h - 36.0);
                        self.index_entries
                            .entry(term.clone())
                            .or_default()
                            .push((pno, target_y));
                    }
                    InlineAtom::Math(mbox) => {
                        mbox.render_to(self.current_canvas(), x, baseline_y);
                        x += mbox.width;
                    }
                }
            }

            self.cursor_y -= line.descent + self.base_size * 0.88;
        }
    }

    fn finish(self) -> Vec<u8> {
        let outlines: Vec<PdfOutlineEntry> = self
            .toc
            .iter()
            .map(|entry| {
                let title = if entry.number.is_empty() {
                    entry.title.clone()
                } else {
                    format!("{}  {}", entry.number, entry.title)
                };
                PdfOutlineEntry {
                    title,
                    level: entry.level,
                    page_idx: entry.page.saturating_sub(1),
                    y_pt: entry.y_pt,
                }
            })
            .collect();

        let doc = PdfDocument {
            title: self.cfg.title.clone(),
            author: self.cfg.authors.join(", "),
            subject: "Typeset by Kollyx Native LaTeX & 2D Math Engine".to_string(),
            pages: self.pages,
            outlines,
        };
        doc.to_bytes()
    }
}

struct BrokenLine {
    atoms: Vec<InlineAtom>,
    ascent: f64,
    descent: f64,
    height: f64,
    is_last_in_para: bool,
}

fn parse_pgfplots_coordinates(axis_code: &str) -> Vec<(f64, f64)> {
    let mut coords = Vec::new();
    let Some(pos) = axis_code.find("coordinates") else {
        return coords;
    };
    let after = axis_code[pos + "coordinates".len()..].trim_start();
    let Some((inner, _)) = read_braced(after) else {
        return coords;
    };
    let mut cur = inner.as_str();
    while let Some(open) = cur.find('(') {
        if let Some(close) = cur[open..].find(')') {
            let pair = &cur[open + 1..open + close];
            if let Some((xs, ys)) = pair.split_once(',') {
                if let (Ok(xv), Ok(yv)) = (xs.trim().parse::<f64>(), ys.trim().parse::<f64>()) {
                    coords.push((xv, yv));
                }
            }
            cur = &cur[open + close + 1..];
        } else {
            break;
        }
    }
    coords
}

fn match_fontsize_switch(rest: &str) -> Option<(f64, usize)> {
    for (cmd, scale) in [
        ("\\Huge", 2.05),
        ("\\huge", 1.72),
        ("\\LARGE", 1.48),
        ("\\Large", 1.28),
        ("\\large", 1.12),
        ("\\normalsize", 1.0),
        ("\\small", 0.90),
        ("\\footnotesize", 0.82),
        ("\\scriptsize", 0.72),
        ("\\tiny", 0.60),
    ] {
        if let Some(after) = rest.strip_prefix(cmd) {
            if after.is_empty() || !after.as_bytes()[0].is_ascii_alphabetic() {
                return Some((scale, cmd.len()));
            }
        }
    }
    None
}

fn format_enum_label(n: usize, template: Option<&str>) -> String {
    if let Some(tpl) = template {
        if tpl.contains("\\alph*") {
            let ch = (b'a' + ((n.saturating_sub(1) % 26) as u8)) as char;
            return tpl.replace("\\alph*", &ch.to_string());
        }
        if tpl.contains("\\Alph*") {
            let ch = (b'A' + ((n.saturating_sub(1) % 26) as u8)) as char;
            return tpl.replace("\\Alph*", &ch.to_string());
        }
        if tpl.contains("\\roman*") {
            let rom = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"]
                .get(n.saturating_sub(1))
                .copied()
                .unwrap_or("i");
            return tpl.replace("\\roman*", rom);
        }
        if tpl.contains("\\arabic*") {
            return tpl.replace("\\arabic*", &n.to_string());
        }
    }
    format!("{}.", n)
}

fn parse_tikz_coords(stmt: &str, ox: f64, oy: f64, scale: f64) -> Vec<(f64, f64)> {
    let mut pts = Vec::new();
    let mut cur = stmt;
    while let Some(open) = cur.find('(') {
        if let Some(close) = cur[open..].find(')') {
            let pair = &cur[open + 1..open + close];
            if let Some((xs, ys)) = pair.split_once(',') {
                if let (Ok(xv), Ok(yv)) = (xs.trim().parse::<f64>(), ys.trim().parse::<f64>()) {
                    pts.push((ox + xv * scale, oy + yv * scale));
                }
            }
            cur = &cur[open + close + 1..];
        } else {
            break;
        }
    }
    pts
}
