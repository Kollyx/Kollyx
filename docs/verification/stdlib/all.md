# `std:all` — Everything

Loads every module of the standard library, including classical logic.

```kxp
import "std:all";
```

| | |
| --- | --- |
| **Source** | [`stdlib/all.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/all.kxp) |
| **Imports** | [`std:core`](/docs/verification/stdlib/core.md), [`std:bool`](/docs/verification/stdlib/bool.md), [`std:order`](/docs/verification/stdlib/order.md), [`std:divisibility`](/docs/verification/stdlib/divisibility.md), [`std:lists`](/docs/verification/stdlib/lists.md), [`std:relations`](/docs/verification/stdlib/relations.md), [`std:wellfounded`](/docs/verification/stdlib/wellfounded.md), [`std:algebra`](/docs/verification/stdlib/algebra.md), [`std:groups`](/docs/verification/stdlib/groups.md), [`std:decidable`](/docs/verification/stdlib/decidable.md), [`std:int_ring`](/docs/verification/stdlib/integers.md), [`std:ring`](/docs/verification/stdlib/ring.md), [`std:rat_ring`](/docs/verification/stdlib/rationals.md), [`std:rat_value`](/docs/verification/stdlib/rationals.md#rational-values), [`std:sets`](/docs/verification/stdlib/sets.md), [`std:real`](/docs/verification/stdlib/real.md), [`std:real_ring`](/docs/verification/stdlib/real.md#ring-laws), [`std:real_value`](/docs/verification/stdlib/real.md#real-values), [`std:analysis`](/docs/verification/stdlib/analysis.md), [`std:linalg`](/docs/verification/stdlib/linalg.md), [`std:classical`](/docs/verification/stdlib/classical.md), [`std:quot`](/docs/verification/stdlib/quot.md), [`std:extensionality`](/docs/verification/stdlib/extensionality.md) |
| **Used by** | nothing |
| **Axioms** | `Classical.em`, `Classical.choice`, `propext`, and `Quot.sound`, tracked per declaration |

`all.kxp` contains only imports. `kollyx prove` reports `(no axioms)` for declarations whose proofs and dependencies use none of the available axioms.

Use `std:all` for exploration and for files that use several areas at once. For a smaller environment, import the specific modules, starting from [`std:core`](/docs/verification/stdlib/core.md).

## Example

```kxp
import "std:all";

claim subset_preorder: Preorder(Set(Nat), Set.Subset) => Set.subsetPreorder(Nat);

claim nat_monoid: Monoid(Nat, add, Nat.zero) => Nat.addMonoid;

claim excluded_middle(P: Prop): Or(P, Not(P)) => Classical.em(P);
```

The first two claims report `(no axioms)`; `excluded_middle` reports `(axioms: Classical.em)`.
