//! The Kollyx proof language (`.kxp`) and its elaborator.
//!
//! Source is parsed into surface syntax, elaborated into explicit terms
//! (implicit arguments become metavariables solved by pattern unification;
//! recursor motives are computed from the expected type), and every
//! declaration is then re-checked from scratch by [`klx_kernel`]. The
//! elaborator is untrusted: a bug in it can reject a valid proof, but cannot
//! make the kernel accept an invalid one.
//!
//! ```text
//! data Nat {
//!     zero: Nat;
//!     succ(n: Nat): Nat;
//! }
//!
//! define add(m: Nat, n: Nat): Nat =>
//!     Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);
//! ```

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod elab;
mod engine;
mod equations;
#[cfg(feature = "std")]
mod file;
mod instances;
mod snapshot;
pub mod syntax;
mod tactic;

use alloc::{format, string::String, vec::Vec};
use core::fmt;

use klx_kernel::Kernel;

#[cfg(feature = "std")]
pub use file::{
    CheckedFile, FileError, Located, LocatedWarning, ProofSource, ProveOptions,
    build_embedded_std_snapshot, check_file, check_file_with, check_file_with_session,
    proof_cache_dir,
};

/// Returns all embedded `std:*` module names and sources for lockfile fingerprinting.
#[cfg(feature = "std")]
pub fn stdlib_sources() -> &'static [(&'static str, &'static str)] {
    file::stdlib::all_sources()
}

/// Returns the crate version of the embedded `klx-proof` standard library.
pub fn stdlib_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
pub use klx_kernel::snapshot::SnapshotError;
pub use syntax::{DeclKind, Span};

/// An error with the source range it refers to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElabError {
    pub span: Span,
    pub message: String,
}

impl ElabError {
    pub fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
        }
    }

    /// 1-based line and column of the error's start in `src`.
    pub fn line_col(&self, src: &str) -> (usize, usize) {
        let before = &src[..self.span.start.min(src.len())];
        let line = before.matches('\n').count() + 1;
        let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        (line, col)
    }

    /// `file:line:col: error: message`, followed by the source line and a caret.
    pub fn render(&self, src: &str, file: &str) -> String {
        let (line, col) = self.line_col(src);
        let text = src.lines().nth(line - 1).unwrap_or("");
        let width = src.get(self.span.start..self.span.end).map_or(1, |s| {
            s.lines().next().map_or(1, |l| l.chars().count().max(1))
        });
        format!(
            "{file}:{line}:{col}: error: {}\n{line:>5} | {text}\n      | {}{}",
            self.message,
            " ".repeat(col - 1),
            "^".repeat(width)
        )
    }
}

impl fmt::Display for ElabError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl core::error::Error for ElabError {}

/// A non-fatal diagnostic emitted while checking a proof declaration (`PW001`–`PW003`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProofWarning {
    pub code: &'static str,
    pub span: Span,
    pub message: String,
}

impl ProofWarning {
    /// `file:line:col: warning[PWxxx]: message`, followed by the source line and a caret.
    pub fn render(&self, src: &str, file: &str) -> String {
        let before = &src[..self.span.start.min(src.len())];
        let line = before.matches('\n').count() + 1;
        let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        let text = src.lines().nth(line - 1).unwrap_or("");
        let width = src.get(self.span.start..self.span.end).map_or(1, |s| {
            s.lines().next().map_or(1, |l| l.chars().count().max(1))
        });
        format!(
            "{file}:{line}:{col}: warning[{}]: {}\n{line:>5} | {text}\n      | {}{}",
            self.code,
            self.message,
            " ".repeat(col.saturating_sub(1)),
            "^".repeat(width)
        )
    }
}

/// One checked source declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub name: String,
    pub kind: DeclKind,
    /// Constants added to the environment (an inductive adds its
    /// constructors and recursor too).
    pub declared: Vec<String>,
    /// Axioms the declaration depends on, according to the kernel.
    pub axioms: Vec<String>,
}

