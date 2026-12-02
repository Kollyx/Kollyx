# `std:real_ring` — Real Expression Ring Laws and Cauchy Equivalence

Algebraic laws on `Real` expressions at three levels of precision (`Real.ApproxEq`, `Real.PointwiseEquiv`, and `Real.Equiv`), together with Cauchyness proofs for arithmetic operations.

```kxp
import "std:real_ring";
```

| | |
| --- | --- |
| **Source** | [`stdlib/real_ring.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/real_ring.kxp) |
| **Depends on** | [`std:real`](/docs/verification/stdlib/real.md), [`std:rat_bounds`](/docs/verification/stdlib/rat_bounds.md), [`std:relations`](/docs/verification/stdlib/relations.md) |
| **Used by** | [`std:real_value`](/docs/verification/stdlib/real_value.md), [`std:analysis`](/docs/verification/stdlib/analysis.md), [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Three levels of agreement

| Relation | Agreement | Available results |
| --- | --- | --- |
| `Real.ApproxEq(a, b)` | Equal `Rat` representations at every index `n`. | `Real.add_comm`, `Real.add_assoc`, `Real.add_zero`, `Real.zero_add`, `Real.mul_comm`, `Real.mul_assoc`, `Real.mul_one`, `Real.one_mul`, and congruence. |
| `Real.PointwiseEquiv(a, b)` | Equal rational values at every index under `Rat.Equiv`. | `Real.left_distrib`, `Real.right_distrib`, and congruence of addition, multiplication, and negation. |
| `Real.Equiv(a, b)` | Distance between approximants tends to zero. | `Real.equivalence`, `Real.equiv_refl`, `Real.equiv_symm`, `Real.equiv_trans`, `Real.equiv_add`, `Real.equiv_neg`, `Real.equiv_mul_right`, `Real.sub_self`, and conversions `Real.equiv_of_pointwise` / `Real.equiv_of_approxEq`. |

## Cauchy certification

`Real.Cauchy.neg`, `Real.Cauchy.add`, and `Real.Cauchy.eventuallyBounded` certify that Cauchy sequences are closed under negation and addition and are eventually bounded, supporting `Real.approximants_bounded`.

## Examples

```kxp
import "std:real_ring";

claim distribute(a: Real, b: Real, c: Real):
    Real.Equiv(Real.mul(a, Real.add(b, c)), Real.add(Real.mul(a, b), Real.mul(a, c))) =>
    Real.equiv_of_pointwise(Real.left_distrib(a, b, c));
```
