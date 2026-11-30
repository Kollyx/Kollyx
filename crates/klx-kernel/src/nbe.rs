use alloc::{rc::Rc, string::String};
use core::cell::OnceCell;

use crate::{Kernel, Level, Term, TermId};

pub(crate) type Value = Rc<ValueKind>;
pub(crate) type Universes = Option<Rc<[Level]>>;

pub(crate) enum ValueKind {
    Sort(Level),
    Pi(Value, Closure),
    Lam(Value, Closure),
    Neutral(Rc<Neutral>),
    /// The value of `term` in `env`, computed on first use and then cached.
    /// Only ever produced by [`lazy`] and consumed through [`Kernel::force`],
    /// which never returns this variant.
    Lazy(Lazy),
}

pub(crate) struct Lazy {
    term: TermId,
    env: Env,
    value: OnceCell<Value>,
}

/// A deferred evaluation of an already checked `term` in `env`. Forcing it is
/// exactly `eval(term, env)`, so laziness changes cost, never results.
pub(crate) fn lazy(term: TermId, env: &Env) -> Value {
    Rc::new(ValueKind::Lazy(Lazy {
        term,
        env: env.clone(),
        value: OnceCell::new(),
    }))
}

pub(crate) enum Neutral {
    Var(usize),
    Const { name: String, levels: Rc<[Level]> },
    App(Rc<Neutral>, Value),
}

pub(crate) struct Closure {
    env: Env,
    universes: Universes,
    body: TermId,
}

/// Values of the variables in scope, innermost first. Persistent: extending or
/// sharing an environment is O(1), so closures capture it without copying —
/// copying made each closure application cost O(scope depth).
#[derive(Clone, Default)]
pub(crate) struct Env {
    head: Option<Rc<EnvNode>>,
}

struct EnvNode {
    value: Value,
    next: Option<Rc<EnvNode>>,
}

impl Env {
    pub(crate) fn push(&self, value: Value) -> Self {
        Self {
            head: Some(Rc::new(EnvNode {
                value,
                next: self.head.clone(),
            })),
        }
    }

    /// Identity of the shared environment (both empty, or the same node).
    fn same_as(&self, other: &Self) -> bool {
        match (&self.head, &other.head) {
            (None, None) => true,
            (Some(left), Some(right)) => Rc::ptr_eq(left, right),
            _ => false,
        }
    }

    /// The value of de Bruijn index `index` (zero is the innermost binder).
    fn get(&self, index: usize) -> &Value {
        let mut node = self.head.as_deref();
        for _ in 0..index {
            node = node.and_then(|n| n.next.as_deref());
        }
        &node.expect("checked variable is in scope").value
    }
}

impl Drop for Env {
    /// Unlinks uniquely owned nodes iteratively; the default recursive drop
    /// would overflow the stack on long environments.
    fn drop(&mut self) {
        let mut next = self.head.take();
        while let Some(node) = next {
            match Rc::try_unwrap(node) {
                Ok(mut node) => next = node.next.take(),
                Err(_) => break,
            }
        }
    }
}

/// A kernel step would nest deeper than [`Kernel::max_depth`]. Every operation
/// that can recurse returns it instead of producing a partial result, so a
/// depth failure can never be mistaken for a successful check or conversion.
pub(crate) struct TooDeep;

impl Closure {
    pub(crate) fn new(body: TermId, env: &Env, universes: &Universes) -> Self {
        Self {
            env: env.clone(),
            universes: universes.clone(),
            body,
        }
    }

    /// The body term, if this closure captured exactly `env` (the same shared
    /// environment, not merely an equal one) without universe instantiation —
    /// i.e. the body is a term valid under `env` plus one binder.
    pub(crate) fn body_in(&self, env: &Env) -> Option<TermId> {
        (self.universes.is_none() && self.env.same_as(env)).then_some(self.body)
    }

    pub(crate) fn apply(&self, kernel: &Kernel, argument: Value) -> Result<Value, TooDeep> {
        kernel.eval(self.body, &self.env.push(argument), &self.universes)
    }
}

