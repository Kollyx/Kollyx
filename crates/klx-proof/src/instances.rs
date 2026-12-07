//! Type classes: instance arguments and instance search.
//!
//! A binder written `instance x: C(A)` is inferred by instance search instead
//! of unification. The elaborator creates a metavariable for it and records a
//! pending problem; problems are solved as soon as their class arguments
//! contain no unsolved metavariables, and at the latest when the declaration
//! is complete. A problem `C(args)` is solved by a local hypothesis of that
//! type (innermost first) or by a declared `instance` (latest first) whose
//! conclusion unifies with it; the instance's own `instance` premises are
//! solved recursively, up to a fixed depth.

use alloc::{format, string::String, vec::Vec};

use crate::{
    ElabError,
    elab::Ctx,
    engine::{Elab, Head, Tm, V, Val},
    syntax::{Icit, Span},
};

/// Depth bound for chains of instances (`CommRing → Add`, …).
const MAX_DEPTH: usize = 16;

#[derive(Clone)]
pub(crate) struct Pending {
    pub(crate) meta: Tm,
    pub(crate) ctx: Ctx,
    pub(crate) ty: V,
    pub(crate) span: Span,
}

impl Elab {
    /// A metavariable for an `instance` argument of type `ty`, to be solved by search.
    pub(crate) fn instance_meta(&mut self, ctx: &Ctx, ty: &V, span: Span) -> Tm {
        let meta = self.fresh_meta(&ctx.names, &ctx.types, ty);
        self.pending_instances.push(Pending {
            meta: meta.clone(),
            ctx: ctx.clone(),
            ty: ty.clone(),
            span,
        });
        meta
    }

    /// Solves the pending instance problems whose types are fully known. With
    /// `force`, numerals of unknown type default to `Nat` and any problem left
    /// is an error.
    pub(crate) fn resolve_instances(&mut self, force: bool) -> Result<(), ElabError> {
        let mut defaulted = false;
        loop {
            let mut progress = false;
            let pending = core::mem::take(&mut self.pending_instances);
            let mut waiting = Vec::new();
            for problem in pending {
                let meta_value = self.eval_in(&problem.ctx, &problem.meta);
                if !matches!(&*self.force(&meta_value), Val::Flex(..)) {
                    continue; // solved by unification
                }
                let depth = problem.ctx.depth();
                let goal = self.quote(depth, &problem.ty);
                if self.has_unsolved(&goal) {
                    waiting.push(problem);
                    continue;
                }
                match self.synthesize(&problem.ctx, &problem.ty, 0) {
                    Some(found) => {
                        let found = self.eval_in(&problem.ctx, &found);
                        self.unify_at(&problem.ctx, problem.span, &meta_value, &found)?;
                        progress = true;
                    }
                    None if force => {
                        return Err(ElabError::new(
                            problem.span,
                            format!(
                                "no instance of `{}`: declare one with `instance`, or add an `instance` parameter",
                                self.show_value(&problem.ctx, &problem.ty)
                            ),
                        ));
                    }
                    None => waiting.push(problem),
                }
            }
            self.pending_instances.extend(waiting);
            if progress {
                continue;
            }
            if !force || self.pending_instances.is_empty() {
                return Ok(());
            }
            if !defaulted && self.default_numerals() {
                defaulted = true;
                continue;
            }
            let problem = self.pending_instances[0].clone();
            return Err(ElabError::new(
                problem.span,
                format!(
                    "cannot choose an instance of `{}`: its type is not determined; add a type annotation",
                    self.show_value(&problem.ctx, &problem.ty)
                ),
            ));
        }
    }

    /// `Zero(?A)`, `One(?A)` and `OfNat(?A)` with `?A` unknown: take `?A := Nat`, as Lean does.
    fn default_numerals(&mut self) -> bool {
        if !self.sigs.contains_key("Nat") {
            return false;
        }
        let mut changed = false;
        for problem in self.pending_instances.clone() {
            let Val::Rigid(Head::Const(class, _), args) = &*self.whnf(&problem.ty) else {
                continue;
            };
            if !matches!(class.as_str(), "Zero" | "One" | "OfNat") {
                continue;
            }
            if let Some(arg) = args.first()
                && matches!(&*self.force(arg), Val::Flex(..))
            {
                let nat = self.eval_in(&problem.ctx, &Tm::Const("Nat".into(), Vec::new()));
                if self.unify(problem.ctx.depth(), arg, &nat).is_ok() {
                    changed = true;
                }
            }
        }
        changed
    }

