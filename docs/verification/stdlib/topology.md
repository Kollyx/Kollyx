# `std:topology` — Topological spaces

Topological spaces, closed sets, and continuous maps (including metric/topological helpers).

```kxp
import "std:topology";
```

| | |
| --- | --- |
| **Source** | [`stdlib/topology.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/topology.kxp) |
| **Depends on** | [`std:sets`](/docs/verification/stdlib/sets.md), [`std:analysis`](/docs/verification/stdlib/analysis.md) |
| **Used by** | — |
| **Axioms** | none |

## Mathlib extensions

| Kind | Name | Description |
| --- | --- | --- |
| `data` | `Mathlib.Topology.Space` | Topological space structure (`isOpen`, `open_univ`, `open_inter`, `open_union`). |
| `define` | `Mathlib.Topology.IsClosed` | Closed set predicate: complement `Set.compl(s)` is open. |
| `define` | `Mathlib.Topology.Continuous` | Continuity predicate: preimages of open sets are open. |

## Examples

```kxp
import "std:topology";

claim closed_def(X: Type, T: Mathlib.Topology.Space(X), S: Set(X)):
    Mathlib.Topology.IsClosed(X, T, S) =
    Mathlib.Topology.Space.isOpen(X, T, Set.compl(S)) {
    reflexive;
}
```
