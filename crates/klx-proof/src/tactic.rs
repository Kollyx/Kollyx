//! Tactics build proof terms by assigning metavariables in their local contexts.

mod automation;
mod reasoning;
mod simplify;

use alloc::{
    collections::VecDeque,
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};
use core::fmt::Write;

use crate::{
    ElabError,
    elab::{Ctx, lams, lift},
    engine::{Elab, Head, Tm, V, Val, fresh_name, show, var},
    syntax::{Case, Expr, Icit, RwRule, Span, Tactic},
};

impl Elab {
    pub(crate) fn elab_tactics(
        &mut self,
        ctx: &Ctx,
        expected: &V,
        tactics: &[Tactic],
        span: Span,
    ) -> Result<Tm, ElabError> {
        let goal = self.metas.len();
        let proof = self.fresh_meta(&ctx.names, &ctx.types, expected);
        self.finish_tactics(goal, tactics, span)?;
        Ok(proof)
    }

    fn finish_tactics(
        &mut self,
        goal: usize,
        tactics: &[Tactic],
        span: Span,
    ) -> Result<(), ElabError> {
        let pending = self.run_tactics([goal], tactics)?;
        if !pending.is_empty() {
            let mut message = format!("unsolved goals ({})", pending.len());
            for (index, id) in pending.into_iter().enumerate() {
                let _ = write!(message, "\n\ngoal {}\n{}", index + 1, self.show_goal(id));
            }
            return Err(ElabError::new(span, message));
        }
        Ok(())
    }

