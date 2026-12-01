//! Natural number literals and accelerated arithmetic.
//!
//! `Term::NatLit(n)` is the numeral `n` of the inductive `Nat`, available once
//! `Nat` is declared with exactly the shape `zero : Nat`, `succ : Nat → Nat`.
//! It is definitionally `Nat.succ` applied `n` times to `Nat.zero`: ι-reduction
//! and conversion unfold one `succ` from a literal when they need a
//! constructor, so literals change the cost of checking, never its results.
//!
//! A definition may also be registered as an accelerated operation with
//! [`Kernel::register_nat_op`]. The kernel accepts it only if the definition
//! is definitionally equal to a reference definition that the kernel builds
//! itself from `Nat.rec` (and `Bool.rec`), so its name cannot be bound to a
//! different function. From then on, the operation applied to two literals
//! computes in binary; applied to anything else, it unfolds as before.

use alloc::{rc::Rc, string::String, vec, vec::Vec};

use crate::{
    Error, ErrorKind, Kernel, Level, Term, TermId,
    check::Checker,
    nbe::{Neutral, TooDeep, Value, ValueKind, neutral},
};

/// An operation on natural numbers that the kernel computes in binary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NatOp {
    /// `m + n`, by recursion on `n`.
    Add,
    /// Truncated subtraction `m - n` (zero when `n ≥ m`), by recursion on `n`.
    Sub,
    /// `m * n`, by recursion on `n` with `(m * k) + m` in the successor case.
    Mul,
    /// `m ^ n`, by recursion on `n` with `(m ^ k) * m` in the successor case.
    Pow,
    /// `m ≤ n` as a `Bool`, by recursion on `m` producing a function of `n`.
    Leb,
    /// `m = n` as a `Bool`, as `if m ≤ n then n ≤ m else false`.
    Eqb,
    /// `m = n` as a `Bool`, by recursion on `m`, then on `n`.
    Beq,
    /// Euclidean division `m / n` (`m / 0 = 0`).
    Div,
    /// Euclidean remainder `m % n` (`m % 0 = m`).
    Mod,
}

impl NatOp {
    const ALL: [NatOp; 9] = [
        NatOp::Add,
        NatOp::Sub,
        NatOp::Mul,
        NatOp::Pow,
        NatOp::Leb,
        NatOp::Eqb,
        NatOp::Beq,
        NatOp::Div,
        NatOp::Mod,
    ];

    fn returns_bool(self) -> bool {
        matches!(self, NatOp::Leb | NatOp::Eqb | NatOp::Beq)
    }

    /// The operation on two numbers, or `None` when the result overflows.
    pub fn compute(self, m: u128, n: u128) -> Option<NatResult> {
        Some(match self {
            NatOp::Add => NatResult::Nat(m.checked_add(n)?),
            NatOp::Sub => NatResult::Nat(m.saturating_sub(n)),
            NatOp::Mul => NatResult::Nat(m.checked_mul(n)?),
            NatOp::Pow => NatResult::Nat(m.checked_pow(u32::try_from(n).ok()?)?),
            NatOp::Leb => NatResult::Bool(m <= n),
            NatOp::Eqb | NatOp::Beq => NatResult::Bool(m == n),
            NatOp::Div => NatResult::Nat(if n == 0 { 0 } else { m / n }),
            NatOp::Mod => NatResult::Nat(if n == 0 { m } else { m % n }),
        })
    }
}

/// The value of an accelerated operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NatResult {
    Nat(u128),
    Bool(bool),
}

impl Kernel {
    /// Whether `Nat` is declared as `data Nat { zero: Nat; succ(n: Nat): Nat; }`,
    /// so `Term::NatLit` has type `Nat`.
    pub fn nat_literals_available(&self) -> bool {
        if self.nat_ready.get() {
            return true;
        }
        let ready = self.has_enumeration_shape("Nat", &["Nat.zero", "Nat.succ"], &[0, 1])
            && self.constructor_type_is("Nat.zero", &[], "Nat")
            && self.constructor_type_is("Nat.succ", &["Nat"], "Nat");
        // Declarations are never removed, so a positive answer is final.
        self.nat_ready.set(ready);
        ready
    }

