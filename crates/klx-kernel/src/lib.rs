//! The trusted, explicitly typed core of Kollyx proofs.
//!
//! `Prop` is `Sort(0)`, `Type u` is `Sort(succ(u))`, and every `Sort(u)`
//! has type `Sort(succ(u))`. Given a domain in `Sort(u)` and a codomain in
//! `Sort(v)` under the binder, their product has type `Sort(imax(u, v))`.
//! In particular, the product lives in `Prop` whenever the codomain does.
//!
//! Universes compare by equality, without cumulativity. Conversion compares
//! values after beta, delta (definitions only), zeta and iota (recursors on
//! constructors) reduction, with eta for functions and definitional proof
//! irrelevance (two proofs of the same proposition are equal). Declarations
//! are axioms, transparent definitions, opaque theorems, or inductive families
//! with their constructors and generated recursors, and may refer to
//! previously checked declarations; the kernel records which axioms each one
//! depends on.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod check;
mod inductive;
mod level;
mod nat;
mod nbe;
mod quot;
pub mod snapshot;

pub use inductive::{ConstructorDecl, ConstructorView, InductiveDecl, InductiveView};
pub use level::Level;
pub use nat::{NatOp, NatResult};

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};
use core::{
    cell::Cell,
    fmt,
    hash::{Hash, Hasher},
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
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
    /// The natural number literal `n`: `Nat.succ` applied `n` times to
    /// `Nat.zero` (see [`Kernel::nat_literals_available`]).
    NatLit(u128),
}

/// Default stack, in bytes, that one kernel call may use below its entry point.
///
/// Checking, evaluation, readback and conversion recurse on the structure of
/// terms and values, and the stack cost of one level varies by term shape and
/// build profile (several kilobytes per level in unoptimized builds). So the
/// kernel measures the stack it actually uses and fails with
/// [`ErrorKind::DepthExceeded`] past this budget, instead of overflowing.
/// Half of a 1 MiB stack — the default for Rust on WebAssembly — leaves room
/// for the caller and for building the error. Raise it with
/// [`Kernel::set_stack_budget`] on a larger stack.
pub const DEFAULT_STACK_BUDGET: usize = 512 * 1024;

/// Default backstop on nested kernel steps, independent of the stack budget
/// (e.g. for engines whose call stack is separate from linear memory).
pub const DEFAULT_MAX_DEPTH: usize = 100_000;

/// An arena of explicit terms and an append-only environment of checked declarations.
pub struct Kernel {
    arena: usize,
    terms: Vec<Term>,
    /// Open-addressing hash-cons table mapping `Term` -> index in `terms` (`u32::MAX` = empty).
    term_hash_table: Vec<u32>,
    /// Per term: one more than its largest free de Bruijn index (0 = closed).
    loose: Vec<usize>,
    globals: BTreeMap<String, Declaration>,
    inductives: BTreeMap<String, inductive::InductiveInfo>,
    constructors: BTreeMap<String, inductive::ConstructorInfo>,
    recursors: BTreeMap<String, inductive::RecursorInfo>,
    /// Longest recursor application (bounds the ι-reduction test per application).
    max_recursor_arity: usize,
    /// Whether `Quot` and its operations are declared (enables their reduction).
    quotient: bool,
    /// Definitions computed in binary on literals (see [`Kernel::register_nat_op`]).
    nat_ops: BTreeMap<String, NatOp>,
    /// Whether `Nat` has been seen with the shape literals need.
    nat_ready: Cell<bool>,
    /// Whether readback unfolds definitions (for `normalize` and `infer`).
    deep_readback: Cell<bool>,
    max_depth: usize,
    stack_budget: usize,
    /// Nested kernel steps currently on the stack.
    depth: Cell<usize>,
    /// Stack address at the entry of the current kernel call.
    stack_base: Cell<usize>,
}

/// Approximate current stack position: the address of a local.
#[inline(always)]
pub(crate) fn stack_position() -> usize {
    let marker = 0u8;
    core::hint::black_box(&marker) as *const u8 as usize
}

