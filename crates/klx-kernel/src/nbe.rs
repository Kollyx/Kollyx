use alloc::{rc::Rc, string::String, vec::Vec};
use core::cell::OnceCell;

use crate::{Kernel, Level, Term, TermId};

pub(crate) type Value = Rc<ValueKind>;
pub(crate) type Universes = Option<Rc<[Level]>>;

pub(crate) enum ValueKind {
    Sort(Level),
    Pi(Value, Closure),
    Lam(Value, Closure),
    Neutral(Rc<Neutral>),
    /// A natural number literal (`Nat.succ` applied `n` times to `Nat.zero`).
    Lit(u128),
    /// The value of `term` in `env`, computed on first use and then cached.
    /// Only ever produced by [`lazy`] and consumed through [`Kernel::force`],
    /// which never returns this variant.
    Lazy(Lazy),
}

pub(crate) struct Lazy {
    thunk: Thunk,
    value: OnceCell<Value>,
}

enum Thunk {
    /// `eval(term, env)` of an already checked term.
    Eval { term: TermId, env: Env },
    /// A recursor applied to all its arguments: an induction hypothesis built
    /// by ι-reduction, reduced only if the case actually uses it.
    Recursor {
        name: String,
        levels: Rc<[Level]>,
        args: Vec<Value>,
    },
}

/// A deferred evaluation of an already checked `term` in `env`. Forcing it is
/// exactly `eval(term, env)`, so laziness changes cost, never results.
pub(crate) fn lazy(term: TermId, env: &Env) -> Value {
    Rc::new(ValueKind::Lazy(Lazy {
        thunk: Thunk::Eval {
            term,
            env: env.clone(),
        },
        value: OnceCell::new(),
    }))
}

/// A deferred `name.{levels} args…` (a recursor application).
pub(crate) fn lazy_recursor(name: &str, levels: &Rc<[Level]>, args: Vec<Value>) -> Value {
    Rc::new(ValueKind::Lazy(Lazy {
        thunk: Thunk::Recursor {
            name: name.into(),
            levels: levels.clone(),
            args,
        },
        value: OnceCell::new(),
    }))
}

