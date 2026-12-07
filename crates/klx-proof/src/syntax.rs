//! Lexer and parser for `.kxp` proof files.
//!
//! Declarations and proof steps use braces, commas, and semicolons.

use alloc::{boxed::Box, format, string::String, vec::Vec};

use crate::ElabError;

/// Byte range in the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    fn to(self, other: Span) -> Span {
        Span {
            start: self.start,
            end: other.end,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icit {
    Explicit,
    Implicit,
    /// `instance x: C(A)`: inferred by instance search.
    Instance,
}

impl Icit {
    /// Whether the argument is inferred rather than written at call sites.
    pub fn inferred(self) -> bool {
        !matches!(self, Icit::Explicit)
    }
}

#[derive(Clone, Debug)]
pub enum LevelExpr {
    Num(u32),
    Param(String, Span),
    Succ(Box<LevelExpr>, u32),
    Max(Box<LevelExpr>, Box<LevelExpr>),
    IMax(Box<LevelExpr>, Box<LevelExpr>),
}

#[derive(Clone, Debug)]
pub struct Binder {
    pub name: String,
    pub icit: Icit,
    pub ty: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Expr {
    Var(String, Span),
    /// `explicit f`: no implicit arguments are inserted for `f`.
    Explicit(String, Span),
    Sort(LevelExpr, Span),
    Hole(Span),
    App(Box<Expr>, Vec<Expr>, Span),
    Lam(Vec<Binder>, Box<Expr>, Span),
    Pi(Vec<Binder>, Box<Expr>, Span),
    Ascribe(Box<Expr>, Box<Expr>, Span),
    /// `a = b`, sugar for `Eq(a, b)`.
    Eq(Box<Expr>, Box<Expr>, Span),
    /// `proof { ... }`: a proof built by tactics.
    By(Vec<Tactic>, Span),
    /// A numeral. With `std:classes` it means `Zero.zero`, `One.one` or
    /// `OfNat.ofNat(n)`; without the classes, the unary `Nat` value.
    Num(u128, Span),
    /// `let x: T => v; body` or `have h: P => proof; body`.
    Let(Box<LetBinding>, Span),
    /// `match a, b { | p, q => e | … }`.
    Match(Vec<Expr>, Vec<Equation>, Span),
    /// An already elaborated term, by its index in the elaborator's table of
    /// quoted terms. Proof steps that build proofs from parts of the goal
    /// (such as `ring`) use it; the parser never produces it.
    Term(usize, Span),
    /// The natural number `n` itself: a kernel literal once `Nat` is declared,
    /// `Nat.succ(…(Nat.zero))` otherwise. Numerals without the notation
    /// classes, and the argument of `OfNat.ofNat`, are written this way.
    NatLit(u128, Span),
}

/// A local definition in a term.
#[derive(Clone, Debug)]
pub struct LetBinding {
    pub name: String,
    pub ty: Option<Expr>,
    pub value: Expr,
    pub body: Expr,
    /// `have`: the body sees only the type of the name, not its value.
    pub opaque: bool,
}

/// One step of a tactic proof.
#[derive(Clone, Debug)]
pub enum Tactic {
    /// `take x, y;`: move binders of the goal into the context.
    Intro(Vec<(String, Span)>, Span),
    /// `conclude e;`: close the goal with `e`; holes `_` become new goals.
    Exact(Expr, Span),
    /// `use e;`: close the goal with `e` applied to new goals for its premises.
    Apply(Expr, Span),
    /// `reflexive;`: close `a = a`.
    Rfl(Span),
    /// `recall;` / `assumption;`: close the goal with a hypothesis from the local context.
    Recall(Span),
    /// `construct;`: use the first constructor that matches the goal.
    Construct(Span),
    /// `left;`: apply the first constructor of a two-constructor inductive goal (e.g. `Or.inl`).
    Left(Span),
    /// `right;`: apply the second constructor of a two-constructor inductive goal (e.g. `Or.inr`).
    Right(Span),
    /// `reshape T;`: present the goal as a definitionally equal type.
    Reshape(Expr, Span),
    /// `derive h: P { ... }` or `derive h: P => term;`.
    Derive {
        name: String,
        ty: Expr,
        proof: Expr,
        span: Span,
    },
    /// `focus { ... }`: solve the current goal and its subgoals in a block.
    Focus(Vec<Tactic>, Span),
    /// `choose { ... } or { ... }`: try complete proofs of the current goal.
    Choose(Vec<Vec<Tactic>>, Span),
    /// `chain { to b => h; to c { ... } }`: compose equalities from the goal's left side.
    Chain(Vec<ChainStep>, Span),
    /// `contradict;`: derive the goal from contradictory hypotheses.
    Contradict(Span),
    /// `rewrite h, reverse h';`: rewrite with equations, then try reflexivity.
    Rw(Vec<RwRule>, Span),
    /// `simplify h, j;`: repeatedly apply the listed equations.
    Simplify(Vec<RwRule>, Span),
    /// `split x { case c(args) { ... } }`.
    Induction {
        var: String,
        var_span: Span,
        cases: Vec<Case>,
        /// `generalizing a, h`: variables the induction hypotheses quantify over.
        generalizing: Vec<(String, Span)>,
        span: Span,
    },
    /// `decide;`: prove a decidable proposition by computation.
    Decide(Span),
    /// `simp;` or `simp [rules];`: rewrite with the `@[simp]` lemmas and the rules.
    Simp(Vec<RwRule>, Span),
    /// `ring;`: prove an equation of commutative (semi)rings by normalization.
    Ring(Span),
    /// `omega;`: prove a linear arithmetic goal over `Nat` from the hypotheses.
    Omega(Span),
    /// `search;` / `suggest;`: search local hypotheses and checked lemmas to close the goal.
    Search(Span),
}

#[derive(Clone, Debug)]
pub struct ChainStep {
    pub endpoint: Expr,
    pub proof: Expr,
}

#[derive(Clone, Debug)]
pub struct RwRule {
    /// `reverse h`: rewrite right to left.
    pub reverse: bool,
    pub rule: Expr,
}

/// `case succ(k, ih) { ... }`
#[derive(Clone, Debug)]
pub struct Case {
    pub constructor: String,
    pub names: Vec<(String, Span)>,
    pub tactics: Vec<Tactic>,
    pub span: Span,
}

impl Tactic {
    pub fn span(&self) -> Span {
        match self {
            Tactic::Intro(_, s)
            | Tactic::Exact(_, s)
            | Tactic::Apply(_, s)
            | Tactic::Rfl(s)
            | Tactic::Recall(s)
            | Tactic::Construct(s)
            | Tactic::Left(s)
            | Tactic::Right(s)
            | Tactic::Reshape(_, s)
            | Tactic::Focus(_, s)
            | Tactic::Choose(_, s)
            | Tactic::Chain(_, s)
            | Tactic::Contradict(s)
            | Tactic::Derive { span: s, .. }
            | Tactic::Rw(_, s)
            | Tactic::Simplify(_, s)
            | Tactic::Induction { span: s, .. }
            | Tactic::Decide(s)
            | Tactic::Simp(_, s)
            | Tactic::Ring(s)
            | Tactic::Omega(s)
            | Tactic::Search(s) => *s,
        }
    }
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Var(_, s)
            | Expr::Explicit(_, s)
            | Expr::Sort(_, s)
            | Expr::Hole(s)
            | Expr::App(_, _, s)
            | Expr::Lam(_, _, s)
            | Expr::Pi(_, _, s)
            | Expr::Ascribe(_, _, s)
            | Expr::Eq(_, _, s)
            | Expr::By(_, s)
            | Expr::Num(_, s)
            | Expr::Let(_, s)
            | Expr::Match(_, _, s)
            | Expr::Term(_, s)
            | Expr::NatLit(_, s) => *s,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclKind {
    Def,
    Theorem,
    Axiom,
    Inductive,
    /// `primitive Quot;`: constants built into the kernel.
    Primitive,
}

#[derive(Clone, Debug)]
pub struct Constructor {
    pub name: String,
    pub ty: Expr,
    pub span: Span,
}

/// A pattern on the left of an equation: `_`, a variable, or a constructor
/// applied to patterns. A bare name is a constructor when the matched type
/// has a constructor of that name, and a variable otherwise.
#[derive(Clone, Debug)]
pub enum Pattern {
    Wild(Span),
    Name(String, Span),
    Ctor(String, Vec<Pattern>, Span),
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Wild(s) | Pattern::Name(_, s) | Pattern::Ctor(_, _, s) => *s,
        }
    }
}

/// `| patterns => body` in a definition by equations.
#[derive(Clone, Debug)]
pub struct Equation {
    pub patterns: Vec<Pattern>,
    pub body: Expr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Decl {
    pub kind: DeclKind,
    pub name: String,
    pub universe_params: Vec<String>,
    pub binders: Vec<Binder>,
    pub ty: Expr,
    pub body: Option<Expr>,
    pub constructors: Vec<Constructor>,
    /// Equations of a definition by pattern matching; empty otherwise.
    pub equations: Vec<Equation>,
    /// For `structure` and `class`: the fields, in order.
    pub structure: Option<Structure>,
    /// `instance`: a definition that instance search may use.
    pub instance: bool,
    /// `pub`: exported outside the defining module.
    pub is_pub: bool,
    /// `@[simp]` and other attributes written before the declaration.
    pub attributes: Vec<String>,
    /// Sibling declarations in a `mutual { data ...; data ...; }` block (empty otherwise).
    pub mutual: Vec<Decl>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Structure {
    pub fields: Vec<Binder>,
    pub class: bool,
}

// --- Lexer -------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    Ident(String),
    String(String),
    Num(u128),
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Colon,
    FatArrow,
    Arrow,
    Comma,
    Underscore,
    Eq,
    Plus,
    Semicolon,
    Bar,
    Star,
    Minus,
    Le,
    Lt,
    Ge,
    Gt,
    Ne,
    And,
    Or,
    Not,
    Iff,
    At,
    Sym(String),
    Eof,
}

fn is_operator_char(c: char) -> bool {
    matches!(c, '/' | '%' | '^' | '&' | '~' | '!' | '?' | '×' | '±' | '·')
        || matches!(c, '\u{2200}'..='\u{22FF}' | '\u{2A00}'..='\u{2AFF}' | '\u{2190}'..='\u{21FF}')
}

struct Lexed {
    tok: Tok,
    span: Span,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '!' | '?')
}

fn lex(src: &str) -> Result<Vec<Lexed>, ElabError> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = src.char_indices().collect();
    let mut i = 0;
    let at = |i: usize| chars.get(i).map(|&(_, c)| c);
    let pos = |i: usize| chars.get(i).map_or(src.len(), |&(p, _)| p);
    while let Some(c) = at(i) {
        let start = pos(i);
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && at(i + 1) == Some('/') {
            while at(i).is_some_and(|ch| ch != '\n') {
                i += 1;
            }
            continue;
        }
        if c == '/' && at(i + 1) == Some('*') {
            i += 2;
            let mut depth = 1;
            while depth != 0 {
                match (at(i), at(i + 1)) {
                    (Some('/'), Some('*')) => {
                        depth += 1;
                        i += 2;
                    }
                    (Some('*'), Some('/')) => {
                        depth -= 1;
                        i += 2;
                    }
                    (Some(_), _) => i += 1,
                    (None, _) => {
                        return Err(ElabError::new(
                            Span {
                                start,
                                end: src.len(),
                            },
                            "unterminated block comment",
                        ));
                    }
                }
            }
            continue;
        }
        let (tok, len) = match c {
            '"' => {
                let mut end = i + 1;
                while at(end).is_some_and(|ch| !matches!(ch, '"' | '\n' | '\r')) {
                    end += 1;
                }
                if at(end) != Some('"') {
                    return Err(ElabError::new(
                        Span {
                            start,
                            end: pos(end),
                        },
                        "unterminated import path",
                    ));
                }
                (Tok::String(src[pos(i + 1)..pos(end)].into()), end - i + 1)
            }
            '(' => (Tok::LParen, 1),
            ')' => (Tok::RParen, 1),
            '{' => (Tok::LBrace, 1),
            '}' => (Tok::RBrace, 1),
            '[' => (Tok::LBracket, 1),
            ']' => (Tok::RBracket, 1),
            ',' => (Tok::Comma, 1),
            '+' => (Tok::Plus, 1),
            ';' => (Tok::Semicolon, 1),
            '|' => (Tok::Bar, 1),
            '@' => (Tok::At, 1),
            '*' => (Tok::Star, 1),
            '<' if at(i + 1) == Some('-') && at(i + 2) == Some('>') => (Tok::Iff, 3),
            '<' if at(i + 1) == Some('=') => (Tok::Le, 2),
            '<' => (Tok::Lt, 1),
            '>' if at(i + 1) == Some('=') => (Tok::Ge, 2),
            '>' => (Tok::Gt, 1),
            '!' if at(i + 1) == Some('=') => (Tok::Ne, 2),
            '/' if at(i + 1) == Some('\\') => (Tok::And, 2),
            '\\' if at(i + 1) == Some('/') => (Tok::Or, 2),
            '≤' => (Tok::Le, 1),
            '≥' => (Tok::Ge, 1),
            '≠' => (Tok::Ne, 1),
            '∧' => (Tok::And, 1),
            '∨' => (Tok::Or, 1),
            '¬' => (Tok::Not, 1),
            '↔' => (Tok::Iff, 1),
            ':' => (Tok::Colon, 1),
            '=' if at(i + 1) == Some('>') => (Tok::FatArrow, 2),
            '=' => (Tok::Eq, 1),
            '-' if at(i + 1) == Some('>') => (Tok::Arrow, 2),
            '-' => (Tok::Minus, 1),
            '→' => (Tok::Arrow, 1),
            c if c.is_ascii_digit() => {
                let mut end = i + 1;
                while at(end).is_some_and(|digit| digit.is_ascii_digit()) {
                    end += 1;
                }
                let text = &src[start..pos(end)];
                let n = text.parse().map_err(|_| {
                    ElabError::new(
                        Span {
                            start,
                            end: pos(end),
                        },
                        format!("number `{text}` is too large"),
                    )
                })?;
                (Tok::Num(n), end - i)
            }
            c if is_ident_start(c) => {
                let mut end = i + 1;
                loop {
                    match at(end) {
                        Some(ch) if is_ident_continue(ch) => end += 1,
                        Some('.') if at(end + 1).is_some_and(is_ident_start) => end += 1,
                        _ => break,
                    }
                }
                let tok = match &src[start..pos(end)] {
                    "_" => Tok::Underscore,
                    name => Tok::Ident(name.into()),
                };
                (tok, end - i)
            }
            c if is_operator_char(c) => {
                if c.is_ascii() {
                    let mut end = i + 1;
                    while let Some(ch) = at(end) {
                        if ch.is_ascii() && is_operator_char(ch) {
                            end += 1;
                        } else {
                            break;
                        }
                    }
                    (Tok::Sym(src[start..pos(end)].into()), end - i)
                } else {
                    (Tok::Sym(c.into()), 1)
                }
            }
            other => {
                return Err(ElabError::new(
                    Span {
                        start,
                        end: start + other.len_utf8(),
                    },
                    format!("unexpected character `{other}`"),
                ));
            }
        };
        i += len;
        out.push(Lexed {
            tok,
            span: Span { start, end: pos(i) },
        });
    }
    out.push(Lexed {
        tok: Tok::Eof,
        span: Span {
            start: src.len(),
            end: src.len(),
        },
    });
    Ok(out)
}

