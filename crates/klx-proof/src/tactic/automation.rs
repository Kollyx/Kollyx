//! `decide` and `split … generalizing`.

use alloc::{
    boxed::Box,
    collections::BTreeMap,
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};

use super::{Ctx, Elab, ElabError, Expr, Head, Icit, Span, Tm, V, Val, var};
use crate::syntax::Case;

impl Elab {
    /// `decide`: `Decidable.of_decide_eq_true(Eq.refl(Bool.true))`, as in Lean.
    /// Instance search finds `Decidable(goal)`; the kernel then checks that its
    /// decision procedure evaluates to `true`.
    pub(super) fn decide(
        &mut self,
        ctx: &mut Ctx,
        target: &V,
        span: Span,
    ) -> Result<Tm, ElabError> {
        if !self.sigs.contains_key("Decidable.of_decide_eq_true") {
            return Err(ElabError::new(
                span,
                "`decide` needs the `Decidable` class: import `std:decidable`",
            ));
        }
        let refl = Expr::App(
            Box::new(Expr::Var("Eq.refl".into(), span)),
            alloc::vec![Expr::Var("Bool.true".into(), span)],
            span,
        );
        let proof = Expr::App(
            Box::new(Expr::Var("Decidable.of_decide_eq_true".into(), span)),
            alloc::vec![refl],
            span,
        );
        let goal = self.show_value(ctx, target);
        let result = self.attempt(|this| {
            let term = this.check(ctx, &proof, target)?;
            this.resolve_instances(true)?;
            Ok(term)
        });
        if result.is_ok() {
            return result;
        }
        // Why it failed: no instance, an instance that evaluates to `false`, or one that is stuck.
        let decidable = Tm::App(
            Rc::new(Tm::Const("Decidable".into(), Vec::new())),
            Rc::new(self.quote(ctx.depth(), target)),
        );
        let decidable = self.eval_in(ctx, &decidable);
        let target_tm = self.quote(ctx.depth(), target);
        let verdict = self.probe(|this| match this.synthesize(ctx, &decidable, 0) {
            None => 0,
            Some(instance) => {
                let decide = Tm::App(
                    Rc::new(Tm::App(
                        Rc::new(Tm::Const("Decidable.decide".into(), Vec::new())),
                        Rc::new(target_tm),
                    )),
                    Rc::new(instance),
                );
                let value = this.eval_in(ctx, &decide);
                match &*this.whnf(&value) {
                    Val::Rigid(Head::Const(b, _), _) if b == "Bool.false" => 1,
                    _ => 2,
                }
            }
        });
        let message = match verdict {
            0 => format!(
                "`decide`: no instance of `Decidable({goal})`; `std:decidable` decides equations and comparisons of natural numbers and booleans, and `∧`, `∨`, `¬` of decidable propositions"
            ),
            1 => {
                format!("`decide`: `{goal}` is false: its decision procedure evaluates to `false`")
            }
            _ => format!(
                "`decide`: the decision procedure for `{goal}` does not evaluate to `true` or `false`: it mentions a variable or an opaque `claim`"
            ),
        };
        Err(ElabError::new(span, message))
    }

    /// `split x generalizing a, h { … }`: the goal becomes
    /// `given(a, h) -> goal`, so that each induction hypothesis quantifies over
    /// `a` and `h`; each case that names all its fields and hypotheses gets
    /// `a` and `h` back under their own names.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn induction_generalizing(
        &mut self,
        ctx: &mut Ctx,
        target: &V,
        name: &str,
        name_span: Span,
        cases: &[Case],
        generalizing: &[(String, Span)],
        span: Span,
    ) -> Result<(Tm, Vec<usize>), ElabError> {
        if generalizing.is_empty() {
            return self.induction(ctx, target, name, name_span, cases, 0, span);
        }
        let depth = ctx.depth();
        let mut levels = Vec::new();
        for (g, g_span) in generalizing {
            let level = ctx.lookup(g).ok_or_else(|| {
                ElabError::new(
                    *g_span,
                    format!("`generalizing` needs a local variable, found `{g}`"),
                )
            })?;
            if g == name {
                return Err(ElabError::new(
                    *g_span,
                    format!("`{g}` is the variable being split; it cannot be generalized"),
                ));
            }
            levels.push((level, g.clone()));
        }
        levels.sort_by_key(|(level, _)| *level);

        // `given(a', h') -> target[a := a', h := h']`, by evaluating in an
        // environment where each generalized variable is a new binder.
        let mut env: Vec<V> = ctx.env.clone();
        let mut domains = Vec::new();
        for (k, (level, _)) in levels.iter().enumerate() {
            let ty = self.quote(*level, &ctx.types[*level]);
            let ty = self.eval(&env[..*level], &None, &ty);
            domains.push(self.quote(depth + k, &ty));
            env[*level] = var(depth + k);
        }
        let body = self.quote(depth, target);
        let body = self.eval(&env, &None, &body);
        let mut generalized = self.quote(depth + levels.len(), &body);
        for ((_, g), domain) in levels.iter().zip(domains).rev() {
            generalized = Tm::Pi(
                g.clone(),
                Icit::Explicit,
                Rc::new(domain),
                Rc::new(generalized),
            );
        }
        let generalized = self.eval_in(ctx, &generalized);

        // Cases that name every field and hypothesis also introduce the generalized variables.
        let full = self.case_arities(ctx, name);
        let cases: Vec<Case> = cases
            .iter()
            .map(|case| {
                let mut case = case.clone();
                let arity = full.iter().find(|(ctor, _)| {
                    ctor == &case.constructor
                        || ctor.rsplit('.').next() == Some(case.constructor.as_str())
                });
                if arity.is_some_and(|(_, n)| *n == case.names.len()) {
                    case.names
                        .extend(levels.iter().map(|(_, g)| (g.clone(), case.span)));
                }
                case
            })
            .collect();

        let (mut proof, goals) = self.induction(
            ctx,
            &generalized,
            name,
            name_span,
            &cases,
            levels.len(),
            span,
        )?;
        for (level, _) in &levels {
            proof = Tm::App(Rc::new(proof), Rc::new(Tm::Var(depth - 1 - level)));
        }
        Ok((proof, goals))
    }

    /// Each constructor of the split variable's family, with its number of
    /// fields plus induction hypotheses.
    fn case_arities(&self, ctx: &Ctx, name: &str) -> Vec<(String, usize)> {
        let Some(level) = ctx.lookup(name) else {
            return Vec::new();
        };
        let Val::Rigid(Head::Const(family, _), _) = &*self.whnf(&ctx.types[level]) else {
            return Vec::new();
        };
        let Some(recursor) = self.kernel.recursor_of(family) else {
            return Vec::new();
        };
        let Some(rec) = self.sigs.get(recursor).and_then(|s| s.recursor.as_ref()) else {
            return Vec::new();
        };
        rec.constructors
            .iter()
            .filter_map(|c| {
                let info = self.sigs.get(c)?.constructor.as_ref()?;
                Some((c.clone(), info.num_fields + info.recursive.len()))
            })
            .collect()
    }
}

