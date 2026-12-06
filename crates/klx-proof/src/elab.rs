//! Surface elaboration: bidirectional checking with implicit arguments,
//! eliminator elaboration for recursors, and declarations sent to the kernel.

use alloc::{
    boxed::Box,
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};

use klx_kernel::{ConstructorDecl, InductiveDecl};

use crate::{
    Checked, ElabError,
    engine::{CtorMeta, Elab, Lv, RecMeta, Sig, Tm, V, Val, show, var},
    syntax::{Binder, Decl, DeclKind, Expr, Icit, LevelExpr, Span},
};

fn tm_uses_var(t: &Tm, target: usize) -> bool {
    match t {
        Tm::Var(i) => *i == target,
        Tm::Sort(_) | Tm::Const(_, _) | Tm::Meta(_) | Tm::Lit(_) => false,
        Tm::Pi(_, _, a, b) | Tm::Lam(_, _, a, b) => {
            tm_uses_var(a, target) || tm_uses_var(b, target + 1)
        }
        Tm::App(f, a) => tm_uses_var(f, target) || tm_uses_var(a, target),
    }
}

fn collect_body_proof_warnings(
    t: &Tm,
    decl_name: &str,
    span: Span,
    out: &mut Vec<crate::ProofWarning>,
) {
    match t {
        Tm::App(f, a) => {
            if let Tm::Lam(name, Icit::Explicit, _, lbody) = f.as_ref() {
                if !name.is_empty() && !name.starts_with('_') && !tm_uses_var(lbody, 0) {
                    out.push(crate::ProofWarning {
                        code: "PW003",
                        span,
                        message: format!(
                            "dead proof step: bound hypothesis `{name}` in `{decl_name}` is never used"
                        ),
                    });
                }
                collect_body_proof_warnings(lbody, decl_name, span, out);
            } else {
                collect_body_proof_warnings(f, decl_name, span, out);
            }
            collect_body_proof_warnings(a, decl_name, span, out);
        }
        Tm::Lam(name, Icit::Explicit, _, lbody) => {
            if !name.is_empty() && !name.starts_with('_') && !tm_uses_var(lbody, 0) {
                out.push(crate::ProofWarning {
                    code: "PW002",
                    span,
                    message: format!(
                        "unused hypothesis `{name}` in proof context of `{decl_name}`"
                    ),
                });
            }
            collect_body_proof_warnings(lbody, decl_name, span, out);
        }
        Tm::Pi(_, _, a, b) | Tm::Lam(_, _, a, b) => {
            collect_body_proof_warnings(a, decl_name, span, out);
            collect_body_proof_warnings(b, decl_name, span, out);
        }
        Tm::Var(_) | Tm::Sort(_) | Tm::Const(_, _) | Tm::Meta(_) | Tm::Lit(_) => {}
    }
}

/// Names, types and values of the variables in scope (by de Bruijn level).
#[derive(Clone)]
pub(crate) struct Ctx {
    pub(crate) names: Vec<String>,
    pub(crate) types: Vec<V>,
    pub(crate) env: Vec<V>,
}

impl Ctx {
    pub(crate) fn new() -> Self {
        Self {
            names: Vec::new(),
            types: Vec::new(),
            env: Vec::new(),
        }
    }

    pub(crate) fn depth(&self) -> usize {
        self.env.len()
    }

    pub(crate) fn bind(&mut self, name: &str, ty: V) {
        let level = self.depth();
        self.names.push(name.into());
        self.types.push(ty);
        self.env.push(var(level));
    }

    pub(crate) fn pop(&mut self) {
        self.names.pop();
        self.types.pop();
        self.env.pop();
    }

    pub(crate) fn lookup(&self, name: &str) -> Option<usize> {
        self.names.iter().rposition(|n| n == name)
    }
}

pub(crate) type Telescope = Vec<(String, Icit, Tm)>;

fn pis(binders: &Telescope, body: Tm) -> Tm {
    binders.iter().rev().fold(body, |body, (n, icit, ty)| {
        Tm::Pi(n.clone(), *icit, Rc::new(ty.clone()), Rc::new(body))
    })
}

pub(crate) fn lams(binders: &Telescope, body: Tm) -> Tm {
    binders.iter().rev().fold(body, |body, (n, icit, ty)| {
        Tm::Lam(n.clone(), *icit, Rc::new(ty.clone()), Rc::new(body))
    })
}

/// Shifts de Bruijn indices `≥ cutoff` by `amount`.
pub(crate) fn lift(t: &Tm, amount: usize, cutoff: usize) -> Tm {
    match t {
        Tm::Var(i) if *i >= cutoff => Tm::Var(i + amount),
        Tm::Var(_) | Tm::Sort(_) | Tm::Const(..) | Tm::Meta(_) | Tm::Lit(_) => t.clone(),
        Tm::Pi(n, icit, a, b) => Tm::Pi(
            n.clone(),
            *icit,
            Rc::new(lift(a, amount, cutoff)),
            Rc::new(lift(b, amount, cutoff + 1)),
        ),
        Tm::Lam(n, icit, a, b) => Tm::Lam(
            n.clone(),
            *icit,
            Rc::new(lift(a, amount, cutoff)),
            Rc::new(lift(b, amount, cutoff + 1)),
        ),
        Tm::App(f, a) => Tm::App(
            Rc::new(lift(f, amount, cutoff)),
            Rc::new(lift(a, amount, cutoff)),
        ),
    }
}

/// `t[0 := value]`: replaces the innermost bound variable of `t` with
/// `value` (a term in the enclosing context) and lowers the others.
pub(crate) fn subst_top(t: &Tm, value: &Tm) -> Tm {
    fn go(t: &Tm, value: &Tm, k: usize) -> Tm {
        match t {
            Tm::Var(i) if *i == k => lift(value, k, 0),
            Tm::Var(i) if *i > k => Tm::Var(i - 1),
            Tm::Var(_) | Tm::Sort(_) | Tm::Const(..) | Tm::Meta(_) | Tm::Lit(_) => t.clone(),
            Tm::Pi(n, icit, a, b) => Tm::Pi(
                n.clone(),
                *icit,
                Rc::new(go(a, value, k)),
                Rc::new(go(b, value, k + 1)),
            ),
            Tm::Lam(n, icit, a, b) => Tm::Lam(
                n.clone(),
                *icit,
                Rc::new(go(a, value, k)),
                Rc::new(go(b, value, k + 1)),
            ),
            Tm::App(f, a) => Tm::App(Rc::new(go(f, value, k)), Rc::new(go(a, value, k))),
        }
    }
    go(t, value, 0)
}

impl Elab {
    pub(crate) fn show_value(&self, ctx: &Ctx, v: &V) -> String {
        show(&ctx.names, &self.quote(ctx.depth(), v))
    }

    pub(crate) fn unify_at(
        &mut self,
        ctx: &Ctx,
        span: Span,
        found: &V,
        expected: &V,
    ) -> Result<(), ElabError> {
        self.unify(ctx.depth(), found, expected)
            .map_err(|why| self.type_mismatch(ctx, span, found, expected, &why))
    }

    pub(crate) fn type_mismatch(
        &self,
        ctx: &Ctx,
        span: Span,
        found: &V,
        expected: &V,
        why: &str,
    ) -> ElabError {
        ElabError::new(
            span,
            format!(
                "type mismatch\n  expected: {}\n  found:    {}\n  ({why})",
                self.show_value(ctx, expected),
                self.show_value(ctx, found)
            ),
        )
    }

    fn level_expr(&self, l: &LevelExpr) -> Result<Lv, ElabError> {
        Ok(match l {
            LevelExpr::Num(n) => (0..*n).fold(Lv::Zero, |l, _| l.succ()),
            LevelExpr::Param(name, span) => {
                match self.universe_names.iter().position(|u| u == name) {
                    Some(i) => Lv::Param(i),
                    None => {
                        return Err(ElabError::new(
                            *span,
                            format!("unknown universe `{name}` (declare it with `levels({name})`)"),
                        ));
                    }
                }
            }
            LevelExpr::Succ(base, n) => (0..*n).fold(self.level_expr(base)?, |l, _| l.succ()),
            LevelExpr::Max(a, b) => {
                Lv::Max(Rc::new(self.level_expr(a)?), Rc::new(self.level_expr(b)?))
            }
            LevelExpr::IMax(a, b) => {
                Lv::IMax(Rc::new(self.level_expr(a)?), Rc::new(self.level_expr(b)?))
            }
        })
    }

    pub(crate) fn eval_in(&self, ctx: &Ctx, t: &Tm) -> V {
        self.eval(&ctx.env, &None, t)
    }

    // --- Checking and inference -------------------------------------------------------

