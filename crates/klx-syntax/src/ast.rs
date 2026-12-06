use std::collections::BTreeMap;

use crate::diag::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowDirective {
    pub codes: Vec<String>,
    pub attr_span: Span,
    pub target_span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub statements: Vec<Stmt>,
    /// Docstrings (`///`, `/** */`) keyed by the start byte offset of the item they document.
    pub docs: BTreeMap<usize, String>,
    /// File-level docstring from `//!` lines.
    pub module_doc: Option<String>,
    /// Inline `@allow(CODE, ...)` directives attached to the following block or statement.
    pub allows: Vec<AllowDirective>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    Import(ImportStmt),
    Prelude(PreludeBlock),
    VarDecl(VarDecl),
    Formal(FormalDecl),
    Verify(VerifyDecl),
    Package(PackageDecl),
    Dependencies(DependenciesBlock),
    Sources(SourceBlock),
    Data(DataBlock),
    Compute(ComputeBlock),
    Target(TargetBlock),
    For(ForStmt),
    If(IfStmt),
    When(IfStmt),
    Match(MatchStmt),
    FnDef(FnDecl),
    MacroDef(MacroDecl),
    TemplateDef(TemplateDecl),
    StructDef(StructDecl),
    EnumDef(EnumDecl),
    TraitDef(TraitDecl),
    ImplDef(ImplDecl),
    ProfileDef(ProfileDecl),
    Call(CallStmt),
    Return(Option<Expr>, Span),
}

/// Static type annotation of a `fn` / `macro` / `template` parameter (`name: list<cite>?`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeExpr {
    /// `string`, `int`, `bool`, `tex`, `label`, `cite`, `map`, `any`.
    Named(String, Span),
    /// `list<T>`.
    List(Box<TypeExpr>, Span),
    /// `T?` — the argument may be omitted.
    Optional(Box<TypeExpr>, Span),
    /// `quantity` (any dimension) or `quantity<m/s>` (dimension of the given unit).
    Quantity(Option<String>, Span),
}

impl TypeExpr {
    pub fn span(&self) -> Span {
        match self {
            Self::Named(_, s) | Self::List(_, s) | Self::Optional(_, s) | Self::Quantity(_, s) => {
                *s
            }
        }
    }
}

impl std::fmt::Display for TypeExpr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Named(n, _) => write!(f, "{}", n),
            Self::List(inner, _) => write!(f, "list<{}>", inner),
            Self::Optional(inner, _) => write!(f, "{}?", inner),
            Self::Quantity(None, _) => write!(f, "quantity"),
            Self::Quantity(Some(u), _) => write!(f, "quantity<{}>", u),
        }
    }
}

/// A declared parameter: `name`, `name: type`, or `name: type = default`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub ty: Option<TypeExpr>,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub return_ty: Option<TypeExpr>,
    pub body: Vec<ScopedItem>,
    pub is_pub: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub body: Vec<ScopedItem>,
    pub is_pub: bool,
    pub span: Span,
}