/// A side of a `ring` goal, read as a `Ring.Expr`.
enum RingTerm {
    Atom(usize),
    Lit(u64),
    Add(Box<RingTerm>, Box<RingTerm>),
    Mul(Box<RingTerm>, Box<RingTerm>),
    Neg(Box<RingTerm>),
    Sub(Box<RingTerm>, Box<RingTerm>),
}

/// `Nat.succ(…(Nat.zero))` as a number.
fn unary_value(t: &Tm) -> Option<u64> {
    match t {
        Tm::Lit(n) => u64::try_from(*n).ok(),
        Tm::Const(n, _) if n == "Nat.zero" => Some(0),
        Tm::App(f, a) if matches!(&**f, Tm::Const(n, _) if n == "Nat.succ") => {
            unary_value(a).map(|k| k + 1)
        }
        _ => None,
    }
}

fn spine(t: &Tm) -> (&Tm, Vec<&Tm>) {
    let mut args = Vec::new();
    let mut head = t;
    while let Tm::App(f, a) = head {
        args.push(&**a);
        head = f;
    }
    args.reverse();
    (head, args)
}

impl Elab {
    /// Reads `t` as a ring expression; anything else is an atom (equal atoms
    /// are shared). `nat` also reads the function forms of `Nat`.
    fn reify(&self, t: &Tm, nat: bool, atoms: &mut Vec<Tm>) -> RingTerm {
        if let Some(n) = unary_value(t) {
            return RingTerm::Lit(n);
        }
        let (head, args) = spine(t);
        if let Tm::Const(name, _) = head {
            let b = |x: &Tm, atoms: &mut Vec<Tm>| Box::new(self.reify(x, nat, atoms));
            match (name.as_str(), args.len()) {
                ("Add.add", 4) => return RingTerm::Add(b(args[2], atoms), b(args[3], atoms)),
                ("Mul.mul", 4) => return RingTerm::Mul(b(args[2], atoms), b(args[3], atoms)),
                ("Sub.sub", 4) if !nat => {
                    return RingTerm::Sub(b(args[2], atoms), b(args[3], atoms));
                }
                ("Neg.neg", 3) if !nat => return RingTerm::Neg(b(args[2], atoms)),
                ("Zero.zero", 2) => return RingTerm::Lit(0),
                ("One.one", 2) => return RingTerm::Lit(1),
                ("OfNat.ofNat", 3) => {
                    if let Some(n) = unary_value(args[2]) {
                        return RingTerm::Lit(n);
                    }
                }
                ("add", 2) | ("Nat.add", 2) if nat => {
                    return RingTerm::Add(b(args[0], atoms), b(args[1], atoms));
                }
                ("Nat.mul", 2) if nat => {
                    return RingTerm::Mul(b(args[0], atoms), b(args[1], atoms));
                }
                ("Nat.zero", 0) if nat => return RingTerm::Lit(0),
                ("Nat.one", 0) if nat => return RingTerm::Lit(1),
                ("Nat.succ", 1) if nat => {
                    return RingTerm::Add(b(args[0], atoms), Box::new(RingTerm::Lit(1)));
                }
                ("Int.add", 2) if !nat => {
                    return RingTerm::Add(b(args[0], atoms), b(args[1], atoms));
                }
                ("Int.mul", 2) if !nat => {
                    return RingTerm::Mul(b(args[0], atoms), b(args[1], atoms));
                }
                ("Int.sub", 2) if !nat => {
                    return RingTerm::Sub(b(args[0], atoms), b(args[1], atoms));
                }
                ("Int.neg", 1) if !nat => return RingTerm::Neg(b(args[0], atoms)),
                ("Int.zero", 0) if !nat => return RingTerm::Lit(0),
                ("Int.one", 0) if !nat => return RingTerm::Lit(1),
                ("Int.ofNat", 1) | ("Int.nonneg", 1) if !nat => {
                    if let Some(n) = unary_value(args[0]) {
                        return RingTerm::Lit(n);
                    }
                }
                ("Int.negSucc", 1) if !nat => {
                    if let Some(n) = unary_value(args[0]) {
                        return RingTerm::Neg(Box::new(RingTerm::Lit(n + 1)));
                    }
                }
                ("Rat.Value.add", 2) | ("Real.Value.add", 2) if !nat => {
                    return RingTerm::Add(b(args[0], atoms), b(args[1], atoms));
                }
                ("Rat.Value.mul", 2) | ("Real.Value.mul", 2) if !nat => {
                    return RingTerm::Mul(b(args[0], atoms), b(args[1], atoms));
                }
                ("Rat.Value.sub", 2) | ("Real.Value.sub", 2) if !nat => {
                    return RingTerm::Sub(b(args[0], atoms), b(args[1], atoms));
                }
                ("Rat.Value.neg", 1) | ("Real.Value.neg", 1) if !nat => {
                    return RingTerm::Neg(b(args[0], atoms));
                }
                ("Rat.Value.zero", 0) | ("Real.Value.zero", 0) if !nat => return RingTerm::Lit(0),
                ("Rat.Value.one", 0) | ("Real.Value.one", 0) if !nat => return RingTerm::Lit(1),
                _ => {}
            }
        }
        let index = match atoms.iter().position(|a| self.alpha_eq(a, t)) {
            Some(i) => i,
            None => {
                atoms.push(t.clone());
                atoms.len() - 1
            }
        };
        RingTerm::Atom(index)
    }