struct FxHasher(u64);

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ (b as u64)).wrapping_mul(0x517cc1b727220a95);
        }
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.0 = (self.0.rotate_left(5) ^ (i as u64)).wrapping_mul(0x517cc1b727220a95);
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.0 = (self.0.rotate_left(5) ^ (i as u64)).wrapping_mul(0x517cc1b727220a95);
    }
}

#[inline]
fn hash_term(term: &Term) -> u64 {
    let mut h = FxHasher(0);
    term.hash(&mut h);
    h.finish()
}

/// How a declaration takes part in definitional equality.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclKind {
    /// An assumption without a body.
    Axiom,
    /// A transparent definition, unfolded by δ-reduction.
    Definition,
    /// A proof of a proposition. Its body is checked but never unfolded:
    /// by proof irrelevance, which proof was given cannot matter.
    Theorem,
    /// An inductive family (see [`Kernel::declare_inductive`]).
    Inductive,
    /// A constructor of an inductive family.
    Constructor,
    /// The recursor `I.rec` of an inductive family, computing by ι-reduction.
    Recursor,
    /// `Quot`, `Quot.mk`, `Quot.lift` or `Quot.ind` (see [`Kernel::declare_quotient`]).
    Quotient,
}

/// Public view of a checked declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeclInfo {
    pub kind: DeclKind,
    pub universe_params: usize,
    pub ty: TermId,
    pub body: Option<TermId>,
}

struct Declaration {
    kind: DeclKind,
    universe_params: usize,
    ty: TermId,
    body: Option<TermId>,
    /// Axioms this declaration depends on, transitively (an axiom lists itself).
    axioms: BTreeSet<String>,
    /// Declaration order. When conversion compares two different definitions,
    /// it unfolds the higher (later) one first, as Lean's lazy δ-reduction does.
    height: usize,
}

