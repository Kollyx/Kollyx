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

| Kind | Name | Signature |
| --- | --- | --- |
| `data` | `Mathlib.Category.Quiver` | `data Mathlib.Category.Quiver levels(u)(Obj: Type[u], Hom: Obj -> Obj -> Type[u]): Prop` |
| `define` | `Mathlib.Category.IdMap` | `define Mathlib.Category.IdMap levels(u)(A: Type[u]): A -> A` |
| `define` | `Mathlib.Category.NaturalitySquare` | `define Mathlib.Category.NaturalitySquare levels(u)(A: Type[u], B: Type[u], f: A -> B, g: A -> B): Prop` |

## Examples

```kxp
import "std:category";

claim id_map_apply(A: Type, x: A): Mathlib.Category.IdMap(A)(x) = x {
    reflexive;
}
```
