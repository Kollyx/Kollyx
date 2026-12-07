use alloc::{
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};

use core::cell::RefCell;

use crate::{
    Error, ErrorKind, Kernel, Level, Term, TermId,
    nbe::{Closure, Env, Neutral, TooDeep, Types, Value, ValueKind, fresh, lazy, neutral},
};

pub(crate) struct Checker<'a> {
    kernel: &'a mut Kernel,
    universe_params: usize,
    locals: Vec<Local>,
    /// Types of `locals`, by de Bruijn level (for typed conversion).
    local_types: Vec<Value>,
    env: Env,
    /// Inferred types of closed terms, by arena index. A closed term mentions
    /// no local, so its type is the same in every context of this call (whose
    /// universe parameters are fixed): shared subterms are inferred once.
    closed_types: Vec<Option<Value>>,
    /// Values of closed terms, by arena index (same reasoning: no locals).
    closed_values: RefCell<Vec<Option<Value>>>,
    /// Universe levels of closed sort-annotated terms, by arena index.
    closed_sorts: Vec<Option<Level>>,
    /// Cached neutral variable values indexed by de Bruijn level.
    fresh_vars: Vec<Value>,
}

struct Local {
    annotation: TermId,
    ty: Value,
}

impl<'a> Checker<'a> {
    pub(crate) fn new(kernel: &'a mut Kernel, universe_params: usize) -> Self {
        // Every public entry point starts a fresh checker: stack use is measured
        // from here, and a previous run that panicked must not leave a stale
        // depth behind.
        kernel.depth.set(0);
        kernel.stack_base.set(crate::stack_position());
        Self {
            kernel,
            universe_params,
            locals: Vec::new(),
            local_types: Vec::new(),
            env: Env::default(),
            closed_types: Vec::new(),
            closed_values: RefCell::new(Vec::new()),
            closed_sorts: Vec::new(),
            fresh_vars: Vec::new(),
        }
    }

    fn fresh_var(&mut self, level: usize) -> Value {
        while self.fresh_vars.len() <= level {
            self.fresh_vars.push(fresh(self.fresh_vars.len()));
        }
        self.fresh_vars[level].clone()
    }

    pub(crate) fn infer_closed(&mut self, term: TermId) -> Result<TermId, Error> {
        let ty = self.infer(term)?;
        self.quote_unfolded(term, &ty)
    }

    pub(crate) fn check_closed(&mut self, term: TermId, ty: TermId) -> Result<(), Error> {
        self.infer_sort(ty)?;
        let expected = self.eval(ty)?;
        self.check(term, &expected)
    }

    pub(crate) fn normalize(&mut self, term: TermId) -> Result<TermId, Error> {
        self.infer(term)?;
        let value = self.eval(term)?;
        self.quote_unfolded(term, &value)
    }

    /// Readback with every definition unfolded: the normal form.
    fn quote_unfolded(&mut self, term: TermId, value: &Value) -> Result<TermId, Error> {
        self.kernel.deep_readback.set(true);
        let quoted = self.quote(term, value, 0);
        self.kernel.deep_readback.set(false);
        quoted
    }

    pub(crate) fn definitionally_equal(
        &mut self,
        left: TermId,
        right: TermId,
    ) -> Result<bool, Error> {
        let left_ty = self.infer(left)?;
        let right_ty = self.infer(right)?;
        if !self.convert(left, &left_ty, &right_ty)? {
            return Ok(false);
        }
        let left_value = self.eval(left)?;
        let right_value = self.eval(right)?;
        self.convert(left, &left_value, &right_value)
    }

    pub(crate) fn infer_sort(&mut self, term: TermId) -> Result<Level, Error> {
        let closed = self.kernel.is_closed(term);
        if closed && let Some(Some(level)) = self.closed_sorts.get(term.index) {
            return Ok(level.clone());
        }
        let ty = self.infer(term)?;
        let ty = match ty.as_ref() {
            ValueKind::Sort(_) => ty,
            _ => self.whnf(term, &ty)?,
        };
        match ty.as_ref() {
            ValueKind::Sort(level) => {
                if closed {
                    if self.closed_sorts.len() <= term.index {
                        self.closed_sorts.resize(term.index + 1, None);
                    }
                    self.closed_sorts[term.index] = Some(level.clone());
                }
                Ok(level.clone())
            }
            _ => {
                let found = self.describe(&ty);
                Err(self.error(term, ErrorKind::ExpectedSort { found }))
            }
        }
    }

