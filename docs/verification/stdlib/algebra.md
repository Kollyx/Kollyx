# `std:algebra` — Algebraic structures

Monoids, groups, rings, fields, and modules, stated as propositions about operations that are passed explicitly.

```kxp
import "std:algebra";
```

| | |
| --- | --- |
| **Source** | [`stdlib/algebra.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/algebra.kxp) |
| **Depends on** | [`std:logic`](/docs/verification/stdlib/logic.md), [`std:naturals`](/docs/verification/stdlib/naturals.md) |
| **Used by** | [`std:linalg`](/docs/verification/stdlib/linalg.md), [`std:groups`](/docs/verification/stdlib/groups.md), [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Design

There are no type classes. A structure is a proposition about a carrier type and its operations: `Monoid(Nat, add, Nat.zero)` states that `add` and `Nat.zero` satisfy the monoid laws. A proof of it is built with the single constructor `laws`, which takes one proof per axiom. This makes the operations visible in every statement, and a type can carry several structures (for example, `Nat` is a monoid under both addition and multiplication).

Each structure is a `data` in `Prop`, so its laws are recovered with the recursor, as `Group.monoid` and `Field.ring` do.

Equality is the kernel's `=`. Types whose values have several representations, such as `Rat` and `Real`, use their own equivalences, so they are not instances of these structures yet.

## Structures

### `Monoid(A, op, unit)`

| Law | Statement |
| --- | --- |
| `assoc` | `op(op(a, b), c) = op(a, op(b, c))` |
| `leftId` | `op(unit, a) = a` |
| `rightId` | `op(a, unit) = a` |

### `Group(A, op, unit, inv)`

| Law | Statement |
| --- | --- |
| `monoid` | `Monoid(A, op, unit)` |
| `leftInv` | `op(inv(a), a) = unit` |
| `rightInv` | `op(a, inv(a)) = unit` |

### `Ring(A, plus, times, zero, one, neg)`

| Law | Statement |
| --- | --- |
| `additive` | `Group(A, plus, zero, neg)` |
| `addComm` | `plus(a, b) = plus(b, a)` |
| `multiplicative` | `Monoid(A, times, one)` |
| `leftDistrib` | `times(a, plus(b, c)) = plus(times(a, b), times(a, c))` |
| `rightDistrib` | `times(plus(a, b), c) = plus(times(a, c), times(b, c))` |

A ring here has a unit and need not be commutative.

### `Field(A, plus, times, zero, one, neg, inv)`

| Law | Statement |
| --- | --- |
| `ring` | `Ring(A, plus, times, zero, one, neg)` |
| `mulComm` | `times(a, b) = times(b, a)` |
| `nontrivial` | `Not(zero = one)` |
| `inverse` | `Not(a = zero) -> times(inv(a), a) = one` |

`inv` is total; its value at `zero` is unconstrained, as in Lean's `Field`.

### `Module(R, V, addR, mulR, zeroR, oneR, negR, addV, zeroV, negV, scale)`

A module over a ring `R` with vectors `V`:

| Law | Statement |
| --- | --- |
| `scalars` | `Ring(R, addR, mulR, zeroR, oneR, negR)` |
| `vectors` | `Group(V, addV, zeroV, negV)` |
| `vectorComm` | `addV(a, b) = addV(b, a)` |
| `oneScale` | `scale(oneR, a) = a` |
| `mulScale` | `scale(mulR(r, s), a) = scale(r, scale(s, a))` |
| `addScale` | `scale(addR(r, s), a) = addV(scale(r, a), scale(s, a))` |
| `scaleAdd` | `scale(r, addV(a, b)) = addV(scale(r, a), scale(r, b))` |

A vector space is a module over a field; see `VectorSpace` in [`std:linalg`](/docs/verification/stdlib/linalg.md).

## Projections and instances

| Name | Statement |
| --- | --- |
| `Group.monoid(h)` | A group is a monoid. |
| `Field.ring(h)` | A field is a ring. |
| `Nat.addMonoid` | `Monoid(Nat, add, Nat.zero)`, from `Nat.add_assoc`, `zero_add`, and `add_zero`. |

## Examples

A new instance supplies one proof per law. With the lemmas of [`std:naturals`](/docs/verification/stdlib/naturals.md), the naturals form a monoid under multiplication:

```kxp
import "std:algebra";

claim Nat.mulMonoid: Monoid(Nat, Nat.mul, Nat.one) =>
    Monoid.laws(Nat, Nat.mul, Nat.one, Nat.mul_assoc, Nat.one_mul, Nat.mul_one);

claim monoid_assoc(A: Type, op: A -> A -> A, e: A, h: Monoid(A, op, e), a: A, b: A, c: A):
    op(op(a, b), c) = op(a, op(b, c)) =>
    Monoid.rec(fn(assoc, left, right) => assoc(a, b, c), h);

claim group_unit(A: Type, op: A -> A -> A, e: A, inv: A -> A, h: Group(A, op, e, inv), a: A):
    op(e, a) = a =>
    Monoid.rec(fn(assoc, left, right) => left(a), Group.monoid(h));
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:algebra`:

| Kind | Name | Description |
| --- | --- | --- |
| `data` | `Mathlib.Algebra.Semigroup` | Associative binary operation `(A, op)` without requiring an identity element. |