pub(crate) fn fresh(level: usize) -> Value {
    Rc::new(ValueKind::Neutral(Rc::new(Neutral::Var(level))))
}

impl Kernel {
    /// Counts one nested step; fails once the step bound or the stack budget is reached.
    pub(crate) fn enter(&self) -> Result<(), TooDeep> {
        let depth = self.depth.get();
        let used = crate::stack_position().abs_diff(self.stack_base.get());
        if depth >= self.max_depth || used > self.stack_budget {
            return Err(TooDeep);
        }
        self.depth.set(depth + 1);
        Ok(())
    }

    pub(crate) fn leave(&self) {
        self.depth.set(self.depth.get() - 1);
    }

    /// The value behind deferred evaluations; never returns a `Lazy` value.
    /// Every inspection of a value's shape goes through here.
    pub(crate) fn force(&self, value: &Value) -> Result<Value, TooDeep> {
        let ValueKind::Lazy(lazy) = value.as_ref() else {
            return Ok(value.clone());
        };
        if let Some(done) = lazy.value.get() {
            return Ok(done.clone());
        }
        // Checked lazies are only created with no universe instantiation.
        let evaluated = self.eval(lazy.term, &lazy.env, &None)?;
        let forced = self.force(&evaluated)?;
        Ok(lazy.value.get_or_init(|| forced).clone())
    }

    /// The caller has already checked the term and supplied its lexical environment.
    pub(crate) fn eval(
        &self,
        term: TermId,
        env: &Env,
        universes: &Universes,
    ) -> Result<Value, TooDeep> {
        self.enter()?;
        let result = self.eval_step(term, env, universes);
        self.leave();
        result
    }

    fn eval_step(&self, term: TermId, env: &Env, universes: &Universes) -> Result<Value, TooDeep> {
        Ok(match self.checked_term(term) {
            Term::Var(index) => env.get(*index).clone(),
            Term::Sort(level) => Rc::new(ValueKind::Sort(level.instantiate(universes.as_deref()))),
            Term::Pi { domain, codomain } => Rc::new(ValueKind::Pi(
                self.eval(*domain, env, universes)?,
                Closure::new(*codomain, env, universes),
            )),
            Term::Lam { domain, body } => Rc::new(ValueKind::Lam(
                self.eval(*domain, env, universes)?,
                Closure::new(*body, env, universes),
            )),
            Term::App { function, argument } => {
                let function = self.eval(*function, env, universes)?;
                let function = self.force(&function)?;
                let argument = self.eval(*argument, env, universes)?;
                match function.as_ref() {
                    ValueKind::Lam(_, closure) => closure.apply(self, argument)?,
                    ValueKind::Neutral(head) => Rc::new(ValueKind::Neutral(Rc::new(Neutral::App(
                        head.clone(),
                        argument,
                    )))),
                    _ => unreachable!("checked application has a function at its head"),
                }
            }
            Term::Let { value, body, .. } => {
                let value = self.eval(*value, env, universes)?;
                let env = env.push(value);
                self.eval(*body, &env, universes)?
            }
            Term::Const { name, levels } => {
                let levels = instantiate(levels, universes);
                match self.globals[name].body {
                    Some(body) => self.eval(body, &Env::default(), &Some(levels))?,
                    None => Rc::new(ValueKind::Neutral(Rc::new(Neutral::Const {
                        name: name.clone(),
                        levels,
                    }))),
                }
            }
        })
    }

    /// Reads values back into syntax, converting de Bruijn levels to indices.
    pub(crate) fn quote(&mut self, value: &Value, binders: usize) -> Result<TermId, TooDeep> {
        self.enter()?;
        let result = self.quote_step(value, binders);
        self.leave();
        result
    }

