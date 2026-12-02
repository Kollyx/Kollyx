# `std:rat_bounds` — Rational Bounds and Multiplication Estimates

Absolute-value bounds (`Rat.Bounded`, `Rat.EventuallyBounded`) for rational numbers and sequences, used to prove Cauchyness of products and real ring laws constructively.

```kxp
import "std:rat_bounds";
```

| | |
| --- | --- |
| **Source** | [`stdlib/rat_bounds.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/rat_bounds.kxp) |
| **Depends on** | [`std:rat_metric`](/docs/verification/stdlib/rat_metric.md) |
| **Used by** | [`std:real_ring`](/docs/verification/stdlib/real_ring.md) |
| **Axioms** | none |

## Definitions

```kxp
define Rat.Bounded(q: Rat, bound: Nat): Prop =>
    Nat.Le(Int.abs(Rat.num(q)), Nat.mul(bound, Rat.den(q)));

define Rat.EventuallyBounded(sequence: Nat -> Rat): Prop =>
    Exists(Nat, fn(bound) => Exists(Nat, fn(start) =>
        given(n: Nat) -> Nat.Le(start, n) -> Rat.Bounded(sequence(n), bound)));
```

## Lemmas

| Name | Meaning |
| --- | --- |
| `Rat.bounded_self(q)` | Every `q` is bounded by `Int.abs(Rat.num(q))`. |
| `Rat.bounded_neg`, `Rat.bounded_add`, `Rat.bounded_mul` | Bounds are preserved by negation, addition (`A + B`), and multiplication (`A * B`). |
| `Rat.bounded_of_near_one(a, b, close)` | If `|a - b| < 1`, then `a` is bounded by `Nat.succ(Int.abs(Rat.num(b)))`. |
| `Rat.distance_mul_right_lt`, `Rat.distance_mul_left_lt` | Distance bounds after multiplying by a bounded rational `c`. |
| `Rat.eventuallyBounded_const`, `Rat.eventuallyBounded_neg`, `Rat.eventuallyBounded_binary` | Eventual boundedness for constant, negated, and binary-combined sequences. |

## Extended declarations

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Analysis.rat_dist_neg` | `Rat.distance(Rat.neg(a), Rat.neg(b)) = Rat.distance(a, b)`. |

## Examples

```kxp
import "std:rat_bounds";

claim self_bounded(q: Rat): Rat.Bounded(q, Int.abs(Rat.num(q))) =>
    Rat.bounded_self(q);

claim const_seq_bounded(q: Rat): Rat.EventuallyBounded(fn(n) => q) =>
    Rat.eventuallyBounded_const(q);
```