/// `template name(params) ```tex ... ``` ` — a typed TeX block with `{{placeholders}}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub body: String,
    pub body_span: Span,
    pub is_pub: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructDecl {
    pub name: String,
    pub fields: Vec<Param>,
    pub is_pub: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumVariant {
    pub name: String,
    pub fields: Vec<Param>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDecl {
    pub name: String,
    pub variants: Vec<EnumVariant>,
    pub is_pub: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitMethodSig {
    pub name: String,
    pub params: Vec<Param>,
    pub return_ty: Option<TypeExpr>,
    pub default_body: Option<Vec<ScopedItem>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitDecl {
    pub name: String,
    pub methods: Vec<TraitMethodSig>,
    pub is_pub: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImplDecl {
    pub trait_name: Option<String>,
    pub target_type: String,
    pub methods: Vec<FnDecl>,
    pub is_pub: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileDecl {
    pub name: String,
    pub parents: Vec<Vec<String>>,
    pub body: Vec<BodyItem>,
    pub is_pub: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallStmt {
    pub name: Vec<String>,
    pub args: Vec<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportItem {
    pub name: String,
    pub alias: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportStmt {
    pub path: String,
    pub alias: Option<String>,
    pub items: Vec<ImportItem>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreludeBlock {
    pub name: String,
    pub raw_tex: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VarDecl {
    pub name: String,
    pub value: Expr,
    /// `let name = expr;` — an immutable build constant (overridable with `kollyx -D name=value`).
    pub is_const: bool,
    pub is_pub: bool,
    pub span: Span,
}

/// Piece of an interpolated string `"text ${expr} text"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterpPart {
    Lit(String),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormalDecl {
    pub name: String,
    pub properties: Vec<KvPair>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyDecl {
    pub kind_keyword: String,
    pub name: String,
    pub body: Vec<BodyItem>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageDecl {
    pub name: String,
    pub properties: Vec<KvPair>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependenciesBlock {
    pub entries: Vec<KvPair>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceBlock {
    pub name: String,
    pub entries: Vec<SourceEntry>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEntry {
    pub id: String,
    pub chain: Vec<ProviderEndpoint>,
    pub modifiers: Vec<Modifier>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataBlock {
    pub name: String,
    pub entries: Vec<DataEntry>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataEntry {
    pub id: String,
    pub path: Expr,
    pub expected_blake3: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputeBlock {
    pub name: String,
    pub body: Vec<BodyItem>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderScheme {
    Arxiv,
    Doi,
    Isbn,
    Hal,
    Oeis,
}

impl ProviderScheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Arxiv => "arxiv",
            Self::Doi => "doi",
            Self::Isbn => "isbn",
            Self::Hal => "hal",
            Self::Oeis => "oeis",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderEndpoint {
    Provider {
        scheme: ProviderScheme,
        reference: String,
        span: Span,
    },
    MirrorUrl {
        url: String,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modifier {
    Retry(u32),
    Blake3(String),
    Sha256(String),
    Bib(Option<String>),
    Pin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    Paper,
    Extract,
    Anthology,
    Exam,
    Slides,
    Atlas,
}

impl TargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Extract => "extract",
            Self::Anthology => "anthology",
            Self::Exam => "exam",
            Self::Slides => "slides",
            Self::Atlas => "atlas",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetBlock {
    pub kind: TargetKind,
    pub name: String,
    pub profiles: Vec<Vec<String>>,
    pub body: Vec<BodyItem>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BodyItem {
    Property(KvPair),
    NestedBlock {
        kind: String,
        label: Option<Expr>,
        body: Vec<BodyItem>,
        span: Span,
    },
    For(ForStmt),
    If(IfStmt),
    When(IfStmt),
    Match(MatchStmt),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchArm {
    /// `None` represents the wildcard `_` pattern.
    pub patterns: Vec<Option<Expr>>,
    pub body: Vec<ScopedItem>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchStmt {
    pub expr: Expr,
    pub arms: Vec<MatchArm>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KvPair {
    pub key: String,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForStmt {
    pub var: String,
    pub iterable: Expr,
    pub body: Vec<ScopedItem>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfStmt {
    pub condition: Expr,
    pub then_branch: Vec<ScopedItem>,
    pub else_branch: Vec<ScopedItem>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopedItem {
    Stmt(Stmt),
    Body(BodyItem),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    String(String, Span),
    Int(i64, Span),
    Bool(bool, Span),
    /// Inline ```tex ... ``` block used as a value.
    Tex(String, Span),
    /// `"Report ${year} — ${build.date}"`.
    Interp(Vec<InterpPart>, Span),
    /// `9.81`, `5 m/s`, `3e8 m/s` — number (raw text) with an optional unit (`""` = dimensionless).
    Quantity {
        number: String,
        unit: String,
        span: Span,
    },
    /// `name: value` — only valid inside a call argument list.
    NamedArg {
        name: String,
        value: Box<Expr>,
        span: Span,
    },
    Ident(String, Span),
    VarRef(Vec<String>, Span),
    CliFlag(String, Span),
    MemberAccess(Vec<String>, Span),
    Call {
        name: Vec<String>,
        args: Vec<Expr>,
        span: Span,
    },
    List(Vec<Expr>, Span),
    Map(Vec<KvPair>, Span),
    StructInit {
        name: Vec<String>,
        fields: Vec<KvPair>,
        span: Span,
    },
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        inclusive: bool,
        span: Span,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Self::String(_, s)
            | Self::Int(_, s)
            | Self::Bool(_, s)
            | Self::Tex(_, s)
            | Self::Interp(_, s)
            | Self::Ident(_, s)
            | Self::VarRef(_, s)
            | Self::CliFlag(_, s)
            | Self::MemberAccess(_, s)
            | Self::List(_, s)
            | Self::Map(_, s) => *s,
            Self::Call { span, .. }
            | Self::Range { span, .. }
            | Self::Binary { span, .. }
            | Self::NamedArg { span, .. }
            | Self::StructInit { span, .. }
            | Self::Quantity { span, .. } => *span,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Eq,
    Ne,
    Lt,
    Gt,
    And,
    Or,
}
