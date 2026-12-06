use crate::macro_expand::read_braced;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct AcronymDef {
    pub id: String,
    pub short: String,
    pub long: String,
    pub symbol: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TheoremStyleKind {
    Plain,      // bold header, italic body, blue accent box
    Definition, // bold header, upright Roman body, emerald/teal accent box
    Remark,     // italic header, upright Roman body, subtle gray border
}

#[derive(Debug, Clone)]
pub struct CustomTheoremSpec {
    pub display_name: String,
    pub style: TheoremStyleKind,
    pub shared_counter: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FormalBadgeSpec {
    pub prover: String,
    pub status: String,
    pub decl: String,
}

#[derive(Debug, Clone)]
pub struct FormalCoverageSpec {
    pub pct: usize,
    pub summary: String,
    pub provers: String,
}

#[derive(Debug, Clone, Default)]
pub struct PackageContext {
    pub acronyms: BTreeMap<String, AcronymDef>,
    pub used_acronyms: BTreeSet<String>,
    pub custom_theorems: BTreeMap<String, CustomTheoremSpec>,
    pub custom_colors: BTreeMap<String, (f64, f64, f64)>,
    pub index_terms: Vec<(String, usize)>, // (term, page_no) for imakeidx
    pub bib_style: String,                 // "numeric", "alphabetic", "authoryear"
    pub formal_badges: BTreeMap<String, FormalBadgeSpec>,
    pub formal_coverage: Option<FormalCoverageSpec>,
    pub lhead: Option<String>,
    pub chead: Option<String>,
    pub rhead: Option<String>,
    pub lfoot: Option<String>,
    pub cfoot: Option<String>,
    pub rfoot: Option<String>,
    pub twocolumn: bool,
}

impl PackageContext {
    pub fn new() -> Self {
        let mut custom_colors = BTreeMap::new();
        custom_colors.insert("red".to_string(), (0.82, 0.15, 0.15));
        custom_colors.insert("blue".to_string(), (0.15, 0.38, 0.88));
        custom_colors.insert("green".to_string(), (0.12, 0.58, 0.25));
        custom_colors.insert("teal".to_string(), (0.05, 0.52, 0.52));
        custom_colors.insert("purple".to_string(), (0.50, 0.18, 0.72));
        custom_colors.insert("orange".to_string(), (0.88, 0.42, 0.08));
        custom_colors.insert("gray".to_string(), (0.45, 0.48, 0.52));
        custom_colors.insert("black".to_string(), (0.05, 0.07, 0.12));

        Self {
            custom_colors,
            ..Default::default()
        }
    }
}

/// Preprocesses bundled packages (`physics`, `siunitx`, `mhchem`, `acronym`/`acro`/`glossaries`,
/// `\newtheorem`, `\definecolor`, `\colorlet`, `fancyhdr`, and `\( ... \)`) into canonical LaTeX + math primitives.
pub fn preprocess_packages(source: &str, ctx: &mut PackageContext) -> String {
    let mut lines_out = Vec::new();
    let mut active_thm_style = TheoremStyleKind::Plain;

    for line in source.lines() {
        let trimmed = line.trim();
        let uncommented = trimmed.trim_start_matches('%').trim();

        if let Some(rest) = uncommented.strip_prefix("\\klxformalcoverage") {
            if let Some((pct_s, r1)) = read_braced(rest.trim_start()) {
                if let Some((summary, r2)) = read_braced(r1.trim_start()) {
                    let provers = read_braced(r2.trim_start())
                        .map(|(p, _)| p)
                        .unwrap_or_default();
                    let pct = pct_s.trim().parse::<usize>().unwrap_or(100);
                    ctx.formal_coverage = Some(FormalCoverageSpec {
                        pct,
                        summary,
                        provers,
                    });
                }
            }
            continue;
        }

        if let Some(rest) = uncommented.strip_prefix("\\klxformalbadge") {
            if let Some((lbl, r1)) = read_braced(rest.trim_start()) {
                if let Some((prover, r2)) = read_braced(r1.trim_start()) {
                    if let Some((status, r3)) = read_braced(r2.trim_start()) {
                        if let Some((decl, _)) = read_braced(r3.trim_start()) {
                            ctx.formal_badges.insert(
                                lbl.trim().to_string(),
                                FormalBadgeSpec {
                                    prover: prover.trim().to_string(),
                                    status: status.trim().to_string(),
                                    decl: decl.trim().to_string(),
                                },
                            );
                        }
                    }
                }
            }
            continue;
        }

        // Check \documentclass[twocolumn,...] or biblatex style
        if trimmed.starts_with("\\documentclass") && trimmed.contains("twocolumn") {
            ctx.twocolumn = true;
        }
        if trimmed.contains("style=authoryear") || trimmed.contains("authoryear") {
            ctx.bib_style = "authoryear".to_string();
        } else if trimmed.contains("style=alphabetic") || trimmed.contains("alphabetic") {
            ctx.bib_style = "alphabetic".to_string();
        }
        if trimmed == "\\twocolumn" {
            ctx.twocolumn = true;
            continue;
        }
        if trimmed == "\\onecolumn" || trimmed == "\\makeindex" {
            if trimmed == "\\onecolumn" {
                ctx.twocolumn = false;
            }
            continue;
        }

        // \theoremstyle{plain | definition | remark}
        if let Some(rest) = trimmed.strip_prefix("\\theoremstyle") {
            if let Some((st_name, _)) = read_braced(rest.trim_start()) {
                active_thm_style = match st_name.trim() {
                    "definition" => TheoremStyleKind::Definition,
                    "remark" => TheoremStyleKind::Remark,
                    _ => TheoremStyleKind::Plain,
                };
            }
            continue;
        }

        // thmtools \declaretheorem[style=..., name=..., sibling=...]{env}
        if let Some(rest) = trimmed.strip_prefix("\\declaretheorem") {
            let mut cur = rest.trim_start().trim_start_matches('*').trim_start();
            let mut style = active_thm_style;
            let mut disp_name: Option<String> = None;
            let mut shared = None;
            if cur.starts_with('[') {
                if let Some(c) = cur.find(']') {
                    let opts = &cur[1..c];
                    for part in opts.split(',') {
                        if let Some((k, v)) = part.split_once('=') {
                            let val = v.trim().trim_matches('{').trim_matches('}');
                            match k.trim() {
                                "style" => {
                                    style = match val {
                                        "definition" => TheoremStyleKind::Definition,
                                        "remark" => TheoremStyleKind::Remark,
                                        _ => TheoremStyleKind::Plain,
                                    };
                                }
                                "name" | "title" => disp_name = Some(val.to_string()),
                                "sibling" | "numberlike" => shared = Some(val.to_string()),
                                _ => {}
                            }
                        }
                    }
                    cur = cur[c + 1..].trim_start();
                }
            }
            if let Some((env_name, _)) = read_braced(cur) {
                let ename = env_name.trim().to_string();
                let dname = disp_name.unwrap_or_else(|| {
                    let mut chs = ename.chars();
                    match chs.next() {
                        Some(f) => f.to_uppercase().collect::<String>() + chs.as_str(),
                        None => ename.clone(),
                    }
                });
                ctx.custom_theorems.insert(
                    ename,
                    CustomTheoremSpec {
                        display_name: dname,
                        style,
                        shared_counter: shared,
                    },
                );
            }
            continue;
        }

        // \newtheorem{conjecture}{Conjecture} or \newtheorem{lem}[theorem]{Lemma}
        if let Some(rest) = trimmed.strip_prefix("\\newtheorem") {
            let rest = rest.trim_start().trim_start_matches('*').trim_start();
            if let Some((env_name, after_env)) = read_braced(rest) {
                let mut after = after_env.trim_start();
                let mut shared = None;
                if after.starts_with('[') {
                    if let Some(close) = after.find(']') {
                        shared = Some(after[1..close].trim().to_string());
                        after = after[close + 1..].trim_start();
                    }
                }
                if let Some((display_name, _)) = read_braced(after) {
                    ctx.custom_theorems.insert(
                        env_name.trim().to_string(),
                        CustomTheoremSpec {
                            display_name: display_name.trim().to_string(),
                            style: active_thm_style,
                            shared_counter: shared,
                        },
                    );
                }
            }
            continue;
        }

        // \definecolor{name}{model}{spec}
        if let Some(rest) = trimmed.strip_prefix("\\definecolor") {
            if let Some((name, after1)) = read_braced(rest.trim_start()) {
                if let Some((model, after2)) = read_braced(after1.trim_start()) {
                    if let Some((spec, _)) = read_braced(after2.trim_start()) {
                        if let Some(rgb) = parse_color_spec(model.trim(), spec.trim()) {
                            ctx.custom_colors.insert(name.trim().to_string(), rgb);
                        }
                    }
                }
            }
            continue;
        }

        // \colorlet{name}{existing}
        if let Some(rest) = trimmed.strip_prefix("\\colorlet") {
            if let Some((name, after1)) = read_braced(rest.trim_start()) {
                if let Some((base, _)) = read_braced(after1.trim_start()) {
                    if let Some(&rgb) = ctx.custom_colors.get(base.trim()) {
                        ctx.custom_colors.insert(name.trim().to_string(), rgb);
                    }
                }
            }
            continue;
        }

        // fancyhdr commands: \lhead, \chead, \rhead, \lfoot, \cfoot, \rfoot
        if try_parse_fancyhdr(trimmed, ctx) {
            continue;
        }

        // Acronym definitions:
        // \newacronym{id}{SHORT}{Long}
        if let Some(rest) = trimmed.strip_prefix("\\newacronym") {
            if let Some((id, a1)) = read_braced(rest.trim_start()) {
                if let Some((short, a2)) = read_braced(a1.trim_start()) {
                    if let Some((long, _)) = read_braced(a2.trim_start()) {
                        ctx.acronyms.insert(
                            id.trim().to_string(),
                            AcronymDef {
                                id: id.trim().to_string(),
                                short: short.trim().to_string(),
                                long: long.trim().to_string(),
                                symbol: None,
                            },
                        );
                    }
                }
            }
            continue;
        }

        // \newglossaryentry{id}{name={...}, symbol={...}, description={...}}
        if let Some(rest) = trimmed.strip_prefix("\\newglossaryentry") {
            if let Some((id, a1)) = read_braced(rest.trim_start()) {
                if let Some((kv_body, _)) = read_braced(a1.trim_start()) {
                    let mut short = id.trim().to_string();
                    let mut long = id.trim().to_string();
                    let mut sym = None;
                    for part in kv_body.split(',') {
                        if let Some((k, v)) = part.split_once('=') {
                            let val = v.trim().trim_matches('{').trim_matches('}').trim();
                            match k.trim() {
                                "name" | "short" => short = val.to_string(),
                                "description" | "long" => long = val.to_string(),
                                "symbol" => sym = Some(val.to_string()),
                                _ => {}
                            }
                        }
                    }
                    ctx.acronyms.insert(
                        id.trim().to_string(),
                        AcronymDef {
                            id: id.trim().to_string(),
                            short,
                            long,
                            symbol: sym,
                        },
                    );
                }
            }
            continue;
        }

        // \acrodef{id}[SHORT]{Long} or \acrodef{id}{Long}
        if let Some(rest) = trimmed.strip_prefix("\\acrodef") {
            if let Some((id, a1)) = read_braced(rest.trim_start()) {
                let mut after = a1.trim_start();
                let mut short = id.trim().to_string();
                if after.starts_with('[') {
                    if let Some(c) = after.find(']') {
                        short = after[1..c].trim().to_string();
                        after = after[c + 1..].trim_start();
                    }
                }
                if let Some((long, _)) = read_braced(after) {
                    ctx.acronyms.insert(
                        id.trim().to_string(),
                        AcronymDef {
                            id: id.trim().to_string(),
                            short,
                            long: long.trim().to_string(),
                            symbol: None,
                        },
                    );
                }
            }
            continue;
        }

        // \DeclareAcronym{id}{short=..., long=...}
        if let Some(rest) = trimmed.strip_prefix("\\DeclareAcronym") {
            if let Some((id, a1)) = read_braced(rest.trim_start()) {
                if let Some((kv_body, _)) = read_braced(a1.trim_start()) {
                    let mut short = id.trim().to_string();
                    let mut long = id.trim().to_string();
                    for part in kv_body.split(',') {
                        if let Some((k, v)) = part.split_once('=') {
                            let val = v.trim().trim_matches('{').trim_matches('}').trim();
                            match k.trim() {
                                "short" => short = val.to_string(),
                                "long" => long = val.to_string(),
                                _ => {}
                            }
                        }
                    }
                    ctx.acronyms.insert(
                        id.trim().to_string(),
                        AcronymDef {
                            id: id.trim().to_string(),
                            short,
                            long,
                            symbol: None,
                        },
                    );
                }
            }
            continue;
        }

        lines_out.push(line);
    }

    let joined = lines_out.join("\n");
    let unicode_normalized = normalize_unicode_math(&joined);
    let normalized_delims = normalize_math_delimiters(&unicode_normalized);
    let after_acronyms = expand_acronyms_and_bundled_commands(&normalized_delims, ctx);
    expand_physics_siunitx_mhchem(&after_acronyms)
}

fn parse_color_spec(model: &str, spec: &str) -> Option<(f64, f64, f64)> {
    match model {
        "RGB" => {
            let nums: Vec<f64> = spec
                .split(',')
                .filter_map(|s| s.trim().parse::<f64>().ok())
                .collect();
            if nums.len() == 3 {
                return Some((nums[0] / 255.0, nums[1] / 255.0, nums[2] / 255.0));
            }
        }
        "rgb" => {
            let nums: Vec<f64> = spec
                .split(',')
                .filter_map(|s| s.trim().parse::<f64>().ok())
                .collect();
            if nums.len() == 3 {
                return Some((nums[0], nums[1], nums[2]));
            }
        }
        "HTML" => {
            let hex = spec.trim_start_matches('#');
            if hex.len() == 6 {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f64 / 255.0;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f64 / 255.0;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f64 / 255.0;
                return Some((r, g, b));
            }
        }
        _ => {}
    }
    None
}

fn try_parse_fancyhdr(trimmed: &str, ctx: &mut PackageContext) -> bool {
    for (cmd, slot) in [
        ("\\lhead", "lhead"),
        ("\\chead", "chead"),
        ("\\rhead", "rhead"),
        ("\\lfoot", "lfoot"),
        ("\\cfoot", "cfoot"),
        ("\\rfoot", "rfoot"),
    ] {
        if let Some(rest) = trimmed.strip_prefix(cmd) {
            if let Some((val, _)) = read_braced(rest.trim_start()) {
                match slot {
                    "lhead" => ctx.lhead = Some(val),
                    "chead" => ctx.chead = Some(val),
                    "rhead" => ctx.rhead = Some(val),
                    "lfoot" => ctx.lfoot = Some(val),
                    "cfoot" => ctx.cfoot = Some(val),
                    "rfoot" => ctx.rfoot = Some(val),
                    _ => {}
                }
                return true;
            }
        }
    }
    false
}

/// Converts direct UTF-8 Unicode mathematical symbols (`unicode-math` / `fontspec`) into
/// canonical LaTeX math tokens so authors can write `∀ x ∈ ℝ, α + β ≥ 0` directly in UTF-8.
fn normalize_unicode_math(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            'α' => out.push_str("\\alpha "),
            'β' => out.push_str("\\beta "),
            'γ' => out.push_str("\\gamma "),
            'δ' => out.push_str("\\delta "),
            'ε' | 'ϵ' => out.push_str("\\epsilon "),
            'ζ' => out.push_str("\\zeta "),
            'η' => out.push_str("\\eta "),
            'θ' => out.push_str("\\theta "),
            'λ' => out.push_str("\\lambda "),
            'μ' => out.push_str("\\mu "),
            'π' => out.push_str("\\pi "),
            'ρ' => out.push_str("\\rho "),
            'σ' => out.push_str("\\sigma "),
            'τ' => out.push_str("\\tau "),
            'φ' | 'ϕ' => out.push_str("\\phi "),
            'ψ' => out.push_str("\\psi "),
            'ω' => out.push_str("\\omega "),
            'Γ' => out.push_str("\\Gamma "),
            'Δ' => out.push_str("\\Delta "),
            'Θ' => out.push_str("\\Theta "),
            'Λ' => out.push_str("\\Lambda "),
            'Π' => out.push_str("\\Pi "),
            'Σ' => out.push_str("\\Sigma "),
            'Φ' => out.push_str("\\Phi "),
            'Ψ' => out.push_str("\\Psi "),
            'Ω' => out.push_str("\\Omega "),
            'ℤ' => out.push_str("\\mathbb{Z}"),
            'ℚ' => out.push_str("\\mathbb{Q}"),
            'ℝ' => out.push_str("\\mathbb{R}"),
            'ℂ' => out.push_str("\\mathbb{C}"),
            'ℕ' => out.push_str("\\mathbb{N}"),
            '𝔽' => out.push_str("\\mathbb{F}"),
            '∀' => out.push_str("\\forall "),
            '∃' => out.push_str("\\exists "),
            '∈' => out.push_str("\\in "),
            '∉' => out.push_str("\\notin "),
            '⊂' => out.push_str("\\subset "),
            '⊆' => out.push_str("\\subseteq "),
            '∪' => out.push_str("\\cup "),
            '∩' => out.push_str("\\cap "),
            '⊕' => out.push_str("\\oplus "),
            '⊗' => out.push_str("\\otimes "),
            '≅' => out.push_str("\\cong "),
            '≈' => out.push_str("\\approx "),
            '≠' => out.push_str("\\neq "),
            '≤' => out.push_str("\\le "),
            '≥' => out.push_str("\\ge "),
            '±' => out.push_str("\\pm "),
            '×' => out.push_str("\\times "),
            '·' => out.push_str("\\cdot "),
            '∂' => out.push_str("\\partial "),
            '∇' => out.push_str("\\nabla "),
            '∞' => out.push_str("\\infty "),
            '∅' => out.push_str("\\emptyset "),
            '→' => out.push_str("\\to "),
            '←' => out.push_str("\\leftarrow "),
            '↔' => out.push_str("\\leftrightarrow "),
            '⇒' => out.push_str("\\Rightarrow "),
            '⇔' => out.push_str("\\Leftrightarrow "),
            '∑' => out.push_str("\\sum "),
            '∏' => out.push_str("\\prod "),
            '∫' => out.push_str("\\int "),
            '⟨' => out.push_str("\\langle "),
            '⟩' => out.push_str("\\rangle "),
            '‖' => out.push_str("\\Vert "),
            _ => out.push(ch),
        }
    }
    out
}