    fn run_tactics(
        &mut self,
        goals: impl IntoIterator<Item = usize>,
        tactics: &[Tactic],
    ) -> Result<Vec<usize>, ElabError> {
        let mut pending: VecDeque<_> = goals.into_iter().collect();
        for tactic in tactics {
            let span = tactic.span();
            let id = core::iter::from_fn(|| pending.pop_front())
                .find(|&id| self.metas[id].solution.is_none())
                .ok_or_else(|| ElabError::new(span, "no goals to solve"))?;
            let (mut ctx, target) = self.goal_context(id);
            let hypotheses = ctx
                .names
                .iter()
                .zip(&ctx.types)
                .filter(|(n, _)| !n.is_empty())
                .map(|(n, ty)| (n.clone(), self.show_value(&ctx, ty)))
                .collect();
            let goal_str = self.show_value(&ctx, &target);
            self.goal_snapshots.push(crate::GoalSnapshot {
                span,
                hypotheses,
                target: goal_str,
            });
            let start = self.metas.len();
            let mut ordered_goals = Vec::new();
            let result = match tactic {
                Tactic::Intro(names, _) => {
                    let default = (String::new(), span);
                    let names = if names.is_empty() {
                        core::slice::from_ref(&default)
                    } else {
                        names
                    };
                    self.introduce(&mut ctx, &target, names)
                        .and_then(|(proof, _)| self.assign_goal(&ctx, id, &proof, span))
                }
                Tactic::Exact(expr, _) => self
                    .check(&mut ctx, expr, &target)
                    .and_then(|proof| self.assign_goal(&ctx, id, &proof, span)),
                Tactic::Apply(expr, _) => self
                    .infer(&mut ctx, expr)
                    .and_then(|(term, ty)| self.apply_to_goal(&ctx, term, ty, &target, span))
                    .and_then(|proof| self.assign_goal(&ctx, id, &proof, span)),
                Tactic::Rfl(_) => self.reflexivity(&ctx, id, &target, span),
                Tactic::Recall(_) => self.recall(&ctx, id, &target, span),
                Tactic::Construct(_) => self.construct(&ctx, id, &target, span),
                Tactic::Left(_) => self.choose_constructor(&ctx, id, &target, 0, "left", span),
                Tactic::Right(_) => self.choose_constructor(&ctx, id, &target, 1, "right", span),
                Tactic::Reshape(ty, _) => self.check_type(&mut ctx, ty).and_then(|(term, _)| {
                    let reshaped = self.eval_in(&ctx, &term);
                    self.unify_at(&ctx, ty.span(), &reshaped, &target)?;
                    let hole = self.fresh_meta(&ctx.names, &ctx.types, &reshaped);
                    self.assign_goal(&ctx, id, &hole, span)
                }),
                Tactic::Derive {
                    name, ty, proof, ..
                } => self
                    .intermediate(&mut ctx, &target, name, ty, proof, span)
                    .and_then(|term| self.assign_goal(&ctx, id, &term, span)),
                Tactic::Focus(steps, _) => self.finish_tactics(id, steps, span),
                Tactic::Choose(branches, _) => self.choose(id, branches, span),
                Tactic::Chain(steps, _) => self.chain(&mut ctx, id, &target, steps, span),
                Tactic::Contradict(_) => self.contradict(&mut ctx, id, &target, span),
                Tactic::Rw(rules, _) => self.rewrite_goal(&mut ctx, id, &target, rules, span),
                Tactic::Simplify(rules, _) => self
                    .simplify_goal(&mut ctx, id, target, rules, span)
                    .map(|remaining| ordered_goals.extend(remaining)),
                Tactic::Induction {
                    var,
                    var_span,
                    cases,
                    generalizing,
                    ..
                } => self
                    .induction_generalizing(
                        &mut ctx,
                        &target,
                        var,
                        *var_span,
                        cases,
                        generalizing,
                        span,
                    )
                    .and_then(|(proof, cases)| {
                        ordered_goals = cases;
                        self.assign_goal(&ctx, id, &proof, span)
                    }),
                Tactic::Decide(_) => self
                    .decide(&mut ctx, &target, span)
                    .and_then(|proof| self.assign_goal(&ctx, id, &proof, span)),
                Tactic::Ring(_) => self.ring(&mut ctx, id, target, span),
                Tactic::Omega(_) => self.omega(&mut ctx, id, target, span),
                Tactic::Search(_) => self.search_lemma(&mut ctx, id, &target, span),
                Tactic::Simp(extra, _) => {
                    let mut rules: Vec<RwRule> = self
                        .simp_lemmas
                        .iter()
                        .map(|name| RwRule {
                            reverse: false,
                            rule: Expr::Var(name.clone(), span),
                        })
                        .collect();
                    // Also include local equality hypotheses (`h: a = b`) whose LHS has a fixed outer symbol.
                    for (name, ty) in ctx.names.iter().zip(&ctx.types) {
                        if name.is_empty() {
                            continue;
                        }
                        if let Some(eq) = Equality::from_value(ty)
                            && !matches!(&*self.force(eq.left), Val::Flex(..))
                        {
                            rules.push(RwRule {
                                reverse: false,
                                rule: Expr::Var(name.clone(), span),
                            });
                        }
                    }
                    rules.extend(extra.iter().cloned());
                    if rules.is_empty() {
                        self.reflexivity(&ctx, id, &target, span)
                            .or_else(|_| {
                                self.attempt(|this| {
                                    let term = this.check(&mut ctx, &Expr::Var("True.intro".into(), span), &target)?;
                                    this.assign_goal(&ctx, id, &term, span)
                                })
                            })
                            .or_else(|_| self.recall(&ctx, id, &target, span))
                            .map_err(|_| {
                                ElabError::new(
                                    span,
                                    "`simp` has no rules: mark lemmas with `@[simp]` or list them as `simp [lemma];`",
                                )
                            })
                    } else {
                        self.simplify_goal(&mut ctx, id, target, &rules, span)
                            .map(|remaining| ordered_goals.extend(remaining))
                    }
                }
            };
            result.map_err(|error| {
                ElabError::new(
                    error.span,
                    format!("{}\n\n{}", error.message, self.show_goal(id)),
                )
            })?;
            for id in (start..self.metas.len()).rev() {
                if self.metas[id].solution.is_none() && !ordered_goals.contains(&id) {
                    pending.push_front(id);
                }
            }
            for new in ordered_goals.into_iter().rev() {
                pending.push_front(new);
            }
        }
        Ok(pending
            .into_iter()
            .filter(|&id| self.metas[id].solution.is_none())
            .collect())
    }

