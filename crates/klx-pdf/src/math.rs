use crate::fonts::{
    FontId, SymbolClass, char_width_pt, encode_win_ansi, lookup_latex_symbol, str_width_pt,
};
use crate::macro_expand::read_braced;
use crate::writer::PdfCanvas;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathStyle {
    Display,      // $$ ... $$, \begin{equation}, \begin{align}
    Inline,       // $ ... $
    Script,       // First-level sub/superscript
    ScriptScript, // Nested sub/superscript
}

impl MathStyle {
    pub fn scale(self) -> f64 {
        match self {
            Self::Display | Self::Inline => 1.0,
            Self::Script => 0.72,
            Self::ScriptScript => 0.56,
        }
    }

    pub fn smaller(self) -> Self {
        match self {
            Self::Display | Self::Inline => Self::Script,
            Self::Script | Self::ScriptScript => Self::ScriptScript,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentKind {
    Hat,
    WideHat,
    Tilde,
    Overline,
    VecArrow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelimKind {
    Paren,      // ( )
    Bracket,    // [ ]
    Brace,      // { }
    Vert,       // | | (\lvert, \rvert)
    DoubleVert, // || || (\lVert, \rVert, \|, \Vert)
    Angle,      // \langle \rangle
    None,
}

#[derive(Debug, Clone)]
pub enum MathNode {
    Glyph {
        byte: u8,
        font: FontId,
        class: SymbolClass,
        width_em: Option<f64>,
    },
    TextRun {
        text: String,
        font: FontId,
        class: SymbolClass,
    },
    BlackboardBold(String),
    Space(f64), // in em units
    Frac {
        num: Vec<MathNode>,
        den: Vec<MathNode>,
    },
    Sqrt {
        index: Option<Vec<MathNode>>,
        radicand: Vec<MathNode>,
    },
    Accent {
        kind: AccentKind,
        base: Vec<MathNode>,
    },
    Script {
        base: Box<MathNode>,
        sub: Option<Vec<MathNode>>,
        sup: Option<Vec<MathNode>>,
        limits_above_below: bool,
    },
    Delimited {
        left: DelimKind,
        right: DelimKind,
        inner: Vec<MathNode>,
    },
    Matrix {
        left: DelimKind,
        right: DelimKind,
        rows: Vec<Vec<Vec<MathNode>>>,
    },
    Group(Vec<MathNode>),
}

impl MathNode {
    pub fn class(&self) -> SymbolClass {
        match self {
            Self::Glyph { class, .. } | Self::TextRun { class, .. } => *class,
            Self::Script { base, .. } => base.class(),
            _ => SymbolClass::Ord,
        }
    }

    pub fn is_big_op(&self) -> bool {
        self.class() == SymbolClass::BigOp
    }
}

/// Positioned drawing primitive inside a laid-out `MathBox` (coordinates relative to box origin `(0, 0)` on the baseline).
#[derive(Debug, Clone)]
pub enum MathDrawOp {
    RawBytes {
        x: f64,
        y: f64,
        font: FontId,
        size_pt: f64,
        bytes: Vec<u8>,
    },
    Blackboard {
        x: f64,
        y: f64,
        size_pt: f64,
        text: String,
    },
    Line {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        width: f64,
    },
    Polyline {
        points: Vec<(f64, f64)>,
        width: f64,
    },
}

/// A measured 2D bounding box with baseline-relative ascent, descent, width, and vector/glyph draw operations.
#[derive(Debug, Clone, Default)]
pub struct MathBox {
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
    pub ops: Vec<MathDrawOp>,
}

impl MathBox {
    pub fn height(&self) -> f64 {
        self.ascent + self.descent
    }

    pub fn translate(&mut self, dx: f64, dy: f64) {
        for op in &mut self.ops {
            match op {
                MathDrawOp::RawBytes { x, y, .. } | MathDrawOp::Blackboard { x, y, .. } => {
                    *x += dx;
                    *y += dy;
                }
                MathDrawOp::Line { x1, y1, x2, y2, .. } => {
                    *x1 += dx;
                    *y1 += dy;
                    *x2 += dx;
                    *y2 += dy;
                }
                MathDrawOp::Polyline { points, .. } => {
                    for (px, py) in points {
                        *px += dx;
                        *py += dy;
                    }
                }
            }
        }
    }

    pub fn merge_at(&mut self, mut child: MathBox, dx: f64, dy: f64) {
        child.translate(dx, dy);
        self.width = self.width.max(dx + child.width);
        self.ascent = self.ascent.max(dy + child.ascent);
        self.descent = self.descent.max((-dy + child.descent).max(0.0));
        self.ops.extend(child.ops);
    }

    pub fn render_to(&self, canvas: &mut PdfCanvas, origin_x: f64, baseline_y: f64) {
        for op in &self.ops {
            match op {
                MathDrawOp::RawBytes {
                    x,
                    y,
                    font,
                    size_pt,
                    bytes,
                } => {
                    canvas.draw_raw_bytes(origin_x + *x, baseline_y + *y, *font, *size_pt, bytes);
                }
                MathDrawOp::Blackboard {
                    x,
                    y,
                    size_pt,
                    text,
                } => {
                    canvas.draw_blackboard_bold(origin_x + *x, baseline_y + *y, *size_pt, text);
                }
                MathDrawOp::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    width,
                } => {
                    canvas.draw_line(
                        origin_x + *x1,
                        baseline_y + *y1,
                        origin_x + *x2,
                        baseline_y + *y2,
                        *width,
                    );
                }
                MathDrawOp::Polyline { points, width } => {
                    let abs_pts: Vec<(f64, f64)> = points
                        .iter()
                        .map(|&(px, py)| (origin_x + px, baseline_y + py))
                        .collect();
                    canvas.draw_polyline(&abs_pts, *width);
                }
            }
        }
    }
}

/// Parses a LaTeX math string into a sequence of `MathNode`s and lays it out into a 2D `MathBox`.
pub fn layout_math_formula(tex: &str, base_size_pt: f64, style: MathStyle) -> MathBox {
    let nodes = parse_math_nodes(tex, style);
    layout_node_seq(&nodes, base_size_pt, style)
}

pub fn parse_math_nodes(tex: &str, style: MathStyle) -> Vec<MathNode> {
    let mut parser = MathParser {
        src: tex,
        pos: 0,
        style,
    };
    parser.parse_list()
}

struct MathParser<'a> {
    src: &'a str,
    pos: usize,
    style: MathStyle,
}

impl<'a> MathParser<'a> {
    fn parse_list(&mut self) -> Vec<MathNode> {
        let mut nodes = Vec::new();
        while self.pos < self.src.len() {
            self.skip_ws();
            if self.pos >= self.src.len() {
                break;
            }
            if self.src[self.pos..].starts_with("\\right") {
                break;
            }
            let Some(mut atom) = self.parse_atom() else {
                break;
            };

            // Check for trailing _ (subscript) and ^ (superscript) in any order
            let mut sub = None;
            let mut sup = None;
            loop {
                self.skip_ws();
                if self.eat_char('_') {
                    sub = Some(self.parse_script_arg());
                } else if self.eat_char('^') {
                    sup = Some(self.parse_script_arg());
                } else if self.eat_char('\'') {
                    // Prime mark f'
                    let prime_node = MathNode::Glyph {
                        byte: 0xA2, // Symbol prime
                        font: FontId::Symbol,
                        class: SymbolClass::Ord,
                        width_em: Some(0.28),
                    };
                    sup.get_or_insert_with(Vec::new).push(prime_node);
                } else {
                    break;
                }
            }

            if sub.is_some() || sup.is_some() {
                let limits_above_below = self.style == MathStyle::Display && atom.is_big_op();
                atom = MathNode::Script {
                    base: Box::new(atom),
                    sub,
                    sup,
                    limits_above_below,
                };
            }

            nodes.push(atom);
        }
        nodes
    }

    fn parse_script_arg(&mut self) -> Vec<MathNode> {
        self.skip_ws();
        if self.pos < self.src.len()
            && self.src.as_bytes()[self.pos] == b'{'
            && let Some((inner, after)) = read_braced(&self.src[self.pos..])
        {
            self.pos = self.src.len() - after.len();
            return parse_math_nodes(&inner, self.style.smaller());
        }
        if let Some(single) = self.parse_atom() {
            vec![single]
        } else {
            Vec::new()
        }
    }

    fn parse_atom(&mut self) -> Option<MathNode> {
        self.skip_ws();
        if self.pos >= self.src.len() {
            return None;
        }
        let b = self.src.as_bytes()[self.pos];
        match b {
            b'{' => {
                if let Some((inner, after)) = read_braced(&self.src[self.pos..]) {
                    self.pos = self.src.len() - after.len();
                    Some(MathNode::Group(parse_math_nodes(&inner, self.style)))
                } else {
                    self.pos += 1;
                    None
                }
            }
            b'\\' => self.parse_command(),
            b'a'..=b'z' | b'A'..=b'Z' => {
                self.pos += 1;
                Some(MathNode::Glyph {
                    byte: b,
                    font: FontId::Italic,
                    class: SymbolClass::Ord,
                    width_em: None,
                })
            }
            b'0'..=b'9'
            | b'.'
            | b','
            | b';'
            | b':'
            | b'('
            | b')'
            | b'['
            | b']'
            | b'/'
            | b'|'
            | b'!' => {
                self.pos += 1;
                Some(MathNode::Glyph {
                    byte: b,
                    font: FontId::Roman,
                    class: SymbolClass::Ord,
                    width_em: None,
                })
            }
            b'+' | b'-' => {
                self.pos += 1;
                Some(MathNode::Glyph {
                    byte: b,
                    font: FontId::Roman,
                    class: SymbolClass::Bin,
                    width_em: None,
                })
            }
            b'=' | b'<' | b'>' => {
                self.pos += 1;
                Some(MathNode::Glyph {
                    byte: b,
                    font: FontId::Roman,
                    class: SymbolClass::Rel,
                    width_em: None,
                })
            }
            _ => {
                let ch = self.src[self.pos..].chars().next()?;
                self.pos += ch.len_utf8();
                Some(MathNode::TextRun {
                    text: ch.to_string(),
                    font: FontId::Roman,
                    class: SymbolClass::Ord,
                })
            }
        }
    }

    fn parse_command(&mut self) -> Option<MathNode> {
        self.pos += 1; // skip '\'
        if self.pos >= self.src.len() {
            return None;
        }

        // Single non-alpha escaped chars: \{, \}, \|, \,, \;, \:, \!, \
        let first = self.src.as_bytes()[self.pos];
        if !first.is_ascii_alphabetic() {
            self.pos += 1;
            return match first {
                b'|' => Some(MathNode::TextRun {
                    text: "||".to_string(),
                    font: FontId::Roman,
                    class: SymbolClass::Ord,
                }),
                b'{' | b'}' | b'%' | b'$' | b'&' | b'#' | b'_' => Some(MathNode::Glyph {
                    byte: first,
                    font: FontId::Roman,
                    class: SymbolClass::Ord,
                    width_em: None,
                }),
                b',' => Some(MathNode::Space(0.17)),
                b':' => Some(MathNode::Space(0.22)),
                b';' => Some(MathNode::Space(0.28)),
                b' ' => Some(MathNode::Space(0.33)),
                b'!' => Some(MathNode::Space(0.0)),
                _ => Some(MathNode::Space(0.1)),
            };
        }

        let start = self.pos;
        while self.pos < self.src.len() && self.src.as_bytes()[self.pos].is_ascii_alphabetic() {
            self.pos += 1;
        }
        let cmd = &self.src[start..self.pos];

        match cmd {
            "quad" => Some(MathNode::Space(1.0)),
            "qquad" => Some(MathNode::Space(2.0)),
            "frac" | "dfrac" | "tfrac" => {
                let num_str = self.read_group_str();
                let den_str = self.read_group_str();
                Some(MathNode::Frac {
                    num: parse_math_nodes(&num_str, self.style.smaller()),
                    den: parse_math_nodes(&den_str, self.style.smaller()),
                })
            }
            "binom" => {
                let top_str = self.read_group_str();
                let bot_str = self.read_group_str();
                let row1 = vec![parse_math_nodes(&top_str, self.style.smaller())];
                let row2 = vec![parse_math_nodes(&bot_str, self.style.smaller())];
                Some(MathNode::Matrix {
                    left: DelimKind::Paren,
                    right: DelimKind::Paren,
                    rows: vec![row1, row2],
                })
            }
            "phantom" | "hphantom" | "vphantom" => {
                let arg = self.read_group_str();
                let em = (arg.len() as f64 * 0.45).max(0.5);
                Some(MathNode::Space(em))
            }
            "sqrt" => {
                self.skip_ws();
                let index = if self.pos < self.src.len() && self.src.as_bytes()[self.pos] == b'[' {
                    if let Some(close) = self.src[self.pos..].find(']') {
                        let idx_str = &self.src[self.pos + 1..self.pos + close];
                        self.pos += close + 1;
                        Some(parse_math_nodes(idx_str, MathStyle::ScriptScript))
                    } else {
                        None
                    }
                } else {
                    None
                };
                let rad_str = self.read_group_str();
                Some(MathNode::Sqrt {
                    index,
                    radicand: parse_math_nodes(&rad_str, self.style),
                })
            }
            "widehat" => {
                let base_str = self.read_group_str();
                Some(MathNode::Accent {
                    kind: AccentKind::WideHat,
                    base: parse_math_nodes(&base_str, self.style),
                })
            }
            "hat" => {
                let base_str = self.read_group_str();
                Some(MathNode::Accent {
                    kind: AccentKind::Hat,
                    base: parse_math_nodes(&base_str, self.style),
                })
            }
            "tilde" | "widetilde" => {
                let base_str = self.read_group_str();
                Some(MathNode::Accent {
                    kind: AccentKind::Tilde,
                    base: parse_math_nodes(&base_str, self.style),
                })
            }
            "overline" | "bar" => {
                let base_str = self.read_group_str();
                Some(MathNode::Accent {
                    kind: AccentKind::Overline,
                    base: parse_math_nodes(&base_str, self.style),
                })
            }
            "vec" | "overrightarrow" => {
                let base_str = self.read_group_str();
                Some(MathNode::Accent {
                    kind: AccentKind::VecArrow,
                    base: parse_math_nodes(&base_str, self.style),
                })
            }
            "mathbb" => {
                let arg = self.read_group_str();
                Some(MathNode::BlackboardBold(clean_tex_text(&arg)))
            }
            "mathbf" | "textbf" | "boldsymbol" => {
                let arg = self.read_group_str();
                Some(MathNode::TextRun {
                    text: clean_tex_text(&arg),
                    font: FontId::Bold,
                    class: SymbolClass::Ord,
                })
            }
            "mathrm" | "textrm" | "text" | "mbox" => {
                let arg = self.read_group_str();
                Some(MathNode::TextRun {
                    text: clean_tex_text(&arg),
                    font: FontId::Roman,
                    class: SymbolClass::Ord,
                })
            }
            "mathcal" | "mathscr" => {
                let arg = self.read_group_str();
                Some(MathNode::TextRun {
                    text: clean_tex_text(&arg),
                    font: FontId::BoldItalic,
                    class: SymbolClass::Ord,
                })
            }
            "mathfrak" => {
                let arg = self.read_group_str();
                Some(MathNode::TextRun {
                    text: clean_tex_text(&arg),
                    font: FontId::Bold,
                    class: SymbolClass::Ord,
                })
            }
            "operatorname" => {
                let arg = self.read_group_str();
                let cleaned = clean_tex_text(&arg);
                let class = if matches!(
                    cleaned.as_str(),
                    "lim" | "colim" | "varprojlim" | "varinjlim"
                ) {
                    SymbolClass::BigOp
                } else {
                    SymbolClass::Ord
                };
                Some(MathNode::TextRun {
                    text: cleaned,
                    font: FontId::Roman,
                    class,
                })
            }
            "varprojlim" => Some(MathNode::TextRun {
                text: "lim<--".to_string(),
                font: FontId::Roman,
                class: SymbolClass::BigOp,
            }),
            "varinjlim" => Some(MathNode::TextRun {
                text: "lim-->".to_string(),
                font: FontId::Roman,
                class: SymbolClass::BigOp,
            }),
            "lim" | "sup" | "inf" | "max" | "min" => Some(MathNode::TextRun {
                text: cmd.to_string(),
                font: FontId::Roman,
                class: SymbolClass::BigOp,
            }),
            "sin" | "cos" | "tan" | "log" | "ln" | "exp" | "ker" | "coker" | "dim" | "hom"
            | "Hom" | "Spec" | "Proj" | "Spa" | "Ext" | "Tor" | "Gal" | "Aut" | "End" | "det"
            | "deg" | "gcd" | "rk" | "im" => Some(MathNode::TextRun {
                text: cmd.to_string(),
                font: FontId::Roman,
                class: SymbolClass::Ord,
            }),
            "Vert" | "lVert" | "rVert" => Some(MathNode::TextRun {
                text: "||".to_string(),
                font: FontId::Roman,
                class: SymbolClass::Ord,
            }),
            "vert" | "lvert" | "rvert" => Some(MathNode::Glyph {
                byte: b'|',
                font: FontId::Roman,
                class: SymbolClass::Ord,
                width_em: None,
            }),
            "left" => {
                let left_delim = self.parse_delim_token();
                let inner = self.parse_list();
                if self.src[self.pos..].starts_with("\\right") {
                    self.pos += "\\right".len();
                }
                let right_delim = self.parse_delim_token();
                Some(MathNode::Delimited {
                    left: left_delim,
                    right: right_delim,
                    inner,
                })
            }
            "begin" => {
                let env = self.read_group_str();
                let end_tag = format!("\\end{{{}}}", env);
                let body_start = self.pos;
                let body_end = self.src[body_start..]
                    .find(&end_tag)
                    .map(|i| body_start + i)
                    .unwrap_or(self.src.len());
                let mut body = &self.src[body_start..body_end];
                self.pos = (body_end + end_tag.len()).min(self.src.len());

                // Strip optional column alignment spec on \begin{array}{ccc}
                if env == "array" {
                    let trimmed = body.trim_start();
                    if let Some((_, after_align)) = read_braced(trimmed) {
                        body = after_align;
                    }
                }

                let (left, right) = match env.as_str() {
                    "pmatrix" => (DelimKind::Paren, DelimKind::Paren),
                    "bmatrix" => (DelimKind::Bracket, DelimKind::Bracket),
                    "Bmatrix" => (DelimKind::Brace, DelimKind::Brace),
                    "vmatrix" => (DelimKind::Vert, DelimKind::Vert),
                    "Vmatrix" => (DelimKind::DoubleVert, DelimKind::DoubleVert),
                    "cases" | "dcases" | "rcases" => (DelimKind::Brace, DelimKind::None),
                    "aligned" | "gathered" | "split" => (DelimKind::None, DelimKind::None),
                    _ => (DelimKind::None, DelimKind::None),
                };

                let cell_style = if env == "dcases" || env == "aligned" {
                    MathStyle::Display
                } else {
                    MathStyle::Inline
                };

                let mut rows = Vec::new();
                for row_str in body.split("\\\\") {
                    let t = row_str.trim();
                    if t.is_empty() {
                        continue;
                    }
                    let cols: Vec<Vec<MathNode>> = t
                        .split('&')
                        .map(|cell| parse_math_nodes(cell.trim(), cell_style))
                        .collect();
                    rows.push(cols);
                }
                Some(MathNode::Matrix { left, right, rows })
            }
            _ => {
                if let Some(sym) = lookup_latex_symbol(cmd) {
                    Some(MathNode::Glyph {
                        byte: sym.byte,
                        font: sym.font,
                        class: sym.class,
                        width_em: Some(sym.width_em),
                    })
                } else {
                    Some(MathNode::TextRun {
                        text: cmd.to_string(),
                        font: FontId::Roman,
                        class: SymbolClass::Ord,
                    })
                }
            }
        }
    }

    fn parse_delim_token(&mut self) -> DelimKind {
        self.skip_ws();
        if self.pos >= self.src.len() {
            return DelimKind::None;
        }
        for (prefix, kind) in [
            ("\\langle", DelimKind::Angle),
            ("\\rangle", DelimKind::Angle),
            ("\\lVert", DelimKind::DoubleVert),
            ("\\rVert", DelimKind::DoubleVert),
            ("\\Vert", DelimKind::DoubleVert),
            ("\\|", DelimKind::DoubleVert),
            ("\\lvert", DelimKind::Vert),
            ("\\rvert", DelimKind::Vert),
            ("\\vert", DelimKind::Vert),
            ("\\lbrace", DelimKind::Brace),
            ("\\rbrace", DelimKind::Brace),
            ("\\{", DelimKind::Brace),
            ("\\}", DelimKind::Brace),
        ] {
            if self.src[self.pos..].starts_with(prefix) {
                self.pos += prefix.len();
                return kind;
            }
        }
        let ch = self.src.as_bytes()[self.pos];
        self.pos += 1;
        match ch {
            b'(' | b')' => DelimKind::Paren,
            b'[' | b']' => DelimKind::Bracket,
            b'|' => DelimKind::Vert,
            b'.' => DelimKind::None,
            _ => DelimKind::None,
        }
    }

    fn read_group_str(&mut self) -> String {
        self.skip_ws();
        if self.pos < self.src.len()
            && self.src.as_bytes()[self.pos] == b'{'
            && let Some((inner, after)) = read_braced(&self.src[self.pos..])
        {
            self.pos = self.src.len() - after.len();
            return inner;
        }
        if self.pos < self.src.len() {
            let ch = self.src[self.pos..].chars().next().unwrap();
            self.pos += ch.len_utf8();
            return ch.to_string();
        }
        String::new()
    }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len() && self.src.as_bytes()[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn eat_char(&mut self, expected: char) -> bool {
        if self.src[self.pos..].starts_with(expected) {
            self.pos += expected.len_utf8();
            true
        } else {
            false
        }
    }
}

/// Strips LaTeX formatting wrappers, unescapes special characters, and normalizes
/// common accents/dashes into plain text for headings, TOC entries, and labels.
pub fn clean_tex_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;

    while pos < s.len() {
        let rest = &s[pos..];

        if let Some((accent, len)) = match_tex_accent(rest) {
            out.push_str(accent);
            pos += len;
            continue;
        }
        if rest.starts_with("---") {
            out.push('—');
            pos += 3;
            continue;
        }
        if rest.starts_with("--") {
            out.push('–');
            pos += 2;
            continue;
        }
        if let Some(after) = rest.strip_prefix('\\') {
            if let Some(ch) = after.chars().next()
                && matches!(ch, '_' | '&' | '%' | '$' | '#' | '{' | '}')
            {
                out.push(ch);
                pos += 1 + ch.len_utf8();
                continue;
            }
            if let Some((replacement, consumed)) = unwrap_tex_command(after) {
                out.push_str(&replacement);
                pos += 1 + consumed;
                continue;
            }
            out.push('\\');
            pos += 1;
            continue;
        }
        if rest.starts_with('{') || rest.starts_with('}') {
            pos += 1;
            continue;
        }

        let ch = rest.chars().next().expect("non-empty slice");
        out.push(ch);
        pos += ch.len_utf8();
    }

    out
}

fn match_tex_accent(rest: &str) -> Option<(&'static str, usize)> {
    const ACCENTS: &[(&str, &str)] = &[
        ("\\acute{e}", "é"),
        ("\\'{e}", "é"),
        ("\\'e", "é"),
        ("\\`{e}", "è"),
        ("\\`e", "è"),
        ("\\\"{u}", "ü"),
        ("\\\"u", "ü"),
        ("\\\"{o}", "ö"),
        ("\\\"o", "ö"),
        ("\\\"{a}", "ä"),
        ("\\\"a", "ä"),
        ("\\c{c}", "ç"),
        ("\\~{a}", "ã"),
        ("\\~a", "ã"),
        ("\\~{o}", "õ"),
        ("\\~o", "õ"),
    ];
    ACCENTS
        .iter()
        .find(|(pat, _)| rest.starts_with(pat))
        .map(|(pat, rep)| (*rep, pat.len()))
}

fn unwrap_tex_command(after_slash: &str) -> Option<(String, usize)> {
    let cmd_len = after_slash
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(after_slash.len());
    if cmd_len == 0 {
        return None;
    }
    let cmd = &after_slash[..cmd_len];
    let tail = &after_slash[cmd_len..];

    match cmd {
        "textbackslash" => {
            if let Some((arg, after)) = read_braced(tail.trim_start())
                && arg.is_empty()
            {
                return Some(("\\".to_string(), after_slash.len() - after.len()));
            }
            let consumed = if tail.starts_with(' ') {
                cmd_len + 1
            } else {
                cmd_len
            };
            Some(("\\".to_string(), consumed))
        }
        "textasciitilde" => {
            if let Some((arg, after)) = read_braced(tail.trim_start())
                && arg.is_empty()
            {
                return Some(("~".to_string(), after_slash.len() - after.len()));
            }
            Some(("~".to_string(), cmd_len))
        }
        "textasciicircum" => {
            if let Some((arg, after)) = read_braced(tail.trim_start())
                && arg.is_empty()
            {
                return Some(("^".to_string(), after_slash.len() - after.len()));
            }
            Some(("^".to_string(), cmd_len))
        }
        "texttt" | "textbf" | "textit" | "emph" | "textrm" | "textsf" | "textsc" | "textmd"
        | "textnormal" | "textup" | "textsl" | "underline" | "text" | "mbox" | "code" | "url"
        | "mathrm" | "mathbf" | "mathit" | "mathsf" | "mathtt" => {
            let (arg, after) = read_braced(tail.trim_start())?;
            Some((clean_tex_text(&arg), after_slash.len() - after.len()))
        }
        "href" | "textcolor" | "texorpdfstring" => {
            let (_, mid) = read_braced(tail.trim_start())?;
            let (arg2, after) = read_braced(mid.trim_start())?;
            Some((clean_tex_text(&arg2), after_slash.len() - after.len()))
        }
        _ => None,
    }
}

/// Lays out a sequence of `MathNode`s horizontally with Knuth-style inter-atom operator spacing.
fn layout_node_seq(nodes: &[MathNode], base_size_pt: f64, style: MathStyle) -> MathBox {
    let size_pt = base_size_pt * style.scale();
    let mut result = MathBox {
        width: 0.0,
        ascent: size_pt * 0.72,
        descent: size_pt * 0.22,
        ops: Vec::new(),
    };

    let mut cursor_x = 0.0;
    let mut prev_class: Option<SymbolClass> = None;

    for node in nodes {
        let cur_class = node.class();
        if let Some(prev) = prev_class {
            let gap = inter_atom_space(prev, cur_class, size_pt, style);
            cursor_x += gap;
        }

        let child = layout_single_node(node, base_size_pt, style);
        let child_w = child.width;
        result.merge_at(child, cursor_x, 0.0);
        cursor_x += child_w;
        prev_class = Some(cur_class);
    }

    result.width = cursor_x;
    result
}

fn inter_atom_space(left: SymbolClass, right: SymbolClass, size_pt: f64, style: MathStyle) -> f64 {
    if matches!(style, MathStyle::Script | MathStyle::ScriptScript) {
        return size_pt * 0.04;
    }
    use SymbolClass::*;
    match (left, right) {
        (Rel, _) | (_, Rel) => size_pt * 0.26,
        (Bin, _) | (_, Bin) => size_pt * 0.20,
        (BigOp, _) | (_, BigOp) => size_pt * 0.16,
        _ => 0.0,
    }
}

fn layout_single_node(node: &MathNode, base_size_pt: f64, style: MathStyle) -> MathBox {
    let size_pt = base_size_pt * style.scale();
    match node {
        MathNode::Glyph {
            byte,
            font,
            class,
            width_em,
        } => {
            let draw_size = if *class == SymbolClass::BigOp && style == MathStyle::Display {
                size_pt * 1.38
            } else {
                size_pt
            };
            let w = width_em
                .map(|em| draw_size * em)
                .unwrap_or_else(|| char_width_pt(*byte, *font, draw_size));
            let y_off = if *class == SymbolClass::BigOp && style == MathStyle::Display {
                -draw_size * 0.12
            } else {
                0.0
            };
            MathBox {
                width: w,
                ascent: draw_size * 0.75,
                descent: draw_size * 0.24,
                ops: vec![MathDrawOp::RawBytes {
                    x: 0.0,
                    y: y_off,
                    font: *font,
                    size_pt: draw_size,
                    bytes: vec![*byte],
                }],
            }
        }
        MathNode::TextRun { text, font, .. } => {
            let bytes = encode_win_ansi(text);
            let w = str_width_pt(&bytes, *font, size_pt);
            MathBox {
                width: w,
                ascent: size_pt * 0.74,
                descent: size_pt * 0.22,
                ops: vec![MathDrawOp::RawBytes {
                    x: 0.0,
                    y: 0.0,
                    font: *font,
                    size_pt,
                    bytes,
                }],
            }
        }
        MathNode::BlackboardBold(text) => {
            let bytes = encode_win_ansi(text);
            let w = str_width_pt(&bytes, FontId::Bold, size_pt) + size_pt * 0.06;
            MathBox {
                width: w,
                ascent: size_pt * 0.75,
                descent: size_pt * 0.20,
                ops: vec![MathDrawOp::Blackboard {
                    x: 0.0,
                    y: 0.0,
                    size_pt,
                    text: text.clone(),
                }],
            }
        }
        MathNode::Space(em) => MathBox {
            width: size_pt * *em,
            ascent: 0.0,
            descent: 0.0,
            ops: Vec::new(),
        },
        MathNode::Group(inner) => layout_node_seq(inner, base_size_pt, style),
        MathNode::Frac { num, den } => {
            let child_style = style.smaller();
            let num_box = layout_node_seq(num, base_size_pt, child_style);
            let den_box = layout_node_seq(den, base_size_pt, child_style);

            let pad = size_pt * 0.18;
            let bar_w = num_box.width.max(den_box.width) + pad * 2.0;
            let axis_y = size_pt * 0.28;
            let num_y = axis_y + size_pt * 0.14 + num_box.descent;
            let den_y = axis_y - size_pt * 0.16 - den_box.ascent;

            let mut mbox = MathBox {
                width: bar_w,
                ascent: num_y + num_box.ascent,
                descent: (-den_y + den_box.descent).max(size_pt * 0.25),
                ops: vec![MathDrawOp::Line {
                    x1: 0.0,
                    y1: axis_y,
                    x2: bar_w,
                    y2: axis_y,
                    width: (size_pt * 0.055).max(0.45),
                }],
            };

            let num_x = (bar_w - num_box.width) * 0.5;
            let den_x = (bar_w - den_box.width) * 0.5;
            mbox.merge_at(num_box, num_x, num_y);
            mbox.merge_at(den_box, den_x, den_y);
            mbox
        }
        MathNode::Sqrt { index, radicand } => {
            let rad_box = layout_node_seq(radicand, base_size_pt, style);
            let hook_w = size_pt * 0.52;
            let top_y = rad_box.ascent + size_pt * 0.16;
            let bot_y = -rad_box.descent * 0.6;
            let mid_y = bot_y + (top_y - bot_y) * 0.36;
            let total_w = hook_w + rad_box.width + size_pt * 0.12;

            let mut mbox = MathBox {
                width: total_w,
                ascent: top_y + size_pt * 0.08,
                descent: rad_box.descent + size_pt * 0.08,
                ops: vec![MathDrawOp::Polyline {
                    points: vec![
                        (0.0, mid_y),
                        (hook_w * 0.25, mid_y + size_pt * 0.08),
                        (hook_w * 0.55, bot_y),
                        (hook_w, top_y),
                        (total_w, top_y),
                    ],
                    width: (size_pt * 0.055).max(0.45),
                }],
            };

            if let Some(idx_nodes) = index {
                let idx_box = layout_node_seq(idx_nodes, base_size_pt, MathStyle::ScriptScript);
                mbox.merge_at(idx_box, 0.0, mid_y + size_pt * 0.18);
            }

            mbox.merge_at(rad_box, hook_w + size_pt * 0.05, 0.0);
            mbox
        }
        MathNode::Accent { kind, base } => {
            let mut mbox = layout_node_seq(base, base_size_pt, style);
            let w = mbox.width.max(size_pt * 0.35);
            let top = mbox.ascent + size_pt * 0.08;
            let stroke = (size_pt * 0.05).max(0.42);

            match kind {
                AccentKind::Hat | AccentKind::WideHat => {
                    let peak = top + size_pt * 0.18;
                    mbox.ops.push(MathDrawOp::Polyline {
                        points: vec![(w * 0.08, top), (w * 0.50, peak), (w * 0.92, top)],
                        width: stroke,
                    });
                    mbox.ascent = peak + size_pt * 0.04;
                }
                AccentKind::Overline => {
                    let bar_y = top + size_pt * 0.06;
                    mbox.ops.push(MathDrawOp::Line {
                        x1: 0.0,
                        y1: bar_y,
                        x2: w,
                        y2: bar_y,
                        width: stroke,
                    });
                    mbox.ascent = bar_y + size_pt * 0.04;
                }
                AccentKind::Tilde => {
                    let wave_y = top + size_pt * 0.10;
                    mbox.ops.push(MathDrawOp::Polyline {
                        points: vec![
                            (w * 0.08, wave_y - size_pt * 0.05),
                            (w * 0.35, wave_y + size_pt * 0.06),
                            (w * 0.65, wave_y - size_pt * 0.06),
                            (w * 0.92, wave_y + size_pt * 0.05),
                        ],
                        width: stroke,
                    });
                    mbox.ascent = wave_y + size_pt * 0.08;
                }
                AccentKind::VecArrow => {
                    let arr_y = top + size_pt * 0.10;
                    mbox.ops.push(MathDrawOp::Line {
                        x1: 0.0,
                        y1: arr_y,
                        x2: w,
                        y2: arr_y,
                        width: stroke,
                    });
                    mbox.ops.push(MathDrawOp::Polyline {
                        points: vec![
                            (w - size_pt * 0.16, arr_y + size_pt * 0.09),
                            (w, arr_y),
                            (w - size_pt * 0.16, arr_y - size_pt * 0.09),
                        ],
                        width: stroke,
                    });
                    mbox.ascent = arr_y + size_pt * 0.10;
                }
            }
            mbox
        }
        MathNode::Script {
            base,
            sub,
            sup,
            limits_above_below,
        } => {
            let base_box = layout_single_node(base, base_size_pt, style);
            let script_style = style.smaller();
            let sub_box = sub
                .as_ref()
                .map(|s| layout_node_seq(s, base_size_pt, script_style));
            let sup_box = sup
                .as_ref()
                .map(|s| layout_node_seq(s, base_size_pt, script_style));

            if *limits_above_below {
                let max_w = base_box
                    .width
                    .max(sub_box.as_ref().map_or(0.0, |b| b.width))
                    .max(sup_box.as_ref().map_or(0.0, |b| b.width));
                let mut mbox = MathBox {
                    width: max_w,
                    ascent: base_box.ascent,
                    descent: base_box.descent,
                    ops: Vec::new(),
                };
                let base_x = (max_w - base_box.width) * 0.5;
                let base_asc = base_box.ascent;
                let base_desc = base_box.descent;
                mbox.merge_at(base_box, base_x, 0.0);

                if let Some(sp) = sup_box {
                    let sp_x = (max_w - sp.width) * 0.5;
                    let sp_y = base_asc + sp.descent + size_pt * 0.10;
                    mbox.merge_at(sp, sp_x, sp_y);
                }
                if let Some(sb) = sub_box {
                    let sb_x = (max_w - sb.width) * 0.5;
                    let sb_y = -(base_desc + sb.ascent + size_pt * 0.10);
                    mbox.merge_at(sb, sb_x, sb_y);
                }
                mbox
            } else {
                let base_w = base_box.width;
                let mut mbox = base_box;
                let sup_y = (mbox.ascent * 0.58).max(size_pt * 0.38);
                let sub_y = -(mbox.descent * 0.65).max(size_pt * 0.22);

                let mut script_w = 0.0f64;
                if let Some(sp) = sup_box {
                    script_w = script_w.max(sp.width);
                    mbox.merge_at(sp, base_w + size_pt * 0.04, sup_y);
                }
                if let Some(sb) = sub_box {
                    script_w = script_w.max(sb.width);
                    mbox.merge_at(sb, base_w + size_pt * 0.03, sub_y);
                }
                mbox.width = base_w + script_w + size_pt * 0.06;
                mbox
            }
        }
        MathNode::Delimited { left, right, inner } => {
            let inner_box = layout_node_seq(inner, base_size_pt, style);
            wrap_with_delimiters(inner_box, *left, *right, size_pt)
        }
        MathNode::Matrix { left, right, rows } => {
            let num_cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
            let mut col_widths = vec![0.0f64; num_cols];
            let mut cell_boxes: Vec<Vec<MathBox>> = Vec::with_capacity(rows.len());

            for row in rows {
                let mut r_boxes = Vec::with_capacity(row.len());
                for (c_idx, cell) in row.iter().enumerate() {
                    let cb = layout_node_seq(cell, base_size_pt, MathStyle::Inline);
                    col_widths[c_idx] = col_widths[c_idx].max(cb.width);
                    r_boxes.push(cb);
                }
                cell_boxes.push(r_boxes);
            }

            let col_gap = size_pt * 0.80;
            let row_gap = size_pt * 1.35;
            let total_h = (rows.len() as f64) * row_gap;
            let top_baseline = total_h * 0.5 - size_pt * 0.35;

            let mut grid_box = MathBox {
                width: col_widths.iter().sum::<f64>()
                    + col_gap * (num_cols.saturating_sub(1) as f64),
                ascent: top_baseline + size_pt * 0.80,
                descent: (total_h - top_baseline).max(size_pt * 0.35),
                ops: Vec::new(),
            };

            for (r_idx, r_boxes) in cell_boxes.into_iter().enumerate() {
                let row_y = top_baseline - (r_idx as f64) * row_gap;
                let mut col_x = 0.0;
                for (c_idx, cb) in r_boxes.into_iter().enumerate() {
                    let cw = col_widths[c_idx];
                    let cx = col_x + (cw - cb.width) * 0.5;
                    grid_box.merge_at(cb, cx, row_y);
                    col_x += cw + col_gap;
                }
            }

            wrap_with_delimiters(grid_box, *left, *right, size_pt)
        }
    }
}

fn wrap_with_delimiters(
    inner: MathBox,
    left: DelimKind,
    right: DelimKind,
    size_pt: f64,
) -> MathBox {
    let delim_w = size_pt * 0.38;
    let top = inner.ascent + size_pt * 0.08;
    let bot = -inner.descent - size_pt * 0.08;
    let stroke = (size_pt * 0.055).max(0.48);

    let mut out = MathBox {
        width: 0.0,
        ascent: top,
        descent: -bot,
        ops: Vec::new(),
    };

    let mut cur_x = 0.0;
    if left != DelimKind::None {
        draw_vector_delim(&mut out.ops, left, true, cur_x, bot, top, delim_w, stroke);
        cur_x += delim_w + size_pt * 0.08;
    }

    let inner_w = inner.width;
    out.merge_at(inner, cur_x, 0.0);
    cur_x += inner_w;

    if right != DelimKind::None {
        cur_x += size_pt * 0.08;
        draw_vector_delim(&mut out.ops, right, false, cur_x, bot, top, delim_w, stroke);
        cur_x += delim_w;
    }

    out.width = cur_x;
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_vector_delim(
    ops: &mut Vec<MathDrawOp>,
    kind: DelimKind,
    is_left: bool,
    x: f64,
    bot: f64,
    top: f64,
    w: f64,
    stroke: f64,
) {
    let mid = (top + bot) * 0.5;
    let (outer, inner) = if is_left {
        (x + w * 0.15, x + w * 0.85)
    } else {
        (x + w * 0.85, x + w * 0.15)
    };
    match kind {
        DelimKind::Bracket => {
            ops.push(MathDrawOp::Polyline {
                points: vec![(inner, top), (outer, top), (outer, bot), (inner, bot)],
                width: stroke,
            });
        }
        DelimKind::Paren => {
            ops.push(MathDrawOp::Polyline {
                points: vec![
                    (inner, top),
                    (outer, top - (top - bot) * 0.22),
                    (outer, bot + (top - bot) * 0.22),
                    (inner, bot),
                ],
                width: stroke,
            });
        }
        DelimKind::Brace => {
            let tip = if is_left { x } else { x + w };
            let spine = (outer + inner) * 0.5;
            ops.push(MathDrawOp::Polyline {
                points: vec![
                    (inner, top),
                    (spine, top),
                    (spine, mid + (top - bot) * 0.08),
                    (tip, mid),
                    (spine, mid - (top - bot) * 0.08),
                    (spine, bot),
                    (inner, bot),
                ],
                width: stroke,
            });
        }
        DelimKind::Vert => {
            let cx = x + w * 0.5;
            ops.push(MathDrawOp::Line {
                x1: cx,
                y1: bot,
                x2: cx,
                y2: top,
                width: stroke,
            });
        }
        DelimKind::DoubleVert => {
            let c1 = x + w * 0.32;
            let c2 = x + w * 0.68;
            ops.push(MathDrawOp::Line {
                x1: c1,
                y1: bot,
                x2: c1,
                y2: top,
                width: stroke,
            });
            ops.push(MathDrawOp::Line {
                x1: c2,
                y1: bot,
                x2: c2,
                y2: top,
                width: stroke,
            });
        }
        DelimKind::Angle => {
            let tip = if is_left { x + w * 0.1 } else { x + w * 0.9 };
            ops.push(MathDrawOp::Polyline {
                points: vec![(inner, top), (tip, mid), (inner, bot)],
                width: stroke,
            });
        }
        DelimKind::None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::clean_tex_text;

    #[test]
    fn cleans_tex_wrappers_and_escapes_for_toc_and_headings() {
        assert_eq!(
            clean_tex_text("Constants (\\texttt{let})"),
            "Constants (let)"
        );
        assert_eq!(clean_tex_text("SCALE\\_FACTOR"), "SCALE_FACTOR");
        assert_eq!(
            clean_tex_text("\\textbf{\\texttt{SCALE\\_FACTOR}}"),
            "SCALE_FACTOR"
        );
        assert_eq!(
            clean_tex_text("A \\& B \\% C \\$ D \\# E \\{x\\} \\textbackslash{}y"),
            "A & B % C $ D # E {x} \\y"
        );
        assert_eq!(
            clean_tex_text("\\'{e} \\c{c} \\~a --- -- {grouped}"),
            "é ç ã — – grouped"
        );
        assert_eq!(
            clean_tex_text("\\href{https://example.com}{Docs \\texttt{v2}}"),
            "Docs v2"
        );
    }
}
