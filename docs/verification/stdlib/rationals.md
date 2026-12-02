# `std:rationals` — Rational numbers

Fractions of integers with a positive denominator, exact arithmetic on them, and comparison by cross multiplication.

```kxp
import "std:rationals";
```

| | |
| --- | --- |
| **Source** | [`stdlib/rationals.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/rationals.kxp) |
| **Depends on** | [`std:integers`](/docs/verification/stdlib/integers.md), [`std:collections`](/docs/verification/stdlib/collections.md) |
| **Used by** | [`std:real`](/docs/verification/stdlib/real.md), [`std:core`](/docs/verification/stdlib/core.md) |
| **Axioms** | none |

## Representation

```kxp
data Rat { fraction(numerator: Int, denominatorPred: Nat): Rat; }
```

`Rat.fraction(p, d)` denotes `p / (d + 1)`. Storing the predecessor of the denominator makes a zero denominator impossible to write, so every value is a valid fraction without a side condition.

Fractions are **not reduced**: `1/2` and `2/4` are different values. Compare rationals with `Rat.Equiv`, not with `=`:

```kxp
define Rat.Equiv(a: Rat, b: Rat): Prop => Rat.scaled(a, b) = Rat.scaled(b, a);
```

`Rat.Equiv(a, b)` holds when `num(a) · den(b) = num(b) · den(a)`.

## Construction and access

In `std:rat_ring`, `Rat.add_equiv`, `Rat.mul_equiv`, and `Rat.neg_equiv` prove congruence for `Rat.Equiv`. The inverse and distributive laws also use `Rat.Equiv`. These proofs use no axioms.

| Name | Meaning |
| --- | --- |
| `Rat.fraction(p, d)` | `p / (d + 1)` |
| `Rat.make(p, n)` | `p / n` with the full denominator; returns `Option.none(Rat)` when `n` is zero and `Option.some(Rat, …)` otherwise. |
| `Rat.num(q)` | The numerator, an `Int`. |
| `Rat.den(q)` | The denominator, a positive `Nat` (`d + 1`). |
| `Rat.ofInt(n)`, `Rat.ofNat(n)` | `n / 1` |
| `Rat.zero`, `Rat.one` | `0 / 1` and `1 / 1` |

## Arithmetic

| Name | Computes | Definition |
| --- | --- | --- |
| `Rat.add(a, b)` | `a + b` | `(num(a)·den(b) + num(b)·den(a)) / (den(a)·den(b))` |
| `Rat.neg(a)` | `−a` | Negates the numerator. |
| `Rat.sub(a, b)` | `a − b` | `Rat.add(a, Rat.neg(b))` |
| `Rat.mul(a, b)` | `a · b` | Multiplies numerators and denominators. |
| `Rat.abs(a)` | absolute value of `a` | Absolute value of the numerator. |
| `Rat.distance(a, b)` | absolute value of `a − b` | Used by the Cauchy condition of [`std:real`](/docs/verification/stdlib/real.md). |
| `Rat.reciprocal(q)` | `1 / q` | `Option.none(Rat)` when the numerator is zero; the sign moves to the numerator. |
| `Rat.div(a, b)` | `a / b` | `Option.none(Rat)` when `b` is zero. |

The helpers `Rat.scaled(a, b)` (`num(a) · den(b)`, an `Int`) and `Rat.commonDenPred(a, b)` (the stored form of `den(a) · den(b)`) implement the definitions above.

Division returns an `Option` because the type does not exclude a zero divisor. Pattern-match the result with `Option.rec`, or compare it with an expected value by `reflexive`.

## Order

| Name | Meaning |
| --- | --- |
| `Rat.Equiv(a, b)` | `a` and `b` denote the same rational. |
| `Rat.Le(a, b)` | `a ≤ b`, compared by cross multiplication with `Int.Le`. |
| `Rat.Lt(a, b)` | `a < b`. |
| `Rat.equiv_refl(a)` | `Rat.Equiv(a, a)`. |

Denominators are positive, so cross multiplication preserves the order and the comparisons are correct without normalizing first.

## Rational values

`std:rat_value` provides `Rat.Value`, the quotient of fractions by `Rat.Equiv`. `Rat.Value.ofFraction(q)` embeds a fraction and `Rat.Value.sound` turns a proof of rational equivalence into an equation. `Rat.Value.ring` assembles the laws for `Rat.Value.add`, `Rat.Value.mul`, `Rat.Value.neg`, `Rat.Value.sub`, `Rat.Value.zero`, and `Rat.Value.one`, and `Rat.Value.commRing` provides the `CommRing(Rat.Value)` instance for `ring`. Quotient arithmetic uses `Quot.sound`. Reciprocal and division are available on fractions through `Rat.reciprocal` and `Rat.div`.

```kxp
import "std:rat_value";

define half: Rat => Rat.fraction(Int.one, Nat.one);

claim halves: Rat.Value.add(Rat.Value.ofFraction(half), Rat.Value.ofFraction(half)) = Rat.Value.one {
    use Rat.Value.sound;
    reflexive;
}
```

## Rational distance

`std:rat_metric` proves symmetry of `Rat.distance(a, b)`, the triangle bound at half the target precision, and distance bounds for addition and negation. `std:rat_bounds` provides `Rat.Bounded(q, n)` for `|q| ≤ n` and a bound on the distance after multiplying by a bounded fraction. These modules use no axioms.

## Examples

```kxp
import "std:rationals";

define half: Rat => Rat.fraction(Int.one, Nat.one);
define twoQuarters: Rat => Rat.fraction(Int.ofNat(Nat.succ(Nat.one)), Nat.succ(Nat.succ(Nat.one)));

claim same_value: Rat.Equiv(half, twoQuarters) { reflexive; }
claim halves: Rat.Equiv(Rat.add(half, half), Rat.one) { reflexive; }
claim product: Rat.Equiv(Rat.mul(half, half), Rat.fraction(Int.one, Nat.succ(Nat.succ(Nat.one)))) { reflexive; }
claim half_below_one: Rat.Lt(half, Rat.one) { reflexive; }
claim no_division: Rat.div(Rat.one, Rat.zero) = Option.none(Rat) { reflexive; }
claim make_zero: Rat.make(Int.one, Nat.zero) = Option.none(Rat) { reflexive; }
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:rat_bounds`, `std:rat_metric`, `std:rat_value`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Analysis.rat_dist_neg` | `claim Mathlib.Analysis.rat_dist_neg(a: Rat, b: Rat): Rat.distance(Rat.neg(a), Rat.neg(b)) = Rat.distance(a, b)` |
| `claim` | `Mathlib.Analysis.rat_dist_comm` | `claim Mathlib.Analysis.rat_dist_comm(a: Rat, b: Rat): Rat.distance(a, b) = Rat.distance(b, a)` |
| `claim` | `Mathlib.Data.rat_add_comm` | `claim Mathlib.Data.rat_add_comm(a: Rat.Value, b: Rat.Value): Rat.Value.add(a, b) = Rat.Value.add(b, a)` |
| `claim` | `Mathlib.Data.rat_mul_comm` | `claim Mathlib.Data.rat_mul_comm(a: Rat.Value, b: Rat.Value): Rat.Value.mul(a, b) = Rat.Value.mul(b, a)` |