    /// The type of an already elaborated term (an application of variables,
    /// constants and metavariables), for `Expr::Term`.
    pub(crate) fn infer_term(&self, ctx: &Ctx, term: &Tm) -> Option<V> {
        match term {
            Tm::Var(i) => ctx.types.get(ctx.depth().checked_sub(1 + i)?).cloned(),
            Tm::Const(name, levels) => {
                let sig = self.sigs.get(name)?;
                Some(self.eval(&[], &Some(levels.clone().into()), &sig.ty))
            }
            Tm::Meta(m) => Some(self.metas.get(*m)?.ty.clone()),
            Tm::App(f, a) => {
                let fty = self.infer_term(ctx, f)?;
                match &*self.whnf(&fty) {
                    Val::Pi(_, _, _, clo) => Some(self.inst(clo, self.eval_in(ctx, a))),
                    _ => None,
                }
            }
            Tm::Lit(_) => Some(Rc::new(Val::Rigid(
                crate::engine::Head::Const("Nat".into(), Vec::new()),
                Vec::new(),
            ))),
            Tm::Sort(_) | Tm::Pi(..) | Tm::Lam(..) => None,
        }
    }

    /// A numeral as the expression it stands for: the notation classes when
    /// they are declared, the unary `Nat` otherwise.
    fn numeral_expr(&self, n: u128, span: Span) -> Result<Expr, ElabError> {
        let class = match n {
            0 => "Zero",
            1 => "One",
            _ => "OfNat",
        };
        if self.classes.contains(class) {
            return Ok(crate::syntax::numeral(n, span));
        }
        if self.sigs.contains_key("Nat.succ") && self.sigs.contains_key("Nat.zero") {
            return Ok(crate::syntax::unary(n, span));
        }
        Err(ElabError::new(
            span,
            "numerals need `Nat` (import `std:nat`) or the notation classes of `std:classes`",
        ))
    }

    pub fn check(&mut self, ctx: &mut Ctx, e: &Expr, expected: &V) -> Result<Tm, ElabError> {
        if let Expr::Num(n, span) = e {
            let e = self.numeral_expr(*n, *span)?;
            return self.check(ctx, &e, expected);
        }
        if let Expr::By(tactics, span) = e {
            return self.elab_tactics(ctx, expected, tactics, *span);
        }
        if let Expr::Let(binding, _) = e {
            return self.elab_let(ctx, binding, Some(expected)).map(|(t, _)| t);
        }
        if let Expr::Match(scrutinees, arms, span) = e {
            let compiled = self.compile_match(ctx, scrutinees, arms, *span)?;
            return self.check(ctx, &compiled, expected);
        }
        let forced = self.whnf(expected);
        match (e, &*forced) {
            (Expr::Lam(binders, body, span), Val::Pi(pi_name, icit, domain, clo)) => {
                let binder = &binders[0];
                if binder.icit == Icit::Explicit && icit.inferred() {
                    return self.implicit_lambda(ctx, e, pi_name, domain, clo_inst(self, clo, ctx));
                }
                if let Some(ty) = &binder.ty {
                    let (ty_tm, _) = self.check_type(ctx, ty)?;
                    let ty_v = self.eval_in(ctx, &ty_tm);
                    self.unify_at(ctx, ty.span(), &ty_v, domain)?;
                }
                let domain_tm = self.quote(ctx.depth(), domain);
                let body_ty = self.inst(clo, var(ctx.depth()));
                let rest = if binders.len() > 1 {
                    Expr::Lam(binders[1..].to_vec(), body.clone(), *span)
                } else {
                    (**body).clone()
                };
                ctx.bind(&binder.name, domain.clone());
                let body_tm = self.check(ctx, &rest, &body_ty);
                ctx.pop();
                Ok(Tm::Lam(
                    binder.name.clone(),
                    *icit,
                    Rc::new(domain_tm),
                    Rc::new(body_tm?),
                ))
            }
            (_, Val::Pi(pi_name, icit, domain, clo))
                if icit.inferred() && !matches!(e, Expr::Hole(_)) =>
            {
                let body_ty = clo_inst(self, clo, ctx);
                self.implicit_lambda(ctx, e, pi_name, domain, body_ty)
            }
            (Expr::Hole(_), _) => Ok(self.fresh_meta(&ctx.names, &ctx.types, expected)),
            (Expr::App(head, args, span), _) => self
                .elab_app(ctx, head, args, *span, Some(expected))
                .map(|(t, _)| t),
            (Expr::Eq(a, b, span), _) => {
                let head = Expr::Var("Eq".into(), *span);
                let args = [(**a).clone(), (**b).clone()];
                self.elab_app(ctx, &head, &args, *span, Some(expected))
                    .map(|(t, _)| t)
            }
            _ => {
                let (t, ty) = self.infer(ctx, e)?;
                let (t, ty) = self.insert_implicits(ctx, t, ty, e.span());
                self.unify_at(ctx, e.span(), &ty, expected)?;
                self.resolve_instances(false)?;
                Ok(t)
            }
        }
    }

    /// `let x: T => v; body` and `have x: T => v; body`.
    ///
    /// For `let`, the body is elaborated with `x` unfolding to `v` (ζ), and
    /// the result is `body[x := v]`, so the kernel sees the value wherever
    /// the body relied on it. For `have`, the body sees only `x : T`, and the
    /// result is `(fn(x: T) => body)(v)`.
    fn elab_let(
        &mut self,
        ctx: &mut Ctx,
        binding: &crate::syntax::LetBinding,
        expected: Option<&V>,
    ) -> Result<(Tm, V), ElabError> {
        let (ty_tm, value_tm) = match &binding.ty {
            Some(ty) => {
                let (ty_tm, _) = self.check_type(ctx, ty)?;
                let ty_v = self.eval_in(ctx, &ty_tm);
                let value = self.check(ctx, &binding.value, &ty_v)?;
                (ty_tm, value)
            }
            None => {
                let (value, ty) = self.infer(ctx, &binding.value)?;
                let (value, ty) = self.insert_implicits(ctx, value, ty, binding.value.span());
                self.resolve_instances(false)?;
                (self.quote(ctx.depth(), &ty), value)
            }
        };
        let ty_v = self.eval_in(ctx, &ty_tm);
        let value_v = self.eval_in(ctx, &value_tm);
        let level = ctx.depth();
        ctx.bind(&binding.name, ty_v);
        if !binding.opaque {
            self.local_values.insert(level, value_v.clone());
        }
        let body = match expected {
            Some(expected) => self.check(ctx, &binding.body, expected).map(|t| (t, None)),
            None => self
                .infer(ctx, &binding.body)
                .map(|(t, ty)| (t, Some(self.quote(level + 1, &ty)))),
        };
        // Instances found inside the body may need the value of `x`.
        let body = body.and_then(|b| self.resolve_instances(false).map(|()| b));
        self.local_values.remove(&level);
        ctx.pop();
        let (body_tm, body_ty) = body?;
        let ty = match (expected, body_ty) {
            (Some(expected), _) => expected.clone(),
            (None, Some(body_ty)) => {
                let mut env = ctx.env.clone();
                env.push(value_v);
                self.eval(&env, &None, &body_ty)
            }
            (None, None) => unreachable!("inferred bodies have a type"),
        };
        let term = if binding.opaque {
            Tm::App(
                Rc::new(Tm::Lam(
                    binding.name.clone(),
                    Icit::Explicit,
                    Rc::new(ty_tm),
                    Rc::new(body_tm),
                )),
                Rc::new(value_tm),
            )
        } else {
            subst_top(&body_tm, &value_tm)
        };
        Ok((term, ty))
    }

    /// `e` against `{x : A} → B`: bind `x` implicitly and check `e : B`.
    fn implicit_lambda(
        &mut self,
        ctx: &mut Ctx,
        e: &Expr,
        name: &str,
        domain: &V,
        body_ty: V,
    ) -> Result<Tm, ElabError> {
        let domain_tm = self.quote(ctx.depth(), domain);
        ctx.bind(name, domain.clone());
        let body = self.check(ctx, e, &body_ty);
        ctx.pop();
        Ok(Tm::Lam(
            name.into(),
            Icit::Implicit,
            Rc::new(domain_tm),
            Rc::new(body?),
        ))
    }

    pub(crate) fn insert_implicits(
        &mut self,
        ctx: &Ctx,
        mut t: Tm,
        mut ty: V,
        span: Span,
    ) -> (Tm, V) {
        loop {
            let forced = self.whnf(&ty);
            let Val::Pi(_, icit, domain, clo) = &*forced else {
                return (t, ty);
            };
            let meta = match icit {
                Icit::Explicit => return (t, ty),
                Icit::Implicit => self.fresh_meta(&ctx.names, &ctx.types, domain),
                Icit::Instance => self.instance_meta(ctx, domain, span),
            };
            let value = self.eval_in(ctx, &meta);
            t = Tm::App(Rc::new(t), Rc::new(meta));
            ty = self.inst(clo, value);
        }
    }

