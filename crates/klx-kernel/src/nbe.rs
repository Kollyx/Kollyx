use alloc::{rc::Rc, string::String, vec::Vec};

use crate::{Kernel, Level, Term, TermId};

pub(crate) type Value = Rc<ValueKind>;
pub(crate) type Universes = Option<Rc<[Level]>>;

pub(crate) enum ValueKind {
    Sort(Level),
    Pi(Value, Closure),
    Lam(Value, Closure),
    Neutral(Rc<Neutral>),
}

pub(crate) enum Neutral {
    Var(usize),
    Const { name: String, levels: Rc<[Level]> },
    App(Rc<Neutral>, Value),
}

pub(crate) struct Closure {
    env: Vec<Value>,
    universes: Universes,
    body: TermId,
}

impl Closure {
    pub(crate) fn new(body: TermId, env: &[Value], universes: &Universes) -> Self {
        Self {
            env: env.to_vec(),
            universes: universes.clone(),
            body,
        }
    }

    pub(crate) fn apply(&self, kernel: &Kernel, argument: Value) -> Value {
        let mut env = self.env.clone();
        env.push(argument);
        kernel.eval(self.body, &env, &self.universes)
    }
}

pub(crate) fn fresh(level: usize) -> Value {
    Rc::new(ValueKind::Neutral(Rc::new(Neutral::Var(level))))
}

impl Kernel {
    /// The caller has already checked the term and supplied its lexical environment.
    pub(crate) fn eval(&self, term: TermId, env: &[Value], universes: &Universes) -> Value {
        match self.checked_term(term) {
            Term::Var(index) => env[env.len() - 1 - index].clone(),
            Term::Sort(level) => Rc::new(ValueKind::Sort(level.instantiate(universes.as_deref()))),
            Term::Pi { domain, codomain } => Rc::new(ValueKind::Pi(
                self.eval(*domain, env, universes),
                Closure::new(*codomain, env, universes),
            )),
            Term::Lam { domain, body } => Rc::new(ValueKind::Lam(
                self.eval(*domain, env, universes),
                Closure::new(*body, env, universes),
            )),
            Term::App { function, argument } => {
                let function = self.eval(*function, env, universes);
                let argument = self.eval(*argument, env, universes);
                match function.as_ref() {
                    ValueKind::Lam(_, closure) => closure.apply(self, argument),
                    ValueKind::Neutral(head) => Rc::new(ValueKind::Neutral(Rc::new(Neutral::App(
                        head.clone(),
                        argument,
                    )))),
                    _ => unreachable!("checked application has a function at its head"),
                }
            }
            Term::Let { value, body, .. } => {
                let value = self.eval(*value, env, universes);
                let mut env = env.to_vec();
                env.push(value);
                self.eval(*body, &env, universes)
            }
            Term::Const { name, levels } => {
                let levels = instantiate(levels, universes);
                match self.globals[name].body {
                    Some(body) => self.eval(body, &[], &Some(levels)),
                    None => Rc::new(ValueKind::Neutral(Rc::new(Neutral::Const {
                        name: name.clone(),
                        levels,
                    }))),
                }
            }
        }
    }

    /// Reads values back into syntax, converting de Bruijn levels to indices.
    pub(crate) fn quote(&mut self, value: &Value, depth: usize) -> TermId {
        let term = match value.as_ref() {
            ValueKind::Sort(level) => Term::Sort(level.clone()),
            ValueKind::Pi(domain, codomain) => Term::Pi {
                domain: self.quote(domain, depth),
                codomain: self.quote(&codomain.apply(self, fresh(depth)), depth + 1),
            },
            ValueKind::Lam(domain, body) => Term::Lam {
                domain: self.quote(domain, depth),
                body: self.quote(&body.apply(self, fresh(depth)), depth + 1),
            },
            ValueKind::Neutral(neutral) => return self.quote_neutral(neutral, depth),
        };
        self.alloc(term)
    }

    fn quote_neutral(&mut self, neutral: &Neutral, depth: usize) -> TermId {
        let term = match neutral {
            Neutral::Var(level) => Term::Var(depth - 1 - level),
            Neutral::Const { name, levels } => Term::Const {
                name: name.clone(),
                levels: levels.to_vec(),
            },
            Neutral::App(head, argument) => Term::App {
                function: self.quote_neutral(head, depth),
                argument: self.quote(argument, depth),
            },
        };
        self.alloc(term)
    }

    pub(crate) fn convert(&self, left: &Value, right: &Value, depth: usize) -> bool {
        if Rc::ptr_eq(left, right) {
            return true;
        }
        match (left.as_ref(), right.as_ref()) {
            (ValueKind::Sort(left), ValueKind::Sort(right)) => left.equivalent(right),
            (ValueKind::Pi(left_domain, left_body), ValueKind::Pi(right_domain, right_body))
            | (ValueKind::Lam(left_domain, left_body), ValueKind::Lam(right_domain, right_body)) => {
                if !self.convert(left_domain, right_domain, depth) {
                    return false;
                }
                let var = fresh(depth);
                let left = left_body.apply(self, var.clone());
                let right = right_body.apply(self, var);
                self.convert(&left, &right, depth + 1)
            }
            (ValueKind::Neutral(left), ValueKind::Neutral(right)) => {
                self.convert_neutral(left, right, depth)
            }
            _ => false,
        }
    }

    fn convert_neutral(&self, left: &Neutral, right: &Neutral, depth: usize) -> bool {
        match (left, right) {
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
                self.convert_neutral(left_head, right_head, depth)
                    && self.convert(left_arg, right_arg, depth)
            }
            _ => false,
        }
    }
}

fn instantiate(levels: &[Level], universes: &Universes) -> Rc<[Level]> {
    levels
        .iter()
        .map(|level| level.instantiate(universes.as_deref()))
        .collect()
}
