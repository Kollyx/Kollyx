use crate::ast::*;
use crate::diag::{Diagnostic, Span, suggest_closest};
use crate::doc::{DocComment, extract_doc_comments};
use crate::lexer::{Lexer, StrPart, Token, TokenKind};
use std::collections::BTreeMap;

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    file: String,
    src: String,
    docs: Vec<DocComment>,
    attached: BTreeMap<usize, String>,
    module_doc: Option<String>,
    allows: Vec<AllowDirective>,
    allow_struct_lit: bool,
}

impl Parser {
    pub fn new(tokens: Vec<Token>, file: impl Into<String>) -> Self {
        Self {
            tokens,
            pos: 0,
            file: file.into(),
            src: String::new(),
            docs: Vec::new(),
            attached: BTreeMap::new(),
            module_doc: None,
            allows: Vec::new(),
            allow_struct_lit: true,
        }
    }

    /// Enables docstring tracking by scanning `src` for `///`, `//!`, and `/** */` comments.
    pub fn with_source(mut self, src: &str) -> Self {
        self.docs = extract_doc_comments(src);
        let inner: Vec<String> = self
            .docs
            .iter()
            .filter(|d| d.inner)
            .map(|d| d.text.clone())
            .collect();
        if !inner.is_empty() {
            self.module_doc = Some(inner.join("\n\n"));
        }
        self.src = src.to_string();
        self
    }

    /// Attaches the docstring that ends right before byte offset `start` (only whitespace between).
    fn attach_doc(&mut self, start: usize) {
        if self.docs.is_empty() || self.attached.contains_key(&start) {
            return;
        }
        let found = self
            .docs
            .iter()
            .find(|d| {
                !d.inner
                    && d.span.end <= start
                    && self
                        .src
                        .get(d.span.end..start)
                        .map(|gap| gap.trim().is_empty())
                        .unwrap_or(false)
            })
            .map(|d| d.text.clone());
        if let Some(text) = found {
            self.attached.insert(start, text);
        }
    }

    pub fn parse_program(&mut self) -> Result<Program, Diagnostic> {
        let mut statements = Vec::new();
        while !self.at_eof() {
            statements.push(self.parse_stmt()?);
        }
        Ok(Program {
            statements,
            docs: std::mem::take(&mut self.attached),
            module_doc: self.module_doc.clone(),
            allows: std::mem::take(&mut self.allows),
        })
    }

    fn parse_leading_allows(&mut self) -> Result<Vec<(Vec<String>, Span)>, Diagnostic> {
        let mut attrs = Vec::new();
        while matches!(&self.current().kind, TokenKind::AtIdent(name) if name == "allow")
            && self.peek_kind(1) == Some(&TokenKind::LParen)
        {
            let start = self.advance().span; // @allow
            self.advance(); // (
            let mut codes = Vec::new();
            while !self.check(&TokenKind::RParen) && !self.at_eof() {
                let code = match &self.current().kind {
                    TokenKind::Ident(s) | TokenKind::StringLit(s) => {
                        let c = s.trim().to_uppercase();
                        self.advance();
                        c
                    }
                    _ => {
                        return Err(Diagnostic::error(
                            "E0101",
                            &self.file,
                            self.current().span,
                            "expected warning code in `@allow(...)`",
                        )
                        .with_hint("example: `@allow(W0402)` or `@allow(W0401, L201)`"));
                    }
                };
                if !code.is_empty() {
                    codes.push(code);
                }
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            let end = self
                .expect(&TokenKind::RParen, "expected `)` after `@allow(...)`")?
                .span;
            if codes.is_empty() {
                return Err(Diagnostic::error(
                    "E0101",
                    &self.file,
                    start.merge(end),
                    "`@allow(...)` requires at least one warning code",
                ));
            }
            attrs.push((codes, start.merge(end)));
        }
        Ok(attrs)
    }

    fn record_allows(&mut self, pending: Vec<(Vec<String>, Span)>, target_start: Span) {
        if pending.is_empty() {
            return;
        }
        let target_end = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(target_start);
        let target_span = target_start.merge(target_end);
        for (codes, attr_span) in pending {
            self.allows.push(AllowDirective {
                codes,
                attr_span,
                target_span,
            });
        }
    }

    fn parse_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let pending_allows = self.parse_leading_allows()?;
        if !pending_allows.is_empty() && self.at_eof() {
            return Err(self.error_here("expected a block or statement after `@allow(...)`"));
        }
        let target_start = self.current().span;
        self.attach_doc(target_start.start);
        let stmt = match &self.current().kind {
            TokenKind::Import => self.parse_import().map(Stmt::Import),
            TokenKind::Prelude => self.parse_prelude().map(Stmt::Prelude),
            TokenKind::AtIdent(name) if name == "formal" => self.parse_formal().map(Stmt::Formal),
            TokenKind::AtIdent(name) if name == "verify" || name == "check_eq" => {
                self.parse_verify().map(Stmt::Verify)
            }
            TokenKind::AtIdent(name) if name == "package" => self.parse_package().map(Stmt::Package),
            TokenKind::Ident(name) if name == "package" => self.parse_package().map(Stmt::Package),
            TokenKind::Ident(name) if name == "dependencies" || name == "deps" => {
                self.parse_dependencies().map(Stmt::Dependencies)
            }
            TokenKind::Ident(name) if name == "verify" || name == "check_eq" => {
                self.parse_verify().map(Stmt::Verify)
            }
            TokenKind::Ident(name) if name == "pub" => self.parse_pub_stmt(),
            TokenKind::Ident(name) if name == "fn" => self.parse_fn_decl(false).map(Stmt::FnDef),
            TokenKind::Ident(name) if name == "macro" => self.parse_macro_decl(false).map(Stmt::MacroDef),
            TokenKind::Ident(name) if name == "template" && !self.is_call_stmt_ahead() => {
                self.parse_template_decl(false).map(Stmt::TemplateDef)
            }
            TokenKind::Ident(name) if name == "struct" => {
                self.parse_struct_decl(false).map(Stmt::StructDef)
            }
            TokenKind::Ident(name) if name == "enum" => {
                self.parse_enum_decl(false).map(Stmt::EnumDef)
            }
            TokenKind::Ident(name) if name == "trait" => {
                self.parse_trait_decl(false).map(Stmt::TraitDef)
            }
            TokenKind::Ident(name) if name == "impl" => {
                self.parse_impl_decl(false).map(Stmt::ImplDef)
            }
            TokenKind::Ident(name) if name == "profile" => {
                self.parse_profile_decl(false).map(Stmt::ProfileDef)
            }
            TokenKind::Ident(name) if name == "return" => self.parse_return_stmt(),
            TokenKind::Ident(name) if name == "let" && self.is_let_ahead() => {
                self.parse_let_decl(false).map(Stmt::VarDecl)
            }
            TokenKind::Ident(_) if self.is_call_stmt_ahead() => {
                self.parse_call_stmt().map(Stmt::Call)
            }
            TokenKind::AtIdent(_) => self.parse_var_decl().map(Stmt::VarDecl),
            TokenKind::Sources => self.parse_sources().map(Stmt::Sources),
            TokenKind::Ident(name) if name == "data" && !self.is_call_stmt_ahead() => {
                self.parse_data_block().map(Stmt::Data)
            }
            TokenKind::Ident(name) if name == "compute" && !self.is_call_stmt_ahead() => {
                self.parse_compute_block().map(Stmt::Compute)
            }
            TokenKind::Paper
            | TokenKind::Extract
            | TokenKind::Anthology
            | TokenKind::Exam
            | TokenKind::Slides
            | TokenKind::Atlas => self.parse_target().map(Stmt::Target),
            TokenKind::For => self.parse_for().map(Stmt::For),
            TokenKind::If => self.parse_if().map(Stmt::If),
            TokenKind::Ident(name) if name == "when" => self.parse_when().map(Stmt::When),
            TokenKind::Ident(name) if name == "match" && !self.is_call_stmt_ahead() => {
                self.parse_match().map(Stmt::Match)
            }
            TokenKind::Ident(bad_kw) => {
                let top_keywords = [
                    "import", "prelude", "sources", "paper", "extract", "anthology", "exam", "slides", "atlas", "for", "if",
                    "pub", "fn", "macro", "template", "struct", "enum", "let",
                ];
                let mut diag = self.error_here(format!(
                    "unexpected identifier `{}` at top level",
                    bad_kw
                ));
                if let Some(closest) = suggest_closest(bad_kw, top_keywords) {
                    diag = diag
                        .with_label(format!("unknown top-level keyword `{}`", bad_kw))
                        .with_hint(format!("did you mean `{}`?", closest));
                } else {
                    diag = diag.with_hint(
                        "expected `import`, `prelude`, `@var = ...;`, `@formal`, `sources`, `paper`, `extract`, `anthology`, `exam`, `for`, or `if`",
                    );
                }
                Err(diag)
            }
            _ => Err(self.error_here("expected top-level statement (`import`, `prelude`, `@var`, `@formal`, `sources`, `paper`, `extract`, `anthology`, `exam`, `for`, or `if`)")),
        }?;
        self.record_allows(pending_allows, target_start);
        Ok(stmt)
    }