    fn ring_expr(&self, t: &RingTerm, span: Span) -> Expr {
        let call = |name: &str, args: Vec<Expr>| {
            Expr::App(
                Box::new(Expr::Var(format!("Ring.Expr.{name}"), span)),
                args,
                span,
            )
        };
        let nat = |n: u64| crate::syntax::unary(u128::from(n), span);
        match t {
            RingTerm::Atom(i) => call("atom", alloc::vec![nat(*i as u64)]),
            RingTerm::Lit(n) => call("lit", alloc::vec![nat(*n)]),
            RingTerm::Add(a, b) => call(
                "add",
                alloc::vec![self.ring_expr(a, span), self.ring_expr(b, span)],
            ),
            RingTerm::Mul(a, b) => call(
                "mul",
                alloc::vec![self.ring_expr(a, span), self.ring_expr(b, span)],
            ),
            RingTerm::Sub(a, b) => call(
                "sub",
                alloc::vec![self.ring_expr(a, span), self.ring_expr(b, span)],
            ),
            RingTerm::Neg(a) => call("neg", alloc::vec![self.ring_expr(a, span)]),
        }
    }

    /// The proof `left = right` by reflection, as an expression: `ty` is the
    /// ring (`None` for `Nat`, which goes through `Int`).
    fn ring_proof(
        &mut self,
        left: &RingTerm,
        right: &RingTerm,
        atoms: &[Tm],
        ty: Option<Tm>,
        span: Span,
    ) -> Expr {
        let nat = ty.is_none();
        let (e1, e2) = (self.ring_expr(left, span), self.ring_expr(right, span));
        let elem_ty = match ty {
            Some(ty) => self.quoted(ty, span),
            None => Expr::Var("Int".into(), span),
        };
        let mut list = call("List.nil", alloc::vec![elem_ty.clone()], span);
        for atom in atoms.iter().rev() {
            let mut item = self.quoted(atom.clone(), span);
            if nat {
                item = call("Int.ofNat", alloc::vec![item], span);
            }
            list = call("List.cons", alloc::vec![elem_ty.clone(), item, list], span);
        }
        let lookup = call("Ring.lookup", alloc::vec![list], span);
        let normal = call("Ring.normalize", alloc::vec![e1.clone()], span);
        let refl = call("Eq.refl", alloc::vec![normal], span);
        let proof = call("Ring.sound", alloc::vec![lookup, e1, e2, refl], span);
        if nat {
            call("Ring.nat_eq", alloc::vec![proof], span)
        } else {
            proof
        }
    }

    fn quoted(&mut self, term: Tm, span: Span) -> Expr {
        self.quoted_terms.push(term);
        Expr::Term(self.quoted_terms.len() - 1, span)
    }