    /// Runs one nested checking step under the kernel's depth bound.
    fn step<T>(
        &mut self,
        term: TermId,
        body: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if self.kernel.enter().is_err() {
            return Err(self.too_deep(term));
        }
        let result = body(self);
        self.kernel.leave();
        result
    }

    fn infer(&mut self, term: TermId) -> Result<Value, Error> {
        if !self.kernel.is_closed(term) {
            return self.step(term, |checker| checker.infer_step(term));
        }
        if let Some(Some(ty)) = self.closed_types.get(term.index) {
            return Ok(ty.clone());
        }
        let ty = self.step(term, |checker| checker.infer_step(term))?;
        if self.closed_types.len() <= term.index {
            self.closed_types.resize(term.index + 1, None);
        }
        self.closed_types[term.index] = Some(ty.clone());
        Ok(ty)
    }

    fn infer_step(&mut self, term: TermId) -> Result<Value, Error> {
        match self.kernel.term(term) {
            None => Err(self.error(term, ErrorKind::ForeignTerm)),
            Some(Term::Const { name, levels }) => self.infer_const(term, name, levels),
            Some(&Term::Var(index)) => self
                .locals
                .iter()
                .rev()
                .nth(index)
                .map(|local| local.ty.clone())
                .ok_or_else(|| self.error(term, ErrorKind::UnboundVariable(index))),
            Some(Term::Sort(level)) => {
                let level = level.clone();
                self.check_level(term, &level)?;
                Ok(Rc::new(ValueKind::Sort(level.succ())))
            }
            Some(&Term::Pi { domain, codomain }) => self.infer_pi_chain(term, domain, codomain),
            Some(&Term::Lam { domain, body }) => {
                self.infer_sort(domain)?;
                let domain_value = self.eval(domain)?;
                let var = self.fresh_var(self.locals.len());
                let codomain = self.with_local(domain, domain_value.clone(), var, |checker| {
                    let body_ty = checker.infer(body)?;
                    checker.type_in_scope(body, &body_ty)
                })?;
                Ok(Rc::new(ValueKind::Pi(
                    domain_value,
                    Closure::new(codomain, &self.env, &None),
                )))
            }
            Some(&Term::App { function, argument }) => {
                self.infer_app_chain(term, function, argument)
            }
            Some(&Term::Let { ty, value, body }) => {
                self.with_let(ty, value, |checker| checker.infer(body))
            }
            Some(Term::NatLit(_)) => {
                if !self.kernel.nat_literals_available() {
                    return Err(self.error(term, ErrorKind::NatLiteralsUnavailable));
                }
                Ok(neutral(Rc::new(Neutral::Const {
                    name: "Nat".into(),
                    levels: Rc::from([]),
                })))
            }
        }
    }