/// Local proof state (goal + hypotheses in scope) captured at a tactic `Span`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalSnapshot {
    pub span: Span,
    pub hypotheses: Vec<(String, String)>,
    pub target: String,
}

/// An environment that accumulates checked declarations across sources.
pub struct Session {
    elab: engine::Elab,
    decl_spans: alloc::collections::BTreeMap<String, Span>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self {
            elab: engine::Elab::new(),
            decl_spans: alloc::collections::BTreeMap::new(),
        }
    }

    /// Bytes of native stack the kernel may use (see
    /// `Kernel::set_stack_budget`). Proofs built by `ring` and `simp` nest one
    /// level per rewrite, so large ones need more than the default; raise it
    /// only on a thread whose stack is larger still.
    pub fn set_stack_budget(&mut self, bytes: usize) {
        self.elab.kernel.set_stack_budget(bytes);
    }

    /// Parses and checks every declaration of `src`, in order; stops at the
    /// first error (earlier declarations stay in the environment).
    pub fn check(&mut self, src: &str) -> Result<Vec<Checked>, ElabError> {
        let decls = syntax::parse(src)?;
        self.check_declarations(&decls)
    }

    /// Checks every declaration and keeps going after errors, as Lean does.
    /// A declaration that fails is replaced by an axiom with its statement,
    /// when the statement itself elaborates, so later declarations that use it
    /// are still checked. Returns the declarations that passed and every error.
    pub fn check_all(&mut self, src: &str) -> (Vec<Checked>, Vec<ElabError>) {
        let (imports, decls, mut errors) = match syntax::parse_file(src) {
            Ok(parsed) => parsed,
            Err(error) => return (Vec::new(), alloc::vec![error]),
        };
        if let Some(import) = imports.first() {
            errors.push(ElabError::new(
                import.span,
                format!(
                    "import `{}` needs a file path (use `kollyx prove`)",
                    import.path
                ),
            ));
        }
        let (checked, more) = self.check_declarations_recovering(&decls);
        errors.extend(more);
        errors.sort_by_key(|e| e.span.start);
        (checked, errors)
    }

    pub(crate) fn check_declarations_recovering(
        &mut self,
        decls: &[syntax::Decl],
    ) -> (Vec<Checked>, Vec<ElabError>) {
        let mut out = Vec::new();
        let mut errors = Vec::new();
        for decl in decls {
            self.decl_spans.insert(decl.name.clone(), decl.span);
            match self.elab.declare(decl) {
                Ok(checked) => out.push(checked),
                Err(error) => {
                    errors.push(error);
                    self.assume_statement(decl);
                }
            }
        }
        (out, errors)
    }

    /// After `decl` failed: declare its statement as an axiom, so that the
    /// declarations after it can still refer to it. Nothing is added when the
    /// statement does not elaborate either (or `decl` is a data family).
    fn assume_statement(&mut self, decl: &syntax::Decl) {
        if matches!(decl.kind, DeclKind::Inductive | DeclKind::Primitive)
            || self.elab.sigs.contains_key(&decl.name)
        {
            return;
        }
        let statement = syntax::Decl {
            kind: DeclKind::Axiom,
            body: None,
            equations: Vec::new(),
            ..decl.clone()
        };
        let _ = self.elab.declare(&statement);
    }

    fn check_declarations(&mut self, decls: &[syntax::Decl]) -> Result<Vec<Checked>, ElabError> {
        let mut out = Vec::new();
        for decl in decls {
            out.push(self.elab.declare(decl)?);
        }
        Ok(out)
    }

    #[allow(dead_code)]
    pub(crate) fn take_warnings(&mut self) -> Vec<ProofWarning> {
        core::mem::take(&mut self.elab.warnings)
    }

    /// Proof-time warnings accumulated in this session.
    pub fn warnings(&self) -> &[ProofWarning] {
        &self.elab.warnings
    }

    /// The kernel holding every declaration checked so far.
    pub fn kernel(&self) -> &Kernel {
        &self.elab.kernel
    }

    /// Returns the pretty-printed elaborated type/statement of a checked declaration.
    pub fn decl_type_text(&self, name: &str) -> Option<String> {
        self.elab
            .sigs
            .get(name)
            .map(|sig| engine::show(&[], &sig.ty))
    }

    /// Returns the source `Span` of a checked declaration, if known.
    pub fn decl_span(&self, name: &str) -> Option<Span> {
        self.decl_spans.get(name).copied()
    }

    /// Returns the innermost tactic goal & local hypotheses covering `offset`.
    pub fn goal_at(&self, offset: usize) -> Option<&GoalSnapshot> {
        self.elab
            .goal_snapshots
            .iter()
            .filter(|g| g.span.start <= offset && offset <= g.span.end)
            .min_by_key(|g| g.span.end.saturating_sub(g.span.start))
    }

    /// Whether `name` is a computable definition (has an unfolding body).
    pub fn is_definitional(&self, name: &str) -> bool {
        self.elab
            .sigs
            .get(name)
            .is_some_and(|sig| sig.body.is_some())
    }

    /// Whether `name` was marked non-`pub` in an imported `.kxp` module.
    pub fn is_private(&self, name: &str) -> bool {
        self.elab.private_decls.contains_key(name)
    }

    /// Evaluates a verified `.kxp` definition on literal bridge arguments via NbE.
    pub fn eval_call(&self, name: &str, args: &[BridgeValue]) -> Result<BridgeValue, String> {
        let sig = self
            .elab
            .sigs
            .get(name)
            .ok_or_else(|| format!("unknown `.kxp` declaration `{name}`"))?;
        if sig.body.is_none() {
            return Err(format!("`{name}` is not a computable definition"));
        }
        let levels = alloc::vec![engine::Lv::Zero; sig.universe_params];
        let mut val = self
            .elab
            .eval(&[], &None, &engine::Tm::Const(name.into(), levels));
        for arg in args {
            let arg_v = match arg {
                BridgeValue::Nat(n) => alloc::rc::Rc::new(engine::Val::Lit(*n)),
                BridgeValue::Bool(b) => alloc::rc::Rc::new(engine::Val::Rigid(
                    engine::Head::Const(
                        if *b { "Bool.true" } else { "Bool.false" }.into(),
                        Vec::new(),
                    ),
                    Vec::new(),
                )),
                BridgeValue::Expr(sym) => alloc::rc::Rc::new(engine::Val::Rigid(
                    engine::Head::Const(sym.clone(), Vec::new()),
                    Vec::new(),
                )),
            };
            val = self.elab.apply(&val, arg_v);
        }
        Ok(val_to_bridge(&self.elab, &val, 0))
    }
}