    fn parse_import(&mut self) -> Result<ImportStmt, Diagnostic> {
        let start = self.advance().span;
        if self.eat(&TokenKind::LBrace) {
            let mut items = Vec::new();
            while !self.check(&TokenKind::RBrace) && !self.at_eof() {
                let item_start = self.current().span;
                let name = self.expect_ident("expected symbol name in selective import list")?;
                let alias = if self.eat(&TokenKind::As) {
                    Some(self.expect_ident("expected alias identifier after `as`")?)
                } else {
                    None
                };
                let item_span = item_start.merge(self.tokens[self.pos.saturating_sub(1)].span);
                items.push(ImportItem {
                    name,
                    alias,
                    span: item_span,
                });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(
                &TokenKind::RBrace,
                "expected `}` after selective import list",
            )?;
            let from_ok = matches!(&self.current().kind, TokenKind::Ident(w) if w == "from");
            if !from_ok {
                return Err(self
                    .error_here("expected `from` after selective import list")
                    .with_hint("syntax: `import { a, b } from \"module\";`"));
            }
            self.advance();
            let path = self.expect_string("expected module path string after `from`")?;
            let end = self
                .expect(&TokenKind::Semi, "expected `;` after import statement")?
                .span;
            return Ok(ImportStmt {
                path,
                alias: None,
                items,
                span: start.merge(end),
            });
        }
        let path = self.expect_string("expected import file path string")?;
        let alias = if self.eat(&TokenKind::As) {
            Some(self.expect_ident("expected alias identifier after `as`")?)
        } else {
            None
        };
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after import statement")?
            .span;
        Ok(ImportStmt {
            path,
            alias,
            items: Vec::new(),
            span: start.merge(end),
        })
    }

    fn parse_prelude(&mut self) -> Result<PreludeBlock, Diagnostic> {
        let start = self.advance().span;
        let name = if let TokenKind::Ident(_) = self.current().kind {
            self.expect_ident("expected prelude name")?
        } else {
            "default".to_string()
        };
        let tok = self.advance();
        let raw_tex = match tok.kind {
            TokenKind::RawTex(tex) => tex,
            _ => {
                return Err(Diagnostic::error(
                    "E0101",
                    &self.file,
                    tok.span,
                    "expected ```tex ... ``` block in prelude declaration",
                ));
            }
        };
        Ok(PreludeBlock {
            name,
            raw_tex,
            span: start.merge(tok.span),
        })
    }

    fn parse_var_decl(&mut self) -> Result<VarDecl, Diagnostic> {
        let tok = self.advance();
        let start = tok.span;
        let name = match tok.kind {
            TokenKind::AtIdent(n) => n,
            _ => unreachable!(),
        };
        self.expect(
            &TokenKind::Assign,
            "expected `=` after variable declaration",
        )?;
        let value = self.parse_expr()?;
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after variable declaration")?
            .span;
        Ok(VarDecl {
            name,
            value,
            is_const: false,
            is_pub: false,
            span: start.merge(end),
        })
    }

    /// `let` followed by `name =` (so `let` stays usable as a property key or identifier).
    fn is_let_ahead(&self) -> bool {
        matches!(self.peek_kind(1), Some(TokenKind::Ident(_)))
            && self.peek_kind(2) == Some(&TokenKind::Assign)
    }

    /// `let name = expr;`
    fn parse_let_decl(&mut self, is_pub: bool) -> Result<VarDecl, Diagnostic> {
        let start = self.advance().span; // let
        let name = self.expect_ident("expected constant name after `let`")?;
        self.expect(&TokenKind::Assign, "expected `=` after constant name")?;
        let value = self.parse_expr()?;
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after `let` declaration")?
            .span;
        Ok(VarDecl {
            name,
            value,
            is_const: true,
            is_pub,
            span: start.merge(end),
        })
    }

    fn parse_pub_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let pub_span = self.advance().span;
        match &self.current().kind {
            TokenKind::Ident(name) if name == "fn" => {
                let mut f = self.parse_fn_decl(true)?;
                f.span = pub_span.merge(f.span);
                Ok(Stmt::FnDef(f))
            }
            TokenKind::Ident(name) if name == "macro" => {
                let mut m = self.parse_macro_decl(true)?;
                m.span = pub_span.merge(m.span);
                Ok(Stmt::MacroDef(m))
            }
            TokenKind::Ident(name) if name == "template" && !self.is_call_stmt_ahead() => {
                let mut t = self.parse_template_decl(true)?;
                t.span = pub_span.merge(t.span);
                Ok(Stmt::TemplateDef(t))
            }
            TokenKind::Ident(name) if name == "let" && self.is_let_ahead() => {
                let mut v = self.parse_let_decl(true)?;
                v.span = pub_span.merge(v.span);
                Ok(Stmt::VarDecl(v))
            }
            TokenKind::Ident(name) if name == "struct" => {
                let mut s = self.parse_struct_decl(true)?;
                s.span = pub_span.merge(s.span);
                Ok(Stmt::StructDef(s))
            }
            TokenKind::Ident(name) if name == "enum" => {
                let mut e = self.parse_enum_decl(true)?;
                e.span = pub_span.merge(e.span);
                Ok(Stmt::EnumDef(e))
            }
            TokenKind::Ident(name) if name == "trait" => {
                let mut t = self.parse_trait_decl(true)?;
                t.span = pub_span.merge(t.span);
                Ok(Stmt::TraitDef(t))
            }
            TokenKind::Ident(name) if name == "impl" => {
                let mut i = self.parse_impl_decl(true)?;
                i.span = pub_span.merge(i.span);
                Ok(Stmt::ImplDef(i))
            }
            TokenKind::Ident(name) if name == "profile" => {
                let mut p = self.parse_profile_decl(true)?;
                p.span = pub_span.merge(p.span);
                Ok(Stmt::ProfileDef(p))
            }
            _ => Err(self
                .error_here("expected `fn`, `template`, `macro`, `struct`, `enum`, or `let` after `pub`")
                .with_hint("example: `pub fn helper(x: int) { ... }` or `pub struct Author { name: string; }`")),
        }
    }