    fn infer_pi_chain(
        &mut self,
        first_term: TermId,
        first_domain: TermId,
        first_codomain: TermId,
    ) -> Result<Value, Error> {
        let base_len = self.locals.len();
        let saved_env = core::mem::take(&mut self.env);
        self.env = saved_env.clone();

        let mut pi_nodes: Vec<(TermId, Level)> = Vec::new();
        let mut last_domain: Option<(TermId, Level, Value)> = None;
        let mut cur_term = first_term;
        let mut cur_domain = first_domain;
        let mut cur_codomain = first_codomain;

        let res: Result<Value, Error> = (|| {
            let mut cur_level = loop {
                if !pi_nodes.is_empty() {
                    let eff_depth = self.kernel.depth.get() + pi_nodes.len();
                    if eff_depth >= self.kernel.max_depth {
                        return Err(self.too_deep(cur_term));
                    }
                    if (pi_nodes.len() & 15) == 0 {
                        let used = crate::stack_position().abs_diff(self.kernel.stack_base.get());
                        if used + pi_nodes.len() * 256 > self.kernel.stack_budget {
                            return Err(self.too_deep(cur_term));
                        }
                    }
                }

                let (domain_level, domain_value) = if let Some((ref ld_id, ref ld_lvl, ref ld_val)) =
                    last_domain
                    && *ld_id == cur_domain
                {
                    (ld_lvl.clone(), ld_val.clone())
                } else {
                    let dl = self.infer_sort(cur_domain)?;
                    let dv = self.eval(cur_domain)?;
                    if self.kernel.is_closed(cur_domain) {
                        last_domain = Some((cur_domain, dl.clone(), dv.clone()));
                    }
                    (dl, dv)
                };

                pi_nodes.push((cur_term, domain_level));
                let var = self.fresh_var(self.locals.len());
                self.local_types.push(domain_value.clone());
                self.locals.push(Local {
                    annotation: cur_domain,
                    ty: domain_value,
                });
                self.env = self.env.push(var);

                let cod_cached = self.kernel.is_closed(cur_codomain)
                    && matches!(self.closed_sorts.get(cur_codomain.index), Some(Some(_)));
                if !cod_cached
                    && let Some(&Term::Pi { domain, codomain }) = self.kernel.term(cur_codomain)
                {
                    cur_term = cur_codomain;
                    cur_domain = domain;
                    cur_codomain = codomain;
                    continue;
                }
                break self.infer_sort(cur_codomain)?;
            };

            if self.kernel.is_closed(first_term) {
                if self.closed_types.len() <= first_term.index {
                    self.closed_types.resize(first_term.index + 1, None);
                }
                if self.closed_sorts.len() <= first_term.index {
                    self.closed_sorts.resize(first_term.index + 1, None);
                }
            }

            let mut top_ty = Rc::new(ValueKind::Sort(cur_level.clone()));
            while let Some((pi_node, dom_level)) = pi_nodes.pop() {
                cur_level = dom_level.imax(cur_level);
                top_ty = Rc::new(ValueKind::Sort(cur_level.clone()));
                if self.kernel.is_closed(pi_node) {
                    if self.closed_sorts.len() <= pi_node.index {
                        self.closed_sorts.resize(pi_node.index + 1, None);
                    }
                    self.closed_sorts[pi_node.index] = Some(cur_level.clone());
                    if self.closed_types.len() <= pi_node.index {
                        self.closed_types.resize(pi_node.index + 1, None);
                    }
                    self.closed_types[pi_node.index] = Some(top_ty.clone());
                }
            }
            Ok(top_ty)
        })();

        self.locals.truncate(base_len);
        self.local_types.truncate(base_len);
        self.env = saved_env;
        res
    }

    fn infer_app_chain(
        &mut self,
        root: TermId,
        first_fn: TermId,
        first_arg: TermId,
    ) -> Result<Value, Error> {
        let mut pending: Vec<(TermId, TermId, Value, Value)> = Vec::new();
        let mut last_fn: Option<(TermId, Value, Value)> = None;
        let mut cur_term = root;
        let mut cur_fn = first_fn;
        let mut cur_arg = first_arg;

        let mut cur_ty = loop {
            if !pending.is_empty() {
                let eff_depth = self.kernel.depth.get() + pending.len();
                if eff_depth >= self.kernel.max_depth {
                    return Err(self.too_deep(cur_term));
                }
                if (pending.len() & 15) == 0 {
                    let used = crate::stack_position().abs_diff(self.kernel.stack_base.get());
                    if used + pending.len() * 256 > self.kernel.stack_budget {
                        return Err(self.too_deep(cur_term));
                    }
                }
            }

            let (domain, non_dep_ty) = if let Some((ref cached_fn, ref dom, ref res)) = last_fn
                && *cached_fn == cur_fn
            {
                (dom.clone(), Some(res.clone()))
            } else {
                let function_ty = self.infer(cur_fn)?;
                let function_ty = match function_ty.as_ref() {
                    ValueKind::Pi(_, _) => function_ty,
                    _ => self.whnf(cur_fn, &function_ty)?,
                };
                let ValueKind::Pi(domain, codomain) = function_ty.as_ref() else {
                    let found = self.describe(&function_ty);
                    return Err(self.error(cur_fn, ErrorKind::ExpectedFunction { found }));
                };
                let cod_body = codomain.body();
                let non_dep = if let Some(Term::Var(idx)) = self.kernel.term(cod_body)
                    && *idx > 0
                {
                    Some(codomain.env_var(*idx - 1).clone())
                } else if self.kernel.is_closed(cod_body) && codomain.has_no_universes() {
                    Some(self.eval(cod_body)?)
                } else {
                    None
                };
                if let Some(ref res) = non_dep {
                    last_fn = Some((cur_fn, domain.clone(), res.clone()));
                    (domain.clone(), Some(res.clone()))
                } else {
                    self.check(cur_arg, domain)?;
                    let argument_value = lazy(cur_arg, &self.env);
                    break self.apply(cur_arg, codomain, argument_value)?;
                }
            };

            let result_ty = non_dep_ty.unwrap();
            pending.push((cur_term, cur_arg, domain, result_ty));

            let arg_cached = self.kernel.is_closed(cur_arg)
                && matches!(self.closed_types.get(cur_arg.index), Some(Some(_)));
            if !arg_cached
                && let Some(&Term::App { function, argument }) = self.kernel.term(cur_arg)
            {
                cur_term = cur_arg;
                cur_fn = function;
                cur_arg = argument;
                continue;
            }
            break self.infer(cur_arg)?;
        };

        if let Some((last_node, _, _, _)) = pending.first()
            && self.kernel.is_closed(*last_node)
            && self.closed_types.len() <= last_node.index
        {
            self.closed_types.resize(last_node.index + 1, None);
        }
        while let Some((app_node, arg_node, expected_domain, node_ty)) = pending.pop() {
            self.require_equal(arg_node, &cur_ty, &expected_domain)?;
            if self.kernel.is_closed(app_node) {
                if self.closed_types.len() <= app_node.index {
                    self.closed_types.resize(app_node.index + 1, None);
                }
                self.closed_types[app_node.index] = Some(node_ty.clone());
            }
            cur_ty = node_ty;
        }
        Ok(cur_ty)
    }

