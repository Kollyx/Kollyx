use crate::fonts::{FontId, encode_win_ansi, str_width_pt};
use crate::macro_expand::extract_and_expand_macros;
use crate::math::{MathStyle, clean_tex_text, layout_math_formula};
use crate::tikzcd::{parse_and_layout_tikzcd, render_tikzcd_to_canvas};
use crate::writer::{PdfCanvas, PdfDocument, PdfOutlineEntry};

#[derive(Debug, Clone)]
pub struct SlideDeckSpec {
    pub title: String,
    pub authors: Vec<String>,
    pub theme: String,
    pub aspect_ratio: String,
    pub preludes_tex: String,
    pub formal_coverage_pct: Option<usize>,
    pub formal_summary: Option<String>,
    pub frames: Vec<SlideFrame>,
}

#[derive(Debug, Clone)]
pub struct SlideFrame {
    pub kind_badge: String,
    pub heading: String,
    pub label: Option<String>,
    pub body_tex: String,
    pub is_equation: bool,
    pub is_tikzcd: bool,
    pub formal_decl: Option<String>,
    pub formal_prover: Option<String>,
    pub formal_status: Option<String>,
}

/// Renders a 16:9 (720 x 405 pt) or 4:3 (640 x 480 pt) Beamer-style PDF presentation with
/// native `/Outlines` bookmarks, vector math formulas, commutative diagrams, Lean 4 badges, and progress bar.
pub fn render_slides_to_pdf(spec: &SlideDeckSpec) -> Vec<u8> {
    let (slide_w, slide_h) = if spec.aspect_ratio == "4:3" {
        (640.0, 480.0)
    } else {
        (720.0, 405.0) // 16:9 widescreen
    };

    let total_slides = spec.frames.len() + 2; // Title slide + Outline slide + content frames
    let mut pages = Vec::with_capacity(total_slides);
    let mut outlines = Vec::with_capacity(total_slides);

    // 1. Title Slide (Slide 1)
    let mut title_canvas = PdfCanvas::new(slide_w, slide_h);
    // Deep navy academic backdrop header
    title_canvas.set_fill_rgb(0.08, 0.14, 0.28);
    title_canvas.fill_rect(0.0, slide_h * 0.36, slide_w, slide_h * 0.64);
    // Accent gold/blue stripe
    title_canvas.set_fill_rgb(0.22, 0.52, 0.96);
    title_canvas.fill_rect(0.0, slide_h * 0.36, slide_w, 4.0);

    // Title text in white
    title_canvas.set_fill_rgb(1.0, 1.0, 1.0);
    title_canvas.draw_text(48.0, slide_h * 0.68, FontId::Bold, 24.0, &spec.title);
    title_canvas.set_fill_rgb(0.75, 0.84, 0.98);
    title_canvas.draw_text(
        48.0,
        slide_h * 0.56,
        FontId::Italic,
        13.0,
        "Kollyx Automated Mathematical Presentation Deck (16:9)",
    );

    // Authors on lower light area
    title_canvas.set_fill_rgb(0.12, 0.16, 0.24);
    title_canvas.draw_text(
        48.0,
        slide_h * 0.22,
        FontId::Bold,
        14.0,
        &spec.authors.join("   •   "),
    );
    title_canvas.set_fill_rgb(0.42, 0.48, 0.58);
    title_canvas.draw_text(
        48.0,
        slide_h * 0.15,
        FontId::Roman,
        10.5,
        &format!(
            "Theme: {}   |   Aspect Ratio: {}   |   {} Slides",
            spec.theme, spec.aspect_ratio, total_slides
        ),
    );
    if let Some(pct) = spec.formal_coverage_pct {
        let track_x = 48.0;
        let track_y = slide_h * 0.06;
        let track_w = 140.0;
        let track_h = 8.0;
        title_canvas.set_fill_rgb(0.84, 0.88, 0.94);
        title_canvas.fill_rect(track_x, track_y, track_w, track_h);
        title_canvas.set_fill_rgb(0.08, 0.58, 0.32);
        title_canvas.fill_rect(
            track_x,
            track_y,
            track_w * ((pct.min(100) as f64) / 100.0),
            track_h,
        );
        let sum_txt = spec
            .formal_summary
            .as_deref()
            .unwrap_or("Multi-Prover Verified");
        title_canvas.set_fill_rgb(0.12, 0.22, 0.38);
        title_canvas.draw_text(
            track_x + track_w + 12.0,
            track_y + 0.5,
            FontId::Bold,
            9.5,
            &format!("Formalization Coverage: {}% ({})", pct, sum_txt),
        );
    }
    pages.push(title_canvas);
    outlines.push(PdfOutlineEntry {
        title: format!("1. Title: {}", spec.title),
        level: 1,
        page_idx: 0,
        y_pt: slide_h,
    });

    // 2. Agenda / Outline Slide (Slide 2)
    let mut toc_canvas = PdfCanvas::new(slide_w, slide_h);
    draw_slide_chrome(
        &mut toc_canvas,
        slide_w,
        slide_h,
        "Presentation Outline",
        &spec.title,
        2,
        total_slides,
    );
    let mut ry = slide_h - 88.0;
    for (idx, frame) in spec.frames.iter().take(9).enumerate() {
        toc_canvas.set_fill_rgb(0.15, 0.38, 0.88);
        toc_canvas.draw_text(52.0, ry, FontId::Bold, 12.0, &format!("{}.", idx + 1));
        toc_canvas.set_fill_rgb(0.08, 0.12, 0.20);
        toc_canvas.draw_text(
            76.0,
            ry,
            FontId::Bold,
            12.0,
            &format!("[{}] {}", frame.kind_badge, frame.heading),
        );
        if let Some(lbl) = &frame.label {
            toc_canvas.set_fill_rgb(0.45, 0.52, 0.62);
            toc_canvas.draw_text(480.0, ry, FontId::Mono, 10.0, &format!("({})", lbl));
        }
        ry -= 26.0;
    }
    pages.push(toc_canvas);
    outlines.push(PdfOutlineEntry {
        title: "2. Presentation Outline".to_string(),
        level: 1,
        page_idx: 1,
        y_pt: slide_h,
    });

    // 3. Content Slides (Slides 3..=total_slides)
    for (idx, frame) in spec.frames.iter().enumerate() {
        let slide_no = idx + 3;
        let mut canvas = PdfCanvas::new(slide_w, slide_h);
        let frame_title = format!("{}: {}", frame.kind_badge, frame.heading);
        draw_slide_chrome(
            &mut canvas,
            slide_w,
            slide_h,
            &frame_title,
            &spec.title,
            slide_no,
            total_slides,
        );

        let full_src = format!("{}\n{}", spec.preludes_tex, frame.body_tex);
        let expanded = extract_and_expand_macros(&full_src);

        // Card container
        let card_x = 44.0;
        let card_y = 66.0;
        let card_w = slide_w - 88.0;
        let card_h = slide_h - 142.0;

        canvas.set_fill_rgb(0.975, 0.982, 0.992);
        canvas.fill_rect(card_x, card_y, card_w, card_h);
        canvas.set_fill_rgb(0.15, 0.38, 0.88);
        canvas.fill_rect(card_x, card_y, 3.8, card_h);

        // Header inside card
        canvas.set_fill_rgb(0.10, 0.20, 0.45);
        let badge_line = match &frame.label {
            Some(l) => format!("{}   [{}]", frame.kind_badge.to_uppercase(), l),
            None => frame.kind_badge.to_uppercase(),
        };
        canvas.draw_text(
            card_x + 18.0,
            card_y + card_h - 26.0,
            FontId::Bold,
            11.0,
            &badge_line,
        );

        if let Some(lean_decl) = &frame.formal_decl {
            let prover_name = frame.formal_prover.as_deref().unwrap_or("Lean 4");
            let status_name = frame.formal_status.as_deref().unwrap_or("verified");
            let badge_txt = format!("{} ({}): {}", prover_name, status_name, lean_decl);
            let bw = str_width_pt(&encode_win_ansi(&badge_txt), FontId::Mono, 8.5) + 16.0;
            let bx = card_x + card_w - bw - 14.0;
            let by = card_y + card_h - 32.0;
            if status_name.contains("sorry") || status_name.contains("Admitted") {
                canvas.set_fill_rgb(0.99, 0.93, 0.82);
                canvas.fill_rect(bx, by, bw, 18.0);
                canvas.set_fill_rgb(0.62, 0.30, 0.04);
            } else if status_name.contains("axiom") {
                canvas.set_fill_rgb(0.91, 0.92, 0.99);
                canvas.fill_rect(bx, by, bw, 18.0);
                canvas.set_fill_rgb(0.24, 0.22, 0.68);
            } else {
                canvas.set_fill_rgb(0.86, 0.97, 0.90);
                canvas.fill_rect(bx, by, bw, 18.0);
                canvas.set_fill_rgb(0.08, 0.42, 0.20);
            }
            canvas.draw_text(bx + 8.0, by + 5.0, FontId::Mono, 8.5, &badge_txt);
        }

        canvas.set_fill_rgb(0.05, 0.07, 0.12);
        canvas.set_stroke_rgb(0.05, 0.07, 0.12);

        if frame.is_tikzcd {
            let diag = parse_and_layout_tikzcd(&expanded, 13.5);
            render_tikzcd_to_canvas(
                &diag,
                &mut canvas,
                card_x + 18.0,
                card_y + 16.0,
                card_w - 36.0,
                card_h - 54.0,
                13.5,
            );
        } else if frame.is_equation {
            let mbox = layout_math_formula(expanded.trim(), 16.5, MathStyle::Display);
            let mx = card_x + ((card_w - mbox.width) * 0.5).max(20.0);
            let my = card_y + card_h * 0.48;
            mbox.render_to(&mut canvas, mx, my);
        } else {
            render_slide_mixed_body(
                &mut canvas,
                &expanded,
                card_x + 20.0,
                card_y + card_h - 56.0,
                card_w - 40.0,
                14.0,
            );
        }

        pages.push(canvas);
        outlines.push(PdfOutlineEntry {
            title: format!("{}. {}", slide_no, frame_title),
            level: 1,
            page_idx: slide_no - 1,
            y_pt: slide_h,
        });
    }

    let doc = PdfDocument {
        title: format!("{} (Slides)", spec.title),
        author: spec.authors.join(", "),
        subject: "Kollyx 16:9 Beamer Presentation".to_string(),
        pages,
        outlines,
    };
    doc.to_bytes()
}

