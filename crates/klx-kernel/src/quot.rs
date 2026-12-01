//! Quotient types, as in Lean's kernel: `Quot`, `Quot.mk`, `Quot.lift` and
//! `Quot.ind`, with the computation rules
//!
//! ```text
//! Quot.lift A r B f h (Quot.mk A r a)  ⟶  f a
//! Quot.ind  A r B p   (Quot.mk A r a)  ⟶  p a
//! ```
//!
//! `Quot.sound` (`r a b → Quot.mk A r a = Quot.mk A r b`) is not built in: it
//! is declared as an ordinary axiom on top, so it is tracked like any other.

use alloc::{rc::Rc, vec::Vec};

use crate::{
    DeclKind, Declaration, Error, ErrorKind, Kernel, Level, Term, TermId,
    check::Checker,
    nbe::{Neutral, TooDeep, Value, ValueKind},
};

pub(crate) const QUOT: &str = "Quot";
pub(crate) const QUOT_MK: &str = "Quot.mk";
pub(crate) const QUOT_LIFT: &str = "Quot.lift";
pub(crate) const QUOT_IND: &str = "Quot.ind";

impl Kernel {
    /// Adds `Quot`, `Quot.mk`, `Quot.lift` and `Quot.ind` to the environment.
    /// Requires an equality `Eq.{u} : Π {A : Sort u} (a b : A), Prop` (the one
    /// in `Quot.lift`'s compatibility premise). On error nothing is added.
    pub fn declare_quotient(&mut self) -> Result<(), Error> {
        for name in [QUOT, QUOT_MK, QUOT_LIFT, QUOT_IND] {
            if self.globals.contains_key(name) {
                let term = self.alloc(Term::Sort(Level::Zero));
                return Err(Error {
                    term,
                    kind: ErrorKind::DuplicateConstant(name.into()),
                    context: Vec::new(),
                });
            }
        }
        let eq = self.konst("Eq", &[0]);
        let carrier = self.alloc(Term::Sort(Level::Param(0)));
        let relation = self.relation_type(0);
        let eq_type = self.pi(carrier, relation);
        self.check(eq, eq_type, 1)?;

        let declarations = [
            (QUOT, 1, self.quot_type()),
            (QUOT_MK, 1, self.quot_mk_type()),
            (QUOT_LIFT, 2, self.quot_lift_type()),
            (QUOT_IND, 1, self.quot_ind_type()),
        ];
        let mut added = Vec::new();
        for (name, universe_params, ty) in declarations {
            if let Err(error) = Checker::new(self, universe_params).infer_sort(ty) {
                for name in added {
                    self.globals.remove(name);
                }
                return Err(error);
            }
            let axioms = self.axioms_mentioned(ty);
            self.globals.insert(
                name.into(),
                Declaration {
                    kind: DeclKind::Quotient,
                    universe_params,
                    ty,
                    body: None,
                    axioms,
                    height: 0,
                },
            );
            added.push(name);
        }
        self.quotient = true;
        Ok(())
    }

    fn var(&mut self, index: usize) -> TermId {
        self.alloc(Term::Var(index))
    }

    fn konst(&mut self, name: &str, levels: &[usize]) -> TermId {
        self.alloc(Term::Const {
            name: name.into(),
            levels: levels.iter().map(|l| Level::Param(*l)).collect(),
        })
    }

    fn app(&mut self, function: TermId, args: &[TermId]) -> TermId {
        args.iter().fold(function, |function, argument| {
            self.alloc(Term::App {
                function,
                argument: *argument,
            })
        })
    }

    fn pi(&mut self, domain: TermId, codomain: TermId) -> TermId {
        self.alloc(Term::Pi { domain, codomain })
    }

    /// `A → A → Prop`, in a context where `A` is `Var(a)`.
    fn relation_type(&mut self, a: usize) -> TermId {
        let prop = self.alloc(Term::Sort(Level::Zero));
        let second = self.var(a + 1);
        let inner = self.pi(second, prop);
        let first = self.var(a);
        self.pi(first, inner)
    }

    /// `Quot.{u} : Π (A : Sort u) (r : A → A → Prop), Sort u`
    fn quot_type(&mut self) -> TermId {
        let sort_u = self.alloc(Term::Sort(Level::Param(0)));
        let r = self.relation_type(0);
        let result = self.alloc(Term::Sort(Level::Param(0)));
        let body = self.pi(r, result);
        self.pi(sort_u, body)
    }

    /// `Quot.mk.{u} : Π (A : Sort u) (r) (a : A), Quot A r`
    fn quot_mk_type(&mut self) -> TermId {
        let sort_u = self.alloc(Term::Sort(Level::Param(0)));
        let r = self.relation_type(0);
        let a = self.var(1);
        let quot = self.konst(QUOT, &[0]);
        let (va, vr) = (self.var(2), self.var(1));
        let result = self.app(quot, &[va, vr]);
        let body = self.pi(a, result);
        let body = self.pi(r, body);
        self.pi(sort_u, body)
    }