    fn bool_available(&self) -> bool {
        self.has_enumeration_shape("Bool", &["Bool.false", "Bool.true"], &[0, 0])
            && self.constructor_type_is("Bool.false", &[], "Bool")
            && self.constructor_type_is("Bool.true", &[], "Bool")
    }

    /// `name : Type` with no parameters or indices, and exactly these
    /// constructors, in order, with these numbers of fields.
    fn has_enumeration_shape(&self, name: &str, constructors: &[&str], fields: &[usize]) -> bool {
        let Some(decl) = self.globals.get(name) else {
            return false;
        };
        let Some(info) = self.inductives.get(name) else {
            return false;
        };
        let Some(rec) = self.recursors.get(&info.recursor) else {
            return false;
        };
        decl.universe_params == 0
            && self.checked_term(decl.ty) == &Term::Sort(Level::Zero.succ())
            && rec.num_params == 0
            && rec.num_indices == 0
            && rec.constructors.len() == constructors.len()
            && rec.constructors.iter().zip(constructors).zip(fields).all(
                |((found, expected), count)| {
                    found == expected
                        && self
                            .constructors
                            .get(found)
                            .is_some_and(|c| c.num_fields == *count)
                },
            )
    }

    /// The constructor's type is exactly `A₁ → … → Aₙ → result` with constant domains.
    fn constructor_type_is(&self, ctor: &str, domains: &[&str], result: &str) -> bool {
        let Some(decl) = self.globals.get(ctor) else {
            return false;
        };
        let mut cursor = decl.ty;
        for domain in domains {
            let Term::Pi {
                domain: found,
                codomain,
            } = self.checked_term(cursor)
            else {
                return false;
            };
            if !self.is_constant(*found, domain) {
                return false;
            }
            cursor = *codomain;
        }
        self.is_constant(cursor, result)
    }

    fn is_constant(&self, term: TermId, name: &str) -> bool {
        matches!(self.checked_term(term), Term::Const { name: found, levels } if found == name && levels.is_empty())
    }

    /// The operation `name` is registered as, if any.
    pub fn nat_op(&self, name: &str) -> Option<NatOp> {
        self.nat_ops.get(name).copied()
    }

    /// Registers the definition `name` as an accelerated operation and returns
    /// which one it is. The definition must have type `Nat → Nat → Nat` or
    /// `Nat → Nat → Bool` and be definitionally equal to the kernel's reference
    /// definition of one of the [`NatOp`]s.
    pub fn register_nat_op(&mut self, name: &str) -> Result<NatOp, Error> {
        let invalid = |kernel: &mut Kernel, reason: String| {
            let term = kernel.alloc(Term::Const {
                name: name.into(),
                levels: Vec::new(),
            });
            Err(Error {
                term,
                kind: ErrorKind::InvalidNatOperation {
                    name: name.into(),
                    reason,
                },
                context: Vec::new(),
            })
        };
        if !self.nat_literals_available() {
            return invalid(
                self,
                "`Nat` must be declared as `data Nat { zero: Nat; succ(n: Nat): Nat; }`".into(),
            );
        }
        match self.globals.get(name) {
            None => return invalid(self, "it is not declared".into()),
            Some(decl) if decl.kind != crate::DeclKind::Definition => {
                return invalid(self, "only definitions can be accelerated".into());
            }
            Some(decl) if decl.universe_params != 0 => {
                return invalid(self, "it has universe parameters".into());
            }
            Some(_) => {}
        }
        if let Some(op) = self.nat_ops.get(name) {
            return Ok(*op);
        }
        let constant = self.alloc(Term::Const {
            name: name.into(),
            levels: Vec::new(),
        });
        for op in NatOp::ALL {
            if op.returns_bool() && !self.bool_available() {
                continue;
            }
            let reference = Reference::new(self).definition(op);
            let equal = Checker::new(self, 0).definitionally_equal(constant, reference);
            if equal == Ok(true) {
                self.nat_ops.insert(name.into(), op);
                return Ok(op);
            }
        }
        invalid(
            self,
            "its definition is not definitionally equal to the kernel's addition, truncated \
             subtraction, multiplication, power, `≤` test or equality test"
                .into(),
        )
    }