/// Converts `\(...\)` to `$...$` so both inline math delimiters work seamlessly everywhere.
fn normalize_math_delimiters(text: &str) -> String {
    text.replace("\\(", "$").replace("\\)", "$")
}

fn expand_acronyms_and_bundled_commands(text: &str, ctx: &mut PackageContext) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    let bytes = text.as_bytes();

    while pos < bytes.len() {
        if bytes[pos] == b'\\' {
            let rest = &text[pos..];

            if rest.starts_with("\\acresetall") || rest.starts_with("\\glsresetall") {
                ctx.used_acronyms.clear();
                pos += if rest.starts_with("\\acresetall") {
                    11
                } else {
                    12
                };
                continue;
            }

            if rest.starts_with("\\printacronyms") || rest.starts_with("\\printglossary") {
                out.push_str("\n\\section*{Acronyms and Glossary}\n\\begin{description}\n");
                for def in ctx.acronyms.values() {
                    out.push_str(&format!("\\item[{}] {}\n", def.short, def.long));
                }
                out.push_str("\\end{description}\n");
                pos += if rest.starts_with("\\printacronyms") {
                    14
                } else {
                    14
                };
                continue;
            }

            for (cmd, mode) in [
                ("\\acf", "full"),
                ("\\acl", "long"),
                ("\\acs", "short"),
                ("\\ac", "auto"),
                ("\\gls", "auto"),
            ] {
                if let Some(after_cmd) = rest.strip_prefix(cmd) {
                    if after_cmd.is_empty() || !after_cmd.as_bytes()[0].is_ascii_alphabetic() {
                        if let Some((id_raw, after_arg)) = read_braced(after_cmd.trim_start()) {
                            let id = id_raw.trim();
                            let replacement = if let Some(def) = ctx.acronyms.get(id) {
                                match mode {
                                    "short" => def.short.clone(),
                                    "long" => def.long.clone(),
                                    "full" => format!("{} ({})", def.long, def.short),
                                    _ => {
                                        if ctx.used_acronyms.insert(id.to_string()) {
                                            format!("{} ({})", def.long, def.short)
                                        } else {
                                            def.short.clone()
                                        }
                                    }
                                }
                            } else {
                                id.to_uppercase()
                            };
                            out.push_str(&replacement);
                            pos = text.len() - after_arg.len();
                            break;
                        }
                    }
                }
            }
            if pos < bytes.len() && out.len() > 0 && text.len() - pos != rest.len() {
                continue;
            }
        }

        let ch = text[pos..].chars().next().unwrap();
        out.push(ch);
        pos += ch.len_utf8();
    }

    out
}

