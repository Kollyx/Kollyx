use alloc::{format, rc::Rc, string::String, vec::Vec};
use core::fmt::Write;

use crate::syntax::ChainStep;

use super::{Ctx, Elab, ElabError, Equality, Head, Icit, Span, Tactic, Tm, V, Val, app, lift, var};

impl Elab {
    pub(super) fn choose(
        &mut self,
        id: usize,
        branches: &[Vec<Tactic>],
        span: Span,
    ) -> Result<(), ElabError> {
        let mut message = String::from("`choose` could not solve the goal");
        for (index, branch) in branches.iter().enumerate() {
            match self.attempt(|this| this.finish_tactics(id, branch, span)) {
                Ok(()) => return Ok(()),
                Err(error) => {
                    let summary = error.message.lines().next().unwrap_or(&error.message);
                    let _ = write!(message, "\n  branch {}: {summary}", index + 1);
                }
            }
        }
        Err(ElabError::new(span, message))
    }

    pub(super) fn chain(
        &mut self,
        ctx: &mut Ctx,
        id: usize,
        target: &V,
        steps: &[ChainStep],
        span: Span,
    ) -> Result<(), ElabError> {
        let forced = self.whnf(target);
        let (Some(eq), Val::Rigid(head, _)) = (Equality::from_value(&forced), &*forced) else {
            return Err(ElabError::new(span, "`chain` expected an equality goal"));
        };
        let depth = ctx.depth();
        let mut previous = eq.left.clone();
        let mut links = Vec::with_capacity(steps.len());
        for (index, step) in steps.iter().enumerate() {
            let endpoint = self.check(ctx, &step.endpoint, eq.carrier)?;
            let next = self.eval_in(ctx, &endpoint);
            if index + 1 == steps.len() {
                self.unify_at(ctx, step.endpoint.span(), &next, eq.right)
                    .map_err(|error| {
                        ElabError::new(
                            error.span,
                            format!("`chain` ends at the wrong term\n{}", error.message),
                        )
                    })?;
            }
            let link_type = equality(head, eq.carrier, &previous, &next);
            let proof = self.check(ctx, &step.proof, &link_type)?;
            links.push((endpoint, proof));
            previous = next;
        }

        let Some((last, mut proof)) = links.pop() else {
            return Err(ElabError::new(span, "`chain` needs at least one `to` step"));
        };
        if !links.is_empty() {
            let trans = self.chain_transitivity(ctx, head, eq.carrier, span)?;
            let carrier = self.quote(depth, eq.carrier);
            let origin = self.quote(depth, eq.left);
            while let Some((middle, link)) = links.pop() {
                let left = links
                    .last()
                    .map_or(&origin, |(endpoint, _)| endpoint)
                    .clone();
                proof = [carrier.clone(), left, middle, last.clone(), link, proof]
                    .into_iter()
                    .fold(trans.clone(), app);
            }
        }
        self.assign_goal(ctx, id, &proof, span)
    }

    fn chain_transitivity(
        &mut self,
        ctx: &mut Ctx,
        head: &Head,
        carrier: &V,
        span: Span,
    ) -> Result<Tm, ElabError> {
        // Check the rule once on arbitrary endpoints and premises. Composing the
        // actual links can then reuse it without rechecking each proof suffix.
        let (trans, mut ty) = self
            .infer_name(&Ctx::new(), "Eq.trans", span)
            .map_err(|_| ElabError::new(span, "`chain` requires `Eq.trans` for multiple steps"))?;
        let depth = ctx.depth();
        let (a, b, c) = (var(depth), var(depth + 1), var(depth + 2));
        for name in ["a", "b", "c"] {
            ctx.bind(name, carrier.clone());
        }
        ctx.bind("ab", equality(head, carrier, &a, &b));
        ctx.bind("bc", equality(head, carrier, &b, &c));
        let result = (|| {
            let mut application = trans.clone();
            self.apply_core_arg(
                ctx,
                &mut application,
                &mut ty,
                self.quote(depth + 5, carrier),
                span,
            )?;
            for index in (0..5).rev() {
                self.apply_core_arg(ctx, &mut application, &mut ty, Tm::Var(index), span)?;
            }
            self.unify_at(ctx, span, &ty, &equality(head, carrier, &a, &c))?;
            Ok(trans)
        })();
        for _ in 0..5 {
            ctx.pop();
        }
        result
    }

    pub(super) fn contradict(
        &mut self,
        ctx: &mut Ctx,
        id: usize,
        target: &V,
        span: Span,
    ) -> Result<(), ElabError> {
        let (false_term, _) = self.infer_name(&Ctx::new(), "False", span)?;
        let false_type = self.eval_in(ctx, &false_term);
        let contradiction = self.find_contradiction(ctx, &false_type).ok_or_else(|| {
            ElabError::new(
                span,
                "`contradict` found no `False` hypothesis or contradictory pair",
            )
        })?;

        let (mut recursor, mut ty) = self.infer_name(&Ctx::new(), "False.rec", span)?;
        let motive = Tm::Lam(
            "_".into(),
            Icit::Explicit,
            Rc::new(false_term),
            Rc::new(lift(&self.quote(ctx.depth(), target), 1, 0)),
        );
        self.apply_core_arg(ctx, &mut recursor, &mut ty, motive, span)?;
        self.apply_core_arg(ctx, &mut recursor, &mut ty, contradiction, span)?;
        self.unify_at(ctx, span, &ty, target)?;
        self.assign_goal(ctx, id, &recursor, span)
    }

    fn find_contradiction(&mut self, ctx: &Ctx, false_type: &V) -> Option<Tm> {
        let depth = ctx.depth();
        for (index, ty) in ctx.types.iter().rev().enumerate() {
            if self
                .attempt(|this| this.unify(depth, ty, false_type))
                .is_ok()
            {
                return Some(Tm::Var(index));
            }
        }
        for (negation, ty) in ctx.types.iter().rev().enumerate() {
            let forced = self.whnf(ty);
            let Val::Pi(_, _, domain, body) = &*forced else {
                continue;
            };
            for (witness, ty) in ctx.types.iter().rev().enumerate() {
                let result = self.attempt(|this| {
                    this.unify(depth, ty, domain)?;
                    let result = this.inst(body, var(depth - 1 - witness));
                    this.unify(depth, &result, false_type)
                });
                if result.is_ok() {
                    return Some(app(Tm::Var(negation), Tm::Var(witness)));
                }
            }
        }
        None
    }
}

fn equality(head: &Head, carrier: &V, left: &V, right: &V) -> V {
    Rc::new(Val::Rigid(
        head.clone(),
        alloc::vec![carrier.clone(), left.clone(), right.clone()],
    ))
}