    pub fn check_type(&mut self, ctx: &mut Ctx, e: &Expr) -> Result<(Tm, Lv), ElabError> {
        let (t, ty) = self.infer(ctx, e)?;
        let level = self.sort_level(&ty).map_err(|_| {
            ElabError::new(
                e.span(),
                format!(
                    "expected a type, found a term of type {}",
                    self.show_value(ctx, &ty)
                ),
            )
        })?;
        Ok((t, level))
    }

    pub fn infer(&mut self, ctx: &mut Ctx, e: &Expr) -> Result<(Tm, V), ElabError> {
        match e {
            Expr::Num(n, span) => {
                let e = self.numeral_expr(*n, *span)?;
                self.infer(ctx, &e)
            }
            Expr::NatLit(n, span) => {
                if self.kernel.nat_literals_available() {
                    let nat = Rc::new(Val::Rigid(
                        crate::engine::Head::Const("Nat".into(), Vec::new()),
                        Vec::new(),
                    ));
                    return Ok((Tm::Lit(*n), nat));
                }
                let e = crate::syntax::successors(*n, *span);
                self.infer(ctx, &e)
            }
            Expr::Term(index, span) => {
                let term = self.quoted_terms[*index].clone();
                let ty = self.infer_term(ctx, &term).ok_or_else(|| {
                    ElabError::new(*span, "internal error: cannot type a quoted term")
                })?;
                Ok((term, ty))
            }
            Expr::Var(name, span) | Expr::Explicit(name, span) => self.infer_name(ctx, name, *span),
            Expr::Sort(l, _) => {
                let level = self.level_expr(l)?;
                Ok((Tm::Sort(level.clone()), Rc::new(Val::Sort(level.succ()))))
            }
            Expr::Hole(_) => {
                let level = self.fresh_level();
                let sort = Rc::new(Val::Sort(level));
                let ty_tm = self.fresh_meta(&ctx.names, &ctx.types, &sort);
                let ty = self.eval_in(ctx, &ty_tm);
                Ok((self.fresh_meta(&ctx.names, &ctx.types, &ty), ty))
            }
            Expr::By(_, span) => Err(ElabError::new(
                *span,
                "a proof block needs an expected type",
            )),
            Expr::Let(binding, _) => self.elab_let(ctx, binding, None),
            Expr::Match(..) => {
                // The cases decide the type: check against a fresh type.
                let level = self.fresh_level();
                let sort = Rc::new(Val::Sort(level));
                let ty_tm = self.fresh_meta(&ctx.names, &ctx.types, &sort);
                let ty = self.eval_in(ctx, &ty_tm);
                let t = self.check(ctx, e, &ty)?;
                Ok((t, ty))
            }
            Expr::App(head, args, span) => self.elab_app(ctx, head, args, *span, None),
            Expr::Eq(a, b, span) => {
                let head = Expr::Var("Eq".into(), *span);
                self.elab_app(ctx, &head, &[(**a).clone(), (**b).clone()], *span, None)
            }
            Expr::Ascribe(inner, ty, _) => {
                let (ty_tm, _) = self.check_type(ctx, ty)?;
                let ty_v = self.eval_in(ctx, &ty_tm);
                let t = self.check(ctx, inner, &ty_v)?;
                Ok((t, ty_v))
            }
            Expr::Pi(binders, body, _) => {
                let mut telescope = Vec::new();
                let mut levels = Vec::new();
                let mut result = Ok(());
                for b in binders {
                    match self.binder_type(ctx, b) {
                        Ok((ty_tm, level)) => {
                            let v = self.eval_in(ctx, &ty_tm);
                            ctx.bind(&b.name, v);
                            telescope.push((b.name.clone(), b.icit, ty_tm));
                            levels.push(level);
                        }
                        Err(e) => {
                            result = Err(e);
                            break;
                        }
                    }
                }
                let body = result.and_then(|()| self.check_type(ctx, body));
                for _ in &telescope {
                    ctx.pop();
                }
                let (body_tm, body_level) = body?;
                let level = levels
                    .into_iter()
                    .rev()
                    .fold(body_level, |acc, l| Lv::IMax(Rc::new(l), Rc::new(acc)));
                Ok((pis(&telescope, body_tm), Rc::new(Val::Sort(level))))
            }
            Expr::Lam(binders, body, _) => {
                let mut telescope = Vec::new();
                let mut result = Ok(());
                for b in binders {
                    match self.binder_type(ctx, b) {
                        Ok((ty_tm, _)) => {
                            let v = self.eval_in(ctx, &ty_tm);
                            ctx.bind(&b.name, v);
                            telescope.push((b.name.clone(), b.icit, ty_tm));
                        }
                        Err(e) => {
                            result = Err(e);
                            break;
                        }
                    }
                }
                let body = result.and_then(|()| self.infer(ctx, body));
                let body = body.map(|(t, ty)| (t, self.quote(ctx.depth(), &ty)));
                for _ in &telescope {
                    ctx.pop();
                }
                let (body_tm, body_ty) = body?;
                let ty = self.eval_in(ctx, &pis(&telescope, body_ty));
                Ok((lams(&telescope, body_tm), ty))
            }
        }
    }

    /// A binder's annotation, or a fresh type metavariable when it has none.
    fn binder_type(&mut self, ctx: &mut Ctx, b: &Binder) -> Result<(Tm, Lv), ElabError> {
        match &b.ty {
            Some(ty) => self.check_type(ctx, ty),
            None => {
                let level = self.fresh_level();
                let sort = Rc::new(Val::Sort(level.clone()));
                Ok((self.fresh_meta(&ctx.names, &ctx.types, &sort), level))
            }
        }
    }

    pub(crate) fn infer_name(
        &mut self,
        ctx: &Ctx,
        name: &str,
        span: Span,
    ) -> Result<(Tm, V), ElabError> {
        if let Some(level) = ctx.lookup(name) {
            return Ok((Tm::Var(ctx.depth() - 1 - level), ctx.types[level].clone()));
        }
        if let Some(origin) = self.private_decls.get(name) {
            return Err(ElabError::new(
                span,
                format!(
                    "declaration `{name}` is private to `{origin}`; mark it with `pub` to export it"
                ),
            ));
        }
        let Some(sig) = self.sigs.get(name) else {
            return Err(ElabError::new(span, format!("unknown identifier `{name}`")));
        };
        let (count, ty) = (sig.universe_params, sig.ty.clone());
        let levels: Vec<Lv> = (0..count).map(|_| self.fresh_level()).collect();
        let value = self.eval(&[], &Some(levels.clone().into()), &ty);
        Ok((Tm::Const(name.into(), levels), value))
    }

    fn elab_app(
        &mut self,
        ctx: &mut Ctx,
        head: &Expr,
        args: &[Expr],
        span: Span,
        expected: Option<&V>,
    ) -> Result<(Tm, V), ElabError> {
        let result = self.elab_app_args(ctx, head, args, span, expected)?;
        self.resolve_instances(false)?;
        Ok(result)
    }

    fn elab_app_args(
        &mut self,
        ctx: &mut Ctx,
        head: &Expr,
        args: &[Expr],
        span: Span,
        expected: Option<&V>,
    ) -> Result<(Tm, V), ElabError> {
        if let (Expr::Var(name, _), Some(expected)) = (head, expected)
            && ctx.lookup(name).is_none()
            && self.sigs.get(name).is_some_and(|s| s.recursor.is_some())
        {
            let m = self.sigs[name].recursor.as_ref().unwrap().num_minors;
            if args.len() != m + 1 {
                return Err(ElabError::new(
                    span,
                    format!(
                        "`{name}` takes {m} case(s) and the value to eliminate ({} given)",
                        args.len()
                    ),
                ));
            }
            let t =
                self.elab_eliminator(ctx, name, &args[m], span, expected, |this, ctx, minors| {
                    for ((meta, ty), arg) in minors.iter().zip(args) {
                        let t = this.check(ctx, arg, ty)?;
                        let (mv, tv) = (this.eval_in(ctx, meta), this.eval_in(ctx, &t));
                        this.unify_at(ctx, arg.span(), &tv, &mv)?;
                    }
                    Ok(())
                })?;
            return Ok((t, expected.clone()));
        }
        let explicit = matches!(head, Expr::Explicit(..));
        let (mut f, mut fty) = self.infer(ctx, head)?;
        if let Some(expected) = expected
            && !explicit
            && let Some(result) = self.elab_args_after_expected(ctx, &f, &fty, args, expected)
        {
            return result;
        }
        for arg in args {
            loop {
                let forced = self.whnf(&fty);
                match &*forced {
                    Val::Pi(_, icit, domain, clo) if icit.inferred() && !explicit => {
                        let meta = if *icit == Icit::Instance {
                            self.instance_meta(ctx, domain, span)
                        } else {
                            self.fresh_meta(&ctx.names, &ctx.types, domain)
                        };
                        let value = self.eval_in(ctx, &meta);
                        f = Tm::App(Rc::new(f), Rc::new(meta));
                        fty = self.inst(clo, value);
                    }
                    Val::Pi(_, _, domain, clo) => {
                        let t = self.check(ctx, arg, domain)?;
                        let value = self.eval_in(ctx, &t);
                        f = Tm::App(Rc::new(f), Rc::new(t));
                        fty = self.inst(clo, value);
                        break;
                    }
                    _ => {
                        return Err(ElabError::new(
                            arg.span(),
                            format!(
                                "too many arguments: `{}` has type {}, which is not a function type",
                                show(&ctx.names, &f),
                                self.show_value(ctx, &fty)
                            ),
                        ));
                    }
                }
            }
        }
        let keeps_implicits = expected
            .is_some_and(|e| matches!(&*self.whnf(e), Val::Pi(_, icit, ..) if icit.inferred()));
        let (f, fty) = if keeps_implicits {
            (f, fty)
        } else {
            self.insert_implicits(ctx, f, fty, span)
        };
        if let Some(expected) = expected {
            self.unify_at(ctx, span, &fty, expected)?;
            return Ok((f, expected.clone()));
        }
        Ok((f, fty))
    }

