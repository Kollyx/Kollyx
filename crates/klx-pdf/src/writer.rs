use crate::fonts::{FontId, encode_win_ansi};
use std::fmt::Write as _;

/// Destination of a clickable PDF link annotation (`/Subtype /Link`).
#[derive(Debug, Clone, PartialEq)]
pub enum PdfLinkTarget {
    /// External web URI (`/S /URI`), e.g. `https://github.com/...` or `mailto:...`
    Uri(String),
    /// Internal document jump (`/Dest [page_obj 0 R /XYZ null y null]`)
    InternalPage { page_idx: usize, y_pt: f64 },
}

/// Clickable rectangular region on a PDF page.
#[derive(Debug, Clone)]
pub struct PdfLinkAnnot {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub target: PdfLinkTarget,
}

/// An entry in the native PDF Sidebar Bookmark Tree (`/Type /Outlines`).
#[derive(Debug, Clone)]
pub struct PdfOutlineEntry {
    pub title: String,
    pub level: u8, // 0 = Part/Chapter, 1 = Section, 2 = Subsection, 3 = Subsubsection
    pub page_idx: usize, // 0-based page index
    pub y_pt: f64, // Vertical destination coordinate on page
}

/// A single page canvas storing raw PDF content stream operators and clickable link annotations.
#[derive(Debug, Clone)]
pub struct PdfCanvas {
    pub width_pt: f64,
    pub height_pt: f64,
    pub stream: String,
    pub links: Vec<PdfLinkAnnot>,
    pub dark_mode: bool,
}

impl PdfCanvas {
    pub fn new(width_pt: f64, height_pt: f64) -> Self {
        Self {
            width_pt,
            height_pt,
            stream: String::with_capacity(8192),
            links: Vec::new(),
            dark_mode: false,
        }
    }

    /// Enables dark theme on this page canvas, painting a full-bleed dark slate
    /// background (`#11151e`) and adapting subsequent ink/card colors for contrast.
    pub fn enable_dark_mode(&mut self) {
        if self.dark_mode {
            return;
        }
        self.dark_mode = true;
        let _ = writeln!(
            &mut self.stream,
            "0.067 0.082 0.118 rg 0.00 0.00 {:.2} {:.2} re f",
            self.width_pt, self.height_pt
        );
        let _ = writeln!(
            &mut self.stream,
            "0.900 0.930 0.950 rg 0.900 0.930 0.950 RG"
        );
    }

    /// Paints a custom page background and default foreground ink color from a `.kxs` stylesheet.
    pub fn apply_page_theme(&mut self, bg: Option<(f64, f64, f64)>, fg: Option<(f64, f64, f64)>) {
        if let Some((r, g, b)) = bg {
            let _ = writeln!(
                &mut self.stream,
                "{:.3} {:.3} {:.3} rg 0.00 0.00 {:.2} {:.2} re f",
                r, g, b, self.width_pt, self.height_pt
            );
        }
        if let Some((r, g, b)) = fg {
            let _ = writeln!(
                &mut self.stream,
                "{:.3} {:.3} {:.3} rg {:.3} {:.3} {:.3} RG",
                r, g, b, r, g, b
            );
        }
    }

    /// Registers a clickable link rectangle `[x1, y1, x2, y2]` on this page.
    pub fn add_link(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, target: PdfLinkTarget) {
        if x2 > x1 && y2 > y1 {
            self.links.push(PdfLinkAnnot {
                x1,
                y1,
                x2,
                y2,
                target,
            });
        }
    }

    /// Draws WinAnsi-encoded text at `(x, y)` in points (origin = bottom-left).
    pub fn draw_text(&mut self, x: f64, y: f64, font: FontId, size_pt: f64, text: &str) {
        if text.is_empty() {
            return;
        }
        let bytes = encode_win_ansi(text);
        self.draw_raw_bytes(x, y, font, size_pt, &bytes);
    }