fn draw_slide_chrome(
    canvas: &mut PdfCanvas,
    slide_w: f64,
    slide_h: f64,
    frame_title: &str,
    deck_title: &str,
    slide_no: usize,
    total_slides: usize,
) {
    // Top Frame Title Bar
    let bar_h = 46.0;
    canvas.set_fill_rgb(0.08, 0.14, 0.28);
    canvas.fill_rect(0.0, slide_h - bar_h, slide_w, bar_h);
    canvas.set_fill_rgb(1.0, 1.0, 1.0);
    canvas.draw_text(32.0, slide_h - 30.0, FontId::Bold, 15.5, frame_title);

    // Bottom footer & proportional progress bar
    canvas.set_fill_rgb(0.94, 0.96, 0.98);
    canvas.fill_rect(0.0, 0.0, slide_w, 26.0);
    canvas.set_fill_rgb(0.35, 0.42, 0.52);
    canvas.draw_text(32.0, 9.0, FontId::Italic, 9.0, deck_title);

    let counter_str = format!("{} / {}", slide_no, total_slides);
    let cw = str_width_pt(&encode_win_ansi(&counter_str), FontId::Bold, 9.5);
    canvas.draw_text(slide_w - cw - 32.0, 9.0, FontId::Bold, 9.5, &counter_str);

    // Progress indicator bar along bottom edge
    let progress_w = slide_w * (slide_no as f64 / total_slides.max(1) as f64);
    canvas.set_fill_rgb(0.15, 0.38, 0.88);
    canvas.fill_rect(0.0, 26.0, progress_w, 2.5);

    canvas.set_fill_rgb(0.05, 0.07, 0.12);
    canvas.set_stroke_rgb(0.05, 0.07, 0.12);
}

