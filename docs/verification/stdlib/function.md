# `std:function` — Functions

Basic combinators and the properties of functions used throughout mathematics: injectivity, surjectivity, and bijectivity.

```kxp
import "std:function";
```

| | |
| --- | --- |
| **Source** | [`stdlib/function.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/function.kxp) |
| **Depends on** | [`std:logic`](/docs/verification/stdlib/logic.md) |
| **Used by** | [`std:integers`](/docs/verification/stdlib/integers.md), [`std:extensionality`](/docs/verification/stdlib/extensionality.md), [`std:core`](/docs/verification/stdlib/core.md) |
| **Axioms** | none |

## Combinators

| Name | Definition | Meaning |
| --- | --- | --- |
| `Function.id(a)` | `a` | The identity. |
| `Function.const(b, a)` | `b` | The constant function returning `b`. |
| `Function.comp(g, f)` | `fn(a) => g(f(a))` | Composition `g ∘ f`: apply `f` first. |
| `Function.flip(f, b, a)` | `f(a, b)` | Swap the first two arguments. |

All types are implicit and can live in any universe (`Sort[u]`). `Function.comp(g, f)` returns a function, so it is applied as `Function.comp(g, f)(a)`.

Because these are transparent definitions and the kernel has η-conversion, equations between composites often hold by reflexivity:

| Lemma | Statement |
| --- | --- |
| `Function.comp_id(f)` | `Function.comp(f, fn(a) => a) = f` |
| `Function.id_comp(f)` | `Function.comp(fn(b) => b, f) = f` |
| `Function.comp_assoc(h, g, f)` | `Function.comp(Function.comp(h, g), f) = Function.comp(h, Function.comp(g, f))` |

## Properties of functions

```kxp
define Function.Injective levels(u, v)(implicit A: Sort[u], implicit B: Sort[v], f: A -> B): Prop =>
    given(a: A, b: A) -> f(a) = f(b) -> a = b;
define Function.Surjective levels(u, v)(implicit A: Type[u], implicit B: Sort[v], f: A -> B): Prop =>
    given(b: B) -> Exists(A, fn(a) => f(a) = b);
define Function.Bijective levels(u, v)(implicit A: Type[u], implicit B: Sort[v], f: A -> B): Prop =>
    And(Function.Injective(f), Function.Surjective(f));
```

- **Injective** — different inputs give different outputs. A proof is a function `fn(a, b, h) => …` that turns `h: f(a) = f(b)` into `a = b`.
- **Surjective** — every output is reached. A proof maps each `b` to an `Exists` with a witness. The domain must be a `Type` because `Exists` quantifies over types.
- **Bijective** — both.

| Lemma | Statement |
| --- | --- |
| `Function.injective_id(A)` | The identity on `A` is injective. `A` is explicit. |
| `Function.Injective.comp(hg, hf)` | If `g` and `f` are injective, so is `Function.comp(g, f)`. |
| `Function.Surjective.comp(hg, hf)` | If `g` and `f` are surjective, so is `Function.comp(g, f)`. The types must be `Type`s. |

## Inverses and involutions

```kxp
define Function.LeftInverse levels(u, v)(implicit A: Sort[u], implicit B: Sort[v], g: B -> A, f: A -> B): Prop =>
    given(a: A) -> g(f(a)) = a;
```

`Function.RightInverse(g, f)` is `Function.LeftInverse(f, g)`, and `Function.Involutive(f)` says `f(f(a)) = a`.

| Lemma | Statement |
| --- | --- |
| `Function.LeftInverse.injective(h)` | A function with a left inverse is injective. |
| `Function.RightInverse.surjective(h)` | A function with a right inverse is surjective. |
| `Function.Involutive.injective(h)` | An involution is injective. |
| `Function.Bijective.comp(hg, hf)` | Bijections compose. |
| `Function.bijective_id(A)` | The identity is a bijection. |
| `Function.Injective.of_comp(h)` | If `Function.comp(g, f)` is injective, so is `f`. |
| `Function.Surjective.of_comp(h)` | If `Function.comp(g, f)` is surjective, so is `g`. |

## Examples

```kxp
import "std:function";
import "std:naturals";

claim succ_injective: Function.Injective(Nat.succ) => fn(a, b, h) => Nat.succ_inj(h);

claim twice_injective: Function.Injective(Function.comp(Nat.succ, Nat.succ)) =>
    Function.Injective.comp(succ_injective, succ_injective);

claim id_surjective(A: Type): Function.Surjective(fn(a: A) => a) =>
    fn(b) => Exists.intro(A, fn(a) => a = b, b, Eq.refl(b));

claim compose_numbers: Function.comp(Nat.succ, Function.const(Nat.zero))(Nat.one) = Nat.one {
    reflexive;
}
```