    fn infer_const(&self, term: TermId, name: &str, levels: &[Level]) -> Result<Value, Error> {
        let decl = self
            .kernel
            .globals
            .get(name)
            .ok_or_else(|| self.error(term, ErrorKind::UnknownConstant(name.into())))?;
        if levels.len() != decl.universe_params {
            return Err(self.error(
                term,
                ErrorKind::UniverseArity {
                    name: name.into(),
                    expected: decl.universe_params,
                    found: levels.len(),
                },
            ));
        }
        for level in levels {
            self.check_level(term, level)?;
        }
        // A declaration without universe parameters needs no instantiation.
        let universes = if levels.is_empty() {
            None
        } else {
            Some(levels.into())
        };
        self.kernel
            .eval(decl.ty, &Env::default(), &universes)
            .map_err(|TooDeep| self.too_deep(term))
    }

    fn check(&mut self, term: TermId, expected: &Value) -> Result<(), Error> {
        match self.kernel.term(term) {
            Some(Term::Lam { .. }) | Some(Term::Let { .. }) => {
                self.step(term, |checker| checker.check_step(term, expected))
            }
            _ => {
                let inferred = self.infer(term)?;
                self.require_equal(term, &inferred, expected)
            }
        }
    }

    fn check_step(&mut self, term: TermId, expected: &Value) -> Result<(), Error> {
        // Only binder shapes are checked specially; copy just their children.
        let shape = match self.kernel.term(term) {
            Some(Term::Lam { domain, body }) => Some(Term::Lam {
                domain: *domain,
                body: *body,
            }),
            Some(Term::Let { ty, value, body }) => Some(Term::Let {
                ty: *ty,
                value: *value,
                body: *body,
            }),
            _ => None,
        };
        match shape {
            Some(Term::Lam { domain, body }) => {
                if let Some(res) = self.try_check_lam_chain(term, domain, body, expected) {
                    return res;
                }
            }
            Some(Term::Let { ty, value, body }) => {
                return self.with_let(ty, value, |checker| checker.check(body, expected));
            }
            _ => {}
        }

        let inferred = self.infer(term)?;
        self.require_equal(term, &inferred, expected)
    }

