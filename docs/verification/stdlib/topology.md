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

| Kind | Name | Signature |
| --- | --- | --- |
| `data` | `Mathlib.Topology.Space` | `data Mathlib.Topology.Space levels(u)(X: Type[u], IsOpen: Set(X) -> Prop): Prop` |
| `define` | `Mathlib.Topology.IsClosed` | `define Mathlib.Topology.IsClosed levels(u)(implicit X: Type[u], openX: Set(X) -> Prop, s: Set(X)): Prop` |
| `define` | `Mathlib.Topology.Continuous` | `define Mathlib.Topology.Continuous levels(u, v)(implicit X: Type[u], implicit Y: Type[v], openX: Set(X) -> Prop, openY: Set(Y) -> Prop, f: X -> Y): Prop` |

## Examples

```kxp
import "std:topology";

claim closed_def(X: Type, T: Mathlib.Topology.Space(X), S: Set(X)):
    Mathlib.Topology.IsClosed(X, T, S) =
    Mathlib.Topology.Space.isOpen(X, T, Set.compl(S)) {
    reflexive;
}
```
