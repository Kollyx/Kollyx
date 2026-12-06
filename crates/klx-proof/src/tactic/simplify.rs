use alloc::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    vec,
    vec::Vec,
};

use super::{
    Ctx, Elab, ElabError, Equality, Head, RewriteProof, RewriteSearch, RwRule, Span, V, Val, var,
};

const REWRITE_LIMIT: usize = 64;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Symbol<'a> {
    Constant(Cow<'a, str>, usize),
    Local(usize, usize),
    Sort,
    Product,
    Lambda,
}

impl<'a> Symbol<'a> {
    fn of(value: &'a Val) -> Option<Self> {
        Some(match value {
            Val::Rigid(Head::Const(name, _), args) => {
                Self::Constant(Cow::Borrowed(name), args.len())
            }
            Val::Rigid(Head::Var(level), args) => Self::Local(*level, args.len()),
            Val::Sort(_) => Self::Sort,
            Val::Pi(..) => Self::Product,
            Val::Lam(..) => Self::Lambda,
            // A literal is the constructor it stands for.
            Val::Lit(0) => Self::Constant(Cow::Borrowed("Nat.zero"), 0),
            Val::Lit(_) => Self::Constant(Cow::Borrowed("Nat.succ"), 1),
            Val::Flex(..) => return None,
        })
    }

    fn into_owned(self) -> Symbol<'static> {
        match self {
            Self::Constant(name, arity) => Symbol::Constant(Cow::Owned(name.into_owned()), arity),
            Self::Local(level, arity) => Symbol::Local(level, arity),
            Self::Sort => Symbol::Sort,
            Self::Product => Symbol::Product,
            Self::Lambda => Symbol::Lambda,
        }
    }
}

type RuleIndex<'a> = BTreeMap<Symbol<'a>, Vec<usize>>;

impl Elab {
    pub(super) fn simplify_goal(
        &mut self,
        ctx: &mut Ctx,
        mut id: usize,
        mut target: V,
        rules: &[RwRule],
        span: Span,
    ) -> Result<Option<usize>, ElabError> {
        let mut index = RuleIndex::new();
        for (number, rule) in rules.iter().enumerate() {
            let symbol = self.probe(|this| {
                let source_span = rule.rule.span();
                let (_, ty) = this.instantiate_rewrite_rule(ctx, rule)?;
                let eq = simplify_equality(&ty, source_span)?;
                let pattern = if rule.reverse { eq.right } else { eq.left };
                Symbol::of(&this.force(pattern))
                    .map(Symbol::into_owned)
                    .ok_or_else(|| {
                        ElabError::new(
                            source_span,
                            "`simplify` needs a fixed outer symbol in the rewrite pattern",
                        )
                    })
            })?;
            index.entry(symbol).or_default().push(number);
        }

        let depth = ctx.depth();
        let mut seen = vec![self.quote(depth, &target)];
        loop {
            let mut candidates = BTreeSet::new();
            self.simplify_candidates(&target, depth, &index, &mut candidates);
            let mut next = None;
            for number in candidates {
                let rule = &rules[number];
                let attempt = self.attempt(|this| this.try_simplify_rule(ctx, id, &target, rule));
                match attempt {
                    Ok(rewritten) => {
                        next = Some(rewritten);
                        break;
                    }
                    Err(None) => {}
                    Err(Some(error)) => return Err(error),
                }
            }
            let Some((next_id, next_target)) = next else {
                break;
            };
            let shape = self.quote(depth, &next_target);
            if seen.iter().any(|old| self.alpha_eq(old, &shape)) {
                return Err(ElabError::new(span, "`simplify` found a rewrite cycle"));
            }
            if seen.len() > REWRITE_LIMIT {
                return Err(ElabError::new(
                    span,
                    alloc::format!("`simplify` exceeded its limit of {REWRITE_LIMIT} rewrites"),
                ));
            }
            seen.push(shape);
            (id, target) = (next_id, next_target);
        }
        if self
            .attempt(|this| this.reflexivity(ctx, id, &target, span))
            .is_ok()
        {
            return Ok(None);
        }
        if self
            .attempt(|this| {
                let term = this.check(
                    ctx,
                    &crate::syntax::Expr::Var("True.intro".into(), span),
                    &target,
                )?;
                this.assign_goal(ctx, id, &term, span)
            })
            .is_ok()
        {
            return Ok(None);
        }
        if self
            .attempt(|this| this.recall(ctx, id, &target, span))
            .is_ok()
        {
            return Ok(None);
        }
        Ok(Some(id))
    }

    fn simplify_candidates(
        &self,
        value: &V,
        depth: usize,
        index: &RuleIndex<'_>,
        candidates: &mut BTreeSet<usize>,
    ) {
        let forced = self.force(value);
        if let Some(symbol) = Symbol::of(&forced)
            && let Some(numbers) = index.get(&symbol)
        {
            candidates.extend(numbers);
        }
        match &*forced {
            Val::Rigid(_, args) => {
                for arg in args {
                    self.simplify_candidates(arg, depth, index, candidates);
                }
            }
            Val::Pi(_, _, domain, body) | Val::Lam(_, _, domain, body) => {
                self.simplify_candidates(domain, depth, index, candidates);
                self.simplify_candidates(
                    &self.inst(body, var(depth)),
                    depth + 1,
                    index,
                    candidates,
                );
            }
            _ => {}
        }
    }

    /// A skipped candidate returns `Err(None)` so the caller rolls back its
    /// unification assignments, with no diagnostic for an inapplicable rule.
    fn try_simplify_rule(
        &mut self,
        ctx: &mut Ctx,
        id: usize,
        target: &V,
        rule: &RwRule,
    ) -> Result<(usize, V), Option<ElabError>> {
        let (terms, levels) = (self.metas.len(), self.level_metas.len());
        let (proof, ty) = self.instantiate_rewrite_rule(ctx, rule).map_err(Some)?;
        let eq = simplify_equality(&ty, rule.rule.span()).map_err(Some)?;
        let source = RewriteProof { eq, proof, rule };
        let depth = ctx.depth();
        let search = RewriteSearch {
            reduce: false,
            replacement: Some(source.replacement()),
        };
        let motive = self
            .rewrite_at(target, source.pattern(), depth, depth, search)
            .ok_or(None)?;
        if self.metas[terms..]
            .iter()
            .any(|meta| meta.solution.is_none())
        {
            return Err(None);
        }
        let next_target = self.rewritten_target(ctx, &motive, &source);
        if self.alpha_eq(&self.quote(depth, target), &self.quote(depth, &next_target)) {
            return Err(None);
        }
        let next_id = self
            .continue_rewrite(ctx, id, target, motive, &next_target, source)
            .map_err(Some)?;
        if self.level_metas[levels..].iter().any(Option::is_none) {
            return Err(None);
        }
        Ok((next_id, next_target))
    }
}

fn simplify_equality(ty: &V, span: Span) -> Result<Equality<'_>, ElabError> {
    Equality::from_value(ty)
        .ok_or_else(|| ElabError::new(span, "`simplify` expected a proof of equality"))
}