    fn try_check_lam_chain(
        &mut self,
        first_term: TermId,
        first_domain: TermId,
        first_body: TermId,
        first_expected: &Value,
    ) -> Option<Result<(), Error>> {
        let base_len = self.locals.len();
        let saved_env = core::mem::take(&mut self.env);
        self.env = saved_env.clone();

        let mut pushed = 0usize;
        let mut cur_term = first_term;
        let mut cur_domain = first_domain;
        let mut cur_body = first_body;
        let mut cur_expected = first_expected.clone();
        let mut last_domain: Option<(TermId, Value)> = None;

        let res: Option<Result<(), Error>> = loop {
            if pushed > 0 {
                let eff_depth = self.kernel.depth.get() + pushed;
                if eff_depth >= self.kernel.max_depth {
                    break Some(Err(self.too_deep(cur_term)));
                }
                if (pushed & 15) == 0 {
                    let used = crate::stack_position().abs_diff(self.kernel.stack_base.get());
                    if used + pushed * 256 > self.kernel.stack_budget {
                        break Some(Err(self.too_deep(cur_term)));
                    }
                }
            }

            let expected_pi = match cur_expected.as_ref() {
                ValueKind::Pi(_, _) => cur_expected.clone(),
                _ => match self.whnf(cur_term, &cur_expected) {
                    Ok(v) => v,
                    Err(e) => break Some(Err(e)),
                },
            };
            let ValueKind::Pi(expected_domain, expected_body) = expected_pi.as_ref() else {
                if pushed == 0 {
                    break None;
                }
                let inferred = match self.infer(cur_term) {
                    Ok(v) => v,
                    Err(e) => break Some(Err(e)),
                };
                break Some(self.require_equal(cur_term, &inferred, &expected_pi));
            };

            let domain_value = if let Some((ref ld_id, ref ld_val)) = last_domain
                && *ld_id == cur_domain
            {
                ld_val.clone()
            } else {
                if let Err(e) = self.infer_sort(cur_domain) {
                    break Some(Err(e));
                }
                let dv = match self.eval(cur_domain) {
                    Ok(v) => v,
                    Err(e) => break Some(Err(e)),
                };
                if self.kernel.is_closed(cur_domain) {
                    last_domain = Some((cur_domain, dv.clone()));
                }
                dv
            };

            if let Err(e) = self.require_equal(cur_domain, &domain_value, expected_domain) {
                break Some(Err(e));
            }

            let var = self.fresh_var(self.locals.len());
            let eb_body = expected_body.body();
            let next_expected =
                if self.kernel.is_closed(eb_body) && expected_body.has_no_universes() {
                    if let Some(&Term::Pi {
                        domain: pi_dom,
                        codomain: pi_cod,
                    }) = self.kernel.term(eb_body)
                        && self.kernel.is_closed(pi_dom)
                    {
                        let next_dom = match self.eval(pi_dom) {
                            Ok(v) => v,
                            Err(e) => break Some(Err(e)),
                        };
                        Rc::new(ValueKind::Pi(
                            next_dom,
                            Closure::new(pi_cod, &Env::default(), &None),
                        ))
                    } else {
                        match self.eval(eb_body) {
                            Ok(v) => v,
                            Err(e) => break Some(Err(e)),
                        }
                    }
                } else {
                    match self.apply(cur_term, expected_body, var.clone()) {
                        Ok(v) => v,
                        Err(e) => break Some(Err(e)),
                    }
                };

            self.local_types.push(domain_value.clone());
            self.locals.push(Local {
                annotation: cur_domain,
                ty: domain_value,
            });
            self.env = self.env.push(var);
            pushed += 1;

            if let Some(&Term::Lam { domain, body }) = self.kernel.term(cur_body) {
                cur_term = cur_body;
                cur_domain = domain;
                cur_body = body;
                cur_expected = next_expected;
                continue;
            }
            break Some(self.check(cur_body, &next_expected));
        };

        self.locals.truncate(base_len);
        self.local_types.truncate(base_len);
        self.env = saved_env;
        res
    }

    fn with_let<T>(
        &mut self,
        annotation: TermId,
        value: TermId,
        body: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.infer_sort(annotation)?;
        let ty = self.eval(annotation)?;
        self.check(value, &ty)?;
        let value = self.eval(value)?;
        self.with_local(annotation, ty, value, body)
    }

    /// Opens a binder of type `ty` (a fresh variable), for walking telescopes.
    pub(crate) fn push_local(&mut self, annotation: TermId, ty: Value) {
        let var = self.fresh_var(self.locals.len());
        self.local_types.push(ty.clone());
        self.locals.push(Local { annotation, ty });
        self.env = self.env.push(var);
    }

    pub(crate) fn kernel(&self) -> &Kernel {
        self.kernel
    }

    fn with_local<T>(
        &mut self,
        annotation: TermId,
        ty: Value,
        value: Value,
        body: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.local_types.push(ty.clone());
        self.locals.push(Local { annotation, ty });
        let outer = core::mem::take(&mut self.env);
        self.env = outer.push(value);
        let result = body(self);
        self.env = outer;
        self.locals.pop();
        self.local_types.pop();
        result
    }

