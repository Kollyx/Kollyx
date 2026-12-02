# `std:order` — Order on the Naturals

The order theory of `Nat`: antisymmetry and totality of `Nat.Le`, the strict order `Nat.Lt`, monotonicity of addition and multiplication, the agreement between `Nat.leb` and `Nat.Le`, `max` and `min`, strong induction, and the proof that `Nat.Le` is a total order.

```kxp
import "std:order";
```

| | |
| --- | --- |
| **Source** | [`stdlib/order.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/order.kxp) |
| **Depends on** | [`std:bool`](/docs/verification/stdlib/bool.md), [`std:sets`](/docs/verification/stdlib/sets.md) (for `PartialOrder` and `TotalOrder`) |
| **Used by** | [`std:divisibility`](/docs/verification/stdlib/divisibility.md), [`std:lists`](/docs/verification/stdlib/lists.md), [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

`Nat.Le` and `Nat.Lt` are defined in [`std:naturals`](/docs/verification/stdlib/naturals.md): `Nat.Lt(m, n)` is `Nat.Le(Nat.succ(m), n)`.

## The order

| Lemma | Statement |
| --- | --- |
| `Nat.le_antisymm(h1, h2)` | `Nat.Le(a, b)` and `Nat.Le(b, a)` give `a = b`. |
| `Nat.le_total(m, n)` | `Or(Nat.Le(m, n), Nat.Le(n, m))` |
| `Nat.le_zero(h)` | `Nat.Le(n, Nat.zero)` gives `n = Nat.zero`. |
| `Nat.le_of_eq(h)` | `m = n` gives `Nat.Le(m, n)`. |
| `Nat.le_step(h)` | `Nat.Le(m, n)` gives `Nat.Le(m, Nat.succ(n))`. |
| `Nat.eq_or_lt_of_le(h)` | `Nat.Le(m, n)` gives `Or(m = n, Nat.Lt(m, n))`. |
| `Nat.lt_or_ge(m, n)` | `Or(Nat.Lt(m, n), Nat.Le(n, m))` |
| `Nat.lt_trichotomy(m, n)` | `Or(Nat.Lt(m, n), Or(m = n, Nat.Lt(n, m)))` |

## The strict order

| Lemma | Statement |
| --- | --- |
| `Nat.lt_irrefl(n)` | `Not(Nat.Lt(n, n))` |
| `Nat.le_of_lt(h)` | `Nat.Lt(m, n)` gives `Nat.Le(m, n)`. |
| `Nat.zero_lt_succ(n)` | `Nat.Lt(Nat.zero, Nat.succ(n))` |
| `Nat.succ_lt_succ(h)` | `Nat.Lt(m, n)` gives `Nat.Lt(Nat.succ(m), Nat.succ(n))`. |
| `Nat.not_lt_zero(n)` | `Not(Nat.Lt(n, Nat.zero))` |
| `Nat.lt_trans`, `Nat.lt_of_lt_of_le`, `Nat.lt_of_le_of_lt` | Transitivity, mixing `Le` and `Lt`. |
| `Nat.lt_asymm(h)` | `Nat.Lt(m, n)` gives `Not(Nat.Lt(n, m))`. |
| `Nat.not_le_of_lt(h)`, `Nat.lt_of_not_le(h)` | `Nat.Lt(m, n)` is `Not(Nat.Le(n, m))`, in both directions. |

## Order and arithmetic

| Lemma | Statement |
| --- | --- |
| `Nat.le_add_right(n, k)`, `Nat.le_add_left(n, k)` | `Nat.Le(n, add(n, k))` and `Nat.Le(n, add(k, n))` |
| `Nat.add_le_add_right(h, k)`, `Nat.add_le_add_left(h, k)` | Adding `k` on either side preserves `Nat.Le`. |
| `Nat.add_le_add(h1, h2)` | `Nat.Le(a, b)` and `Nat.Le(c, d)` give `Nat.Le(add(a, c), add(b, d))`. |
| `Nat.le_of_add_le_add_right(k, h)` | Cancel `k` on the right of `Nat.Le`. |
| `Nat.mul_le_mul_left(h, k)`, `Nat.mul_le_mul_right(h, k)` | Multiplying by `k` preserves `Nat.Le`. |

## Boolean comparison

| Lemma | Statement |
| --- | --- |
| `Nat.le_of_leb(m, n, h)` | `Nat.leb(m, n) = Bool.true` gives `Nat.Le(m, n)`. |
| `Nat.leb_of_le(h)` | `Nat.Le(m, n)` gives `Nat.leb(m, n) = Bool.true`. |
| `Nat.leb_iff_le(m, n)` | Both directions as an `Iff`. |
| `Nat.lt_of_leb_false(h)` | `Nat.leb(m, n) = Bool.false` gives `Nat.Lt(n, m)`. |

## `max` and `min`

```kxp
define Nat.max(m: Nat, n: Nat): Nat => Bool.ifThenElse(Nat.leb(m, n), n, m);
define Nat.min(m: Nat, n: Nat): Nat => Bool.ifThenElse(Nat.leb(m, n), m, n);
```

| Lemma | Statement |
| --- | --- |
| `Nat.le_max_left`, `Nat.le_max_right` | `m` and `n` are below `Nat.max(m, n)`. |
| `Nat.max_le(hm, hn)` | `Nat.max(m, n)` is the least upper bound. |
| `Nat.min_le_left`, `Nat.min_le_right` | `Nat.min(m, n)` is below `m` and `n`. |
| `Nat.le_min(hm, hn)` | `Nat.min(m, n)` is the greatest lower bound. |
| `Nat.max_comm`, `Nat.min_comm`, `Nat.max_self`, `Nat.min_self` | Commutativity and idempotence. |

## Induction and well-ordering

```kxp
claim Nat.strong_induction(P: Nat -> Prop,
    step: given(n: Nat) -> (given(m: Nat) -> Nat.Lt(m, n) -> P(m)) -> P(n), n: Nat): P(n)
```

`Nat.strong_induction` proves `P(n)` from a step that may assume `P` for every smaller number. It is proved by ordinary induction on the statement "`P` holds below `n`", so it needs no axiom.

`Nat.no_infinite_descent(P, descend, n)` proves `Not(P(n))` when every `n` with `P(n)` has a smaller `m` with `P(m)`: Fermat's method of infinite descent.

## Order structures

| Claim | Statement |
| --- | --- |
| `Nat.le_partialOrder` | `PartialOrder(Nat, Nat.Le)` |
| `Nat.le_totalOrder` | `TotalOrder(Nat, Nat.Le)` |

## Examples

```kxp
import "std:order";

claim bigger(n: Nat): Nat.Le(n, Nat.max(n, Nat.succ(n))) => Nat.le_max_left(n, Nat.succ(n));

claim compare(m: Nat, n: Nat): Or(Nat.Lt(m, n), Or(m = n, Nat.Lt(n, m))) => Nat.lt_trichotomy(m, n);

claim sum_mono(a: Nat, b: Nat, h: Nat.Le(a, b)): Nat.Le(add(a, a), add(b, b)) => Nat.add_le_add(h, h);

// Every natural number is reached by strong induction.
claim everything_reached(n: Nat): True =>
    Nat.strong_induction(fn(k) => True, fn(k, below) => True.intro, n);
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:order`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Mathlib.Order.preorder_refl` | Reflexivity of `Nat.Le`. |
| `claim` | `Mathlib.Order.partial_antisymm` | Antisymmetry of `Nat.Le`. |
| `claim` | `Mathlib.Order.total_dichotomy` | Totality (dichotomy) of `Nat.Le`. |
| `claim` | `Mathlib.Order.nat_le_max_left` | `Nat.Le(a, Nat.max(a, b))`. |
| `claim` | `Mathlib.Order.nat_min_le_right` | `Nat.Le(Nat.min(a, b), b)`. |
| `define` | `Mathlib.Order.UpperBound` | Upper bound predicate `given(x: A) -> P(x) -> le(x, u)`. |
| `define` | `Mathlib.Order.LowerBound` | Lower bound predicate `given(x: A) -> P(x) -> le(l, x)`. |
| `define` | `Mathlib.Order.Monotone` | Monotonicity predicate for `f : A -> B` between ordered types. |
| `claim` | `Mathlib.Order.monotone_id` | The identity function is monotone with respect to `Nat.Le`. |
| `define` | `Mathlib.Order.GaloisConnection` | Galois connection `leB(l(a), b) <-> leA(a, u(b))`. |
| `claim` | `Mathlib.Order.nat_le_antisymm` | Antisymmetry of `Nat.Le` in `Mathlib.Order`. |
| `claim` | `Mathlib.Order.nat_lt_trans` | Transitivity of `Nat.Lt`. |