    fn goal_context(&self, id: usize) -> (Ctx, V) {
        let entry = &self.metas[id];
        (
            Ctx {
                names: entry.names.clone(),
                types: entry.ctx.clone(),
                env: (0..entry.ctx.len()).map(var).collect(),
            },
            entry.target.clone(),
        )
    }

    fn show_goal(&self, id: usize) -> String {
        let (ctx, ty) = self.goal_context(id);
        let mut text = String::new();
        for (index, (name, ty)) in ctx.names.iter().zip(&ctx.types).enumerate() {
            let _ = writeln!(
                text,
                "  {name} : {}",
                show(&ctx.names[..index], &self.quote(index, ty))
            );
        }
        let _ = write!(text, "  ⊢ {}", self.show_value(&ctx, &ty));
        text
    }

    fn assign_goal(
        &mut self,
        ctx: &Ctx,
        id: usize,
        proof: &Tm,
        span: Span,
    ) -> Result<(), ElabError> {
        let goal = Rc::new(Val::Flex(id, ctx.env.clone()));
        self.unify_at(ctx, span, &goal, &self.eval_in(ctx, proof))
    }

    fn introduce(
        &mut self,
        ctx: &mut Ctx,
        target: &V,
        names: &[(String, Span)],
    ) -> Result<(Tm, usize), ElabError> {
        let mut target = target.clone();
        let mut binders = Vec::new();
        let result = (|| {
            for (requested, span) in names {
                let forced = self.whnf(&target);
                let Val::Pi(name, icit, domain, body) = &*forced else {
                    return Err(ElabError::new(*span, "`take` expected a function type"));
                };
                let name = if requested.is_empty() {
                    fresh_name(&ctx.names, name)
                } else {
                    requested.clone()
                };
                binders.push((name.clone(), *icit, self.quote(ctx.depth(), domain)));
                target = self.inst(body, var(ctx.depth()));
                ctx.bind(&name, domain.clone());
            }
            let id = self.metas.len();
            let hole = self.fresh_meta(&ctx.names, &ctx.types, &target);
            Ok((lams(&binders, hole), id))
        })();
        for _ in &binders {
            ctx.pop();
        }
        result
    }

    fn apply_to_goal(
        &mut self,
        ctx: &Ctx,
        mut term: Tm,
        mut ty: V,
        target: &V,
        span: Span,
    ) -> Result<Tm, ElabError> {
        loop {
            let why = match self.attempt(|this| this.unify(ctx.depth(), &ty, target)) {
                Ok(()) => return Ok(term),
                Err(why) => why,
            };
            let forced = self.whnf(&ty);
            let Val::Pi(_, _, domain, body) = &*forced else {
                return Err(self.type_mismatch(ctx, span, &ty, target, &why));
            };
            let arg = self.fresh_meta(&ctx.names, &ctx.types, domain);
            ty = self.inst(body, self.eval_in(ctx, &arg));
            term = app(term, arg);
        }
    }

    fn recall(&mut self, ctx: &Ctx, id: usize, target: &V, span: Span) -> Result<(), ElabError> {
        for (index, ty) in ctx.types.iter().rev().enumerate() {
            if self
                .attempt(|this| {
                    this.unify(ctx.depth(), ty, target)
                        .map_err(|why| ElabError::new(span, why))?;
                    this.assign_goal(ctx, id, &Tm::Var(index), span)
                })
                .is_ok()
            {
                return Ok(());
            }
        }
        Err(ElabError::new(
            span,
            "`recall` found no hypothesis matching the goal",
        ))
    }

    fn construct(&mut self, ctx: &Ctx, id: usize, target: &V, span: Span) -> Result<(), ElabError> {
        let forced = self.whnf(target);
        let view = match &*forced {
            Val::Rigid(Head::Const(family, _), _) => self.kernel.inductive_view(family),
            _ => None,
        }
        .ok_or_else(|| ElabError::new(span, "`construct` expected an inductive goal"))?;

        for ctor in view.constructors {
            if self
                .attempt(|this| {
                    // Constructor lookup names the declaration even if a local shadows it.
                    let (term, ty) = this.infer_name(&Ctx::new(), &ctor.name, span)?;
                    let proof = this.apply_to_goal(ctx, term, ty, target, span)?;
                    this.assign_goal(ctx, id, &proof, span)
                })
                .is_ok()
            {
                return Ok(());
            }
        }
        Err(ElabError::new(
            span,
            "`construct` found no constructor matching the goal",
        ))
    }

