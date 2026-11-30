//! Lexer and parser for `.kxp` proof files.
//!
//! ```text
//! inductive Nat : Type where
//!   | zero : Nat
//!   | succ : Nat → Nat
//!
//! def add (m n : Nat) : Nat := Nat.rec m (fun k ih => Nat.succ ih) n
//!
//! theorem eq_symm {a b : Nat} (h : a = b) : b = a := Eq.rec (Eq.refl a) h
//! ```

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
    /// `@f`: no implicit arguments are inserted for `f`.
    Explicit(String, Span),
    Sort(LevelExpr, Span),
    Hole(Span),
    App(Box<Expr>, Vec<Expr>, Span),
    Lam(Vec<Binder>, Box<Expr>, Span),
    Pi(Vec<Binder>, Box<Expr>, Span),
    Ascribe(Box<Expr>, Box<Expr>, Span),
    /// `a = b`, sugar for `Eq a b`.
    Eq(Box<Expr>, Box<Expr>, Span),
    /// `by tactic…`: a proof built by tactics.
    By(Vec<Tactic>, Span),
}

/// One step of a tactic proof.
#[derive(Clone, Debug)]
pub enum Tactic {
    /// `intro x y`: move binders of the goal into the context.
    Intro(Vec<(String, Span)>, Span),
    /// `exact e`: close the goal with `e`; holes `_` become new goals.
    Exact(Expr, Span),
    /// `apply e`: close the goal with `e` applied to new goals for its premises.
    Apply(Expr, Span),
    /// `rfl`: close `a = a`.
    Rfl(Span),
    /// `rw [h, ← h']`: rewrite with equations, then try `rfl`.
    Rw(Vec<RwRule>, Span),
    /// `induction x with | c args => tactic…`.
    Induction {
        var: String,
        var_span: Span,
        cases: Vec<Case>,
        span: Span,
    },
}

#[derive(Clone, Debug)]
pub struct RwRule {
    /// `← h`: rewrite right to left.
    pub reverse: bool,
    pub rule: Expr,
}

/// `| succ k ih => tactic…`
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
            | Tactic::Rw(_, s)
            | Tactic::Induction { span: s, .. } => *s,
        }
    }
}

const TACTICS: &[&str] = &["intro", "exact", "apply", "rfl", "rw", "induction"];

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
            | Expr::By(_, s) => *s,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclKind {
    Def,
    Theorem,
    Axiom,
    Inductive,
}

#[derive(Clone, Debug)]
pub struct Constructor {
    pub name: String,
    pub ty: Expr,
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
    pub span: Span,
}

// --- Lexer -------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Num(u32),
    LParen,
    RParen,
    LBrace,
    RBrace,
    /// `.{` after a name: universe parameters or arguments.
    DotBrace,
    Colon,
    Assign,
    FatArrow,
    Arrow,
    Forall,
    Fun,
    Bar,
    Comma,
    At,
    Underscore,
    Eq,
    Plus,
    LBracket,
    RBracket,
    Semicolon,
    /// `←` or `<-` (rewrite right to left).
    LeftArrow,
    Eof,
}

struct Lexed {
    tok: Tok,
    span: Span,
    /// 0-based line and column (in characters), for tactic-block layout.
    line: usize,
    col: usize,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '!' | '?') || ('₀'..='₉').contains(&c)
}