    /// Draws raw single-byte glyph codes (used for `Symbol` font or pre-encoded WinAnsi strings).
    pub fn draw_raw_bytes(&mut self, x: f64, y: f64, font: FontId, size_pt: f64, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let _ = write!(
            &mut self.stream,
            "BT /{} {:.2} Tf {:.2} {:.2} Td (",
            font.pdf_name(),
            size_pt,
            x,
            y
        );
        for &b in bytes {
            match b {
                b'(' => self.stream.push_str("\\("),
                b')' => self.stream.push_str("\\)"),
                b'\\' => self.stream.push_str("\\\\"),
                0x20..=0x7E => self.stream.push(b as char),
                other => {
                    let _ = write!(&mut self.stream, "\\{:03o}", other);
                }
            }
        }
        self.stream.push_str(") Tj ET\n");
    }

    /// Draws double-struck Blackboard Bold character (e.g. `\mathbb{Z}`, `\mathbb{Q}`, `\mathbb{R}`).
    pub fn draw_blackboard_bold(&mut self, x: f64, y: f64, size_pt: f64, text: &str) {
        let offset = (size_pt * 0.048).max(0.45);
        self.draw_text(x, y, FontId::Bold, size_pt, text);
        self.draw_text(x + offset, y, FontId::Roman, size_pt, text);
    }

    pub fn set_stroke_rgb(&mut self, r: f64, g: f64, b: f64) {
        let (r, g, b) = if self.dark_mode {
            adapt_dark_rgb(r, g, b)
        } else {
            (r, g, b)
        };
        let _ = writeln!(&mut self.stream, "{:.3} {:.3} {:.3} RG", r, g, b);
    }

    pub fn set_fill_rgb(&mut self, r: f64, g: f64, b: f64) {
        let (r, g, b) = if self.dark_mode {
            adapt_dark_rgb(r, g, b)
        } else {
            (r, g, b)
        };
        let _ = writeln!(&mut self.stream, "{:.3} {:.3} {:.3} rg", r, g, b);
    }

    /// Sets the PDF stroke dash pattern (e.g. `&[3.0, 2.0]` for dashed, `&[]` for solid).
    pub fn set_dash_pattern(&mut self, array: &[f64]) {
        if array.is_empty() {
            self.stream.push_str("[] 0 d\n");
        } else {
            let parts: Vec<String> = array.iter().map(|v| format!("{:.2}", v)).collect();
            let _ = writeln!(&mut self.stream, "[{}] 0 d", parts.join(" "));
        }
    }

    pub fn draw_line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, line_width: f64) {
        let _ = writeln!(
            &mut self.stream,
            "{:.2} w {:.2} {:.2} m {:.2} {:.2} l S",
            line_width, x1, y1, x2, y2
        );
    }

    pub fn draw_polyline(&mut self, points: &[(f64, f64)], line_width: f64) {
        if points.len() < 2 {
            return;
        }
        let _ = write!(
            &mut self.stream,
            "{:.2} w {:.2} {:.2} m ",
            line_width, points[0].0, points[0].1
        );
        for &(x, y) in &points[1..] {
            let _ = write!(&mut self.stream, "{:.2} {:.2} l ", x, y);
        }
        self.stream.push_str("S\n");
    }

    pub fn fill_polygon(&mut self, points: &[(f64, f64)]) {
        if points.len() < 3 {
            return;
        }
        let _ = write!(&mut self.stream, "{:.2} {:.2} m ", points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            let _ = write!(&mut self.stream, "{:.2} {:.2} l ", x, y);
        }
        self.stream.push_str("h f\n");
    }

    pub fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let _ = writeln!(&mut self.stream, "{:.2} {:.2} {:.2} {:.2} re f", x, y, w, h);
    }

    pub fn stroke_rect(&mut self, x: f64, y: f64, w: f64, h: f64, line_width: f64) {
        let _ = writeln!(
            &mut self.stream,
            "{:.2} w {:.2} {:.2} {:.2} {:.2} re S",
            line_width, x, y, w, h
        );
    }
}