pub(crate) fn neutral(neutral: Rc<Neutral>) -> Value {
    Rc::new(ValueKind::Neutral(neutral))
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

    pub(crate) fn body(&self) -> TermId {
        self.body
    }

    pub(crate) fn has_no_universes(&self) -> bool {
        self.universes.is_none()
    }

    pub(crate) fn env_var(&self, outer_index: usize) -> &Value {
        self.env.get(outer_index)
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
        if depth >= self.max_depth {
            return Err(TooDeep);
        }
        if (depth & 15) == 0 {
            let used = crate::stack_position().abs_diff(self.stack_base.get());
            if used > self.stack_budget {
                return Err(TooDeep);
            }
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
        let evaluated = match &lazy.thunk {
            // Checked lazies are only created with no universe instantiation.
            Thunk::Eval { term, env } => self.eval(*term, env, &None)?,
            Thunk::Recursor { name, levels, args } => {
                let mut value = neutral(Rc::new(Neutral::Const {
                    name: name.clone(),
                    levels: levels.clone(),
                }));
                for arg in args {
                    value = self.apply_value(&value, arg.clone())?;
                }
                value
            }
        };
        let forced = self.force(&evaluated)?;
        Ok(lazy.value.get_or_init(|| forced).clone())
    }

    /// The height of the definition at the head of `value`, if it is a folded
    /// definition applied to arguments.
    fn delta_height(&self, value: &Value) -> Option<usize> {
        let ValueKind::Neutral(neutral) = value.as_ref() else {
            return None;
        };
        let decl = self.globals.get(head_name(neutral)?)?;
        decl.transparent_body().map(|_| decl.height)
    }

    /// One δ-step: the definition at the head replaced by its body, applied to
    /// the arguments. `None` when the head is not a definition.
    pub(crate) fn unfold_definition(&self, value: &Value) -> Result<Option<Value>, TooDeep> {
        let ValueKind::Neutral(neutral) = value.as_ref() else {
            return Ok(None);
        };
        let Some((name, levels, args)) = crate::inductive::spine_of(neutral) else {
            return Ok(None);
        };
        let Some(body) = self.globals.get(name).and_then(|d| d.transparent_body()) else {
            return Ok(None);
        };
        let universes = (!levels.is_empty()).then(|| levels.clone());
        let mut result = self.eval(body, &Env::default(), &universes)?;
        for arg in args {
            result = self.apply_value(&result, arg)?;
        }
        Ok(Some(result))
    }

    /// Weak head normal form: definitions at the head are unfolded until a
    /// λ, Π, sort, literal, constructor, variable, or other stuck head shows.
    /// Iterative, so long chains of definitions use no stack.
    pub(crate) fn whnf(&self, value: &Value) -> Result<Value, TooDeep> {
        let mut value = self.force(value)?;
        while let Some(unfolded) = self.unfold_definition(&value)? {
            value = self.force(&unfolded)?;
        }
        Ok(value)
    }

    /// Applies a function value to an argument (β for λ, otherwise a stuck
    /// application that ι-reduces when it completes a recursor call).
    pub(crate) fn apply_value(&self, function: &Value, argument: Value) -> Result<Value, TooDeep> {
        let function = self.force(function)?;
        match function.as_ref() {
            ValueKind::Lam(_, closure) => closure.apply(self, argument),
            ValueKind::Neutral(head) => self.apply_neutral(head.clone(), argument),
            _ => unreachable!("checked application has a function at its head"),
        }
    }

    fn apply_neutral(&self, head: Rc<Neutral>, argument: Value) -> Result<Value, TooDeep> {
        if self.nat_literals_available()
            && matches!(head.as_ref(), Neutral::Const { name, levels } if name == "Nat.succ" && levels.is_empty())
            && let ValueKind::Lit(n) = argument.as_ref()
            && let Some(next) = n.checked_add(1)
        {
            return Ok(Rc::new(ValueKind::Lit(next)));
        }
        let spine = Rc::new(Neutral::App(head, argument));
        if !self.nat_ops.is_empty()
            && let Some(reduced) = self.nat_reduce(&spine)?
        {
            return Ok(reduced);
        }
        if self.quotient
            && let Some(reduced) = self.quot_reduce(&spine)?
        {
            return Ok(reduced);
        }
        match self.iota(&spine)? {
            Some(reduced) => Ok(reduced),
            None => Ok(neutral(spine)),
        }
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
                let argument = self.eval(*argument, env, universes)?;
                self.apply_value(&function, argument)?
            }
            Term::Let { value, body, .. } => {
                let value = self.eval(*value, env, universes)?;
                let env = env.push(value);
                self.eval(*body, &env, universes)?
            }
            Term::NatLit(n) => Rc::new(ValueKind::Lit(*n)),
            // Definitions stay folded: `whnf` and conversion unfold them only
            // when they need to (lazy δ-reduction).
            Term::Const { name, levels } => Rc::new(ValueKind::Neutral(Rc::new(Neutral::Const {
                name: name.clone(),
                levels: instantiate(levels, universes),
            }))),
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
        let value = if self.deep_readback.get() {
            self.whnf(value)?
        } else {
            self.force(value)?
        };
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
            ValueKind::Lit(n) => Term::NatLit(*n),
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

    /// Definitional equality of two values of the same type, in a context
    /// whose variable types are `types` (by de Bruijn level).
    ///
    /// Besides β/δ/ζ (already done by evaluation) it applies η for functions
    /// (`f ≡ λ x. f x`) and definitional proof irrelevance (two proofs of the
    /// same proposition are equal). Both only ever add equalities between
    /// well-typed values of the same type.
    pub(crate) fn convert(
        &self,
        types: &mut Types<'_>,
        left: &Value,
        right: &Value,
    ) -> Result<bool, TooDeep> {
        if Rc::ptr_eq(left, right) {
            return Ok(true);
        }
        self.enter()?;
        let result = self.convert_step(types, left, right);
        self.leave();
        result
    }

    fn convert_step(
        &self,
        types: &mut Types<'_>,
        left: &Value,
        right: &Value,
    ) -> Result<bool, TooDeep> {
        let (left, right) = match self.lazy_delta(types, left, right)? {
            Delta::Decided(equal) => return Ok(equal),
            Delta::Compare(left, right) => (left, right),
        };
        match (left.as_ref(), right.as_ref()) {
            (ValueKind::Sort(left), ValueKind::Sort(right)) => Ok(left.equivalent(right)),
            (ValueKind::Pi(left_domain, left_body), ValueKind::Pi(right_domain, right_body))
            | (ValueKind::Lam(left_domain, left_body), ValueKind::Lam(right_domain, right_body)) => {
                if !self.convert(types, left_domain, right_domain)? {
                    return Ok(false);
                }
                let var = fresh(types.len());
                let left = left_body.apply(self, var.clone())?;
                let right = right_body.apply(self, var)?;
                types.under(left_domain.clone(), |types| {
                    self.convert(types, &left, &right)
                })
            }
            // η: a function equals the λ that applies it to its argument.
            (ValueKind::Lam(domain, body), ValueKind::Neutral(function))
            | (ValueKind::Neutral(function), ValueKind::Lam(domain, body)) => {
                let var = fresh(types.len());
                let applied_lam = body.apply(self, var.clone())?;
                // Applied as evaluation would: the application may now reduce
                // (a recursor or an accelerated operation receiving its last argument).
                let applied_function = self.apply_neutral(function.clone(), var)?;
                types.under(domain.clone(), |types| {
                    self.convert(types, &applied_lam, &applied_function)
                })
            }
            (ValueKind::Neutral(left), ValueKind::Neutral(right)) => Ok(self
                .convert_neutral(types, left, right)?
                || self.proofs_of_same_proposition(types, left, right)?),
            (ValueKind::Lit(left), ValueKind::Lit(right)) => Ok(left == right),
            // A literal is `Nat.succ` of the literal below it (or `Nat.zero`).
            (ValueKind::Lit(n), ValueKind::Neutral(other))
            | (ValueKind::Neutral(other), ValueKind::Lit(n)) => {
                let constructor = self.nat_constructor(*n);
                self.convert_neutral(types, &constructor, other)
            }
            _ => Ok(false),
        }
    }

    /// Lazy δ: compare folded definitions by name and arguments first, and
    /// otherwise unfold the later one (both when declared together), until
    /// neither side has a definition at its head. Kept out of `convert_step`
    /// so the frame of that recursive function stays small.
    #[inline(never)]
    fn lazy_delta(
        &self,
        types: &mut Types<'_>,
        left: &Value,
        right: &Value,
    ) -> Result<Delta, TooDeep> {
        let (mut left, mut right) = (self.force(left)?, self.force(right)?);
        loop {
            if Rc::ptr_eq(&left, &right) {
                return Ok(Delta::Decided(true));
            }
            let (left_height, right_height) = (self.delta_height(&left), self.delta_height(&right));
            if left_height.is_none() && right_height.is_none() {
                return Ok(Delta::Compare(left, right));
            }
            if let (ValueKind::Neutral(l), ValueKind::Neutral(r)) = (left.as_ref(), right.as_ref())
                && left_height.is_some()
                && same_head(l, r)
                && self.convert_neutral(types, l, r)?
            {
                return Ok(Delta::Decided(true));
            }
            let (unfold_left, unfold_right) = match (left_height, right_height) {
                (Some(l), Some(r)) => (l >= r, r >= l),
                (left_height, right_height) => (left_height.is_some(), right_height.is_some()),
            };
            if unfold_left {
                left = self.force(&self.unfold_definition(&left)?.expect("has a height"))?;
            }
            if unfold_right {
                right = self.force(&self.unfold_definition(&right)?.expect("has a height"))?;
            }
        }
    }

    fn convert_neutral(
        &self,
        types: &mut Types<'_>,
        left: &Neutral,
        right: &Neutral,
    ) -> Result<bool, TooDeep> {
        self.enter()?;
        let result = self.convert_neutral_step(types, left, right);
        self.leave();
        result
    }

    fn convert_neutral_step(
        &self,
        types: &mut Types<'_>,
        left: &Neutral,
        right: &Neutral,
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
                self.convert_neutral(types, left_head, right_head)?
                    && self.convert(types, left_arg, right_arg)?
            }
            _ => false,
        })
    }

    /// Proof irrelevance: two neutral values are equal when their type is a
    /// proposition and their types are equal. Tried only after structural
    /// comparison failed, so the common path pays nothing.
    fn proofs_of_same_proposition(
        &self,
        types: &mut Types<'_>,
        left: &Neutral,
        right: &Neutral,
    ) -> Result<bool, TooDeep> {
        let Some(left_ty) = self.neutral_type(types, left)? else {
            return Ok(false);
        };
        if !self.is_proposition(types, &left_ty)? {
            return Ok(false);
        }
        let Some(right_ty) = self.neutral_type(types, right)? else {
            return Ok(false);
        };
        self.convert(types, &left_ty, &right_ty)
    }

    /// The type of a neutral value, or `None` if it cannot be determined
    /// (which only disables proof irrelevance, never adds an equality).
    fn neutral_type(&self, types: &Types<'_>, neutral: &Neutral) -> Result<Option<Value>, TooDeep> {
        self.enter()?;
        let result = self.neutral_type_step(types, neutral);
        self.leave();
        result
    }

    fn neutral_type_step(
        &self,
        types: &Types<'_>,
        neutral: &Neutral,
    ) -> Result<Option<Value>, TooDeep> {
        Ok(match neutral {
            Neutral::Var(level) => types.get(*level).cloned(),
            Neutral::Const { name, levels } => match self.globals.get(name) {
                Some(decl) => {
                    let universes = (!levels.is_empty()).then(|| levels.clone());
                    Some(self.eval(decl.ty, &Env::default(), &universes)?)
                }
                None => None,
            },
            Neutral::App(head, argument) => {
                let Some(head_ty) = self.neutral_type(types, head)? else {
                    return Ok(None);
                };
                match self.whnf(&head_ty)?.as_ref() {
                    ValueKind::Pi(_, codomain) => Some(codomain.apply(self, argument.clone())?),
                    _ => None,
                }
            }
        })
    }

    /// Whether a type value is a proposition, i.e. its own type is `Prop`.
    fn is_proposition(&self, types: &mut Types<'_>, ty: &Value) -> Result<bool, TooDeep> {
        self.enter()?;
        let result = self.is_proposition_step(types, ty);
        self.leave();
        result
    }

    fn is_proposition_step(&self, types: &mut Types<'_>, ty: &Value) -> Result<bool, TooDeep> {
        let ty = self.whnf(ty)?;
        match ty.as_ref() {
            // `Sort u : Sort (u + 1)`, never `Prop`; a λ or a number is not a type.
            ValueKind::Sort(_) | ValueKind::Lam(..) | ValueKind::Lit(_) => Ok(false),
            // `Π x : A, B` is a proposition exactly when `B` is (impredicativity).
            ValueKind::Pi(domain, codomain) => {
                let body = codomain.apply(self, fresh(types.len()))?;
                types.under(domain.clone(), |types| self.is_proposition(types, &body))
            }
            ValueKind::Neutral(neutral) => match self.neutral_type(types, neutral)? {
                Some(sort) => Ok(matches!(
                    self.whnf(&sort)?.as_ref(),
                    ValueKind::Sort(level) if level.equivalent(&Level::Zero)
                )),
                None => Ok(false),
            },
            ValueKind::Lazy(_) => unreachable!("forced values are never lazy"),
        }
    }
}

