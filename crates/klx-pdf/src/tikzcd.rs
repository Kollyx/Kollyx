use crate::math::{MathBox, MathStyle, layout_math_formula};
use crate::writer::PdfCanvas;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CdArrowStyle {
    Solid,
    Dashed,
    Dotted,
    Hook,     // Monomorphism (hookrightarrow)
    TwoHeads, // Epimorphism (->>)
    Equal,    // Isomorphism / identity (=)
    MapsTo,   // |->
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CdLabelSide {
    LeftOrAbove,  // default `"f"`
    RightOrBelow, // primed `"f"'`
    Description,  // centered on shaft `"f" description`
}

#[derive(Debug, Clone)]
pub struct CdArrow {
    pub from_row: usize,
    pub from_col: usize,
    pub to_row: usize,
    pub to_col: usize,
    pub label: Option<String>,
    pub side: CdLabelSide,
    pub style: CdArrowStyle,
    pub shift_offset: f64, // for parallel arrows (`shift left`, `shift right`)
}

#[derive(Debug, Clone)]
pub struct CdDiagram {
    pub grid: Vec<Vec<MathBox>>,
    pub arrows: Vec<CdArrow>,
    pub col_widths: Vec<f64>,
    pub row_heights: Vec<f64>,
    pub col_gap: f64,
    pub row_gap: f64,
    pub total_width: f64,
    pub total_height: f64,
}

/// Parses a `\begin{tikzcd} ... \end{tikzcd}` commutative diagram and lays out all object cells and morphisms.
pub fn parse_and_layout_tikzcd(src: &str, base_size_pt: f64) -> CdDiagram {
    let mut raw_rows: Vec<Vec<String>> = Vec::new();
    let mut arrows: Vec<CdArrow> = Vec::new();

    // Strip optional `[row sep=..., column sep=...]` at start of tikzcd
    let mut body = src.trim();
    if body.starts_with('[') {
        if let Some(close) = body.find(']') {
            body = body[close + 1..].trim();
        }
    }

    for (r_idx, row_str) in body.split("\\\\").enumerate() {
        let rt = row_str.trim();
        if rt.is_empty() {
            continue;
        }
        let mut row_cells = Vec::new();
        for (c_idx, cell_str) in rt.split('&').enumerate() {
            let obj_tex = extract_cell_arrows(cell_str.trim(), r_idx, c_idx, &mut arrows);
            row_cells.push(obj_tex);
        }
        raw_rows.push(row_cells);
    }

    let num_rows = raw_rows.len().max(1);
    let num_cols = raw_rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);

    let mut col_widths = vec![18.0f64; num_cols];
    let mut row_heights = vec![base_size_pt * 1.4; num_rows];
    let mut grid: Vec<Vec<MathBox>> = Vec::with_capacity(num_rows);

    for (r_idx, r_cells) in raw_rows.iter().enumerate() {
        let mut row_boxes = Vec::with_capacity(num_cols);
        for c_idx in 0..num_cols {
            let cell_tex = r_cells.get(c_idx).map(String::as_str).unwrap_or("");
            let mbox = if cell_tex.trim().is_empty() {
                MathBox::default()
            } else {
                layout_math_formula(cell_tex, base_size_pt + 0.5, MathStyle::Display)
            };
            col_widths[c_idx] = col_widths[c_idx].max(mbox.width + 8.0);
            row_heights[r_idx] = row_heights[r_idx].max(mbox.height() + 8.0);
            row_boxes.push(mbox);
        }
        grid.push(row_boxes);
    }

    let col_gap = 64.0;
    let row_gap = 48.0;
    let total_width =
        col_widths.iter().sum::<f64>() + col_gap * (num_cols.saturating_sub(1) as f64) + 32.0;
    let total_height =
        row_heights.iter().sum::<f64>() + row_gap * (num_rows.saturating_sub(1) as f64) + 28.0;

    CdDiagram {
        grid,
        arrows,
        col_widths,
        row_heights,
        col_gap,
        row_gap,
        total_width,
        total_height,
    }
}

