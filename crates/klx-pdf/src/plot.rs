//! Native vector scientific plotting for PDF (`PdfCanvas`) and HTML/Slides (`SVG`).
//!
//! Supports `Line`, `Scatter`, and `Bar` plots with auto-scaled axes, gridlines,
//! dimensional axis labels, and legends without external `pgfplots` or Python.

use std::fmt::Write as _;

use crate::fonts::FontId;
use crate::writer::PdfCanvas;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlotKind {
    #[default]
    Line,
    Scatter,
    Bar,
}

impl PlotKind {
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "line" | "lines" => Some(Self::Line),
            "scatter" | "points" => Some(Self::Scatter),
            "bar" | "bars" | "histogram" => Some(Self::Bar),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlotSeries {
    pub label: String,
    pub points: Vec<(f64, f64)>,
    pub color: Option<(f64, f64, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlotSpec {
    pub title: String,
    pub x_label: String,
    pub y_label: String,
    pub kind: PlotKind,
    pub width_pt: f64,
    pub height_pt: f64,
    pub series: Vec<PlotSeries>,
    pub grid: bool,
    pub dark_mode: bool,
}

impl Default for PlotSpec {
    fn default() -> Self {
        Self {
            title: String::new(),
            x_label: "x".to_string(),
            y_label: "y".to_string(),
            kind: PlotKind::Line,
            width_pt: 380.0,
            height_pt: 210.0,
            series: Vec::new(),
            grid: true,
            dark_mode: false,
        }
    }
}

const PALETTE: &[(f64, f64, f64)] = &[
    (0.145, 0.388, 0.922), // blue #2563eb
    (0.863, 0.149, 0.149), // red #dc2626
    (0.086, 0.639, 0.290), // green #16a34a
    (0.851, 0.467, 0.024), // amber #d97706
    (0.576, 0.200, 0.918), // purple #9333ea
];

impl PlotSpec {
    /// Parses numeric `(x, y)` pairs from CSV text (skipping a non-numeric header row).
    pub fn points_from_csv(
        csv_text: &str,
        x_col: usize,
        y_col: usize,
    ) -> Result<Vec<(f64, f64)>, String> {
        let mut points = Vec::new();
        for (line_idx, raw_line) in csv_text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split(',').map(str::trim).collect();
            let Some(xs) = cols.get(x_col) else {
                return Err(format!(
                    "CSV line {} missing x column {}",
                    line_idx + 1,
                    x_col
                ));
            };
            let Some(ys) = cols.get(y_col) else {
                return Err(format!(
                    "CSV line {} missing y column {}",
                    line_idx + 1,
                    y_col
                ));
            };
            match (xs.parse::<f64>(), ys.parse::<f64>()) {
                (Ok(x), Ok(y)) if x.is_finite() && y.is_finite() => points.push((x, y)),
                _ if line_idx == 0 => continue, // skip header row
                _ => {
                    return Err(format!(
                        "CSV line {} has non-numeric value (`{}`, `{}`)",
                        line_idx + 1,
                        xs,
                        ys
                    ));
                }
            }
        }
        Ok(points)
    }

    fn bounds(&self) -> (f64, f64, f64, f64) {
        let mut xmin = f64::INFINITY;
        let mut xmax = f64::NEG_INFINITY;
        let mut ymin = f64::INFINITY;
        let mut ymax = f64::NEG_INFINITY;
        for s in &self.series {
            for &(x, y) in &s.points {
                xmin = xmin.min(x);
                xmax = xmax.max(x);
                ymin = ymin.min(y);
                ymax = ymax.max(y);
            }
        }
        if !xmin.is_finite() {
            return (0.0, 1.0, 0.0, 1.0);
        }
        if self.kind == PlotKind::Bar && ymin > 0.0 {
            ymin = 0.0;
        }
        if (xmax - xmin).abs() < 1e-12 {
            xmin -= 0.5;
            xmax += 0.5;
        }
        if (ymax - ymin).abs() < 1e-12 {
            ymin -= 0.5;
            ymax += 0.5;
        } else {
            let ypad = (ymax - ymin) * 0.08;
            if self.kind != PlotKind::Bar || ymin < 0.0 {
                ymin -= ypad;
            }
            ymax += ypad;
        }
        (xmin, xmax, ymin, ymax)
    }
}

fn format_tick(v: f64) -> String {
    if v.abs() < 1e-9 {
        "0".to_string()
    } else if (v - v.round()).abs() < 1e-6 && v.abs() < 1e6 {
        format!("{}", v.round() as i64)
    } else {
        format!("{:.2}", v)
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Renders a `PlotSpec` into a standalone responsive `<svg>` string for HTML and Slides.
pub fn render_plot_to_svg(spec: &PlotSpec) -> String {
    let w = spec.width_pt.max(200.0);
    let h = spec.height_pt.max(140.0);
    let pad_l = 48.0;
    let pad_r = 18.0;
    let pad_t = if spec.title.is_empty() { 16.0 } else { 30.0 };
    let pad_b = 38.0;
    let plot_w = (w - pad_l - pad_r).max(40.0);
    let plot_h = (h - pad_t - pad_b).max(40.0);

    let (xmin, xmax, ymin, ymax) = spec.bounds();
    let map_x = |x: f64| pad_l + ((x - xmin) / (xmax - xmin)) * plot_w;
    let map_y = |y: f64| pad_t + plot_h - ((y - ymin) / (ymax - ymin)) * plot_h;

    let bg = if spec.dark_mode { "#11151e" } else { "#ffffff" };
    let fg = if spec.dark_mode { "#e5e9f0" } else { "#1e293b" };
    let grid_col = if spec.dark_mode { "#2b3446" } else { "#e2e8f0" };
    let axis_col = if spec.dark_mode { "#94a3b8" } else { "#475569" };

    let mut svg = String::new();
    let _ = writeln!(
        svg,
        r#"<svg class="klx-plot-svg" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.1} {h:.1}" width="100%" style="max-width:{w:.0}px;height:auto;background:{bg};border-radius:6px;">"#
    );
    if !spec.title.is_empty() {
        let _ = writeln!(
            svg,
            r#"  <text x="{:.1}" y="19" text-anchor="middle" font-family="sans-serif" font-size="12" font-weight="600" fill="{fg}">{}</text>"#,
            pad_l + plot_w / 2.0,
            escape_xml(&spec.title)
        );
    }

    // Grid & ticks (5 steps)
    let steps = 4usize;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let gx = pad_l + t * plot_w;
        let gy = pad_t + (1.0 - t) * plot_h;
        let xv = xmin + t * (xmax - xmin);
        let yv = ymin + t * (ymax - ymin);
        if spec.grid {
            let _ = writeln!(
                svg,
                r#"  <line x1="{gx:.1}" y1="{pad_t:.1}" x2="{gx:.1}" y2="{:.1}" stroke="{grid_col}" stroke-width="1"/>"#,
                pad_t + plot_h
            );
            let _ = writeln!(
                svg,
                r#"  <line x1="{pad_l:.1}" y1="{gy:.1}" x2="{:.1}" y2="{gy:.1}" stroke="{grid_col}" stroke-width="1"/>"#,
                pad_l + plot_w
            );
        }
        let _ = writeln!(
            svg,
            r#"  <text x="{gx:.1}" y="{:.1}" text-anchor="middle" font-family="sans-serif" font-size="9" fill="{axis_col}">{}</text>"#,
            pad_t + plot_h + 13.0,
            format_tick(xv)
        );
        let _ = writeln!(
            svg,
            r#"  <text x="{:.1}" y="{:.1}" text-anchor="end" font-family="sans-serif" font-size="9" fill="{axis_col}">{}</text>"#,
            pad_l - 6.0,
            gy + 3.0,
            format_tick(yv)
        );
    }

    // Axes box
    let _ = writeln!(
        svg,
        r#"  <rect x="{pad_l:.1}" y="{pad_t:.1}" width="{plot_w:.1}" height="{plot_h:.1}" fill="none" stroke="{axis_col}" stroke-width="1.2"/>"#
    );

    // Axis labels
    if !spec.x_label.is_empty() {
        let _ = writeln!(
            svg,
            r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-family="sans-serif" font-size="10" fill="{fg}">{}</text>"#,
            pad_l + plot_w / 2.0,
            h - 6.0,
            escape_xml(&spec.x_label)
        );
    }
    if !spec.y_label.is_empty() {
        let yc = pad_t + plot_h / 2.0;
        let _ = writeln!(
            svg,
            r#"  <text x="13" y="{yc:.1}" text-anchor="middle" transform="rotate(-90 13 {yc:.1})" font-family="sans-serif" font-size="10" fill="{fg}">{}</text>"#,
            escape_xml(&spec.y_label)
        );
    }

    // Series
    for (idx, s) in spec.series.iter().enumerate() {
        let (r, g, b) = s.color.unwrap_or(PALETTE[idx % PALETTE.len()]);
        let col = format!(
            "#{:02x}{:02x}{:02x}",
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b * 255.0).round() as u8
        );
        match spec.kind {
            PlotKind::Line => {
                if !s.points.is_empty() {
                    let pts: Vec<String> = s
                        .points
                        .iter()
                        .map(|&(x, y)| format!("{:.1},{:.1}", map_x(x), map_y(y)))
                        .collect();
                    let _ = writeln!(
                        svg,
                        r#"  <polyline fill="none" stroke="{col}" stroke-width="2" points="{}"/>"#,
                        pts.join(" ")
                    );
                }
            }
            PlotKind::Scatter => {
                for &(x, y) in &s.points {
                    let _ = writeln!(
                        svg,
                        r#"  <circle cx="{:.1}" cy="{:.1}" r="3.2" fill="{col}"/>"#,
                        map_x(x),
                        map_y(y)
                    );
                }
            }
            PlotKind::Bar => {
                let n = s.points.len().max(1) as f64;
                let bar_w = (plot_w / (n * 1.6)).clamp(4.0, 28.0);
                let base_y = map_y(0.0_f64.clamp(ymin, ymax));
                for &(x, y) in &s.points {
                    let cx = map_x(x);
                    let cy = map_y(y);
                    let top = cy.min(base_y);
                    let bh = (base_y - cy).abs().max(1.0);
                    let _ = writeln!(
                        svg,
                        r#"  <rect x="{:.1}" y="{top:.1}" width="{bar_w:.1}" height="{bh:.1}" fill="{col}" opacity="0.88"/>"#,
                        cx - bar_w / 2.0
                    );
                }
            }
        }
    }

    let _ = writeln!(svg, "</svg>");
    svg
}

/// Renders a `PlotSpec` directly onto a `PdfCanvas` inside the box `(x, y, w, h)` (PDF bottom-left origin).
pub fn render_plot_to_canvas(
    spec: &PlotSpec,
    canvas: &mut PdfCanvas,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) {
    let pad_l = 42.0;
    let pad_r = 14.0;
    let pad_b = 28.0;
    let pad_t = if spec.title.is_empty() { 12.0 } else { 24.0 };
    let plot_w = (w - pad_l - pad_r).max(40.0);
    let plot_h = (h - pad_t - pad_b).max(40.0);
    let px0 = x + pad_l;
    let py0 = y + pad_b;

    let (xmin, xmax, ymin, ymax) = spec.bounds();
    let map_x = |vx: f64| px0 + ((vx - xmin) / (xmax - xmin)) * plot_w;
    let map_y = |vy: f64| py0 + ((vy - ymin) / (ymax - ymin)) * plot_h;

    let dark = canvas.dark_mode || spec.dark_mode;
    let (fg_r, fg_g, fg_b) = if dark {
        (0.90, 0.93, 0.95)
    } else {
        (0.12, 0.16, 0.23)
    };
    let (grid_r, grid_g, grid_b) = if dark {
        (0.20, 0.25, 0.34)
    } else {
        (0.86, 0.89, 0.93)
    };

    if !spec.title.is_empty() {
        canvas.set_fill_rgb(fg_r, fg_g, fg_b);
        canvas.draw_text(
            px0 + plot_w / 2.0 - (spec.title.len() as f64 * 2.5),
            y + h - 14.0,
            FontId::Bold,
            10.0,
            &spec.title,
        );
    }

    let steps = 4usize;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let gx = px0 + t * plot_w;
        let gy = py0 + t * plot_h;
        let xv = xmin + t * (xmax - xmin);
        let yv = ymin + t * (ymax - ymin);
        if spec.grid {
            canvas.set_stroke_rgb(grid_r, grid_g, grid_b);
            canvas.draw_line(gx, py0, gx, py0 + plot_h, 0.5);
            canvas.draw_line(px0, gy, px0 + plot_w, gy, 0.5);
        }
        canvas.set_fill_rgb(fg_r, fg_g, fg_b);
        let xt = format_tick(xv);
        canvas.draw_text(
            gx - (xt.len() as f64 * 2.0),
            py0 - 11.0,
            FontId::Roman,
            7.5,
            &xt,
        );
        let yt = format_tick(yv);
        canvas.draw_text(
            px0 - 6.0 - (yt.len() as f64 * 4.0),
            gy - 2.5,
            FontId::Roman,
            7.5,
            &yt,
        );
    }

    canvas.set_stroke_rgb(fg_r, fg_g, fg_b);
    canvas.stroke_rect(px0, py0, plot_w, plot_h, 0.8);

    if !spec.x_label.is_empty() {
        canvas.set_fill_rgb(fg_r, fg_g, fg_b);
        canvas.draw_text(
            px0 + plot_w / 2.0 - (spec.x_label.len() as f64 * 2.2),
            y + 4.0,
            FontId::Roman,
            8.5,
            &spec.x_label,
        );
    }

    for (idx, s) in spec.series.iter().enumerate() {
        let (r, g, b) = s.color.unwrap_or(PALETTE[idx % PALETTE.len()]);
        canvas.set_stroke_rgb(r, g, b);
        canvas.set_fill_rgb(r, g, b);
        match spec.kind {
            PlotKind::Line => {
                let pts: Vec<(f64, f64)> = s
                    .points
                    .iter()
                    .map(|&(vx, vy)| (map_x(vx), map_y(vy)))
                    .collect();
                canvas.draw_polyline(&pts, 1.4);
            }
            PlotKind::Scatter => {
                for &(vx, vy) in &s.points {
                    canvas.fill_rect(map_x(vx) - 2.0, map_y(vy) - 2.0, 4.0, 4.0);
                }
            }
            PlotKind::Bar => {
                let n = s.points.len().max(1) as f64;
                let bar_w = (plot_w / (n * 1.6)).clamp(3.0, 22.0);
                let base_y = map_y(0.0_f64.clamp(ymin, ymax));
                for &(vx, vy) in &s.points {
                    let cx = map_x(vx);
                    let cy = map_y(vy);
                    let bot = cy.min(base_y);
                    let bh = (base_y - cy).abs().max(1.0);
                    canvas.fill_rect(cx - bar_w / 2.0, bot, bar_w, bh);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_line_scatter_and_bar_plots_to_svg_and_pdf() {
        let pts = PlotSpec::points_from_csv("epoch,loss\n0,1.0\n1,0.4\n2,0.1\n", 0, 1).unwrap();
        assert_eq!(pts.len(), 3);

        for kind in [PlotKind::Line, PlotKind::Scatter, PlotKind::Bar] {
            let spec = PlotSpec {
                title: "Convergence".to_string(),
                x_label: "Epoch".to_string(),
                y_label: "Loss".to_string(),
                kind,
                series: vec![PlotSeries {
                    label: "train".to_string(),
                    points: pts.clone(),
                    color: None,
                }],
                ..PlotSpec::default()
            };

            let svg = render_plot_to_svg(&spec);
            assert!(svg.contains("<svg class=\"klx-plot-svg\""));
            assert!(svg.contains("Convergence"));

            let mut plots = std::collections::BTreeMap::new();
            plots.insert("plot_1".to_string(), spec);
            let cfg = crate::TypesetConfig {
                preset: crate::LayoutPreset::Ams,
                title: "Plot Test".to_string(),
                authors: vec!["Ada".to_string()],
                anonymize: false,
                dark_mode: false,
                bib_entries: Vec::new(),
                style: None,
                plots,
            };
            let pdf = crate::render_latex_to_pdf("\\section{Results}\n\\klxplot{plot_1}", &cfg);
            assert!(pdf.starts_with(b"%PDF-1.4"));
            let pdf_text = String::from_utf8_lossy(&pdf);
            assert!(pdf_text.contains("Convergence"));
        }
    }
}