    fn quote_step(&mut self, value: &Value, binders: usize) -> Result<TermId, TooDeep> {
        let value = self.force(value)?;
        let term = match value.as_ref() {
            ValueKind::Sort(level) => Term::Sort(level.clone()),
            ValueKind::Pi(domain, codomain) => {
                let body = codomain.apply(self, fresh(binders))?;
                Term::Pi {
                    domain: self.quote(domain, binders)?,
                    codomain: self.quote(&body, binders + 1)?,
                }
            }
            ValueKind::Lam(domain, body) => {
                let body = body.apply(self, fresh(binders))?;
                Term::Lam {
                    domain: self.quote(domain, binders)?,
                    body: self.quote(&body, binders + 1)?,
                }
            }
            ValueKind::Neutral(neutral) => return self.quote_neutral(neutral, binders),
            ValueKind::Lazy(_) => unreachable!("forced values are never lazy"),
        };
        Ok(self.alloc(term))
    }

    fn quote_neutral(&mut self, neutral: &Neutral, binders: usize) -> Result<TermId, TooDeep> {
        self.enter()?;
        let result = self.quote_neutral_step(neutral, binders);
        self.leave();
        result
    }

    fn quote_neutral_step(&mut self, neutral: &Neutral, binders: usize) -> Result<TermId, TooDeep> {
        let term = match neutral {
            Neutral::Var(level) => Term::Var(binders - 1 - level),
            Neutral::Const { name, levels } => Term::Const {
                name: name.clone(),
                levels: levels.to_vec(),
            },
            Neutral::App(head, argument) => Term::App {
                function: self.quote_neutral(head, binders)?,
                argument: self.quote(argument, binders)?,
            },
        };
        Ok(self.alloc(term))
    }

    pub(crate) fn convert(
        &self,
        left: &Value,
        right: &Value,
        binders: usize,
    ) -> Result<bool, TooDeep> {
        if Rc::ptr_eq(left, right) {
            return Ok(true);
        }
        self.enter()?;
        let result = self.convert_step(left, right, binders);
        self.leave();
        result
    }

    fn convert_step(&self, left: &Value, right: &Value, binders: usize) -> Result<bool, TooDeep> {
        let (left, right) = (self.force(left)?, self.force(right)?);
        if Rc::ptr_eq(&left, &right) {
            return Ok(true);
        }
        match (left.as_ref(), right.as_ref()) {
            (ValueKind::Sort(left), ValueKind::Sort(right)) => Ok(left.equivalent(right)),
            (ValueKind::Pi(left_domain, left_body), ValueKind::Pi(right_domain, right_body))
            | (ValueKind::Lam(left_domain, left_body), ValueKind::Lam(right_domain, right_body)) => {
                if !self.convert(left_domain, right_domain, binders)? {
                    return Ok(false);
                }
                let var = fresh(binders);
                let left = left_body.apply(self, var.clone())?;
                let right = right_body.apply(self, var)?;
                self.convert(&left, &right, binders + 1)
            }
            (ValueKind::Neutral(left), ValueKind::Neutral(right)) => {
                self.convert_neutral(left, right, binders)
            }
            _ => Ok(false),
        }
    }

    fn convert_neutral(
        &self,
        left: &Neutral,
        right: &Neutral,
        binders: usize,
    ) -> Result<bool, TooDeep> {
        self.enter()?;
        let result = self.convert_neutral_step(left, right, binders);
        self.leave();
        result
    }

    fn convert_neutral_step(
        &self,
        left: &Neutral,
        right: &Neutral,
        binders: usize,
    ) -> Result<bool, TooDeep> {
        Ok(match (left, right) {
            (Neutral::Var(left), Neutral::Var(right)) => left == right,
            (
                Neutral::Const {
                    name: left,
                    levels: left_levels,
                },
                Neutral::Const {
                    name: right,
                    levels: right_levels,
                },
            ) => {
                left == right
                    && left_levels.len() == right_levels.len()
                    && left_levels
                        .iter()
                        .zip(right_levels.iter())
                        .all(|(left, right)| left.equivalent(right))
            }
            (Neutral::App(left_head, left_arg), Neutral::App(right_head, right_arg)) => {
                self.convert_neutral(left_head, right_head, binders)?
                    && self.convert(left_arg, right_arg, binders)?
            }
            _ => false,
        })
    }
}

fn instantiate(levels: &[Level], universes: &Universes) -> Rc<[Level]> {
    levels
        .iter()
        .map(|level| level.instantiate(universes.as_deref()))
        .collect()
}
