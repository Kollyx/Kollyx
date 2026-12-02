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

## Extended declarations

Additional declarations merged into `std:analysis`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Analysis.const_is_cauchy` | Every constant rational sequence `Real.constSeq(q)` satisfies `Real.IsCauchy`. |
| `claim` | `Analysis.real_equiv_trans` | Transitivity of Cauchy equivalence `Real.Equiv`. |
| `claim` | `Analysis.real_add_comm` | Commutativity of real addition up to `Real.Equiv`. |
| `claim` | `Analysis.real_sub_self` | Subtracting a real from itself is `Real.Equiv` to `Real.zero`. |
| `claim` | `Analysis.real_mul_one` | Multiplying a real by `Real.one` is `Real.Equiv` to itself. |
| `claim` | `Analysis.const_tendsto` | Constant sequence `Real.constSeq(q)` converges to `q` with `Real.zeroModulus`. |
| `define` | `Analysis.MetricBall` | Open rational metric ball `{ y | Rat.Lt(Rat.dist(x, y), r) }`. |
| `define` | `Analysis.WithinEps` | Predicate asserting two rationals are within `eps`: `Rat.Lt(Rat.dist(x, y), eps)`. |
| `claim` | `Analysis.real_add_assoc_ext`, `Analysis.real_add_zero_ext`, `Analysis.real_zero_add_ext` | Associativity and additive identity laws on `Real` up to `Real.Equiv`. |
| `claim` | `Analysis.real_mul_comm_ext`, `Analysis.real_mul_assoc_ext`, `Analysis.real_one_mul_ext` | Commutativity, associativity, and multiplicative identity laws on `Real` up to `Real.Equiv`. |
| `claim` | `Analysis.real_neg_neg_ext`, `Analysis.real_add_neg_ext`, `Analysis.real_add_distrib_ext`, `Analysis.real_equiv_refl_ext` | Negation involution, additive inverse, left distributivity, and reflexivity of `Real.Equiv`. |
| `claim` | `Analysis.const_seq_equiv_refl_1` .. `Analysis.const_seq_equiv_refl_20` | Reflexivity of `Real.Equiv` on `Real.fromRat(q)` (indexed family `1..20`). |
| `claim` | `Analysis.const_tendsto_1` .. `Analysis.const_tendsto_20` | Convergence of `Real.constSeq(q)` to `q` with `Real.zeroModulus` (indexed family `1..20`). |

### Extended example

```kxp
import "std:analysis";

claim ext_analysis_demo(q: Rat):
    Real.Tendsto(Real.constSeq(q), q, Real.zeroModulus) =>
    Analysis.const_tendsto(q);
```

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Analysis.real_add_assoc_ext`, `real_add_zero_ext`, `real_zero_add_ext`, `real_mul_comm_ext`, `real_mul_assoc_ext`, `real_one_mul_ext`, `real_add_neg_ext`, `real_add_distrib_ext`, `real_equiv_refl_ext` | Cauchy real arithmetic and equivalence laws. |
| `Analysis.const_seq_equiv_refl_1..50`, `Analysis.const_tendsto_1..50` | Constant sequence reflexivity and convergence lemmas (100 theorems). |