/// Renders a laid-out `CdDiagram` onto `canvas` inside the bounding box `(box_x, box_bottom_y, box_w, box_h)`.
pub fn render_tikzcd_to_canvas(
    diag: &CdDiagram,
    canvas: &mut PdfCanvas,
    box_x: f64,
    box_bottom_y: f64,
    box_w: f64,
    box_h: f64,
    base_size_pt: f64,
) {
    // Compute cell center coordinates (cx, cy) for every (row, col)
    let num_rows = diag.grid.len();
    let num_cols = diag.col_widths.len();

    let inner_w =
        diag.col_widths.iter().sum::<f64>() + diag.col_gap * (num_cols.saturating_sub(1) as f64);
    let inner_h =
        diag.row_heights.iter().sum::<f64>() + diag.row_gap * (num_rows.saturating_sub(1) as f64);

    let start_x = box_x + ((box_w - inner_w) * 0.5).max(12.0);
    let top_y = box_bottom_y + box_h - ((box_h - inner_h) * 0.5).max(12.0);

    let mut col_centers = vec![0.0f64; num_cols];
    let mut cur_x = start_x;
    for (c, &cw) in diag.col_widths.iter().enumerate() {
        col_centers[c] = cur_x + cw * 0.5;
        cur_x += cw + diag.col_gap;
    }

    let mut row_centers = vec![0.0f64; num_rows];
    let mut cur_y = top_y;
    for (r, &rh) in diag.row_heights.iter().enumerate() {
        row_centers[r] = cur_y - rh * 0.5;
        cur_y -= rh + diag.row_gap;
    }

    // 1. Render all mathematical object nodes at their cell centers
    canvas.set_fill_rgb(0.05, 0.07, 0.12);
    canvas.set_stroke_rgb(0.05, 0.07, 0.12);

    for (r, row) in diag.grid.iter().enumerate() {
        for (c, mbox) in row.iter().enumerate() {
            if mbox.width > 0.0 {
                let cx = col_centers[c];
                let cy = row_centers[r];
                let ox = cx - mbox.width * 0.5;
                let baseline_y = cy - (mbox.ascent - mbox.descent) * 0.35;
                mbox.render_to(canvas, ox, baseline_y);
            }
        }
    }

    // 2. Render all morphism arrows and their math labels
    for arr in &diag.arrows {
        if arr.from_row >= num_rows
            || arr.from_col >= num_cols
            || arr.to_row >= num_rows
            || arr.to_col >= num_cols
        {
            continue;
        }

        let x1_center = col_centers[arr.from_col];
        let y1_center = row_centers[arr.from_row];
        let x2_center = col_centers[arr.to_col];
        let y2_center = row_centers[arr.to_row];

        let dx = x2_center - x1_center;
        let dy = y2_center - y1_center;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 1.0 {
            continue;
        }

        let ux = dx / dist;
        let uy = dy / dist;
        // Unit normal vector (pointing "left" of the directed arrow, i.e., above a left-to-right arrow)
        let nx = -uy;
        let ny = ux;

        // Trim arrow endpoints so they stop cleanly outside the source and target MathBoxes
        let from_box = &diag.grid[arr.from_row][arr.from_col];
        let to_box = &diag.grid[arr.to_row][arr.to_col];

        let trim_start = box_radius_along(from_box, ux, uy) + 6.0;
        let trim_end = box_radius_along(to_box, ux, uy) + 7.0;

        if trim_start + trim_end >= dist {
            continue;
        }

        let sx = x1_center + ux * trim_start + nx * arr.shift_offset;
        let sy = y1_center + uy * trim_start + ny * arr.shift_offset;
        let ex = x2_center - ux * trim_end + nx * arr.shift_offset;
        let ey = y2_center - uy * trim_end + ny * arr.shift_offset;

        draw_cd_morphism(canvas, sx, sy, ex, ey, ux, uy, nx, ny, arr, base_size_pt);
    }

    canvas.set_dash_pattern(&[]);
    canvas.set_fill_rgb(0.05, 0.07, 0.12);
    canvas.set_stroke_rgb(0.05, 0.07, 0.12);
}