/// Value exchanged between `.kxp` verified definitions and `.klx` evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeValue {
    Nat(u128),
    Bool(bool),
    Expr(String),
}

fn val_to_bridge(elab: &engine::Elab, val: &engine::V, depth: usize) -> BridgeValue {
    let w = elab.whnf(val);
    match &*w {
        engine::Val::Lit(n) => BridgeValue::Nat(*n),
        engine::Val::Rigid(engine::Head::Const(name, _), args) => {
            match (name.as_str(), args.as_slice()) {
                ("Nat.zero", []) => BridgeValue::Nat(0),
                ("Nat.succ", [inner]) if depth < 4096 => {
                    match val_to_bridge(elab, inner, depth + 1) {
                        BridgeValue::Nat(k) => BridgeValue::Nat(k.saturating_add(1)),
                        _ => BridgeValue::Expr(engine::show(&[], &elab.quote(0, &w))),
                    }
                }
                ("Bool.true", []) => BridgeValue::Bool(true),
                ("Bool.false", []) => BridgeValue::Bool(false),
                _ => BridgeValue::Expr(engine::show(&[], &elab.quote(0, &w))),
            }
        }
        _ => BridgeValue::Expr(engine::show(&[], &elab.quote(0, &w))),
    }
}

/// Checks a complete `.kxp` source in a fresh environment.
pub fn check_source(src: &str) -> Result<Vec<Checked>, ElabError> {
    Session::new().check(src)
}