    /// A term denoting `ty` in the current scope, to be closed over `self.env`.
    ///
    /// Reading the value back would rebuild the whole type at every binder,
    /// which makes inferring `n` nested lambdas quadratic. When `ty` is a
    /// product whose codomain closure was built in this very scope (same
    /// environment, no universe instantiation), its codomain term is already
    /// valid here and is reused; only the domain is read back. The result is
    /// only ever evaluated in `self.env` again — never quoted on its own — so
    /// let-bound variables it may mention stay bound.
    fn type_in_scope(&mut self, term: TermId, ty: &Value) -> Result<TermId, Error> {
        let forced;
        let ty = match ty.as_ref() {
            ValueKind::Lazy(_) => {
                forced = self.force(term, ty)?;
                &forced
            }
            _ => ty,
        };
        if let ValueKind::Pi(domain, codomain) = ty.as_ref()
            && let Some(body) = codomain.body_in(&self.env)
        {
            let binders = self.locals.len();
            let domain = self.quote(term, domain, binders)?;
            return Ok(self.kernel.alloc(Term::Pi {
                domain,
                codomain: body,
            }));
        }
        let binders = self.locals.len();
        self.quote(term, ty, binders)
    }

    // NbE wrappers: a depth failure becomes an error that points at `term`.

    fn force(&self, term: TermId, value: &Value) -> Result<Value, Error> {
        self.kernel
            .force(value)
            .map_err(|TooDeep| self.too_deep(term))
    }

    /// The value with definitions at its head unfolded (see `Kernel::whnf`).
    fn whnf(&self, term: TermId, value: &Value) -> Result<Value, Error> {
        self.kernel
            .whnf(value)
            .map_err(|TooDeep| self.too_deep(term))
    }

    pub(crate) fn eval(&self, term: TermId) -> Result<Value, Error> {
        // A closed term evaluates to the same value in every environment.
        let closed = self.kernel.is_closed(term);
        if closed && let Some(Some(value)) = self.closed_values.borrow().get(term.index) {
            return Ok(value.clone());
        }
        let value = self
            .kernel
            .eval(term, &self.env, &None)
            .map_err(|TooDeep| self.too_deep(term))?;
        if closed {
            let mut cache = self.closed_values.borrow_mut();
            if cache.len() <= term.index {
                cache.resize(term.index + 1, None);
            }
            cache[term.index] = Some(value.clone());
        }
        Ok(value)
    }

    fn apply(&self, term: TermId, closure: &Closure, argument: Value) -> Result<Value, Error> {
        closure
            .apply(self.kernel, argument)
            .map_err(|TooDeep| self.too_deep(term))
    }

    fn quote(&mut self, term: TermId, value: &Value, binders: usize) -> Result<TermId, Error> {
        match self.kernel.quote(value, binders) {
            Ok(quoted) => Ok(quoted),
            Err(TooDeep) => Err(self.too_deep(term)),
        }
    }

    pub(crate) fn convert(&self, term: TermId, left: &Value, right: &Value) -> Result<bool, Error> {
        self.kernel
            .convert(&mut Types::new(&self.local_types), left, right)
            .map_err(|TooDeep| self.too_deep(term))
    }

    fn check_level(&self, term: TermId, level: &Level) -> Result<(), Error> {
        match level.unbound_param(self.universe_params) {
            Some(index) => Err(self.error(term, ErrorKind::UnboundUniverse(index))),
            None => Ok(()),
        }
    }

    fn require_equal(
        &mut self,
        term: TermId,
        found: &Value,
        expected: &Value,
    ) -> Result<(), Error> {
        if Rc::ptr_eq(found, expected) || self.convert(term, found, expected)? {
            return Ok(());
        }
        let expected = self.describe(expected);
        let found = self.describe(found);
        Err(self.error(term, ErrorKind::TypeMismatch { expected, found }))
    }

    /// Readable form of a value for an error message. Reading back may itself
    /// hit the depth bound, which must not mask the original error.
    fn describe(&mut self, value: &Value) -> String {
        match self.kernel.quote(value, self.locals.len()) {
            Ok(term) => self.kernel.display_term(term).to_string(),
            Err(TooDeep) => "<term too deep to display>".to_string(),
        }
    }

    fn too_deep(&self, term: TermId) -> Error {
        self.error(
            term,
            ErrorKind::DepthExceeded {
                stack_budget: self.kernel.stack_budget,
                max_depth: self.kernel.max_depth,
            },
        )
    }

    fn error(&self, term: TermId, kind: ErrorKind) -> Error {
        let context = self
            .locals
            .iter()
            .map(|local| self.kernel.display_term(local.annotation).to_string())
            .collect();
        Error {
            term,
            kind,
            context,
        }
    }
}