/// Expands `physics`, `siunitx`, and `mhchem` commands anywhere in text or math mode.
pub fn expand_physics_siunitx_mhchem(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 256);
    let mut pos = 0usize;
    let bytes = text.as_bytes();

    while pos < bytes.len() {
        if bytes[pos] == b'\\' {
            let rest = &text[pos..];
            if let Some((expanded, consumed)) = try_expand_scientific_macro(rest) {
                out.push_str(&expanded);
                pos += consumed;
                continue;
            }
        }
        let ch = text[pos..].chars().next().unwrap();
        out.push(ch);
        pos += ch.len_utf8();
    }

    out
}

fn try_expand_scientific_macro(rest: &str) -> Option<(String, usize)> {
    let mut cmd_end = 1;
    while cmd_end < rest.len() && rest.as_bytes()[cmd_end].is_ascii_alphabetic() {
        cmd_end += 1;
    }
    if cmd_end == 1 {
        return None;
    }
    let cmd = &rest[1..cmd_end];
    let mut cursor = &rest[cmd_end..];

    match cmd {
        // --- physics package ---
        "dv" | "pdv" | "fdv" => {
            let sym = match cmd {
                "dv" => "d",
                "pdv" => "\\partial ",
                _ => "\\delta ",
            };
            let mut order = None;
            let trimmed = cursor.trim_start();
            if trimmed.starts_with('[') {
                if let Some(c) = trimmed.find(']') {
                    order = Some(trimmed[1..c].trim().to_string());
                    cursor = &trimmed[c + 1..];
                }
            }
            let (arg1, after1) = read_braced(cursor.trim_start())?;
            if let Some((arg2, after2)) = read_braced(after1.trim_start()) {
                let consumed = rest.len() - after2.len();
                let exp = match order {
                    Some(n) => format!(
                        "\\frac{{{}^{{{}}} {}}}{{{} {}^{{{}}}}}",
                        sym, n, arg1, sym, arg2, n
                    ),
                    None => format!("\\frac{{{} {}}}{{{} {}}}", sym, arg1, sym, arg2),
                };
                return Some((exp, consumed));
            } else {
                let consumed = rest.len() - after1.len();
                let exp = match order {
                    Some(n) => format!("\\frac{{{}^{{{}}}}}{{{} {}^{{{}}}}}", sym, n, sym, arg1, n),
                    None => format!("\\frac{{{}}}{{{} {}}}", sym, sym, arg1),
                };
                return Some((exp, consumed));
            }
        }
        "bra" => {
            let (a, after) = read_braced(cursor.trim_start())?;
            return Some((format!("\\langle {} |", a), rest.len() - after.len()));
        }
        "ket" => {
            let (a, after) = read_braced(cursor.trim_start())?;
            return Some((format!("| {} \\rangle", a), rest.len() - after.len()));
        }
        "braket" | "ip" => {
            let (a, after1) = read_braced(cursor.trim_start())?;
            let (b, after2) = read_braced(after1.trim_start())?;
            return Some((
                format!("\\langle {} \\mid {} \\rangle", a, b),
                rest.len() - after2.len(),
            ));
        }
        "dyad" => {
            let (a, after1) = read_braced(cursor.trim_start())?;
            let (b, after2) = read_braced(after1.trim_start())?;
            return Some((
                format!("| {} \\rangle\\langle {} |", a, b),
                rest.len() - after2.len(),
            ));
        }
        "ev" => {
            let (a, after1) = read_braced(cursor.trim_start())?;
            if let Some((psi, after2)) = read_braced(after1.trim_start()) {
                return Some((
                    format!("\\langle {} \\mid {} \\mid {} \\rangle", psi, a, psi),
                    rest.len() - after2.len(),
                ));
            }
            return Some((
                format!("\\langle {} \\rangle", a),
                rest.len() - after1.len(),
            ));
        }
        "mel" => {
            let (n, a1) = read_braced(cursor.trim_start())?;
            let (op, a2) = read_braced(a1.trim_start())?;
            let (m, a3) = read_braced(a2.trim_start())?;
            return Some((
                format!("\\langle {} \\mid {} \\mid {} \\rangle", n, op, m),
                rest.len() - a3.len(),
            ));
        }
        "comm" => {
            let (a, a1) = read_braced(cursor.trim_start())?;
            let (b, a2) = read_braced(a1.trim_start())?;
            return Some((
                format!("\\left[ {}, {} \\right]", a, b),
                rest.len() - a2.len(),
            ));
        }
        "acomm" | "pb" => {
            let (a, a1) = read_braced(cursor.trim_start())?;
            let (b, a2) = read_braced(a1.trim_start())?;
            return Some((
                format!("\\left\\{{ {}, {} \\right\\}}", a, b),
                rest.len() - a2.len(),
            ));
        }

        // --- siunitx package ---
        "SI" | "qty" => {
            let (val, a1) = read_braced(cursor.trim_start())?;
            let (unit, a2) = read_braced(a1.trim_start())?;
            let formatted = format!(
                "{}~\\mathrm{{{}}}",
                format_si_number(&val),
                format_si_unit(&unit)
            );
            return Some((formatted, rest.len() - a2.len()));
        }
        "si" | "unit" => {
            let (unit, a1) = read_braced(cursor.trim_start())?;
            return Some((
                format!("\\mathrm{{{}}}", format_si_unit(&unit)),
                rest.len() - a1.len(),
            ));
        }
        "num" => {
            let (val, a1) = read_braced(cursor.trim_start())?;
            return Some((format_si_number(&val), rest.len() - a1.len()));
        }
        "ang" => {
            let (val, a1) = read_braced(cursor.trim_start())?;
            return Some((format!("{}^{{\\circ}}", val), rest.len() - a1.len()));
        }

        // --- mhchem package ---
        "ce" | "pu" => {
            let (formula, a1) = read_braced(cursor.trim_start())?;
            return Some((format_mhchem(&formula), rest.len() - a1.len()));
        }

        _ => None,
    }
}