    /// Propagates the expected type before the arguments are elaborated, as
    /// Lean's `elabAppArgs` does: every explicit argument first becomes a
    /// placeholder metavariable, the result type is unified with `expected`,
    /// and only then is each argument checked against its (now more precise)
    /// domain. This solves implicit parameters such as `P` and `Q` in
    /// `Iff.intro(fn(h) => …, …)` before the lambdas are checked.
    ///
    /// Returns `None`, with nothing assigned, when the result type does not
    /// unify with `expected` or is an applied metavariable (a motive), so the
    /// caller falls back to elaborating the arguments first.
    fn elab_args_after_expected(
        &mut self,
        ctx: &mut Ctx,
        f: &Tm,
        fty: &V,
        args: &[Expr],
        expected: &V,
    ) -> Option<Result<(Tm, V), ElabError>> {
        let keeps_implicits =
            matches!(&*self.whnf(expected), Val::Pi(_, icit, ..) if icit.inferred());
        let depth = ctx.depth();
        let outer = ctx.clone();
        let span = args.first().map_or(Span::default(), |a| a.span());
        let names = ctx.names.clone();
        let types = ctx.types.clone();
        let env = ctx.env.clone();
        let spine = self
            .attempt(|this| {
                let (mut f, mut fty) = (f.clone(), fty.clone());
                let mut pending = Vec::new();
                for _ in args {
                    loop {
                        let forced = this.whnf(&fty);
                        match &*forced {
                            Val::Pi(_, icit, domain, clo) if icit.inferred() => {
                                let meta = if *icit == Icit::Instance {
                                    this.instance_meta(&outer, domain, span)
                                } else {
                                    this.fresh_meta(&names, &types, domain)
                                };
                                let value = this.eval(&env, &None, &meta);
                                f = Tm::App(Rc::new(f), Rc::new(meta));
                                fty = this.inst(clo, value);
                            }
                            Val::Pi(_, _, domain, clo) => {
                                let meta = this.fresh_meta(&names, &types, domain);
                                let value = this.eval(&env, &None, &meta);
                                pending.push((domain.clone(), value.clone()));
                                f = Tm::App(Rc::new(f), Rc::new(meta));
                                fty = this.inst(clo, value);
                                break;
                            }
                            _ => return Err(()),
                        }
                    }
                }
                if !keeps_implicits {
                    loop {
                        let forced = this.whnf(&fty);
                        let Val::Pi(_, icit, domain, clo) = &*forced else {
                            break;
                        };
                        let meta = match icit {
                            Icit::Explicit => break,
                            Icit::Implicit => this.fresh_meta(&names, &types, domain),
                            Icit::Instance => this.instance_meta(&outer, domain, span),
                        };
                        let value = this.eval(&env, &None, &meta);
                        f = Tm::App(Rc::new(f), Rc::new(meta));
                        fty = this.inst(clo, value);
                    }
                }
                // A metavariable applied to more than the context is a motive
                // (`P(b)` in `Eq.subst`): leave it to the arguments to decide.
                if let Val::Flex(_, spine) = &*this.whnf(&fty)
                    && spine.len() > depth
                {
                    return Err(());
                }
                this.unify(depth, &fty, expected).map_err(|_| ())?;
                Ok((f, pending))
            })
            .ok()?;
        let (f, pending) = spine;
        for (arg, (domain, placeholder)) in args.iter().zip(pending) {
            let checked = self.check(ctx, arg, &domain).and_then(|t| {
                let value = self.eval_in(ctx, &t);
                self.unify_at(ctx, arg.span(), &value, &placeholder)
            });
            if let Err(e) = checked {
                return Some(Err(e));
            }
        }
        Some(Ok((f, expected.clone())))
    }

    /// `I.rec cases… major` against an expected type: the motive is the
    /// expected type abstracted over the indices and the major premise (as
    /// Lean's `elabAsElim`), so it never has to be written.
    pub(crate) fn elab_eliminator(
        &mut self,
        ctx: &mut Ctx,
        name: &str,
        major: &Expr,
        span: Span,
        expected: &V,
        check_minors: impl FnOnce(&mut Self, &mut Ctx, &[(Tm, V)]) -> Result<(), ElabError>,
    ) -> Result<Tm, ElabError> {
        let sig = &self.sigs[name];
        let rec = sig.recursor.as_ref().unwrap();
        let (p, nm, om, k, m) = (
            rec.num_params,
            rec.num_motives,
            rec.owner_motive,
            rec.num_indices,
            rec.num_minors,
        );
        let (count, rec_ty) = (sig.universe_params, sig.ty.clone());
        let levels: Vec<Lv> = (0..count).map(|_| self.fresh_level()).collect();
        let mut f = Tm::Const(name.into(), levels.clone());
        let mut fty = self.eval(&[], &Some(levels.into()), &rec_ty);

        let next = |this: &mut Self, f: &mut Tm, fty: &mut V| -> (Tm, V) {
            let forced = this.force(fty);
            let Val::Pi(_, _, domain, clo) = &*forced else {
                unreachable!("recursor type is a telescope")
            };
            let meta = this.fresh_meta(&ctx.names, &ctx.types, domain);
            let value = this.eval_in(ctx, &meta);
            *f = Tm::App(Rc::new(f.clone()), Rc::new(meta.clone()));
            *fty = this.inst(clo, value);
            (meta, domain.clone())
        };
        for _ in 0..p {
            next(self, &mut f, &mut fty);
        }
        let motives: Vec<(Tm, V)> = (0..nm).map(|_| next(self, &mut f, &mut fty)).collect();
        let (motive, motive_ty) = motives[om].clone();
        let minors: Vec<(Tm, V)> = (0..m).map(|_| next(self, &mut f, &mut fty)).collect();
        let indices: Vec<Tm> = (0..k).map(|_| next(self, &mut f, &mut fty).0).collect();

        // The major premise first: it determines the parameters and indices.
        let forced = self.whnf(&fty);
        let Val::Pi(_, _, major_ty, clo) = &*forced else {
            unreachable!("recursor type is a telescope")
        };
        let (major_ty, clo) = (major_ty.clone(), clo.clone());
        let major = self.check(ctx, major, &major_ty)?;
        let major_v = self.eval_in(ctx, &major);
        f = Tm::App(Rc::new(f), Rc::new(major));
        fty = self.inst(&clo, major_v.clone());

        // motive := λ indices x, expected[indices := …, x := major]
        let depth = ctx.depth();
        let mut body = lift(&self.quote(depth, expected), k + 1, 0);
        let major_q = lift(&self.quote(depth, &major_v), k + 1, 0);
        body = self.abstract_tm(&body, &major_q, 0, 0);
        for (j, index) in indices.iter().enumerate() {
            let value = self.eval_in(ctx, index);
            let index_q = lift(&self.quote(depth, &value), k + 1, 0);
            body = self.abstract_tm(&body, &index_q, k - j, 0);
        }
        let mut domains = Vec::new();
        let mut telescope = self.quote(depth, &motive_ty);
        for _ in 0..=k {
            match telescope {
                Tm::Pi(n, _, a, b) => {
                    domains.push((n, Icit::Explicit, (*a).clone()));
                    telescope = (*b).clone();
                }
                _ => unreachable!("motive type is a telescope"),
            }
        }
        let motive_tm = lams(&domains, body);
        let motive_v = self.eval_in(ctx, &motive_tm);
        let motive_meta = self.eval_in(ctx, &motive);
        self.unify(depth, &motive_meta, &motive_v).map_err(|why| {
            ElabError::new(
                span,
                format!(
                    "cannot eliminate into {} with `{name}`: {why}",
                    self.show_value(ctx, expected)
                ),
            )
        })?;

        check_minors(self, ctx, &minors)?;
        self.unify_at(ctx, span, &fty, expected)?;
        Ok(f)
    }