    fn choose_constructor(
        &mut self,
        ctx: &Ctx,
        id: usize,
        target: &V,
        ctor_index: usize,
        tactic_name: &str,
        span: Span,
    ) -> Result<(), ElabError> {
        let forced = self.whnf(target);
        let (family, view) = match &*forced {
            Val::Rigid(Head::Const(family, _), _) => {
                (family.clone(), self.kernel.inductive_view(family))
            }
            _ => (String::new(), None),
        };
        let view = view.ok_or_else(|| {
            ElabError::new(
                span,
                format!("`{tactic_name}` expected a two-constructor inductive goal"),
            )
        })?;
        if view.constructors.len() != 2 {
            return Err(ElabError::new(
                span,
                format!(
                    "`{tactic_name}` expected a two-constructor inductive goal (such as `Or`), found `{family}` with {} constructor(s)",
                    view.constructors.len()
                ),
            ));
        }
        let ctor = &view.constructors[ctor_index];
        let (term, ty) = self.infer_name(&Ctx::new(), &ctor.name, span)?;
        let proof = self.apply_to_goal(ctx, term, ty, target, span)?;
        self.assign_goal(ctx, id, &proof, span)
    }

    fn intermediate(
        &mut self,
        ctx: &mut Ctx,
        target: &V,
        name: &str,
        ty: &Expr,
        evidence: &Expr,
        span: Span,
    ) -> Result<Tm, ElabError> {
        let (domain, _) = self.check_type(ctx, ty)?;
        let ty = self.eval_in(ctx, &domain);
        let proof = self.check(ctx, evidence, &ty)?;
        // Check following steps against a variable. Its witness stays outside
        // the context until the checked continuation is applied to it.
        ctx.bind(name, ty);
        let cont_id = self.metas.len();
        let cont_depth = ctx.depth();
        let continuation = self.fresh_meta(&ctx.names, &ctx.types, target);
        self.pending_derives
            .push((name.to_string(), span, cont_id, cont_depth));
        ctx.pop();
        let bind = Tm::Lam(
            name.into(),
            Icit::Explicit,
            Rc::new(domain),
            Rc::new(continuation),
        );
        Ok(app(bind, proof))
    }

    fn reflexivity(
        &mut self,
        ctx: &Ctx,
        id: usize,
        target: &V,
        span: Span,
    ) -> Result<(), ElabError> {
        let forced = self.whnf(target);
        let Some(eq) = Equality::from_value(&forced) else {
            return Err(ElabError::new(
                span,
                "`reflexive` expected an equality goal",
            ));
        };
        self.unify_at(ctx, span, eq.left, eq.right)?;
        let (refl, ty) = self.infer_name(&Ctx::new(), "Eq.refl", span)?;
        let start = self.metas.len();
        let proof = self.apply_to_goal(ctx, refl, ty, target, span)?;
        if self.metas[start..]
            .iter()
            .any(|meta| meta.solution.is_none())
        {
            return Err(ElabError::new(
                span,
                "`reflexive` could not infer the arguments of `Eq.refl`",
            ));
        }
        self.assign_goal(ctx, id, &proof, span)
    }

