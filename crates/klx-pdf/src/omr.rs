use crate::fonts::{FontId, encode_win_ansi, str_width_pt};
use crate::writer::PdfCanvas;

/// Appends an Optical Mark Recognition (OMR) Bubble Answer Sheet & 2D Seed/Variant QR Matrix
/// page onto an exam PDF for automated optical scanner grading.
pub fn build_omr_answer_sheet_page(
    exam_title: &str,
    seed: u64,
    num_questions: usize,
    choices_per_question: usize,
) -> PdfCanvas {
    let page_w = 595.28; // A4
    let page_h = 841.89;
    let mut canvas = PdfCanvas::new(page_w, page_h);

    // 1. Draw OMR Corner Fiducial Alignment Marks (scanner registration squares)
    canvas.set_fill_rgb(0.0, 0.0, 0.0);
    for &(fx, fy) in &[
        (32.0, page_h - 46.0),
        (page_w - 46.0, page_h - 46.0),
        (32.0, 32.0),
        (page_w - 46.0, 32.0),
    ] {
        canvas.fill_rect(fx, fy, 14.0, 14.0);
    }

    // 2. Header Banner & Deterministic 2D QR/Matrix Barcode encoding `seed`
    canvas.set_fill_rgb(0.06, 0.09, 0.16);
    canvas.draw_text(
        60.0,
        page_h - 62.0,
        FontId::Bold,
        15.0,
        "OPTICAL MARK RECOGNITION (OMR) ANSWER SHEET",
    );
    canvas.set_fill_rgb(0.25, 0.30, 0.38);
    canvas.draw_text(
        60.0,
        page_h - 80.0,
        FontId::Roman,
        10.5,
        &format!("{}   |   Deterministic Variant Seed: {}", exam_title, seed),
    );

    // Draw 2D Matrix Barcode (11x11 grid with 3x3 QR finder patterns in corners + seeded data bits)
    draw_seed_qr_matrix(&mut canvas, page_w - 136.0, page_h - 134.0, 72.0, seed);
    canvas.set_fill_rgb(0.20, 0.25, 0.32);
    canvas.draw_text(
        page_w - 136.0,
        page_h - 145.0,
        FontId::Mono,
        7.5,
        &format!("SEED:{}", seed),
    );

    // 3. Student Identification Box
    let id_box_y = page_h - 178.0;
    canvas.set_stroke_rgb(0.45, 0.52, 0.62);
    canvas.stroke_rect(60.0, id_box_y, page_w - 215.0, 76.0, 0.8);
    canvas.set_fill_rgb(0.10, 0.14, 0.22);
    canvas.draw_text(
        72.0,
        id_box_y + 54.0,
        FontId::Bold,
        10.0,
        "Student Full Name:",
    );
    canvas.draw_line(175.0, id_box_y + 52.0, page_w - 170.0, id_box_y + 52.0, 0.5);

    canvas.draw_text(
        72.0,
        id_box_y + 30.0,
        FontId::Bold,
        10.0,
        "Registration / ID:",
    );
    canvas.draw_line(175.0, id_box_y + 28.0, page_w - 170.0, id_box_y + 28.0, 0.5);

    canvas.draw_text(
        72.0,
        id_box_y + 10.0,
        FontId::Italic,
        8.5,
        "Instructions: Fill the circle completely using a dark black or blue pen.",
    );

    // 4. OMR Bubble Grid for Questions 1..=num_questions
    let grid_top = id_box_y - 32.0;
    canvas.set_fill_rgb(0.08, 0.14, 0.28);
    canvas.fill_rect(60.0, grid_top, page_w - 120.0, 22.0);
    canvas.set_fill_rgb(1.0, 1.0, 1.0);
    canvas.draw_text(72.0, grid_top + 6.5, FontId::Bold, 10.5, "QUESTION");
    canvas.draw_text(170.0, grid_top + 6.5, FontId::Bold, 10.5, "ANSWER BUBBLES");

    let num_choices = choices_per_question.clamp(2, 5);
    let letters = ['A', 'B', 'C', 'D', 'E'];
    let mut row_y = grid_top - 28.0;

    for q_idx in 1..=num_questions {
        // Alternating row stripe
        if q_idx % 2 == 0 {
            canvas.set_fill_rgb(0.96, 0.97, 0.99);
            canvas.fill_rect(60.0, row_y - 8.0, page_w - 120.0, 26.0);
        }

        canvas.set_fill_rgb(0.08, 0.12, 0.20);
        canvas.draw_text(82.0, row_y, FontId::Bold, 11.0, &format!("Q{:02}", q_idx));

        for c_idx in 0..num_choices {
            let bx = 175.0 + (c_idx as f64) * 54.0;
            let letter = letters[c_idx];
            draw_omr_bubble(&mut canvas, bx, row_y + 4.0, 8.5, letter);
        }

        row_y -= 30.0;
    }

    canvas.set_fill_rgb(0.05, 0.07, 0.12);
    canvas.set_stroke_rgb(0.05, 0.07, 0.12);
    canvas
}

fn draw_omr_bubble(canvas: &mut PdfCanvas, cx: f64, cy: f64, r: f64, letter: char) {
    // Approximate circle with a 12-gon vector polygon
    let mut pts = Vec::with_capacity(13);
    for i in 0..=12 {
        let angle = (i as f64 / 12.0) * std::f64::consts::TAU;
        pts.push((cx + r * angle.cos(), cy + r * angle.sin()));
    }
    canvas.set_stroke_rgb(0.18, 0.24, 0.35);
    canvas.draw_polyline(&pts, 0.85);

    let s = letter.to_string();
    let lw = str_width_pt(&encode_win_ansi(&s), FontId::Bold, 8.5);
    canvas.set_fill_rgb(0.22, 0.28, 0.40);
    canvas.draw_text(cx - lw * 0.5, cy - 3.0, FontId::Bold, 8.5, &s);
}

fn draw_seed_qr_matrix(canvas: &mut PdfCanvas, x: f64, y: f64, size: f64, seed: u64) {
    let n = 11usize;
    let cell = size / (n as f64);
    canvas.set_fill_rgb(1.0, 1.0, 1.0);
    canvas.fill_rect(x - 2.0, y - 2.0, size + 4.0, size + 4.0);
    canvas.set_fill_rgb(0.0, 0.0, 0.0);

    for r in 0..n {
        for c in 0..n {
            let in_top_left = r < 3 && c < 3;
            let in_top_right = r < 3 && c >= n - 3;
            let in_bot_left = r >= n - 3 && c < 3;

            let bit = if in_top_left || in_top_right || in_bot_left {
                // Finder ring
                r == 0
                    || r == 2
                    || r == n - 3
                    || r == n - 1
                    || c == 0
                    || c == 2
                    || c == n - 3
                    || c == n - 1
                    || (r == 1 && c == 1)
                    || (r == 1 && c == n - 2)
                    || (r == n - 2 && c == 1)
            } else {
                let bit_idx = ((r * n + c) % 64) as u32;
                let mixed = seed.wrapping_mul(0x9E3779B97F4A7C15).rotate_left(bit_idx);
                (mixed & 1) == 1
            };

            if bit {
                let cx = x + (c as f64) * cell;
                let cy = y + ((n - 1 - r) as f64) * cell;
                canvas.fill_rect(cx, cy, cell, cell);
            }
        }
    }
}