fn render_slide_mixed_body(
    canvas: &mut PdfCanvas,
    text: &str,
    start_x: f64,
    start_y: f64,
    max_w: f64,
    font_size: f64,
) {
    let mut x = start_x;
    let mut y = start_y;
    let line_h = font_size * 1.65;
    let space_w = font_size * 0.28;

    let mut pos = 0usize;
    let bytes = text.as_bytes();

    while pos < bytes.len() {
        if bytes[pos] == b'$' {
            if let Some(end_rel) = text[pos + 1..].find('$') {
                let math_src = &text[pos + 1..pos + 1 + end_rel];
                let mbox = layout_math_formula(math_src, font_size, MathStyle::Inline);
                if x + mbox.width > start_x + max_w && x > start_x {
                    x = start_x;
                    y -= line_h;
                }
                mbox.render_to(canvas, x, y);
                x += mbox.width + space_w * 0.5;
                pos += 1 + end_rel + 1;
                continue;
            }
        }

        if bytes[pos].is_ascii_whitespace() {
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            x += space_w;
            continue;
        }

        let start = pos;
        while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() && bytes[pos] != b'$' {
            pos += 1;
        }
        let word = clean_tex_text(&text[start..pos]);
        if !word.is_empty() {
            let ww = str_width_pt(&encode_win_ansi(&word), FontId::Roman, font_size);
            if x + ww > start_x + max_w && x > start_x {
                x = start_x;
                y -= line_h;
            }
            canvas.draw_text(x, y, FontId::Roman, font_size, &word);
            x += ww;
        }
    }
}