    #[allow(clippy::too_many_arguments)]
    fn induction(
        &mut self,
        ctx: &mut Ctx,
        target: &V,
        name: &str,
        name_span: Span,
        cases: &[Case],
        extra_binders: usize,
        span: Span,
    ) -> Result<(Tm, Vec<usize>), ElabError> {
        let level = ctx.lookup(name).ok_or_else(|| {
            ElabError::new(
                name_span,
                format!("`split` requires a local variable, found `{name}`"),
            )
        })?;
        let ty = self.whnf(&ctx.types[level]);
        let Val::Rigid(Head::Const(family, _), _) = &*ty else {
            return Err(ElabError::new(
                name_span,
                "`split` requires an inductive type",
            ));
        };
        let recursor = self
            .kernel
            .recursor_of(family)
            .ok_or_else(|| {
                ElabError::new(name_span, format!("`{family}` has no inductive recursor"))
            })?
            .to_string();
        let constructors = self.sigs[&recursor]
            .recursor
            .as_ref()
            .unwrap()
            .constructors
            .clone();
        let mut branches = alloc::vec![None; constructors.len()];
        for case in cases {
            let index = constructors
                .iter()
                .position(|ctor| {
                    ctor == &case.constructor
                        || ctor.rsplit('.').next() == Some(case.constructor.as_str())
                })
                .ok_or_else(|| {
                    ElabError::new(
                        case.span,
                        format!(
                            "unknown induction case `{}` for `{family}`",
                            case.constructor
                        ),
                    )
                })?;
            if branches[index].replace(case).is_some() {
                return Err(ElabError::new(
                    case.span,
                    format!("duplicate induction case `{}`", case.constructor),
                ));
            }
            let info = self.sigs[&constructors[index]]
                .constructor
                .as_ref()
                .unwrap();
            if case.names.len() > info.num_fields + info.recursive.len() + extra_binders {
                return Err(ElabError::new(
                    case.span,
                    format!("too many binders for induction case `{}`", case.constructor),
                ));
            }
        }
        let major = Expr::Var(name.into(), name_span);
        let mut goals = Vec::new();
        let proof =
            self.elab_eliminator(ctx, &recursor, &major, span, target, |this, ctx, minors| {
                for ((meta, ty), branch) in minors.iter().zip(branches) {
                    let value = this.eval_in(ctx, meta);
                    let Val::Flex(id, _) = &*value else {
                        unreachable!("a recursor case begins as a metavariable")
                    };
                    let Some(case) = branch else {
                        goals.push(*id);
                        continue;
                    };
                    let goal = if case.names.is_empty() {
                        *id
                    } else {
                        let (proof, goal) = this.introduce(ctx, ty, &case.names)?;
                        this.assign_goal(ctx, *id, &proof, case.span)?;
                        goal
                    };
                    goals.extend(this.run_tactics([goal], &case.tactics)?);
                }
                Ok(())
            })?;
        Ok((proof, goals))
    }

    fn rewrite_goal(
        &mut self,
        ctx: &mut Ctx,
        mut id: usize,
        target: &V,
        rules: &[RwRule],
        span: Span,
    ) -> Result<(), ElabError> {
        let mut target = target.clone();
        for rule in rules {
            (id, target) = self.rewrite_once(ctx, id, &target, rule)?;
        }
        if self
            .attempt(|this| this.reflexivity(ctx, id, &target, span))
            .is_err()
        {
            let _ = self.attempt(|this| {
                let term = this.check(ctx, &Expr::Var("True.intro".into(), span), &target)?;
                this.assign_goal(ctx, id, &term, span)
            });
        }
        Ok(())
    }

    fn search_lemma(
        &mut self,
        ctx: &mut Ctx,
        id: usize,
        target: &V,
        span: Span,
    ) -> Result<(), ElabError> {
        // 1. Try local hypotheses first.
        if self
            .attempt(|this| this.recall(ctx, id, target, span))
            .is_ok()
        {
            return Ok(());
        }
        // 2. Try reflexivity / True.intro.
        if self
            .attempt(|this| this.reflexivity(ctx, id, target, span))
            .is_ok()
        {
            return Ok(());
        }
        // 3. Search public checked theorems/definitions whose conclusion unifies with `target`
        //    and leaves no unsolved subgoals.
        let candidates: Vec<String> = self
            .sigs
            .keys()
            .filter(|name| !self.private_decls.contains_key(name.as_str()))
            .cloned()
            .collect();
        for name in candidates {
            let expr = Expr::Var(name.clone(), span);
            let before_metas = self.metas.len();
            let ok = self.attempt(|this| {
                let (term, ty) = this.infer(ctx, &expr)?;
                let proof = this.apply_to_goal(ctx, term, ty, target, span)?;
                this.resolve_instances(true)?;
                let has_open_subgoals = this.metas[before_metas..]
                    .iter()
                    .any(|m| m.solution.is_none());
                if has_open_subgoals {
                    return Err(ElabError::new(span, "open subgoals"));
                }
                this.assign_goal(ctx, id, &proof, span)
            });
            if ok.is_ok() {
                return Ok(());
            }
        }
        Err(ElabError::new(
            span,
            "`search` found no hypothesis or lemma that closes the goal",
        ))
    }

