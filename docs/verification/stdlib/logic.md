# `std:logic` — Propositional and predicate logic

The connectives of intuitionistic logic, their introduction and elimination rules, and the congruence lemmas for equality. Nothing here uses an axiom; classical reasoning is in [`std:classical`](classical.md).

```kxp
import "std:logic";
```

| | |
| --- | --- |
| **Source** | [`stdlib/logic.kxp`](../../../crates/klx-proof/stdlib/logic.kxp) |
| **Depends on** | [`std:eq`](eq.md) |
| **Used by** | [`std:classical`](classical.md), [`std:function`](function.md), [`std:products`](products.md), [`std:naturals`](naturals.md), [`std:algebra`](algebra.md), [`std:sets`](sets.md), [`std:real`](real.md), [`std:core`](core.md) |
| **Axioms** | none |

Propositions are types in `Prop`, and a proof of `P` is a value of type `P`. A proof of `P -> Q` is a function from proofs of `P` to proofs of `Q`, and a proof of `given(x: A) -> P(x)` is a function that returns a proof for every `x`.

## Connectives

### `True` and `False`

```kxp
data True: Prop { intro: True; }
data False: Prop {}
```

`True` has exactly one proof, `True.intro`. `False` has no constructor, so it has no proof; its recursor `False.rec` turns a proof of `False` into a proof of anything (*ex falso quodlibet*).

### `And`

```kxp
data And(P: Prop, Q: Prop): Prop {
    intro(left: P, right: Q): And(P, Q);
}
```

A proof of `And(P, Q)` is a pair of proofs. Build it with `And.intro(P, Q, p, q)`: the propositions are explicit parameters of the constructor. Take it apart with `And.left` and `And.right`.

### `Or`

```kxp
data Or(P: Prop, Q: Prop): Prop {
    left(proofOfP: P): Or(P, Q);
    right(proofOfQ: Q): Or(P, Q);
}
```

A proof of `Or(P, Q)` is a proof of one side, tagged with the side. Build it with `Or.left(P, Q, p)` or `Or.right(P, Q, q)`, or with the `construct` proof step, which tries the constructors in order. Use it with `Or.elim`.

### `Exists`

```kxp
data Exists levels(u)(A: Type[u], P: A -> Prop): Prop {
    intro(witness: A, evidence: P(witness)): Exists(A, P);
}
```

`Exists(A, P)` states that some `a: A` satisfies `P(a)`. A proof is a witness with evidence: `Exists.intro(A, P, a, h)`. The property is written as a function, as in `Exists(Nat, fn(n) => n = Nat.zero)`. Because it is a proposition, a proof cannot be projected to its witness; use `Exists.elim` to reason with it.

### `Not` and `Iff`

```kxp
define Not(P: Prop): Prop => P -> False;
define Iff(P: Prop, Q: Prop): Prop => And(P -> Q, Q -> P);
```

`Not(P)` is a function from proofs of `P` to `False`, so a proof of `Not(P)` is written `fn(p) => …` and applied as `np(p)`. `Iff(P, Q)` is a pair of implications. Both are transparent definitions, so a proof of `Iff(P, Q)` is literally a proof of the `And`.

## Elimination and introduction rules

| Name | Signature | Meaning |
| --- | --- | --- |
| `trivial` | `True` | The proof of `True`. |
| `And.left(h)` | `And(P, Q) → P` | First component. |
| `And.right(h)` | `And(P, Q) → Q` | Second component. |
| `And.symm(h)` | `And(P, Q) → And(Q, P)` | Swap the components. |
| `Or.elim(h, left, right)` | `Or(P, Q) → (P → R) → (Q → R) → R` | Proof by cases. |
| `Or.symm(h)` | `Or(P, Q) → Or(Q, P)` | Swap the sides. |
| `Or.resolve_left(h, np)` | `Or(P, Q) → Not(P) → Q` | Disjunctive syllogism. |
| `False.elim(h)` | `False → P` | Anything follows from `False`, for a proposition `P`. |
| `absurd(h, n)` | `P → Not(P) → B` | Anything follows from a contradiction, for any `B: Sort[u]`, including data. It is a `define` because its result need not be a proposition. |
| `Not.intro(h)` | `(P → False) → Not(P)` | Introduce a negation. |
| `mt(f, nq)` | `(P → Q) → Not(Q) → Not(P)` | *Modus tollens*. |
| `not_not_intro(h)` | `P → Not(Not(P))` | Double negation introduction. The converse needs [`std:classical`](classical.md). |
| `Exists.elim(h, f)` | `Exists(A, P) → (∀ a, P(a) → B) → B` | Use a witness to prove a proposition `B`. |

