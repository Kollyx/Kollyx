//! CSS-inspired stylesheet parser and compiler for Kollyx PDFs, HTML, and slides.
//!
//! Supports semantic academic selectors (`page`, `slide`, `section`, `theorem`,
//! `definition`, `proof`, `equation`, `figure`, `code`, `header`, `footer`) and
//! optional `:dark` prefix (`:dark page`, `:dark slide`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleSelector {
    pub dark: bool,
    pub element: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleRule {
    pub selectors: Vec<StyleSelector>,
    pub declarations: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleSheet {
    pub rules: Vec<StyleRule>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PdfStyleOverrides {
    pub page_bg: Option<(f64, f64, f64)>,
    pub page_fg: Option<(f64, f64, f64)>,
    pub accent: Option<(f64, f64, f64)>,
    pub margin_pt: Option<f64>,
    pub font_size_pt: Option<f64>,
    pub slide_bg: Option<(f64, f64, f64)>,
    pub slide_fg: Option<(f64, f64, f64)>,
    pub theorem_bg: Option<(f64, f64, f64)>,
    pub theorem_border: Option<(f64, f64, f64)>,
}

impl StyleSheet {
    pub fn parse(src: &str) -> Result<Self, String> {
        let cleaned = strip_comments(src);
        let mut rules = Vec::new();
        let mut rest = cleaned.trim();

        while !rest.is_empty() {
            let Some(open_idx) = rest.find('{') else {
                return Err(format!(
                    "expected `{{` after stylesheet selector near `{}`",
                    rest.chars().take(24).collect::<String>()
                ));
            };
            let sel_raw = rest[..open_idx].trim();
            if sel_raw.is_empty() {
                return Err("empty selector before `{` in stylesheet".to_string());
            }
            let after_open = &rest[open_idx + 1..];
            let Some(close_idx) = after_open.find('}') else {
                return Err(format!("unclosed `{{` for selector `{sel_raw}`"));
            };
            let body_raw = after_open[..close_idx].trim();
            rest = after_open[close_idx + 1..].trim();

            let mut selectors = Vec::new();
            for part in sel_raw.split(',') {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                let (dark, elem) = if let Some(after) = part.strip_prefix(":dark") {
                    (true, after.trim())
                } else {
                    (false, part)
                };
                if elem.is_empty() {
                    return Err(format!("missing element name in selector `{part}`"));
                }
                selectors.push(StyleSelector {
                    dark,
                    element: elem.to_ascii_lowercase(),
                });
            }
            if selectors.is_empty() {
                return Err(format!("no valid selectors in `{sel_raw}`"));
            }

            let mut declarations = BTreeMap::new();
            for decl in body_raw.split(';') {
                let decl = decl.trim();
                if decl.is_empty() {
                    continue;
                }
                let Some((k, v)) = decl.split_once(':') else {
                    return Err(format!(
                        "expected `property: value;` in `{sel_raw}`, found `{decl}`"
                    ));
                };
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_string();
                if key.is_empty() || val.is_empty() {
                    return Err(format!("empty property or value in `{decl}`"));
                }
                declarations.insert(key, val);
            }
            rules.push(StyleRule {
                selectors,
                declarations,
            });
        }

        Ok(Self { rules })
    }

    /// Resolves PDF typesetting overrides from matching rules (`dark = false/true`).
    pub fn resolved_pdf_theme(&self, dark: bool) -> PdfStyleOverrides {
        let mut out = PdfStyleOverrides::default();
        for pass_dark in [false, true] {
            if pass_dark && !dark {
                continue;
            }
            for rule in &self.rules {
                for sel in &rule.selectors {
                    if sel.dark != pass_dark {
                        continue;
                    }
                    match sel.element.as_str() {
                        "page" => {
                            if let Some(c) = rule
                                .declarations
                                .get("background")
                                .and_then(|v| parse_color(v))
                            {
                                out.page_bg = Some(c);
                            }
                            if let Some(c) =
                                rule.declarations.get("color").and_then(|v| parse_color(v))
                            {
                                out.page_fg = Some(c);
                            }
                            if let Some(c) = rule
                                .declarations
                                .get("accent-color")
                                .and_then(|v| parse_color(v))
                            {
                                out.accent = Some(c);
                            }
                            if let Some(m) = rule
                                .declarations
                                .get("margin")
                                .and_then(|v| parse_length_pt(v))
                            {
                                out.margin_pt = Some(m);
                            }
                            if let Some(fs) = rule
                                .declarations
                                .get("font-size")
                                .and_then(|v| parse_length_pt(v))
                            {
                                out.font_size_pt = Some(fs);
                            }
                        }
                        "slide" => {
                            if let Some(c) = rule
                                .declarations
                                .get("background")
                                .and_then(|v| parse_color(v))
                            {
                                out.slide_bg = Some(c);
                            }
                            if let Some(c) =
                                rule.declarations.get("color").and_then(|v| parse_color(v))
                            {
                                out.slide_fg = Some(c);
                            }
                            if let Some(c) = rule
                                .declarations
                                .get("accent-color")
                                .and_then(|v| parse_color(v))
                            {
                                out.accent = Some(c);
                            }
                        }
                        "theorem" | "definition" => {
                            if let Some(c) = rule
                                .declarations
                                .get("background")
                                .and_then(|v| parse_color(v))
                            {
                                out.theorem_bg = Some(c);
                            }
                            if let Some(c) = rule
                                .declarations
                                .get("border-left")
                                .and_then(|v| v.split_whitespace().find_map(parse_color))
                            {
                                out.theorem_border = Some(c);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        out
    }

    /// Compiles this stylesheet into standard CSS for HTML and web slides output.
    pub fn to_css(&self, dark: bool) -> String {
        let mut css = String::new();
        for rule in &self.rules {
            let matching_sels: Vec<String> = rule
                .selectors
                .iter()
                .filter(|s| !s.dark || dark)
                .map(|s| {
                    let target = match s.element.as_str() {
                        "page" => "body, .klx-page",
                        "slide" => ".klx-slide, section.slide",
                        "section" => "h1, h2, .klx-section",
                        "theorem" => ".klx-theorem, .theorem",
                        "definition" => ".klx-definition, .definition",
                        "proof" => ".klx-proof, .proof",
                        "equation" => ".klx-equation, .equation",
                        "figure" => "figure, .klx-figure",
                        "code" => "pre, code",
                        "header" => "header",
                        "footer" => "footer",
                        other => other,
                    };
                    if s.dark {
                        format!("[data-theme=\"dark\"] {target}, {target}")
                    } else {
                        target.to_string()
                    }
                })
                .collect();
            if matching_sels.is_empty() {
                continue;
            }
            let _ = writeln!(css, "{} {{", matching_sels.join(", "));
            for (k, v) in &rule.declarations {
                if k == "qed-symbol" || k == "aspect-ratio" {
                    continue;
                }
                let css_key = if k == "title-color" {
                    "color"
                } else {
                    k.as_str()
                };
                let _ = writeln!(css, "  {css_key}: {v};");
            }
            let _ = writeln!(css, "}}");
        }
        css
    }
}

fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push(' ');
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else {
            let ch = src[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

pub fn parse_color(raw: &str) -> Option<(f64, f64, f64)> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f64 / 255.0;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f64 / 255.0;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f64 / 255.0;
        Some((r, g, b))
    } else if hex.len() == 3 {
        let r = u8::from_str_radix(&hex[0..1], 16).ok()? as f64 / 15.0;
        let g = u8::from_str_radix(&hex[1..2], 16).ok()? as f64 / 15.0;
        let b = u8::from_str_radix(&hex[2..3], 16).ok()? as f64 / 15.0;
        Some((r, g, b))
    } else {
        None
    }
}

pub fn parse_length_pt(raw: &str) -> Option<f64> {
    let token = raw.split_whitespace().next()?;
    if let Some(num) = token.strip_suffix("pt") {
        num.parse::<f64>().ok()
    } else if let Some(num) = token.strip_suffix("mm") {
        num.parse::<f64>().ok().map(|v| v * 2.83464567)
    } else if let Some(num) = token.strip_suffix("cm") {
        num.parse::<f64>().ok().map(|v| v * 28.3464567)
    } else if let Some(num) = token.strip_suffix("px") {
        num.parse::<f64>().ok().map(|v| v * 0.75)
    } else {
        token.parse::<f64>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kxs_stylesheet_and_compiles_css_and_pdf_theme() {
        let src = r#"
/* Academic theme prototype */
page {
    background: #ffffff;
    color: #1a1f29;
    margin: 24mm;
    font-size: 11pt;
}

theorem, definition {
    background: #f4f7fb;
    border-left: 3pt solid #2563eb;
}

:dark page {
    background: #11151e;
    color: #e5e9f0;
}
"#;
        let sheet = StyleSheet::parse(src).unwrap();
        assert_eq!(sheet.rules.len(), 3);

        let light = sheet.resolved_pdf_theme(false);
        assert!(light.page_bg.is_some());
        assert!((light.margin_pt.unwrap() - 24.0 * 2.83464567).abs() < 0.01);
        assert_eq!(light.font_size_pt, Some(11.0));
        assert!(light.theorem_border.is_some());

        let dark = sheet.resolved_pdf_theme(true);
        let (r, g, b) = dark.page_bg.unwrap();
        assert!((r - 0x11 as f64 / 255.0).abs() < 0.01);
        assert!((g - 0x15 as f64 / 255.0).abs() < 0.01);
        assert!((b - 0x1e as f64 / 255.0).abs() < 0.01);

        let css = sheet.to_css(true);
        assert!(css.contains("body, .klx-page"));
        assert!(css.contains(".klx-theorem, .theorem"));
        assert!(css.contains("#11151e"));
    }

    #[test]
    fn renders_pdf_with_custom_page_style() {
        let sheet = StyleSheet::parse("page { background: #102030; color: #f0f4f8; }").unwrap();
        let cfg = crate::TypesetConfig {
            preset: crate::LayoutPreset::Ams,
            title: "Styled".to_string(),
            authors: vec!["Ada".to_string()],
            anonymize: false,
            dark_mode: false,
            bib_entries: Vec::new(),
            style: Some(sheet),
            plots: BTreeMap::new(),
        };
        let pdf = crate::render_latex_to_pdf("\\section{Intro}\nHello world.", &cfg);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("0.063 0.125 0.188 rg"));
    }
}