    /// Parses the `${...}` pieces of an interpolated string into expressions.
    fn parse_interp_string(&self, parts: Vec<StrPart>, span: Span) -> Result<Expr, Diagnostic> {
        let mut out = Vec::with_capacity(parts.len());
        for part in parts {
            match part {
                StrPart::Lit(s) => out.push(InterpPart::Lit(s)),
                StrPart::Code { src, offset } => {
                    let code_span = Span::new(offset.saturating_sub(2), offset + src.len() + 1);
                    if src.trim().is_empty() {
                        return Err(Diagnostic::error(
                            "E0110",
                            &self.file,
                            code_span,
                            "empty `${}` interpolation",
                        )
                        .with_hint(
                            "write an expression inside, e.g. `${year}` or `${build.date}`",
                        ));
                    }
                    let mut tokens =
                        Lexer::new(&src, self.file.clone())
                            .tokenize()
                            .map_err(|mut d| {
                                d.span = Span::new(d.span.start + offset, d.span.end + offset);
                                d
                            })?;
                    for t in &mut tokens {
                        t.span = Span::new(t.span.start + offset, t.span.end + offset);
                    }
                    let mut sub = Parser::new(tokens, self.file.clone());
                    let expr = sub.parse_expr()?;
                    if !sub.at_eof() {
                        return Err(Diagnostic::error(
                            "E0110",
                            &self.file,
                            sub.current().span,
                            "unexpected tokens after the expression in `${...}`",
                        )
                        .with_hint(
                            "an interpolation holds a single expression, e.g. `${\"v\" + version}`",
                        ));
                    }
                    out.push(InterpPart::Expr(expr));
                }
            }
        }
        Ok(Expr::Interp(out, span))
    }

    fn parse_formal(&mut self) -> Result<FormalDecl, Diagnostic> {
        let start = self.advance().span; // @formal
        let name = self.expect_ident("expected identifier after `@formal`")?;
        self.expect(&TokenKind::LBrace, "expected `{` to open `@formal` block")?;
        let mut properties = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            properties.push(self.parse_kv_pair()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `@formal` block")?
            .span;
        Ok(FormalDecl {
            name,
            properties,
            span: start.merge(end),
        })
    }

    fn parse_package(&mut self) -> Result<PackageDecl, Diagnostic> {
        let start = self.advance().span;
        let name = match self.current().kind.clone() {
            TokenKind::Ident(_) => self.expect_ident("expected package name after `package`")?,
            TokenKind::StringLit(_) => {
                self.expect_string("expected package name string after `package`")?
            }
            TokenKind::AtIdent(scope) => {
                self.advance();
                self.expect(
                    &TokenKind::Slash,
                    "expected `/` after `@scope` in package name",
                )?;
                let pkg = self.expect_ident("expected package name after `@scope/`")?;
                format!("@{scope}/{pkg}")
            }
            _ => "default".to_string(),
        };
        self.expect(&TokenKind::LBrace, "expected `{` to open `package` block")?;
        let mut properties = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            properties.push(self.parse_kv_pair()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `package` block")?
            .span;
        Ok(PackageDecl {
            name,
            properties,
            span: start.merge(end),
        })
    }

    fn parse_dependencies(&mut self) -> Result<DependenciesBlock, Diagnostic> {
        let start = self.advance().span;
        self.expect(
            &TokenKind::LBrace,
            "expected `{` to open `dependencies` block",
        )?;
        let mut entries = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            entries.push(self.parse_kv_pair()?);
        }
        let end = self
            .expect(
                &TokenKind::RBrace,
                "expected `}` to close `dependencies` block",
            )?
            .span;
        Ok(DependenciesBlock {
            entries,
            span: start.merge(end),
        })
    }

    fn parse_verify(&mut self) -> Result<VerifyDecl, Diagnostic> {
        let tok = self.advance();
        let start = tok.span;
        let kind_keyword = match tok.kind {
            TokenKind::AtIdent(s) | TokenKind::Ident(s) => s,
            _ => "verify".to_string(),
        };
        let name = if let TokenKind::Ident(_) = self.current().kind {
            self.expect_ident("expected verification block identifier")?
        } else {
            "default".to_string()
        };
        self.expect(
            &TokenKind::LBrace,
            "expected `{` to open `@verify` / `@check_eq` block",
        )?;
        let mut body = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            body.push(self.parse_body_item()?);
        }
        let end = self
            .expect(
                &TokenKind::RBrace,
                "expected `}` to close `@verify` / `@check_eq` block",
            )?
            .span;
        Ok(VerifyDecl {
            kind_keyword,
            name,
            body,
            span: start.merge(end),
        })
    }

    fn parse_sources(&mut self) -> Result<SourceBlock, Diagnostic> {
        let start = self.advance().span;
        let name = if let TokenKind::Ident(_) = self.current().kind {
            self.expect_ident("expected sources block name")?
        } else {
            "default".to_string()
        };
        self.expect(&TokenKind::LBrace, "expected `{` after `sources`")?;
        let mut entries = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            entries.push(self.parse_source_entry()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `sources` block")?
            .span;
        Ok(SourceBlock {
            name,
            entries,
            span: start.merge(end),
        })
    }

    fn parse_data_block(&mut self) -> Result<DataBlock, Diagnostic> {
        let start = self.advance().span; // data
        let name = if let TokenKind::Ident(_) = self.current().kind {
            self.expect_ident("expected data block name")?
        } else {
            "default".to_string()
        };
        self.expect(&TokenKind::LBrace, "expected `{` after `data`")?;
        let mut entries = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let doc_start = self.current().span.start;
            self.attach_doc(doc_start);
            let estart = self.current().span;
            let id = self.expect_ident("expected entry identifier in `data` block")?;
            self.expect(
                &TokenKind::Assign,
                "expected `=` after data entry identifier",
            )?;
            let path = self.parse_expr()?;
            let mut expected_blake3 = None;
            while self.eat(&TokenKind::Bang) {
                let mod_name =
                    self.expect_ident("expected modifier name after `!` (expected `blake3`)")?;
                if mod_name == "blake3" {
                    self.expect(&TokenKind::LParen, "expected `(` after `!blake3`")?;
                    let digest =
                        self.expect_string("expected hex BLAKE3 string inside `!blake3(\"...\")`")?;
                    self.expect(&TokenKind::RParen, "expected `)` after `!blake3(...)`")?;
                    expected_blake3 = Some(digest);
                } else {
                    return Err(Diagnostic::error(
                        "E0105",
                        &self.file,
                        self.current().span,
                        format!(
                            "unknown data modifier `!{}` (supported: `!blake3(\"...\")`)",
                            mod_name
                        ),
                    ));
                }
            }
            let eend = self
                .expect(&TokenKind::Semi, "expected `;` after data entry")?
                .span;
            entries.push(DataEntry {
                id,
                path,
                expected_blake3,
                span: estart.merge(eend),
            });
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `data` block")?
            .span;
        Ok(DataBlock {
            name,
            entries,
            span: start.merge(end),
        })
    }

    fn parse_compute_block(&mut self) -> Result<ComputeBlock, Diagnostic> {
        let start = self.advance().span; // compute
        let name = self.expect_ident("expected compute block identifier")?;
        self.expect(&TokenKind::LBrace, "expected `{` to open `compute` block")?;
        let mut body = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            body.push(self.parse_body_item()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `compute` block")?
            .span;
        Ok(ComputeBlock {
            name,
            body,
            span: start.merge(end),
        })
    }

    fn parse_source_entry(&mut self) -> Result<SourceEntry, Diagnostic> {
        let doc_start = self.current().span.start;
        self.attach_doc(doc_start);
        let start = self.current().span;
        let id = self.expect_ident("expected citation key identifier in `sources` block")?;
        self.expect(&TokenKind::Assign, "expected `=` after citation key")?;

        let mut chain = vec![self.parse_provider_endpoint()?];
        while self.eat(&TokenKind::PipePipe) {
            chain.push(self.parse_provider_endpoint()?);
        }

        let mut modifiers = Vec::new();
        while self.eat(&TokenKind::Bang) {
            let mod_name = self.expect_ident(
                "expected modifier name after `!` (`retry`, `sha256`, `bib`, `pin`)",
            )?;
            match mod_name.as_str() {
                "retry" => {
                    self.expect(&TokenKind::LParen, "expected `(` after `!retry`")?;
                    let count = self.expect_int("expected integer retry count")? as u32;
                    self.expect(&TokenKind::RParen, "expected `)` after `!retry(n)`")?;
                    modifiers.push(Modifier::Retry(count));
                }
                "blake3" => {
                    self.expect(&TokenKind::LParen, "expected `(` after `!blake3`")?;
                    let digest =
                        self.expect_string("expected hex BLAKE3 string inside `!blake3(\"...\")`")?;
                    self.expect(&TokenKind::RParen, "expected `)` after `!blake3(...)`")?;
                    modifiers.push(Modifier::Blake3(digest));
                }
                "sha256" => {
                    self.expect(&TokenKind::LParen, "expected `(` after `!sha256`")?;
                    let digest = self
                        .expect_string("expected hex SHA-256 string inside `!sha256(\"...\")`")?;
                    self.expect(&TokenKind::RParen, "expected `)` after `!sha256(...)`")?;
                    modifiers.push(Modifier::Sha256(digest));
                }
                "bib" => {
                    let path = if self.eat(&TokenKind::LParen) {
                        let p = self
                            .expect_string("expected output `.bib` path inside `!bib(\"...\")`")?;
                        self.expect(&TokenKind::RParen, "expected `)` after `!bib(...)`")?;
                        Some(p)
                    } else {
                        None
                    };
                    modifiers.push(Modifier::Bib(path));
                }
                "pin" => {
                    modifiers.push(Modifier::Pin);
                }
                other => {
                    return Err(Diagnostic::error(
                        "E0102",
                        &self.file,
                        self.previous().span,
                        format!(
                            "unknown source modifier `!{}` (supported: `!retry`, `!sha256`, `!bib`, `!pin`)",
                            other
                        ),
                    ));
                }
            }
        }

        let end = self
            .expect(&TokenKind::Semi, "expected `;` after source entry")?
            .span;
        Ok(SourceEntry {
            id,
            chain,
            modifiers,
            span: start.merge(end),
        })
    }

    fn parse_provider_endpoint(&mut self) -> Result<ProviderEndpoint, Diagnostic> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::ProviderUri { scheme, reference } => {
                let provider_scheme = match scheme.as_str() {
                    "arxiv" => ProviderScheme::Arxiv,
                    "doi" => ProviderScheme::Doi,
                    "isbn" => ProviderScheme::Isbn,
                    "hal" => ProviderScheme::Hal,
                    "oeis" => ProviderScheme::Oeis,
                    _ => {
                        return Err(Diagnostic::error(
                            "E0103",
                            &self.file,
                            tok.span,
                            format!("unsupported scientific provider `{}`", scheme),
                        ));
                    }
                };
                Ok(ProviderEndpoint::Provider {
                    scheme: provider_scheme,
                    reference,
                    span: tok.span,
                })
            }
            TokenKind::StringLit(url) => Ok(ProviderEndpoint::MirrorUrl {
                url,
                span: tok.span,
            }),
            _ => Err(Diagnostic::error(
                "E0104",
                &self.file,
                tok.span,
                "expected scientific provider URI (`arxiv:`, `doi:`, `isbn:`, `hal:`, `oeis:`) or mirror URL string",
            )),
        }
    }

