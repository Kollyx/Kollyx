//! Elaborator core: terms with metavariables, values, evaluation (β, δ, ι),
//! readback, pattern unification, and conversion to kernel terms.
//!
//! Nothing here is trusted: every declaration it produces is re-checked by
//! `klx-kernel` from scratch.

use alloc::{
    collections::BTreeMap,
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};

use klx_kernel::{Kernel, Level, Term, TermId};

use crate::syntax::Icit;

// --- Universe levels with metavariables ----------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lv {
    Zero,
    Succ(Rc<Lv>),
    Max(Rc<Lv>, Rc<Lv>),
    IMax(Rc<Lv>, Rc<Lv>),
    Param(usize),
    Meta(usize),
}

impl Lv {
    pub fn succ(self) -> Lv {
        Lv::Succ(Rc::new(self))
    }

    fn subst(&self, univ: &Univ) -> Lv {
        let Some(levels) = univ else {
            return self.clone();
        };
        match self {
            Lv::Param(i) => levels.get(*i).cloned().unwrap_or(Lv::Param(*i)),
            Lv::Succ(a) => a.subst(univ).succ(),
            Lv::Max(a, b) => Lv::Max(Rc::new(a.subst(univ)), Rc::new(b.subst(univ))),
            Lv::IMax(a, b) => Lv::IMax(Rc::new(a.subst(univ)), Rc::new(b.subst(univ))),
            Lv::Zero | Lv::Meta(_) => self.clone(),
        }
    }
}

fn to_kernel_level(l: &Lv) -> Option<Level> {
    Some(match l {
        Lv::Zero => Level::Zero,
        Lv::Param(i) => Level::Param(*i),
        Lv::Succ(a) => to_kernel_level(a)?.succ(),
        Lv::Max(a, b) => to_kernel_level(a)?.max(to_kernel_level(b)?),
        Lv::IMax(a, b) => to_kernel_level(a)?.imax(to_kernel_level(b)?),
        Lv::Meta(_) => return None,
    })
}

fn from_kernel_level(l: &Level) -> Lv {
    match l {
        Level::Zero => Lv::Zero,
        Level::Param(i) => Lv::Param(*i),
        Level::Succ(a) => from_kernel_level(a).succ(),
        Level::Max(a, b) => Lv::Max(Rc::new(from_kernel_level(a)), Rc::new(from_kernel_level(b))),
        Level::IMax(a, b) => Lv::IMax(Rc::new(from_kernel_level(a)), Rc::new(from_kernel_level(b))),
    }
}

// --- Terms and values ------------------------------------------------------------

/// Elaborated terms: de Bruijn indices, binder names kept for printing.
#[derive(Clone, Debug)]
pub enum Tm {
    Var(usize),
    Sort(Lv),
    Pi(String, Icit, Rc<Tm>, Rc<Tm>),
    Lam(String, Icit, Rc<Tm>, Rc<Tm>),
    App(Rc<Tm>, Rc<Tm>),
    Const(String, Vec<Lv>),
    Meta(usize),
    /// A natural number literal (the kernel's `Term::NatLit`).
    Lit(u128),
}

pub type V = Rc<Val>;
pub type Univ = Option<Rc<[Lv]>>;

pub enum Val {
    Sort(Lv),
    Pi(String, Icit, V, Clo),
    Lam(String, Icit, V, Clo),
    /// A variable (by de Bruijn level) or constant applied to arguments.
    Rigid(Head, Vec<V>),
    /// An unsolved metavariable applied to arguments.
    Flex(usize, Vec<V>),
    /// A natural number literal.
    Lit(u128),
}

#[derive(Clone)]
pub enum Head {
    Var(usize),
    Const(String, Vec<Lv>),
}

#[derive(Clone)]
pub struct Clo {
    env: Vec<V>,
    univ: Univ,
    body: Rc<Tm>,
}

pub fn var(level: usize) -> V {
    Rc::new(Val::Rigid(Head::Var(level), Vec::new()))
}

// --- Global signatures and metavariables -------------------------------------------

pub struct RecMeta {
    pub num_params: usize,
    pub num_motives: usize,
    pub owner_motive: usize,
    pub num_indices: usize,
    pub num_minors: usize,
    pub constructors: Vec<String>,
}

pub struct CtorMeta {
    pub index: usize,
    pub num_fields: usize,
    pub recursive: Vec<usize>,
    /// For each recursive field: `None` when direct, or the term building the
    /// functional induction hypothesis in the context `params, fields before
    /// it, rec, field` (from the kernel's `InductiveView`).
    pub ih_builders: Vec<Option<Rc<Tm>>>,
}

pub struct Sig {
    pub universe_params: usize,
    pub ty: Rc<Tm>,
    /// Bodies of definitions (unfolded by δ); theorems and axioms have none.
    pub body: Option<Rc<Tm>>,
    pub recursor: Option<RecMeta>,
    pub constructor: Option<CtorMeta>,
    /// Declaration order: with lazy δ, the later definition unfolds first.
    pub height: usize,
}

pub struct MetaEntry {
    /// Closed type (a Π over the context the metavariable was created in).
    pub ty: V,
    pub solution: Option<V>,
    /// The context it was created in (names and types, by level): a goal of a
    /// tactic proof is an unsolved metavariable in its context.
    pub names: Vec<String>,
    pub ctx: Vec<V>,
    pub target: V,
}

enum Assignment {
    Term(usize),
    Level(usize),
}

pub struct Elab {
    pub kernel: Kernel,
    pub sigs: BTreeMap<String, Sig>,
    pub metas: Vec<MetaEntry>,
    pub level_metas: Vec<Option<Lv>>,
    assignments: Vec<Assignment>,
    recording_assignments: bool,
    /// Universe parameter names of the declaration being elaborated.
    pub universe_names: Vec<String>,
    /// Families declared with `class`.
    pub classes: alloc::collections::BTreeSet<String>,
    /// Definitions declared with `instance`, in declaration order.
    pub instances: Vec<String>,
    /// Lazily indexed instances grouped by target class name for fast lookup.
    pub(crate) instances_by_class: BTreeMap<String, Vec<(usize, String)>>,
    pub(crate) instances_fallback: Vec<(usize, String)>,
    pub(crate) instances_indexed_len: usize,
    /// Instance arguments waiting for instance search.
    pub(crate) pending_instances: Vec<crate::instances::Pending>,
    /// Lemmas marked `@[simp]`, in declaration order.
    pub simp_lemmas: Vec<String>,
    /// Values of the `let` names in scope, by de Bruijn level: `whnf` and
    /// unification unfold them, as they unfold definitions.
    pub(crate) local_values: BTreeMap<usize, V>,
    /// Terms referred to by `Expr::Term`.
    pub(crate) quoted_terms: Vec<Tm>,
    /// Definitions the kernel computes in binary on literals.
    pub(crate) nat_ops: BTreeMap<String, klx_kernel::NatOp>,
    /// Non-`pub` declarations from imported modules that opted into visibility control.
    pub private_decls: BTreeMap<String, String>,
    /// Proof-time warnings accumulated during declaration checking.
    pub warnings: Vec<crate::ProofWarning>,
    /// `derive` continuations awaiting unused-hypothesis (`PW003`) check after tactic completion:
    /// `(name, span, meta_id, ctx_depth)`.
    pub(crate) pending_derives: Vec<(String, crate::Span, usize, usize)>,
    /// Goal + local hypothesis snapshots captured per tactic step for LSP.
    pub goal_snapshots: Vec<crate::GoalSnapshot>,
}

