//! The trusted, explicitly typed core of Kollyx proofs.
//!
//! `Prop` is `Sort(0)`, `Type u` is `Sort(succ(u))`, and every `Sort(u)`
//! has type `Sort(succ(u))`. Given a domain in `Sort(u)` and a codomain in
//! `Sort(v)` under the binder, their product has type `Sort(imax(u, v))`.
//! In particular, the product lives in `Prop` whenever the codomain does.
//!
//! Universes compare by equality, without cumulativity. Conversion compares
//! normal forms after beta, delta and zeta reduction, with proofs treated
//! structurally. Definitions may refer to previously checked declarations.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod check;
mod level;
mod nbe;

pub use level::Level;

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::{
    fmt,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT_ARENA: AtomicUsize = AtomicUsize::new(0);

/// A handle to a term allocated by a particular [`Kernel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TermId {
    arena: usize,
    index: usize,
}

/// Kernel syntax with de Bruijn indices, where index zero refers to the latest binder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Term {
    Var(usize),
    Sort(Level),
    Pi {
        domain: TermId,
        codomain: TermId,
    },
    Lam {
        domain: TermId,
        body: TermId,
    },
    App {
        function: TermId,
        argument: TermId,
    },
    Let {
        ty: TermId,
        value: TermId,
        body: TermId,
    },
    Const {
        name: String,
        levels: Vec<Level>,
    },
}

/// An arena of explicit terms and an append-only environment of checked declarations.
pub struct Kernel {
    arena: usize,
    terms: Vec<Term>,
    globals: BTreeMap<String, Declaration>,
}

struct Declaration {
    universe_params: usize,
    ty: TermId,
    body: Option<TermId>,
}

impl Kernel {
    pub fn new() -> Self {
        let mut arena = NEXT_ARENA.load(Ordering::Relaxed);
        loop {
            let next = arena
                .checked_add(1)
                .expect("kernel arena identifiers exhausted");
            match NEXT_ARENA.compare_exchange_weak(
                arena,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(current) => arena = current,
            }
        }
        Self {
            arena,
            terms: Vec::new(),
            globals: BTreeMap::new(),
        }
    }

    /// Allocates syntax. Typing and scope are checked when the term is used.
    pub fn alloc(&mut self, term: Term) -> TermId {
        let id = TermId {
            arena: self.arena,
            index: self.terms.len(),
        };
        self.terms.push(term);
        id
    }

    pub fn term(&self, id: TermId) -> Option<&Term> {
        if id.arena != self.arena {
            return None;
        }
        self.terms.get(id.index)
    }

    /// Formats explicit syntax using binder indices and universe parameter numbers.
    pub fn display_term(&self, term: TermId) -> impl fmt::Display + '_ {
        TermDisplay { kernel: self, term }
    }

    /// Infers the normalized type of a term closed over locals, with the given
    /// number of universe parameters in scope.
    pub fn infer(&mut self, term: TermId, universe_params: usize) -> Result<TermId, Error> {
        check::Checker::new(self, universe_params).infer_closed(term)
    }

    /// Checks a term against a well-formed type, both closed over locals.
    pub fn check(&mut self, term: TermId, ty: TermId, universe_params: usize) -> Result<(), Error> {
        check::Checker::new(self, universe_params).check_closed(term, ty)
    }

    /// Evaluates and reads back the normal form of a well-typed term.
    pub fn normalize(&mut self, term: TermId, universe_params: usize) -> Result<TermId, Error> {
        check::Checker::new(self, universe_params).normalize(term)
    }

    /// Checks both terms and compares their types and values by conversion.
    pub fn definitionally_equal(
        &mut self,
        left: TermId,
        right: TermId,
        universe_params: usize,
    ) -> Result<bool, Error> {
        check::Checker::new(self, universe_params).definitionally_equal(left, right)
    }

    /// Introduces an explicit assumption with a checked type.
    pub fn declare_axiom(
        &mut self,
        name: impl Into<String>,
        universe_params: usize,
        ty: TermId,
    ) -> Result<(), Error> {
        self.declare(name.into(), universe_params, ty, None)
    }

    /// Checks a transparent definition before adding its name to the environment.
    pub fn define(
        &mut self,
        name: impl Into<String>,
        universe_params: usize,
        ty: TermId,
        body: TermId,
    ) -> Result<(), Error> {
        self.declare(name.into(), universe_params, ty, Some(body))
    }

    fn declare(
        &mut self,
        name: String,
        universe_params: usize,
        ty: TermId,
        body: Option<TermId>,
    ) -> Result<(), Error> {
        if self.globals.contains_key(&name) {
            return Err(Error {
                term: ty,
                kind: ErrorKind::DuplicateConstant(name),
                context: Vec::new(),
            });
        }

        let mut checker = check::Checker::new(self, universe_params);
        match body {
            Some(body) => checker.check_closed(body, ty)?,
            None => checker.infer_sort(ty).map(|_| ())?,
        }
        self.globals.insert(
            name,
            Declaration {
                universe_params,
                ty,
                body,
            },
        );
        Ok(())
    }

    fn checked_term(&self, id: TermId) -> &Term {
        &self.terms[id.index]
    }
}