    /// `ring`: prove an equation of a commutative ring (or of `Nat`) by
    /// reflection. Both sides are read as `Ring.Expr` over a list of atoms, and
    /// the proof is `Ring.sound(Ring.lookup(atoms), e₁, e₂, Eq.refl(_))`: the
    /// kernel evaluates the two normal forms. `Nat` goals go through `Int`.
    pub(super) fn ring(
        &mut self,
        ctx: &mut Ctx,
        id: usize,
        target: V,
        span: Span,
    ) -> Result<(), ElabError> {
        if !self.sigs.contains_key("Ring.sound") {
            return Err(ElabError::new(
                span,
                "`ring` needs its library: import `std:ring`",
            ));
        }
        let Val::Rigid(Head::Const(eq, _), args) = &*self.whnf(&target) else {
            return Err(ElabError::new(span, "`ring` proves an equation `a = b`"));
        };
        if eq != "Eq" || args.len() != 3 {
            return Err(ElabError::new(span, "`ring` proves an equation `a = b`"));
        }
        let depth = ctx.depth();
        let ty = self.quote(depth, &args[0]);
        let (lhs, rhs) = (self.quote(depth, &args[1]), self.quote(depth, &args[2]));
        let nat = matches!(&ty, Tm::Const(n, _) if n == "Nat");
        let mut atoms = Vec::new();
        let left = self.reify(&lhs, nat, &mut atoms);
        let right = self.reify(&rhs, nat, &mut atoms);
        let proof = self.ring_proof(
            &left,
            &right,
            &atoms,
            if nat { None } else { Some(ty.clone()) },
            span,
        );
        let shown_atoms: Vec<String> = atoms
            .iter()
            .map(|a| self.show_value(ctx, &self.eval_in(ctx, a)))
            .collect();
        let result = self.attempt(|this| {
            let term = this.check(ctx, &proof, &target)?;
            this.resolve_instances(true)?;
            this.assign_goal(ctx, id, &term, span)
        });
        result.map_err(|error| {
            let detail = if error.message.contains("no instance") {
                "the type is not an instance of `CommRing` (such as `Int.commRing`) or `Nat`"
                    .to_string()
            } else {
                format!(
                    "the two sides are different polynomials in the atoms {}",
                    if shown_atoms.is_empty() {
                        "(none)".to_string()
                    } else {
                        shown_atoms.join(", ")
                    }
                )
            };
            ElabError::new(
                span,
                format!("`ring` could not prove the equation: {detail}"),
            )
        })
    }
}

/// `head(args…)`.
fn call(head: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr::App(Box::new(Expr::Var(head.into(), span)), args, span)
}

/// A linear form over monomials (sorted lists of atom indices), with integer coefficients.
type Linear = BTreeMap<Vec<usize>, i64>;

fn linearize(t: &RingTerm) -> Linear {
    let mut out = Linear::new();
    match t {
        RingTerm::Atom(i) => {
            out.insert(alloc::vec![*i], 1);
        }
        RingTerm::Lit(n) => {
            out.insert(Vec::new(), *n as i64);
        }
        RingTerm::Add(a, b) => {
            out = linearize(a);
            for (k, v) in linearize(b) {
                *out.entry(k).or_default() += v;
            }
        }
        RingTerm::Mul(a, b) => {
            for (ka, va) in linearize(a) {
                for (kb, vb) in linearize(b) {
                    let mut key: Vec<usize> = ka.iter().chain(&kb).copied().collect();
                    key.sort_unstable();
                    *out.entry(key).or_default() += va * vb;
                }
            }
        }
        RingTerm::Neg(a) => {
            for (k, v) in linearize(a) {
                out.insert(k, -v);
            }
        }
        RingTerm::Sub(a, b) => {
            out = linearize(a);
            for (k, v) in linearize(b) {
                *out.entry(k).or_default() -= v;
            }
        }
    }
    out.retain(|_, v| *v != 0);
    out
}

fn difference(big: &Linear, small: &Linear) -> Linear {
    let mut out = big.clone();
    for (k, v) in small {
        *out.entry(k.clone()).or_default() -= v;
    }
    out.retain(|_, v| *v != 0);
    out
}

/// A fact `low ≤ high` about naturals, with the expression that proves it.
struct Fact {
    low: Tm,
    high: Tm,
    proof: Expr,
}

/// Largest multiplier `omega` tries for one hypothesis.
const OMEGA_MAX_MULTIPLIER: i64 = 4;
/// Largest number of hypotheses searched exhaustively.
const OMEGA_MAX_FACTS: usize = 8;

impl Elab {
    /// The comparison `low ≤ high` that a `Nat` proposition states, if any:
    /// `≤`, `<` (as `succ(a) ≤ b`), from its quoted type.
    fn nat_comparison(t: &Tm) -> Option<(Tm, Tm)> {
        let (head, args) = spine(t);
        let Tm::Const(name, _) = head else {
            return None;
        };
        let is_nat = |ty: &Tm| matches!(ty, Tm::Const(n, _) if n == "Nat");
        let succ = |x: &Tm| {
            Tm::App(
                Rc::new(Tm::Const("Nat.succ".into(), Vec::new())),
                Rc::new(x.clone()),
            )
        };
        match (name.as_str(), args.len()) {
            ("Nat.Le", 2) => Some((args[0].clone(), args[1].clone())),
            ("Nat.Lt", 2) => Some((succ(args[0]), args[1].clone())),
            ("LE.le", 4) if is_nat(args[0]) => Some((args[2].clone(), args[3].clone())),
            ("LT.lt", 4) if is_nat(args[0]) => Some((succ(args[2]), args[3].clone())),
            _ => None,
        }
    }