impl Default for Elab {
    fn default() -> Self {
        Self::new()
    }
}

impl Elab {
    pub fn new() -> Self {
        Self {
            kernel: Kernel::new(),
            sigs: BTreeMap::new(),
            metas: Vec::new(),
            level_metas: Vec::new(),
            assignments: Vec::new(),
            recording_assignments: false,
            universe_names: Vec::new(),
            classes: alloc::collections::BTreeSet::new(),
            instances: Vec::new(),
            instances_by_class: BTreeMap::new(),
            instances_fallback: Vec::new(),
            instances_indexed_len: 0,
            pending_instances: Vec::new(),
            simp_lemmas: Vec::new(),
            local_values: BTreeMap::new(),
            quoted_terms: Vec::new(),
            nat_ops: BTreeMap::new(),
            private_decls: BTreeMap::new(),
            warnings: Vec::new(),
            pending_derives: Vec::new(),
            goal_snapshots: Vec::new(),
        }
    }

    /// Keep successful assignments. On failure, undo only writes made by this
    /// attempt and drop its new metavariables. Nested attempts share the trail.
    pub(crate) fn attempt<T, E>(
        &mut self,
        run: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let outer = core::mem::replace(&mut self.recording_assignments, true);
        let (terms, levels, start) = (
            self.metas.len(),
            self.level_metas.len(),
            self.assignments.len(),
        );
        let pending = self.pending_instances.len();
        let result = run(self);
        if result.is_err() {
            self.pending_instances.truncate(pending);
            for assignment in self.assignments.drain(start..).rev() {
                match assignment {
                    Assignment::Term(id) => self.metas[id].solution = None,
                    Assignment::Level(id) => self.level_metas[id] = None,
                }
            }
            self.metas.truncate(terms);
            self.level_metas.truncate(levels);
        }
        self.recording_assignments = outer;
        if !outer {
            self.assignments.clear();
        }
        result
    }