/// Assembles multiple `PdfCanvas` pages, clickable `/Subtype /Link` annotations,
/// native `/Outlines` bookmark tree, and metadata into a strict PDF-1.4 binary.
pub struct PdfDocument {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub pages: Vec<PdfCanvas>,
    pub outlines: Vec<PdfOutlineEntry>,
}

impl PdfDocument {
    pub fn new(
        title: impl Into<String>,
        author: impl Into<String>,
        subject: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            author: author.into(),
            subject: subject.into(),
            pages: Vec::new(),
            outlines: Vec::new(),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        // Object layout:
        // 1: Catalog (with `/Outlines <outline_root_id> 0 R /PageMode /UseOutlines` when outlines exist)
        // 2: Pages root
        // 3..=8: Font objects (/F1..=/F6)
        // 9: Document Info dictionary
        // For each page i (0..N_pages):
        //   page_obj_id = 10 + i * 2
        //   content_obj_id = 10 + i * 2 + 1
        // Followed by indirect `/Type /Annot /Subtype /Link` objects
        // Followed by `/Type /Outlines` root and hierarchical bookmark item objects.

        let fonts = [
            FontId::Roman,
            FontId::Bold,
            FontId::Italic,
            FontId::BoldItalic,
            FontId::Mono,
            FontId::Symbol,
        ];

        let num_pages = self.pages.len();
        let first_annot_obj_id = 10 + num_pages * 2;
        let total_annots: usize = self.pages.iter().map(|p| p.links.len()).sum();
        let outline_root_obj_id = first_annot_obj_id + total_annots;

        let mut objects: Vec<Vec<u8>> = Vec::new();

        // 1: Catalog
        let catalog_str = if self.outlines.is_empty() {
            "<< /Type /Catalog /Pages 2 0 R >>".to_string()
        } else {
            format!(
                "<< /Type /Catalog /Pages 2 0 R /Outlines {} 0 R /PageMode /UseOutlines >>",
                outline_root_obj_id
            )
        };
        objects.push(catalog_str.into_bytes());

        // 2: Pages root
        let kids: Vec<String> = (0..num_pages)
            .map(|i| format!("{} 0 R", 10 + i * 2))
            .collect();
        objects.push(
            format!(
                "<< /Type /Pages /Kids [{}] /Count {} >>",
                kids.join(" "),
                num_pages
            )
            .into_bytes(),
        );

        // 3..=8: Fonts (/F1..=/F6)
        for font in fonts {
            let encoding = if font == FontId::Symbol {
                ""
            } else {
                " /Encoding /WinAnsiEncoding"
            };
            objects.push(
                format!(
                    "<< /Type /Font /Subtype /Type1 /BaseFont /{}{} >>",
                    font.base_font(),
                    encoding
                )
                .into_bytes(),
            );
        }

        // 9: Document Info
        objects.push(
            format!(
                "<< /Title ({}) /Author ({}) /Subject ({}) /Producer (Kollyx Pure-Rust LaTeX Engine v0.1) >>",
                escape_pdf_str(&self.title),
                escape_pdf_str(&self.author),
                escape_pdf_str(&self.subject)
            )
            .into_bytes(),
        );

        // Pre-serialize all annotation objects
        let mut next_annot_id = first_annot_obj_id;
        let mut page_annot_ids: Vec<Vec<usize>> = Vec::with_capacity(num_pages);
        let mut annot_objects: Vec<Vec<u8>> = Vec::with_capacity(total_annots);

        for page in &self.pages {
            let mut ids = Vec::with_capacity(page.links.len());
            for link in &page.links {
                let obj_id = next_annot_id;
                next_annot_id += 1;
                ids.push(obj_id);

                let action_or_dest = match &link.target {
                    PdfLinkTarget::Uri(uri) => format!(
                        "/A << /Type /Action /S /URI /URI ({}) >>",
                        escape_pdf_str(uri)
                    ),
                    PdfLinkTarget::InternalPage { page_idx, y_pt } => {
                        let clamped_idx = (*page_idx).min(num_pages.saturating_sub(1));
                        let target_page_obj_id = 10 + clamped_idx * 2;
                        format!(
                            "/Dest [{} 0 R /XYZ null {:.2} null]",
                            target_page_obj_id, y_pt
                        )
                    }
                };

                let annot_dict = format!(
                    "<< /Type /Annot /Subtype /Link /Rect [{:.2} {:.2} {:.2} {:.2}] /Border [0 0 0] {} >>",
                    link.x1, link.y1, link.x2, link.y2, action_or_dest
                );
                annot_objects.push(annot_dict.into_bytes());
            }
            page_annot_ids.push(ids);
        }

        // 10..10 + 2*N_pages: Page & Content Stream objects
        for (i, page) in self.pages.iter().enumerate() {
            let page_obj_id = 10 + i * 2;
            let content_obj_id = page_obj_id + 1;

            let annots_entry = if page_annot_ids[i].is_empty() {
                String::new()
            } else {
                let refs: Vec<String> = page_annot_ids[i]
                    .iter()
                    .map(|id| format!("{} 0 R", id))
                    .collect();
                format!(" /Annots [{}]", refs.join(" "))
            };

            let page_dict = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Contents {} 0 R{} /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R /F5 7 0 R /F6 8 0 R >> >> >>",
                page.width_pt, page.height_pt, content_obj_id, annots_entry
            );
            objects.push(page_dict.into_bytes());

            let stream_bytes = page.stream.as_bytes();
            let mut content_obj =
                format!("<< /Length {} >>\nstream\n", stream_bytes.len()).into_bytes();
            content_obj.extend_from_slice(stream_bytes);
            content_obj.extend_from_slice(b"endstream");
            objects.push(content_obj);
        }

