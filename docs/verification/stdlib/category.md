# `std:category` — Category theory helpers

Quivers, identity morphisms, and naturality squares.

```kxp
import "std:category";
```

| | |
| --- | --- |
| **Source** | [`stdlib/category.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/category.kxp) |
| **Depends on** | [`std:logic`](/docs/verification/stdlib/logic.md), [`std:function`](/docs/verification/stdlib/function.md) |
| **Used by** | — |
| **Axioms** | none |

## Declarations

| Kind | Name | Description |
| --- | --- | --- |
| `data` | `Mathlib.Category.Quiver` | Directed multigraph / quiver structure on `V` with `Hom : V -> V -> Type`. |
| `define` | `Mathlib.Category.IdMap` | Identity morphism `A -> A` as `Function.id`. |
| `define` | `Mathlib.Category.NaturalitySquare` | Pointwise equality `given(x: A) -> f(x) = g(x)` for commuting squares. |

## Examples

```kxp
import "std:category";

claim id_map_apply(A: Type, x: A): Mathlib.Category.IdMap(A)(x) = x {
    reflexive;
}
```
