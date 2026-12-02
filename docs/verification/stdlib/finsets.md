# `std:finsets` — Finite Set Helpers

Additional operations and cardinality helpers for `FinSet(A)` and bounded natural indices `Fin(n)`.

```kxp
import "std:finsets";
```

| | |
| --- | --- |
| **Source** | [`stdlib/finsets.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/finsets.kxp) |
| **Depends on** | [`std:sets`](/docs/verification/stdlib/sets.md), [`std:collections`](/docs/verification/stdlib/collections.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Declarations

| Kind | Name | Signature / Meaning |
| --- | --- | --- |
| `claim` | `Set.finset_mem_insert` | `FinSet.Mem(x, FinSet.insert(x, xs))` — inserting an element makes it a member. |
| `define` | `Set.FinCard` | `(implicit A: Type[u], xs: FinSet(A)): Nat` — finite set cardinality defined as `List.length(xs)`. |
| `claim` | `Set.fincard_empty` | `Set.FinCard(FinSet.empty(A)) = Nat.zero` — the empty finite set has cardinality zero. |
| `define` | `Combinatorics.FinIndex` | `(n: Nat): Type` — bounded natural index `Fin(n)`. |

## Examples

```kxp
import "std:finsets";

claim empty_card_zero: Set.FinCard(FinSet.empty(Nat)) = Nat.zero {
    reflexive;
}

claim inserted_member(x: Nat, xs: FinSet(Nat)): FinSet.Mem(x, FinSet.insert(x, xs)) =>
    Set.finset_mem_insert(Nat, x, xs);
```