        // Append all indirect link annotation objects
        objects.extend(annot_objects);

        // Build hierarchical `/Type /Outlines` tree if outlines exist
        if !self.outlines.is_empty() {
            let outline_objs =
                build_outline_tree_objects(&self.outlines, outline_root_obj_id, num_pages);
            objects.extend(outline_objs);
        }

        // Serialize PDF binary with exact byte offsets in `xref`
        let mut out = Vec::with_capacity(32768);
        out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        let mut offsets = Vec::with_capacity(objects.len() + 1);
        offsets.push(0usize);

        for (idx, obj_body) in objects.iter().enumerate() {
            let obj_id = idx + 1;
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", obj_id).as_bytes());
            out.extend_from_slice(obj_body);
            out.extend_from_slice(b"\nendobj\n");
        }

        let xref_offset = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for &off in &offsets[1..] {
            out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
        }

        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R /Info 9 0 R >>\nstartxref\n{}\n%%EOF\n",
                offsets.len(),
                xref_offset
            )
            .as_bytes(),
        );

        out
    }
}

/// Builds the `/Type /Outlines` root dictionary and all child outline item dictionaries,
/// organizing sections and subsections into a proper parent-child hierarchy (`/Parent`, `/First`, `/Last`, `/Next`, `/Prev`).
fn build_outline_tree_objects(
    entries: &[PdfOutlineEntry],
    root_obj_id: usize,
    num_pages: usize,
) -> Vec<Vec<u8>> {
    let n = entries.len();
    let item_obj_id = |idx: usize| root_obj_id + 1 + idx;

    // Determine parent index for each entry based on `level`
    let mut parent_of: Vec<Option<usize>> = vec![None; n];
    let mut children_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut root_children: Vec<usize> = Vec::new();

    for i in 0..n {
        let lvl = entries[i].level;
        // Find nearest preceding entry with strictly smaller level
        let mut found_parent = None;
        for j in (0..i).rev() {
            if entries[j].level < lvl {
                found_parent = Some(j);
                break;
            }
        }
        parent_of[i] = found_parent;
        if let Some(p) = found_parent {
            children_of[p].push(i);
        } else {
            root_children.push(i);
        }
    }

    let mut out = Vec::with_capacity(n + 1);

    // 0: `/Type /Outlines` root object
    let first_root = item_obj_id(*root_children.first().unwrap_or(&0));
    let last_root = item_obj_id(*root_children.last().unwrap_or(&0));
    out.push(
        format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
            first_root, last_root, n
        )
        .into_bytes(),
    );

    // 1..=n: Individual bookmark item objects
    for i in 0..n {
        let entry = &entries[i];
        let parent_id = parent_of[i].map(item_obj_id).unwrap_or(root_obj_id);
        let siblings = match parent_of[i] {
            Some(p) => &children_of[p],
            None => &root_children,
        };
        let pos_in_siblings = siblings.iter().position(|&x| x == i).unwrap_or(0);
        let prev_id = if pos_in_siblings > 0 {
            Some(item_obj_id(siblings[pos_in_siblings - 1]))
        } else {
            None
        };
        let next_id = siblings
            .get(pos_in_siblings + 1)
            .map(|&idx| item_obj_id(idx));

        let clamped_page = entry.page_idx.min(num_pages.saturating_sub(1));
        let target_page_obj_id = 10 + clamped_page * 2;

        let mut dict = format!(
            "<< /Title ({}) /Parent {} 0 R /Dest [{} 0 R /XYZ null {:.2} null]",
            escape_pdf_str(&entry.title),
            parent_id,
            target_page_obj_id,
            entry.y_pt
        );
        if let Some(pid) = prev_id {
            let _ = write!(&mut dict, " /Prev {} 0 R", pid);
        }
        if let Some(nid) = next_id {
            let _ = write!(&mut dict, " /Next {} 0 R", nid);
        }
        if !children_of[i].is_empty() {
            let first_c = item_obj_id(*children_of[i].first().unwrap());
            let last_c = item_obj_id(*children_of[i].last().unwrap());
            let _ = write!(
                &mut dict,
                " /First {} 0 R /Last {} 0 R /Count {}",
                first_c,
                last_c,
                children_of[i].len()
            );
        }
        dict.push_str(" >>");
        out.push(dict.into_bytes());
    }

    out
}