    /// Inspect a speculative result without keeping its assignments or new
    /// metavariables. The returned value must not reference those metavariables.
    pub(crate) fn probe<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        self.attempt(|this| Err::<(), _>(run(this))).unwrap_err()
    }

    // --- Evaluation ------------------------------------------------------------

    pub fn eval(&self, env: &[V], univ: &Univ, t: &Tm) -> V {
        match t {
            Tm::Var(i) => env[env.len() - 1 - i].clone(),
            Tm::Sort(l) => Rc::new(Val::Sort(l.subst(univ))),
            Tm::Pi(n, icit, a, b) => Rc::new(Val::Pi(
                n.clone(),
                *icit,
                self.eval(env, univ, a),
                Clo {
                    env: env.to_vec(),
                    univ: univ.clone(),
                    body: b.clone(),
                },
            )),
            Tm::Lam(n, icit, a, b) => Rc::new(Val::Lam(
                n.clone(),
                *icit,
                self.eval(env, univ, a),
                Clo {
                    env: env.to_vec(),
                    univ: univ.clone(),
                    body: b.clone(),
                },
            )),
            Tm::App(f, a) => {
                let f = self.eval(env, univ, f);
                let a = self.eval(env, univ, a);
                self.apply(&f, a)
            }
            // Definitions stay folded: `add m n` is unfolded only when needed
            // (see `whnf` and the lazy δ step of `unify`).
            Tm::Const(name, levels) => {
                let levels: Vec<Lv> = levels.iter().map(|l| l.subst(univ)).collect();
                Rc::new(Val::Rigid(Head::Const(name.clone(), levels), Vec::new()))
            }
            Tm::Meta(m) => match &self.metas[*m].solution {
                Some(v) => v.clone(),
                None => Rc::new(Val::Flex(*m, Vec::new())),
            },
            Tm::Lit(n) => Rc::new(Val::Lit(*n)),
        }
    }

    pub fn inst(&self, clo: &Clo, arg: V) -> V {
        let mut env = clo.env.clone();
        env.push(arg);
        self.eval(&env, &clo.univ, &clo.body)
    }

    pub fn apply(&self, f: &V, arg: V) -> V {
        match &**f {
            Val::Lam(_, _, _, clo) => self.inst(clo, arg),
            Val::Rigid(head, spine) => {
                if matches!(head, Head::Const(name, levels) if name == "Nat.succ" && levels.is_empty())
                    && spine.is_empty()
                    && self.kernel.nat_literals_available()
                    && let Val::Lit(n) = &*self.whnf(&arg)
                    && let Some(next) = n.checked_add(1)
                {
                    return Rc::new(Val::Lit(next));
                }
                let mut spine = spine.clone();
                spine.push(arg);
                let value = Rc::new(Val::Rigid(head.clone(), spine));
                self.iota(&value).unwrap_or(value)
            }
            Val::Flex(m, spine) => match &self.metas[*m].solution {
                Some(solution) => {
                    let mut value = solution.clone();
                    for a in spine {
                        value = self.apply(&value, a.clone());
                    }
                    self.apply(&value, arg)
                }
                None => {
                    let mut spine = spine.clone();
                    spine.push(arg);
                    Rc::new(Val::Flex(*m, spine))
                }
            },
            // Ill-typed application: elaboration reports a type error before
            // such a value is ever inspected.
            Val::Sort(_) | Val::Pi(..) | Val::Lit(_) => f.clone(),
        }
    }

    /// Resolves solved metavariables at the head.
    pub fn force(&self, v: &V) -> V {
        if let Val::Flex(m, spine) = &**v
            && let Some(solution) = &self.metas[*m].solution
        {
            let mut value = solution.clone();
            for a in spine {
                value = self.apply(&value, a.clone());
            }
            return self.force(&value);
        }
        // A recursor on a literal left unreduced by `iota` (a deferred
        // induction hypothesis): reduce it now that it is inspected.
        if let Val::Rigid(Head::Const(..), spine) = &**v
            && matches!(spine.last().map(|a| &**a), Some(Val::Lit(_)))
            && let Some(reduced) = self.iota(v)
        {
            return self.force(&reduced);
        }
        v.clone()
    }

    /// The height of a definition applied to arguments, if `v` is one.
    fn unfold_height(&self, v: &Val) -> Option<usize> {
        match v {
            Val::Rigid(Head::Const(name, _), _) => {
                let sig = self.sigs.get(name)?;
                sig.body.as_ref().map(|_| sig.height)
            }
            _ => None,
        }
    }

    /// One δ step: a definition applied to arguments, with its body unfolded.
    fn unfold(&self, v: &V) -> V {
        let Val::Rigid(Head::Const(name, levels), spine) = &**v else {
            return v.clone();
        };
        if let Some(value) = self.accelerate(name, spine) {
            return value;
        }
        let Some(body) = self.sigs.get(name).and_then(|s| s.body.clone()) else {
            return v.clone();
        };
        let mut value = self.eval(&[], &Some(levels.clone().into()), &body);
        for arg in spine {
            value = self.apply(&value, arg.clone());
        }
        value
    }

    /// An accelerated operation applied to two numbers, computed as the kernel
    /// computes it (see `Kernel::register_nat_op`).
    fn accelerate(&self, name: &str, spine: &[V]) -> Option<V> {
        let op = self.nat_ops.get(name)?;
        let [m, n] = spine else {
            return None;
        };
        let (m, n) = (self.nat_value(m)?, self.nat_value(n)?);
        Some(match op.compute(m, n)? {
            klx_kernel::NatResult::Nat(value) => Rc::new(Val::Lit(value)),
            klx_kernel::NatResult::Bool(value) => Rc::new(Val::Rigid(
                Head::Const(
                    if value { "Bool.true" } else { "Bool.false" }.into(),
                    Vec::new(),
                ),
                Vec::new(),
            )),
        })
    }

    /// The number a value of type `Nat` denotes, if it is a literal, `Nat.zero`,
    /// or `Nat.succ` of one of those.
    pub(crate) fn nat_value(&self, v: &V) -> Option<u128> {
        let mut successors: u128 = 0;
        let mut v = self.whnf(v);
        loop {
            match &*v {
                Val::Lit(n) => return n.checked_add(successors),
                Val::Rigid(Head::Const(name, _), spine)
                    if name == "Nat.zero" && spine.is_empty() =>
                {
                    return Some(successors);
                }
                Val::Rigid(Head::Const(name, _), spine)
                    if name == "Nat.succ" && spine.len() == 1 =>
                {
                    successors = successors.checked_add(1)?;
                    v = self.whnf(&spine[0]);
                }
                _ => return None,
            }
        }
    }

    /// A literal as the constructor it stands for: `Nat.zero`, or `Nat.succ`
    /// of the literal below it.
    pub(crate) fn nat_constructor(n: u128) -> V {
        match n.checked_sub(1) {
            None => Rc::new(Val::Rigid(
                Head::Const("Nat.zero".into(), Vec::new()),
                Vec::new(),
            )),
            Some(previous) => Rc::new(Val::Rigid(
                Head::Const("Nat.succ".into(), Vec::new()),
                alloc::vec![Rc::new(Val::Lit(previous))],
            )),
        }
    }

    /// Weak head normal form: solved metavariables and definitions at the
    /// head are unfolded until a λ, Π, sort, constructor, variable, axiom,
    /// stuck recursor or unsolved metavariable shows.
    pub fn whnf(&self, v: &V) -> V {
        let mut v = self.force(v);
        loop {
            if self.unfold_height(&v).is_some() {
                v = self.force(&self.unfold(&v));
            } else if let Some(value) = self.unfold_local(&v) {
                v = self.force(&value);
            } else {
                return v;
            }
        }
    }

    /// ζ: a `let` name in scope, applied to arguments, replaced by its value.
    pub(crate) fn unfold_local(&self, v: &V) -> Option<V> {
        let Val::Rigid(Head::Var(level), spine) = &**v else {
            return None;
        };
        let mut value = self.local_values.get(level)?.clone();
        for arg in spine {
            value = self.apply(&value, arg.clone());
        }
        Some(value)
    }

    /// ι: a recursor applied to a constructor reduces to the constructor's case.
    fn iota(&self, value: &V) -> Option<V> {
        let Val::Rigid(Head::Const(name, levels), args) = &**value else {
            return None;
        };
        // Quotients: `Quot.lift … (Quot.mk … a) ⟶ f a`, `Quot.ind … (Quot.mk … a) ⟶ p a`.
        let quotient_arity = match name.as_str() {
            "Quot.lift" => Some(6),
            "Quot.ind" => Some(5),
            _ => None,
        };
        if let Some(arity) = quotient_arity {
            if args.len() != arity
                || self.kernel.declaration(name).map(|d| d.kind)
                    != Some(klx_kernel::DeclKind::Quotient)
            {
                return None;
            }
            let quotient = self.whnf(args.last()?);
            let Val::Rigid(Head::Const(mk, _), mk_args) = &*quotient else {
                return None;
            };
            if mk != "Quot.mk" || mk_args.len() != 3 {
                return None;
            }
            return Some(self.apply(&args[3], mk_args[2].clone()));
        }
        let rec = self.sigs.get(name)?.recursor.as_ref()?;
        let p = rec.num_params;
        if args.len() != p + rec.num_motives + rec.num_minors + rec.num_indices + 1 {
            return None;
        }
        let mut major = self.whnf(args.last()?);
        if let Val::Lit(n) = &*major {
            major = Self::nat_constructor(*n);
        }
        let Val::Rigid(Head::Const(ctor, ctor_levels), ctor_args) = &*major else {
            return None;
        };
        let info = self.sigs.get(ctor)?.constructor.as_ref()?;
        if rec.constructors.get(info.index) != Some(ctor) || ctor_args.len() != p + info.num_fields
        {
            return None;
        }
        let fields = &ctor_args[p..];
        let mut result = args[p + rec.num_motives + info.index].clone();
        for field in fields {
            result = self.apply(&result, field.clone());
        }
        if info.recursive.is_empty() {
            return Some(result);
        }
        let mut ty = self.eval(&[], &Some(ctor_levels.clone().into()), &self.sigs[ctor].ty);
        let mut target_recs = Vec::new();
        let mut indices = Vec::new();
        for (position, arg) in args[..p].iter().chain(fields).enumerate() {
            let forced = self.whnf(&ty);
            let Val::Pi(_, _, domain, clo) = &*forced else {
                return None;
            };
            if position >= p
                && let Some(r) = info.recursive.iter().position(|f| *f == position - p)
            {
                let mut cur = self.whnf(domain);
                while let Val::Pi(_, _, _, bclo) = &*cur {
                    cur = self.whnf(&self.inst(bclo, Rc::new(Val::Sort(Lv::Zero))));
                }
                let Val::Rigid(Head::Const(fam_name, _), family_args) = &*cur else {
                    return None;
                };
                target_recs.push(format!("{fam_name}.rec"));
                if info.ih_builders[r].is_none() {
                    indices.push(family_args[p..].to_vec());
                }
            }
            ty = self.inst(clo, arg.clone());
        }
        let fixed = &args[..p + rec.num_motives + rec.num_minors];
        let mut direct = indices.into_iter();
        for ((field, target_rec), builder) in info
            .recursive
            .iter()
            .zip(&target_recs)
            .zip(&info.ih_builders)
        {
            let ih = match builder {
                None => {
                    let mut ih_args = fixed.to_vec();
                    ih_args.extend(direct.next()?);
                    ih_args.push(fields[*field].clone());
                    let ih = Rc::new(Val::Rigid(
                        Head::Const(target_rec.clone(), levels.clone()),
                        ih_args,
                    ));
                    // On a literal, the hypothesis is reduced only if the case
                    // inspects it (see `force`): eagerly, `pred(1000000)` would
                    // recurse a million times, as the kernel avoids with laziness.
                    if matches!(&*fields[*field], Val::Lit(_)) {
                        ih
                    } else {
                        self.iota(&ih).unwrap_or(ih)
                    }
                }
                Some(term) => {
                    // `λ binders, rec indices (field binders)`.
                    let rec_head = Rc::new(Val::Rigid(
                        Head::Const(target_rec.clone(), levels.clone()),
                        fixed.to_vec(),
                    ));
                    let mut env: Vec<V> = args[..p].to_vec();
                    env.extend(fields[..*field].iter().cloned());
                    env.push(rec_head);
                    env.push(fields[*field].clone());
                    self.eval(&env, &Some(ctor_levels.clone().into()), term)
                }
            };
            result = self.apply(&result, ih);
        }
        Some(result)
    }

    pub fn quote(&self, depth: usize, v: &V) -> Tm {
        let v = self.force(v);
        match &*v {
            Val::Sort(l) => Tm::Sort(l.clone()),
            Val::Pi(n, icit, a, clo) => Tm::Pi(
                n.clone(),
                *icit,
                Rc::new(self.quote(depth, a)),
                Rc::new(self.quote(depth + 1, &self.inst(clo, var(depth)))),
            ),
            Val::Lam(n, icit, a, clo) => Tm::Lam(
                n.clone(),
                *icit,
                Rc::new(self.quote(depth, a)),
                Rc::new(self.quote(depth + 1, &self.inst(clo, var(depth)))),
            ),
            Val::Rigid(head, spine) => {
                let head = match head {
                    Head::Var(level) => Tm::Var(depth - 1 - level),
                    Head::Const(n, ls) => Tm::Const(n.clone(), ls.clone()),
                };
                spine.iter().fold(head, |t, a| {
                    Tm::App(Rc::new(t), Rc::new(self.quote(depth, a)))
                })
            }
            Val::Flex(m, spine) => spine.iter().fold(Tm::Meta(*m), |t, a| {
                Tm::App(Rc::new(t), Rc::new(self.quote(depth, a)))
            }),
            Val::Lit(n) => Tm::Lit(*n),
        }
    }

    // --- Metavariables ------------------------------------------------------------

    pub fn fresh_level(&mut self) -> Lv {
        self.level_metas.push(None);
        Lv::Meta(self.level_metas.len() - 1)
    }

    /// A metavariable of type `ty` in a context with variable types `ctx`
    /// (by level), returned applied to every context variable.
    pub fn fresh_meta(&mut self, names: &[String], ctx: &[V], ty: &V) -> Tm {
        let n = ctx.len();
        let mut closed = self.quote(n, ty);
        for i in (0..n).rev() {
            closed = Tm::Pi(
                "x".into(),
                Icit::Explicit,
                Rc::new(self.quote(i, &ctx[i])),
                Rc::new(closed),
            );
        }
        let closed_ty = self.eval(&[], &None, &closed);
        self.metas.push(MetaEntry {
            ty: closed_ty,
            solution: None,
            names: names.to_vec(),
            ctx: ctx.to_vec(),
            target: ty.clone(),
        });
        let id = self.metas.len() - 1;
        (0..n).fold(Tm::Meta(id), |t, i| {
            Tm::App(Rc::new(t), Rc::new(Tm::Var(n - 1 - i)))
        })
    }

    pub fn zonk_level(&self, l: &Lv) -> Lv {
        let zonked = match l {
            Lv::Meta(m) => match &self.level_metas[*m] {
                Some(solution) => return self.zonk_level(solution),
                None => return l.clone(),
            },
            Lv::Succ(a) => self.zonk_level(a).succ(),
            Lv::Max(a, b) => Lv::Max(Rc::new(self.zonk_level(a)), Rc::new(self.zonk_level(b))),
            Lv::IMax(a, b) => Lv::IMax(Rc::new(self.zonk_level(a)), Rc::new(self.zonk_level(b))),
            Lv::Zero | Lv::Param(_) => l.clone(),
        };
        // Simplify with the kernel's smart constructors when fully known.
        match to_kernel_level(&zonked) {
            Some(k) => from_kernel_level(&k),
            None => zonked,
        }
    }

    // --- Unification -----------------------------------------------------------------

    pub fn unify_level(&mut self, a: &Lv, b: &Lv) -> Result<(), String> {
        let a = self.zonk_level(a);
        let b = self.zonk_level(b);
        if a == b {
            return Ok(());
        }
        match (&a, &b) {
            (Lv::Meta(m), other) | (other, Lv::Meta(m)) => {
                if level_mentions(other, *m) {
                    return Err("cyclic universe constraint".into());
                }
                if self.recording_assignments {
                    self.assignments.push(Assignment::Level(*m));
                }
                self.level_metas[*m] = Some(other.clone());
                Ok(())
            }
            (Lv::Succ(x), Lv::Succ(y)) => self.unify_level(&(**x).clone(), &(**y).clone()),
            // `max a b =?= max c d` (or `imax`) with metavariables: try `a = c, b = d`
            // first (a sufficient condition, as in Lean), undoing it if it fails.
            (Lv::Max(x1, y1), Lv::Max(x2, y2)) | (Lv::IMax(x1, y1), Lv::IMax(x2, y2))
                if level_has_meta(&a) || level_has_meta(&b) =>
            {
                let saved = self.level_metas.clone();
                let (x1, y1, x2, y2) = (
                    (**x1).clone(),
                    (**y1).clone(),
                    (**x2).clone(),
                    (**y2).clone(),
                );
                let result = self
                    .unify_level(&x1, &x2)
                    .and_then(|()| self.unify_level(&y1, &y2));
                if result.is_err() {
                    self.level_metas = saved;
                    return Err(format!(
                        "cannot solve universe constraint {} = {}",
                        show_level(&a),
                        show_level(&b)
                    ));
                }
                Ok(())
            }
            _ => match (to_kernel_level(&a), to_kernel_level(&b)) {
                (Some(x), Some(y)) if x.equivalent(&y) => Ok(()),
                (Some(_), Some(_)) => Err(format!(
                    "universe mismatch: {} ≠ {}",
                    show_level(&a),
                    show_level(&b)
                )),
                _ => Err(format!(
                    "cannot solve universe constraint {} = {}",
                    show_level(&a),
                    show_level(&b)
                )),
            },
        }
    }

    /// Unification with lazy δ (as Lean's `lazy_delta_reduction`): definitions
    /// stay folded; `f args =?= f args'` first tries the arguments (undoing any
    /// assignment if that fails), and otherwise the definition declared last is
    /// unfolded one step — both when they were declared together — and the
    /// comparison is retried. So `add ?a ?b =?= add 2 3` solves `?a := 2,
    /// ?b := 3` instead of comparing two computed values.
    pub fn unify(&mut self, depth: usize, a: &V, b: &V) -> Result<(), String> {
        let a = self.force(a);
        let b = self.force(b);
        if Rc::ptr_eq(&a, &b) {
            return Ok(());
        }
        // `let` names: compare them as written first (so a metavariable can
        // take the name itself), then unfold them.
        let (la, lb) = (self.unfold_local(&a), self.unfold_local(&b));
        if la.is_some() || lb.is_some() {
            if self
                .attempt(|this| this.unify_shallow(depth, &a, &b))
                .is_ok()
            {
                return Ok(());
            }
            return self.unify(depth, &la.unwrap_or(a), &lb.unwrap_or(b));
        }
        let (ha, hb) = (self.unfold_height(&a), self.unfold_height(&b));
        let flex = matches!(&*a, Val::Flex(..)) || matches!(&*b, Val::Flex(..));
        if flex || (ha.is_none() && hb.is_none()) {
            return self.unify_shallow(depth, &a, &b);
        }
        if let (Val::Rigid(Head::Const(n1, _), _), Val::Rigid(Head::Const(n2, _), _)) = (&*a, &*b)
            && n1 == n2
            && self
                .attempt(|this| this.unify_shallow(depth, &a, &b))
                .is_ok()
        {
            return Ok(());
        }
        let (a, b) = match (ha, hb) {
            (Some(x), Some(y)) if x > y => (self.unfold(&a), b),
            (Some(x), Some(y)) if y > x => (a, self.unfold(&b)),
            (Some(_), Some(_)) => (self.unfold(&a), self.unfold(&b)),
            (Some(_), None) => (self.unfold(&a), b),
            (None, _) => (a, self.unfold(&b)),
        };
        self.unify(depth, &a, &b)
    }

    /// One structural step of unification (recursive calls go through `unify`).
    pub(crate) fn unify_shallow(&mut self, depth: usize, a: &V, b: &V) -> Result<(), String> {
        let (a, b) = (a.clone(), b.clone());
        match (&*a, &*b) {
            (Val::Sort(x), Val::Sort(y)) => self.unify_level(x, y),
            (Val::Lit(x), Val::Lit(y)) => {
                if x == y {
                    Ok(())
                } else {
                    Err("different numbers".into())
                }
            }
            (Val::Lit(n), Val::Rigid(..)) => {
                let constructor = Self::nat_constructor(*n);
                self.unify(depth, &constructor, &b)
            }
            (Val::Rigid(..), Val::Lit(n)) => {
                let constructor = Self::nat_constructor(*n);
                self.unify(depth, &a, &constructor)
            }
            (Val::Pi(_, _, a1, c1), Val::Pi(_, _, a2, c2))
            | (Val::Lam(_, _, a1, c1), Val::Lam(_, _, a2, c2)) => {
                self.unify(depth, a1, a2)?;
                let x = var(depth);
                let l = self.inst(c1, x.clone());
                let r = self.inst(c2, x);
                self.unify(depth + 1, &l, &r)
            }
            (Val::Lam(_, _, _, c), _) => {
                let x = var(depth);
                let l = self.inst(c, x.clone());
                let r = self.apply(&b, x);
                self.unify(depth + 1, &l, &r)
            }
            (_, Val::Lam(_, _, _, c)) => {
                let x = var(depth);
                let l = self.apply(&a, x.clone());
                let r = self.inst(c, x);
                self.unify(depth + 1, &l, &r)
            }
            (Val::Rigid(h1, s1), Val::Rigid(h2, s2)) => {
                match (h1, h2) {
                    (Head::Var(x), Head::Var(y)) if x == y => {}
                    (Head::Const(n1, l1), Head::Const(n2, l2))
                        if n1 == n2 && l1.len() == l2.len() =>
                    {
                        for (x, y) in l1.iter().zip(l2) {
                            self.unify_level(x, y)?;
                        }
                    }
                    _ => return Err("different heads".into()),
                }
                if s1.len() != s2.len() {
                    return Err("different number of arguments".into());
                }
                for (x, y) in s1.iter().zip(s2) {
                    self.unify(depth, x, y)?;
                }
                Ok(())
            }
            (Val::Flex(m1, s1), Val::Flex(m2, s2)) if m1 == m2 && s1.len() == s2.len() => {
                let s1 = s1.clone();
                let s2 = s2.clone();
                for (x, y) in s1.iter().zip(&s2) {
                    self.unify(depth, x, y)?;
                }
                Ok(())
            }
            (Val::Flex(m, spine), _) => {
                let (m, spine) = (*m, spine.clone());
                self.solve(depth, m, &spine, &b)
            }
            (_, Val::Flex(m, spine)) => {
                let (m, spine) = (*m, spine.clone());
                self.solve(depth, m, &spine, &a)
            }
            _ => Err("different shapes".into()),
        }
    }

    /// Miller pattern: `?m x₁ … xₙ =?= rhs` with distinct bound variables.
    fn solve(&mut self, depth: usize, m: usize, spine: &[V], rhs: &V) -> Result<(), String> {
        let mut ren = BTreeMap::new();
        for (i, arg) in spine.iter().enumerate() {
            match &*self.force(arg) {
                Val::Rigid(Head::Var(level), args)
                    if args.is_empty() && !ren.contains_key(level) =>
                {
                    ren.insert(*level, i);
                }
                _ => {
                    return Err(
                        "cannot infer this: its arguments are not distinct variables (not a pattern)"
                            .into(),
                    );
                }
            }
        }
        let body = self.rename(m, spine.len(), depth, &ren, rhs)?;
        let solution = (0..spine.len()).fold(body, |body, _| {
            Tm::Lam(
                "x".into(),
                Icit::Explicit,
                Rc::new(Tm::Sort(Lv::Zero)),
                Rc::new(body),
            )
        });
        // Binder types of the solution come from the metavariable's type.
        let solution = self.annotate_lams(&solution, &self.metas[m].ty.clone(), 0);
        let value = self.eval(&[], &None, &solution);
        if self.recording_assignments {
            self.assignments.push(Assignment::Term(m));
        }
        self.metas[m].solution = Some(value);
        // The solution must have the metavariable's type (this also fixes
        // universe levels, e.g. the motive's `Sort ?v`).
        let ty = self.infer_core(&mut Vec::new(), &solution)?;
        let expected = self.metas[m].ty.clone();
        self.unify(0, &ty, &expected)
    }

    /// Replaces the placeholder domains of a solution `λ x…, body` with the
    /// domains of the metavariable's Π type.
    fn annotate_lams(&self, t: &Tm, ty: &V, depth: usize) -> Tm {
        match (t, &*self.whnf(ty)) {
            (Tm::Lam(n, icit, _, body), Val::Pi(_, _, domain, clo)) => {
                let codomain = self.inst(clo, var(depth));
                Tm::Lam(
                    n.clone(),
                    *icit,
                    Rc::new(self.quote(depth, domain)),
                    Rc::new(self.annotate_lams(body, &codomain, depth + 1)),
                )
            }
            _ => t.clone(),
        }
    }

    fn rename(
        &self,
        m: usize,
        dom: usize,
        cod: usize,
        ren: &BTreeMap<usize, usize>,
        v: &V,
    ) -> Result<Tm, String> {
        let v = self.force(v);
        let spine = |head: Tm, args: &[V]| -> Result<Tm, String> {
            let mut t = head;
            for a in args {
                t = Tm::App(Rc::new(t), Rc::new(self.rename(m, dom, cod, ren, a)?));
            }
            Ok(t)
        };
        match &*v {
            Val::Flex(m2, args) => {
                if *m2 == m {
                    return Err("cannot solve: the value would contain itself".into());
                }
                spine(Tm::Meta(*m2), args)
            }
            Val::Rigid(Head::Var(level), args) => match ren.get(level) {
                Some(new) => spine(Tm::Var(dom - 1 - new), args),
                None => Err("cannot infer this: it depends on a variable out of scope".into()),
            },
            Val::Rigid(Head::Const(n, ls), args) => spine(Tm::Const(n.clone(), ls.clone()), args),
            Val::Sort(l) => Ok(Tm::Sort(l.clone())),
            Val::Lit(n) => Ok(Tm::Lit(*n)),
            Val::Pi(n, icit, a, clo) | Val::Lam(n, icit, a, clo) => {
                let domain = self.rename(m, dom, cod, ren, a)?;
                let mut inner = ren.clone();
                inner.insert(cod, dom);
                let body = self.rename(m, dom + 1, cod + 1, &inner, &self.inst(clo, var(cod)))?;
                Ok(if matches!(&*v, Val::Pi(..)) {
                    Tm::Pi(n.clone(), *icit, Rc::new(domain), Rc::new(body))
                } else {
                    Tm::Lam(n.clone(), *icit, Rc::new(domain), Rc::new(body))
                })
            }
        }
    }

    /// Type of an elaborated term (no checking: the term is already well formed).
    pub fn infer_core(&mut self, ctx: &mut Vec<V>, t: &Tm) -> Result<V, String> {
        let env: Vec<V> = (0..ctx.len()).map(var).collect();
        match t {
            Tm::Var(i) => Ok(ctx[ctx.len() - 1 - i].clone()),
            Tm::Sort(l) => Ok(Rc::new(Val::Sort(l.clone().succ()))),
            Tm::Pi(_, _, a, b) => {
                let ta = self.infer_core(ctx, a)?;
                let la = self.sort_level(&ta)?;
                ctx.push(self.eval(&env, &None, a));
                let tb = self.infer_core(ctx, b);
                ctx.pop();
                let lb = self.sort_level(&tb?)?;
                Ok(Rc::new(Val::Sort(Lv::IMax(Rc::new(la), Rc::new(lb)))))
            }
            Tm::Lam(n, icit, a, b) => {
                let domain = self.eval(&env, &None, a);
                ctx.push(domain.clone());
                let tb = self.infer_core(ctx, b);
                let quoted = tb.map(|tb| self.quote(ctx.len(), &tb));
                ctx.pop();
                Ok(Rc::new(Val::Pi(
                    n.clone(),
                    *icit,
                    domain,
                    Clo {
                        env,
                        univ: None,
                        body: Rc::new(quoted?),
                    },
                )))
            }
            Tm::App(f, a) => {
                let tf = self.infer_core(ctx, f)?;
                match &*self.whnf(&tf) {
                    Val::Pi(_, _, _, clo) => Ok(self.inst(clo, self.eval(&env, &None, a))),
                    _ => Err("expected a function".into()),
                }
            }
            Tm::Const(n, ls) => {
                let sig = self
                    .sigs
                    .get(n)
                    .ok_or_else(|| format!("unknown constant `{n}`"))?;
                Ok(self.eval(&[], &Some(ls.clone().into()), &sig.ty))
            }
            Tm::Meta(m) => Ok(self.metas[*m].ty.clone()),
            Tm::Lit(_) => Ok(Rc::new(Val::Rigid(
                Head::Const("Nat".into(), Vec::new()),
                Vec::new(),
            ))),
        }
    }

    /// The level `l` of a type whose type is `Sort l`.
    pub fn sort_level(&mut self, ty: &V) -> Result<Lv, String> {
        match &*self.whnf(ty) {
            Val::Sort(l) => Ok(l.clone()),
            _ => {
                let l = self.fresh_level();
                self.unify(0, ty, &Rc::new(Val::Sort(l.clone())))
                    .map_err(|_| "expected a type".to_string())?;
                Ok(l)
            }
        }
    }

    // --- Zonking and translation to the kernel -------------------------------------------

    /// Substitutes solved metavariables; fails on unsolved ones.
    pub fn zonk(&self, depth: usize, t: &Tm) -> Result<Tm, String> {
        Ok(match t {
            Tm::Var(i) => Tm::Var(*i),
            Tm::Lit(n) => Tm::Lit(*n),
            Tm::Sort(l) => Tm::Sort(self.zonk_level_strict(l)?),
            Tm::Const(n, ls) => Tm::Const(
                n.clone(),
                ls.iter()
                    .map(|l| self.zonk_level_strict(l))
                    .collect::<Result<_, _>>()?,
            ),
            Tm::Pi(n, icit, a, b) | Tm::Lam(n, icit, a, b) => {
                let a = Rc::new(self.zonk(depth, a)?);
                let b = Rc::new(self.zonk(depth + 1, b)?);
                if matches!(t, Tm::Pi(..)) {
                    Tm::Pi(n.clone(), *icit, a, b)
                } else {
                    Tm::Lam(n.clone(), *icit, a, b)
                }
            }
            Tm::Meta(_) | Tm::App(..) => {
                let mut args = Vec::new();
                let mut head = t;
                while let Tm::App(f, a) = head {
                    args.push(a.clone());
                    head = f;
                }
                args.reverse();
                match head {
                    Tm::Meta(m) => match &self.metas[*m].solution {
                        Some(solution) => {
                            let env: Vec<V> = (0..depth).map(var).collect();
                            let mut value = solution.clone();
                            for a in &args {
                                value = self.apply(&value, self.eval(&env, &None, a));
                            }
                            return self.zonk(depth, &self.quote(depth, &value));
                        }
                        None => return Err("unsolved".into()),
                    },
                    _ => {
                        let mut out = self.zonk(depth, head)?;
                        for a in &args {
                            out = Tm::App(Rc::new(out), Rc::new(self.zonk(depth, a)?));
                        }
                        out
                    }
                }
            }
        })
    }

    fn zonk_level_strict(&self, l: &Lv) -> Result<Lv, String> {
        let z = self.zonk_level(l);
        if level_has_meta(&z) {
            Err("universe".into())
        } else {
            Ok(z)
        }
    }

    /// A zonked term (no metavariables) as a kernel term.
    pub fn kernel_term(&mut self, t: &Tm) -> TermId {
        let term = match t {
            Tm::Var(i) => Term::Var(*i),
            Tm::Sort(l) => Term::Sort(to_kernel_level(l).expect("zonked level")),
            Tm::Pi(_, _, a, b) => Term::Pi {
                domain: self.kernel_term(a),
                codomain: self.kernel_term(b),
            },
            Tm::Lam(_, _, a, b) => Term::Lam {
                domain: self.kernel_term(a),
                body: self.kernel_term(b),
            },
            Tm::App(f, a) => Term::App {
                function: self.kernel_term(f),
                argument: self.kernel_term(a),
            },
            Tm::Const(n, ls) => Term::Const {
                name: n.clone(),
                levels: ls
                    .iter()
                    .map(|l| to_kernel_level(l).expect("zonked level"))
                    .collect(),
            },
            Tm::Lit(n) => Term::NatLit(*n),
            Tm::Meta(_) => unreachable!("zonked terms have no metavariables"),
        };
        self.kernel.alloc(term)
    }

    /// A kernel term as an elaborated term (binders named `x`, all explicit).
    pub fn elab_term(&self, id: TermId) -> Tm {
        match self.kernel.term(id).expect("kernel term").clone() {
            Term::Var(i) => Tm::Var(i),
            Term::Sort(l) => Tm::Sort(from_kernel_level(&l)),
            Term::Pi { domain, codomain } => Tm::Pi(
                "x".into(),
                Icit::Explicit,
                Rc::new(self.elab_term(domain)),
                Rc::new(self.elab_term(codomain)),
            ),
            Term::Lam { domain, body } => Tm::Lam(
                "x".into(),
                Icit::Explicit,
                Rc::new(self.elab_term(domain)),
                Rc::new(self.elab_term(body)),
            ),
            Term::App { function, argument } => Tm::App(
                Rc::new(self.elab_term(function)),
                Rc::new(self.elab_term(argument)),
            ),
            Term::Let { value, body, .. } => {
                // Not produced by the kernel's generated declarations.
                let _ = (value, body);
                Tm::Sort(Lv::Zero)
            }
            Term::Const { name, levels } => {
                Tm::Const(name, levels.iter().map(from_kernel_level).collect())
            }
            Term::NatLit(n) => Tm::Lit(n),
        }
    }
}

