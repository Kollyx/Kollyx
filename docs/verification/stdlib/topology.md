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

## Extended declarations

| Kind | Name | Description |
| --- | --- | --- |
| `data` | `Topology.Space` | Topological space structure (`isOpen`, `open_univ`, `open_inter`, `open_union`). |
| `define` | `Topology.IsClosed` | Closed set predicate: complement `Set.compl(s)` is open. |
| `define` | `Topology.Continuous` | Continuity predicate: preimages of open sets are open. |
| `claim` | `Topology.continuous_id` | The identity map `Function.id` is continuous. |
| `claim` | `Topology.continuous_comp` | Composition of continuous maps is continuous. |
| `claim` | `Topology.open_univ_of_space`, `Topology.open_empty_of_space`, `Topology.open_inter_of_space` | Projections from `Topology.Space` for open universe, empty set, and binary intersection. |

## Examples

```kxp
import "std:topology";

claim closed_def(X: Type, openX: Set(X) -> Prop, S: Set(X)):
    Topology.IsClosed(openX, S) = openX(Set.compl(S)) {
    reflexive;
}
```

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Topology.continuous_id`, `continuous_comp`, `open_univ_of_space`, `open_empty_of_space`, `open_inter_of_space` | Continuity of identity and composition, and open-set projections from `Topology.Space`. |
