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
| `data` | `Category.Quiver` | Directed multigraph / quiver structure on `V` with `Hom : V -> V -> Type`. |
| `define` | `Category.IdMap` | Identity morphism `A -> A` as `Function.id`. |
| `define` | `Category.NaturalitySquare` | Pointwise equality `given(x: A) -> f(x) = g(x)` for commuting squares. |
| `claim` | `Category.id_comp`, `Category.comp_id` | Left and right identity laws for `Category.IdMap` under `Function.comp`. |
| `claim` | `Category.naturality_refl`, `Category.naturality_symm`, `Category.naturality_trans` | Reflexivity, symmetry, and transitivity of `Category.NaturalitySquare`. |

## Examples

```kxp
import "std:category";

claim id_map_apply(A: Type, x: A): Category.IdMap(A)(x) = x {
    reflexive;
}
```

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Category.id_comp`, `comp_id`, `naturality_refl`, `naturality_symm`, `naturality_trans` | Identity composition laws and equivalence properties of `NaturalitySquare`. |