fn level_mentions(l: &Lv, m: usize) -> bool {
    match l {
        Lv::Meta(x) => *x == m,
        Lv::Succ(a) => level_mentions(a, m),
        Lv::Max(a, b) | Lv::IMax(a, b) => level_mentions(a, m) || level_mentions(b, m),
        Lv::Zero | Lv::Param(_) => false,
    }
}

fn level_has_meta(l: &Lv) -> bool {
    match l {
        Lv::Meta(_) => true,
        Lv::Succ(a) => level_has_meta(a),
        Lv::Max(a, b) | Lv::IMax(a, b) => level_has_meta(a) || level_has_meta(b),
        Lv::Zero | Lv::Param(_) => false,
    }
}

// --- Printing ----------------------------------------------------------------------

pub fn show_level(l: &Lv) -> String {
    let mut offset = 0;
    let mut base = l;
    while let Lv::Succ(inner) = base {
        offset += 1;
        base = inner;
    }
    let base_text = match base {
        Lv::Zero => return offset.to_string(),
        Lv::Param(i) => format!("u{i}"),
        Lv::Meta(m) => format!("?u{m}"),
        Lv::Max(a, b) => format!("max({}, {})", show_level(a), show_level(b)),
        Lv::IMax(a, b) => format!("imax({}, {})", show_level(a), show_level(b)),
        Lv::Succ(_) => unreachable!(),
    };
    if offset == 0 {
        base_text
    } else {
        format!("{base_text} + {offset}")
    }
}