/// Types of the variables in scope by de Bruijn level: the checker's locals,
/// followed by the binders opened during one conversion.
pub(crate) struct Types<'a> {
    base: &'a [Value],
    extra: Vec<Value>,
}

impl<'a> Types<'a> {
    pub(crate) fn new(base: &'a [Value]) -> Self {
        Self {
            base,
            extra: Vec::new(),
        }
    }

    fn len(&self) -> usize {
        self.base.len() + self.extra.len()
    }

    fn get(&self, level: usize) -> Option<&Value> {
        match level.checked_sub(self.base.len()) {
            None => self.base.get(level),
            Some(extra) => self.extra.get(extra),
        }
    }

    /// Runs `body` with one more variable of type `ty` in scope.
    fn under<T>(&mut self, ty: Value, body: impl FnOnce(&mut Self) -> T) -> T {
        self.extra.push(ty);
        let result = body(self);
        self.extra.pop();
        result
    }
}

/// Outcome of lazy δ: decided, or two values with no definition at the head.
pub(crate) enum Delta {
    Decided(bool),
    Compare(Value, Value),
}

/// The constant at the head of a stuck application, if any.
fn head_name(neutral: &Neutral) -> Option<&String> {
    let mut cursor = neutral;
    loop {
        match cursor {
            Neutral::App(head, _) => cursor = head,
            Neutral::Const { name, .. } => return Some(name),
            Neutral::Var(_) => return None,
        }
    }
}

/// Same head constant with the same number of arguments.
fn same_head(left: &Neutral, right: &Neutral) -> bool {
    fn arity(mut cursor: &Neutral) -> usize {
        let mut count = 0;
        while let Neutral::App(head, _) = cursor {
            count += 1;
            cursor = head;
        }
        count
    }
    head_name(left).is_some() && head_name(left) == head_name(right) && arity(left) == arity(right)
}

fn instantiate(levels: &[Level], universes: &Universes) -> Rc<[Level]> {
    levels
        .iter()
        .map(|level| level.instantiate(universes.as_deref()))
        .collect()
}
