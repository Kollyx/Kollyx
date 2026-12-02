# `std:integers` — Integers

The integers, with a representation in which every integer has exactly one form, and the ring operations and order on them.

```kxp
import "std:integers";
```

| | |
| --- | --- |
| **Source** | [`stdlib/integers.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/integers.kxp) |
| **Depends on** | [`std:naturals`](/docs/verification/stdlib/naturals.md), [`std:function`](/docs/verification/stdlib/function.md) |
| **Used by** | [`std:rationals`](/docs/verification/stdlib/rationals.md) |
| **Axioms** | none |

## Representation

```kxp
data Int {
    nonneg(n: Nat): Int;
    negSucc(n: Nat): Int;
}
```

| Value | Denotes |
| --- | --- |
| `Int.nonneg(n)` | `n` (0, 1, 2, …) |
| `Int.negSucc(n)` | `−(n + 1)` (−1, −2, …) |

This is Lean's representation. Because negative numbers start at `−1`, zero has a single form, `Int.nonneg(Nat.zero)`, and the kernel's `=` is the right equality on `Int`: two integers are equal exactly when they are the same value. Every operation below returns values in this canonical form, so closed computations are checked by `reflexive`.

## Constants and conversions

| Name | Value |
| --- | --- |
| `Int.zero` | `Int.nonneg(Nat.zero)` |
| `Int.one` | `Int.nonneg(Nat.one)` |
| `Int.ofNat(n)` | `Int.nonneg(n)` |
| `Int.abs(z)` | the absolute value, as a `Nat` |

## Operations

| Name | Computes | Notes |
| --- | --- | --- |
| `Int.neg(z)` | `−z` | `Int.neg(Int.zero)` is `Int.zero`; `nonneg(k + 1)` becomes `negSucc(k)`. |
| `Int.difference(a, b)` | `a − b` for naturals `a`, `b` | Helper that compares `a` and `b` with `Nat.leb` and subtracts the smaller from the larger. |
| `Int.add(a, b)` | `a + b` | Four cases on the signs; mixed signs go through `Int.difference`. |
| `Int.sub(a, b)` | `a − b` | `Int.add(a, Int.neg(b))`. |
| `Int.mul(a, b)` | `a · b` | Multiplies the magnitudes with `Nat.mul` and fixes the sign. |

## Order

| Name | Meaning |
| --- | --- |
| `Int.leb(a, b)` | `Bool.true` when `a ≤ b`. Negatives are below non-negatives; two negatives compare their magnitudes in reverse. |
| `Int.Le(a, b)` | The proposition `Int.leb(a, b) = Bool.true`. |
| `Int.Lt(a, b)` | The proposition `Int.leb(b, a) = Bool.false`, that is, not `b ≤ a`. |

Because `Int.Le` and `Int.Lt` are equations between booleans, a closed comparison is proved by `reflexive`.

## Lemmas

| Lemma | Statement |
| --- | --- |
| `Int.neg_neg(z)` | `Int.neg(Int.neg(z)) = z` |
| `Int.neg_zero` | `Int.neg(Int.zero) = Int.zero` |
| `Int.neg_injective` | `Function.Injective(Int.neg)` |
| `Int.abs_neg(z)` | `Int.abs(Int.neg(z)) = Int.abs(z)` |
| `Int.abs_mul(a, b)` | `Int.abs(Int.mul(a, b)) = Nat.mul(Int.abs(a), Int.abs(b))` |
| `Int.add_zero(z)` | `Int.add(z, Int.zero) = z` |
| `Int.mul_zero(z)`, `Int.zero_mul(z)`, `Int.mul_one(z)` | Multiplication by zero and one. |
| `Int.ofNat_add(m, n)`, `Int.ofNat_mul(m, n)` | `Int.ofNat` preserves addition and multiplication. |
| `Int.ofNat_injective` | `Function.Injective(Int.ofNat)` |
| `Int.neg_ne_zero_of_succ(n)` | `Not(Int.negSucc(n) = Int.zero)` |

## Current scope

Import [`std:int_ring`](/docs/verification/stdlib/int_ring.md) for the additive group, the multiplicative monoid, both distributive laws, and constructive linear-order lemmas. `Int.ring` packages the ring laws, `Int.commRing` provides the `CommRing(Int)` instance for `ring`, and `Int.le_refl`, `Int.le_of_eq`, `Int.le_antisymm`, `Int.le_trans`, `Int.le_of_lt`, `Int.lt_of_add_one_le`, `Int.not_one_le_zero`, `Int.add_le_add_left`, `Int.add_le_add_right`, `Int.add_le_add`, `Int.le_of_add_le_add_right`, `Int.mul_nonneg_le_mul_left`, and `Int.le_add_of_nat` power `omega` on `Int`. These claims use no axioms. See [`int_ring.md`](/docs/verification/stdlib/int_ring.md) for the full reference.

## Examples

```kxp
import "std:integers";

define minusOne: Int => Int.negSucc(Nat.zero);
define two: Int => Int.ofNat(Nat.succ(Nat.one));

claim cancel: Int.add(Int.negSucc(Nat.one), two) = Int.zero { reflexive; }
claim negate: Int.neg(minusOne) = Int.one { reflexive; }
claim square: Int.mul(minusOne, minusOne) = Int.one { reflexive; }
claim subtract: Int.sub(Int.one, two) = minusOne { reflexive; }
claim below: Int.Lt(minusOne, Int.zero) { reflexive; }
claim magnitude: Int.abs(Int.negSucc(Nat.one)) = Nat.succ(Nat.one) { reflexive; }
```

## Extended declarations

Additional declarations merged into `std:int_ring`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Data.int_add_comm` | Commutativity of `Int.add`. |
| `claim` | `Data.int_mul_comm` | Commutativity of `Int.mul`. |
| `claim` | `Data.int_le_refl` | Reflexivity of `Int.Le`. |
| `claim` | `Data.int_le_trans` | Transitivity of `Int.Le`. |
| `claim` | `Order.int_le_antisymm` | Antisymmetry of `Int.Le`. |
| `claim` | `Order.int_add_le_add` | Monotonicity of `Int.add` with respect to `Int.Le`. |
| `claim` | `NumberTheory.int_sub_self` | Proves `Int.sub(a, a) = Int.zero` via `omega`. |
| `claim` | `Int.add_left_comm`, `Int.add_right_comm`, `Int.mul_left_comm` | Left/right commutativity helpers for `Int.add` and `Int.mul` via `ring`. |
| `claim` | `Int.sub_self_eq_zero`, `Int.sub_zero_eq`, `Int.zero_sub_eq`, `Int.neg_neg_eq`, `Int.neg_add_eq`, `Int.neg_sub_eq`, `Int.sub_add_cancel_eq`, `Int.add_sub_cancel_eq` | Negation and subtraction identities on `Int` via `ring`. |
| `claim` | `Int.mul_neg_left`, `Int.mul_neg_right`, `Int.neg_mul_neg_eq` | Sign laws for `Int.mul` and `Int.neg` via `ring`. |
| `claim` | `Int.sub_sq`, `Int.diff_cubes`, `Int.sum_cubes`, `Int.sq_add_sub`, `Int.four_mul_sq_diff` | Polynomial identities (squares, cubes, parallelogram, polarization) on `Int` via `ring`. |
| `claim` | `Int.ring_shift_sq_1` .. `Int.ring_shift_sq_120` | Shifted square identity `(a + k)^2 - a^2 = 2ka + k^2` on `Int` for `k = 1..120` via `ring`. |
| `claim` | `Int.omega_shift_le_1` .. `Int.omega_shift_le_120` | Order monotonicity `Int.Le(a, b) -> Int.Le(a + k, b + k)` for `k = 1..120` via `omega`. |

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Data.int_add_comm`, `int_mul_comm`, `int_le_refl`, `int_le_trans`, `Order.int_le_antisymm`, `int_add_le_add`, `NumberTheory.int_sub_self` | Core integer commutativity, order, and subtraction lemmas. |