/// Renders a term with the names in scope (outermost first).
pub fn show(names: &[String], t: &Tm) -> String {
    let mut names = names.to_vec();
    show_prec(&mut names, t, 0)
}

pub(crate) fn fresh_name(names: &[String], base: &str) -> String {
    let base = if base == "_" || base.is_empty() {
        "x"
    } else {
        base
    };
    if !names.iter().any(|n| n == base) {
        return base.into();
    }
    (1..)
        .map(|i| format!("{base}{i}"))
        .find(|n| !names.contains(n))
        .unwrap()
}

/// `prec`: 0 top, 1 arrow domain or equality operand, 2 call head.
fn show_prec(names: &mut Vec<String>, t: &Tm, prec: u8) -> String {
    let paren = |s: String, needed: bool| if needed { format!("({s})") } else { s };
    match t {
        Tm::Var(i) => names
            .len()
            .checked_sub(1 + i)
            .map(|k| names[k].clone())
            .unwrap_or_else(|| format!("#{i}")),
        Tm::Sort(Lv::Zero) => "Prop".into(),
        Tm::Sort(Lv::Succ(inner)) if **inner == Lv::Zero => "Type".into(),
        Tm::Sort(Lv::Succ(l)) => format!("Type[{}]", show_level(l)),
        Tm::Sort(l) => format!("Sort[{}]", show_level(l)),
        Tm::Const(n, _) if n == "Nat.zero" => "0".into(),
        Tm::Const(n, _) => n.clone(),
        Tm::Meta(m) => format!("?m{m}"),
        Tm::Lit(n) => n.to_string(),
        Tm::Pi(n, icit, a, b) => {
            let domain = show_prec(names, a, ARROW + 1);
            let name = fresh_name(names, n);
            names.push(name.clone());
            let body = show_prec(names, b, 0);
            names.pop();
            let text = if *icit == Icit::Explicit
                && matches!(n.as_str(), "_" | "x")
                && !mentions_var0(b)
            {
                format!("{domain} -> {body}")
            } else {
                let prefix = match icit {
                    Icit::Implicit => "implicit ",
                    Icit::Instance => "instance ",
                    Icit::Explicit => "",
                };
                format!("given({prefix}{name}: {domain}) -> {body}")
            };
            paren(text, prec >= 1)
        }
        Tm::Lam(n, icit, a, b) => {
            let name = fresh_name(names, n);
            let domain = show_prec(names, a, 0);
            let prefix = if *icit == Icit::Implicit {
                "implicit "
            } else {
                ""
            };
            names.push(name.clone());
            let body = show_prec(names, b, 0);
            names.pop();
            paren(format!("fn({prefix}{name}: {domain}) => {body}"), prec >= 1)
        }
        Tm::App(..) => {
            let mut args = Vec::new();
            let mut head = t;
            while let Tm::App(f, a) = head {
                args.push(&**a);
                head = f;
            }
            args.reverse();
            if let Some(literal) = nat_literal(t) {
                return literal.to_string();
            }
            if let Tm::Const(n, _) = head
                && let Some(text) = show_notation(names, n, &args, prec)
            {
                return text;
            }
            let head = show_prec(names, head, ATOM);
            let args: Vec<_> = args.iter().map(|a| show_prec(names, a, 0)).collect();
            format!("{head}({})", args.join(", "))
        }
    }
}