// --- Parser ------------------------------------------------------------------

const KEYWORDS: &[&str] = &[
    "import",
    "data",
    "define",
    "claim",
    "assume",
    "primitive",
    "structure",
    "class",
    "instance",
    "levels",
    "implicit",
    "fn",
    "given",
    "proof",
    "explicit",
    "let",
    "have",
    "match",
    "take",
    "use",
    "conclude",
    "reflexive",
    "rewrite",
    "reverse",
    "split",
    "case",
    "Prop",
    "Type",
    "Sort",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotationFixity {
    InfixLeft,
    InfixRight,
    InfixNonAssoc,
    Prefix,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotationRule {
    pub op: String,
    pub fixity: NotationFixity,
    pub prec: u8,
    pub target: String,
    pub is_pub: bool,
}

struct Parser {
    toks: Vec<Lexed>,
    pos: usize,
    notations: Vec<NotationRule>,
}

pub fn parse(src: &str) -> Result<Vec<Decl>, ElabError> {
    let (imports, decls, errors) = parse_file(src)?;
    if let Some(error) = errors.into_iter().next() {
        return Err(error);
    }
    if let Some(import) = imports.first() {
        return Err(ElabError::new(
            import.span,
            format!(
                "import `{}` needs a file path (use `kollyx prove`)",
                import.path
            ),
        ));
    }
    Ok(decls)
}

pub(crate) struct Import {
    pub path: String,
    pub span: Span,
}

/// Imports, the declarations that parsed, and the syntax errors of the others.
/// After an error in a declaration, parsing resumes at the next line that
/// starts with a declaration keyword, so one mistake does not hide the rest of
/// the file. An error in the imports stops parsing.
type Parsed = (Vec<Import>, Vec<Decl>, Vec<ElabError>);

#[cfg(feature = "std")]
pub(crate) fn parse_imports(src: &str) -> Result<Vec<Import>, ElabError> {
    let mut parser = Parser {
        toks: lex(src)?,
        pos: 0,
        notations: Vec::new(),
    };
    let mut imports = Vec::new();
    while parser.keyword("import") {
        let span = parser.span();
        let Tok::String(path) = parser.peek().clone() else {
            return Err(ElabError::new(span, "expected a quoted `.kxp` import path"));
        };
        parser.bump();
        parser.expect(Tok::Semicolon, "`;` after the import")?;
        imports.push(Import { path, span });
    }
    Ok(imports)
}

pub(crate) fn parse_file(src: &str) -> Result<Parsed, ElabError> {
    let (imports, decls, _notations, errors) = parse_file_with_notations(src, &[])?;
    Ok((imports, decls, errors))
}

#[allow(clippy::type_complexity)]
pub(crate) fn parse_file_with_notations(
    src: &str,
    inherited_notations: &[NotationRule],
) -> Result<(Vec<Import>, Vec<Decl>, Vec<NotationRule>, Vec<ElabError>), ElabError> {
    let mut parser = Parser {
        toks: lex(src)?,
        pos: 0,
        notations: inherited_notations.to_vec(),
    };
    let mut imports = Vec::new();
    while parser.keyword("import") {
        let span = parser.span();
        let Tok::String(path) = parser.peek().clone() else {
            return Err(ElabError::new(span, "expected a quoted `.kxp` import path"));
        };
        parser.bump();
        parser.expect(Tok::Semicolon, "`;` after the import")?;
        imports.push(Import { path, span });
    }
    let mut decls = Vec::new();
    let mut declared_notations = Vec::new();
    let mut errors = Vec::new();
    while parser.peek() != &Tok::Eof {
        if parser.keyword("import") {
            errors.push(ElabError::new(
                parser.prev_span(),
                "imports must precede declarations",
            ));
            parser.skip_to_next_declaration(src);
            continue;
        }
        if let Some(rule_res) = parser.try_notation_decl() {
            match rule_res {
                Ok(rule) => {
                    parser.notations.push(rule.clone());
                    declared_notations.push(rule);
                }
                Err(error) => {
                    errors.push(error);
                    parser.skip_to_next_declaration(src);
                }
            }
            continue;
        }
        let attributes = match parser.attributes() {
            Ok(attributes) => attributes,
            Err(error) => {
                errors.push(error);
                parser.skip_to_next_declaration(src);
                continue;
            }
        };
        match parser.decl() {
            Ok(mut decl) => {
                decl.attributes = attributes;
                decls.push(decl)
            }
            Err(error) => {
                errors.push(error);
                parser.skip_to_next_declaration(src);
            }
        }
    }
    Ok((imports, decls, declared_notations, errors))
}

/// Keywords that start a top-level declaration.
const DECLARATION_KEYWORDS: &[&str] = &[
    "data",
    "structure",
    "class",
    "define",
    "instance",
    "claim",
    "assume",
    "primitive",
    "import",
    "infixl",
    "infixr",
    "infix",
    "prefix",
    "notation",
];

impl Parser {
    /// `@[simp, …]` or `@allow(CODE, …)` before a declaration.
    fn attributes(&mut self) -> Result<Vec<String>, ElabError> {
        let mut attributes = Vec::new();
        while self.peek() == &Tok::At {
            self.bump();
            if matches!(self.peek(), Tok::Ident(w) if w == "allow") {
                self.bump();
                self.expect(Tok::LParen, "`(` after `@allow`")?;
                let codes = self.list(Tok::RParen, "`,` or `)` after a warning code", |p| {
                    let (code, _) = p.ident("a warning code (e.g. `PW001`)")?;
                    Ok(format!("allow:{}", code.to_ascii_uppercase()))
                })?;
                if codes.is_empty() {
                    return Err(ElabError::new(
                        self.span(),
                        "`@allow(...)` requires at least one warning code",
                    ));
                }
                attributes.extend(codes);
                continue;
            }
            self.expect(Tok::LBracket, "`[` after `@`")?;
            let names = self.list(Tok::RBracket, "`,` or `]` after an attribute", |p| {
                let (name, span) = p.ident("an attribute name")?;
                if name != "simp" && name != "accelerate" {
                    return Err(ElabError::new(
                        span,
                        format!(
                            "unknown attribute `{name}`; the attributes are `simp` and `accelerate`"
                        ),
                    ));
                }
                Ok(name)
            })?;
            attributes.extend(names);
        }
        Ok(attributes)
    }

    /// Skips past the current token, then to the first declaration keyword at
    /// the start of a line (or the end of the file).
    fn skip_to_next_declaration(&mut self, src: &str) {
        if self.peek() != &Tok::Eof {
            self.pos += 1;
        }
        while self.peek() != &Tok::Eof {
            let at_line_start = src[..self.span().start]
                .rsplit('\n')
                .next()
                .is_some_and(|l| l.trim().is_empty());
            if at_line_start
                && (self.peek() == &Tok::At
                    || matches!(self.peek(), Tok::Ident(w) if DECLARATION_KEYWORDS.contains(&w.as_str())))
            {
                return;
            }
            self.pos += 1;
        }
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn span(&self) -> Span {
        self.toks[self.pos].span
    }

    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }

    fn bump(&mut self) -> Span {
        let span = self.span();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        span
    }

    fn eat(&mut self, tok: &Tok) -> bool {
        if self.peek() == tok {
            self.bump();
            true
        } else {
            false
        }
    }

    fn keyword(&mut self, word: &str) -> bool {
        if matches!(self.peek(), Tok::Ident(name) if name == word) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, tok: Tok, what: &str) -> Result<Span, ElabError> {
        if self.peek() == &tok {
            Ok(self.bump())
        } else {
            Err(ElabError::new(self.span(), format!("expected {what}")))
        }
    }

    fn ident(&mut self, what: &str) -> Result<(String, Span), ElabError> {
        match self.peek().clone() {
            Tok::Ident(name) if !KEYWORDS.contains(&name.as_str()) => Ok((name, self.bump())),
            _ => Err(ElabError::new(self.span(), format!("expected {what}"))),
        }
    }

    fn binding_name(&mut self) -> Result<(String, Span), ElabError> {
        if self.peek() == &Tok::Underscore {
            return Ok(("_".into(), self.bump()));
        }
        self.ident("a binder name")
    }

    /// A comma-separated list, including an optional trailing comma.
    fn list<T>(
        &mut self,
        end: Tok,
        expected_end: &str,
        mut element: impl FnMut(&mut Self) -> Result<T, ElabError>,
    ) -> Result<Vec<T>, ElabError> {
        let mut items = Vec::new();
        while !self.eat(&end) {
            items.push(element(self)?);
            if !self.eat(&Tok::Comma) {
                self.expect(end, expected_end)?;
                break;
            }
        }
        Ok(items)
    }

    fn decl(&mut self) -> Result<Decl, ElabError> {
        let start = self.span();
        let is_pub = if matches!(self.peek(), Tok::Ident(w) if w == "pub") {
            self.bump();
            true
        } else {
            false
        };
        let kind = match self.peek() {
            Tok::Ident(w) if w == "define" => DeclKind::Def,
            Tok::Ident(w) if w == "claim" => DeclKind::Theorem,
            Tok::Ident(w) if w == "assume" => DeclKind::Axiom,
            Tok::Ident(w) if w == "data" || w == "inductive" => DeclKind::Inductive,
            Tok::Ident(w) if w == "primitive" => DeclKind::Primitive,
            Tok::Ident(w) if w == "instance" => DeclKind::Def,
            Tok::Ident(w) if w == "mutual" => {
                self.bump();
                self.expect(Tok::LBrace, "`{` after `mutual`")?;
                let mut decls = Vec::new();
                while self.peek() != &Tok::RBrace && self.peek() != &Tok::Eof {
                    let sub = self.decl()?;
                    if sub.kind != DeclKind::Inductive {
                        return Err(ElabError::new(
                            sub.span,
                            "`mutual` blocks may only contain `data` / `inductive` declarations",
                        ));
                    }
                    decls.push(sub);
                }
                let end = self.expect(Tok::RBrace, "`}` to close `mutual` block")?;
                if decls.is_empty() {
                    return Err(ElabError::new(
                        start.to(end),
                        "`mutual` block must declare at least one `data` family",
                    ));
                }
                let mut first = decls.remove(0);
                first.is_pub |= is_pub;
                first.mutual = decls;
                first.span = start.to(end);
                return Ok(first);
            }
            Tok::Ident(w) if w == "structure" || w == "class" => {
                let class = w == "class";
                self.bump();
                let mut d = self.structure(start, class)?;
                d.is_pub = is_pub;
                return Ok(d);
            }
            _ => {
                return Err(ElabError::new(
                    start,
                    "expected a declaration (`data`, `inductive`, `structure`, `class`, `define`, `instance`, `claim`, \
                     `assume`, or `primitive`)",
                ));
            }
        };
        let kind_is_instance = matches!(self.peek(), Tok::Ident(w) if w == "instance");
        self.bump();
        let (name, _) = self.ident("a declaration name")?;
        if kind == DeclKind::Primitive {
            self.expect(Tok::Semicolon, "`;` after the primitive")?;
            return Ok(Decl {
                kind,
                name,
                universe_params: Vec::new(),
                binders: Vec::new(),
                ty: Expr::Sort(LevelExpr::Num(0), start),
                body: None,
                constructors: Vec::new(),
                equations: Vec::new(),
                structure: None,
                instance: false,
                is_pub,
                attributes: Vec::new(),
                mutual: Vec::new(),
                span: start.to(self.prev_span()),
            });
        }
        let universe_params = if self.keyword("levels") {
            self.expect(Tok::LParen, "`(` after `levels`")?;
            self.list(Tok::RParen, "`,` or `)` after a universe parameter", |p| {
                p.ident("a universe parameter").map(|(name, _)| name)
            })?
        } else {
            Vec::new()
        };
        let binders = self.optional_parameters()?;
        let ty = if self.eat(&Tok::Colon) {
            self.expr()?
        } else if kind == DeclKind::Inductive {
            Expr::Sort(LevelExpr::Num(1), self.span())
        } else {
            return Err(ElabError::new(
                self.span(),
                "expected `:` and a declaration type",
            ));
        };
        let (body, constructors) = match kind {
            DeclKind::Inductive => (None, self.constructors(&name)?),
            DeclKind::Axiom => {
                self.expect(Tok::Semicolon, "`;` after the assumption")?;
                (None, Vec::new())
            }
            DeclKind::Theorem if self.peek() == &Tok::LBrace => {
                let start = self.span();
                let tactics = self.proof_block()?;
                (
                    Some(Expr::By(tactics, start.to(self.prev_span()))),
                    Vec::new(),
                )
            }
            DeclKind::Primitive => unreachable!("handled above"),
            DeclKind::Def | DeclKind::Theorem if self.peek() == &Tok::Bar => {
                let mut equations = Vec::new();
                while self.peek() == &Tok::Bar {
                    let eq_start = self.bump();
                    let mut patterns = alloc::vec![self.pattern()?];
                    while self.eat(&Tok::Comma) {
                        patterns.push(self.pattern()?);
                    }
                    self.expect(Tok::FatArrow, "`=>` after the patterns")?;
                    let body = self.expr()?;
                    let span = eq_start.to(body.span());
                    equations.push(Equation {
                        patterns,
                        body,
                        span,
                    });
                }
                self.expect(Tok::Semicolon, "`;` after the last equation")?;
                return Ok(Decl {
                    kind,
                    name,
                    universe_params,
                    binders,
                    ty,
                    body: None,
                    constructors: Vec::new(),
                    equations,
                    structure: None,
                    instance: kind_is_instance,
                    is_pub,
                    attributes: Vec::new(),
                    mutual: Vec::new(),
                    span: start.to(self.prev_span()),
                });
            }
            DeclKind::Def | DeclKind::Theorem => {
                self.expect(Tok::FatArrow, "`=>`, or `|` and equations, after the type")?;
                let body = self.expr()?;
                self.expect(Tok::Semicolon, "`;` after the declaration body")?;
                (Some(body), Vec::new())
            }
        };
        Ok(Decl {
            kind,
            name,
            universe_params,
            binders,
            ty,
            body,
            constructors,
            equations: Vec::new(),
            structure: None,
            instance: kind_is_instance,
            is_pub,
            attributes: Vec::new(),
            mutual: Vec::new(),
            span: start.to(self.prev_span()),
        })
    }

    /// `structure S levels(u)(params): Type { field: T; … }`, or the same with
    /// `class`. It declares `data S(params) { mk(fields): S(params); }`; the
    /// elaborator then adds one projection per field.
    fn structure(&mut self, start: Span, class: bool) -> Result<Decl, ElabError> {
        let (name, _) = self.ident("a structure name")?;
        let universe_params = if self.keyword("levels") {
            self.expect(Tok::LParen, "`(` after `levels`")?;
            self.list(Tok::RParen, "`,` or `)` after a universe parameter", |p| {
                p.ident("a universe parameter").map(|(name, _)| name)
            })?
        } else {
            Vec::new()
        };
        let binders = self.optional_parameters()?;
        // Without `: T`, a structure lives in `Type[max(levels…)]`, which holds
        // fields from every universe it is parameterized by.
        let ty = if self.eat(&Tok::Colon) {
            self.expr()?
        } else {
            let span = self.span();
            let level = universe_params
                .iter()
                .map(|u| LevelExpr::Param(u.clone(), span))
                .reduce(|a, b| LevelExpr::Max(Box::new(a), Box::new(b)));
            match level {
                Some(level) => Expr::Sort(LevelExpr::Succ(Box::new(level), 1), span),
                None => Expr::Sort(LevelExpr::Num(1), span),
            }
        };
        self.expect(Tok::LBrace, "`{` and the fields")?;
        let mut fields = Vec::new();
        while !self.eat(&Tok::RBrace) {
            let (field, field_span) = self.ident("a field name")?;
            self.expect(Tok::Colon, "`:` and the field's type")?;
            let field_ty = self.expr()?;
            self.expect(Tok::Semicolon, "`;` after the field")?;
            fields.push(Binder {
                name: field,
                icit: Icit::Explicit,
                ty: Some(field_ty),
                span: field_span,
            });
        }
        let span = start.to(self.prev_span());
        let params: Vec<Expr> = binders
            .iter()
            .filter(|b| b.icit == Icit::Explicit)
            .map(|b| Expr::Var(b.name.clone(), span))
            .collect();
        let result = if params.is_empty() {
            Expr::Var(name.clone(), span)
        } else {
            Expr::App(Box::new(Expr::Var(name.clone(), span)), params, span)
        };
        let ctor_ty = if fields.is_empty() {
            result
        } else {
            Expr::Pi(fields.clone(), Box::new(result), span)
        };
        Ok(Decl {
            kind: DeclKind::Inductive,
            name: name.clone(),
            universe_params,
            binders,
            ty,
            body: None,
            constructors: alloc::vec![Constructor {
                name: format!("{name}.mk"),
                ty: ctor_ty,
                span,
            }],
            equations: Vec::new(),
            structure: Some(Structure { fields, class }),
            instance: false,
            is_pub: false,
            attributes: Vec::new(),
            mutual: Vec::new(),
            span,
        })
    }

    /// `_`, `name`, or `Name(pattern, …)`.
    fn pattern(&mut self) -> Result<Pattern, ElabError> {
        if self.peek() == &Tok::Underscore {
            return Ok(Pattern::Wild(self.bump()));
        }
        let (name, span) = self.ident("a pattern (`_`, a variable, or a constructor)")?;
        if !self.eat(&Tok::LParen) {
            return Ok(Pattern::Name(name, span));
        }
        let args = self.list(Tok::RParen, "`,` or `)` after a pattern", |p| p.pattern())?;
        Ok(Pattern::Ctor(name, args, span.to(self.prev_span())))
    }

    fn constructors(&mut self, family: &str) -> Result<Vec<Constructor>, ElabError> {
        self.expect(Tok::LBrace, "`{` and the constructors")?;
        let mut constructors = Vec::new();
        while !self.eat(&Tok::RBrace) {
            if self.peek() == &Tok::Eof {
                return Err(ElabError::new(
                    self.span(),
                    "expected `}` to close the data declaration",
                ));
            }
            let (name, start) = self.ident("a constructor name")?;
            let binders = self.optional_parameters()?;
            self.expect(Tok::Colon, "`:` and the constructor's result type")?;
            let mut ty = self.expr()?;
            if !binders.is_empty() {
                let span = start.to(ty.span());
                ty = Expr::Pi(binders, Box::new(ty), span);
            }
            let end = self.expect(Tok::Semicolon, "`;` after the constructor")?;
            constructors.push(Constructor {
                name: format!("{family}.{name}"),
                ty,
                span: start.to(end),
            });
        }
        Ok(constructors)
    }

    fn optional_parameters(&mut self) -> Result<Vec<Binder>, ElabError> {
        if self.peek() == &Tok::LParen {
            self.parameters(true)
        } else {
            Ok(Vec::new())
        }
    }

    fn parameters(&mut self, annotated: bool) -> Result<Vec<Binder>, ElabError> {
        self.expect(Tok::LParen, "`(` and a parameter list")?;
        self.list(Tok::RParen, "`,` or `)` after a parameter", |p| {
            let start = p.span();
            let icit = if p.keyword("implicit") {
                Icit::Implicit
            } else if p.keyword("instance") {
                Icit::Instance
            } else {
                Icit::Explicit
            };
            let (name, _) = p.binding_name()?;
            let ty = if p.eat(&Tok::Colon) {
                Some(p.expr()?)
            } else if annotated {
                return Err(ElabError::new(
                    p.span(),
                    "expected `:` and a parameter type",
                ));
            } else {
                None
            };
            Ok(Binder {
                name,
                icit,
                ty,
                span: start.to(p.prev_span()),
            })
        })
    }

    fn expr(&mut self) -> Result<Expr, ElabError> {
        let start = self.span();
        let local = if self.keyword("let") {
            Some(false)
        } else if self.keyword("have") {
            Some(true)
        } else {
            None
        };
        if let Some(opaque) = local {
            return self.local_definition(start, opaque);
        }
        if self.keyword("fn") {
            let binders = self.parameters(false)?;
            if binders.is_empty() {
                return Err(ElabError::new(start, "`fn` needs at least one parameter"));
            }
            self.expect(Tok::FatArrow, "`=>` and the function body")?;
            let body = self.expr()?;
            let span = start.to(body.span());
            return Ok(Expr::Lam(binders, Box::new(body), span));
        }
        if self.keyword("given") {
            let binders = self.parameters(true)?;
            if binders.is_empty() {
                return Err(ElabError::new(
                    start,
                    "`given` needs at least one parameter",
                ));
            }
            self.expect(Tok::Arrow, "`->` and the result type")?;
            let body = self.expr()?;
            let span = start.to(body.span());
            return Ok(Expr::Pi(binders, Box::new(body), span));
        }
        let domain = self.pratt_expr(1)?;
        if !self.eat(&Tok::Arrow) {
            return Ok(domain);
        }
        let body = self.expr()?;
        let span = start.to(body.span());
        let binder = Binder {
            name: "_".into(),
            icit: Icit::Explicit,
            span: domain.span(),
            ty: Some(domain),
        };
        Ok(Expr::Pi(alloc::vec![binder], Box::new(body), span))
    }

    /// After `let` or `have`: `x: T => v; body`, `x => v; body`, or
    /// `x: T { steps } body`. The body extends as far as possible, as a
    /// `fn` body does.
    fn local_definition(&mut self, start: Span, opaque: bool) -> Result<Expr, ElabError> {
        let (name, _) = self.binding_name()?;
        let ty = if self.eat(&Tok::Colon) {
            Some(self.expr()?)
        } else {
            None
        };
        let value = self.proof_evidence(
            "`=>` and a value, or a proof block, after the local name",
            "`;` after the local value",
        )?;
        let body = self.expr()?;
        let span = start.to(body.span());
        Ok(Expr::Let(
            Box::new(LetBinding {
                name,
                ty,
                value,
                body,
                opaque,
            }),
            span,
        ))
    }

    /// After `match`: `a, b { | p, q => e | … }`.
    fn match_expr(&mut self, start: Span) -> Result<Expr, ElabError> {
        let mut scrutinees = alloc::vec![self.expr()?];
        while self.eat(&Tok::Comma) {
            scrutinees.push(self.expr()?);
        }
        self.expect(Tok::LBrace, "`{` and the cases of the `match`")?;
        let mut arms = Vec::new();
        while self.peek() == &Tok::Bar {
            let arm_start = self.bump();
            let mut patterns = alloc::vec![self.pattern()?];
            while self.eat(&Tok::Comma) {
                patterns.push(self.pattern()?);
            }
            self.expect(Tok::FatArrow, "`=>` after the patterns")?;
            let body = self.expr()?;
            let span = arm_start.to(body.span());
            arms.push(Equation {
                patterns,
                body,
                span,
            });
        }
        if arms.is_empty() {
            return Err(ElabError::new(
                self.span(),
                "expected `|` and the first case of the `match`",
            ));
        }
        let end = self.expect(
            Tok::RBrace,
            "`|` and another case, or `}` to close the `match`",
        )?;
        Ok(Expr::Match(scrutinees, arms, start.to(end)))
    }

    fn try_notation_decl(&mut self) -> Option<Result<NotationRule, ElabError>> {
        let mut idx = self.pos;
        let is_pub =
            matches!(self.toks.get(idx).map(|l| &l.tok), Some(Tok::Ident(w)) if w == "pub");
        if is_pub {
            idx += 1;
        }
        let fixity = match self.toks.get(idx).map(|l| &l.tok) {
            Some(Tok::Ident(w)) if w == "infixl" => Some((NotationFixity::InfixLeft, false)),
            Some(Tok::Ident(w)) if w == "infixr" => Some((NotationFixity::InfixRight, false)),
            Some(Tok::Ident(w)) if w == "infix" => Some((NotationFixity::InfixNonAssoc, false)),
            Some(Tok::Ident(w)) if w == "prefix" => Some((NotationFixity::Prefix, false)),
            Some(Tok::Ident(w)) if w == "notation" => Some((NotationFixity::InfixLeft, true)),
            _ => None,
        }?;
        self.pos = idx + 1;
        Some(self.parse_notation_rest(fixity.0, fixity.1, is_pub))
    }

    fn parse_notation_rest(
        &mut self,
        fixity: NotationFixity,
        optional_prec: bool,
        is_pub: bool,
    ) -> Result<NotationRule, ElabError> {
        let prec = match self.peek().clone() {
            Tok::Num(n) => {
                let sp = self.bump();
                u8::try_from(n)
                    .ok()
                    .filter(|p| (1..=100).contains(p))
                    .ok_or_else(|| {
                        ElabError::new(sp, "operator precedence must be between 1 and 100")
                    })?
            }
            _ if optional_prec => 65,
            _ => {
                return Err(ElabError::new(
                    self.span(),
                    "expected precedence level (1–100) before operator symbol",
                ));
            }
        };
        let op_span = self.span();
        let Tok::String(op) = self.peek().clone() else {
            return Err(ElabError::new(
                op_span,
                "expected quoted operator symbol (e.g. `\"∣\"`)",
            ));
        };
        self.bump();
        if op.trim().is_empty() {
            return Err(ElabError::new(op_span, "operator symbol cannot be empty"));
        }
        self.expect(Tok::FatArrow, "`=>` after operator symbol")?;
        let (target, _) = self.ident("a function or constant name after `=>`")?;
        self.expect(Tok::Semicolon, "`;` after notation declaration")?;
        Ok(NotationRule {
            op,
            fixity,
            prec,
            target,
            is_pub,
        })
    }

    fn tok_op_str(tok: &Tok) -> Option<&str> {
        match tok {
            Tok::Sym(s) => Some(s.as_str()),
            Tok::Plus => Some("+"),
            Tok::Minus => Some("-"),
            Tok::Star => Some("*"),
            Tok::Bar => Some("|"),
            Tok::Eq => Some("="),
            Tok::Ne => Some("≠"),
            Tok::Le => Some("≤"),
            Tok::Lt => Some("<"),
            Tok::Ge => Some("≥"),
            Tok::Gt => Some(">"),
            Tok::And => Some("∧"),
            Tok::Or => Some("∨"),
            Tok::Not => Some("¬"),
            Tok::Iff => Some("↔"),
            _ => None,
        }
    }

    fn pratt_expr(&mut self, min_prec: u8) -> Result<Expr, ElabError> {
        let mut left = self.prefix_expr()?;
        loop {
            let tok = self.peek().clone();
            if let Some(op_str) = Self::tok_op_str(&tok)
                && let Some(rule) = self
                    .notations
                    .iter()
                    .rev()
                    .find(|r| r.fixity != NotationFixity::Prefix && r.op == op_str)
                    .cloned()
            {
                if rule.prec < min_prec {
                    break;
                }
                let op_span = self.bump();
                let next_min = match rule.fixity {
                    NotationFixity::InfixLeft => rule.prec + 1,
                    NotationFixity::InfixRight => rule.prec,
                    NotationFixity::InfixNonAssoc => rule.prec + 1,
                    NotationFixity::Prefix => unreachable!(),
                };
                let right = self.pratt_expr(next_min)?;
                left = binary(&rule.target, op_span, left, right);
                if rule.fixity == NotationFixity::InfixNonAssoc {
                    // Do not chain non-associative operators at the same level
                    if Self::tok_op_str(self.peek()) == Some(rule.op.as_str()) {
                        break;
                    }
                }
                continue;
            }

            let (prec, next_min, is_non_assoc) = match &tok {
                Tok::Iff => (20, 21, true),
                Tok::Or => (30, 30, false),
                Tok::And => (35, 35, false),
                Tok::Eq | Tok::Ne | Tok::Le | Tok::Lt | Tok::Ge | Tok::Gt => (50, 51, true),
                Tok::Plus | Tok::Minus => (65, 66, false),
                Tok::Star => (70, 71, false),
                _ => break,
            };
            if prec < min_prec {
                break;
            }
            let op_span = self.bump();
            let right = self.pratt_expr(next_min)?;
            let span = left.span().to(right.span());
            left = match tok {
                Tok::Iff => call("Iff", op_span, alloc::vec![left, right]),
                Tok::Or => call("Or", op_span, alloc::vec![left, right]),
                Tok::And => call("And", op_span, alloc::vec![left, right]),
                Tok::Eq => Expr::Eq(Box::new(left), Box::new(right), span),
                Tok::Ne => call(
                    "Not",
                    op_span,
                    alloc::vec![Expr::Eq(Box::new(left), Box::new(right), span)],
                ),
                Tok::Le => call("LE.le", op_span, alloc::vec![left, right]),
                Tok::Lt => call("LT.lt", op_span, alloc::vec![left, right]),
                Tok::Ge => call("LE.le", op_span, alloc::vec![right, left]),
                Tok::Gt => call("LT.lt", op_span, alloc::vec![right, left]),
                Tok::Plus => binary("Add.add", op_span, left, right),
                Tok::Minus => binary("Sub.sub", op_span, left, right),
                Tok::Star => binary("Mul.mul", op_span, left, right),
                _ => unreachable!(),
            };
            if is_non_assoc && prec == min_prec {
                break;
            }
        }
        Ok(left)
    }

    fn prefix_expr(&mut self) -> Result<Expr, ElabError> {
        let tok = self.peek().clone();
        if let Some(op_str) = Self::tok_op_str(&tok)
            && let Some(rule) = self
                .notations
                .iter()
                .rev()
                .find(|r| r.fixity == NotationFixity::Prefix && r.op == op_str)
                .cloned()
        {
            let start = self.bump();
            let operand = self.pratt_expr(rule.prec)?;
            let span = start.to(operand.span());
            return Ok(Expr::App(
                Box::new(Expr::Var(rule.target, start)),
                alloc::vec![operand],
                span,
            ));
        }
        match tok {
            Tok::Not => {
                let op = self.bump();
                let operand = self.pratt_expr(40)?;
                Ok(call("Not", op, alloc::vec![operand]))
            }
            Tok::Minus => {
                let start = self.bump();
                let operand = self.pratt_expr(75)?;
                let span = start.to(operand.span());
                Ok(Expr::App(
                    Box::new(Expr::Var("Neg.neg".into(), start)),
                    alloc::vec![operand],
                    span,
                ))
            }
            _ => self.application(),
        }
    }

    fn application(&mut self) -> Result<Expr, ElabError> {
        let start = self.span();
        let head = self.atom()?;
        let mut all_args = Vec::new();
        while self.eat(&Tok::LParen) {
            let args = self.list(Tok::RParen, "`,` or `)` after an argument", Self::expr)?;
            if args.is_empty() {
                return Err(ElabError::new(
                    self.prev_span(),
                    "a call needs at least one argument",
                ));
            }
            all_args.extend(args);
        }
        if all_args.is_empty() {
            Ok(head)
        } else {
            Ok(Expr::App(
                Box::new(head),
                all_args,
                start.to(self.prev_span()),
            ))
        }
    }

    fn atom(&mut self) -> Result<Expr, ElabError> {
        let start = self.span();
        if self.keyword("proof") {
            let tactics = self.proof_block()?;
            return Ok(Expr::By(tactics, start.to(self.prev_span())));
        }
        if self.keyword("match") {
            return self.match_expr(start);
        }
        if self.keyword("explicit") {
            let (name, span) = self.ident("a name after `explicit`")?;
            return Ok(Expr::Explicit(name, start.to(span)));
        }
        match self.peek().clone() {
            Tok::Ident(w) if w == "Prop" => {
                self.bump();
                Ok(Expr::Sort(LevelExpr::Num(0), start))
            }
            Tok::Ident(w) if w == "Type" || w == "Sort" => {
                self.bump();
                let level = if self.eat(&Tok::LBracket) {
                    let level = self.level()?;
                    self.expect(Tok::RBracket, "`]` after the universe level")?;
                    level
                } else if w == "Type" {
                    LevelExpr::Num(0)
                } else {
                    return Err(ElabError::new(
                        self.span(),
                        "expected `[level]` after `Sort`",
                    ));
                };
                let level = if w == "Type" {
                    LevelExpr::Succ(Box::new(level), 1)
                } else {
                    level
                };
                Ok(Expr::Sort(level, start.to(self.prev_span())))
            }
            Tok::Ident(name) if !KEYWORDS.contains(&name.as_str()) => {
                self.bump();
                Ok(Expr::Var(name, start))
            }
            Tok::Underscore => {
                self.bump();
                Ok(Expr::Hole(start))
            }
            Tok::LParen => {
                self.bump();
                let inner = self.expr()?;
                if self.eat(&Tok::Colon) {
                    let ty = self.expr()?;
                    let end = self.expect(Tok::RParen, "`)` after the type")?;
                    return Ok(Expr::Ascribe(Box::new(inner), Box::new(ty), start.to(end)));
                }
                self.expect(Tok::RParen, "`)` after the expression")?;
                Ok(inner)
            }
            Tok::Num(n) => {
                self.bump();
                Ok(Expr::Num(n, start))
            }
            _ => Err(ElabError::new(start, "expected an expression")),
        }
    }

    fn level(&mut self) -> Result<LevelExpr, ElabError> {
        let base = match self.peek().clone() {
            Tok::Num(n) => {
                let span = self.bump();
                LevelExpr::Num(level_number(n, span)?)
            }
            Tok::Ident(name) if name == "max" || name == "imax" => {
                self.bump();
                self.expect(Tok::LParen, "`(` and two universe levels")?;
                let a = Box::new(self.level()?);
                self.expect(Tok::Comma, "`,` between the universe levels")?;
                let b = Box::new(self.level()?);
                self.expect(Tok::RParen, "`)` after the universe levels")?;
                if name == "max" {
                    LevelExpr::Max(a, b)
                } else {
                    LevelExpr::IMax(a, b)
                }
            }
            Tok::Ident(name) if !KEYWORDS.contains(&name.as_str()) => {
                LevelExpr::Param(name, self.bump())
            }
            Tok::LParen => {
                self.bump();
                let level = self.level()?;
                self.expect(Tok::RParen, "`)` after the universe level")?;
                level
            }
            _ => return Err(ElabError::new(self.span(), "expected a universe level")),
        };
        if !self.eat(&Tok::Plus) {
            return Ok(base);
        }
        if let Tok::Num(n) = *self.peek() {
            let span = self.bump();
            Ok(LevelExpr::Succ(Box::new(base), level_number(n, span)?))
        } else {
            Err(ElabError::new(self.span(), "expected a number after `+`"))
        }
    }

    fn proof_block(&mut self) -> Result<Vec<Tactic>, ElabError> {
        self.expect(Tok::LBrace, "`{` and the proof steps")?;
        let mut tactics = Vec::new();
        while !self.eat(&Tok::RBrace) {
            if self.peek() == &Tok::Eof {
                return Err(ElabError::new(
                    self.span(),
                    "expected `}` to close the proof",
                ));
            }
            tactics.push(self.tactic()?);
        }
        Ok(tactics)
    }

    fn tactic(&mut self) -> Result<Tactic, ElabError> {
        let start = self.span();
        let Tok::Ident(name) = self.peek().clone() else {
            return Err(ElabError::new(start, "expected a proof step"));
        };
        self.bump();
        Ok(match name.as_str() {
            "take" => {
                let names = self.list(
                    Tok::Semicolon,
                    "`,` or `;` after a binder",
                    Self::binding_name,
                )?;
                Tactic::Intro(names, start.to(self.prev_span()))
            }
            "conclude" | "use" => {
                let term = self.expr()?;
                let span = start.to(self.expect(Tok::Semicolon, "`;` after the proof step")?);
                if name == "conclude" {
                    Tactic::Exact(term, span)
                } else {
                    Tactic::Apply(term, span)
                }
            }
            "reflexive" => {
                let span = start.to(self.expect(Tok::Semicolon, "`;` after `reflexive`")?);
                Tactic::Rfl(span)
            }
            "recall" | "assumption" | "construct" | "left" | "right" => {
                let span = start.to(self.expect(Tok::Semicolon, "`;` after the proof step")?);
                match name.as_str() {
                    "recall" | "assumption" => Tactic::Recall(span),
                    "left" => Tactic::Left(span),
                    "right" => Tactic::Right(span),
                    _ => Tactic::Construct(span),
                }
            }
            "reshape" => {
                let ty = self.expr()?;
                let span = start.to(self.expect(Tok::Semicolon, "`;` after the goal type")?);
                Tactic::Reshape(ty, span)
            }
            "derive" => {
                let (name, _) = self.ident("a name after `derive`")?;
                self.expect(Tok::Colon, "`:` and the intermediate statement")?;
                let ty = self.expr()?;
                let proof = self.proof_evidence(
                    "`=>` or a proof block after the intermediate statement",
                    "`;` after the intermediate proof",
                )?;
                Tactic::Derive {
                    name,
                    ty,
                    proof,
                    span: start.to(self.prev_span()),
                }
            }
            "focus" => {
                let steps = self.proof_block()?;
                Tactic::Focus(steps, start.to(self.prev_span()))
            }
            "choose" => {
                let mut branches = alloc::vec![self.proof_block()?];
                if !self.keyword("or") {
                    return Err(ElabError::new(
                        self.span(),
                        "expected `or` and another `choose` branch",
                    ));
                }
                loop {
                    branches.push(self.proof_block()?);
                    if !self.keyword("or") {
                        break;
                    }
                }
                Tactic::Choose(branches, start.to(self.prev_span()))
            }
            "chain" => {
                self.expect(Tok::LBrace, "`{` and the equality steps")?;
                let mut links = Vec::new();
                while !self.eat(&Tok::RBrace) {
                    if !self.keyword("to") {
                        return Err(ElabError::new(
                            self.span(),
                            "expected `to` or `}` in `chain`",
                        ));
                    }
                    let endpoint = self.expr()?;
                    let proof = self.proof_evidence(
                        "`=>` or a proof block after the endpoint",
                        "`;` after the equality proof",
                    )?;
                    links.push(ChainStep { endpoint, proof });
                }
                if links.is_empty() {
                    return Err(ElabError::new(
                        start,
                        "`chain` needs at least one `to` step",
                    ));
                }
                Tactic::Chain(links, start.to(self.prev_span()))
            }
            "contradict" => {
                let end = self.expect(Tok::Semicolon, "`;` after `contradict`")?;
                Tactic::Contradict(start.to(end))
            }
            "rewrite" | "simplify" => {
                let rules = self.list(Tok::Semicolon, "`,` or `;` after a rewrite rule", |p| {
                    let reverse = p.keyword("reverse");
                    Ok(RwRule {
                        reverse,
                        rule: p.expr()?,
                    })
                })?;
                if rules.is_empty() {
                    return Err(ElabError::new(
                        start,
                        format!("`{name}` needs at least one equation"),
                    ));
                }
                let span = start.to(self.prev_span());
                if name == "rewrite" {
                    Tactic::Rw(rules, span)
                } else {
                    Tactic::Simplify(rules, span)
                }
            }
            "split" | "cases" | "induction" => {
                let (var, var_span) = self.ident(&format!("a variable after `{name}`"))?;
                let mut generalizing = Vec::new();
                if self.keyword("generalizing") {
                    generalizing.push(self.ident("a variable after `generalizing`")?);
                    while self.eat(&Tok::Comma) {
                        generalizing.push(self.ident("a variable after `,`")?);
                    }
                }
                let cases = if self.eat(&Tok::Semicolon) {
                    Vec::new()
                } else {
                    self.cases()?
                };
                Tactic::Induction {
                    var,
                    var_span,
                    cases,
                    generalizing,
                    span: start.to(self.prev_span()),
                }
            }
            "decide" => {
                let span = start.to(self.expect(Tok::Semicolon, "`;` after `decide`")?);
                Tactic::Decide(span)
            }
            "ring" => {
                let span = start.to(self.expect(Tok::Semicolon, "`;` after `ring`")?);
                Tactic::Ring(span)
            }
            "omega" => {
                let span = start.to(self.expect(Tok::Semicolon, "`;` after `omega`")?);
                Tactic::Omega(span)
            }
            "search" | "suggest" => {
                let span = start.to(self.expect(Tok::Semicolon, "`;` after `search`")?);
                Tactic::Search(span)
            }
            "simp" => {
                let mut rules = Vec::new();
                if self.eat(&Tok::LBracket) {
                    rules = self.list(Tok::RBracket, "`,` or `]` after a simp rule", |p| {
                        let reverse = p.keyword("reverse");
                        Ok(RwRule {
                            reverse,
                            rule: p.expr()?,
                        })
                    })?;
                }
                let span = start.to(self.expect(Tok::Semicolon, "`;` after `simp`")?);
                Tactic::Simp(rules, span)
            }
            _ => {
                return Err(ElabError::new(
                    start,
                    format!("unknown proof step `{name}`"),
                ));
            }
        })
    }

    fn proof_evidence(&mut self, statement: &str, evidence: &str) -> Result<Expr, ElabError> {
        if self.peek() == &Tok::LBrace {
            let start = self.span();
            let steps = self.proof_block()?;
            return Ok(Expr::By(steps, start.to(self.prev_span())));
        }
        self.expect(Tok::FatArrow, statement)?;
        let proof = self.expr()?;
        self.expect(Tok::Semicolon, evidence)?;
        Ok(proof)
    }

    fn cases(&mut self) -> Result<Vec<Case>, ElabError> {
        self.expect(Tok::LBrace, "`{` for the cases or `;` after the variable")?;
        let mut cases = Vec::new();
        while !self.eat(&Tok::RBrace) {
            let start = self.span();
            if !self.keyword("case") {
                return Err(ElabError::new(start, "expected `case` or `}` in `split`"));
            }
            let (constructor, _) = self.ident("a constructor name after `case`")?;
            let names = if self.eat(&Tok::LParen) {
                self.list(
                    Tok::RParen,
                    "`,` or `)` after a case binder",
                    Self::binding_name,
                )?
            } else {
                Vec::new()
            };
            let tactics = self.proof_block()?;
            cases.push(Case {
                constructor,
                names,
                tactics,
                span: start.to(self.prev_span()),
            });
        }
        Ok(cases)
    }
}

fn binary(op: &str, op_span: Span, left: Expr, right: Expr) -> Expr {
    let span = left.span().to(right.span());
    Expr::App(
        Box::new(Expr::Var(op.into(), op_span)),
        alloc::vec![left, right],
        span,
    )
}

/// `head(args…)` with the operator's span on the whole expression.
fn call(head: &str, op: Span, args: Vec<Expr>) -> Expr {
    let span = args.iter().fold(op, |s, a| {
        let a = a.span();
        Span {
            start: s.start.min(a.start),
            end: s.end.max(a.end),
        }
    });
    Expr::App(Box::new(Expr::Var(head.into(), op)), args, span)
}

/// `n` in unary: `Nat.succ(…(Nat.zero))`.
/// A universe level written as a number.
fn level_number(n: u128, span: Span) -> Result<u32, ElabError> {
    u32::try_from(n).map_err(|_| ElabError::new(span, "universe level is too large"))
}

pub(crate) fn unary(n: u128, span: Span) -> Expr {
    Expr::NatLit(n, span)
}

/// `Nat.succ(…(Nat.zero))`, with `n` successors.
pub(crate) fn successors(n: u128, span: Span) -> Expr {
    let mut nat = Expr::Var("Nat.zero".into(), span);
    for _ in 0..n {
        nat = Expr::App(
            Box::new(Expr::Var("Nat.succ".into(), span)),
            alloc::vec![nat],
            span,
        );
    }
    nat
}

/// With the notation classes, `0` is `Zero.zero`, `1` is `One.one`, and `n` is
/// `OfNat.ofNat(n)`.
pub(crate) fn numeral(n: u128, span: Span) -> Expr {
    match n {
        0 => Expr::Var("Zero.zero".into(), span),
        1 => Expr::Var("One.one".into(), span),
        _ => Expr::App(
            Box::new(Expr::Var("OfNat.ofNat".into(), span)),
            alloc::vec![unary(n, span)],
            span,
        ),
    }
}