fn format_si_number(val: &str) -> String {
    if let Some((mantissa, exp)) = val.split_once('e').or_else(|| val.split_once('E')) {
        format!("{} \\times 10^{{{}}}", mantissa.trim(), exp.trim())
    } else {
        val.trim().to_string()
    }
}

fn format_si_unit(unit: &str) -> String {
    unit.replace("\\meter", "m")
        .replace("\\second", "s")
        .replace("\\kilogram", "kg")
        .replace("\\kelvin", "K")
        .replace("\\ampere", "A")
        .replace("\\mol", "mol")
        .replace("\\joule", "J")
        .replace("\\watt", "W")
        .replace("\\hertz", "Hz")
        .replace("\\newton", "N")
        .replace("\\pascal", "Pa")
        .replace("\\volt", "V")
        .replace("\\ohm", "\\Omega")
        .replace("\\micro", "\\mu ")
        .replace("\\per", "/")
        .replace('.', "\\cdot ")
}

fn format_mhchem(ce: &str) -> String {
    let mut s = ce
        .replace("<=>", " \\leftrightarrow ")
        .replace("->", " \\to ")
        .replace("<-", " \\leftarrow ");

    // Convert chemical formulas like H2O -> \mathrm{H}_2\mathrm{O}
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_ascii_digit()
            && i > 0
            && (chars[i - 1].is_ascii_alphabetic() || chars[i - 1] == ')')
        {
            out.push_str(&format!("_{{{}}}", ch));
        } else if ch == '^' {
            out.push('^');
        } else {
            out.push(ch);
        }
        i += 1;
    }
    s = out;
    s
}
