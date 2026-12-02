# `std:real_value` — Quotient Real Values

The quotient type `Real.Value` of Cauchy real expressions modulo `Real.Equiv`, together with its `Ring` and `CommRing` instances for the `ring` tactic.

```kxp
import "std:real_value";
```

| | |
| --- | --- |
| **Source** | [`stdlib/real_value.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/real_value.kxp) |
| **Depends on** | [`std:real_ring`](/docs/verification/stdlib/real_ring.md), [`std:quot`](/docs/verification/stdlib/quot.md), [`std:classes`](/docs/verification/stdlib/classes.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | `Quot.sound` |

## Quotient type and operations

`Real.Value` is defined as `Quot(Real.Equiv)`, turning Cauchy equivalence into kernel equality (`=`).

| Name | Signature / Meaning |
| --- | --- |
| `Real.Value` | `Type` — quotient `Quot(Real.Equiv)`. |
| `Real.Value.ofExpression(r)` | `Real -> Real.Value` — embeds a real expression via `Quot.mk`. |
| `Real.Value.ofRat(q)` | `Rat -> Real.Value` — embeds a rational via `Real.ofRat`. |
| `Real.Value.zero`, `Real.Value.one` | Embedded `Real.zero` and `Real.one`. |
| `Real.Value.sound(h)` | `Real.Equiv(a, b) -> Real.Value.ofExpression(a) = Real.Value.ofExpression(b)` (uses `Quot.sound`). |
| `Real.Value.ofRat_sound(h)` | `Rat.Equiv(a, b) -> Real.Value.ofRat(a) = Real.Value.ofRat(b)`. |
| `Real.Value.add`, `Real.Value.mul`, `Real.Value.neg`, `Real.Value.sub` | Lifted arithmetic operations on `Real.Value`. |

## Ring laws and instances

| Name | Statement |
| --- | --- |
| `Real.Value.add_comm`, `Real.Value.add_assoc`, `Real.Value.add_zero`, `Real.Value.zero_add` | Commutativity, associativity, and identity for `Real.Value.add`. |
| `Real.Value.add_neg`, `Real.Value.neg_add` | Additive inverse laws on `Real.Value`. |
| `Real.Value.mul_comm`, `Real.Value.mul_assoc`, `Real.Value.mul_one`, `Real.Value.one_mul` | Commutativity, associativity, and identity for `Real.Value.mul`. |
| `Real.Value.left_distrib`, `Real.Value.right_distrib` | Distributivity of `Real.Value.mul` over `Real.Value.add`. |
| `Real.Value.addMonoid`, `Real.Value.addGroup`, `Real.Value.mulMonoid` | Algebraic structure bundles on `Real.Value`. |
| `Real.Value.ring` | `Ring(Real.Value, ...)` bundle. |
| `Real.Value.commRing` | `CommRing(Real.Value)` instance for `ring`. |

## Examples

```kxp
import "std:real_value";

claim real_add_comm_demo(a: Real.Value, b: Real.Value):
    Real.Value.add(a, b) = Real.Value.add(b, a) =>
    Real.Value.add_comm(a, b);
```