    /// `Nat.zero` for `0`, `Nat.succ(n - 1)` (with a literal argument) otherwise.
    pub(crate) fn nat_constructor(&self, n: u128) -> Rc<Neutral> {
        let constant = |name: &str| {
            Rc::new(Neutral::Const {
                name: name.into(),
                levels: Rc::from([]),
            })
        };
        match n.checked_sub(1) {
            None => constant("Nat.zero"),
            Some(previous) => Rc::new(Neutral::App(
                constant("Nat.succ"),
                Rc::new(ValueKind::Lit(previous)),
            )),
        }
    }

    /// The number a value of type `Nat` denotes, if it is a literal, `Nat.zero`,
    /// or `Nat.succ` applied to one of those (without overflow).
    pub(crate) fn nat_value(&self, value: &Value) -> Result<Option<u128>, TooDeep> {
        let mut successors: u128 = 0;
        let mut value = self.whnf(value)?;
        loop {
            let base = match value.as_ref() {
                ValueKind::Lit(n) => *n,
                ValueKind::Neutral(neutral) => match neutral.as_ref() {
                    Neutral::Const { name, levels } if name == "Nat.zero" && levels.is_empty() => 0,
                    Neutral::App(head, argument) if matches!(head.as_ref(), Neutral::Const { name, .. } if name == "Nat.succ") =>
                    {
                        let Some(next) = successors.checked_add(1) else {
                            return Ok(None);
                        };
                        successors = next;
                        value = self.whnf(argument)?;
                        continue;
                    }
                    _ => return Ok(None),
                },
                _ => return Ok(None),
            };
            return Ok(base.checked_add(successors));
        }
    }

    /// An accelerated operation applied to its two arguments: computed when
    /// both are numbers, unfolded otherwise. `None` when `spine` is not one.
    pub(crate) fn nat_reduce(&self, spine: &Rc<Neutral>) -> Result<Option<Value>, TooDeep> {
        let Neutral::App(inner, right) = spine.as_ref() else {
            return Ok(None);
        };
        let Neutral::App(head, left) = inner.as_ref() else {
            return Ok(None);
        };
        let Neutral::Const { name, .. } = head.as_ref() else {
            return Ok(None);
        };
        let Some(op) = self.nat_ops.get(name) else {
            return Ok(None);
        };
        if let (Some(m), Some(n)) = (self.nat_value(left)?, self.nat_value(right)?)
            && let Some(result) = op.compute(m, n)
        {
            return Ok(Some(match result {
                NatResult::Nat(value) => Rc::new(ValueKind::Lit(value)),
                NatResult::Bool(value) => neutral(Rc::new(Neutral::Const {
                    name: if value { "Bool.true" } else { "Bool.false" }.into(),
                    levels: Rc::from([]),
                })),
            }));
        }
        // Not two numbers: the application stays folded, as any definition,
        // and unfolds when something needs its shape.
        Ok(None)
    }
}

/// Builds the kernel's reference definitions in its arena.
struct Reference<'k> {
    kernel: &'k mut Kernel,
}

impl<'k> Reference<'k> {
    fn new(kernel: &'k mut Kernel) -> Self {
        Self { kernel }
    }

    fn term(&mut self, term: Term) -> TermId {
        self.kernel.alloc(term)
    }

    fn var(&mut self, index: usize) -> TermId {
        self.term(Term::Var(index))
    }