    /// Replaces occurrences of `pattern` (at binder offset 0) with `Var(index)`.
    fn abstract_tm(&self, t: &Tm, pattern: &Tm, index: usize, offset: usize) -> Tm {
        if self.alpha_eq(t, &lift(pattern, offset, 0)) {
            return Tm::Var(index + offset);
        }
        match t {
            Tm::Pi(n, icit, a, b) => Tm::Pi(
                n.clone(),
                *icit,
                Rc::new(self.abstract_tm(a, pattern, index, offset)),
                Rc::new(self.abstract_tm(b, pattern, index, offset + 1)),
            ),
            Tm::Lam(n, icit, a, b) => Tm::Lam(
                n.clone(),
                *icit,
                Rc::new(self.abstract_tm(a, pattern, index, offset)),
                Rc::new(self.abstract_tm(b, pattern, index, offset + 1)),
            ),
            Tm::App(f, a) => Tm::App(
                Rc::new(self.abstract_tm(f, pattern, index, offset)),
                Rc::new(self.abstract_tm(a, pattern, index, offset)),
            ),
            _ => t.clone(),
        }
    }

    pub(crate) fn alpha_eq(&self, a: &Tm, b: &Tm) -> bool {
        match (a, b) {
            (Tm::Var(x), Tm::Var(y)) => x == y,
            (Tm::Meta(x), Tm::Meta(y)) => x == y,
            (Tm::Sort(x), Tm::Sort(y)) => self.zonk_level(x) == self.zonk_level(y),
            (Tm::Const(n, ls), Tm::Const(m, ks)) => {
                n == m
                    && ls.len() == ks.len()
                    && ls
                        .iter()
                        .zip(ks)
                        .all(|(x, y)| self.zonk_level(x) == self.zonk_level(y))
            }
            (Tm::Pi(_, _, a1, b1), Tm::Pi(_, _, a2, b2))
            | (Tm::Lam(_, _, a1, b1), Tm::Lam(_, _, a2, b2)) => {
                self.alpha_eq(a1, a2) && self.alpha_eq(b1, b2)
            }
            (Tm::App(f1, x1), Tm::App(f2, x2)) => self.alpha_eq(f1, f2) && self.alpha_eq(x1, x2),
            _ => false,
        }
    }

    // --- Declarations ----------------------------------------------------------------

    fn binders(&mut self, ctx: &mut Ctx, binders: &[Binder]) -> Result<Telescope, ElabError> {
        let mut out = Vec::new();
        for b in binders {
            let (ty, _) = self.binder_type(ctx, b)?;
            let value = self.eval_in(ctx, &ty);
            ctx.bind(&b.name, value);
            out.push((b.name.clone(), b.icit, ty));
        }
        Ok(out)
    }

    fn zonked(&self, t: &Tm, span: Span, what: &str) -> Result<Tm, ElabError> {
        self.zonk(0, t).map_err(|why| {
            let message = if why == "universe" {
                format!("could not infer a universe level in {what}")
            } else {
                format!("could not infer an implicit argument or `_` in {what}")
            };
            ElabError::new(span, message)
        })
    }

