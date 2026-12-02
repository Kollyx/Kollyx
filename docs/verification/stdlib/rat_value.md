# `std:rat_value` — Quotient Rational Values

The quotient type `Rat.Value` of rational fractions modulo `Rat.Equiv`, together with its `Ring` and `CommRing` instances for the `ring` tactic.

```kxp
import "std:rat_value";
```

| | |
| --- | --- |
| **Source** | [`stdlib/rat_value.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/rat_value.kxp) |
| **Depends on** | [`std:rat_ring`](/docs/verification/stdlib/rat_ring.md), [`std:quot`](/docs/verification/stdlib/quot.md), [`std:classes`](/docs/verification/stdlib/classes.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | `Quot.sound` |

## Quotient type and operations

`Rat.Value` is defined as `Quot(Rat.Equiv)`, so equivalent fractions become propositionally equal (`=`).

| Name | Signature / Meaning |
| --- | --- |
| `Rat.Value` | `Type` — quotient `Quot(Rat.Equiv)`. |
| `Rat.Value.ofFraction(q)` | `Rat -> Rat.Value` — embeds a fraction `q` via `Quot.mk`. |
| `Rat.Value.zero`, `Rat.Value.one` | Embedded `Rat.zero` and `Rat.one`. |
| `Rat.Value.sound(h)` | `Rat.Equiv(a, b) -> Rat.Value.ofFraction(a) = Rat.Value.ofFraction(b)` (uses `Quot.sound`). |
| `Rat.Value.add`, `Rat.Value.mul`, `Rat.Value.neg` | Lifted addition, multiplication, and negation on `Rat.Value`. |

## Ring laws and instances

| Name | Statement |
| --- | --- |
| `Rat.Value.add_comm`, `Rat.Value.add_assoc`, `Rat.Value.add_zero`, `Rat.Value.zero_add` | Commutativity, associativity, and identity for `Rat.Value.add`. |
| `Rat.Value.add_neg`, `Rat.Value.neg_add` | Additive inverse laws on `Rat.Value`. |
| `Rat.Value.mul_comm`, `Rat.Value.mul_assoc`, `Rat.Value.mul_one`, `Rat.Value.one_mul` | Commutativity, associativity, and identity for `Rat.Value.mul`. |
| `Rat.Value.left_distrib`, `Rat.Value.right_distrib` | Distributivity of `Rat.Value.mul` over `Rat.Value.add`. |
| `Rat.Value.ring` | `Ring(Rat.Value, ...)` bundle. |
| `Rat.Value.commRing` | `CommRing(Rat.Value)` instance for `ring`. |

## Extended declarations

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Data.rat_add_comm` | Commutativity of `Rat.Value.add`. |
| `claim` | `Data.rat_mul_comm` | Commutativity of `Rat.Value.mul`. |

## Examples

```kxp
import "std:rat_value";

define half: Rat => Rat.fraction(Int.one, Nat.one);

claim halves: Rat.Value.add(Rat.Value.ofFraction(half), Rat.Value.ofFraction(half)) = Rat.Value.one {
    use Rat.Value.sound;
    reflexive;
}
```