    fn rewrite_once(
        &mut self,
        ctx: &mut Ctx,
        id: usize,
        target: &V,
        rule: &RwRule,
    ) -> Result<(usize, V), ElabError> {
        let span = rule.rule.span();
        let (proof, ty) = self.instantiate_rewrite_rule(ctx, rule)?;
        let eq = Equality::from_value(&ty)
            .ok_or_else(|| ElabError::new(span, "`rewrite` expected a proof of equality"))?;
        let source = RewriteProof { eq, proof, rule };
        let pattern = source.pattern();
        let depth = ctx.depth();
        let motive_body = self
            .rewrite_at(target, pattern, depth, depth, RewriteSearch::default())
            .or_else(|| {
                self.rewrite_at(
                    target,
                    pattern,
                    depth,
                    depth,
                    RewriteSearch {
                        reduce: true,
                        replacement: None,
                    },
                )
            })
            .ok_or_else(|| {
                ElabError::new(
                    span,
                    format!(
                        "`rewrite` found no occurrence of {} in the goal",
                        self.show_value(ctx, pattern)
                    ),
                )
            })?;
        let rewritten = self.rewritten_target(ctx, &motive_body, &source);
        let next = self.continue_rewrite(ctx, id, target, motive_body, &rewritten, source)?;
        Ok((next, rewritten))
    }

    fn instantiate_rewrite_rule(
        &mut self,
        ctx: &mut Ctx,
        rule: &RwRule,
    ) -> Result<(Tm, V), ElabError> {
        let (mut proof, mut ty) = self.infer(ctx, &rule.rule)?;
        while let Val::Pi(_, _, domain, body) = &*self.whnf(&ty) {
            let arg = self.fresh_meta(&ctx.names, &ctx.types, domain);
            ty = self.inst(body, self.eval_in(ctx, &arg));
            proof = app(proof, arg);
        }
        Ok((proof, self.whnf(&ty)))
    }

    fn rewritten_target(&self, ctx: &Ctx, motive_body: &Tm, source: &RewriteProof<'_>) -> V {
        let mut env = ctx.env.clone();
        env.push(source.replacement().clone());
        self.eval(&env, &None, motive_body)
    }

    fn continue_rewrite(
        &mut self,
        ctx: &mut Ctx,
        id: usize,
        target: &V,
        motive_body: Tm,
        rewritten: &V,
        source: RewriteProof<'_>,
    ) -> Result<usize, ElabError> {
        let span = source.rule.rule.span();
        let next = self.metas.len();
        let hole = self.fresh_meta(&ctx.names, &ctx.types, rewritten);
        let transport = self.rewrite_transport(ctx, target, motive_body, hole, source)?;
        self.assign_goal(ctx, id, &transport, span)?;
        Ok(next)
    }