    fn constant(&mut self, name: &str, levels: Vec<Level>) -> TermId {
        self.term(Term::Const {
            name: name.into(),
            levels,
        })
    }

    fn nat(&mut self) -> TermId {
        self.constant("Nat", Vec::new())
    }

    fn bool(&mut self) -> TermId {
        self.constant("Bool", Vec::new())
    }

    fn app(&mut self, function: TermId, args: &[TermId]) -> TermId {
        args.iter().fold(function, |function, argument| {
            self.kernel.alloc(Term::App {
                function,
                argument: *argument,
            })
        })
    }

    fn lam(&mut self, domain: TermId, body: TermId) -> TermId {
        self.term(Term::Lam { domain, body })
    }

    fn arrow(&mut self, domain: TermId, codomain: TermId) -> TermId {
        self.term(Term::Pi { domain, codomain })
    }

    /// `fn(_: Nat) => result`: a constant motive.
    fn motive(&mut self, domain: TermId, result: TermId) -> TermId {
        self.lam(domain, result)
    }

    /// `Nat.rec.{1}(motive, zero_case, succ_case, major)`.
    fn nat_rec(&mut self, motive: TermId, zero: TermId, succ: TermId, major: TermId) -> TermId {
        let rec = self.constant("Nat.rec", vec![Level::Zero.succ()]);
        self.app(rec, &[motive, zero, succ, major])
    }

    /// `fn(k: Nat, ih: R) => body`, the successor case of `Nat.rec`.
    fn succ_case(&mut self, result: TermId, body: TermId) -> TermId {
        let nat = self.nat();
        let inner = self.lam(result, body);
        self.lam(nat, inner)
    }

    fn zero(&mut self) -> TermId {
        self.constant("Nat.zero", Vec::new())
    }

    fn succ(&mut self, n: TermId) -> TermId {
        let succ = self.constant("Nat.succ", Vec::new());
        self.app(succ, &[n])
    }

    /// `Nat.rec(a, fn(k, ih) => succ(ih), b)`. `a` and `b` are in the current scope.
    fn add(&mut self, a: TermId, b: TermId) -> TermId {
        let nat = self.nat();
        let motive = self.motive(nat, nat);
        let ih = self.var(0);
        let step = self.succ(ih);
        let succ = self.succ_case(nat, step);
        self.nat_rec(motive, a, succ, b)
    }

    /// `Nat.rec(Nat.zero, fn(k, ih) => k, x)`.
    fn pred(&mut self, x: TermId) -> TermId {
        let nat = self.nat();
        let motive = self.motive(nat, nat);
        let zero = self.zero();
        let k = self.var(1);
        let succ = self.succ_case(nat, k);
        self.nat_rec(motive, zero, succ, x)
    }

    /// `Nat.rec(Nat.zero, fn(k, ih) => add(ih, a), b)`, where `a_under_two`
    /// is `a` in the scope of the successor case's two binders.
    fn mul(&mut self, a_under_two: TermId, b: TermId) -> TermId {
        let nat = self.nat();
        let motive = self.motive(nat, nat);
        let zero = self.zero();
        let ih = self.var(0);
        let step = self.add(ih, a_under_two);
        let succ = self.succ_case(nat, step);
        self.nat_rec(motive, zero, succ, b)
    }

    /// `Nat.rec(fn(k) => true, fn(k, smaller) => fn(b) => Nat.rec(false, fn(j, ih) => smaller(j), b), a)`.
    fn leb_from(&mut self, a: TermId) -> TermId {
        let nat = self.nat();
        let bool_ty = self.bool();
        let function = self.arrow(nat, bool_ty);
        let motive = self.motive(nat, function);
        let true_value = self.constant("Bool.true", Vec::new());
        let zero_case = self.lam(nat, true_value);
        // Inside `fn(k, smaller) => fn(b) => …`: b = 0, smaller = 1, k = 2.
        let inner_motive = self.motive(nat, bool_ty);
        let false_value = self.constant("Bool.false", Vec::new());
        // Inside `fn(j, ih) => …` as well: ih = 0, j = 1, b = 2, smaller = 3.
        let smaller = self.var(3);
        let j = self.var(1);
        let call = self.app(smaller, &[j]);
        let inner_succ = self.succ_case(bool_ty, call);
        let b = self.var(0);
        let inner = self.nat_rec(inner_motive, false_value, inner_succ, b);
        let over_b = self.lam(nat, inner);
        let succ_case = self.succ_case(function, over_b);
        self.nat_rec(motive, zero_case, succ_case, a)
    }