fn box_radius_along(mbox: &MathBox, ux: f64, uy: f64) -> f64 {
    if mbox.width <= 0.0 {
        return 4.0;
    }
    let hw = mbox.width * 0.5 + 2.0;
    let hh = mbox.height() * 0.5 + 2.0;
    let tx = if ux.abs() > 1e-4 {
        hw / ux.abs()
    } else {
        f64::MAX
    };
    let ty = if uy.abs() > 1e-4 {
        hh / uy.abs()
    } else {
        f64::MAX
    };
    tx.min(ty)
}

#[allow(clippy::too_many_arguments)]
fn draw_cd_morphism(
    canvas: &mut PdfCanvas,
    sx: f64,
    sy: f64,
    ex: f64,
    ey: f64,
    ux: f64,
    uy: f64,
    nx: f64,
    ny: f64,
    arr: &CdArrow,
    base_size_pt: f64,
) {
    let stroke_w = 0.78;
    canvas.set_stroke_rgb(0.10, 0.14, 0.22);
    canvas.set_fill_rgb(0.10, 0.14, 0.22);

    // Apply dash pattern
    match arr.style {
        CdArrowStyle::Dashed => canvas.set_dash_pattern(&[3.2, 2.2]),
        CdArrowStyle::Dotted => canvas.set_dash_pattern(&[1.2, 1.8]),
        _ => canvas.set_dash_pattern(&[]),
    }

    if arr.style == CdArrowStyle::Equal {
        // Double parallel line for isomorphism/equality
        let sep = 1.6;
        canvas.draw_line(
            sx + nx * sep,
            sy + ny * sep,
            ex + nx * sep,
            ey + ny * sep,
            stroke_w,
        );
        canvas.draw_line(
            sx - nx * sep,
            sy - ny * sep,
            ex - nx * sep,
            ey - ny * sep,
            stroke_w,
        );
    } else {
        // Main shaft
        canvas.draw_line(sx, sy, ex, ey, stroke_w);
        canvas.set_dash_pattern(&[]);

        // Tail decoration for Hook (`hookrightarrow`) or MapsTo (`|->`)
        match arr.style {
            CdArrowStyle::MapsTo => {
                let bar_h = 3.2;
                canvas.draw_line(
                    sx + nx * bar_h,
                    sy + ny * bar_h,
                    sx - nx * bar_h,
                    sy - ny * bar_h,
                    stroke_w,
                );
            }
            CdArrowStyle::Hook => {
                let hook_r = 2.6;
                let pts = vec![
                    (
                        sx + nx * hook_r * 2.0 + ux * hook_r,
                        sy + ny * hook_r * 2.0 + uy * hook_r,
                    ),
                    (
                        sx + nx * hook_r * 2.0 - ux * hook_r * 0.6,
                        sy + ny * hook_r * 2.0 - uy * hook_r * 0.6,
                    ),
                    (sx - ux * hook_r * 0.6, sy - uy * hook_r * 0.6),
                    (sx, sy),
                ];
                canvas.draw_polyline(&pts, stroke_w);
            }
            _ => {}
        }

        // Arrowhead(s) at tip (ex, ey)
        let head_len = 5.2;
        let head_half_w = 2.4;
        draw_arrowhead_wings(
            canvas,
            ex,
            ey,
            ux,
            uy,
            nx,
            ny,
            head_len,
            head_half_w,
            stroke_w,
        );

        if arr.style == CdArrowStyle::TwoHeads {
            let ex2 = ex - ux * 3.6;
            let ey2 = ey - uy * 3.6;
            draw_arrowhead_wings(
                canvas,
                ex2,
                ey2,
                ux,
                uy,
                nx,
                ny,
                head_len,
                head_half_w,
                stroke_w,
            );
        }
    }

    // Draw morphism label if present
    if let Some(lbl_tex) = &arr.label {
        if !lbl_tex.is_empty() {
            let lbl_box = layout_math_formula(lbl_tex, base_size_pt * 0.84, MathStyle::Script);
            let mid_x = (sx + ex) * 0.5;
            let mid_y = (sy + ey) * 0.5;

            let (lx, ly) = match arr.side {
                CdLabelSide::Description => (
                    mid_x - lbl_box.width * 0.5,
                    mid_y - (lbl_box.ascent - lbl_box.descent) * 0.35,
                ),
                CdLabelSide::LeftOrAbove => {
                    let offset =
                        6.5 + (lbl_box.width * nx.abs() + lbl_box.height() * ny.abs()) * 0.38;
                    (
                        mid_x + nx * offset - lbl_box.width * 0.5,
                        mid_y + ny * offset - (lbl_box.ascent - lbl_box.descent) * 0.35,
                    )
                }
                CdLabelSide::RightOrBelow => {
                    let offset =
                        6.5 + (lbl_box.width * nx.abs() + lbl_box.height() * ny.abs()) * 0.38;
                    (
                        mid_x - nx * offset - lbl_box.width * 0.5,
                        mid_y - ny * offset - (lbl_box.ascent - lbl_box.descent) * 0.35,
                    )
                }
            };

            if arr.side == CdLabelSide::Description {
                canvas.set_fill_rgb(0.985, 0.99, 1.0);
                canvas.fill_rect(
                    lx - 2.0,
                    ly - lbl_box.descent - 1.0,
                    lbl_box.width + 4.0,
                    lbl_box.height() + 2.0,
                );
                canvas.set_fill_rgb(0.05, 0.07, 0.12);
            }

            lbl_box.render_to(canvas, lx, ly);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_arrowhead_wings(
    canvas: &mut PdfCanvas,
    tip_x: f64,
    tip_y: f64,
    ux: f64,
    uy: f64,
    nx: f64,
    ny: f64,
    len: f64,
    half_w: f64,
    stroke_w: f64,
) {
    let base_x = tip_x - ux * len;
    let base_y = tip_y - uy * len;
    let w1 = (base_x + nx * half_w, base_y + ny * half_w);
    let w2 = (base_x - nx * half_w, base_y - ny * half_w);
    canvas.draw_polyline(&[w1, (tip_x, tip_y), w2], stroke_w);
}

fn extract_cell_arrows(cell: &str, row: usize, col: usize, arrows: &mut Vec<CdArrow>) -> String {
    let mut obj_out = String::new();
    let mut pos = 0usize;
    let bytes = cell.as_bytes();

    while pos < bytes.len() {
        if bytes[pos] == b'\\' {
            let rest = &cell[pos..];

            // Standard \arrow[...] or \ar[...]
            let mut matched_arrow = false;
            for cmd in ["\\arrow", "\\ar"] {
                if let Some(after_cmd) = rest.strip_prefix(cmd) {
                    if after_cmd.is_empty() || !after_cmd.as_bytes()[0].is_ascii_alphabetic() {
                        let trimmed = after_cmd.trim_start();
                        if trimmed.starts_with('[') {
                            if let Some(close) = find_matching_bracket(trimmed) {
                                let opts = &trimmed[1..close];
                                if let Some(arr) = parse_arrow_options(opts, row, col) {
                                    arrows.push(arr);
                                }
                                let after_bracket = &trimmed[close + 1..];
                                pos = cell.len() - after_bracket.len();
                                matched_arrow = true;
                                break;
                            }
                        }
                    }
                }
            }
            if matched_arrow {
                continue;
            }

            // Legacy shorthand commands: \rar, \dar, \lar, \uar, \drar, \dlar
            let mut matched_shorthand = false;
            for (short_cmd, dir) in [
                ("\\drar", "dr"),
                ("\\dlar", "dl"),
                ("\\urar", "ur"),
                ("\\ular", "ul"),
                ("\\rar", "r"),
                ("\\dar", "d"),
                ("\\lar", "l"),
                ("\\uar", "u"),
            ] {
                if let Some(after_s) = rest.strip_prefix(short_cmd) {
                    if after_s.is_empty() || !after_s.as_bytes()[0].is_ascii_alphabetic() {
                        let mut cur = after_s.trim_start();
                        let mut lbl = None;
                        if cur.starts_with('{') {
                            if let Some((arg, after_b)) = crate::macro_expand::read_braced(cur) {
                                lbl = Some(arg);
                                cur = after_b;
                            }
                        }
                        if let Some((tr, tc)) = resolve_direction(row, col, dir) {
                            arrows.push(CdArrow {
                                from_row: row,
                                from_col: col,
                                to_row: tr,
                                to_col: tc,
                                label: lbl,
                                side: CdLabelSide::LeftOrAbove,
                                style: CdArrowStyle::Solid,
                                shift_offset: 0.0,
                            });
                        }
                        pos = cell.len() - cur.len();
                        matched_shorthand = true;
                        break;
                    }
                }
            }
            if matched_shorthand {
                continue;
            }
        }

        let ch = cell[pos..].chars().next().unwrap();
        obj_out.push(ch);
        pos += ch.len_utf8();
    }

    obj_out.trim().to_string()
}

fn find_matching_bracket(s: &str) -> Option<usize> {
    let mut in_quotes = false;
    let mut brace_depth = 0usize;
    for (idx, ch) in s.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if !in_quotes {
            if ch == '{' {
                brace_depth += 1;
            } else if ch == '}' {
                brace_depth = brace_depth.saturating_sub(1);
            } else if ch == ']' && brace_depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

fn parse_arrow_options(opts: &str, row: usize, col: usize) -> Option<CdArrow> {
    let parts = split_comma_respecting_quotes(opts);
    let mut to_row = row;
    let mut to_col = col;
    let mut has_dir = false;
    let mut label = None;
    let mut side = CdLabelSide::LeftOrAbove;
    let mut style = CdArrowStyle::Solid;
    let mut shift_offset = 0.0;

    for raw_part in parts {
        let p = raw_part.trim();
        if p.is_empty() {
            continue;
        }

        // Quoted label: `"f"`, `"f"'`, `"\pi" description`
        if p.starts_with('"') {
            if let Some(end_q) = p[1..].find('"') {
                let lbl_text = p[1..1 + end_q].to_string();
                let suffix = p[1 + end_q + 1..].trim();
                if suffix.starts_with('\'') || suffix.contains("swap") {
                    side = CdLabelSide::RightOrBelow;
                } else if suffix.contains("description") {
                    side = CdLabelSide::Description;
                }
                label = Some(lbl_text);
                continue;
            }
        }

        match p {
            "dashed" | "-->" => style = CdArrowStyle::Dashed,
            "dotted" => style = CdArrowStyle::Dotted,
            "hook" | "hookrightarrow" | "hook'" => style = CdArrowStyle::Hook,
            "two heads" | "->>" => style = CdArrowStyle::TwoHeads,
            "equal" | "=" => style = CdArrowStyle::Equal,
            "mapsto" | "|->" => style = CdArrowStyle::MapsTo,
            "swap" | "'" => side = CdLabelSide::RightOrBelow,
            "description" => side = CdLabelSide::Description,
            s if s.starts_with("shift left") || s.starts_with("bend left") => {
                shift_offset = 3.2;
            }
            s if s.starts_with("shift right") || s.starts_with("bend right") => {
                shift_offset = -3.2;
            }
            dir_candidate if is_direction_token(dir_candidate) => {
                if let Some((tr, tc)) = resolve_direction(row, col, dir_candidate) {
                    to_row = tr;
                    to_col = tc;
                    has_dir = true;
                }
            }
            _ => {}
        }
    }

    if has_dir {
        Some(CdArrow {
            from_row: row,
            from_col: col,
            to_row,
            to_col,
            label,
            side,
            style,
            shift_offset,
        })
    } else {
        None
    }
}

fn split_comma_respecting_quotes(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut in_quotes = false;
    let mut brace_depth = 0usize;

    for (idx, ch) in s.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if !in_quotes {
            if ch == '{' {
                brace_depth += 1;
            } else if ch == '}' {
                brace_depth = brace_depth.saturating_sub(1);
            } else if ch == ',' && brace_depth == 0 {
                out.push(&s[start..idx]);
                start = idx + 1;
            }
        }
    }
    out.push(&s[start..]);
    out
}

fn is_direction_token(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| matches!(c, 'r' | 'l' | 'd' | 'u'))
}

fn resolve_direction(row: usize, col: usize, dir: &str) -> Option<(usize, usize)> {
    let mut r = row as isize;
    let mut c = col as isize;
    for ch in dir.chars() {
        match ch {
            'r' => c += 1,
            'l' => c -= 1,
            'd' => r += 1,
            'u' => r -= 1,
            _ => return None,
        }
    }
    if r >= 0 && c >= 0 {
        Some((r as usize, c as usize))
    } else {
        None
    }
}
