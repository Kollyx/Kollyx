use crate::fonts::{FontId, SymbolClass};
use crate::macro_expand::{extract_and_expand_macros, read_braced};
use crate::math::{AccentKind, DelimKind, MathNode, MathStyle, clean_tex_text, parse_math_nodes};
use crate::packages::{PackageContext, preprocess_packages};
use crate::tikzcd::{CdArrowStyle, CdLabelSide, parse_and_layout_tikzcd};

/// CSS stylesheet for Kollyx's 2D HTML/SVG mathematical formula and commutative diagram renderer.
pub const KLX_MATH_CSS: &str = r#"
  .klx-math-inline { font-family: "Cambria Math", "Latin Modern Math", "STIX Two Math", "Times New Roman", serif; font-size: 1.08em; line-height: 1.3; display: inline-flex; align-items: baseline; flex-wrap: wrap; gap: 0.04em; }
  .klx-math-display { font-family: "Cambria Math", "Latin Modern Math", "STIX Two Math", "Times New Roman", serif; font-size: 1.55rem; line-height: 1.4; display: flex; align-items: center; justify-content: center; flex-wrap: wrap; gap: 0.08em; margin: 1.1rem auto; width: 100%; }
  .klx-var { font-style: italic; padding: 0 0.02em; }
  .klx-op { font-style: normal; font-weight: 500; padding: 0 0.08em; }
  .klx-rel { font-style: normal; padding: 0 0.24em; }
  .klx-bin { font-style: normal; padding: 0 0.18em; }
  .klx-bb { font-weight: 700; font-style: normal; letter-spacing: 0.01em; }
  .klx-cal { font-family: "Lucida Calligraphy", "Apple Chancery", "URW Chancery L", cursive, serif; font-style: italic; }
  .klx-frak { font-family: "UnifrakturMaguntia", "Old English Text MT", serif; font-weight: 600; }
  .klx-frac { display: inline-flex; flex-direction: column; align-items: center; vertical-align: middle; margin: 0 0.16em; font-size: 0.88em; }
  .klx-num { border-bottom: 1.6px solid currentColor; padding: 0.04em 0.28em 0.1em; line-height: 1.15; text-align: center; width: 100%; }
  .klx-den { padding: 0.12em 0.28em 0.02em; line-height: 1.15; text-align: center; width: 100%; }
  .klx-sqrt { display: inline-flex; align-items: stretch; vertical-align: middle; margin: 0 0.1em; }
  .klx-root-idx { font-size: 0.62em; align-self: flex-start; margin-right: -0.22em; margin-top: -0.25em; }
  .klx-surd { font-size: 1.22em; line-height: 1; padding-right: 0.03em; display: flex; align-items: center; }
  .klx-radicand { border-top: 1.6px solid currentColor; padding: 0.08em 0.18em 0.02em; display: inline-flex; align-items: center; }
  .klx-limits { display: inline-flex; flex-direction: column; align-items: center; vertical-align: middle; margin: 0 0.22em; line-height: 1.05; }
  .klx-bigop { font-size: 1.42em; line-height: 1.05; font-style: normal; }
  .klx-sup-lim, .klx-sub-lim { font-size: 0.66em; line-height: 1.1; white-space: nowrap; }
  .klx-script-wrap { display: inline-flex; align-items: baseline; }
  .klx-scripts { display: inline-flex; flex-direction: column; justify-content: center; vertical-align: middle; font-size: 0.68em; line-height: 1.05; margin-left: 0.04em; }
  .klx-sup { align-self: flex-start; margin-bottom: 0.12em; }
  .klx-sub { align-self: flex-start; margin-top: 0.12em; }
  .klx-accent { display: inline-flex; flex-direction: column; align-items: center; vertical-align: baseline; position: relative; }
  .klx-hat-svg { width: 100%; height: 0.34em; overflow: visible; margin-bottom: -0.1em; }
  .klx-accent-base { line-height: 1; }
  .klx-delim-wrap { display: inline-flex; align-items: center; vertical-align: middle; margin: 0 0.1em; }
  .klx-delim { font-size: 1.45em; font-weight: 300; line-height: 1; padding: 0 0.05em; transform: scaleY(1.25); }
  .klx-matrix { border-collapse: collapse; display: inline-table; vertical-align: middle; margin: 0 0.12em; }
  .klx-matrix td { padding: 0.18em 0.45em; text-align: center; }
  .klx-tikzcd-wrap { display: flex; justify-content: center; align-items: center; width: 100%; margin: 0.8rem 0; color: var(--fg, #0f172a); }
  .klx-tikzcd-svg { max-width: 100%; height: auto; overflow: visible; color: inherit; }
  .klx-cd-lbl { display: inline-flex; align-items: center; justify-content: center; background: var(--card, #f8fafc); color: var(--fg, #0f172a); padding: 0.06rem 0.36rem; border-radius: 4px; font-size: 0.95rem; line-height: 1.1; }
  .klx-url-link {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    color: var(--accent, #2563eb);
    background: var(--accent-soft, #eff6ff);
    border: 1px solid rgba(59, 130, 246, 0.28);
    padding: 0.1rem 0.55rem;
    border-radius: 6px;
    font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
    font-size: 0.86em;
    font-weight: 500;
    text-decoration: none;
    white-space: nowrap;
    transition: all 0.15s ease;
  }
  .klx-url-link:hover {
    background: var(--accent, #2563eb);
    color: #ffffff;
    border-color: var(--accent, #2563eb);
  }
"#;

/// Expands all user prelude macros and renders a pure mathematical formula into 2D HTML/CSS.
pub fn render_math_to_html(raw_math_tex: &str, preludes_tex: &str, display_mode: bool) -> String {
    let combined = format!("{}\n{}", preludes_tex, raw_math_tex);
    let macro_expanded = extract_and_expand_macros(&combined);
    let mut pkg_ctx = PackageContext::new();
    let expanded = preprocess_packages(&macro_expanded, &mut pkg_ctx);

    let style = if display_mode {
        MathStyle::Display
    } else {
        MathStyle::Inline
    };
    let nodes = parse_math_nodes(expanded.trim(), style);
    let inner_html = render_nodes_to_html(&nodes, style);

    if display_mode {
        format!("<div class=\"klx-math-display\">{}</div>", inner_html)
    } else {
        format!("<span class=\"klx-math-inline\">{}</span>", inner_html)
    }
}

/// Renders mixed LaTeX prose containing `$...$`, `\[...\]`, `$$...$$`, `\begin{tikzcd}...\end{tikzcd}`,
/// `\textbf`, `\emph`, `\ref`, `\eqref`, `\cite`, and `\url` into rich semantic HTML5.
pub fn render_mixed_tex_to_html(raw_tex: &str, preludes_tex: &str) -> String {
    let combined = format!("{}\n{}", preludes_tex, raw_tex);
    let macro_expanded = extract_and_expand_macros(&combined);
    let mut pkg_ctx = PackageContext::new();
    let expanded = preprocess_packages(&macro_expanded, &mut pkg_ctx);
    let accent_normalized = normalize_latex_prose_accents(expanded.trim());
    let text = accent_normalized.as_str();

    let mut out = String::with_capacity(text.len() * 2);
    let mut pos = 0usize;
    let bytes = text.as_bytes();

    while pos < bytes.len() {
        let rest = &text[pos..];

        // \begin{tikzcd} ... \end{tikzcd}
        if let Some(after_b) = rest.strip_prefix("\\begin{tikzcd}") {
            if let Some(end_rel) = after_b.find("\\end{tikzcd}") {
                let cd_code = &after_b[..end_rel];
                out.push_str(&render_tikzcd_to_svg(cd_code, ""));
                pos += "\\begin{tikzcd}".len() + end_rel + "\\end{tikzcd}".len();
                continue;
            }
        }

        // Display math \[ ... \] or $$ ... $$
        if let Some(after_d) = rest.strip_prefix("\\[") {
            if let Some(end_rel) = after_d.find("\\]") {
                let math_src = &after_d[..end_rel];
                let nodes = parse_math_nodes(math_src.trim(), MathStyle::Display);
                out.push_str(&format!(
                    "<div class=\"klx-math-display\">{}</div>",
                    render_nodes_to_html(&nodes, MathStyle::Display)
                ));
                pos += 2 + end_rel + 2;
                continue;
            }
        }
        if let Some(after_d) = rest.strip_prefix("$$") {
            if let Some(end_rel) = after_d.find("$$") {
                let math_src = &after_d[..end_rel];
                let nodes = parse_math_nodes(math_src.trim(), MathStyle::Display);
                out.push_str(&format!(
                    "<div class=\"klx-math-display\">{}</div>",
                    render_nodes_to_html(&nodes, MathStyle::Display)
                ));
                pos += 2 + end_rel + 2;
                continue;
            }
        }

        // Inline math $ ... $
        if bytes[pos] == b'$' {
            if let Some(end_rel) = rest[1..].find('$') {
                let math_src = &rest[1..1 + end_rel];
                let nodes = parse_math_nodes(math_src.trim(), MathStyle::Inline);
                out.push_str(&format!(
                    "<span class=\"klx-math-inline\">{}</span>",
                    render_nodes_to_html(&nodes, MathStyle::Inline)
                ));
                pos += 1 + end_rel + 1;
                continue;
            }
        }

        if bytes[pos] == b'~' {
            out.push_str("&nbsp;");
            pos += 1;
            continue;
        }

        // Inline LaTeX commands in prose (\textbf, \emph, \ref, \eqref, \cite, \url)
        if bytes[pos] == b'\\' {
            if let Some((html_frag, consumed)) = try_render_prose_command(rest) {
                out.push_str(&html_frag);
                pos += consumed;
                continue;
            }
        }

        let ch = rest.chars().next().unwrap();
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push(' '),
            other => out.push(other),
        }
        pos += ch.len_utf8();
    }

    out
}

/// Renders a `\begin{tikzcd} ... \end{tikzcd}` commutative diagram into a responsive vector `<svg>`.
pub fn render_tikzcd_to_svg(raw_cd: &str, preludes_tex: &str) -> String {
    let combined = format!("{}\n{}", preludes_tex, raw_cd);
    let expanded = extract_and_expand_macros(&combined);
    let diag = parse_and_layout_tikzcd(&expanded, 12.0);

    let num_rows = diag.grid.len().max(1);
    let num_cols = diag.col_widths.len().max(1);
    let col_step = 185.0;
    let row_step = 115.0;
    let pad_x = 95.0;
    let pad_y = 55.0;

    let svg_w = pad_x * 2.0 + ((num_cols - 1) as f64) * col_step;
    let svg_h = pad_y * 2.0 + ((num_rows - 1) as f64) * row_step;

    let mut svg_elements = String::new();

    // Re-extract raw cell object TeX strings so we can render them with `render_math_to_html` inside `<foreignObject>`
    let mut raw_cells: Vec<Vec<String>> = Vec::new();
    let mut body = expanded.trim();
    if body.starts_with('[') {
        if let Some(c) = body.find(']') {
            body = body[c + 1..].trim();
        }
    }
    for row_str in body.split("\\\\") {
        let rt = row_str.trim();
        if rt.is_empty() {
            continue;
        }
        let mut r_vec = Vec::new();
        for cell_str in rt.split('&') {
            let mut dummy_arrows = Vec::new();
            let obj_tex = strip_arrows_from_cell(cell_str.trim(), &mut dummy_arrows);
            r_vec.push(obj_tex);
        }
        raw_cells.push(r_vec);
    }

    // 1. Draw all morphism arrows
    for arr in &diag.arrows {
        let x1 = pad_x + (arr.from_col as f64) * col_step;
        let y1 = pad_y + (arr.from_row as f64) * row_step;
        let x2 = pad_x + (arr.to_col as f64) * col_step;
        let y2 = pad_y + (arr.to_row as f64) * row_step;

        let dx = x2 - x1;
        let dy = y2 - y1;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 1.0 {
            continue;
        }
        let ux = dx / dist;
        let uy = dy / dist;
        // Normal vector in SVG coordinates (y points down)
        let nx = uy;
        let ny = -ux;

        let trim = 42.0;
        if dist <= trim * 2.0 {
            continue;
        }
        let sx = x1 + ux * trim + nx * arr.shift_offset;
        let sy = y1 + uy * trim + ny * arr.shift_offset;
        let ex = x2 - ux * trim + nx * arr.shift_offset;
        let ey = y2 - uy * trim + ny * arr.shift_offset;

        let dash_attr = match arr.style {
            CdArrowStyle::Dashed => " stroke-dasharray=\"6,4\"",
            CdArrowStyle::Dotted => " stroke-dasharray=\"2,3\"",
            _ => "",
        };

        svg_elements.push_str(&format!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"currentColor\" stroke-width=\"1.8\"{}/>",
            sx, sy, ex, ey, dash_attr
        ));

        // Arrowhead at (ex, ey)
        let head_len = 9.0;
        let head_w = 4.5;
        let bx = ex - ux * head_len;
        let by = ey - uy * head_len;
        svg_elements.push_str(&format!(
            "<polyline points=\"{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\"/>",
            bx + nx * head_w,
            by + ny * head_w,
            ex,
            ey,
            bx - nx * head_w,
            by - ny * head_w
        ));

        if arr.style == CdArrowStyle::TwoHeads {
            let ex2 = ex - ux * 6.0;
            let ey2 = ey - uy * 6.0;
            let bx2 = ex2 - ux * head_len;
            let by2 = ey2 - uy * head_len;
            svg_elements.push_str(&format!(
                "<polyline points=\"{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\"/>",
                bx2 + nx * head_w,
                by2 + ny * head_w,
                ex2,
                ey2,
                bx2 - nx * head_w,
                by2 - ny * head_w
            ));
        }

        if arr.style == CdArrowStyle::Hook {
            let hx = sx - ux * 4.0 + nx * 5.0;
            let hy = sy - uy * 4.0 + ny * 5.0;
            svg_elements.push_str(&format!(
                "<path d=\"M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1}\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\"/>",
                sx + nx * 6.0,
                sy + ny * 6.0,
                hx,
                hy,
                sx,
                sy
            ));
        }

        if let Some(lbl) = &arr.label {
            let mid_x = (sx + ex) * 0.5;
            let mid_y = (sy + ey) * 0.5;
            let offset = match arr.side {
                CdLabelSide::LeftOrAbove => 16.0,
                CdLabelSide::RightOrBelow => -16.0,
                CdLabelSide::Description => 0.0,
            };
            let lx = mid_x + nx * offset - 45.0;
            let ly = mid_y + ny * offset - 14.0;
            let lbl_html = render_math_to_html(lbl, "", false);
            svg_elements.push_str(&format!(
                "<foreignObject x=\"{:.1}\" y=\"{:.1}\" width=\"90\" height=\"28\"><div xmlns=\"http://www.w3.org/1999/xhtml\" style=\"display:flex;justify-content:center;align-items:center;height:100%;\"><span class=\"klx-cd-lbl\">{}</span></div></foreignObject>",
                lx, ly, lbl_html
            ));
        }
    }

    // 2. Draw all object cells using `<foreignObject>` containing 2D HTML math
    for (r, row) in raw_cells.iter().enumerate() {
        for (c, cell_tex) in row.iter().enumerate() {
            if !cell_tex.is_empty() {
                let cx = pad_x + (c as f64) * col_step - 65.0;
                let cy = pad_y + (r as f64) * row_step - 20.0;
                let cell_html = render_math_to_html(cell_tex, "", false);
                svg_elements.push_str(&format!(
                    "<foreignObject x=\"{:.1}\" y=\"{:.1}\" width=\"130\" height=\"40\"><div xmlns=\"http://www.w3.org/1999/xhtml\" style=\"display:flex;justify-content:center;align-items:center;height:100%;font-size:1.25rem;font-weight:500;\">{}</div></foreignObject>",
                    cx, cy, cell_html
                ));
            }
        }
    }

    format!(
        "<div class=\"klx-tikzcd-wrap\"><svg class=\"klx-tikzcd-svg\" viewBox=\"0 0 {:.0} {:.0}\" width=\"{:.0}\" height=\"{:.0}\">{}</svg></div>",
        svg_w, svg_h, svg_w, svg_h, svg_elements
    )
}

fn strip_arrows_from_cell(cell: &str, _dummy: &mut Vec<()>) -> String {
    let mut out = String::new();
    let mut pos = 0usize;
    let bytes = cell.as_bytes();
    while pos < bytes.len() {
        if bytes[pos] == b'\\' {
            let rest = &cell[pos..];
            let mut skipped = false;
            for cmd in ["\\arrow", "\\ar"] {
                if let Some(after) = rest.strip_prefix(cmd) {
                    let t = after.trim_start();
                    if t.starts_with('[') {
                        if let Some(close) = t.find(']') {
                            pos = cell.len() - t[close + 1..].len();
                            skipped = true;
                            break;
                        }
                    }
                }
            }
            if skipped {
                continue;
            }
        }
        let ch = cell[pos..].chars().next().unwrap();
        out.push(ch);
        pos += ch.len_utf8();
    }
    out.trim().to_string()
}

fn render_nodes_to_html(nodes: &[MathNode], style: MathStyle) -> String {
    let mut out = String::new();
    for node in nodes {
        out.push_str(&render_single_node_to_html(node, style));
    }
    out
}

fn render_single_node_to_html(node: &MathNode, style: MathStyle) -> String {
    match node {
        MathNode::Glyph {
            byte, font, class, ..
        } => {
            let sym_str = glyph_to_unicode(*byte, *font);
            let cls = match class {
                SymbolClass::Rel => "klx-rel",
                SymbolClass::Bin => "klx-bin",
                SymbolClass::BigOp => "klx-bigop",
                SymbolClass::Ord => {
                    if *font == FontId::Italic {
                        "klx-var"
                    } else {
                        "klx-op"
                    }
                }
            };
            format!(
                "<span class=\"{}\">{}</span>",
                cls,
                html_escape_str(&sym_str)
            )
        }
        MathNode::TextRun { text, font, class } => {
            let mapped = map_operator_unicode(text, *font);
            let cls = match class {
                SymbolClass::BigOp => "klx-bigop",
                SymbolClass::Rel => "klx-rel",
                SymbolClass::Bin => "klx-bin",
                SymbolClass::Ord => match font {
                    FontId::BoldItalic => "klx-cal",
                    FontId::Bold => "klx-bb",
                    FontId::Italic => "klx-var",
                    _ => "klx-op",
                },
            };
            format!(
                "<span class=\"{}\">{}</span>",
                cls,
                html_escape_str(&mapped)
            )
        }
        MathNode::BlackboardBold(s) => {
            let bb = to_blackboard_unicode(s);
            format!("<span class=\"klx-bb\">{}</span>", html_escape_str(&bb))
        }
        MathNode::Space(em) => {
            if *em >= 0.8 {
                "<span style=\"display:inline-block;width:1.1em;\"></span>".to_string()
            } else if *em >= 0.2 {
                "&nbsp;".to_string()
            } else {
                "<span style=\"display:inline-block;width:0.15em;\"></span>".to_string()
            }
        }
        MathNode::Group(inner) => render_nodes_to_html(inner, style),
        MathNode::Frac { num, den } => {
            let num_html = render_nodes_to_html(num, style.smaller());
            let den_html = render_nodes_to_html(den, style.smaller());
            format!(
                "<span class=\"klx-frac\"><span class=\"klx-num\">{}</span><span class=\"klx-den\">{}</span></span>",
                num_html, den_html
            )
        }
        MathNode::Sqrt { index, radicand } => {
            let idx_html = index
                .as_ref()
                .map(|i| {
                    format!(
                        "<sup class=\"klx-root-idx\">{}</sup>",
                        render_nodes_to_html(i, MathStyle::ScriptScript)
                    )
                })
                .unwrap_or_default();
            let rad_html = render_nodes_to_html(radicand, style);
            format!(
                "<span class=\"klx-sqrt\">{}<span class=\"klx-surd\">&radic;</span><span class=\"klx-radicand\">{}</span></span>",
                idx_html, rad_html
            )
        }
        MathNode::Accent { kind, base } => {
            let base_html = render_nodes_to_html(base, style);
            let svg_top = match kind {
                AccentKind::Hat | AccentKind::WideHat => {
                    "<svg class=\"klx-hat-svg\" viewBox=\"0 0 24 7\" preserveAspectRatio=\"none\"><polyline points=\"1,6 12,1.2 23,6\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\"/></svg>"
                }
                AccentKind::Overline => {
                    "<svg class=\"klx-hat-svg\" viewBox=\"0 0 24 4\" preserveAspectRatio=\"none\"><line x1=\"1\" y1=\"2\" x2=\"23\" y2=\"2\" stroke=\"currentColor\" stroke-width=\"1.8\"/></svg>"
                }
                AccentKind::Tilde => {
                    "<svg class=\"klx-hat-svg\" viewBox=\"0 0 24 7\" preserveAspectRatio=\"none\"><path d=\"M 1,5 Q 6,1 12,3.5 T 23,2\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.7\"/></svg>"
                }
                AccentKind::VecArrow => {
                    "<svg class=\"klx-hat-svg\" viewBox=\"0 0 24 7\" preserveAspectRatio=\"none\"><line x1=\"1\" y1=\"3.5\" x2=\"22\" y2=\"3.5\" stroke=\"currentColor\" stroke-width=\"1.6\"/><polyline points=\"17,1 22.5,3.5 17,6\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.6\"/></svg>"
                }
            };
            format!(
                "<span class=\"klx-accent\">{}<span class=\"klx-accent-base\">{}</span></span>",
                svg_top, base_html
            )
        }
        MathNode::Script {
            base,
            sub,
            sup,
            limits_above_below,
        } => {
            let base_html = render_single_node_to_html(base, style);
            let sub_html = sub
                .as_ref()
                .map(|s| render_nodes_to_html(s, style.smaller()));
            let sup_html = sup
                .as_ref()
                .map(|s| render_nodes_to_html(s, style.smaller()));

            if *limits_above_below {
                let top = sup_html
                    .map(|h| format!("<span class=\"klx-sup-lim\">{}</span>", h))
                    .unwrap_or_default();
                let bot = sub_html
                    .map(|h| format!("<span class=\"klx-sub-lim\">{}</span>", h))
                    .unwrap_or_default();
                format!(
                    "<span class=\"klx-limits\">{}{}{}</span >",
                    top, base_html, bot
                )
            } else if sub_html.is_some() && sup_html.is_some() {
                format!(
                    "<span class=\"klx-script-wrap\">{}<span class=\"klx-scripts\"><sup class=\"klx-sup\">{}</sup><sub class=\"klx-sub\">{}</sub></span></span>",
                    base_html,
                    sup_html.unwrap(),
                    sub_html.unwrap()
                )
            } else if let Some(sp) = sup_html {
                format!("{}<sup>{}</sup>", base_html, sp)
            } else if let Some(sb) = sub_html {
                format!("{}<sub>{}</sub>", base_html, sb)
            } else {
                base_html
            }
        }
        MathNode::Delimited { left, right, inner } => {
            let l_str = delim_to_unicode(*left, true);
            let r_str = delim_to_unicode(*right, false);
            let inner_html = render_nodes_to_html(inner, style);
            format!(
                "<span class=\"klx-delim-wrap\"><span class=\"klx-delim\">{}</span>{}<span class=\"klx-delim\">{}</span></span>",
                l_str, inner_html, r_str
            )
        }
        MathNode::Matrix { left, right, rows } => {
            let l_str = delim_to_unicode(*left, true);
            let r_str = delim_to_unicode(*right, false);
            let mut rows_html = String::new();
            for row in rows {
                rows_html.push_str("<tr>");
                for cell in row {
                    rows_html.push_str(&format!(
                        "<td>{}</td>",
                        render_nodes_to_html(cell, MathStyle::Inline)
                    ));
                }
                rows_html.push_str("</tr>");
            }
            format!(
                "<span class=\"klx-delim-wrap\"><span class=\"klx-delim\">{}</span><table class=\"klx-matrix\">{}</table><span class=\"klx-delim\">{}</span></span>",
                l_str, rows_html, r_str
            )
        }
    }
}

fn glyph_to_unicode(byte: u8, font: FontId) -> String {
    if font != FontId::Symbol {
        return (byte as char).to_string();
    }
    let s = match byte {
        b'a' => "α",
        b'b' => "β",
        b'g' => "γ",
        b'd' => "δ",
        b'e' => "ε",
        b'z' => "ζ",
        b'h' => "η",
        b'q' => "θ",
        b'i' => "ι",
        b'k' => "κ",
        b'l' => "λ",
        b'm' => "μ",
        b'n' => "ν",
        b'x' => "ξ",
        b'p' => "π",
        b'r' => "ρ",
        b's' => "σ",
        b't' => "τ",
        b'u' => "υ",
        b'f' => "φ",
        b'c' => "χ",
        b'y' => "ψ",
        b'w' => "ω",
        b'G' => "Γ",
        b'D' => "Δ",
        b'Q' => "Θ",
        b'L' => "Λ",
        b'X' => "Ξ",
        b'P' => "Π",
        b'S' => "Σ",
        0xA1 => "Υ",
        b'F' => "Φ",
        b'Y' => "Ψ",
        b'W' => "Ω",
        0x22 => "∀",
        0x24 => "∃",
        0xA2 => "′",
        0xA3 => "≤",
        0xA5 => "∞",
        0xAB => "↔",
        0xAC => "←",
        0xAE => "→",
        0xB0 => "∘",
        0xB1 => "±",
        0xB3 => "≥",
        0xB4 => "×",
        0xB5 => "∝",
        0xB6 => "∂",
        0xB7 => "•",
        0xB8 => "÷",
        0xB9 => "≠",
        0xBA => "≡",
        0xBB => "≈",
        0xBC => "⋯",
        0xC0 => "ℵ",
        0xC4 => "⊗",
        0xC5 => "⊕",
        0xC6 => "∅",
        0xC7 => "∩",
        0xC8 => "∪",
        0xC9 => "⊃",
        0xCA => "⊇",
        0xCC => "⊂",
        0xCD => "⊆",
        0xCE => "∈",
        0xCF => "∉",
        0xD1 => "∇",
        0xD5 => "∏",
        0xD7 => "·",
        0xD8 => "¬",
        0xD9 => "∧",
        0xDA => "∨",
        0xDB => "⇔",
        0xDC => "⇐",
        0xDE => "⇒",
        0xE1 => "⟨",
        0xE5 => "∑",
        0xF1 => "⟩",
        0xF2 => "∫",
        0x40 => "≅",
        0x5E => "⊥",
        other => return (other as char).to_string(),
    };
    s.to_string()
}

fn map_operator_unicode(text: &str, font: FontId) -> String {
    if text == "lim<--" {
        return "lim←".to_string();
    }
    if text == "lim-->" {
        return "lim→".to_string();
    }
    if font == FontId::BoldItalic {
        // Calligraphic \mathcal
        return match text {
            "O" => "𝒪".to_string(),
            "F" => "ℱ".to_string(),
            "G" => "𝒢".to_string(),
            "H" => "ℋ".to_string(),
            "L" => "ℒ".to_string(),
            "A" => "𝒜".to_string(),
            "C" => "𝒞".to_string(),
            _ => text.to_string(),
        };
    }
    text.to_string()
}

fn to_blackboard_unicode(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        let rep = match ch {
            'Z' => "ℤ",
            'Q' => "ℚ",
            'R' => "ℝ",
            'C' => "ℂ",
            'N' => "ℕ",
            'F' => "𝔽",
            'P' => "ℙ",
            'A' => "𝔸",
            'G' => "𝔾",
            _ => {
                out.push(ch);
                continue;
            }
        };
        out.push_str(rep);
    }
    out
}

fn delim_to_unicode(d: DelimKind, is_left: bool) -> &'static str {
    match (d, is_left) {
        (DelimKind::Paren, true) => "(",
        (DelimKind::Paren, false) => ")",
        (DelimKind::Bracket, true) => "[",
        (DelimKind::Bracket, false) => "]",
        (DelimKind::Brace, true) => "{",
        (DelimKind::Brace, false) => "}",
        (DelimKind::Vert, _) => "|",
        (DelimKind::DoubleVert, _) => "‖",
        (DelimKind::Angle, true) => "⟨",
        (DelimKind::Angle, false) => "⟩",
        (DelimKind::None, _) => "",
    }
}

fn try_render_prose_command(rest: &str) -> Option<(String, usize)> {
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
        return Some((accented.to_string(), 2 + ch.len_utf8()));
    }

    let mut cmd_end = 1;
    while cmd_end < rest.len() && rest.as_bytes()[cmd_end].is_ascii_alphabetic() {
        cmd_end += 1;
    }
    if cmd_end == 1 {
        return None;
    }
    let cmd = &rest[1..cmd_end];
    let after = &rest[cmd_end..];

    match cmd {
        "textbf" => {
            let (arg, rem) = read_braced(after.trim_start())?;
            Some((
                format!(
                    "<strong>{}</strong>",
                    html_escape_str(&clean_tex_text(&arg))
                ),
                rest.len() - rem.len(),
            ))
        }
        "emph" | "textit" => {
            let (arg, rem) = read_braced(after.trim_start())?;
            Some((
                format!("<em>{}</em>", html_escape_str(&clean_tex_text(&arg))),
                rest.len() - rem.len(),
            ))
        }
        "texttt" => {
            let (arg, rem) = read_braced(after.trim_start())?;
            Some((
                format!("<code>{}</code>", html_escape_str(&arg)),
                rest.len() - rem.len(),
            ))
        }
        "url" => {
            let (arg, rem) = read_braced(after.trim_start())?;
            let u = html_escape_str(arg.trim());
            Some((
                format!(
                    "<a class=\"klx-url-link\" href=\"{u}\" target=\"_blank\" rel=\"noopener\"><span>{u}</span><span style=\"font-size:0.85em;opacity:0.8;\">&nearr;</span></a>"
                ),
                rest.len() - rem.len(),
            ))
        }
        "href" => {
            let (url_arg, r1) = read_braced(after.trim_start())?;
            let (txt_arg, rem) = read_braced(r1.trim_start())?;
            let u = html_escape_str(url_arg.trim());
            let t = html_escape_str(&clean_tex_text(txt_arg.trim()));
            Some((
                format!(
                    "<a class=\"klx-url-link\" href=\"{u}\" target=\"_blank\" rel=\"noopener\"><span>{t}</span><span style=\"font-size:0.85em;opacity:0.8;\">&nearr;</span></a>"
                ),
                rest.len() - rem.len(),
            ))
        }
        "ref" => {
            let (lbl, rem) = read_braced(after.trim_start())?;
            let l = html_escape_str(lbl.trim());
            Some((
                format!("<a href=\"#{l}\" class=\"klx-ref-pill\" data-klx-popover=\"{l}\">{l}</a>"),
                rest.len() - rem.len(),
            ))
        }
        "cref" | "Cref" => {
            let (lbls, rem) = read_braced(after.trim_start())?;
            let capitalize = cmd == "Cref";
            let links: Vec<String> = lbls
                .split(',')
                .map(|raw_l| {
                    let l = html_escape_str(raw_l.trim());
                    let prefix_word = infer_cref_word(&l, capitalize);
                    format!(
                        "<a href=\"#{l}\" class=\"klx-ref-pill\" data-klx-popover=\"{l}\">{prefix_word}&nbsp;[{l}]</a>"
                    )
                })
                .collect();
            let joined = if links.len() == 2 {
                format!("{} and {}", links[0], links[1])
            } else {
                links.join(", ")
            };
            Some((joined, rest.len() - rem.len()))
        }
        "eqref" => {
            let (lbl, rem) = read_braced(after.trim_start())?;
            let l = html_escape_str(lbl.trim());
            Some((
                format!(
                    "<a href=\"#{l}\" class=\"klx-eqref-pill\" data-klx-popover=\"{l}\">({l})</a>"
                ),
                rest.len() - rem.len(),
            ))
        }
        "cite" | "parencite" | "autocite" | "textcite" | "citeauthor" | "citeyear" => {
            let (keys, rem) = read_braced(after.trim_start())?;
            let links: Vec<String> = keys
                .split(',')
                .map(|k| {
                    let kt = html_escape_str(k.trim());
                    format!("<a href=\"#cite-{kt}\" class=\"klx-cite-pill\" data-klx-popover=\"cite-{kt}\">{kt}</a>")
                })
                .collect();
            Some((
                format!(
                    "<span class=\"klx-cite-group\">[{}]</span>",
                    links.join(", ")
                ),
                rest.len() - rem.len(),
            ))
        }
        "index" | "label" => {
            let (_arg, rem) = read_braced(after.trim_start())?;
            Some((String::new(), rest.len() - rem.len()))
        }
        "printindex" | "maketitle" | "tableofcontents" => Some((String::new(), cmd_end)),
        _ => None,
    }
}

fn infer_cref_word(label: &str, capitalize: bool) -> &'static str {
    if label.starts_with("thm:") {
        if capitalize { "Theorem" } else { "Theorem" }
    } else if label.starts_with("lem:") {
        if capitalize { "Lemma" } else { "Lemma" }
    } else if label.starts_with("def:") {
        if capitalize {
            "Definition"
        } else {
            "Definition"
        }
    } else if label.starts_with("cor:") {
        if capitalize { "Corollary" } else { "Corollary" }
    } else if label.starts_with("prop:") {
        if capitalize {
            "Proposition"
        } else {
            "Proposition"
        }
    } else if label.starts_with("eq:") {
        if capitalize { "Equation" } else { "Equation" }
    } else {
        if capitalize { "Section" } else { "Section" }
    }
}

fn normalize_latex_prose_accents(s: &str) -> String {
    s.replace("\\'e", "é")
        .replace("\\'E", "É")
        .replace("\\'{e}", "é")
        .replace("\\'{E}", "É")
        .replace("\\'a", "á")
        .replace("\\'o", "ó")
        .replace("\\'i", "í")
        .replace("\\'u", "ú")
        .replace("\\\"o", "ö")
        .replace("\\\"u", "ü")
        .replace("\\\"a", "ä")
        .replace("\\`e", "è")
        .replace("\\`a", "à")
        .replace("\\^e", "ê")
        .replace("\\~n", "ñ")
        .replace("\\c{c}", "ç")
        .replace("---", "—")
        .replace("--", "–")
}

fn html_escape_str(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
