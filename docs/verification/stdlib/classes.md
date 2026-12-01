# `std:classes` — Notation and Algebraic Classes

The classes behind arithmetic notation (`+`, `*`, `-`, `0`, `1`, numerals), their instances for `Nat`, and the class `CommRing` with its laws written in notation. Instances for `Int`, `Rat`, and `Real` live in the modules that define their laws.

```kxp
import "std:classes";
```

| | |
| --- | --- |
| **Source** | [`stdlib/classes.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/classes.kxp) |
| **Depends on** | [`std:groups`](/docs/verification/stdlib/groups.md) |
| **Used by** | [`std:int_ring`](/docs/verification/stdlib/integers.md), [`std:ring`](/docs/verification/stdlib/ring.md), and through it `std:rat_ring`, `std:real_ring`, and [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

Classes, instances, and `instance` parameters are described in [Structures, classes, and notation](/docs/verification/proof-language.md#structures-classes-and-notation).

## Notation classes

| Class | Field | Notation |
| --- | --- | --- |
| `Zero(A)` | `zero: A` | `0` |
| `One(A)` | `one: A` | `1` |
| `Add(A)` | `add: A -> A -> A` | `a + b` |
| `Mul(A)` | `mul: A -> A -> A` | `a * b` |
| `Sub(A)` | `sub: A -> A -> A` | `a - b` |
| `Neg(A)` | `neg: A -> A` | `-a` |
| `OfNat(A)` | `ofNat: Nat -> A` | `2`, `3`, … |
| `LE(A)` | `le: A -> A -> Prop` | `a ≤ b`, `b ≥ a` |
| `LT(A)` | `lt: A -> A -> Prop` | `a < b`, `b > a` |

Each class `C` has the constructor `C.mk(A, value)` and a projection, such as `Add.add`, whose class argument is found by instance search.

## Instances

| Type | Instances | Defined in |
| --- | --- | --- |
| `Nat` | `Zero`, `One`, `Add` (`add`), `Mul` (`Nat.mul`), `Sub` (truncated `Nat.sub`), `OfNat` (a numeral is its own unary value), `LE` (`Nat.Le`), `LT` (`Nat.Lt`) | `std:classes` |
| `Int` | `CommRing`, and through it the arithmetic classes; `LE` (`Int.Le`), `LT` (`Int.Lt`) | [`std:int_ring`](/docs/verification/stdlib/integers.md) (`Int.commRing`) |
| `Rat` | `Zero`, `One`, `Add`, `Mul`, `Neg`, `Sub`, `OfNat`, `LE` (`Rat.Le`), `LT` (`Rat.Lt`) | `std:rat_ring` |
| `Real` | `Zero`, `One`, `Add`, `Mul`, `Neg`, `Sub`, `OfNat` | `std:real_ring` |

`Rat` and `Real` are not instances of `CommRing`: their laws hold up to `Rat.Equiv` or `Real.Equiv`, not the kernel's equality.

## `CommRing`

```kxp
class CommRing levels(u)(A: Type[u]) {
    add: A -> A -> A;
    mul: A -> A -> A;
    zero: A;
    one: A;
    neg: A -> A;
    ring: Ring(A, add, mul, zero, one, neg);
    mul_comm: given(a: A, b: A) -> mul(a, b) = mul(b, a);
}
```

The `ring` field reuses `Ring` from [`std:algebra`](/docs/verification/stdlib/algebra.md), so every theorem of [`std:groups`](/docs/verification/stdlib/groups.md) applies. The instances `CommRing.toAdd`, `toMul`, `toZero`, `toOne`, `toNeg`, `toSub` (`a - b` is `a + -b`), and `toOfNat` (`n` is `0 + 1 + … + 1`) give any commutative ring the notation.

| Lemma | Statement |
| --- | --- |
| `CommRing.add_assoc(a, b, c)` | `(a + b) + c = a + (b + c)` |
| `CommRing.add_comm(a, b)` | `a + b = b + a` |
| `CommRing.zero_add(a)`, `CommRing.add_zero(a)` | `0 + a = a`, `a + 0 = a` |
| `CommRing.neg_add_cancel(a)`, `CommRing.sub_self(a)` | `-a + a = 0`, `a - a = 0` |
| `CommRing.neg_neg(a)` | `-(-a) = a` |
| `CommRing.add_left_cancel(h)` | `a + b = a + c` gives `b = c` |
| `CommRing.mul_assoc(a, b, c)` | `(a * b) * c = a * (b * c)` |
| `CommRing.mul_comm'(a, b)` | `a * b = b * a` (`CommRing.mul_comm` is the field) |
| `CommRing.one_mul(a)`, `CommRing.mul_one(a)` | `1 * a = a`, `a * 1 = a` |
| `CommRing.left_distrib(a, b, c)`, `CommRing.right_distrib(a, b, c)` | `a * (b + c) = a * b + a * c`, `(a + b) * c = a * c + b * c` |
| `CommRing.mul_zero(a)`, `CommRing.zero_mul(a)` | `a * 0 = 0`, `0 * a = 0` |
| `CommRing.neg_mul(a, b)`, `CommRing.mul_neg(a, b)`, `CommRing.neg_mul_neg(a, b)` | Sign rules. |
| `CommRing.square_of_sum(a, b)` | `(a + b) * (a + b) = a * a + (a * b + b * a) + b * b` |

The class argument is an `instance` parameter, so a lemma is applied to the elements only: `CommRing.mul_zero(a)`.

## Examples

```kxp
import "std:int_ring";

claim small: 2 + 3 = 5 { reflexive; }

claim integers: (2 : Int) * 3 - 7 = -1 { reflexive; }

claim generic(A: Type, instance r: CommRing(A), a: A): a * 0 + a = a {
    rewrite CommRing.mul_zero(a), CommRing.zero_add(a);
}

claim on_int(a: Int, b: Int): -a * -b = a * b => CommRing.neg_mul_neg(a, b);
```

`generic` is proved once for every commutative ring; `on_int` applies a lemma of the class to `Int`, whose instance `Int.commRing` the search finds.