impl Default for Kernel {
    fn default() -> Self {
        Self::new()
    }
}

/// A typing error and the local context at the point where checking failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub term: TermId,
    pub kind: ErrorKind,
    /// Binder types from outermost to innermost. Each is displayed in its
    /// declaration scope, using only binders that precede it.
    pub context: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    ForeignTerm,
    UnboundVariable(usize),
    UnboundUniverse(usize),
    UnknownConstant(String),
    DuplicateConstant(String),
    UniverseArity {
        name: String,
        expected: usize,
        found: usize,
    },
    ExpectedSort {
        found: String,
    },
    ExpectedFunction {
        found: String,
    },
    TypeMismatch {
        expected: String,
        found: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ErrorKind::ForeignTerm => f.write_str("term belongs to a different kernel arena")?,
            ErrorKind::UnboundVariable(index) => write!(f, "unbound variable #{index}")?,
            ErrorKind::UnboundUniverse(index) => write!(f, "unbound universe parameter u{index}")?,
            ErrorKind::UnknownConstant(name) => write!(f, "unknown constant `{name}`")?,
            ErrorKind::DuplicateConstant(name) => {
                write!(f, "constant `{name}` is already declared")?
            }
            ErrorKind::UniverseArity {
                name,
                expected,
                found,
            } => {
                write!(
                    f,
                    "`{name}` expects {expected} universe arguments, found {found}"
                )?;
            }
            ErrorKind::ExpectedSort { found } => write!(f, "expected a sort, found {found}")?,
            ErrorKind::ExpectedFunction { found } => {
                write!(f, "expected a function type, found {found}")?
            }
            ErrorKind::TypeMismatch { expected, found } => {
                write!(f, "type mismatch: expected {expected}, found {found}")?;
            }
        }
        if !self.context.is_empty() {
            f.write_str("\nLocal context (types in declaration scope):")?;
            for (index, ty) in self.context.iter().rev().enumerate() {
                write!(f, "\n  #{index}: {ty}")?;
            }
        }
        Ok(())
    }
}

impl core::error::Error for Error {}

struct TermDisplay<'a> {
    kernel: &'a Kernel,
    term: TermId,
}

impl fmt::Display for TermDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |id| self.kernel.display_term(id);
        match self.kernel.term(self.term) {
            Some(Term::Var(index)) => write!(f, "#{index}"),
            Some(Term::Sort(Level::Zero)) => f.write_str("Prop"),
            Some(Term::Sort(level)) => write!(f, "Sort({level})"),
            Some(Term::Pi { domain, codomain }) => {
                write!(f, "(Π (_ : {}). {})", show(*domain), show(*codomain))
            }
            Some(Term::Lam { domain, body }) => {
                write!(f, "(λ (_ : {}). {})", show(*domain), show(*body))
            }
            Some(Term::App { function, argument }) => {
                write!(f, "({} {})", show(*function), show(*argument))
            }
            Some(Term::Let { ty, value, body }) => write!(
                f,
                "(let _ : {} := {}; {})",
                show(*ty),
                show(*value),
                show(*body)
            ),
            Some(Term::Const { name, levels }) => {
                write!(f, "{name}")?;
                if let Some((first, rest)) = levels.split_first() {
                    write!(f, ".{{{first}")?;
                    for level in rest {
                        write!(f, ", {level}")?;
                    }
                    f.write_str("}")?;
                }
                Ok(())
            }
            None => f.write_str("<foreign term>"),
        }
    }
}