impl Declaration {
    /// The body δ-reduction may unfold: only definitions are transparent.
    fn transparent_body(&self) -> Option<TermId> {
        match self.kind {
            DeclKind::Definition => self.body,
            DeclKind::Axiom
            | DeclKind::Theorem
            | DeclKind::Inductive
            | DeclKind::Constructor
            | DeclKind::Recursor
            | DeclKind::Quotient => None,
        }
    }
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
            term_hash_table: Vec::new(),
            loose: Vec::new(),
            globals: BTreeMap::new(),
            inductives: BTreeMap::new(),
            constructors: BTreeMap::new(),
            recursors: BTreeMap::new(),
            max_recursor_arity: 0,
            quotient: false,
            nat_ops: BTreeMap::new(),
            nat_ready: Cell::new(false),
            deep_readback: Cell::new(false),
            max_depth: DEFAULT_MAX_DEPTH,
            stack_budget: DEFAULT_STACK_BUDGET,
            depth: Cell::new(0),
            stack_base: Cell::new(0),
        }
    }

    /// Bytes of stack a kernel call may use before failing with
    /// [`ErrorKind::DepthExceeded`]. Keep it well below the stack size of the
    /// thread that calls the kernel; see [`DEFAULT_STACK_BUDGET`].
    pub fn set_stack_budget(&mut self, bytes: usize) {
        self.stack_budget = bytes;
    }

    pub fn stack_budget(&self) -> usize {
        self.stack_budget
    }

    /// Bounds the number of nested kernel steps, in addition to the stack budget.
    pub fn set_max_depth(&mut self, max_depth: usize) {
        self.max_depth = max_depth;
    }

    pub fn max_depth(&self) -> usize {
        self.max_depth
    }

    /// Allocates syntax with hash-consing: structurally identical terms in the
    /// same arena share a single [`TermId`] and all closed-term caches.
    pub fn alloc(&mut self, term: Term) -> TermId {
        if (self.terms.len() + 1) * 10 >= self.term_hash_table.len() * 7 {
            let new_cap = (self.term_hash_table.len() * 2).max(64);
            self.rehash_terms(new_cap);
        }
        let mask = self.term_hash_table.len() - 1;
        let mut slot = (hash_term(&term) as usize) & mask;
        loop {
            let existing = self.term_hash_table[slot];
            if existing == u32::MAX {
                break;
            }
            if self.terms[existing as usize] == term {
                return TermId {
                    arena: self.arena,
                    index: existing as usize,
                };
            }
            slot = (slot + 1) & mask;
        }
        let index = self.terms.len();
        let id = TermId {
            arena: self.arena,
            index,
        };
        let loose = self.loose_range_of(&term);
        self.terms.push(term);
        self.loose.push(loose);
        if let Ok(idx_u32) = u32::try_from(index) {
            self.term_hash_table[slot] = idx_u32;
        }
        id
    }

    fn rehash_terms(&mut self, new_cap: usize) {
        let mut table = alloc::vec![u32::MAX; new_cap];
        let mask = new_cap - 1;
        for (idx, term) in self.terms.iter().enumerate() {
            let Ok(idx_u32) = u32::try_from(idx) else {
                break;
            };
            let mut slot = (hash_term(term) as usize) & mask;
            while table[slot] != u32::MAX {
                slot = (slot + 1) & mask;
            }
            table[slot] = idx_u32;
        }
        self.term_hash_table = table;
    }

    /// One more than the largest de Bruijn index free in `term` (zero when the
    /// term is closed), from its already allocated children. A child from
    /// another arena makes the range unknown (`usize::MAX`).
    fn loose_range_of(&self, term: &Term) -> usize {
        let child = |id: TermId| {
            if id.arena == self.arena {
                self.loose.get(id.index).copied().unwrap_or(usize::MAX)
            } else {
                usize::MAX
            }
        };
        let under_binder = |range: usize| range.saturating_sub(1);
        match term {
            Term::Var(index) => index.saturating_add(1),
            Term::Sort(_) | Term::Const { .. } | Term::NatLit(_) => 0,
            Term::Pi { domain, codomain } => child(*domain).max(under_binder(child(*codomain))),
            Term::Lam { domain, body } => child(*domain).max(under_binder(child(*body))),
            Term::App { function, argument } => child(*function).max(child(*argument)),
            Term::Let { ty, value, body } => child(*ty)
                .max(child(*value))
                .max(under_binder(child(*body))),
        }
    }

    /// Whether `term` mentions no local variable (and belongs to this arena).
    pub(crate) fn is_closed(&self, term: TermId) -> bool {
        term.arena == self.arena && self.loose.get(term.index) == Some(&0)
    }

    pub fn term(&self, id: TermId) -> Option<&Term> {
        if id.arena != self.arena {
            return None;
        }
        self.terms.get(id.index)
    }

    /// Formats explicit syntax using binder indices and universe parameter numbers.
    pub fn display_term(&self, term: TermId) -> impl fmt::Display + '_ {
        TermDisplay {
            kernel: self,
            term,
            depth: 0,
        }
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
        self.declare(name.into(), DeclKind::Axiom, universe_params, ty, None)
    }

    /// Checks a transparent definition before adding its name to the environment.
    pub fn define(
        &mut self,
        name: impl Into<String>,
        universe_params: usize,
        ty: TermId,
        body: TermId,
    ) -> Result<(), Error> {
        self.declare(
            name.into(),
            DeclKind::Definition,
            universe_params,
            ty,
            Some(body),
        )
    }

    /// Checks a proof of a proposition (`ty : Prop`) and records it as an
    /// opaque theorem: its proof is never unfolded during conversion.
    pub fn declare_theorem(
        &mut self,
        name: impl Into<String>,
        universe_params: usize,
        ty: TermId,
        proof: TermId,
    ) -> Result<(), Error> {
        self.declare(
            name.into(),
            DeclKind::Theorem,
            universe_params,
            ty,
            Some(proof),
        )
    }

    /// A checked declaration, if `name` is in the environment.
    pub fn declaration(&self, name: &str) -> Option<DeclInfo> {
        self.globals.get(name).map(|decl| DeclInfo {
            kind: decl.kind,
            universe_params: decl.universe_params,
            ty: decl.ty,
            body: decl.body,
        })
    }

    /// The axioms `name` depends on, transitively through its type and body
    /// (an axiom depends on itself). Empty for declarations proved from no
    /// assumptions.
    pub fn axioms_of(&self, name: &str) -> Option<&BTreeSet<String>> {
        self.globals.get(name).map(|decl| &decl.axioms)
    }

    fn declare(
        &mut self,
        name: String,
        kind: DeclKind,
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
        let level = checker.infer_sort(ty)?;
        if let Some(body) = body {
            checker.check_closed(body, ty)?;
        }
        if kind == DeclKind::Theorem && !level.equivalent(&Level::Zero) {
            return Err(Error {
                term: ty,
                kind: ErrorKind::TheoremNotProp {
                    name,
                    level: alloc::format!("{level}"),
                },
                context: Vec::new(),
            });
        }

        let mut axioms = self.axioms_mentioned(ty);
        if let Some(body) = body {
            axioms.extend(self.axioms_mentioned(body));
        }
        if kind == DeclKind::Axiom {
            axioms.insert(name.clone());
        }
        let height = self.globals.len();
        self.globals.insert(
            name,
            Declaration {
                kind,
                universe_params,
                ty,
                body,
                axioms,
                height,
            },
        );
        Ok(())
    }

    /// Axioms behind every constant mentioned in a checked `term`. Walks the
    /// arena iteratively (terms may be deep) and visits shared subterms once.
    fn axioms_mentioned(&self, term: TermId) -> BTreeSet<String> {
        let mut axioms = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut pending = alloc::vec![term];
        while let Some(id) = pending.pop() {
            if !seen.insert(id.index) {
                continue;
            }
            match self.checked_term(id) {
                Term::Var(_) | Term::Sort(_) | Term::NatLit(_) => {}
                Term::Const { name, .. } => {
                    if let Some(decl) = self.globals.get(name) {
                        axioms.extend(decl.axioms.iter().cloned());
                    }
                }
                Term::Pi { domain, codomain } => pending.extend([*domain, *codomain]),
                Term::Lam { domain, body } => pending.extend([*domain, *body]),
                Term::App { function, argument } => pending.extend([*function, *argument]),
                Term::Let { ty, value, body } => pending.extend([*ty, *value, *body]),
            }
        }
        axioms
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
    /// Checking the term would use more stack than [`Kernel::stack_budget`]
    /// or more nested steps than [`Kernel::max_depth`].
    DepthExceeded {
        stack_budget: usize,
        max_depth: usize,
    },
    /// A theorem must state a proposition (its type lives in `Prop`).
    TheoremNotProp {
        name: String,
        level: String,
    },
    /// An inductive declaration is malformed (shape, positivity, universes).
    InvalidInductive {
        name: String,
        reason: String,
    },
    /// A natural number literal before `Nat` is declared with the expected shape.
    NatLiteralsUnavailable,
    /// A definition cannot be registered as an accelerated operation.
    InvalidNatOperation {
        name: String,
        reason: String,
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
            ErrorKind::DepthExceeded {
                stack_budget,
                max_depth,
            } => write!(
                f,
                "term nests too deeply for the kernel limits ({} KiB of stack, {max_depth} nested steps); \
                 raise them with `Kernel::set_stack_budget` / `Kernel::set_max_depth` on a larger stack",
                stack_budget / 1024
            )?,
            ErrorKind::TypeMismatch { expected, found } => {
                write!(f, "type mismatch: expected {expected}, found {found}")?;
            }
            ErrorKind::TheoremNotProp { name, level } => write!(
                f,
                "theorem `{name}` must state a proposition, but its type lives in Sort({level}); \
                 declare it with `define` instead"
            )?,
            ErrorKind::InvalidInductive { name, reason } => {
                write!(f, "invalid inductive `{name}`: {reason}")?
            }
            ErrorKind::NatLiteralsUnavailable => f.write_str(
                "a natural number literal needs `data Nat { zero: Nat; succ(n: Nat): Nat; }`",
            )?,
            ErrorKind::InvalidNatOperation { name, reason } => {
                write!(f, "cannot accelerate `{name}`: {reason}")?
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

/// Subterms nested deeper than this print as `…`, keeping messages short and the stack bounded.
const DISPLAY_DEPTH: usize = 32;

struct TermDisplay<'a> {
    kernel: &'a Kernel,
    term: TermId,
    depth: usize,
}

impl fmt::Display for TermDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.depth >= DISPLAY_DEPTH {
            return f.write_str("…");
        }
        let show = |term| TermDisplay {
            kernel: self.kernel,
            term,
            depth: self.depth + 1,
        };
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
            Some(Term::NatLit(n)) => write!(f, "{n}"),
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
