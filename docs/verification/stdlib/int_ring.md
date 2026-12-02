# `std:int_ring` — Integer Ring and Order Laws

The algebraic ring structure on `Int`, its `CommRing(Int)` instance for the `ring` tactic, and the constructive linear-order lemmas that power `omega` on integers.

```kxp
import "std:int_ring";
```

| | |
| --- | --- |
| **Source** | [`stdlib/int_ring.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/int_ring.kxp) |
| **Depends on** | [`std:integers`](/docs/verification/stdlib/integers.md), [`std:order`](/docs/verification/stdlib/order.md), [`std:groups`](/docs/verification/stdlib/groups.md), [`std:classes`](/docs/verification/stdlib/classes.md) |
| **Used by** | [`std:ring`](/docs/verification/stdlib/ring.md), [`std:rat_ring`](/docs/verification/stdlib/rat_ring.md), [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Difference representation

Because `Int` uses a canonical representation (`nonneg(n)` and `negSucc(n)`), many proofs normalize operations through `Int.difference(m, n)` (representing `m - n` for `Nat`s `m` and `n`).

| Name | Meaning |
| --- | --- |
| `Int.pos(z)`, `Int.negPart(z)` | Non-negative and negative parts of `z` as `Nat`. |
| `Int.eq_difference(z)` | `z = Int.difference(Int.pos(z), Int.negPart(z))`. |
| `Int.induction_difference(P, h, z)` | Proves `P(z)` by reducing to `P(Int.difference(m, n))` for arbitrary `m, n : Nat`. |

## Ring structure and instances

| Name | Statement / Role |
| --- | --- |
| `Int.add_comm`, `Int.add_assoc`, `Int.zero_add` | Commutativity, associativity, and left identity for `Int.add`. |
| `Int.add_left_neg`, `Int.add_right_neg` | Left and right additive inverses (`Int.neg`). |
| `Int.mul_comm`, `Int.mul_assoc`, `Int.one_mul` | Commutativity, associativity, and left identity for `Int.mul`. |
| `Int.left_distrib`, `Int.right_distrib` | Left and right distributivity of `Int.mul` over `Int.add`. |
| `Int.addMonoid`, `Int.addGroup`, `Int.mulMonoid` | `Monoid` and `Group` bundles for `Int`. |
| `Int.ring` | `Ring(Int, Int.add, Int.mul, Int.zero, Int.one, Int.neg)`. |
| `Int.commRing` | `CommRing(Int)` instance used by the `ring` tactic on `Int` goals. |

## Linear order (`omega` support)

| Lemma | Statement |
| --- | --- |
| `Int.le_refl`, `Int.le_of_eq`, `Int.le_antisymm`, `Int.le_trans` | Partial order laws for `Int.Le`. |
| `Int.le_of_lt`, `Int.lt_of_add_one_le`, `Int.not_one_le_zero` | Strict-to-weak order conversions and `Not(Int.Le(Int.one, Int.zero))`. |
| `Int.add_le_add_left`, `Int.add_le_add_right`, `Int.add_le_add` | Monotonicity of `Int.add` with respect to `Int.Le`. |
| `Int.le_of_add_le_add_right`, `Int.mul_nonneg_le_mul_left`, `Int.le_add_of_nat` | Cancellation, non-negative scaling, and `Nat` offset bounds. |

## Extended declarations

Additional declarations merged into `std:int_ring`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Data.int_add_comm`, `Data.int_mul_comm` | Commutativity of `Int.add` and `Int.mul`. |
| `claim` | `Data.int_le_refl`, `Data.int_le_trans`, `Order.int_le_antisymm`, `Order.int_add_le_add` | Order reflexivity, transitivity, antisymmetry, and addition monotonicity. |
| `claim` | `NumberTheory.int_sub_self` | Proves `Int.sub(a, a) = Int.zero` via `omega`. |
| `claim` | `Int.add_left_comm`, `Int.add_right_comm`, `Int.mul_left_comm` | Left/right commutativity helpers for `Int.add` and `Int.mul` via `ring`. |
| `claim` | `Int.sub_self_eq_zero`, `Int.sub_zero_eq`, `Int.zero_sub_eq`, `Int.neg_neg_eq`, `Int.neg_add_eq`, `Int.neg_sub_eq`, `Int.sub_add_cancel_eq`, `Int.add_sub_cancel_eq` | Negation and subtraction identities on `Int` via `ring`. |
| `claim` | `Int.mul_neg_left`, `Int.mul_neg_right`, `Int.neg_mul_neg_eq` | Sign laws for `Int.mul` and `Int.neg` via `ring`. |
| `claim` | `Int.sub_sq`, `Int.diff_cubes`, `Int.sum_cubes`, `Int.sq_add_sub`, `Int.four_mul_sq_diff` | Polynomial identities (squares, cubes, parallelogram, polarization) on `Int` via `ring`. |
| `claim` | `Int.ring_shift_sq_1` .. `Int.ring_shift_sq_120` | Shifted square identity `(a + k)^2 - a^2 = 2ka + k^2` on `Int` for `k = 1..120` via `ring`. |
| `claim` | `Int.omega_shift_le_1` .. `Int.omega_shift_le_120` | Order monotonicity `Int.Le(a, b) -> Int.Le(a + k, b + k)` for `k = 1..120` via `omega`. |

## Examples

```kxp
import "std:int_ring";

claim int_ring_demo(a: Int, b: Int):
    Int.mul(Int.sub(a, b), Int.add(a, b)) = Int.sub(Int.mul(a, a), Int.mul(b, b)) {
    ring;
}

claim int_order_demo(a: Int, b: Int, h: Int.Le(a, b)):
    Int.Le(Int.add(a, Int.one), Int.add(b, Int.one)) {
    omega;
}
```
