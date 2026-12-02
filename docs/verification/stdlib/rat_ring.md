# `std:rat_ring` — Rational Fraction Ring Laws

Ring laws, equivalence properties, and congruence lemmas for rational fractions `Rat` (up to `Rat.Equiv`), without using any axioms.

```kxp
import "std:rat_ring";
```

| | |
| --- | --- |
| **Source** | [`stdlib/rat_ring.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/rat_ring.kxp) |
| **Depends on** | [`std:int_ring`](/docs/verification/stdlib/int_ring.md), [`std:rationals`](/docs/verification/stdlib/rationals.md) |
| **Used by** | [`std:rat_value`](/docs/verification/stdlib/rat_value.md), [`std:rat_metric`](/docs/verification/stdlib/rat_metric.md), [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Fraction normalization and extensionality

| Lemma | Statement |
| --- | --- |
| `Rat.eta(q)` | `Rat.fraction(Rat.num(q), Nat.pred(Rat.den(q))) = q` |
| `Rat.ext(hn, hd)` | Two `Rat` values with equal numerators (`Rat.num`) and denominators (`Rat.den`) are equal. |
| `Rat.den_ne_zero(q)` | `Not(Rat.den(q) = Nat.zero)` |
| `Rat.den_mul(a, b)`, `Rat.den_add(a, b)`, `Rat.den_neg(a)` | Denominator formulas for product, sum, and negation. |

## Monoid and ring laws on fractions

Addition and multiplication on `Rat` satisfy commutativity, associativity, and identity laws directly as `=`, while additive inverse and distributivity hold up to `Rat.Equiv` (because fractions are not reduced automatically).

| Lemma | Statement |
| --- | --- |
| `Rat.add_comm`, `Rat.add_assoc`, `Rat.add_zero`, `Rat.zero_add` | `CommMonoid` laws for `Rat.add` and `Rat.zero`. |
| `Rat.mul_comm`, `Rat.mul_assoc`, `Rat.mul_one`, `Rat.one_mul` | `CommMonoid` laws for `Rat.mul` and `Rat.one`. |
| `Rat.addCommMonoid`, `Rat.mulCommMonoid` | `CommMonoid` bundles for `Rat.add` and `Rat.mul`. |
| `Rat.add_neg(a)` | `Rat.Equiv(Rat.add(a, Rat.neg(a)), Rat.zero)` |
| `Rat.left_distrib`, `Rat.right_distrib` | Distributivity of `Rat.mul` over `Rat.add` up to `Rat.Equiv`. |

## Equivalence and congruence

| Lemma | Statement |
| --- | --- |
| `Rat.equiv_symm`, `Rat.equiv_trans`, `Rat.equiv_of_eq` | Symmetry, transitivity, and lifting `=` to `Rat.Equiv`. |
| `Rat.add_equiv_left`, `Rat.add_equiv` | `Rat.add` respects `Rat.Equiv`. |
| `Rat.mul_equiv_left`, `Rat.mul_equiv` | `Rat.mul` respects `Rat.Equiv`. |
| `Rat.neg_equiv` | `Rat.neg` respects `Rat.Equiv`. |

## Examples

```kxp
import "std:rat_ring";

claim rat_add_comm_demo(a: Rat, b: Rat): Rat.add(a, b) = Rat.add(b, a) =>
    Rat.add_comm(a, b);

claim rat_add_neg_demo(a: Rat): Rat.Equiv(Rat.add(a, Rat.neg(a)), Rat.zero) =>
    Rat.add_neg(a);
```