    fn int_comparison(t: &Tm) -> Option<(Tm, Tm, bool)> {
        let (head, args) = spine(t);
        let Tm::Const(name, _) = head else {
            return None;
        };
        let is_int = |ty: &Tm| matches!(ty, Tm::Const(n, _) if n == "Int");
        let add_one = |x: &Tm| {
            Tm::App(
                Rc::new(Tm::App(
                    Rc::new(Tm::Const("Int.add".into(), Vec::new())),
                    Rc::new(x.clone()),
                )),
                Rc::new(Tm::Const("Int.one".into(), Vec::new())),
            )
        };
        match (name.as_str(), args.len()) {
            ("Int.Le", 2) => Some((args[0].clone(), args[1].clone(), false)),
            ("Int.Lt", 2) => Some((add_one(args[0]), args[1].clone(), true)),
            ("LE.le", 4) if is_int(args[0]) => Some((args[2].clone(), args[3].clone(), false)),
            ("LT.lt", 4) if is_int(args[0]) => Some((add_one(args[2]), args[3].clone(), true)),
            _ => None,
        }
    }

    /// `omega`: prove `a ≤ b`, `a < b`, `a = b`, or `False` over `Nat` or `Int` from the
    /// hypotheses in context. It looks for natural multipliers `λᵢ` with
    /// `b - a - Σ λᵢ (highᵢ - lowᵢ)` a nonnegative slack (a Farkas certificate),
    /// and proves the goal with the order lemmas of `std:order`/`std:int_ring` and a `ring` identity.
    pub(super) fn omega(
        &mut self,
        ctx: &mut Ctx,
        id: usize,
        target: V,
        span: Span,
    ) -> Result<(), ElabError> {
        for name in [
            "Ring.sound",
            "Nat.le_of_add_le_add_right",
            "Nat.le_antisymm",
        ] {
            if !self.sigs.contains_key(name) {
                return Err(ElabError::new(
                    span,
                    "`omega` needs `std:ring` (which imports `std:order`)",
                ));
            }
        }
        let depth = ctx.depth();
        // Hypotheses.
        let mut facts = Vec::new();
        let mut int_facts = Vec::new();
        for (level, hyp_ty) in ctx.types.clone().iter().enumerate().take(depth) {
            let ty = self.quote(level, hyp_ty);
            let index = depth - 1 - level;
            let var = self.quoted(Tm::Var(index), span);
            if let Some((low, high)) = Self::nat_comparison(&ty) {
                let low = lift_tm(&low, depth - level);
                let high = lift_tm(&high, depth - level);
                facts.push(Fact {
                    low,
                    high,
                    proof: var,
                });
                continue;
            }
            if let Some((low, high, is_lt)) = Self::int_comparison(&ty) {
                let low = lift_tm(&low, depth - level);
                let high = lift_tm(&high, depth - level);
                let proof = if is_lt {
                    call("Int.le_of_lt", alloc::vec![var], span)
                } else {
                    var
                };
                int_facts.push(Fact { low, high, proof });
                continue;
            }
            let (head, args) = spine(&ty);
            if matches!(head, Tm::Const(n, _) if n == "Eq") && args.len() == 3 {
                if matches!(args[0], Tm::Const(n, _) if n == "Nat") {
                    let (a, b) = (
                        lift_tm(args[1], depth - level),
                        lift_tm(args[2], depth - level),
                    );
                    let symm = call("Eq.symm", alloc::vec![var.clone()], span);
                    facts.push(Fact {
                        low: a.clone(),
                        high: b.clone(),
                        proof: call("Nat.le_of_eq", alloc::vec![var], span),
                    });
                    facts.push(Fact {
                        low: b,
                        high: a,
                        proof: call("Nat.le_of_eq", alloc::vec![symm], span),
                    });
                } else if matches!(args[0], Tm::Const(n, _) if n == "Int")
                    && self.sigs.contains_key("Int.le_of_eq")
                {
                    let (a, b) = (
                        lift_tm(args[1], depth - level),
                        lift_tm(args[2], depth - level),
                    );
                    let symm = call("Eq.symm", alloc::vec![var.clone()], span);
                    int_facts.push(Fact {
                        low: a.clone(),
                        high: b.clone(),
                        proof: call("Int.le_of_eq", alloc::vec![var], span),
                    });
                    int_facts.push(Fact {
                        low: b,
                        high: a,
                        proof: call("Int.le_of_eq", alloc::vec![symm], span),
                    });
                }
            }
        }
        // The goal.
        let goal = self.quote(depth, &target);
        let one = || {
            Tm::App(
                Rc::new(Tm::Const("Nat.succ".into(), Vec::new())),
                Rc::new(Tm::Const("Nat.zero".into(), Vec::new())),
            )
        };
        let zero = Tm::Const("Nat.zero".into(), Vec::new());
        let (head, args) = spine(&goal);
        let proof = if let Some((low, high)) = Self::nat_comparison(&goal) {
            self.omega_le(ctx, &facts, &low, &high, span)?
        } else if let Some((low, high, is_lt)) = Self::int_comparison(&goal) {
            if !self.sigs.contains_key("Int.le_of_add_le_add_right") {
                return Err(ElabError::new(
                    span,
                    "`omega` on `Int` needs `std:int_ring`",
                ));
            }
            let le_proof = self.omega_int_le(ctx, &int_facts, &low, &high, span)?;
            if is_lt {
                call("Int.lt_of_add_one_le", alloc::vec![le_proof], span)
            } else {
                le_proof
            }
        } else if matches!(head, Tm::Const(n, _) if n == "Eq")
            && args.len() == 3
            && matches!(args[0], Tm::Const(n, _) if n == "Nat")
        {
            let (a, b) = (args[1].clone(), args[2].clone());
            let ab = self.omega_le(ctx, &facts, &a, &b, span)?;
            let ba = self.omega_le(ctx, &facts, &b, &a, span)?;
            call("Nat.le_antisymm", alloc::vec![ab, ba], span)
        } else if matches!(head, Tm::Const(n, _) if n == "Eq")
            && args.len() == 3
            && matches!(args[0], Tm::Const(n, _) if n == "Int")
        {
            if !self.sigs.contains_key("Int.le_antisymm") {
                return Err(ElabError::new(
                    span,
                    "`omega` on `Int` needs `std:int_ring`",
                ));
            }
            let (a, b) = (args[1].clone(), args[2].clone());
            let ab = self.omega_int_le(ctx, &int_facts, &a, &b, span)?;
            let ba = self.omega_int_le(ctx, &int_facts, &b, &a, span)?;
            call("Int.le_antisymm", alloc::vec![ab, ba], span)
        } else if matches!(head, Tm::Const(n, _) if n == "False") {
            if let Ok(contradiction) = self.omega_le(ctx, &facts, &one(), &zero, span) {
                let zero_expr = Expr::Var("Nat.zero".into(), span);
                call(
                    "Nat.not_succ_le_zero",
                    alloc::vec![zero_expr, contradiction],
                    span,
                )
            } else if !int_facts.is_empty() && self.sigs.contains_key("Int.not_one_le_zero") {
                let int_one = Tm::Const("Int.one".into(), Vec::new());
                let int_zero = Tm::Const("Int.zero".into(), Vec::new());
                let contradiction =
                    self.omega_int_le(ctx, &int_facts, &int_one, &int_zero, span)?;
                call("Int.not_one_le_zero", alloc::vec![contradiction], span)
            } else {
                self.omega_le(ctx, &facts, &one(), &zero, span)?
            }
        } else {
            return Err(ElabError::new(
                span,
                "`omega` proves `a ≤ b`, `a < b`, `a = b` or `False` over `Nat` or `Int`",
            ));
        };
        let result = self.attempt(|this| {
            let term = this.check(ctx, &proof, &target)?;
            this.resolve_instances(true)?;
            this.assign_goal(ctx, id, &term, span)
        });
        result.map_err(|error| {
            ElabError::new(
                span,
                format!(
                    "`omega` built a proof the kernel rejected: {}",
                    error.message
                ),
            )
        })
    }