    /// Find the first occurrence with the same head and unify its arguments.
    /// The replacement is a fresh binder outside any binders in the goal.
    fn rewrite_at(
        &mut self,
        value: &V,
        pattern: &V,
        base: usize,
        depth: usize,
        search: RewriteSearch<'_>,
    ) -> Option<Tm> {
        let forced = self.force(value);
        let pattern = if search.reduce {
            self.whnf(pattern)
        } else {
            self.force(pattern)
        };
        let offset = depth - base;
        if same_head(&forced, &pattern)
            && self
                .attempt(|this| {
                    if let Some(replacement) = search.replacement {
                        // Unfolding the matched head can erase patterns such
                        // as `add(n, Nat.zero)` before matching their arguments.
                        this.unify_shallow(depth, &forced, &pattern)
                            .map_err(|_| ())?;
                        if this
                            .alpha_eq(&this.quote(depth, &forced), &this.quote(depth, replacement))
                        {
                            return Err(());
                        }
                    } else {
                        this.unify(depth, &forced, &pattern).map_err(|_| ())?;
                    }
                    Ok(())
                })
                .is_ok()
        {
            return Some(Tm::Var(offset));
        }

        let result = match &*forced {
            Val::Rigid(head, args) => {
                let mut result = None;
                for (i, arg) in args.iter().enumerate() {
                    if let Some(rewritten) = self.rewrite_at(arg, &pattern, base, depth, search) {
                        let head = match head {
                            Head::Var(level) => lift(&Tm::Var(depth - 1 - level), 1, offset),
                            Head::Const(name, levels) => Tm::Const(name.clone(), levels.clone()),
                        };
                        let mut term = head;
                        for arg in &args[..i] {
                            term = app(term, lift(&self.quote(depth, arg), 1, offset));
                        }
                        term = app(term, rewritten);
                        for arg in &args[i + 1..] {
                            term = app(term, lift(&self.quote(depth, arg), 1, offset));
                        }
                        result = Some(term);
                        break;
                    }
                }
                result
            }
            Val::Pi(name, icit, domain, clo) | Val::Lam(name, icit, domain, clo) => {
                let body = self.inst(clo, var(depth));
                let children =
                    if let Some(a) = self.rewrite_at(domain, &pattern, base, depth, search) {
                        Some((a, lift(&self.quote(depth + 1, &body), 1, offset + 1)))
                    } else {
                        self.rewrite_at(&body, &pattern, base, depth + 1, search)
                            .map(|b| (lift(&self.quote(depth, domain), 1, offset), b))
                    };
                children.map(|(a, b)| {
                    if matches!(&*forced, Val::Pi(..)) {
                        Tm::Pi(name.clone(), *icit, Rc::new(a), Rc::new(b))
                    } else {
                        Tm::Lam(name.clone(), *icit, Rc::new(a), Rc::new(b))
                    }
                })
            }
            _ => None,
        };
        if result.is_none() && search.reduce {
            let unfolded = self.whnf(&forced);
            if !Rc::ptr_eq(&unfolded, &forced) {
                return self.rewrite_at(&unfolded, &pattern, base, depth, search);
            }
        }
        result
    }

    fn rewrite_transport(
        &mut self,
        ctx: &mut Ctx,
        target: &V,
        motive_body: Tm,
        hole: Tm,
        source: RewriteProof<'_>,
    ) -> Result<Tm, ElabError> {
        let RewriteProof { eq, proof, rule } = source;
        let span = rule.rule.span();
        let rec = self
            .sigs
            .get("Eq.rec")
            .and_then(|sig| sig.recursor.as_ref());
        if !rec.is_some_and(|rec| (rec.num_params, rec.num_indices, rec.num_minors) == (2, 1, 1)) {
            return Err(ElabError::new(
                span,
                "`rewrite` requires the equality recursor `Eq.rec`",
            ));
        }
        let depth = ctx.depth();
        let (mut term, mut ty) = self.infer_name(&Ctx::new(), "Eq.rec", span)?;
        self.apply_core_arg(ctx, &mut term, &mut ty, self.quote(depth, eq.carrier), span)?;
        self.apply_core_arg(ctx, &mut term, &mut ty, self.quote(depth, eq.left), span)?;

        let motive_ty = self.pi_domain(&ty, span)?;
        let Val::Pi(_, _, index_ty, rest) = &*self.whnf(&motive_ty) else {
            return Err(ElabError::new(
                span,
                "`rewrite` expected an index binder in `Eq.rec`",
            ));
        };
        let equality_ty = self.pi_domain(&self.inst(rest, var(depth)), span)?;
        let motive_body = lift(&motive_body, 1, 0);
        let goal = self.quote(depth, target);
        // For a forward rewrite, transport the identity along the equality to
        // get a function from the rewritten goal back to the original goal.
        let body = if rule.reverse {
            motive_body
        } else {
            Tm::Pi(
                "_".into(),
                Icit::Explicit,
                Rc::new(motive_body),
                Rc::new(lift(&goal, 3, 0)),
            )
        };
        let motive = lams(
            &alloc::vec![
                ("x".into(), Icit::Explicit, self.quote(depth, index_ty)),
                (
                    "_".into(),
                    Icit::Explicit,
                    self.quote(depth + 1, &equality_ty)
                ),
            ],
            body,
        );
        self.apply_core_arg(ctx, &mut term, &mut ty, motive, span)?;
        let base = if rule.reverse {
            hole.clone()
        } else {
            Tm::Lam(
                "x".into(),
                Icit::Explicit,
                Rc::new(goal),
                Rc::new(Tm::Var(0)),
            )
        };
        self.apply_core_arg(ctx, &mut term, &mut ty, base, span)?;
        self.apply_core_arg(ctx, &mut term, &mut ty, self.quote(depth, eq.right), span)?;
        self.apply_core_arg(ctx, &mut term, &mut ty, proof, span)?;
        if !rule.reverse {
            self.apply_core_arg(ctx, &mut term, &mut ty, hole, span)?;
        }
        self.unify_at(ctx, span, &ty, target)?;
        Ok(term)
    }

