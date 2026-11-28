/// Standard 14 PostScript Type1 fonts embedded in every PDF viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontId {
    Roman,      // /F1 -> Times-Roman
    Bold,       // /F2 -> Times-Bold
    Italic,     // /F3 -> Times-Italic
    BoldItalic, // /F4 -> Times-BoldItalic
    Mono,       // /F5 -> Courier
    Symbol,     // /F6 -> Symbol (Greek, math operators, arrows, quantifiers)
}

impl FontId {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Roman => "F1",
            Self::Bold => "F2",
            Self::Italic => "F3",
            Self::BoldItalic => "F4",
            Self::Mono => "F5",
            Self::Symbol => "F6",
        }
    }

    pub fn base_font(self) -> &'static str {
        match self {
            Self::Roman => "Times-Roman",
            Self::Bold => "Times-Bold",
            Self::Italic => "Times-Italic",
            Self::BoldItalic => "Times-BoldItalic",
            Self::Mono => "Courier",
            Self::Symbol => "Symbol",
        }
    }
}

/// Estimates character advance width in points for accurate line breaking and math box layout.
pub fn char_width_pt(ch: u8, font: FontId, size_pt: f64) -> f64 {
    if font == FontId::Mono {
        return size_pt * 0.60;
    }
    let unit = match ch {
        b' ' => 0.25,
        b'i' | b'l' | b'I' | b'.' | b',' | b':' | b';' | b'!' | b'\'' | b'|' => 0.28,
        b'j' | b'f' | b't' | b'r' | b'(' | b')' | b'[' | b']' | b'{' | b'}' => 0.34,
        b'm' | b'w' => 0.78,
        b'M' | b'W' => 0.88,
        b'A'..=b'Z' => 0.67,
        b'0'..=b'9' => 0.50,
        b'+' | b'-' | b'=' | b'<' | b'>' => 0.58,
        _ => 0.48,
    };
    let bold_factor = match font {
        FontId::Bold | FontId::BoldItalic => 1.05,
        _ => 1.0,
    };
    size_pt * unit * bold_factor
}

pub fn str_width_pt(text: &[u8], font: FontId, size_pt: f64) -> f64 {
    text.iter().map(|&b| char_width_pt(b, font, size_pt)).sum()
}

/// Maps a LaTeX math command (e.g. `\alpha`, `\in`, `\cong`, `\sum`, `\forall`)
/// to its PostScript `Symbol` font single-byte character code and semantic kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolClass {
    Ord,    // Ordinary symbol (Greek letters, \infty, \partial, \emptyset)
    Bin,    // Binary operator (+, -, \times, \cdot, \cup, \cap, \pm)
    Rel,    // Relation (=, \in, \subset, \subseteq, \cong, \approx, \le, \ge, \to, \Rightarrow)
    BigOp,  // Large operator with limits (\sum, \prod, \int)
}

pub struct SymbolGlyph {
    pub byte: u8,
    pub font: FontId,
    pub class: SymbolClass,
    pub width_em: f64,
}