    /// A proof of `low ≤ high` from the facts, or an error when no certificate is found.
    fn omega_le(
        &mut self,
        ctx: &Ctx,
        facts: &[Fact],
        low: &Tm,
        high: &Tm,
        span: Span,
    ) -> Result<Expr, ElabError> {
        let mut atoms = Vec::new();
        let goal = (
            self.reify(low, true, &mut atoms),
            self.reify(high, true, &mut atoms),
        );
        let goal_gap = difference(&linearize(&goal.1), &linearize(&goal.0));
        let reified: Vec<Linear> = facts
            .iter()
            .map(|f| {
                let (a, b) = (
                    self.reify(&f.low, true, &mut atoms),
                    self.reify(&f.high, true, &mut atoms),
                );
                difference(&linearize(&b), &linearize(&a))
            })
            .collect();
        let facts_used = facts.len().min(OMEGA_MAX_FACTS);
        let multipliers = search_certificate(&goal_gap, &reified[..facts_used]).ok_or_else(|| {
            ElabError::new(
                span,
                format!(
                    "`omega` could not prove `{} ≤ {}` from the hypotheses: no combination of them with \
                     multipliers up to {OMEGA_MAX_MULTIPLIER} works (it handles linear arithmetic over `Nat`)",
                    self.show_value(ctx, &self.eval_in(ctx, low)),
                    self.show_value(ctx, &self.eval_in(ctx, high))
                ),
            )
        })?;

        // S_low ≤ S_high: Σ λᵢ·lowᵢ ≤ Σ λᵢ·highᵢ, built from the right.
        let zero = || Expr::Var("Nat.zero".into(), span);
        let (mut s_low, mut s_high) = (zero(), zero());
        let mut combined = call("Nat.le_refl", alloc::vec![zero()], span);
        for (fact, lambda) in facts[..facts_used].iter().zip(&multipliers).rev() {
            if *lambda == 0 {
                continue;
            }
            let k = crate::syntax::unary(*lambda as u128, span);
            let low_i = self.quoted(fact.low.clone(), span);
            let high_i = self.quoted(fact.high.clone(), span);
            let scaled = call(
                "Nat.mul_le_mul_left",
                alloc::vec![fact.proof.clone(), k.clone()],
                span,
            );
            s_low = call(
                "add",
                alloc::vec![call("Nat.mul", alloc::vec![k.clone(), low_i], span), s_low],
                span,
            );
            s_high = call(
                "add",
                alloc::vec![call("Nat.mul", alloc::vec![k, high_i], span), s_high],
                span,
            );
            combined = call("Nat.add_le_add", alloc::vec![scaled, combined], span);
        }

        // The slack R = gap - Σ λᵢ·gapᵢ, a nonnegative combination of monomials.
        let mut slack = goal_gap.clone();
        for (gap, lambda) in reified[..facts_used].iter().zip(&multipliers) {
            for (key, v) in gap {
                *slack.entry(key.clone()).or_default() -= lambda * v;
            }
        }
        slack.retain(|_, v| *v != 0);
        let mut r = zero();
        for (key, coefficient) in slack.iter().rev() {
            let mut monomial = crate::syntax::unary(*coefficient as u128, span);
            for atom in key {
                let a = self.quoted(atoms[*atom].clone(), span);
                monomial = call("Nat.mul", alloc::vec![monomial, a], span);
            }
            r = call("add", alloc::vec![monomial, r], span);
        }

        // low + S_low ≤ low + S_high ≤ (low + S_high) + R = high + S_low.
        let low_e = self.quoted(low.clone(), span);
        let high_e = self.quoted(high.clone(), span);
        let step1 = call(
            "Nat.add_le_add_left",
            alloc::vec![combined, low_e.clone()],
            span,
        );
        let low_plus_high_sum = call("add", alloc::vec![low_e.clone(), s_high.clone()], span);
        let step2 = call(
            "Nat.le_add_right",
            alloc::vec![low_plus_high_sum.clone(), r.clone()],
            span,
        );

        // The identity (low + S_high) + R = high + S_low, by `ring` over the same atoms.
        let left_side = call("add", alloc::vec![low_plus_high_sum, r], span);
        let right_side = call("add", alloc::vec![high_e, s_low.clone()], span);
        let left_tm = self.elab_closed_nat(ctx, &left_side)?;
        let right_tm = self.elab_closed_nat(ctx, &right_side)?;
        let mut ring_atoms = Vec::new();
        let (l, rr) = (
            self.reify(&left_tm, true, &mut ring_atoms),
            self.reify(&right_tm, true, &mut ring_atoms),
        );
        let identity = self.ring_proof(&l, &rr, &ring_atoms, None, span);
        let chain = call(
            "Nat.le_trans",
            alloc::vec![
                call("Nat.le_trans", alloc::vec![step1, step2], span),
                call("Nat.le_of_eq", alloc::vec![identity], span)
            ],
            span,
        );
        Ok(call(
            "Nat.le_of_add_le_add_right",
            alloc::vec![s_low, chain],
            span,
        ))
    }