    fn parse_target(&mut self) -> Result<TargetBlock, Diagnostic> {
        let tok = self.advance();
        let start = tok.span;
        let kind = match tok.kind {
            TokenKind::Paper => TargetKind::Paper,
            TokenKind::Extract => TargetKind::Extract,
            TokenKind::Anthology => TargetKind::Anthology,
            TokenKind::Exam => TargetKind::Exam,
            TokenKind::Slides => TargetKind::Slides,
            TokenKind::Atlas => TargetKind::Atlas,
            _ => unreachable!(),
        };
        let name = self.expect_ident("expected target identifier")?;
        let profiles = self.parse_use_profiles()?;
        self.expect(&TokenKind::LBrace, "expected `{` to open target block")?;
        let mut body = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            body.push(self.parse_body_item()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close target block")?
            .span;
        Ok(TargetBlock {
            kind,
            name,
            profiles,
            body,
            span: start.merge(end),
        })
    }

    fn parse_use_profiles(&mut self) -> Result<Vec<Vec<String>>, Diagnostic> {
        match &self.current().kind {
            TokenKind::Ident(kw) if kw == "use" => {
                self.advance();
            }
            _ => return Ok(Vec::new()),
        }
        let mut profiles = Vec::new();
        loop {
            let mut parts = vec![self.expect_ident("expected profile name after `use`")?];
            while self.eat(&TokenKind::Dot) {
                parts.push(self.expect_ident("expected profile name after `.`")?);
            }
            profiles.push(parts);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        Ok(profiles)
    }

    fn parse_profile_decl(&mut self, is_pub: bool) -> Result<ProfileDecl, Diagnostic> {
        let start = self.advance().span; // profile
        let name = self.expect_ident("expected profile name after `profile`")?;
        let parents = self.parse_use_profiles()?;
        self.expect(&TokenKind::LBrace, "expected `{` to open `profile` body")?;
        let mut body = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            body.push(self.parse_body_item()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `profile` body")?
            .span;
        Ok(ProfileDecl {
            name,
            parents,
            body,
            is_pub,
            span: start.merge(end),
        })
    }

    fn parse_body_item(&mut self) -> Result<BodyItem, Diagnostic> {
        let pending_allows = self.parse_leading_allows()?;
        if !pending_allows.is_empty() && (self.at_eof() || self.check(&TokenKind::RBrace)) {
            return Err(self.error_here("expected a block or property after `@allow(...)`"));
        }
        let target_start = self.current().span;
        self.attach_doc(target_start.start);
        let item = match &self.current().kind {
            TokenKind::For => self.parse_for().map(BodyItem::For),
            TokenKind::If => self.parse_if().map(BodyItem::If),
            TokenKind::Ident(name) if name == "when" && self.peek_kind(1) != Some(&TokenKind::Colon) => {
                self.parse_when().map(BodyItem::When)
            }
            TokenKind::Ident(name) if name == "match" && self.peek_kind(1) != Some(&TokenKind::Colon) => {
                self.parse_match().map(BodyItem::Match)
            }
            _ if self.current_key_name().is_some() => {
                // Can be `key: expr;` or `block_name [label_expr] { ... }`
                if self.peek_kind(1) == Some(&TokenKind::Colon) {
                    self.parse_kv_pair().map(BodyItem::Property)
                } else {
                    let start = self.current().span;
                    let kind = self.expect_key_name("expected block name")?;
                    let label = if !self.check(&TokenKind::LBrace) {
                        let prev = std::mem::replace(&mut self.allow_struct_lit, false);
                        let res = self.parse_expr();
                        self.allow_struct_lit = prev;
                        Some(res?)
                    } else {
                        None
                    };
                    self.expect(&TokenKind::LBrace, "expected `{` after nested block header")?;
                    let mut body = Vec::new();
                    while !self.check(&TokenKind::RBrace) && !self.at_eof() {
                        body.push(self.parse_body_item()?);
                    }
                    let end = self.expect(&TokenKind::RBrace, "expected `}` to close nested block")?.span;
                    Ok(BodyItem::NestedBlock {
                        kind,
                        label,
                        body,
                        span: start.merge(end),
                    })
                }
            }
            _ => Err(self.error_here("expected property (`key: value;`), nested block, `for`, or `if` inside target body")),
        }?;
        self.record_allows(pending_allows, target_start);
        Ok(item)
    }

    fn parse_kv_pair(&mut self) -> Result<KvPair, Diagnostic> {
        let start = self.current().span;
        let key = match &self.current().kind {
            TokenKind::StringLit(_) => self.expect_string("expected key")?,
            _ if self.current_key_name().is_some() => self.expect_key_name("expected key")?,
            _ => return Err(self.error_here("expected property key identifier or string")),
        };
        self.expect(&TokenKind::Colon, "expected `:` after property key")?;
        let value = self.parse_expr()?;
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after property value")?
            .span;
        Ok(KvPair {
            key,
            value,
            span: start.merge(end),
        })
    }

    fn current_key_name(&self) -> Option<String> {
        match &self.current().kind {
            TokenKind::Ident(s) => Some(s.clone()),
            TokenKind::Prelude => Some("prelude".to_string()),
            TokenKind::Sources => Some("sources".to_string()),
            TokenKind::Paper => Some("paper".to_string()),
            TokenKind::Extract => Some("extract".to_string()),
            TokenKind::Anthology => Some("anthology".to_string()),
            TokenKind::Exam => Some("exam".to_string()),
            TokenKind::Slides => Some("slides".to_string()),
            TokenKind::Atlas => Some("atlas".to_string()),
            TokenKind::Import => Some("import".to_string()),
            _ => None,
        }
    }

    fn expect_key_name(&mut self, msg: &'static str) -> Result<String, Diagnostic> {
        if let Some(name) = self.current_key_name() {
            self.advance();
            Ok(name)
        } else {
            let tok = self.advance();
            Err(Diagnostic::error("E0106", &self.file, tok.span, msg))
        }
    }

    fn parse_for(&mut self) -> Result<ForStmt, Diagnostic> {
        let start = self.advance().span; // for
        let var = self.expect_ident("expected loop variable name after `for`")?;
        self.expect(&TokenKind::In, "expected `in` after loop variable")?;
        let iterable = self.parse_expr()?;
        self.expect(&TokenKind::LBrace, "expected `{` to open `for` loop body")?;
        let mut body = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            body.push(self.parse_scoped_item()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `for` loop body")?
            .span;
        Ok(ForStmt {
            var,
            iterable,
            body,
            span: start.merge(end),
        })
    }

    fn parse_if(&mut self) -> Result<IfStmt, Diagnostic> {
        let start = self.advance().span; // if
        let condition = self.parse_expr()?;
        self.expect(&TokenKind::LBrace, "expected `{` after `if` condition")?;
        let mut then_branch = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            then_branch.push(self.parse_scoped_item()?);
        }
        let mut end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `if` block")?
            .span;

        let mut else_branch = Vec::new();
        if self.eat(&TokenKind::Else) {
            if self.check(&TokenKind::If) {
                let nested_if = self.parse_if()?;
                end = nested_if.span;
                else_branch.push(ScopedItem::Stmt(Stmt::If(nested_if)));
            } else {
                self.expect(&TokenKind::LBrace, "expected `{` after `else`")?;
                while !self.check(&TokenKind::RBrace) && !self.at_eof() {
                    else_branch.push(self.parse_scoped_item()?);
                }
                end = self
                    .expect(&TokenKind::RBrace, "expected `}` to close `else` block")?
                    .span;
            }
        }

        Ok(IfStmt {
            condition,
            then_branch,
            else_branch,
            span: start.merge(end),
        })
    }

    fn parse_scoped_block(&mut self) -> Result<(Vec<ScopedItem>, Span), Diagnostic> {
        self.expect(&TokenKind::LBrace, "expected `{`")?;
        let mut items = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            items.push(self.parse_scoped_item()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close block")?
            .span;
        Ok((items, end))
    }

    fn parse_when(&mut self) -> Result<IfStmt, Diagnostic> {
        let start = self.advance().span; // when
        let prev = std::mem::replace(&mut self.allow_struct_lit, false);
        let cond_res = self.parse_expr();
        self.allow_struct_lit = prev;
        let condition = cond_res?;
        let (then_branch, mut end) = self.parse_scoped_block()?;
        let else_branch = if self.eat(&TokenKind::Else) {
            let (eb, eend) = self.parse_scoped_block()?;
            end = eend;
            eb
        } else {
            Vec::new()
        };
        Ok(IfStmt {
            condition,
            then_branch,
            else_branch,
            span: start.merge(end),
        })
    }

    fn parse_match(&mut self) -> Result<MatchStmt, Diagnostic> {
        let start = self.advance().span; // match
        let prev = std::mem::replace(&mut self.allow_struct_lit, false);
        let first_expr_res = self.parse_expr();
        self.allow_struct_lit = prev;
        let first_expr = first_expr_res?;
        let expr = if self.eat(&TokenKind::Comma) {
            let mut items = vec![first_expr];
            loop {
                let prev_i = std::mem::replace(&mut self.allow_struct_lit, false);
                let next_res = self.parse_expr();
                self.allow_struct_lit = prev_i;
                items.push(next_res?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            let end = self.tokens[self.pos.saturating_sub(1)].span;
            Expr::List(items, start.merge(end))
        } else {
            first_expr
        };
        self.expect(&TokenKind::LBrace, "expected `{` after `match` expression")?;
        let mut arms = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let astart = self.current().span;
            let mut patterns = Vec::new();
            loop {
                if matches!(&self.current().kind, TokenKind::Ident(w) if w == "_")
                    && self.peek_kind(1) != Some(&TokenKind::Comma)
                {
                    self.advance();
                    patterns.push(None);
                } else {
                    let prev_pat = std::mem::replace(&mut self.allow_struct_lit, true);
                    let first_pat_res = self.parse_expr();
                    self.allow_struct_lit = prev_pat;
                    let first_pat = first_pat_res?;
                    if self.eat(&TokenKind::Comma) {
                        let mut pitems = vec![first_pat];
                        loop {
                            let prev_p = std::mem::replace(&mut self.allow_struct_lit, true);
                            let next_p = self.parse_expr();
                            self.allow_struct_lit = prev_p;
                            pitems.push(next_p?);
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                        }
                        let end = self.tokens[self.pos.saturating_sub(1)].span;
                        patterns.push(Some(Expr::List(pitems, astart.merge(end))));
                    } else {
                        patterns.push(Some(first_pat));
                    }
                }
                if !self.eat(&TokenKind::Pipe) {
                    break;
                }
            }
            self.expect(&TokenKind::FatArrow, "expected `=>` after match pattern")?;
            let (body, mut aend) = self.parse_scoped_block()?;
            if self.check(&TokenKind::Comma) || self.check(&TokenKind::Semi) {
                aend = self.advance().span;
            }
            arms.push(MatchArm {
                patterns,
                body,
                span: astart.merge(aend),
            });
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `match`")?
            .span;
        Ok(MatchStmt {
            expr,
            arms,
            span: start.merge(end),
        })
    }

    fn parse_scoped_item(&mut self) -> Result<ScopedItem, Diagnostic> {
        let pending_allows = self.parse_leading_allows()?;
        if !pending_allows.is_empty() && (self.at_eof() || self.check(&TokenKind::RBrace)) {
            return Err(self.error_here("expected a block or item after `@allow(...)`"));
        }
        let target_start = self.current().span;
        let item = match &self.current().kind {
            TokenKind::Import
            | TokenKind::AtIdent(_)
            | TokenKind::Sources
            | TokenKind::Paper
            | TokenKind::Extract
            | TokenKind::Anthology
            | TokenKind::Exam
            | TokenKind::Slides
            | TokenKind::Atlas => self.parse_stmt().map(ScopedItem::Stmt),
            TokenKind::Prelude if self.peek_kind(1) != Some(&TokenKind::Colon) => {
                self.parse_stmt().map(ScopedItem::Stmt)
            }
            TokenKind::For => self.parse_for().map(|f| ScopedItem::Body(BodyItem::For(f))),
            TokenKind::If => self.parse_if().map(|i| ScopedItem::Body(BodyItem::If(i))),
            TokenKind::Ident(name)
                if name == "when" && self.peek_kind(1) != Some(&TokenKind::Colon) =>
            {
                self.parse_when()
                    .map(|w| ScopedItem::Body(BodyItem::When(w)))
            }
            TokenKind::Ident(name)
                if name == "match" && self.peek_kind(1) != Some(&TokenKind::Colon) =>
            {
                self.parse_match()
                    .map(|m| ScopedItem::Body(BodyItem::Match(m)))
            }
            TokenKind::Ident(name) if matches!(name.as_str(), "fn" | "macro" | "return") => {
                self.parse_stmt().map(ScopedItem::Stmt)
            }
            TokenKind::Ident(name) if name == "let" && self.is_let_ahead() => {
                self.parse_stmt().map(ScopedItem::Stmt)
            }
            TokenKind::Ident(name)
                if name == "template" && matches!(self.peek_kind(1), Some(TokenKind::Ident(_))) =>
            {
                self.parse_stmt().map(ScopedItem::Stmt)
            }
            TokenKind::Ident(_) if self.is_call_stmt_ahead() => {
                self.parse_stmt().map(ScopedItem::Stmt)
            }
            _ => self.parse_body_item().map(ScopedItem::Body),
        }?;
        self.record_allows(pending_allows, target_start);
        Ok(item)
    }

    // Pratt / Precedence climbing expression parser
    fn parse_expr(&mut self) -> Result<Expr, Diagnostic> {
        self.parse_logical_or()
    }

    fn parse_logical_or(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_logical_and()?;
        while self.eat(&TokenKind::PipePipe) {
            let rhs = self.parse_logical_and()?;
            let span = lhs.span().merge(rhs.span());
            lhs = Expr::Binary {
                op: BinaryOp::Or,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    fn parse_logical_and(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_comparison()?;
        while self.eat(&TokenKind::AmpAmp) {
            let rhs = self.parse_comparison()?;
            let span = lhs.span().merge(rhs.span());
            lhs = Expr::Binary {
                op: BinaryOp::And,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    fn parse_comparison(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_range()?;
        let op = match self.current().kind {
            TokenKind::EqEq => Some(BinaryOp::Eq),
            TokenKind::BangEq => Some(BinaryOp::Ne),
            TokenKind::Lt => Some(BinaryOp::Lt),
            TokenKind::Gt => Some(BinaryOp::Gt),
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
            let rhs = self.parse_range()?;
            let span = lhs.span().merge(rhs.span());
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    fn parse_range(&mut self) -> Result<Expr, Diagnostic> {
        let lhs = self.parse_term()?;
        if self.eat(&TokenKind::DotDotEq) {
            let rhs = self.parse_term()?;
            let span = lhs.span().merge(rhs.span());
            Ok(Expr::Range {
                start: Box::new(lhs),
                end: Box::new(rhs),
                inclusive: true,
                span,
            })
        } else if self.eat(&TokenKind::DotDot) {
            let rhs = self.parse_term()?;
            let span = lhs.span().merge(rhs.span());
            Ok(Expr::Range {
                start: Box::new(lhs),
                end: Box::new(rhs),
                inclusive: false,
                span,
            })
        } else {
            Ok(lhs)
        }
    }

    /// `*` and `/` (left-associative), above `+`/`-`.
    fn parse_factor(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_power()?;
        loop {
            let op = match self.current().kind {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_power()?;
            let span = lhs.span().merge(rhs.span());
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    /// `^` (right-associative), binding tighter than unary minus: `-2^2 == -4`.
    fn parse_power(&mut self) -> Result<Expr, Diagnostic> {
        let base = self.parse_primary()?;
        if self.eat(&TokenKind::Caret) {
            let exp = self.parse_power()?;
            let span = base.span().merge(exp.span());
            return Ok(Expr::Binary {
                op: BinaryOp::Pow,
                lhs: Box::new(base),
                rhs: Box::new(exp),
                span,
            });
        }
        Ok(base)
    }

    fn parse_term(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_factor()?;
        loop {
            let op = match self.current().kind {
                TokenKind::Plus => Some(BinaryOp::Add),
                TokenKind::Minus => Some(BinaryOp::Sub),
                _ => None,
            };
            if let Some(op) = op {
                self.advance();
                let rhs = self.parse_factor()?;
                let span = lhs.span().merge(rhs.span());
                lhs = Expr::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span,
                };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_primary(&mut self) -> Result<Expr, Diagnostic> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::StringLit(s) => Ok(Expr::String(s, tok.span)),
            TokenKind::ProviderUri { scheme, reference } => {
                Ok(Expr::String(format!("{}:{}", scheme, reference), tok.span))
            }
            TokenKind::IntLit(i) => Ok(Expr::Int(i, tok.span)),
            TokenKind::RawTex(tex) => Ok(Expr::Tex(tex, tok.span)),
            TokenKind::InterpString(parts) => self.parse_interp_string(parts, tok.span),
            TokenKind::Minus => {
                let inner = self.parse_power()?;
                let sp = tok.span.merge(inner.span());
                match inner {
                    Expr::Int(v, _) => Ok(Expr::Int(-v, sp)),
                    Expr::Quantity { number, unit, .. } => Ok(Expr::Quantity {
                        number: match number.strip_prefix('-') {
                            Some(pos) => pos.to_string(),
                            None => format!("-{}", number),
                        },
                        unit,
                        span: sp,
                    }),
                    // `-x` is `-1 * x`, so it keeps the unit of a quantity.
                    other => Ok(Expr::Binary {
                        op: BinaryOp::Mul,
                        lhs: Box::new(Expr::Int(-1, tok.span)),
                        rhs: Box::new(other),
                        span: sp,
                    }),
                }
            }
            TokenKind::FloatLit(number) => Ok(Expr::Quantity {
                number,
                unit: String::new(),
                span: tok.span,
            }),
            TokenKind::Quantity { number, unit } => Ok(Expr::Quantity {
                number,
                unit,
                span: tok.span,
            }),
            TokenKind::LParen => {
                let inner = self.parse_expr()?;
                self.expect(
                    &TokenKind::RParen,
                    "expected `)` to close parenthesized expression",
                )?;
                Ok(inner)
            }
            TokenKind::True => Ok(Expr::Bool(true, tok.span)),
            TokenKind::False => Ok(Expr::Bool(false, tok.span)),
            TokenKind::AtIdent(first) => {
                let mut path = vec![first];
                let mut end = tok.span;
                while self.eat(&TokenKind::Dot) {
                    let seg = self.expect_ident("expected field identifier after `.`")?;
                    end = self.previous().span;
                    path.push(seg);
                }
                Ok(Expr::VarRef(path, tok.span.merge(end)))
            }
            TokenKind::Ident(first) => {
                if first == "cli" && self.eat(&TokenKind::Dot) {
                    let flag = self.expect_ident("expected CLI flag name after `cli.`")?;
                    let span = tok.span.merge(self.previous().span);
                    return Ok(Expr::CliFlag(flag, span));
                }
                let mut parts = vec![first];
                let mut end = tok.span;
                while self.eat(&TokenKind::Dot) {
                    let seg = self.expect_ident("expected member identifier after `.`")?;
                    end = self.previous().span;
                    parts.push(seg);
                }
                if self.eat(&TokenKind::LParen) {
                    let args = self.parse_call_args()?;
                    let rparen = self
                        .expect(&TokenKind::RParen, "expected `)` after call arguments")?
                        .span;
                    Ok(Expr::Call {
                        name: parts,
                        args,
                        span: tok.span.merge(rparen),
                    })
                } else if self.is_struct_lit_ahead() {
                    self.advance(); // `{`
                    let mut fields = Vec::new();
                    while !self.check(&TokenKind::RBrace) && !self.at_eof() {
                        let fstart = self.current().span;
                        let key = self.expect_ident("expected field name in struct literal")?;
                        self.expect(&TokenKind::Colon, "expected `:` after struct field name")?;
                        let value = self.parse_expr()?;
                        let mut fend = value.span();
                        if self.check(&TokenKind::Comma) || self.check(&TokenKind::Semi) {
                            fend = self.advance().span;
                        }
                        fields.push(KvPair {
                            key,
                            value,
                            span: fstart.merge(fend),
                        });
                    }
                    let rbrace = self
                        .expect(&TokenKind::RBrace, "expected `}` to close struct literal")?
                        .span;
                    Ok(Expr::StructInit {
                        name: parts,
                        fields,
                        span: tok.span.merge(rbrace),
                    })
                } else if parts.len() == 1 {
                    Ok(Expr::Ident(parts.remove(0), tok.span))
                } else {
                    Ok(Expr::MemberAccess(parts, tok.span.merge(end)))
                }
            }
            TokenKind::LBracket => {
                let mut items = Vec::new();
                while !self.check(&TokenKind::RBracket) && !self.at_eof() {
                    items.push(self.parse_expr()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                let end = self
                    .expect(&TokenKind::RBracket, "expected `]` to close list")?
                    .span;
                Ok(Expr::List(items, tok.span.merge(end)))
            }
            TokenKind::LBrace => {
                let mut pairs = Vec::new();
                while !self.check(&TokenKind::RBrace) && !self.at_eof() {
                    pairs.push(self.parse_kv_pair()?);
                }
                let end = self
                    .expect(&TokenKind::RBrace, "expected `}` to close map")?
                    .span;
                Ok(Expr::Map(pairs, tok.span.merge(end)))
            }
            _ => Err(Diagnostic::error(
                "E0105",
                &self.file,
                tok.span,
                "expected expression (literal, `@var`, `cli.<flag>`, identifier, list `[...]`, map `{...}`, or ```tex block)",
            )),
        }
    }

    // Helper methods
    fn current(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn previous(&self) -> &Token {
        &self.tokens[self.pos.saturating_sub(1)]
    }

    fn peek_kind(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.pos + offset).map(|t| &t.kind)
    }

    fn at_eof(&self) -> bool {
        matches!(self.current().kind, TokenKind::Eof)
    }

    fn check(&self, kind: &TokenKind) -> bool {
        std::mem::discriminant(&self.current().kind) == std::mem::discriminant(kind)
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn advance(&mut self) -> Token {
        let tok = self.current().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn expect(&mut self, kind: &TokenKind, msg: &'static str) -> Result<Token, Diagnostic> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            Err(self.error_here(msg))
        }
    }

    fn expect_ident(&mut self, msg: &'static str) -> Result<String, Diagnostic> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::Ident(s) => Ok(s),
            _ => Err(Diagnostic::error("E0106", &self.file, tok.span, msg)),
        }
    }

    fn expect_string(&mut self, msg: &'static str) -> Result<String, Diagnostic> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::StringLit(s) => Ok(s),
            _ => Err(Diagnostic::error("E0107", &self.file, tok.span, msg)),
        }
    }

    fn expect_int(&mut self, msg: &'static str) -> Result<i64, Diagnostic> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::IntLit(i) => Ok(i),
            _ => Err(Diagnostic::error("E0108", &self.file, tok.span, msg)),
        }
    }

    fn error_here(&self, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::error("E0100", &self.file, self.current().span, msg)
    }

    fn is_call_stmt_ahead(&self) -> bool {
        let mut idx = self.pos;
        if !matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Ident(_))
        ) {
            return false;
        }
        idx += 1;
        while matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Dot))
            && matches!(
                self.tokens.get(idx + 1).map(|t| &t.kind),
                Some(TokenKind::Ident(_))
            )
        {
            idx += 2;
        }
        matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::LParen)
        )
    }

    /// `(a, b: int, refs: list<cite> = [], note: tex?)`
    fn parse_param_list(&mut self) -> Result<Vec<Param>, Diagnostic> {
        self.expect(&TokenKind::LParen, "expected `(` before parameter list")?;
        let mut params = Vec::new();
        while !self.check(&TokenKind::RParen) && !self.at_eof() {
            let start = self.current().span;
            let name = self.expect_ident("expected parameter name")?;
            let ty = if self.eat(&TokenKind::Colon) {
                Some(self.parse_type()?)
            } else {
                None
            };
            let default = if self.eat(&TokenKind::Assign) {
                Some(self.parse_expr()?)
            } else {
                None
            };
            let end = self.previous().span;
            params.push(Param {
                name,
                ty,
                default,
                span: start.merge(end),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "expected `)` after parameter list")?;
        Ok(params)
    }

    /// `string` | `list<T>` | `T?`
    fn parse_type(&mut self) -> Result<TypeExpr, Diagnostic> {
        let start = self.current().span;
        let name = self.expect_ident("expected type name (`string`, `int`, `bool`, `tex`, `label`, `cite`, `quantity<unit>`, `list<T>`, `map`, `any`)")?;
        let mut ty =
            if name == "quantity" {
                if self.eat(&TokenKind::Lt) {
                    // Rebuild the unit text from tokens: `m/s^2`, `kg*m^2/s^2`, `J/(mol*K)`, `1/s`.
                    let mut unit = String::new();
                    while !self.check(&TokenKind::Gt) && !self.at_eof() {
                        let tok = self.advance();
                        match tok.kind {
                            TokenKind::Ident(s) => unit.push_str(&s),
                            TokenKind::IntLit(i) => unit.push_str(&i.to_string()),
                            TokenKind::Quantity { number, unit: u } => {
                                unit.push_str(&number);
                                unit.push_str(&u);
                            }
                            TokenKind::Slash => unit.push('/'),
                            TokenKind::Star => unit.push('*'),
                            TokenKind::Caret => unit.push('^'),
                            TokenKind::Minus => unit.push('-'),
                            TokenKind::LParen => unit.push('('),
                            TokenKind::RParen => unit.push(')'),
                            _ => return Err(Diagnostic::error(
                                "E0111",
                                &self.file,
                                tok.span,
                                "unexpected token in `quantity<...>` unit",
                            )
                            .with_hint(
                                "write a unit such as `quantity<m/s>` or `quantity<kg*m^2/s^2>`",
                            )),
                        }
                    }
                    let end = self
                        .expect(&TokenKind::Gt, "expected `>` to close `quantity<...>`")?
                        .span;
                    TypeExpr::Quantity(Some(unit), start.merge(end))
                } else {
                    TypeExpr::Quantity(None, start)
                }
            } else if name == "list" && self.eat(&TokenKind::Lt) {
                let inner = self.parse_type()?;
                let end = self
                    .expect(&TokenKind::Gt, "expected `>` to close `list<...>`")?
                    .span;
                TypeExpr::List(Box::new(inner), start.merge(end))
            } else {
                TypeExpr::Named(name, start)
            };
        if self.check(&TokenKind::Question) {
            let end = self.advance().span;
            ty = TypeExpr::Optional(Box::new(ty), start.merge(end));
        }
        Ok(ty)
    }

    /// Comma-separated call arguments; `name: expr` produces a named argument.
    /// Leaves the closing `)` for the caller.
    fn parse_call_args(&mut self) -> Result<Vec<Expr>, Diagnostic> {
        let mut args = Vec::new();
        while !self.check(&TokenKind::RParen) && !self.at_eof() {
            let named = matches!(self.current().kind, TokenKind::Ident(_))
                && self.peek_kind(1) == Some(&TokenKind::Colon);
            if named {
                let start = self.current().span;
                let name = self.expect_ident("expected argument name")?;
                self.advance(); // `:`
                let value = self.parse_expr()?;
                let span = start.merge(value.span());
                args.push(Expr::NamedArg {
                    name,
                    value: Box::new(value),
                    span,
                });
            } else {
                args.push(self.parse_expr()?);
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        Ok(args)
    }

    fn is_struct_lit_ahead(&self) -> bool {
        self.allow_struct_lit
            && self.peek_kind(0) == Some(&TokenKind::LBrace)
            && matches!(self.peek_kind(1), Some(TokenKind::Ident(_)))
            && self.peek_kind(2) == Some(&TokenKind::Colon)
    }

    fn parse_struct_decl(&mut self, is_pub: bool) -> Result<StructDecl, Diagnostic> {
        let start = self.advance().span; // struct
        let name = self.expect_ident("expected struct name after `struct`")?;
        self.expect(&TokenKind::LBrace, "expected `{` to open `struct` body")?;
        let mut fields = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let fstart = self.current().span;
            let fname = self.expect_ident("expected field name in `struct`")?;
            self.expect(&TokenKind::Colon, "expected `:` and field type in `struct`")?;
            let ty = Some(self.parse_type()?);
            let default = if self.eat(&TokenKind::Assign) {
                Some(self.parse_expr()?)
            } else {
                None
            };
            let mut fend = default
                .as_ref()
                .map(|e| e.span())
                .unwrap_or_else(|| ty.as_ref().map(|t| t.span()).unwrap_or(fstart));
            if self.check(&TokenKind::Comma) || self.check(&TokenKind::Semi) {
                fend = self.advance().span;
            }
            fields.push(Param {
                name: fname,
                ty,
                default,
                span: fstart.merge(fend),
            });
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `struct` body")?
            .span;
        Ok(StructDecl {
            name,
            fields,
            is_pub,
            span: start.merge(end),
        })
    }

    fn parse_enum_decl(&mut self, is_pub: bool) -> Result<EnumDecl, Diagnostic> {
        let start = self.advance().span; // enum
        let name = self.expect_ident("expected enum name after `enum`")?;
        self.expect(&TokenKind::LBrace, "expected `{` to open `enum` body")?;
        let mut variants = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let vstart = self.current().span;
            let vname = self.expect_ident("expected variant name in `enum`")?;
            let fields = if self.check(&TokenKind::LParen) {
                self.parse_param_list()?
            } else {
                Vec::new()
            };
            let mut vend = self.tokens[self.pos.saturating_sub(1)].span;
            if self.check(&TokenKind::Comma) || self.check(&TokenKind::Semi) {
                vend = self.advance().span;
            }
            variants.push(EnumVariant {
                name: vname,
                fields,
                span: vstart.merge(vend),
            });
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `enum` body")?
            .span;
        Ok(EnumDecl {
            name,
            variants,
            is_pub,
            span: start.merge(end),
        })
    }

    fn parse_template_decl(&mut self, is_pub: bool) -> Result<TemplateDecl, Diagnostic> {
        let start = self.advance().span; // template
        let name = self.expect_ident("expected template name after `template`")?;
        let params = self.parse_param_list()?;
        let tok = self.advance();
        let body =
            match tok.kind {
                TokenKind::RawTex(tex) => tex,
                _ => return Err(Diagnostic::error(
                    "E0109",
                    &self.file,
                    tok.span,
                    "expected ```tex ... ``` body after template parameter list",
                )
                .with_hint(
                    "templates are written as `template name(param: type, ...) ```tex ... ``` `",
                )),
            };
        let mut end = tok.span;
        if self.check(&TokenKind::Semi) {
            end = self.advance().span;
        }
        Ok(TemplateDecl {
            name,
            params,
            body,
            body_span: tok.span,
            is_pub,
            span: start.merge(end),
        })
    }

    fn parse_fn_decl(&mut self, is_pub: bool) -> Result<FnDecl, Diagnostic> {
        let start = self.advance().span;
        let name = self.expect_ident("expected function name after `fn`")?;
        let params = self.parse_param_list()?;
        let return_ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
        self.expect(&TokenKind::LBrace, "expected `{` to start `fn` body")?;
        let mut body = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            body.push(self.parse_scoped_item()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `fn` body")?
            .span;
        Ok(FnDecl {
            name,
            params,
            return_ty,
            body,
            is_pub,
            span: start.merge(end),
        })
    }

    fn parse_trait_decl(&mut self, is_pub: bool) -> Result<TraitDecl, Diagnostic> {
        let start = self.advance().span; // trait
        let name = self.expect_ident("expected trait name after `trait`")?;
        self.expect(&TokenKind::LBrace, "expected `{` to open `trait` body")?;
        let mut methods = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let mstart = self.current().span;
            match &self.current().kind {
                TokenKind::Ident(kw) if kw == "fn" => {
                    self.advance();
                }
                _ => {
                    return Err(self
                        .error_here("expected `fn` method signature inside `trait` body")
                        .with_hint("example: `fn to_tex(self): tex;`"));
                }
            }
            let mname = self.expect_ident("expected method name after `fn`")?;
            let params = self.parse_param_list()?;
            let return_ty = if self.eat(&TokenKind::Colon) {
                Some(self.parse_type()?)
            } else {
                None
            };
            let (default_body, mend) = if self.eat(&TokenKind::LBrace) {
                let mut body = Vec::new();
                while !self.check(&TokenKind::RBrace) && !self.at_eof() {
                    body.push(self.parse_scoped_item()?);
                }
                let end = self
                    .expect(
                        &TokenKind::RBrace,
                        "expected `}` to close default trait method body",
                    )?
                    .span;
                (Some(body), end)
            } else {
                let end = self
                    .expect(
                        &TokenKind::Semi,
                        "expected `;` or `{ ... }` after trait method signature",
                    )?
                    .span;
                (None, end)
            };
            methods.push(TraitMethodSig {
                name: mname,
                params,
                return_ty,
                default_body,
                span: mstart.merge(mend),
            });
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `trait` body")?
            .span;
        Ok(TraitDecl {
            name,
            methods,
            is_pub,
            span: start.merge(end),
        })
    }

    fn parse_impl_decl(&mut self, is_pub: bool) -> Result<ImplDecl, Diagnostic> {
        let start = self.advance().span; // impl
        let first_name = self.expect_ident("expected trait or type name after `impl`")?;
        let (trait_name, target_type) = if self.eat(&TokenKind::For) {
            let ty = self.expect_ident("expected target type name after `for`")?;
            (Some(first_name), ty)
        } else {
            (None, first_name)
        };
        self.expect(&TokenKind::LBrace, "expected `{` to open `impl` body")?;
        let mut methods = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let m_pub = match &self.current().kind {
                TokenKind::Ident(kw) if kw == "pub" => {
                    self.advance();
                    true
                }
                _ => is_pub,
            };
            match &self.current().kind {
                TokenKind::Ident(kw) if kw == "fn" => {
                    methods.push(self.parse_fn_decl(m_pub)?);
                }
                _ => {
                    return Err(self
                        .error_here("expected `fn` method inside `impl` block")
                        .with_hint("example: `fn cite_label(self): string { ... }`"));
                }
            }
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `impl` body")?
            .span;
        Ok(ImplDecl {
            trait_name,
            target_type,
            methods,
            is_pub,
            span: start.merge(end),
        })
    }

    fn parse_macro_decl(&mut self, is_pub: bool) -> Result<MacroDecl, Diagnostic> {
        let start = self.advance().span;
        let name = self.expect_ident("expected macro name after `macro`")?;
        let params = self.parse_param_list()?;
        self.expect(&TokenKind::LBrace, "expected `{` to start `macro` body")?;
        let mut body = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            body.push(self.parse_scoped_item()?);
        }
        let end = self
            .expect(&TokenKind::RBrace, "expected `}` to close `macro` body")?
            .span;
        Ok(MacroDecl {
            name,
            params,
            body,
            is_pub,
            span: start.merge(end),
        })
    }

    fn parse_return_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let start = self.advance().span;
        let val = if self.check(&TokenKind::Semi) {
            None
        } else {
            Some(self.parse_expr()?)
        };
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after `return`")?
            .span;
        Ok(Stmt::Return(val, start.merge(end)))
    }

    fn parse_call_stmt(&mut self) -> Result<CallStmt, Diagnostic> {
        let start = self.current().span;
        let mut name = vec![self.expect_ident("expected function or macro name")?];
        while self.eat(&TokenKind::Dot) {
            name.push(self.expect_ident("expected member name after `.`")?);
        }
        self.expect(&TokenKind::LParen, "expected `(` in call")?;
        let args = self.parse_call_args()?;
        self.expect(&TokenKind::RParen, "expected `)` after arguments")?;
        let end = self
            .expect(&TokenKind::Semi, "expected `;` after call statement")?
            .span;
        Ok(CallStmt {
            name,
            args,
            span: start.merge(end),
        })
    }
}

pub fn parse_str(source: &str, file: impl Into<String>) -> Result<Program, Diagnostic> {
    let file_str = file.into();
    let tokens = Lexer::new(source, file_str.clone()).tokenize()?;
    let mut parser = Parser::new(tokens, file_str).with_source(source);
    parser.parse_program()
}