// Precedence levels of the notation, loosest first; they match the parser.
const ARROW: u8 = 0;
const IFF: u8 = 2;
const OR: u8 = 3;
const AND: u8 = 4;
const NOT: u8 = 5;
const COMPARE: u8 = 6;
const SUM: u8 = 7;
const PRODUCT: u8 = 8;
const NEGATE: u8 = 9;
const ATOM: u8 = 10;

/// `Nat.succ(…(Nat.zero))` or a literal as a number.
fn nat_literal(t: &Tm) -> Option<u128> {
    match t {
        Tm::Lit(n) => Some(*n),
        Tm::Const(n, _) if n == "Nat.zero" => Some(0),
        Tm::App(f, a) if matches!(&**f, Tm::Const(n, _) if n == "Nat.succ") => {
            nat_literal(a).map(|k| k + 1)
        }
        _ => None,
    }
}

/// Operators and numerals for the constants the parser produces.
fn show_notation(names: &mut Vec<String>, head: &str, args: &[&Tm], prec: u8) -> Option<String> {
    let wrap = |text: String, level: u8| {
        if level < prec {
            format!("({text})")
        } else {
            text
        }
    };
    let mut infix = |op: &str, level: u8, left: &Tm, right: &Tm, left_prec: u8, right_prec: u8| {
        let text = format!(
            "{} {op} {}",
            show_prec(names, left, left_prec),
            show_prec(names, right, right_prec)
        );
        wrap(text, level)
    };
    Some(match (head, args.len()) {
        ("Eq", 3) => infix("=", COMPARE, args[1], args[2], COMPARE + 1, COMPARE + 1),
        ("LE.le", 4) => infix("≤", COMPARE, args[2], args[3], COMPARE + 1, COMPARE + 1),
        ("LT.lt", 4) => infix("<", COMPARE, args[2], args[3], COMPARE + 1, COMPARE + 1),
        ("Add.add", 4) => infix("+", SUM, args[2], args[3], SUM, SUM + 1),
        ("Sub.sub", 4) => infix("-", SUM, args[2], args[3], SUM, SUM + 1),
        ("Mul.mul", 4) => infix("*", PRODUCT, args[2], args[3], PRODUCT, PRODUCT + 1),
        ("And", 2) => infix("∧", AND, args[0], args[1], AND + 1, AND),
        ("Or", 2) => infix("∨", OR, args[0], args[1], OR + 1, OR),
        ("Iff", 2) => infix("↔", IFF, args[0], args[1], IFF + 1, IFF + 1),
        ("Not", 1) => {
            if let Some((left, right)) = as_eq(args[0]) {
                return Some(infix("≠", COMPARE, left, right, COMPARE + 1, COMPARE + 1));
            }
            let text = format!("¬{}", show_prec(names, args[0], NOT));
            wrap(text, NOT)
        }
        ("Neg.neg", 3) => {
            let text = format!("-{}", show_prec(names, args[2], NEGATE));
            wrap(text, NEGATE)
        }
        ("Zero.zero", 2) => "0".into(),
        ("One.one", 2) => "1".into(),
        ("OfNat.ofNat", 3) => nat_literal(args[2])?.to_string(),
        _ => return None,
    })
}

