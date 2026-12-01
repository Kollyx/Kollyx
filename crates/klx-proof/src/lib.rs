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
mod instances;
#[cfg(feature = "std")]
mod file;
pub mod syntax;
mod tactic;

use alloc::{format, string::String, vec::Vec};
use core::fmt;

use klx_kernel::Kernel;

#[cfg(feature = "std")]
pub use file::{CheckedFile, FileError, ProofSource, check_file};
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

/// An environment that accumulates checked declarations across sources.
pub struct Session {
    elab: engine::Elab,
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
        }
    }

    /// Parses and checks every declaration of `src`, in order; stops at the
    /// first error (earlier declarations stay in the environment).
    pub fn check(&mut self, src: &str) -> Result<Vec<Checked>, ElabError> {
        let decls = syntax::parse(src)?;
        self.check_declarations(&decls)
    }

    fn check_declarations(&mut self, decls: &[syntax::Decl]) -> Result<Vec<Checked>, ElabError> {
        let mut out = Vec::new();
        for decl in decls {
            out.push(self.elab.declare(decl)?);
        }
        Ok(out)
    }

    /// The kernel holding every declaration checked so far.
    pub fn kernel(&self) -> &Kernel {
        &self.elab.kernel
    }
}

/// Checks a complete `.kxp` source in a fresh environment.
pub fn check_source(src: &str) -> Result<Vec<Checked>, ElabError> {
    Session::new().check(src)
}
