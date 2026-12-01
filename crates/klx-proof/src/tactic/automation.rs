//! `decide` and `split … generalizing`.

use alloc::{boxed::Box, format, rc::Rc, string::String, vec::Vec};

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
