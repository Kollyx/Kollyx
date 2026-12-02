# `std:products` — Products, sums, and subtypes

The basic type formers: the unit and empty types, pairs, tagged unions, dependent pairs, and subtypes. They correspond to Lean's `Unit`, `Empty`, `Prod`, `Sum`, `Sigma`, and `Subtype`.

```kxp
import "std:products";
```

| | |
| --- | --- |
| **Source** | [`stdlib/products.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/products.kxp) |
| **Depends on** | [`std:logic`](/docs/verification/stdlib/logic.md) |
| **Used by** | [`std:core`](/docs/verification/stdlib/core.md) |
| **Axioms** | none |

There is no structure syntax: each type is a `data` declaration with one constructor (or two for `Sum`), and the projections are definitions through the recursor. Unlike Lean, the kernel has no η rule for structures, so `Prod.mk(A, B, Prod.fst(p), Prod.snd(p)) = p` is a lemma proved by cases (`Prod.eta`), not a definitional equality.

## `Unit` and `Empty`

```kxp
data Unit { unit: Unit; }
data Empty {}
```

| Name | Meaning |
| --- | --- |
| `Unit.unit` | The only value of `Unit`. |
| `Unit.eta(u)` | `u = Unit.unit` for every `u: Unit`. |
| `Empty.elim(e)` | From a value of `Empty`, produce a value of any type `C: Sort[u]`. `Empty` is the data counterpart of `False`. |

## `Prod` — pairs

```kxp
data Prod levels(u, v)(A: Type[u], B: Type[v]): Type[max(u, v)] {
    mk(fst: A, snd: B): Prod(A, B);
}
```

`Prod(A, B)` is the type of pairs. The constructor takes the types explicitly: `Prod.mk(Nat, Bool, n, b)`.

| Name | Signature | Meaning |
| --- | --- | --- |
| `Prod.fst(p)` | `Prod(A, B) → A` | First component. `Prod.fst(Prod.mk(A, B, a, b))` reduces to `a`. |
| `Prod.snd(p)` | `Prod(A, B) → B` | Second component. |
| `Prod.swap(p)` | `Prod(A, B) → Prod(B, A)` | Exchange the components. |
| `Prod.map(f, g, p)` | `(A → C) → (B → D) → Prod(A, B) → Prod(C, D)` | Apply a function to each component. |
| `Prod.eta(p)` | `Prod.mk(A, B, Prod.fst(p), Prod.snd(p)) = p` | A pair is determined by its components. |
| `Prod.swap_swap(p)` | `Prod.swap(Prod.swap(p)) = p` | Swapping twice is the identity. |

## `Sum` — tagged unions

```kxp
data Sum levels(u, v)(A: Type[u], B: Type[v]): Type[max(u, v)] {
    inl(value: A): Sum(A, B);
    inr(value: B): Sum(A, B);
}
```

A value of `Sum(A, B)` is a value of `A` tagged `inl` or a value of `B` tagged `inr`. It is the data counterpart of `Or`.

| Name | Signature | Meaning |
| --- | --- | --- |
| `Sum.inl(A, B, a)` / `Sum.inr(A, B, b)` | | Inject a value; both types are explicit. |
| `Sum.elim(f, g, s)` | `(A → C) → (B → C) → Sum(A, B) → C` | Handle both cases. |
| `Sum.swap(s)` | `Sum(A, B) → Sum(B, A)` | Exchange the tags. |
| `Sum.swap_swap(s)` | `Sum.swap(Sum.swap(s)) = s` | |

## `Sigma` — dependent pairs

```kxp
data Sigma levels(u, v)(A: Type[u], B: A -> Type[v]): Type[max(u, v)] {
    mk(fst: A, snd: B(fst)): Sigma(A, B);
}
```

The type of the second component depends on the first. For example, `Sigma(Nat, fn(n) => Vector(Rat, n))` is a vector of some length together with that length. `Sigma.fst(p)` returns the first component. The second has type `B(Sigma.fst(p))`; take it apart with `Sigma.rec` or `split`.

## `Subtype` — values with a property

```kxp
data Subtype levels(u)(A: Type[u], P: A -> Prop): Type[u] {
    mk(val: A, property: P(val)): Subtype(A, P);
}
```

A value of `Subtype(A, P)` is an `a: A` packaged with a proof of `P(a)`, Lean's `{ a : A // P a }`. The kernel has definitional proof irrelevance, so any two proofs `h1` and `h2` of `P(a)` are definitionally equal, and `Subtype.mk(A, P, a, h1) = Subtype.mk(A, P, a, h2)` holds by `reflexive`.

| Name | Signature | Meaning |
| --- | --- | --- |
| `Subtype.val(s)` | `Subtype(A, P) → A` | The underlying value. |
| `Subtype.property(s)` | `P(Subtype.val(s))` | The proof carried by `s`. |

## Examples

```kxp
import "std:products";
import "std:naturals";

define origin: Prod(Nat, Nat) => Prod.mk(Nat, Nat, Nat.zero, Nat.zero);

claim swap_point: Prod.swap(Prod.mk(Nat, Bool, Nat.one, Bool.true)) = Prod.mk(Bool, Nat, Bool.true, Nat.one) {
    reflexive;
}

define describe(s: Sum(Nat, Bool)): Nat => Sum.elim(fn(n) => n, fn(b) => Nat.zero, s);

define Positive: Type => Subtype(Nat, fn(n) => Nat.Lt(Nat.zero, n));
define one: Positive => Subtype.mk(Nat, fn(n) => Nat.Lt(Nat.zero, n), Nat.one, Nat.le_refl(Nat.one));

claim positive_value(p: Positive): Nat.Lt(Nat.zero, Subtype.val(p)) => Subtype.property(p);
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:products`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Data.prod_swap_involutive` | `claim Mathlib.Data.prod_swap_involutive levels(u, v)(A: Type[u], B: Type[v], p: Prod(A, B)): Prod.swap(Prod.swap(p)) = p` |
| `claim` | `Mathlib.Data.sum_swap_involutive` | `claim Mathlib.Data.sum_swap_involutive levels(u, v)(A: Type[u], B: Type[v], s: Sum(A, B)): Sum.swap(Sum.swap(s)) = s` |
| `define` | `Mathlib.NumberTheory.fib_step` | `define Mathlib.NumberTheory.fib_step(p: Prod(Nat, Nat)): Prod(Nat, Nat)` |
