# `std:real` — Real numbers

Real numbers as exact expressions over rationals and certified Cauchy sequences, with rational approximations and an equivalence relation.

```kxp
import "std:real";
```

| | |
| --- | --- |
| **Source** | [`stdlib/real.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/real.kxp) |
| **Depends on** | [`std:logic`](/docs/verification/stdlib/logic.md), [`std:rationals`](/docs/verification/stdlib/rationals.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## The Cauchy condition

```kxp
define Real.Cauchy(sequence: Nat -> Rat, modulus: Rat -> Nat): Prop =>
    given(eps: Rat) -> Rat.Lt(Rat.zero, eps) -> given(i: Nat, j: Nat) ->
        Nat.Le(modulus(eps), i) -> Nat.Le(modulus(eps), j) ->
        Rat.Lt(Rat.distance(sequence(i), sequence(j)), eps);
```

A sequence of rationals is Cauchy with modulus `modulus` when, for every positive `eps`, any two terms after index `modulus(eps)` are closer than `eps`. The modulus makes the convergence rate explicit, as in constructive analysis: a real number given by a sequence also tells how far to go for a given precision.

## `Real`

```kxp
data Real {
    rational(value: Rat): Real;
    limit(sequence: Nat -> Rat, modulus: Rat -> Nat, certificate: Real.Cauchy(sequence, modulus)): Real;
    sum(left: Real, right: Real): Real;
    product(left: Real, right: Real): Real;
    opposite(value: Real): Real;
}
```

A `Real` is an expression tree: a rational constant, the limit of a certified Cauchy sequence, or a sum, product, or opposite of reals. A limit can only be built with a proof of the Cauchy condition, so every `Real` denotes a genuine real number.

| Name | Meaning |
| --- | --- |
| `Real.ofRat(q)` | The rational `q`. |
| `Real.zero`, `Real.one` | `0` and `1`. |
| `Real.add(a, b)` | `a + b` (`Real.sum`). |
| `Real.mul(a, b)` | `a · b` (`Real.product`). |
| `Real.neg(a)` | `−a` (`Real.opposite`). |
| `Real.sub(a, b)` | `a + (−b)`. |

## Approximation

| Name | Meaning |
| --- | --- |
| `Real.approximants(r)` | A sequence of rationals converging to `r`: constant for a rational, the sequence itself for a limit, and computed term by term for sums, products, and opposites. |
| `Real.approx(r, n)` | The `n`-th approximant, a `Rat`. It computes, so `reflexive` checks closed approximations. |

## Equality

```kxp
define Real.Equiv(a: Real, b: Real): Prop =>
    given(eps: Rat) -> Rat.Lt(Rat.zero, eps) -> Exists(Nat, fn(bound) =>
        given(n: Nat) -> Nat.Le(bound, n) -> Rat.Lt(Rat.distance(Real.approx(a, n), Real.approx(b, n)), eps));
```

Two reals are equivalent when the distance between their approximations tends to zero. Different expressions can denote the same real, so `Real.Equiv`, not `=`, is the equality of real numbers.

## Ring laws

Import [`std:real_ring`](/docs/verification/stdlib/real_ring.md) for the algebra of approximants and the metric equivalence proofs.

| Relation | Agreement | Available results |
| --- | --- | --- |
| `Real.ApproxEq(a, b)` | Equal rational representations at each index. | Associativity, commutativity and identities for addition and multiplication. |
| `Real.PointwiseEquiv(a, b)` | Equal rational values at each index under `Rat.Equiv`. | Distributivity and congruence of addition, multiplication and negation. |
| `Real.Equiv(a, b)` | Distance between approximants tends to zero. | `Real.equivalence`, congruence of addition, multiplication and negation, `Real.sub_self`, and conversion from either pointwise relation. |

`Real.modulus(r)` computes a modulus for the approximants of any real expression. `Real.approximants_cauchy(r)` certifies it using the Cauchy proofs for sums, products and negation.

```kxp
import "std:real_ring";

claim distribute(a: Real, b: Real, c: Real):
    Real.Equiv(Real.mul(a, Real.add(b, c)), Real.add(Real.mul(a, b), Real.mul(a, c))) =>
    Real.equiv_of_pointwise(Real.left_distrib(a, b, c));
```

## Real values

Import [`std:real_value`](/docs/verification/stdlib/real_value.md) to use `Real.Value`, the quotient by `Real.Equiv`. Construct values with `Real.Value.ofExpression(r)` or `Real.Value.ofRat(q)`. `Real.Value.ring` packages the ring laws, `Real.Value.mul_comm` proves commutativity of multiplication, `Real.Value.sub` defines subtraction, and `Real.Value.commRing` provides the `CommRing(Real.Value)` instance for `ring`. These quotient laws depend on `Quot.sound`. Division, ordered field laws and completeness are pending. For constructive $\varepsilon$-$N$ convergence (`Real.Tendsto`), see [`std:analysis`](/docs/verification/stdlib/analysis.md).

## Examples

```kxp
import "std:real";

define constant(n: Nat): Rat => Rat.zero;
define bound(eps: Rat): Nat => Nat.zero;

claim constant_cauchy: Real.Cauchy(constant, bound) => fn(eps, positive, i, j, hi, hj) => positive;

define zeroLimit: Real => Real.limit(constant, bound, constant_cauchy);

claim approximation: Rat.Equiv(Real.approx(Real.add(Real.one, Real.one), Nat.zero), Rat.ofNat(Nat.succ(Nat.one))) {
    reflexive;
}

claim limit_value: Real.approx(zeroLimit, Nat.one) = Rat.zero { reflexive; }
```

In `constant_cauchy`, every distance is `|0 − 0| = 0`, so the goal `Rat.Lt(Rat.distance(0, 0), eps)` reduces to the hypothesis `Rat.Lt(Rat.zero, eps)`.