    /// Elaborates a `Nat` expression built by `omega` into a term.
    fn elab_closed_nat(&mut self, ctx: &Ctx, e: &Expr) -> Result<Tm, ElabError> {
        let nat = self.eval_in(ctx, &Tm::Const("Nat".into(), Vec::new()));
        let mut ctx = ctx.clone();
        let term = self.check(&mut ctx, e, &nat)?;
        // Read back through evaluation: solved metavariables are replaced.
        let value = self.eval_in(&ctx, &term);
        Ok(self.quote(ctx.depth(), &value))
    }

    fn elab_closed_int(&mut self, ctx: &Ctx, e: &Expr) -> Result<Tm, ElabError> {
        let int_ty = self.eval_in(ctx, &Tm::Const("Int".into(), Vec::new()));
        let mut ctx = ctx.clone();
        let term = self.check(&mut ctx, e, &int_ty)?;
        let value = self.eval_in(&ctx, &term);
        Ok(self.quote(ctx.depth(), &value))
    }

    /// A proof of `Int.Le(low, high)` from `Int` facts via Farkas certificate + `ring` on `Int`.
    fn omega_int_le(
        &mut self,
        ctx: &Ctx,
        facts: &[Fact],
        low: &Tm,
        high: &Tm,
        span: Span,
    ) -> Result<Expr, ElabError> {
        let mut atoms = Vec::new();
        let goal = (
            self.reify(low, false, &mut atoms),
            self.reify(high, false, &mut atoms),
        );
        let goal_gap = difference(&linearize(&goal.1), &linearize(&goal.0));
        let reified: Vec<Linear> = facts
            .iter()
            .map(|f| {
                let (a, b) = (
                    self.reify(&f.low, false, &mut atoms),
                    self.reify(&f.high, false, &mut atoms),
                );
                difference(&linearize(&b), &linearize(&a))
            })
            .collect();
        let facts_used = facts.len().min(OMEGA_MAX_FACTS);
        let multipliers =
            search_int_certificate(&goal_gap, &reified[..facts_used]).ok_or_else(|| {
                ElabError::new(
                    span,
                    format!(
                        "`omega` could not prove `{} ≤ {}` over `Int` from the hypotheses",
                        self.show_value(ctx, &self.eval_in(ctx, low)),
                        self.show_value(ctx, &self.eval_in(ctx, high))
                    ),
                )
            })?;

        let zero = || Expr::Var("Int.zero".into(), span);
        let (mut s_low, mut s_high) = (zero(), zero());
        let mut combined = call("Int.le_refl", alloc::vec![zero()], span);
        for (fact, lambda) in facts[..facts_used].iter().zip(&multipliers).rev() {
            if *lambda == 0 {
                continue;
            }
            let k = crate::syntax::unary(*lambda as u128, span);
            let k_int = call("Int.ofNat", alloc::vec![k.clone()], span);
            let low_i = self.quoted(fact.low.clone(), span);
            let high_i = self.quoted(fact.high.clone(), span);
            let scaled = call(
                "Int.mul_nonneg_le_mul_left",
                alloc::vec![fact.proof.clone(), k],
                span,
            );
            s_low = call(
                "Int.add",
                alloc::vec![
                    call("Int.mul", alloc::vec![k_int.clone(), low_i], span),
                    s_low
                ],
                span,
            );
            s_high = call(
                "Int.add",
                alloc::vec![call("Int.mul", alloc::vec![k_int, high_i], span), s_high],
                span,
            );
            combined = call("Int.add_le_add", alloc::vec![scaled, combined], span);
        }

        let mut slack = goal_gap.clone();
        for (gap, lambda) in reified[..facts_used].iter().zip(&multipliers) {
            for (key, v) in gap {
                *slack.entry(key.clone()).or_default() -= lambda * v;
            }
        }
        let r_nat_val = *slack.get(&Vec::new()).unwrap_or(&0) as u128;
        let r_nat = crate::syntax::unary(r_nat_val, span);
        let r = call("Int.ofNat", alloc::vec![r_nat.clone()], span);

        let low_e = self.quoted(low.clone(), span);
        let high_e = self.quoted(high.clone(), span);
        let step1 = call(
            "Int.add_le_add_left",
            alloc::vec![combined, low_e.clone()],
            span,
        );
        let low_plus_high_sum = call("Int.add", alloc::vec![low_e, s_high], span);
        let step2 = call(
            "Int.le_add_of_nat",
            alloc::vec![low_plus_high_sum.clone(), r_nat],
            span,
        );

        let left_side = call("Int.add", alloc::vec![low_plus_high_sum, r], span);
        let right_side = call("Int.add", alloc::vec![high_e, s_low.clone()], span);
        let left_tm = self.elab_closed_int(ctx, &left_side)?;
        let right_tm = self.elab_closed_int(ctx, &right_side)?;
        let mut ring_atoms = Vec::new();
        let (l, rr) = (
            self.reify(&left_tm, false, &mut ring_atoms),
            self.reify(&right_tm, false, &mut ring_atoms),
        );
        let int_ty = Tm::Const("Int".into(), Vec::new());
        let identity = self.ring_proof(&l, &rr, &ring_atoms, Some(int_ty), span);
        let chain = call(
            "Int.le_trans",
            alloc::vec![
                call("Int.le_trans", alloc::vec![step1, step2], span),
                call("Int.le_of_eq", alloc::vec![identity], span)
            ],
            span,
        );
        Ok(call(
            "Int.le_of_add_le_add_right",
            alloc::vec![s_low, chain],
            span,
        ))
    }
}