All the propositions (`P`, `Q`, `R`, `B`) are implicit arguments.

## `Iff`

| Name | Signature | Meaning |
| --- | --- | --- |
| `Iff.intro(mp, mpr)` | `(P → Q) → (Q → P) → Iff(P, Q)` | Build an equivalence. |
| `Iff.mp(h, p)` | `Iff(P, Q) → P → Q` | Forward direction. |
| `Iff.mpr(h, q)` | `Iff(P, Q) → Q → P` | Backward direction. |
| `Iff.refl(P)` | `Iff(P, P)` | `P` is explicit. |
| `Iff.symm(h)` | `Iff(P, Q) → Iff(Q, P)` | |
| `Iff.trans(h, k)` | `Iff(P, Q) → Iff(Q, R) → Iff(P, R)` | |

## Equality

These lemmas work for values of any type `A: Sort[u]`, including functions and propositions.

| Name | Signature | Meaning |
| --- | --- | --- |
| `Eq.symm(h)` | `x = y → y = x` | Symmetry. |
| `Eq.trans(h, k)` | `x = y → y = z → x = z` | Transitivity. |
| `Eq.subst(h, pa)` | `a = b → P(a) → P(b)` | Substitution, with the property `P: A -> Prop` inferred. When it cannot be inferred, use `Eq.rec` with an expected type or the `rewrite` step. |
| `Eq.mp(h, p)` | `P = Q → P → Q` | Cast a proof along an equality of propositions. |
| `congrArg(f, h)` | `a = b → f(a) = f(b)` | Apply a function to both sides. `f` is explicit. |
| `congrFun(h, a)` | `f = g → f(a) = g(a)` | Evaluate equal functions at a point. |
| `congr(hf, hab)` | `f = g → a = b → f(a) = g(b)` | Both at once. |

`congrArg` is how a fact about a function's output is obtained from an equation, for example `Nat.succ_inj` is `congrArg(Nat.pred, h)` in [`std:naturals`](naturals.md).

## Examples

```kxp
import "std:logic";

claim and_or(P: Prop, Q: Prop, R: Prop, h: And(P, Or(Q, R))): Or(And(P, Q), And(P, R)) =>
    Or.elim(And.right(h),
        fn(q) => Or.left(And(P, Q), And(P, R), And.intro(P, Q, And.left(h), q)),
        fn(r) => Or.right(And(P, Q), And(P, R), And.intro(P, R, And.left(h), r)));

claim contrapositive(P: Prop, Q: Prop, f: P -> Q): Not(Q) -> Not(P) => fn(nq) => mt(f, nq);

claim iff_and_comm(P: Prop, Q: Prop): Iff(And(P, Q), And(Q, P)) =>
    Iff.intro(fn(h: And(P, Q)) => And.symm(h), fn(h: And(Q, P)) => And.symm(h));

claim exists_example: Exists(Prop, fn(P) => P) => Exists.intro(Prop, fn(P) => P, True, trivial);

claim apply_both(A: Type, B: Type, f: A -> B, a: A, b: A, h: a = b): f(a) = f(b) => congrArg(f, h);
```

With proof steps, `construct` chooses a constructor for `And`, `Or`, and `True`, and `take` introduces the argument of a negation:

```kxp
import "std:logic";

claim left_or(P: Prop, Q: Prop, p: P): Or(P, Q) {
    construct;
    recall;
}

claim no_false: Not(False) {
    take h;
    recall;
}
```
