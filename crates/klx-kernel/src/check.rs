use alloc::{rc::Rc, string::ToString, vec::Vec};

use crate::{
    Error, ErrorKind, Kernel, Level, Term, TermId,
    nbe::{Closure, Value, ValueKind, fresh},
};

pub(crate) struct Checker<'a> {
    kernel: &'a mut Kernel,
    universe_params: usize,
    locals: Vec<Local>,
    env: Vec<Value>,
}

struct Local {
    annotation: TermId,
    ty: Value,
}

impl<'a> Checker<'a> {
    pub(crate) fn new(kernel: &'a mut Kernel, universe_params: usize) -> Self {
        Self {
            kernel,
            universe_params,
            locals: Vec::new(),
            env: Vec::new(),
        }
    }

    pub(crate) fn infer_closed(&mut self, term: TermId) -> Result<TermId, Error> {
        let ty = self.infer(term)?;
        Ok(self.kernel.quote(&ty, 0))
    }

    pub(crate) fn check_closed(&mut self, term: TermId, ty: TermId) -> Result<(), Error> {
        self.infer_sort(ty)?;
        self.check(term, &self.eval(ty))
    }

    pub(crate) fn normalize(&mut self, term: TermId) -> Result<TermId, Error> {
        self.infer(term)?;
        Ok(self.kernel.quote(&self.eval(term), 0))
    }

    pub(crate) fn definitionally_equal(
        &mut self,
        left: TermId,
        right: TermId,
    ) -> Result<bool, Error> {
        let left_ty = self.infer(left)?;
        let right_ty = self.infer(right)?;
        Ok(self.kernel.convert(&left_ty, &right_ty, 0)
            && self.kernel.convert(&self.eval(left), &self.eval(right), 0))
    }

    pub(crate) fn infer_sort(&mut self, term: TermId) -> Result<Level, Error> {
        let ty = self.infer(term)?;
        match ty.as_ref() {
            ValueKind::Sort(level) => Ok(level.clone()),
            _ => {
                let found = self.describe(&ty);
                Err(self.error(term, ErrorKind::ExpectedSort { found }))
            }
        }
    }

    fn infer(&mut self, term: TermId) -> Result<Value, Error> {
        let syntax = self
            .kernel
            .term(term)
            .cloned()
            .ok_or_else(|| self.error(term, ErrorKind::ForeignTerm))?;
        match syntax {
            Term::Var(index) => self
                .locals
                .iter()
                .rev()
                .nth(index)
                .map(|local| local.ty.clone())
                .ok_or_else(|| self.error(term, ErrorKind::UnboundVariable(index))),
            Term::Sort(level) => {
                self.check_level(term, &level)?;
                Ok(Rc::new(ValueKind::Sort(level.succ())))
            }
            Term::Pi { domain, codomain } => {
                let domain_level = self.infer_sort(domain)?;
                let var = fresh(self.locals.len());
                let codomain_level =
                    self.with_local(domain, self.eval(domain), var, |checker| {
                        checker.infer_sort(codomain)
                    })?;
                Ok(Rc::new(ValueKind::Sort(domain_level.imax(codomain_level))))
            }
            Term::Lam { domain, body } => {
                self.infer_sort(domain)?;
                let domain_value = self.eval(domain);
                let var = fresh(self.locals.len());
                let codomain = self.with_local(domain, domain_value.clone(), var, |checker| {
                    let body_ty = checker.infer(body)?;
                    Ok(checker.kernel.quote(&body_ty, checker.locals.len()))
                })?;
                Ok(Rc::new(ValueKind::Pi(
                    domain_value,
                    Closure::new(codomain, &self.env, &None),
                )))
            }
            Term::App { function, argument } => {
                let function_ty = self.infer(function)?;
                let ValueKind::Pi(domain, codomain) = function_ty.as_ref() else {
                    let found = self.describe(&function_ty);
                    return Err(self.error(function, ErrorKind::ExpectedFunction { found }));
                };
                self.check(argument, domain)?;
                Ok(codomain.apply(self.kernel, self.eval(argument)))
            }
            Term::Let { ty, value, body } => {
                self.with_let(ty, value, |checker| checker.infer(body))
            }
            Term::Const { name, levels } => {
                let decl =
                    self.kernel.globals.get(&name).ok_or_else(|| {
                        self.error(term, ErrorKind::UnknownConstant(name.clone()))
                    })?;
                if levels.len() != decl.universe_params {
                    return Err(self.error(
                        term,
                        ErrorKind::UniverseArity {
                            name,
                            expected: decl.universe_params,
                            found: levels.len(),
                        },
                    ));
                }
                for level in &levels {
                    self.check_level(term, level)?;
                }
                Ok(self.kernel.eval(decl.ty, &[], &Some(levels.into())))
            }
        }
    }

    fn check(&mut self, term: TermId, expected: &Value) -> Result<(), Error> {
        match self.kernel.term(term).cloned() {
            Some(Term::Lam { domain, body }) => {
                if let ValueKind::Pi(expected_domain, expected_body) = expected.as_ref() {
                    self.infer_sort(domain)?;
                    let domain_value = self.eval(domain);
                    self.require_equal(domain, &domain_value, expected_domain)?;
                    let var = fresh(self.locals.len());
                    let body_ty = expected_body.apply(self.kernel, var.clone());
                    return self.with_local(domain, domain_value, var, |checker| {
                        checker.check(body, &body_ty)
                    });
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

    fn with_let<T>(
        &mut self,
        annotation: TermId,
        value: TermId,
        body: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.infer_sort(annotation)?;
        let ty = self.eval(annotation);
        self.check(value, &ty)?;
        self.with_local(annotation, ty, self.eval(value), body)
    }

    fn with_local<T>(
        &mut self,
        annotation: TermId,
        ty: Value,
        value: Value,
        body: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.locals.push(Local { annotation, ty });
        self.env.push(value);
        let result = body(self);
        self.env.pop();
        self.locals.pop();
        result
    }

    fn eval(&self, term: TermId) -> Value {
        self.kernel.eval(term, &self.env, &None)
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
        if self.kernel.convert(found, expected, self.locals.len()) {
            return Ok(());
        }
        let expected = self.describe(expected);
        let found = self.describe(found);
        Err(self.error(term, ErrorKind::TypeMismatch { expected, found }))
    }

    fn describe(&mut self, value: &Value) -> alloc::string::String {
        let term = self.kernel.quote(value, self.locals.len());
        self.kernel.display_term(term).to_string()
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
