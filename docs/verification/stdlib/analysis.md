# `std:analysis` — Constructive Real Analysis

Certified $\varepsilon$-$N$ convergence for rational sequences, constant sequences, and constructive Cauchy/equivalence lemmas, without any axioms.

```kxp
import "std:analysis";
```

| | |
| --- | --- |
| **Source** | [`stdlib/analysis.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/analysis.kxp) |
| **Depends on** | [`std:order`](/docs/verification/stdlib/order.md), [`std:real_ring`](/docs/verification/stdlib/real.md#ring-laws) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Convergence (`Real.Tendsto`)

```kxp
define Real.Tendsto(sequence: Nat -> Rat, limit: Rat, modulus: Rat -> Nat): Prop =>
    given(eps: Rat) -> Rat.Lt(Rat.zero, eps) ->
    given(n: Nat) -> Nat.Le(modulus(eps), n) ->
    Rat.Lt(Rat.distance(sequence(n), limit), eps);
```

A sequence of rationals `sequence` converges to `limit` with convergence rate `modulus` when, for every positive `eps`, every index `n >= modulus(eps)` satisfies `|sequence(n) - limit| < eps`.

## Declarations

| Name | Signature / Meaning |
| --- | --- |
| `Real.Tendsto` | `(sequence: Nat -> Rat, limit: Rat, modulus: Rat -> Nat): Prop` — certified $\varepsilon$-$N$ convergence. |
| `Real.constSeq` | `(q: Rat): Nat -> Rat` — constant rational sequence `fn(n) => q`. |
| `Real.zeroModulus` | `(eps: Rat): Nat` — constant zero modulus `Nat.zero`. |
| `Real.const_tendsto` | `(q: Rat): Real.Tendsto(Real.constSeq(q), q, Real.zeroModulus)` — every constant sequence converges to its value. |
| `Real.const_cauchy` | `(q: Rat): Real.Cauchy(Real.constSeq(q), Real.zeroModulus)` — every constant sequence is Cauchy. |
| `Real.tendsto_pointwise_of_equiv` | `(a: Real, b: Real, h: Real.Equiv(a, b)): Real.Equiv(b, a)` — symmetry of real equivalence. |
| `Real.equiv_trans_chain` | `(a: Real, b: Real, c: Real, h1, h2): Real.Equiv(a, c)` — transitivity of real equivalence. |
| `Real.add_comm_real` | `(a: Real, b: Real): Real.Equiv(Real.add(a, b), Real.add(b, a))` — commutativity of real addition. |
| `Real.add_zero_real` | `(a: Real): Real.Equiv(Real.add(a, Real.zero), a)` — right additive identity on `Real`. |
| `Real.mul_one_real` | `(a: Real): Real.Equiv(Real.mul(a, Real.one), a)` — right multiplicative identity on `Real`. |
| `Real.limit_of_cauchy` | `(sequence, modulus, cert): Real` — constructs a certified `Real` from a Cauchy certificate. |

## Examples

```kxp
import "std:analysis";

claim const_converges(q: Rat): Real.Tendsto(Real.constSeq(q), q, Real.zeroModulus) =>
    Real.const_tendsto(q);

claim const_is_cauchy(q: Rat): Real.Cauchy(Real.constSeq(q), Real.zeroModulus) =>
    Real.const_cauchy(q);

claim equiv_refl(x: Real): Real.Equiv(x, x) => Real.equiv_refl(x);
```

All three claims check with `(no axioms)`.

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:analysis`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Analysis.const_is_cauchy` | `claim Mathlib.Analysis.const_is_cauchy(q: Rat): Real.Cauchy(Real.constSeq(q), Real.zeroModulus)` |
| `claim` | `Mathlib.Analysis.real_equiv_trans` | `claim Mathlib.Analysis.real_equiv_trans(a: Real, b: Real, c: Real, hab: Real.Equiv(a, b), hbc: Real.Equiv(b, c)): Real.Equiv(a, c)` |
| `claim` | `Mathlib.Analysis.real_add_comm` | `claim Mathlib.Analysis.real_add_comm(a: Real, b: Real): Real.Equiv(Real.add(a, b), Real.add(b, a))` |
| `claim` | `Mathlib.Analysis.real_sub_self` | `claim Mathlib.Analysis.real_sub_self(a: Real): Real.Equiv(Real.sub(a, a), Real.zero)` |
| `claim` | `Mathlib.Analysis.real_mul_one` | `claim Mathlib.Analysis.real_mul_one(a: Real): Real.Equiv(Real.mul(a, Real.one), a)` |
| `claim` | `Mathlib.Analysis.const_tendsto` | `claim Mathlib.Analysis.const_tendsto(q: Rat): Real.Tendsto(Real.constSeq(q), q, Real.zeroModulus)` |
| `define` | `Mathlib.Analysis.MetricBall` | `define Mathlib.Analysis.MetricBall(center: Rat, radius: Rat, x: Rat): Prop` |
| `define` | `Mathlib.Analysis.WithinEps` | `define Mathlib.Analysis.WithinEps(a: Rat, b: Rat, eps: Rat): Prop` |