    fn has_unsolved(&self, t: &Tm) -> bool {
        match t {
            Tm::Meta(m) => self.metas[*m].solution.is_none(),
            Tm::Var(_) | Tm::Sort(_) | Tm::Const(..) | Tm::Lit(_) => false,
            Tm::Pi(_, _, a, b) | Tm::Lam(_, _, a, b) => {
                self.has_unsolved(a) || self.has_unsolved(b)
            }
            Tm::App(f, a) => self.has_unsolved(f) || self.has_unsolved(a),
        }
    }

    fn class_of(&self, ty: &V) -> Option<String> {
        match &*self.whnf(ty) {
            Val::Rigid(Head::Const(name, _), _) if self.classes.contains(name) => {
                Some(name.clone())
            }
            _ => None,
        }
    }

    fn ensure_instances_indexed(&mut self) {
        if self.instances_indexed_len >= self.instances.len() {
            return;
        }
        for idx in self.instances_indexed_len..self.instances.len() {
            let name = self.instances[idx].clone();
            let head_class = self.sigs.get(&name).and_then(|sig| {
                let mut cur: &Tm = &sig.ty;
                while let Tm::Pi(_, _, _, cod) = cur {
                    cur = cod;
                }
                while let Tm::App(head, _) = cur {
                    cur = head;
                }
                match cur {
                    Tm::Const(cname, _) if self.classes.contains(cname) => Some(cname.clone()),
                    _ => None,
                }
            });
            if let Some(cname) = head_class {
                self.instances_by_class
                    .entry(cname)
                    .or_default()
                    .push((idx, name));
            } else {
                self.instances_fallback.push((idx, name));
            }
        }
        self.instances_indexed_len = self.instances.len();
    }

    /// A term of class type `goal` in `ctx`: a local hypothesis or a declared instance.
    pub(crate) fn synthesize(&mut self, ctx: &Ctx, goal: &V, depth: usize) -> Option<Tm> {
        if depth > MAX_DEPTH {
            return None;
        }
        let class = self.class_of(goal)?;
        let level = ctx.depth();
        for i in (0..ctx.types.len()).rev() {
            let ty = ctx.types[i].clone();
            if self.class_of(&ty).as_deref() != Some(class.as_str()) {
                continue;
            }
            if self.attempt(|this| this.unify(level, &ty, goal)).is_ok() {
                return Some(Tm::Var(level - 1 - i));
            }
        }
        self.ensure_instances_indexed();
        let candidates: Vec<String> = if self.instances_fallback.is_empty() {
            self.instances_by_class
                .get(&class)
                .map(|v| v.iter().rev().map(|(_, n)| n.clone()).collect())
                .unwrap_or_default()
        } else {
            let mut merged: Vec<(usize, String)> = self
                .instances_by_class
                .get(&class)
                .cloned()
                .unwrap_or_default();
            merged.extend(self.instances_fallback.iter().cloned());
            merged.sort_by_key(|(idx, _)| *idx);
            merged.into_iter().rev().map(|(_, n)| n).collect()
        };
        for instance in candidates {
            let found = self.attempt(|this| {
                let (mut term, mut ty) = this
                    .infer_name(ctx, &instance, Span::default())
                    .map_err(|_| ())?;
                let mut premises = Vec::new();
                loop {
                    let forced = this.whnf(&ty);
                    let Val::Pi(_, icit, domain, clo) = &*forced else {
                        break;
                    };
                    if *icit == Icit::Explicit {
                        return Err(());
                    }
                    let meta = this.fresh_meta(&ctx.names, &ctx.types, domain);
                    let value = this.eval_in(ctx, &meta);
                    if *icit == Icit::Instance {
                        premises.push((meta.clone(), domain.clone()));
                    }
                    term = Tm::App(alloc::rc::Rc::new(term), alloc::rc::Rc::new(meta));
                    ty = this.inst(clo, value);
                }
                if this.class_of(&ty).as_deref() != Some(class.as_str()) {
                    return Err(());
                }
                this.unify(level, &ty, goal).map_err(|_| ())?;
                for (meta, domain) in premises {
                    let solution = this.synthesize(ctx, &domain, depth + 1).ok_or(())?;
                    let (meta, solution) = (this.eval_in(ctx, &meta), this.eval_in(ctx, &solution));
                    this.unify(level, &meta, &solution).map_err(|_| ())?;
                }
                Ok(term)
            });
            if let Ok(term) = found {
                return Some(term);
            }
        }
        None
    }
}
