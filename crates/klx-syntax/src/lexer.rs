use crate::diag::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// Piece of an interpolated string: literal text, or the source of a `${...}` expression
/// together with its absolute byte offset in the file (for diagnostics).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StrPart {
    Lit(String),
    Code { src: String, offset: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // Keywords
    Import,
    As,
    Prelude,
    Sources,
    Paper,
    Extract,
    Anthology,
    Exam,
    Slides,
    For,
    In,
    If,
    Else,
    True,
    False,

    // Identifiers & Literals
    Ident(String),
    AtIdent(String),     // @var or @formal
    StringLit(String),
    IntLit(i64),
    RawTex(String),      // ```tex ... ```
    /// String literal containing `${expr}` interpolations.
    InterpString(Vec<StrPart>),
    ProviderUri {
        scheme: String,
        reference: String,
    },

    // Punctuation & Operators
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Semi,
    Colon,
    Comma,
    Dot,
    DotDot,
    DotDotEq,
    Assign,
    EqEq,
    BangEq,
    Bang,
    Lt,
    Gt,
    Plus,
    Minus,
    PipePipe,
    AmpAmp,
    Question,

    Eof,
}

pub struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    file: String,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str, file: impl Into<String>) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            file: file.into(),
        }
    }

    pub fn tokenize(mut self) -> Result<Vec<Token>, Diagnostic> {
        let mut tokens = Vec::new();
        loop {
            self.skip_whitespace_and_comments()?;
            if self.pos >= self.bytes.len() {
                tokens.push(Token {
                    kind: TokenKind::Eof,
                    span: Span::new(self.pos, self.pos),
                });
                break;
            }

            let start = self.pos;
            let b = self.bytes[self.pos];

            // Check raw tex block ```tex ... ```
            if self.src[self.pos..].starts_with("```") {
                tokens.push(self.lex_raw_tex_block()?);
                continue;
            }

            match b {
                b'{' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::LBrace, span: Span::new(start, self.pos) });
                }
                b'}' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::RBrace, span: Span::new(start, self.pos) });
                }
                b'[' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::LBracket, span: Span::new(start, self.pos) });
                }
                b']' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::RBracket, span: Span::new(start, self.pos) });
                }
                b'(' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::LParen, span: Span::new(start, self.pos) });
                }
                b')' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::RParen, span: Span::new(start, self.pos) });
                }
                b';' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::Semi, span: Span::new(start, self.pos) });
                }
                b':' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::Colon, span: Span::new(start, self.pos) });
                }
                b',' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::Comma, span: Span::new(start, self.pos) });
                }
                b'+' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::Plus, span: Span::new(start, self.pos) });
                }
                b'-' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::Minus, span: Span::new(start, self.pos) });
                }
                b'<' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::Lt, span: Span::new(start, self.pos) });
                }
                b'>' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::Gt, span: Span::new(start, self.pos) });
                }
                b'.' => {
                    if self.src[self.pos..].starts_with("..=") {
                        self.pos += 3;
                        tokens.push(Token { kind: TokenKind::DotDotEq, span: Span::new(start, self.pos) });
                    } else if self.src[self.pos..].starts_with("..") {
                        self.pos += 2;
                        tokens.push(Token { kind: TokenKind::DotDot, span: Span::new(start, self.pos) });
                    } else {
                        self.pos += 1;
                        tokens.push(Token { kind: TokenKind::Dot, span: Span::new(start, self.pos) });
                    }
                }
                b'=' => {
                    if self.peek_at(1) == Some(b'=') {
                        self.pos += 2;
                        tokens.push(Token { kind: TokenKind::EqEq, span: Span::new(start, self.pos) });
                    } else {
                        self.pos += 1;
                        tokens.push(Token { kind: TokenKind::Assign, span: Span::new(start, self.pos) });
                    }
                }
                b'!' => {
                    if self.peek_at(1) == Some(b'=') {
                        self.pos += 2;
                        tokens.push(Token { kind: TokenKind::BangEq, span: Span::new(start, self.pos) });
                    } else {
                        self.pos += 1;
                        tokens.push(Token { kind: TokenKind::Bang, span: Span::new(start, self.pos) });
                    }
                }
                b'?' => {
                    self.pos += 1;
                    tokens.push(Token { kind: TokenKind::Question, span: Span::new(start, self.pos) });
                }
                b'|' if self.peek_at(1) == Some(b'|') => {
                    self.pos += 2;
                    tokens.push(Token { kind: TokenKind::PipePipe, span: Span::new(start, self.pos) });
                }
                b'&' if self.peek_at(1) == Some(b'&') => {
                    self.pos += 2;
                    tokens.push(Token { kind: TokenKind::AmpAmp, span: Span::new(start, self.pos) });
                }
                b'"' => {
                    tokens.push(self.lex_string()?);
                }
                b'@' => {
                    self.pos += 1;
                    let ident = self.read_ident();
                    if ident.is_empty() {
                        return Err(Diagnostic::error(
                            "E0001",
                            &self.file,
                            Span::new(start, self.pos),
                            "expected identifier after '@'",
                        ));
                    }
                    tokens.push(Token {
                        kind: TokenKind::AtIdent(ident),
                        span: Span::new(start, self.pos),
                    });
                }
                b'0'..=b'9' => {
                    tokens.push(self.lex_number()?);
                }
                _ if is_ident_start(b) => {
                    tokens.push(self.lex_ident_or_provider());
                }
                _ => {
                    return Err(Diagnostic::error(
                        "E0002",
                        &self.file,
                        Span::new(start, start + 1),
                        format!("unexpected character '{}'", self.src[start..].chars().next().unwrap_or('?')),
                    ));
                }
            }
        }
        Ok(tokens)
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    fn skip_whitespace_and_comments(&mut self) -> Result<(), Diagnostic> {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else if (b == b'/' && self.peek_at(1) == Some(b'/')) || b == b'#' || b == b'%' {
                // Single-line comment: `// ...`, `# ...`, or `% ...`
                self.pos += if b == b'/' { 2 } else { 1 };
                while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                    self.pos += 1;
                }
            } else if b == b'/' && self.peek_at(1) == Some(b'*') {
                // Nested block comment: `/* ... /* nested */ ... */`
                let start = self.pos;
                self.pos += 2;
                let mut depth = 1usize;
                while self.pos + 1 < self.bytes.len() && depth > 0 {
                    if self.bytes[self.pos] == b'/' && self.bytes[self.pos + 1] == b'*' {
                        depth += 1;
                        self.pos += 2;
                    } else if self.bytes[self.pos] == b'*' && self.bytes[self.pos + 1] == b'/' {
                        depth -= 1;
                        self.pos += 2;
                    } else {
                        self.pos += 1;
                    }
                }
                if depth > 0 {
                    return Err(Diagnostic::error(
                        "E0003",
                        &self.file,
                        Span::new(start, self.bytes.len()),
                        "unterminated block comment `/* ... */`",
                    )
                    .with_label("block comment opened here is never closed")
                    .with_hint("add a matching closing `*/`"));
                }
            } else if self.src[self.pos..].starts_with("<!--") {
                // HTML/Markdown style block comment `<!-- ... -->`
                let start = self.pos;
                self.pos += 4;
                if let Some(rel_end) = self.src[self.pos..].find("-->") {
                    self.pos += rel_end + 3;
                } else {
                    return Err(Diagnostic::error(
                        "E0003",
                        &self.file,
                        Span::new(start, self.bytes.len()),
                        "unterminated block comment `<!-- ... -->`",
                    )
                    .with_hint("close the block comment with `-->`"));
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    fn lex_raw_tex_block(&mut self) -> Result<Token, Diagnostic> {
        let start = self.pos;
        self.pos += 3; // skip ```
        // optional language tag e.g. `tex`
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_alphabetic() {
            self.pos += 1;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'\r' {
            self.pos += 1;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'\n' {
            self.pos += 1;
        }
        let content_start = self.pos;
        if let Some(rel_end) = self.src[content_start..].find("```") {
            let content = self.src[content_start..content_start + rel_end].trim().to_string();
            self.pos = content_start + rel_end + 3;
            Ok(Token {
                kind: TokenKind::RawTex(content),
                span: Span::new(start, self.pos),
            })
        } else {
            Err(Diagnostic::error(
                "E0004",
                &self.file,
                Span::new(start, self.bytes.len()),
                "unterminated ```tex raw block",
            ))
        }
    }

    fn lex_string(&mut self) -> Result<Token, Diagnostic> {
        let start = self.pos;
        self.pos += 1; // skip opening "
        let mut s = String::new();
        let mut parts: Vec<StrPart> = Vec::new();
        while self.pos < self.bytes.len() {
            let ch = self.src[self.pos..].chars().next().unwrap();
            self.pos += ch.len_utf8();
            if ch == '"' {
                let kind = if parts.is_empty() {
                    TokenKind::StringLit(s)
                } else {
                    if !s.is_empty() {
                        parts.push(StrPart::Lit(s));
                    }
                    TokenKind::InterpString(parts)
                };
                return Ok(Token {
                    kind,
                    span: Span::new(start, self.pos),
                });
            } else if ch == '$' && self.peek_at(0) == Some(b'{') {
                // `${expr}`: capture the expression source up to the matching `}`.
                let open = self.pos - 1;
                self.pos += 1;
                let code_start = self.pos;
                let mut depth = 1usize;
                let mut in_str = false;
                while self.pos < self.bytes.len() {
                    let b = self.bytes[self.pos];
                    match b {
                        b'\\' if in_str => self.pos += 1,
                        b'"' => in_str = !in_str,
                        b'{' if !in_str => depth += 1,
                        b'}' if !in_str => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        b'\n' if !in_str => break,
                        _ => {}
                    }
                    self.pos += 1;
                }
                if depth != 0 || self.pos >= self.bytes.len() {
                    return Err(Diagnostic::error(
                        "E0006",
                        &self.file,
                        Span::new(open, self.pos.min(self.bytes.len())),
                        "unterminated `${...}` interpolation in string literal",
                    )
                    .with_hint("close the interpolation with `}` (write `\\${` for a literal `${`)"));
                }
                if !s.is_empty() {
                    parts.push(StrPart::Lit(std::mem::take(&mut s)));
                }
                parts.push(StrPart::Code {
                    src: self.src[code_start..self.pos].to_string(),
                    offset: code_start,
                });
                self.pos += 1; // closing `}`
            } else if ch == '\\' {
                if self.pos >= self.bytes.len() {
                    break;
                }
                let esc = self.src[self.pos..].chars().next().unwrap();
                self.pos += esc.len_utf8();
                match esc {
                    'n' => s.push('\n'),
                    'r' => s.push('\r'),
                    't' => s.push('\t'),
                    '\\' => s.push('\\'),
                    '"' => s.push('"'),
                    // `\${` is a literal `${` (no interpolation); a lone `\$` stays `\$` for TeX.
                    '$' if self.peek_at(0) == Some(b'{') => {
                        s.push_str("${");
                        self.pos += 1;
                    }
                    other => {
                        s.push('\\');
                        s.push(other);
                    }
                }
            } else {
                s.push(ch);
            }
        }
        Err(Diagnostic::error(
            "E0005",
            &self.file,
            Span::new(start, self.pos),
            "unterminated string literal",
        ))
    }

    fn lex_number(&mut self) -> Result<Token, Diagnostic> {
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let slice = &self.src[start..self.pos];
        let val = slice.parse::<i64>().map_err(|_| {
            Diagnostic::error(
                "E0006",
                &self.file,
                Span::new(start, self.pos),
                format!("invalid integer literal '{}'", slice),
            )
        })?;
        Ok(Token {
            kind: TokenKind::IntLit(val),
            span: Span::new(start, self.pos),
        })
    }

    fn read_ident(&mut self) -> String {
        let start = self.pos;
        while self.pos < self.bytes.len() && is_ident_continue(self.bytes[self.pos]) {
            self.pos += 1;
        }
        self.src[start..self.pos].to_string()
    }

    fn lex_ident_or_provider(&mut self) -> Token {
        let start = self.pos;
        let ident = self.read_ident();

        // Check if this is a scientific provider URI: (arxiv|doi|isbn|hal|oeis):<uri_token>
        if matches!(ident.as_str(), "arxiv" | "doi" | "isbn" | "hal" | "oeis")
            && self.pos < self.bytes.len()
            && self.bytes[self.pos] == b':'
            && self.peek_at(1).is_some_and(|b| !b.is_ascii_whitespace())
        {
            self.pos += 1; // consume ':'
            let ref_start = self.pos;
            while self.pos < self.bytes.len() && is_uri_token_char(self.bytes[self.pos]) {
                self.pos += 1;
            }
            let reference = self.src[ref_start..self.pos].to_string();
            return Token {
                kind: TokenKind::ProviderUri {
                    scheme: ident,
                    reference,
                },
                span: Span::new(start, self.pos),
            };
        }

        let kind = match ident.as_str() {
            "import" => TokenKind::Import,
            "as" => TokenKind::As,
            "prelude" => TokenKind::Prelude,
            "sources" => TokenKind::Sources,
            "paper" => TokenKind::Paper,
            "extract" => TokenKind::Extract,
            "anthology" => TokenKind::Anthology,
            "exam" => TokenKind::Exam,
            "slides" => TokenKind::Slides,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            _ => TokenKind::Ident(ident),
        };
        Token {
            kind,
            span: Span::new(start, self.pos),
        }
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn is_uri_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'/' | b'-' | b'_' | b'(' | b')' | b':')
}