/// `(a, b)` when `t` is `Eq(A, a, b)`.
fn as_eq(t: &Tm) -> Option<(&Tm, &Tm)> {
    let Tm::App(f, b) = t else { return None };
    let Tm::App(f, a) = &**f else { return None };
    let Tm::App(f, _) = &**f else { return None };
    matches!(&**f, Tm::Const(n, _) if n == "Eq").then_some((&**a, &**b))
}

fn mentions_var0(t: &Tm) -> bool {
    fn go(t: &Tm, index: usize) -> bool {
        match t {
            Tm::Var(i) => *i == index,
            Tm::Pi(_, _, a, b) | Tm::Lam(_, _, a, b) => go(a, index) || go(b, index + 1),
            Tm::App(f, a) => go(f, index) || go(a, index),
            Tm::Sort(_) | Tm::Const(..) | Tm::Meta(_) | Tm::Lit(_) => false,
        }
    }
    go(t, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outer_attempt_rolls_back_successful_inner_assignments() {
        let mut elab = Elab::new();
        let level = elab.fresh_level();
        let prop = Rc::new(Val::Sort(Lv::Zero));
        let type0 = Rc::new(Val::Sort(Lv::Zero.succ()));
        let term = elab.fresh_meta(&[], &[], &type0);
        let value = elab.eval(&[], &None, &term);

        let trial = elab.attempt(|this| {
            this.attempt(|inner| {
                inner.unify_level(&level, &Lv::Zero)?;
                inner.unify(0, &value, &prop)?;
                Ok::<_, String>(())
            })?;
            assert_eq!(this.zonk_level(&level), Lv::Zero);
            assert!(this.metas[0].solution.is_some());
            this.fresh_level();
            this.fresh_meta(&[], &[], &type0);
            Err::<(), String>("failed outer attempt".into())
        });
        assert!(trial.is_err());
        assert_eq!(elab.level_metas, [None]);
        assert_eq!(elab.metas.len(), 1);
        assert!(elab.metas[0].solution.is_none());

        elab.attempt(|this| this.unify(0, &value, &prop)).unwrap();
        assert!(elab.metas[0].solution.is_some());
    }
}