    pub fn declare(&mut self, d: &Decl) -> Result<Checked, ElabError> {
        self.universe_names = d.universe_params.clone();
        self.metas.clear();
        self.level_metas.clear();
        self.pending_instances.clear();
        self.pending_derives.clear();
        self.local_values.clear();
        if self.sigs.contains_key(&d.name) {
            return Err(ElabError::new(
                d.span,
                format!("`{}` is already declared", d.name),
            ));
        }
        if d.kind == DeclKind::Inductive {
            let mut checked = self.declare_inductive(d)?;
            if let Some(structure) = &d.structure {
                if structure.class {
                    self.classes.insert(d.name.clone());
                }
                let projections = self.declare_projections(d, structure)?;
                checked.declared.extend(projections);
            }
            return Ok(checked);
        }
        if d.kind == DeclKind::Primitive {
            return self.declare_primitive(d);
        }

        let warn_start = self.warnings.len();
        let mut ctx = Ctx::new();
        let telescope = self.binders(&mut ctx, &d.binders)?;
        let (ret, _) = self.check_type(&mut ctx, &d.ty)?;
        // The statement is complete before the body: numerals default to Nat here.
        self.resolve_instances(true)?;
        let compiled = if d.equations.is_empty() {
            None
        } else {
            Some(self.compile_equations(&ctx, d, &ret)?)
        };
        let body = match compiled.as_ref().or(d.body.as_ref()) {
            Some(body) => {
                let ret_v = self.eval_in(&ctx, &ret);
                Some((self.check(&mut ctx, body, &ret_v)?, body.span()))
            }
            None => None,
        };
        self.resolve_instances(true)?;
        let ty = self.zonked(&pis(&telescope, ret), d.ty.span(), "the statement")?;
        let body = match body {
            Some((b, span)) => Some(self.zonked(&lams(&telescope, b), span, "the proof")?),
            None => None,
        };

        let universe_params = d.universe_params.len();
        let ty_k = self.kernel_term(&ty);
        let body_k = body.as_ref().map(|b| self.kernel_term(b));
        let result = match (d.kind, body_k) {
            (DeclKind::Def, Some(b)) => {
                self.kernel
                    .define(d.name.as_str(), universe_params, ty_k, b)
            }
            (DeclKind::Theorem, Some(b)) => {
                self.kernel
                    .declare_theorem(d.name.as_str(), universe_params, ty_k, b)
            }
            _ => self
                .kernel
                .declare_axiom(d.name.as_str(), universe_params, ty_k),
        };
        result.map_err(|e| ElabError::new(d.span, format!("kernel rejected `{}`: {e}", d.name)))?;

        self.sigs.insert(
            d.name.clone(),
            Sig {
                universe_params,
                height: self.sigs.len(),
                ty: Rc::new(ty),
                body: if d.kind == DeclKind::Def {
                    body.clone().map(Rc::new)
                } else {
                    None
                },
                recursor: None,
                constructor: None,
            },
        );
        if d.attributes.iter().any(|a| a == "accelerate") {
            if d.kind != DeclKind::Def {
                return Err(ElabError::new(
                    d.span,
                    "`@[accelerate]` marks definitions (`define`) of operations on `Nat`",
                ));
            }
            let op = self
                .kernel
                .register_nat_op(&d.name)
                .map_err(|e| ElabError::new(d.span, format!("{e}")))?;
            self.nat_ops.insert(d.name.clone(), op);
        }
        if d.attributes.iter().any(|a| a == "simp") {
            if d.kind != DeclKind::Theorem && d.kind != DeclKind::Axiom {
                return Err(ElabError::new(
                    d.span,
                    "`@[simp]` marks theorems (`claim` or `assume`) that state an equation",
                ));
            }
            self.simp_lemmas.push(d.name.clone());
        }
        if d.instance {
            let ty = self.sigs[&d.name].ty.clone();
            let head = instance_head(&ty);
            if !head.as_ref().is_some_and(|h| self.classes.contains(h)) {
                self.sigs.remove(&d.name);
                return Err(ElabError::new(
                    d.ty.span(),
                    "an instance must have a class type, such as `Add(Nat)`; declare the class with `class`",
                ));
            }
            self.instances.push(d.name.clone());
        }
        if d.kind == DeclKind::Theorem {
            let axioms = self
                .kernel
                .axioms_of(&d.name)
                .map(|set| set.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            if !axioms.is_empty() {
                self.warnings.push(crate::ProofWarning {
                    code: "PW001",
                    span: d.span,
                    message: format!(
                        "claim `{}` depends on axiom(s): {}",
                        d.name,
                        axioms.join(", ")
                    ),
                });
            }
            if let Some(ref body_tm) = body {
                let mut inner_body = body_tm;
                let mut inner_ty = self.sigs[&d.name].ty.as_ref();
                for _ in 0..telescope.len() {
                    if let Tm::Lam(_, _, _, next) = inner_body {
                        inner_body = next;
                    }
                    if let Tm::Pi(_, _, _, next) = inner_ty {
                        inner_ty = next;
                    }
                }
                for (idx, binder) in d.binders.iter().enumerate() {
                    if binder.icit == Icit::Explicit
                        && !binder.name.is_empty()
                        && !binder.name.starts_with('_')
                    {
                        let target_idx = telescope.len() - 1 - idx;
                        if !tm_uses_var(inner_body, target_idx)
                            && !tm_uses_var(inner_ty, target_idx)
                        {
                            self.warnings.push(crate::ProofWarning {
                                code: "PW002",
                                span: binder.span,
                                message: format!(
                                    "unused hypothesis `{}` in claim `{}`",
                                    binder.name, d.name
                                ),
                            });
                        }
                    }
                }
                collect_body_proof_warnings(inner_body, &d.name, d.span, &mut self.warnings);
                let pending_derives = core::mem::take(&mut self.pending_derives);
                for (d_name, d_span, cont_id, cont_depth) in pending_derives {
                    if !d_name.is_empty() && !d_name.starts_with('_') {
                        if let Some(sol) = self.metas.get(cont_id).and_then(|m| m.solution.clone())
                        {
                            let cont_tm = self.quote(cont_depth, &sol);
                            if !tm_uses_var(&cont_tm, 0) {
                                self.warnings.push(crate::ProofWarning {
                                    code: "PW003",
                                    span: d_span,
                                    message: format!(
                                        "dead proof step: `derive {d_name}` in `{}` is never used",
                                        d.name
                                    ),
                                });
                            }
                        }
                    }
                }
            }
        }
        if d.attributes.iter().any(|a| a.starts_with("allow:")) {
            let mut idx = warn_start;
            while idx < self.warnings.len() {
                let code_key = format!("allow:{}", self.warnings[idx].code.to_ascii_uppercase());
                if d.attributes.iter().any(|a| a == &code_key) {
                    self.warnings.remove(idx);
                } else {
                    idx += 1;
                }
            }
        }
        Ok(self.checked(d, alloc::vec![d.name.clone()]))
    }

    /// One transparent projection per field of a structure:
    /// `define S.f(implicit params, self: S(params)): T => S.rec(fn(fields) => f, self);`
    /// Later field types refer to earlier fields through their projections. For
    /// a class, `self` is an `instance` argument.
    fn declare_projections(
        &mut self,
        d: &Decl,
        structure: &crate::syntax::Structure,
    ) -> Result<Vec<String>, ElabError> {
        let span = d.span;
        let taken = |n: &str| {
            d.binders.iter().any(|b| b.name == n) || structure.fields.iter().any(|f| f.name == n)
        };
        let self_name = if taken("self") {
            "self_".to_string()
        } else {
            "self".to_string()
        };
        let mut params: Vec<Binder> = d.binders.clone();
        for p in &mut params {
            if p.icit == Icit::Explicit {
                p.icit = Icit::Implicit;
            }
        }
        let explicit_params: Vec<Expr> = d
            .binders
            .iter()
            .filter(|b| b.icit == Icit::Explicit)
            .map(|b| Expr::Var(b.name.clone(), span))
            .collect();
        let self_ty = if explicit_params.is_empty() {
            Expr::Var(d.name.clone(), span)
        } else {
            Expr::App(
                Box::new(Expr::Var(d.name.clone(), span)),
                explicit_params,
                span,
            )
        };
        let all_params: Vec<Expr> = d
            .binders
            .iter()
            .map(|b| Expr::Var(b.name.clone(), span))
            .collect();
        let mut declared = Vec::new();
        let mut earlier: Vec<String> = Vec::new();
        for (i, field) in structure.fields.iter().enumerate() {
            let projection = |name: &str| {
                let mut args = all_params.clone();
                args.push(Expr::Var(self_name.clone(), span));
                Expr::App(
                    Box::new(Expr::Explicit(format!("{}.{name}", d.name), span)),
                    args,
                    span,
                )
            };
            let field_ty = field.ty.clone().expect("structure fields have types");
            let ty = crate::equations::map(&field_ty, &mut Vec::new(), &mut |e, bound| match e {
                Expr::Var(n, _) if !bound.contains(n) && earlier.contains(n) => Some(projection(n)),
                _ => None,
            });
            let mut binders = params.clone();
            binders.push(Binder {
                name: self_name.clone(),
                icit: if structure.class {
                    Icit::Instance
                } else {
                    Icit::Explicit
                },
                ty: Some(self_ty.clone()),
                span,
            });
            let fields: Vec<Binder> = structure
                .fields
                .iter()
                .map(|f| Binder {
                    name: f.name.clone(),
                    icit: Icit::Explicit,
                    ty: None,
                    span,
                })
                .collect();
            let body = Expr::App(
                Box::new(Expr::Var(format!("{}.rec", d.name), span)),
                alloc::vec![
                    Expr::Lam(
                        fields,
                        Box::new(Expr::Var(structure.fields[i].name.clone(), span)),
                        span
                    ),
                    Expr::Var(self_name.clone(), span),
                ],
                span,
            );
            let projection_decl = Decl {
                kind: DeclKind::Def,
                name: format!("{}.{}", d.name, field.name),
                universe_params: d.universe_params.clone(),
                binders,
                ty,
                body: Some(body),
                constructors: Vec::new(),
                equations: Vec::new(),
                structure: None,
                instance: false,
                is_pub: d.is_pub,
                attributes: Vec::new(),
                mutual: Vec::new(),
                span: field.span,
            };
            let checked = self.declare(&projection_decl)?;
            declared.extend(checked.declared);
            earlier.push(field.name.clone());
        }
        Ok(declared)
    }

    fn checked(&self, d: &Decl, declared: Vec<String>) -> Checked {
        let axioms = self
            .kernel
            .axioms_of(&d.name)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        Checked {
            name: d.name.clone(),
            kind: d.kind,
            declared,
            axioms,
        }
    }

    /// `primitive Quot;`: the kernel's quotient types. `A` (and in the
    /// eliminators also `r` and the target) are implicit, as in Lean.
    fn declare_primitive(&mut self, d: &Decl) -> Result<Checked, ElabError> {
        if d.name != "Quot" {
            return Err(ElabError::new(
                d.span,
                format!("unknown primitive `{}`; the kernel provides `Quot`", d.name),
            ));
        }
        self.kernel
            .declare_quotient()
            .map_err(|e| ElabError::new(d.span, format!("kernel rejected `Quot`: {e}")))?;
        let primitives: [(&str, &[&str], usize); 4] = [
            ("Quot", &["A", "r"], 1),
            ("Quot.mk", &["A", "r", "a"], 1),
            ("Quot.lift", &["A", "r", "B", "f", "h", "q"], 3),
            ("Quot.ind", &["A", "r", "B", "p", "q"], 3),
        ];
        let mut declared = Vec::new();
        for (name, binders, implicit) in primitives {
            let decl = self.kernel.declaration(name).expect("declared quotient");
            let names: Vec<String> = binders.iter().map(|b| b.to_string()).collect();
            let ty = mark_binders(&self.elab_term(decl.ty), &names, &|position| {
                if position < implicit {
                    Icit::Implicit
                } else {
                    Icit::Explicit
                }
            });
            self.sigs.insert(
                name.to_string(),
                Sig {
                    universe_params: decl.universe_params,
                    height: self.sigs.len(),
                    ty: Rc::new(ty),
                    body: None,
                    recursor: None,
                    constructor: None,
                },
            );
            declared.push(name.to_string());
        }
        Ok(self.checked(d, declared))
    }

    fn declare_inductive(&mut self, d: &Decl) -> Result<Checked, ElabError> {
        let mut all_decls = Vec::with_capacity(1 + d.mutual.len());
        all_decls.push(d);
        for sibling in &d.mutual {
            all_decls.push(sibling);
        }

        let mut fam_data = Vec::with_capacity(all_decls.len());
        let mut inserted_names = Vec::new();
        for &fam in &all_decls {
            let universe_params = fam.universe_params.len();
            let mut ctx = Ctx::new();
            let params = match self.binders(&mut ctx, &fam.binders) {
                Ok(p) => p,
                Err(e) => {
                    for n in inserted_names {
                        self.sigs.remove(&n);
                    }
                    return Err(e);
                }
            };
            let (indices_ty, _) = match self.check_type(&mut ctx, &fam.ty) {
                Ok(t) => t,
                Err(e) => {
                    for n in inserted_names {
                        self.sigs.remove(&n);
                    }
                    return Err(e);
                }
            };
            let family_ty = match self.zonked(&pis(&params, indices_ty), fam.ty.span(), "the type")
            {
                Ok(t) => t,
                Err(e) => {
                    for n in inserted_names {
                        self.sigs.remove(&n);
                    }
                    return Err(e);
                }
            };
            self.sigs.insert(
                fam.name.clone(),
                Sig {
                    universe_params,
                    height: self.sigs.len(),
                    ty: Rc::new(family_ty.clone()),
                    body: None,
                    recursor: None,
                    constructor: None,
                },
            );
            inserted_names.push(fam.name.clone());
            fam_data.push((fam, ctx, params, family_ty));
        }

        let result = self.declare_mutual_inductive_body(d, &mut fam_data);
        if result.is_err() {
            for n in inserted_names {
                self.sigs.remove(&n);
            }
        }
        result
    }

    fn declare_mutual_inductive_body(
        &mut self,
        root_decl: &Decl,
        fam_data: &mut [(&Decl, Ctx, Telescope, Tm)],
    ) -> Result<Checked, ElabError> {
        let mut all_ctor_tys = Vec::with_capacity(fam_data.len());
        let mut kernel_decls = Vec::with_capacity(fam_data.len());

        for (fam, ctx, params, family_ty) in fam_data.iter_mut() {
            let universe_params = fam.universe_params.len();
            let mut ctor_tys = Vec::new();
            for c in &fam.constructors {
                let (ty, _) = self.check_type(ctx, &c.ty)?;
                let full = self.zonked(&pis(params, ty), c.span, "the constructor's type")?;
                ctor_tys.push(full);
            }
            let ty_k = self.kernel_term(family_ty);
            let constructors = fam
                .constructors
                .iter()
                .zip(&ctor_tys)
                .map(|(c, ty)| ConstructorDecl {
                    name: c.name.clone(),
                    ty: self.kernel_term(ty),
                })
                .collect();
            kernel_decls.push(InductiveDecl {
                name: fam.name.clone(),
                universe_params,
                num_params: params.len(),
                ty: ty_k,
                constructors,
            });
            all_ctor_tys.push(ctor_tys);
        }

        self.kernel
            .declare_mutual_inductive(kernel_decls)
            .map_err(|e| {
                ElabError::new(
                    root_decl.span,
                    format!("kernel rejected `{}`: {e}", root_decl.name),
                )
            })?;

        let num_motives = fam_data.len();
        let mut declared = Vec::new();
        for (fam_idx, ((fam, _, params, _), ctor_tys)) in
            fam_data.iter().zip(all_ctor_tys).enumerate()
        {
            let universe_params = fam.universe_params.len();
            let view = self
                .kernel
                .inductive_view(&fam.name)
                .expect("declared inductive");
            declared.push(fam.name.clone());

            for (c, ty) in fam.constructors.iter().zip(ctor_tys) {
                let cview = view
                    .constructors
                    .iter()
                    .find(|cv| cv.name == c.name)
                    .expect("constructor view");
                let c_index = view
                    .constructors
                    .iter()
                    .position(|cv| cv.name == c.name)
                    .expect("constructor index");
                self.sigs.insert(
                    c.name.clone(),
                    Sig {
                        universe_params,
                        height: self.sigs.len(),
                        ty: Rc::new(ty),
                        body: None,
                        recursor: None,
                        constructor: Some(CtorMeta {
                            index: c_index,
                            num_fields: cview.num_fields,
                            recursive: cview.recursive_fields.clone(),
                            ih_builders: cview
                                .ih_builders
                                .iter()
                                .map(|b| b.map(|t| Rc::new(self.elab_term(t))))
                                .collect(),
                        }),
                    },
                );
                declared.push(c.name.clone());
            }

            let rec = self
                .kernel
                .declaration(&view.recursor)
                .expect("declared recursor");
            let (p, k, m) = (view.num_params, view.num_indices, view.constructors.len());
            let mut names: Vec<String> = params.iter().map(|(n, _, _)| n.clone()).collect();
            if num_motives == 1 {
                names.push("motive".to_string());
            } else {
                for i in 0..num_motives {
                    names.push(format!("motive_{i}"));
                }
            }
            names.extend(
                view.constructors
                    .iter()
                    .map(|cv| cv.name.rsplit('.').next().unwrap_or("case").to_string()),
            );
            names.extend((0..k).map(|i| format!("i{i}")));
            names.push("t".to_string());

            let rec_ty = mark_binders(&self.elab_term(rec.ty), &names, &|position| {
                if position < p + num_motives
                    || (position >= p + num_motives + m && position < p + num_motives + m + k)
                {
                    Icit::Implicit
                } else {
                    Icit::Explicit
                }
            });
            self.sigs.insert(
                view.recursor.clone(),
                Sig {
                    universe_params: rec.universe_params,
                    height: self.sigs.len(),
                    ty: Rc::new(rec_ty),
                    body: None,
                    recursor: Some(RecMeta {
                        num_params: p,
                        num_motives,
                        owner_motive: fam_idx,
                        num_indices: k,
                        num_minors: m,
                        constructors: view.constructors.iter().map(|c| c.name.clone()).collect(),
                    }),
                    constructor: None,
                },
            );
            declared.push(view.recursor);
        }
        self.ensure_all_predicates(fam_data, root_decl.span, &mut declared)?;
        Ok(self.checked(root_decl, declared))
    }

    fn ensure_all_predicates(
        &mut self,
        fam_data: &[(&Decl, Ctx, Telescope, Tm)],
        span: Span,
        declared: &mut Vec<String>,
    ) -> Result<(), ElabError> {
        let fam_names: alloc::collections::BTreeSet<&str> = fam_data
            .iter()
            .map(|(f, _, _, _)| f.name.as_str())
            .collect();
        let mut containers = Vec::new();
        for (fam, _, _, _) in fam_data {
            for c in &fam.constructors {
                collect_nested_containers(&c.ty, &fam_names, &mut containers);
            }
        }
        for g_name in containers {
            let all_name = format!("{g_name}.All");
            if self.sigs.contains_key(&all_name) {
                continue;
            }
            if let Some(g_view) = self.kernel.inductive_view(&g_name) {
                if g_view.num_params == 1 && g_view.num_indices == 0 {
                    self.declare_all_predicate(&g_name, &g_view, span, declared)?;
                }
            }
        }
        Ok(())
    }

    fn declare_all_predicate(
        &mut self,
        g_name: &str,
        g_view: &klx_kernel::InductiveView,
        span: Span,
        declared: &mut Vec<String>,
    ) -> Result<(), ElabError> {
        use klx_kernel::{Level, Term};

        let g_decl = self.kernel.declaration(g_name).expect("inductive decl");
        let universe_params = g_decl.universe_params;
        let Some(Term::Pi {
            domain: a_domain, ..
        }) = self.kernel.term(g_decl.ty).cloned()
        else {
            return Ok(());
        };
        let levels: Vec<Level> = (0..universe_params).map(Level::Param).collect();
        let all_name = format!("{g_name}.All");

        // `P : A -> Prop` at depth 1
        let var0 = self.kernel.alloc(Term::Var(0));
        let prop = self.kernel.alloc(Term::Sort(Level::Zero));
        let p_ty = self.kernel.alloc(Term::Pi {
            domain: var0,
            codomain: prop,
        });
        // `xs : G(A)` at depth 2
        let var1 = self.kernel.alloc(Term::Var(1));
        let g_const = self.kernel.alloc(Term::Const {
            name: g_name.into(),
            levels: levels.clone(),
        });
        let g_a = self.kernel.alloc(Term::App {
            function: g_const,
            argument: var1,
        });
        let all_ty = self.kernel.alloc(Term::Pi {
            domain: g_a,
            codomain: prop,
        });
        let all_ty = self.kernel.alloc(Term::Pi {
            domain: p_ty,
            codomain: all_ty,
        });
        let all_ty = self.kernel.alloc(Term::Pi {
            domain: a_domain,
            codomain: all_ty,
        });

        let mut ctors = Vec::new();
        for c_view in &g_view.constructors {
            let c_decl = self.kernel.declaration(&c_view.name).expect("ctor decl");
            let Some(Term::Pi {
                codomain: mut cursor,
                ..
            }) = self.kernel.term(c_decl.ty).cloned()
            else {
                return Ok(());
            };
            let mut field_tys = Vec::new();
            let mut elem_fields = Vec::new();
            let mut rec_fields = Vec::new();
            let mut j = 0usize;
            while let Some(Term::Pi { domain, codomain }) = self.kernel.term(cursor).cloned() {
                if self.kernel.term(domain) == Some(&Term::Var(j)) {
                    elem_fields.push(j);
                }
                if c_view.recursive_fields.contains(&j) {
                    rec_fields.push(j);
                }
                field_tys.push(self.kernel_lift(domain, 1, j));
                j += 1;
                cursor = codomain;
            }
            let n = field_tys.len();
            let total_extra = elem_fields.len() + rec_fields.len();

            // Result: `G.All(A, P, c(A, f_0, ..., f_{n-1}))` at depth `2 + n + total_extra`.
            let a_res = self.kernel.alloc(Term::Var(1 + n + total_extra));
            let p_res = self.kernel.alloc(Term::Var(n + total_extra));
            let mut c_app = self.kernel.alloc(Term::Const {
                name: c_view.name.clone(),
                levels: levels.clone(),
            });
            c_app = self.kernel.alloc(Term::App {
                function: c_app,
                argument: a_res,
            });
            for idx in 0..n {
                let f_var = self.kernel.alloc(Term::Var(n - 1 - idx + total_extra));
                c_app = self.kernel.alloc(Term::App {
                    function: c_app,
                    argument: f_var,
                });
            }
            let all_const = self.kernel.alloc(Term::Const {
                name: all_name.clone(),
                levels: levels.clone(),
            });
            let mut res = self.kernel.alloc(Term::App {
                function: all_const,
                argument: a_res,
            });
            res = self.kernel.alloc(Term::App {
                function: res,
                argument: p_res,
            });
            res = self.kernel.alloc(Term::App {
                function: res,
                argument: c_app,
            });

            // Extra binders in reverse order so de Bruijn indices match.
            let mut extra_binders = Vec::with_capacity(total_extra);
            let mut extra_idx = 0usize;
            for &ej in &elem_fields {
                let p_var = self.kernel.alloc(Term::Var(n + extra_idx));
                let f_var = self.kernel.alloc(Term::Var(n - 1 - ej + extra_idx));
                extra_binders.push(self.kernel.alloc(Term::App {
                    function: p_var,
                    argument: f_var,
                }));
                extra_idx += 1;
            }
            for &rj in &rec_fields {
                let a_var = self.kernel.alloc(Term::Var(1 + n + extra_idx));
                let p_var = self.kernel.alloc(Term::Var(n + extra_idx));
                let f_var = self.kernel.alloc(Term::Var(n - 1 - rj + extra_idx));
                let mut app = self.kernel.alloc(Term::App {
                    function: all_const,
                    argument: a_var,
                });
                app = self.kernel.alloc(Term::App {
                    function: app,
                    argument: p_var,
                });
                app = self.kernel.alloc(Term::App {
                    function: app,
                    argument: f_var,
                });
                extra_binders.push(app);
                extra_idx += 1;
            }

            let mut ctor_ty = res;
            for dom in extra_binders.into_iter().rev() {
                ctor_ty = self.kernel.alloc(Term::Pi {
                    domain: dom,
                    codomain: ctor_ty,
                });
            }
            for dom in field_tys.into_iter().rev() {
                ctor_ty = self.kernel.alloc(Term::Pi {
                    domain: dom,
                    codomain: ctor_ty,
                });
            }
            ctor_ty = self.kernel.alloc(Term::Pi {
                domain: p_ty,
                codomain: ctor_ty,
            });
            ctor_ty = self.kernel.alloc(Term::Pi {
                domain: a_domain,
                codomain: ctor_ty,
            });

            let short = c_view.name.rsplit('.').next().unwrap_or(&c_view.name);
            ctors.push(ConstructorDecl {
                name: format!("{all_name}.{short}"),
                ty: ctor_ty,
            });
        }

        self.kernel
            .declare_inductive(InductiveDecl {
                name: all_name.clone(),
                universe_params,
                num_params: 2,
                ty: all_ty,
                constructors: ctors.clone(),
            })
            .map_err(|e| {
                ElabError::new(span, format!("internal error declaring `{all_name}`: {e}"))
            })?;

        let all_view = self.kernel.inductive_view(&all_name).expect("declared All");
        let all_decl_k = self.kernel.declaration(&all_name).expect("All decl");
        self.sigs.insert(
            all_name.clone(),
            Sig {
                universe_params,
                height: self.sigs.len(),
                ty: Rc::new(self.elab_term(all_decl_k.ty)),
                body: None,
                recursor: None,
                constructor: None,
            },
        );
        declared.push(all_name);

        for (index, c) in ctors.iter().enumerate() {
            let ck = self.kernel.declaration(&c.name).expect("All ctor");
            self.sigs.insert(
                c.name.clone(),
                Sig {
                    universe_params,
                    height: self.sigs.len(),
                    ty: Rc::new(self.elab_term(ck.ty)),
                    body: None,
                    recursor: None,
                    constructor: Some(CtorMeta {
                        index,
                        num_fields: all_view.constructors[index].num_fields,
                        recursive: all_view.constructors[index].recursive_fields.clone(),
                        ih_builders: all_view.constructors[index]
                            .ih_builders
                            .iter()
                            .map(|b| b.map(|t| Rc::new(self.elab_term(t))))
                            .collect(),
                    }),
                },
            );
            declared.push(c.name.clone());
        }

        let rec = self
            .kernel
            .declaration(&all_view.recursor)
            .expect("All rec");
        let (p, k, m) = (
            all_view.num_params,
            all_view.num_indices,
            all_view.constructors.len(),
        );
        let mut names = alloc::vec!["A".to_string(), "P".to_string(), "motive".to_string()];
        names.extend(
            ctors
                .iter()
                .map(|c| c.name.rsplit('.').next().unwrap_or("case").to_string()),
        );
        names.push("xs".to_string());
        names.push("h".to_string());
        let rec_ty = mark_binders(&self.elab_term(rec.ty), &names, &|position| {
            if position < p + 1 || (position >= p + 1 + m && position < p + 1 + m + k) {
                Icit::Implicit
            } else {
                Icit::Explicit
            }
        });
        self.sigs.insert(
            all_view.recursor.clone(),
            Sig {
                universe_params: rec.universe_params,
                height: self.sigs.len(),
                ty: Rc::new(rec_ty),
                body: None,
                recursor: Some(RecMeta {
                    num_params: p,
                    num_motives: 1,
                    owner_motive: 0,
                    num_indices: k,
                    num_minors: m,
                    constructors: all_view
                        .constructors
                        .iter()
                        .map(|c| c.name.clone())
                        .collect(),
                }),
                constructor: None,
            },
        );
        declared.push(all_view.recursor);
        Ok(())
    }

    fn kernel_lift(
        &mut self,
        term: klx_kernel::TermId,
        amount: usize,
        cutoff: usize,
    ) -> klx_kernel::TermId {
        use klx_kernel::Term;
        match self.kernel.term(term).cloned().expect("valid term") {
            Term::Var(i) => self
                .kernel
                .alloc(Term::Var(if i >= cutoff { i + amount } else { i })),
            Term::Sort(_) | Term::Const { .. } | Term::NatLit(_) => term,
            Term::Pi { domain, codomain } => {
                let d = self.kernel_lift(domain, amount, cutoff);
                let c = self.kernel_lift(codomain, amount, cutoff + 1);
                self.kernel.alloc(Term::Pi {
                    domain: d,
                    codomain: c,
                })
            }
            Term::Lam { domain, body } => {
                let d = self.kernel_lift(domain, amount, cutoff);
                let b = self.kernel_lift(body, amount, cutoff + 1);
                self.kernel.alloc(Term::Lam { domain: d, body: b })
            }
            Term::App { function, argument } => {
                let f = self.kernel_lift(function, amount, cutoff);
                let a = self.kernel_lift(argument, amount, cutoff);
                self.kernel.alloc(Term::App {
                    function: f,
                    argument: a,
                })
            }
            Term::Let { ty, value, body } => {
                let t = self.kernel_lift(ty, amount, cutoff);
                let v = self.kernel_lift(value, amount, cutoff);
                let b = self.kernel_lift(body, amount, cutoff + 1);
                self.kernel.alloc(Term::Let {
                    ty: t,
                    value: v,
                    body: b,
                })
            }
        }
    }
}

fn collect_nested_containers(
    expr: &Expr,
    fam_names: &alloc::collections::BTreeSet<&str>,
    out: &mut Vec<String>,
) {
    match expr {
        Expr::Pi(binders, body, _) => {
            for b in binders {
                if let Some(ty) = &b.ty {
                    collect_nested_containers(ty, fam_names, out);
                }
            }
            collect_nested_containers(body, fam_names, out);
        }
        Expr::App(head, args, _) => {
            if let Expr::Var(g, _) = &**head {
                if !fam_names.contains(g.as_str())
                    && args.iter().any(|a| expr_mentions_any(a, fam_names))
                    && !out.contains(g)
                {
                    out.push(g.clone());
                }
            }
            collect_nested_containers(head, fam_names, out);
            for a in args {
                collect_nested_containers(a, fam_names, out);
            }
        }
        _ => {}
    }
}

fn expr_mentions_any(expr: &Expr, names: &alloc::collections::BTreeSet<&str>) -> bool {
    match expr {
        Expr::Var(n, _) => names.contains(n.as_str()),
        Expr::App(h, args, _) => {
            expr_mentions_any(h, names) || args.iter().any(|a| expr_mentions_any(a, names))
        }
        Expr::Pi(bs, body, _) | Expr::Lam(bs, body, _) => {
            bs.iter()
                .any(|b| b.ty.as_ref().is_some_and(|ty| expr_mentions_any(ty, names)))
                || expr_mentions_any(body, names)
        }
        _ => false,
    }
}

fn clo_inst(this: &Elab, clo: &crate::engine::Clo, ctx: &Ctx) -> V {
    this.inst(clo, var(ctx.depth()))
}

/// Names and implicitness for the leading binders of a Π telescope.
fn mark_binders(t: &Tm, names: &[String], icit: &dyn Fn(usize) -> Icit) -> Tm {
    fn go(t: &Tm, names: &[String], icit: &dyn Fn(usize) -> Icit, position: usize) -> Tm {
        match t {
            Tm::Pi(_, _, a, b) if position < names.len() => Tm::Pi(
                names[position].clone(),
                icit(position),
                a.clone(),
                Rc::new(go(b, names, icit, position + 1)),
            ),
            _ => t.clone(),
        }
    }
    go(t, names, icit, 0)
}

/// The constant at the head of a declaration's conclusion, under its binders.
fn instance_head(ty: &Tm) -> Option<String> {
    match ty {
        Tm::Pi(_, _, _, body) => instance_head(body),
        Tm::App(f, _) => instance_head(f),
        Tm::Const(name, _) => Some(name.clone()),
        _ => None,
    }
}