    fn leb(&mut self, a: TermId, b: TermId) -> TermId {
        let function = self.leb_from(a);
        self.app(function, &[b])
    }

    /// `fn(m: Nat, n: Nat) => body`.
    fn binary(&mut self, body: TermId) -> TermId {
        let nat = self.nat();
        let inner = self.lam(nat, body);
        self.lam(nat, inner)
    }

    fn definition(mut self, op: NatOp) -> TermId {
        let (m, n) = (self.var(1), self.var(0));
        match op {
            NatOp::Add => {
                let body = self.add(m, n);
                self.binary(body)
            }
            NatOp::Sub => {
                let nat = self.nat();
                let motive = self.motive(nat, nat);
                let ih = self.var(0);
                let step = self.pred(ih);
                let succ = self.succ_case(nat, step);
                let body = self.nat_rec(motive, m, succ, n);
                self.binary(body)
            }
            NatOp::Mul => {
                // In the successor case: ih = 0, k = 1, n = 2, m = 3.
                let m_under_two = self.var(3);
                let body = self.mul(m_under_two, n);
                self.binary(body)
            }
            NatOp::Pow => {
                let nat = self.nat();
                let motive = self.motive(nat, nat);
                let zero = self.zero();
                let one = self.succ(zero);
                // `mul(ih, m)` in the successor case, where ih = 0 and m = 3;
                // under the two binders of `mul`'s own successor case, ih = 2.
                let ih_under_two = self.var(2);
                let m_in_case = self.var(3);
                let step = self.mul(ih_under_two, m_in_case);
                let succ = self.succ_case(nat, step);
                let body = self.nat_rec(motive, one, succ, n);
                self.binary(body)
            }
            NatOp::Leb => {
                let body = self.leb(m, n);
                self.binary(body)
            }
            NatOp::Eqb => {
                let bool_ty = self.bool();
                let motive = self.motive(bool_ty, bool_ty);
                let false_value = self.constant("Bool.false", Vec::new());
                let (m2, n2) = (self.var(1), self.var(0));
                let backward = self.leb(n2, m2);
                let forward = self.leb(m2, n2);
                let rec = self.constant("Bool.rec", vec![Level::Zero.succ()]);
                let body = self.app(rec, &[motive, false_value, backward, forward]);
                self.binary(body)
            }
            NatOp::Beq => {
                // fn(x) => Nat.rec(
                //     fn(y) => Nat.rec(true, fn(n, ih) => false, y),
                //     fn(m, ih_m) => fn(y) => Nat.rec(false, fn(n, ih_n) => ih_m(n), y),
                //     x)
                let nat = self.nat();
                let bool_ty = self.bool();
                let function = self.arrow(nat, bool_ty);
                let outer_motive = self.motive(nat, function);
                let inner_motive = self.motive(nat, bool_ty);
                let true_value = self.constant("Bool.true", Vec::new());
                let false_value = self.constant("Bool.false", Vec::new());
                let false_step = self.succ_case(bool_ty, false_value);
                let y = self.var(0);
                let zero_inner = self.nat_rec(inner_motive, true_value, false_step, y);
                let zero_case = self.lam(nat, zero_inner);
                // Inside fn(m, ih_m) => fn(y) => … fn(n, ih_n): ih_n = 0, n = 1, y = 2, ih_m = 3.
                let ih_m = self.var(3);
                let n_inner = self.var(1);
                let call = self.app(ih_m, &[n_inner]);
                let call_step = self.succ_case(bool_ty, call);
                let y = self.var(0);
                let succ_inner = self.nat_rec(inner_motive, false_value, call_step, y);
                let over_y = self.lam(nat, succ_inner);
                let succ_case = self.succ_case(function, over_y);
                let x = self.var(0);
                let body = self.nat_rec(outer_motive, zero_case, succ_case, x);
                self.lam(nat, body)
            }
            NatOp::Mod => {
                // `n` is `var(0)` in `binary`, and under `Nat.rec`'s `fn(k, r)` it is `var(2)`.
                let n_in_case = self.var(2);
                let body = self.mod_nat(m, n_in_case);
                self.binary(body)
            }
            NatOp::Div => {
                let nat = self.nat();
                let motive = self.motive(nat, nat);
                let bool_ty = self.bool();
                let bool_motive = self.motive(bool_ty, nat);
                let zero = self.zero();
                // Inside `fn(k, q)`: `q = 0`, `k = 1`, `n = 2`.
                let q = self.var(0);
                let k = self.var(1);
                let n_in_case = self.var(2);
                // Inside `mod_nat(k, n_under_two)`'s `fn(k2, r2)`: `n` is `var(4)`.
                let n_under_four = self.var(4);
                let rem = self.mod_nat(k, n_under_four);
                let succ_rem = self.succ(rem);
                let cond = self.beq_call(succ_rem, n_in_case);
                let succ_q = self.succ(q);
                let rec = self.constant("Bool.rec", vec![Level::Zero.succ()]);
                let step = self.app(rec, &[bool_motive, q, succ_q, cond]);
                let succ_case = self.succ_case(nat, step);
                let body = self.nat_rec(motive, zero, succ_case, m);
                self.binary(body)
            }
        }
    }