/// Multipliers `λ` for `Int`: every non-constant monomial must cancel (`== 0`),
/// and the constant slack must be nonnegative (`>= 0`).
fn search_int_certificate(gap: &Linear, facts: &[Linear]) -> Option<Vec<i64>> {
    let mut lambda = alloc::vec![0i64; facts.len()];
    let ok = |lambda: &[i64]| {
        let mut rest = gap.clone();
        for (f, l) in facts.iter().zip(lambda) {
            for (k, v) in f {
                *rest.entry(k.clone()).or_default() -= l * v;
            }
        }
        rest.iter()
            .all(|(k, v)| if k.is_empty() { *v >= 0 } else { *v == 0 })
    };
    let max_total = OMEGA_MAX_MULTIPLIER * facts.len() as i64;
    for total in 0..=max_total {
        if enumerate(&mut lambda, 0, total, &ok) {
            return Some(lambda);
        }
    }
    None
}

/// Multipliers `λ` (one per fact, at most `OMEGA_MAX_MULTIPLIER`) such that
/// `gap - Σ λᵢ gapᵢ` has no negative coefficient, fewest and smallest first.
fn search_certificate(gap: &Linear, facts: &[Linear]) -> Option<Vec<i64>> {
    let mut lambda = alloc::vec![0i64; facts.len()];
    let ok = |lambda: &[i64]| {
        let mut rest = gap.clone();
        for (f, l) in facts.iter().zip(lambda) {
            for (k, v) in f {
                *rest.entry(k.clone()).or_default() -= l * v;
            }
        }
        rest.values().all(|v| *v >= 0)
    };
    // Enumerate by total weight, so small certificates are found first.
    let max_total = OMEGA_MAX_MULTIPLIER * facts.len() as i64;
    for total in 0..=max_total {
        if enumerate(&mut lambda, 0, total, &ok) {
            return Some(lambda);
        }
    }
    None
}

fn enumerate(lambda: &mut [i64], at: usize, remaining: i64, ok: &dyn Fn(&[i64]) -> bool) -> bool {
    if at == lambda.len() {
        return remaining == 0 && ok(lambda);
    }
    let cap = remaining.min(OMEGA_MAX_MULTIPLIER);
    for v in 0..=cap {
        lambda[at] = v;
        if enumerate(lambda, at + 1, remaining - v, ok) {
            return true;
        }
    }
    lambda[at] = 0;
    false
}

/// Shifts the free variables of a term quoted at a shallower depth.
fn lift_tm(t: &Tm, amount: usize) -> Tm {
    crate::elab::lift(t, amount, 0)
}