pub fn lookup_latex_symbol(cmd: &str) -> Option<SymbolGlyph> {
    use FontId::Symbol;
    use SymbolClass::*;
    let (byte, class, width_em) = match cmd {
        // Lowercase Greek (Symbol font encoding)
        "alpha" => (b'a', Ord, 0.63),
        "beta" => (b'b', Ord, 0.55),
        "gamma" => (b'g', Ord, 0.45),
        "delta" => (b'd', Ord, 0.50),
        "epsilon" | "varepsilon" => (b'e', Ord, 0.44),
        "zeta" => (b'z', Ord, 0.50),
        "eta" => (b'h', Ord, 0.60),
        "theta" | "vartheta" => (b'q', Ord, 0.52),
        "iota" => (b'i', Ord, 0.33),
        "kappa" => (b'k', Ord, 0.55),
        "lambda" => (b'l', Ord, 0.55),
        "mu" => (b'm', Ord, 0.58),
        "nu" => (b'n', Ord, 0.52),
        "xi" => (b'x', Ord, 0.50),
        "pi" | "varpi" => (b'p', Ord, 0.55),
        "rho" | "varrho" => (b'r', Ord, 0.55),
        "sigma" | "varsigma" => (b's', Ord, 0.60),
        "tau" => (b't', Ord, 0.44),
        "upsilon" => (b'u', Ord, 0.58),
        "phi" | "varphi" => (b'f', Ord, 0.55),
        "chi" => (b'c', Ord, 0.55),
        "psi" => (b'y', Ord, 0.68),
        "omega" => (b'w', Ord, 0.68),

        // Uppercase Greek
        "Gamma" => (b'G', Ord, 0.60),
        "Delta" => (b'D', Ord, 0.61),
        "Theta" => (b'Q', Ord, 0.74),
        "Lambda" => (b'L', Ord, 0.68),
        "Xi" => (b'X', Ord, 0.65),
        "Pi" => (b'P', Ord, 0.76),
        "Sigma" => (b'S', Ord, 0.59),
        "Upsilon" => (0xA1, Ord, 0.62),
        "Phi" => (b'F', Ord, 0.76),
        "Psi" => (b'Y', Ord, 0.79),
        "Omega" => (b'W', Ord, 0.76),

        // Quantifiers & Special Symbols
        "forall" => (0x22, Ord, 0.71),
        "exists" => (0x24, Ord, 0.55),
        "infty" => (0xA5, Ord, 0.71),
        "partial" => (0xB6, Ord, 0.50),
        "nabla" => (0xD1, Ord, 0.71),
        "emptyset" | "varnothing" => (0xC6, Ord, 0.76),
        "aleph" => (0xC0, Ord, 0.68),
        "neg" | "lnot" => (0xD8, Ord, 0.71),
        "circ" => (0xB0, Bin, 0.40),
        "bullet" => (0xB7, Bin, 0.46),
        "dots" | "ldots" | "cdots" => (0xBC, Ord, 1.00),

        // Binary Operators
        "pm" => (0xB1, Bin, 0.55),
        "times" => (0xB4, Bin, 0.55),
        "div" => (0xB8, Bin, 0.55),
        "cdot" => (0xD7, Bin, 0.30),
        "ast" => (b'*', Bin, 0.50),
        "cup" => (0xC8, Bin, 0.76),
        "cap" => (0xC7, Bin, 0.76),
        "oplus" => (0xC5, Bin, 0.76),
        "otimes" => (0xC4, Bin, 0.76),
        "wedge" | "land" => (0xD9, Bin, 0.60),
        "vee" | "lor" => (0xDA, Bin, 0.60),

        // Relations & Arrows
        "le" | "leq" => (0xA3, Rel, 0.55),
        "ge" | "geq" => (0xB3, Rel, 0.55),
        "ne" | "neq" => (0xB9, Rel, 0.55),
        "equiv" => (0xBA, Rel, 0.55),
        "approx" => (0xBB, Rel, 0.55),
        "cong" => (0x40, Rel, 0.55),
        "sim" => (b'~', Rel, 0.55),
        "propto" => (0xB5, Rel, 0.71),
        "in" => (0xCE, Rel, 0.71),
        "notin" => (0xCF, Rel, 0.71),
        "subset" => (0xCC, Rel, 0.71),
        "subseteq" => (0xCD, Rel, 0.71),
        "supset" => (0xC9, Rel, 0.71),
        "supseteq" => (0xCA, Rel, 0.71),
        "perp" => (0x5E, Rel, 0.65),
        "mid" => (b'|', Rel, 0.30),
        "langle" => (0xE1, Ord, 0.38),
        "rangle" => (0xF1, Ord, 0.38),
        "to" | "rightarrow" => (0xAE, Rel, 0.98),
        "leftarrow" => (0xAC, Rel, 0.98),
        "leftrightarrow" => (0xAB, Rel, 0.98),
        "Rightarrow" | "implies" => (0xDE, Rel, 0.98),
        "Leftarrow" => (0xDC, Rel, 0.98),
        "Leftrightarrow" | "iff" => (0xDB, Rel, 0.98),
        "mapsto" => (0xAE, Rel, 0.98),

        // Large Operators
        "sum" => (0xE5, BigOp, 0.85),
        "prod" => (0xD5, BigOp, 0.90),
        "int" => (0xF2, BigOp, 0.45),
        "bigcup" => (0xC8, BigOp, 0.90),
        "bigcap" => (0xC7, BigOp, 0.90),

        _ => return None,
    };

    Some(SymbolGlyph {
        byte,
        font: Symbol,
        class,
        width_em,
    })
}

/// Converts a UTF-8 string into WinAnsi (Windows-1252 / Latin-1) bytes for Type1 PDF fonts.
pub fn encode_win_ansi(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let b = match ch {
            '\u{0020}'..='\u{007E}' => ch as u8,
            '\u{00A0}'..='\u{00FF}' => ch as u8,
            '—' => 0x97, // em-dash
            '–' => 0x96, // en-dash
            '’' | '‘' => b'\'',
            '“' | '”' => b'"',
            '•' => 0x95, // bullet
            '…' => 0x85, // ellipsis
            '✓' => b'v',
            _ => b'?',
        };
        out.push(b);
    }
    out
}