    fn beq_fn(&mut self) -> TermId {
        let nat = self.nat();
        let bool_ty = self.bool();
        let function = self.arrow(nat, bool_ty);
        let outer_motive = self.motive(nat, function);
        let inner_motive = self.motive(nat, bool_ty);
        let true_value = self.constant("Bool.true", Vec::new());
        let false_value = self.constant("Bool.false", Vec::new());
        let false_step = self.succ_case(bool_ty, false_value);
        let y = self.var(0);
        let zero_inner = self.nat_rec(inner_motive, true_value, false_step, y);
        let zero_case = self.lam(nat, zero_inner);
        let ih_m = self.var(3);
        let n_inner = self.var(1);
        let call = self.app(ih_m, &[n_inner]);
        let call_step = self.succ_case(bool_ty, call);
        let y = self.var(0);
        let succ_inner = self.nat_rec(inner_motive, false_value, call_step, y);
        let over_y = self.lam(nat, succ_inner);
        let succ_case = self.succ_case(function, over_y);
        let x = self.var(0);
        let body = self.nat_rec(outer_motive, zero_case, succ_case, x);
        self.lam(nat, body)
    }

    fn beq_call(&mut self, a: TermId, b: TermId) -> TermId {
        let f = self.beq_fn();
        self.app(f, &[a, b])
    }

    fn mod_nat(&mut self, m: TermId, n_in_case: TermId) -> TermId {
        let nat = self.nat();
        let motive = self.motive(nat, nat);
        let bool_ty = self.bool();
        let bool_motive = self.motive(bool_ty, nat);
        let zero = self.zero();
        let r = self.var(0);
        let succ_r = self.succ(r);
        let cond = self.beq_call(succ_r, n_in_case);
        let rec = self.constant("Bool.rec", vec![Level::Zero.succ()]);
        let step = self.app(rec, &[bool_motive, succ_r, zero, cond]);
        let succ_case = self.succ_case(nat, step);
        self.nat_rec(motive, zero, succ_case, m)
    }
}