    /// `Quot.lift.{u, v} : Π (A : Sort u) (r) (B : Sort v) (f : A → B)
    ///   (h : Π a b, r a b → Eq.{v} B (f a) (f b)) (q : Quot A r), B`
    fn quot_lift_type(&mut self) -> TermId {
        let sort_u = self.alloc(Term::Sort(Level::Param(0)));
        let r = self.relation_type(0);
        let sort_v = self.alloc(Term::Sort(Level::Param(1)));
        // f : A → B   (context A r B)
        let (fa, fb) = (self.var(2), self.var(1));
        let f = self.pi(fa, fb);
        // h   (context A r B f)
        let h = {
            let a_ty = self.var(3);
            let b_ty = self.var(4);
            let (r4, a1, b0) = (self.var(4), self.var(1), self.var(0));
            let rab = self.app(r4, &[a1, b0]);
            // context A r B f a b _
            let eq = self.konst("Eq", &[1]);
            let (big_b, f3, a2, b1) = (self.var(4), self.var(3), self.var(2), self.var(1));
            let fa = self.app(f3, &[a2]);
            let fb = self.app(f3, &[b1]);
            let eq = self.app(eq, &[big_b, fa, fb]);
            let inner = self.pi(rab, eq);
            let inner = self.pi(b_ty, inner);
            self.pi(a_ty, inner)
        };
        // q : Quot A r   (context A r B f h)
        let quot = self.konst(QUOT, &[0]);
        let (a4, r3) = (self.var(4), self.var(3));
        let q = self.app(quot, &[a4, r3]);
        let result = self.var(3);
        let body = self.pi(q, result);
        let body = self.pi(h, body);
        let body = self.pi(f, body);
        let body = self.pi(sort_v, body);
        let body = self.pi(r, body);
        self.pi(sort_u, body)
    }

    /// `Quot.ind.{u} : Π (A : Sort u) (r) (B : Quot A r → Prop)
    ///   (p : Π a, B (Quot.mk A r a)) (q : Quot A r), B q`
    fn quot_ind_type(&mut self) -> TermId {
        let sort_u = self.alloc(Term::Sort(Level::Param(0)));
        let r = self.relation_type(0);
        // B   (context A r)
        let quot = self.konst(QUOT, &[0]);
        let (a1, r0) = (self.var(1), self.var(0));
        let quot_ar = self.app(quot, &[a1, r0]);
        let prop = self.alloc(Term::Sort(Level::Zero));
        let big_b = self.pi(quot_ar, prop);
        // p   (context A r B), under a: A r B a
        let p = {
            let a_ty = self.var(2);
            let mk = self.konst(QUOT_MK, &[0]);
            let (a3, r2, a0) = (self.var(3), self.var(2), self.var(0));
            let mk = self.app(mk, &[a3, r2, a0]);
            let b1 = self.var(1);
            let body = self.app(b1, &[mk]);
            self.pi(a_ty, body)
        };
        // q   (context A r B p)
        let quot = self.konst(QUOT, &[0]);
        let (a3, r2) = (self.var(3), self.var(2));
        let q = self.app(quot, &[a3, r2]);
        // result   (context A r B p q)
        let (b2, q0) = (self.var(2), self.var(0));
        let result = self.app(b2, &[q0]);
        let body = self.pi(q, result);
        let body = self.pi(p, body);
        let body = self.pi(big_b, body);
        let body = self.pi(r, body);
        self.pi(sort_u, body)
    }

    /// `Quot.lift … (Quot.mk … a) ⟶ f a` and `Quot.ind … (Quot.mk … a) ⟶ p a`.
    pub(crate) fn quot_reduce(&self, spine: &Rc<Neutral>) -> Result<Option<Value>, TooDeep> {
        let mut reversed = [None; 6];
        let mut len = 0;
        let mut cursor = spine.as_ref();
        let name = loop {
            match cursor {
                Neutral::App(head, argument) => {
                    let Some(slot) = reversed.get_mut(len) else {
                        return Ok(None);
                    };
                    *slot = Some(argument);
                    len += 1;
                    cursor = head;
                }
                Neutral::Const { name, .. } => break name,
                Neutral::Var(_) => return Ok(None),
            }
        };
        let arity = match name.as_str() {
            QUOT_LIFT => 6,
            QUOT_IND => 5,
            _ => return Ok(None),
        };
        if len != arity {
            return Ok(None);
        }
        let (Some(major), Some(minor)) = (reversed[0], reversed[arity - 4]) else {
            return Ok(None);
        };
        let quotient = self.whnf(major)?;
        let ValueKind::Neutral(quotient) = quotient.as_ref() else {
            return Ok(None);
        };
        let Neutral::App(head, element) = quotient.as_ref() else {
            return Ok(None);
        };
        // `head` must be `Quot.mk A r`.
        let Neutral::App(head, _) = head.as_ref() else {
            return Ok(None);
        };
        let Neutral::App(head, _) = head.as_ref() else {
            return Ok(None);
        };
        if !matches!(head.as_ref(), Neutral::Const { name, .. } if name == QUOT_MK) {
            return Ok(None);
        }
        Ok(Some(self.apply_value(minor, element.clone())?))
    }
}