fn escape_pdf_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in encode_win_ansi(s) {
        match b {
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7E => out.push(b as char),
            other => {
                let _ = write!(&mut out, "\\{:03o}", other);
            }
        }
    }
    out
}

/// Adapts light-mode RGB colors to a high-contrast dark slate palette (`#11151e` background).
fn adapt_dark_rgb(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let chroma = max_c - min_c;

    // Neutral / near-neutral colors
    if chroma < 0.16 {
        if lum < 0.18 {
            // Black/dark ink -> crisp light text (#e6edf3)
            return (0.900, 0.930, 0.950);
        }
        if lum < 0.55 {
            // Muted dark gray -> muted light slate (#a8b7cc)
            return (0.660, 0.720, 0.800);
        }
        if lum > 0.88 {
            // Light card / table / callout fills -> dark surface (#1b222e)
            return (0.106, 0.133, 0.180);
        }
        // Subtle borders / rules -> dark slate border (#3d4c66)
        return (0.240, 0.298, 0.400);
    }

    // Chromatic accent colors (blue, green, amber, purple): lift dark accents for contrast
    if lum < 0.50 {
        let lift = 0.36;
        return (
            (r + lift * (1.0 - r)).min(0.96),
            (g + lift * (1.0 - g)).min(0.96),
            (b + lift * (1.0 - b)).min(0.98),
        );
    }
    // Light chromatic tints (e.g. soft yellow/blue/green callout backgrounds) -> deep tinted surface
    if lum > 0.82 {
        return (0.10 + r * 0.12, 0.12 + g * 0.12, 0.16 + b * 0.14);
    }
    (r, g, b)
}