    fn pi_domain(&self, ty: &V, span: Span) -> Result<V, ElabError> {
        match &*self.whnf(ty) {
            Val::Pi(_, _, domain, _) => Ok(domain.clone()),
            _ => Err(ElabError::new(
                span,
                "`rewrite` expected a function type in `Eq.rec`",
            )),
        }
    }

    fn apply_core_arg(
        &mut self,
        ctx: &mut Ctx,
        term: &mut Tm,
        ty: &mut V,
        arg: Tm,
        span: Span,
    ) -> Result<(), ElabError> {
        let forced = self.whnf(ty);
        let Val::Pi(_, _, domain, body) = &*forced else {
            return Err(ElabError::new(
                span,
                "expected a function type while applying a proof rule",
            ));
        };
        let found = self
            .infer_core(&mut ctx.types, &arg)
            .map_err(|why| ElabError::new(span, why))?;
        self.unify_at(ctx, span, &found, domain)?;
        *ty = self.inst(body, self.eval_in(ctx, &arg));
        *term = app(term.clone(), arg);
        Ok(())
    }
}

struct Equality<'a> {
    carrier: &'a V,
    left: &'a V,
    right: &'a V,
}

struct RewriteProof<'a> {
    eq: Equality<'a>,
    proof: Tm,
    rule: &'a RwRule,
}

#[derive(Clone, Copy, Default)]
struct RewriteSearch<'a> {
    reduce: bool,
    // For simplification, skip instances that would reproduce the same node.
    replacement: Option<&'a V>,
}

impl RewriteProof<'_> {
    fn pattern(&self) -> &V {
        if self.rule.reverse {
            self.eq.right
        } else {
            self.eq.left
        }
    }

    fn replacement(&self) -> &V {
        if self.rule.reverse {
            self.eq.left
        } else {
            self.eq.right
        }
    }
}

impl<'a> Equality<'a> {
    fn from_value(value: &'a V) -> Option<Self> {
        match &**value {
            Val::Rigid(Head::Const(name, _), args) if name == "Eq" => match args.as_slice() {
                [carrier, left, right] => Some(Self {
                    carrier,
                    left,
                    right,
                }),
                _ => None,
            },
            _ => None,
        }
    }
}

fn app(function: Tm, arg: Tm) -> Tm {
    Tm::App(Rc::new(function), Rc::new(arg))
}

fn same_head(left: &V, right: &V) -> bool {
    if matches!(
        (&**left, &**right),
        (Val::Sort(_), Val::Sort(_))
            | (Val::Pi(..), Val::Pi(..))
            | (Val::Lam(..), Val::Lam(..))
            | (Val::Lit(_), Val::Lit(_))
    ) {
        return true;
    }
    let (Val::Rigid(left, xs), Val::Rigid(right, ys)) = (&**left, &**right) else {
        return false;
    };
    xs.len() == ys.len()
        && match (left, right) {
            (Head::Var(a), Head::Var(b)) => a == b,
            (Head::Const(a, _), Head::Const(b, _)) => a == b,
            _ => false,
        }
}