fn lex(src: &str) -> Result<Vec<Lexed>, ElabError> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = src.char_indices().collect();
    let mut i = 0;
    let at = |i: usize| chars.get(i).map(|&(_, c)| c);
    let pos = |i: usize| chars.get(i).map(|&(p, _)| p).unwrap_or(src.len());
    // 0-based (line, column) of every character, and one past the end.
    let mut places = Vec::with_capacity(chars.len() + 1);
    let (mut line, mut col) = (0, 0);
    for &(_, c) in &chars {
        places.push((line, col));
        if c == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    places.push((line, col));
    while i < chars.len() {
        let c = chars[i].1;
        let start = pos(i);
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '-' && at(i + 1) == Some('-') {
            while i < chars.len() && chars[i].1 != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && at(i + 1) == Some('-') {
            let mut depth = 0;
            loop {
                match (at(i), at(i + 1)) {
                    (Some('/'), Some('-')) => {
                        depth += 1;
                        i += 2;
                    }
                    (Some('-'), Some('/')) => {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    }
                    (Some(_), _) => i += 1,
                    (None, _) => {
                        return Err(ElabError::new(
                            Span {
                                start,
                                end: src.len(),
                            },
                            "unterminated block comment `/- … -/`",
                        ));
                    }
                }
            }
            continue;
        }
        let (tok, len) = match c {
            '(' => (Tok::LParen, 1),
            ')' => (Tok::RParen, 1),
            '{' => (Tok::LBrace, 1),
            '}' => (Tok::RBrace, 1),
            ',' => (Tok::Comma, 1),
            '@' => (Tok::At, 1),
            '|' => (Tok::Bar, 1),
            '+' => (Tok::Plus, 1),
            '[' => (Tok::LBracket, 1),
            ']' => (Tok::RBracket, 1),
            ';' => (Tok::Semicolon, 1),
            '←' => (Tok::LeftArrow, 1),
            '<' if at(i + 1) == Some('-') => (Tok::LeftArrow, 2),
            '→' => (Tok::Arrow, 1),
            '∀' => (Tok::Forall, 1),
            'λ' => (Tok::Fun, 1),
            '↦' => (Tok::FatArrow, 1),
            ':' if at(i + 1) == Some('=') => (Tok::Assign, 2),
            ':' => (Tok::Colon, 1),
            '=' if at(i + 1) == Some('>') => (Tok::FatArrow, 2),
            '=' => (Tok::Eq, 1),
            '-' if at(i + 1) == Some('>') => (Tok::Arrow, 2),
            '.' if at(i + 1) == Some('{') => (Tok::DotBrace, 2),
            c if c.is_ascii_digit() => {
                let mut j = i;
                while at(j).is_some_and(|d| d.is_ascii_digit()) {
                    j += 1;
                }
                let text: String = chars[i..j].iter().map(|&(_, c)| c).collect();
                let n = text.parse().map_err(|_| {
                    ElabError::new(
                        Span { start, end: pos(j) },
                        format!("number `{text}` is too large"),
                    )
                })?;
                (Tok::Num(n), j - i)
            }
            c if is_ident_start(c) => {
                let mut j = i + 1;
                loop {
                    match at(j) {
                        Some(d) if is_ident_continue(d) => j += 1,
                        // `Nat.succ` is one name, but `Eq.{u}` stops before `.{`.
                        Some('.') if at(j + 1).is_some_and(is_ident_start) => j += 1,
                        _ => break,
                    }
                }
                let text: String = chars[i..j].iter().map(|&(_, c)| c).collect();
                let tok = match text.as_str() {
                    "_" => Tok::Underscore,
                    "fun" => Tok::Fun,
                    "forall" => Tok::Forall,
                    _ => Tok::Ident(text),
                };
                (tok, j - i)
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
        let (line, col) = places[i];
        i += len;
        out.push(Lexed {
            tok,
            span: Span { start, end: pos(i) },
            line,
            col,
        });
    }
    let (line, _) = places[chars.len()];
    out.push(Lexed {
        tok: Tok::Eof,
        span: Span {
            start: src.len(),
            end: src.len(),
        },
        // Below every block, so layout always ends at end of file.
        line: line + 1,
        col: 0,
    });
    Ok(out)
}

// --- Parser ------------------------------------------------------------------

const KEYWORDS: &[&str] = &[
    "def",
    "theorem",
    "axiom",
    "inductive",
    "where",
    "by",
    "with",
];

struct Parser {
    toks: Vec<Lexed>,
    pos: usize,
    /// Column of the enclosing tactic block: a token starting a line at or
    /// before it ends the expression being parsed.
    layout: Option<usize>,
}

pub fn parse(src: &str) -> Result<Vec<Decl>, ElabError> {
    let mut p = Parser {
        toks: lex(src)?,
        pos: 0,
        layout: None,
    };
    let mut decls = Vec::new();
    while p.peek() != &Tok::Eof {
        decls.push(p.decl()?);
    }
    Ok(decls)
}

impl Parser {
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

    fn is_keyword(&self, word: &str) -> bool {
        matches!(self.peek(), Tok::Ident(w) if w == word)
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

    fn decl(&mut self) -> Result<Decl, ElabError> {
        let start = self.span();
        let kind = match self.peek() {
            Tok::Ident(w) if w == "def" => DeclKind::Def,
            Tok::Ident(w) if w == "theorem" => DeclKind::Theorem,
            Tok::Ident(w) if w == "axiom" => DeclKind::Axiom,
            Tok::Ident(w) if w == "inductive" => DeclKind::Inductive,
            _ => {
                return Err(ElabError::new(
                    self.span(),
                    "expected a declaration: `inductive`, `def`, `theorem` or `axiom`",
                ));
            }
        };
        self.bump();
        let (name, _) = self.ident("a name")?;
        let mut universe_params = Vec::new();
        if self.eat(&Tok::DotBrace) {
            loop {
                universe_params.push(self.ident("a universe parameter")?.0);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RBrace, "`}` after universe parameters")?;
        }
        let binders = self.binders()?;
        let ty = if kind == DeclKind::Inductive && !self.eq_tok(&Tok::Colon) {
            Expr::Sort(LevelExpr::Num(1), self.span())
        } else {
            self.expect(Tok::Colon, "`:` and a type")?;
            self.expr()?
        };
        let mut body = None;
        let mut constructors = Vec::new();
        match kind {
            DeclKind::Def | DeclKind::Theorem => {
                self.expect(Tok::Assign, "`:=` and a body")?;
                body = Some(self.expr()?);
            }
            DeclKind::Axiom => {}
            DeclKind::Inductive => {
                if !self.is_keyword("where") {
                    return Err(ElabError::new(
                        self.span(),
                        "expected `where` and constructors",
                    ));
                }
                self.bump();
                while self.eat(&Tok::Bar) {
                    let (ctor, span) = self.ident("a constructor name")?;
                    self.expect(Tok::Colon, "`:` and the constructor's type")?;
                    let ty = self.expr()?;
                    constructors.push(Constructor {
                        name: format!("{name}.{ctor}"),
                        span: span.to(ty.span()),
                        ty,
                    });
                }
            }
        }
        Ok(Decl {
            kind,
            name,
            universe_params,
            binders,
            ty,
            body,
            constructors,
            span: start.to(self.prev_span()),
        })
    }

    fn eq_tok(&self, tok: &Tok) -> bool {
        self.peek() == tok
    }

    /// `(a b : A)`, `{a : A}` groups, as long as they come.
    fn binders(&mut self) -> Result<Vec<Binder>, ElabError> {
        let mut out = Vec::new();
        loop {
            let (icit, close) = match self.peek() {
                Tok::LParen => (Icit::Explicit, Tok::RParen),
                Tok::LBrace => (Icit::Implicit, Tok::RBrace),
                _ => return Ok(out),
            };
            let start = self.bump();
            let mut names = Vec::new();
            while let Tok::Ident(_) | Tok::Underscore = self.peek() {
                let span = self.span();
                let name = match self.peek().clone() {
                    Tok::Ident(n) => n,
                    _ => "_".into(),
                };
                self.bump();
                names.push((name, span));
            }
            if names.is_empty() {
                return Err(ElabError::new(self.span(), "expected binder names"));
            }
            self.expect(Tok::Colon, "`:` and the binder's type")?;
            let ty = self.expr()?;
            let end = self.expect(close, "the closing bracket of the binder")?;
            for (name, _) in names {
                out.push(Binder {
                    name,
                    icit,
                    ty: Some(ty.clone()),
                    span: start.to(end),
                });
            }
        }
    }

    fn expr(&mut self) -> Result<Expr, ElabError> {
        let start = self.span();
        match self.peek() {
            Tok::Fun => {
                self.bump();
                let binders = self.lambda_binders()?;
                self.expect(Tok::FatArrow, "`=>`")?;
                let body = self.expr()?;
                let span = start.to(body.span());
                Ok(Expr::Lam(binders, Box::new(body), span))
            }
            Tok::Forall => {
                self.bump();
                let mut binders = self.binders()?;
                if binders.is_empty() {
                    binders = self.lambda_binders()?;
                    if self.eat(&Tok::Colon) {
                        let ty = self.expr_no_comma()?;
                        for b in &mut binders {
                            b.ty = Some(ty.clone());
                        }
                    }
                }
                self.expect(Tok::Comma, "`,` after the binders of `∀`")?;
                let body = self.expr()?;
                let span = start.to(body.span());
                Ok(Expr::Pi(binders, Box::new(body), span))
            }
            Tok::Ident(w) if w == "by" => {
                self.bump();
                if self.peek() == &Tok::Eof {
                    return Err(ElabError::new(self.span(), "expected tactics after `by`"));
                }
                let tactics = self.tactic_block()?;
                Ok(Expr::By(tactics, start.to(self.prev_span())))
            }
            _ => self.arrow(),
        }
    }

    fn first_on_line(&self) -> bool {
        self.pos == 0 || self.toks[self.pos].line != self.toks[self.pos - 1].line
    }

    /// A token that starts a line at or left of the current tactic block ends
    /// whatever is being parsed inside that block.
    fn ends_block(&self) -> bool {
        self.layout
            .is_some_and(|col| self.first_on_line() && self.toks[self.pos].col <= col)
    }

    /// Tactics separated by `;` or written one per line at the same column.
    fn tactic_block(&mut self) -> Result<Vec<Tactic>, ElabError> {
        let saved = self.layout;
        let col = self.toks[self.pos].col;
        let mut tactics = Vec::new();
        loop {
            self.layout = Some(col);
            let tactic = self.tactic();
            let tactic = match tactic {
                Ok(t) => t,
                Err(e) => {
                    self.layout = saved;
                    return Err(e);
                }
            };
            tactics.push(tactic);
            if self.eat(&Tok::Semicolon) {
                continue;
            }
            let next = &self.toks[self.pos];
            let continues = !matches!(
                next.tok,
                Tok::Eof | Tok::Bar | Tok::Comma | Tok::RParen | Tok::RBracket | Tok::RBrace
            ) && self.first_on_line()
                && next.col == col
                && !matches!(&next.tok, Tok::Ident(w) if KEYWORDS.contains(&w.as_str()));
            if !continues {
                break;
            }
        }
        self.layout = saved;
        Ok(tactics)
    }

    fn tactic(&mut self) -> Result<Tactic, ElabError> {
        let start = self.span();
        let column = self.toks[self.pos].col;
        let name = match self.peek().clone() {
            Tok::Ident(name) => name,
            _ => return Err(ElabError::new(start, "expected a tactic")),
        };
        if !TACTICS.contains(&name.as_str()) {
            return Err(ElabError::new(
                start,
                format!(
                    "unknown tactic `{name}` (available: {})",
                    TACTICS.join(", ")
                ),
            ));
        }
        self.bump();
        Ok(match name.as_str() {
            "intro" => {
                let names = self.names_until(|_| false);
                Tactic::Intro(names, start.to(self.prev_span()))
            }
            "exact" => {
                if self.ends_block() {
                    return Err(ElabError::new(self.span(), "expected a term after `exact`"));
                }
                let e = self.expr()?;
                Tactic::Exact(e, start.to(self.prev_span()))
            }
            "apply" => {
                if self.ends_block() {
                    return Err(ElabError::new(self.span(), "expected a term after `apply`"));
                }
                let e = self.expr()?;
                Tactic::Apply(e, start.to(self.prev_span()))
            }
            "rfl" => Tactic::Rfl(start),
            "rw" => {
                self.expect(Tok::LBracket, "`[` and the equations to rewrite with")?;
                let mut rules = Vec::new();
                loop {
                    let reverse = self.eat(&Tok::LeftArrow);
                    rules.push(RwRule {
                        reverse,
                        rule: self.expr()?,
                    });
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RBracket, "`]`")?;
                Tactic::Rw(rules, start.to(self.prev_span()))
            }
            _ => {
                let (var, var_span) = self.ident("the variable to do induction on")?;
                let mut cases = Vec::new();
                if self.is_keyword("with") {
                    self.bump();
                    let case_column = self.toks[self.pos].col;
                    if self.peek() != &Tok::Bar || (self.first_on_line() && case_column < column) {
                        return Err(ElabError::new(
                            self.span(),
                            "expected an induction case after `with`",
                        ));
                    }
                    while self.peek() == &Tok::Bar
                        && (!self.first_on_line() || self.toks[self.pos].col == case_column)
                    {
                        self.bump();
                        let case_start = self.prev_span();
                        let (constructor, _) = self.ident("a constructor name")?;
                        let names = self.names_until(|t| t == &Tok::FatArrow);
                        self.expect(Tok::FatArrow, "`=>` and the tactics for this case")?;
                        let tactics = self.tactic_block()?;
                        cases.push(Case {
                            constructor,
                            names,
                            tactics,
                            span: case_start.to(self.prev_span()),
                        });
                    }
                }
                Tactic::Induction {
                    var,
                    var_span,
                    cases,
                    span: start.to(self.prev_span()),
                }
            }
        })
    }

    /// Names (or `_`) on the current tactic line, stopping at `stop`.
    fn names_until(&mut self, stop: impl Fn(&Tok) -> bool) -> Vec<(String, Span)> {
        let mut names = Vec::new();
        while !self.ends_block() && !stop(self.peek()) {
            let name = match self.peek().clone() {
                Tok::Ident(n) if !KEYWORDS.contains(&n.as_str()) => n,
                Tok::Underscore => "_".into(),
                _ => break,
            };
            names.push((name, self.bump()));
        }
        names
    }

    /// The type in `∀ x y : A, B` stops before the comma.
    fn expr_no_comma(&mut self) -> Result<Expr, ElabError> {
        self.arrow()
    }

    /// Plain names and `(x : A)` groups after `fun`.
    fn lambda_binders(&mut self) -> Result<Vec<Binder>, ElabError> {
        let mut out = Vec::new();
        loop {
            match self.peek().clone() {
                Tok::Ident(name) => {
                    let span = self.bump();
                    out.push(Binder {
                        name,
                        icit: Icit::Explicit,
                        ty: None,
                        span,
                    });
                }
                Tok::Underscore => {
                    let span = self.bump();
                    out.push(Binder {
                        name: "_".into(),
                        icit: Icit::Explicit,
                        ty: None,
                        span,
                    });
                }
                Tok::LParen | Tok::LBrace => out.extend(self.binders()?),
                _ => break,
            }
        }
        if out.is_empty() {
            return Err(ElabError::new(self.span(), "expected binder names"));
        }
        Ok(out)
    }

    /// `A → B` (right-associative); `(x : A) → B` binds `x`.
    fn arrow(&mut self) -> Result<Expr, ElabError> {
        if self.peek() == &Tok::LBrace {
            let binders = self.binders()?;
            self.expect(Tok::Arrow, "`→` after an implicit binder")?;
            let body = self.arrow()?;
            let span = binders[0].span.to(body.span());
            return Ok(Expr::Pi(binders, Box::new(body), span));
        }
        let lhs = self.equality()?;
        if !self.eat(&Tok::Arrow) {
            return Ok(lhs);
        }
        let rhs = self.arrow()?;
        let span = lhs.span().to(rhs.span());
        let binders = match &lhs {
            // `(x y : A) → B`: the parenthesized ascription names its binders.
            Expr::Ascribe(inner, ty, _) if self.as_names(inner).is_some() => self
                .as_names(inner)
                .unwrap()
                .into_iter()
                .map(|(name, span)| Binder {
                    name,
                    icit: Icit::Explicit,
                    ty: Some((**ty).clone()),
                    span,
                })
                .collect(),
            _ => alloc::vec![Binder {
                name: "_".into(),
                icit: Icit::Explicit,
                ty: Some(lhs.clone()),
                span: lhs.span(),
            }],
        };
        Ok(Expr::Pi(binders, Box::new(rhs), span))
    }

    fn as_names(&self, e: &Expr) -> Option<Vec<(String, Span)>> {
        match e {
            Expr::Var(name, span) if !name.contains('.') => {
                Some(alloc::vec![(name.clone(), *span)])
            }
            Expr::App(head, args, _) => {
                let mut names = self.as_names(head)?;
                for arg in args {
                    names.extend(self.as_names(arg)?);
                }
                Some(names)
            }
            _ => None,
        }
    }

    fn equality(&mut self) -> Result<Expr, ElabError> {
        let lhs = self.application()?;
        if !self.eat(&Tok::Eq) {
            return Ok(lhs);
        }
        let rhs = self.application()?;
        let span = lhs.span().to(rhs.span());
        Ok(Expr::Eq(Box::new(lhs), Box::new(rhs), span))
    }

    fn application(&mut self) -> Result<Expr, ElabError> {
        let head = self.atom()?;
        let mut args = Vec::new();
        while self.starts_atom() {
            args.push(self.atom()?);
        }
        if args.is_empty() {
            return Ok(head);
        }
        let span = head.span().to(args.last().unwrap().span());
        Ok(Expr::App(Box::new(head), args, span))
    }

    fn starts_atom(&self) -> bool {
        if self.ends_block() {
            return false;
        }
        match self.peek() {
            Tok::Ident(w) => !KEYWORDS.contains(&w.as_str()),
            Tok::LParen | Tok::Underscore | Tok::At | Tok::Fun => true,
            _ => false,
        }
    }

    fn atom(&mut self) -> Result<Expr, ElabError> {
        let start = self.span();
        match self.peek().clone() {
            Tok::Ident(w) if w == "Prop" => {
                self.bump();
                Ok(Expr::Sort(LevelExpr::Num(0), start))
            }
            Tok::Ident(w) if w == "Type" || w == "Sort" => {
                self.bump();
                let level = if self.starts_level() {
                    self.level_atom()?
                } else {
                    LevelExpr::Num(0)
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
            Tok::At => {
                self.bump();
                let (name, span) = self.ident("a name after `@`")?;
                Ok(Expr::Explicit(name, start.to(span)))
            }
            Tok::Underscore => {
                self.bump();
                Ok(Expr::Hole(start))
            }
            Tok::Fun => self.expr(),
            Tok::LParen => {
                self.bump();
                let inner = self.expr()?;
                if self.eat(&Tok::Colon) {
                    let ty = self.expr()?;
                    let end = self.expect(Tok::RParen, "`)`")?;
                    return Ok(Expr::Ascribe(Box::new(inner), Box::new(ty), start.to(end)));
                }
                self.expect(Tok::RParen, "`)`")?;
                Ok(inner)
            }
            _ => Err(ElabError::new(self.span(), "expected an expression")),
        }
    }

    fn starts_level(&self) -> bool {
        matches!(self.peek(), Tok::Num(_) | Tok::LParen)
            || matches!(self.peek(), Tok::Ident(w) if !KEYWORDS.contains(&w.as_str()) && w != "Prop" && w != "Type" && w != "Sort")
    }

    fn level_atom(&mut self) -> Result<LevelExpr, ElabError> {
        match self.peek().clone() {
            Tok::Num(n) => {
                self.bump();
                Ok(LevelExpr::Num(n))
            }
            Tok::Ident(name) => {
                let span = self.bump();
                Ok(LevelExpr::Param(name, span))
            }
            Tok::LParen => {
                self.bump();
                let level = self.level()?;
                self.expect(Tok::RParen, "`)`")?;
                Ok(level)
            }
            _ => Err(ElabError::new(self.span(), "expected a universe level")),
        }
    }

    fn level(&mut self) -> Result<LevelExpr, ElabError> {
        if let Tok::Ident(w) = self.peek().clone()
            && (w == "max" || w == "imax")
        {
            self.bump();
            let a = self.level_atom()?;
            let b = self.level_atom()?;
            return Ok(if w == "max" {
                LevelExpr::Max(Box::new(a), Box::new(b))
            } else {
                LevelExpr::IMax(Box::new(a), Box::new(b))
            });
        }
        let base = self.level_atom()?;
        if self.eat(&Tok::Plus) {
            match self.peek().clone() {
                Tok::Num(n) => {
                    self.bump();
                    Ok(LevelExpr::Succ(Box::new(base), n))
                }
                _ => Err(ElabError::new(self.span(), "expected a number after `+`")),
            }
        } else {
            Ok(base)
        }
    }
}
