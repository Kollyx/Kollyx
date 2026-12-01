# `std:all` — Everything

Loads every module of the standard library, including classical logic.

```kxp
import "std:all";
```

| | |
| --- | --- |
| **Source** | [`stdlib/all.kxp`](../../../crates/klx-proof/stdlib/all.kxp) |
| **Imports** | [`std:core`](core.md), [`std:bool`](bool.md), [`std:order`](order.md), [`std:divisibility`](divisibility.md), [`std:lists`](lists.md), [`std:relations`](relations.md), [`std:wellfounded`](wellfounded.md), [`std:algebra`](algebra.md), [`std:groups`](groups.md), [`std:int_ring`](integers.md), [`std:rat_ring`](rationals.md), [`std:rat_value`](rationals.md#rational-values), [`std:sets`](sets.md), [`std:real`](real.md), [`std:real_ring`](real.md#ring-laws), [`std:real_value`](real.md#real-values), [`std:linalg`](linalg.md), [`std:classical`](classical.md), [`std:quot`](quot.md), [`std:extensionality`](extensionality.md) |
| **Used by** | nothing |
| **Axioms** | `Classical.em`, `Classical.choice`, `propext`, and `Quot.sound`, tracked per declaration |

`all.kxp` contains only imports. `kollyx prove` reports `(no axioms)` for declarations whose proofs and dependencies use none of the available axioms.

Use `std:all` for exploration and for files that use several areas at once. For a smaller environment, import the specific modules, starting from [`std:core`](core.md).

## Example

```kxp
import "std:all";

claim subset_preorder: Preorder(Set(Nat), Set.Subset) => Set.subsetPreorder(Nat);

claim nat_monoid: Monoid(Nat, add, Nat.zero) => Nat.addMonoid;

claim excluded_middle(P: Prop): Or(P, Not(P)) => Classical.em(P);
```

The first two claims report `(no axioms)`; `excluded_middle` reports `(axioms: Classical.em)`.
