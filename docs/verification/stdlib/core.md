# `std:core` — Everyday bundle

The recommended import for most proofs. It brings in logic, functions, products, and the number systems up to the rationals, together with every module they depend on, and uses no axioms.

```kxp
import "std:core";
```

| | |
| --- | --- |
| **Source** | [`stdlib/core.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/core.kxp) |
| **Imports** | [`std:logic`](/docs/verification/stdlib/logic.md), [`std:function`](/docs/verification/stdlib/function.md), [`std:products`](/docs/verification/stdlib/products.md), [`std:rationals`](/docs/verification/stdlib/rationals.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

`core.kxp` contains only imports. Through `std:rationals` it also loads [`std:eq`](/docs/verification/stdlib/eq.md), [`std:nat`](/docs/verification/stdlib/nat.md), [`std:arith`](/docs/verification/stdlib/arith.md), [`std:naturals`](/docs/verification/stdlib/naturals.md), [`std:integers`](/docs/verification/stdlib/integers.md), and [`std:collections`](/docs/verification/stdlib/collections.md).

## What it provides

| Area | Declarations | Page |
| --- | --- | --- |
| Logic | `True`, `False`, `And`, `Or`, `Exists`, `Not`, `Iff`, `Eq`, congruence lemmas | [logic](/docs/verification/stdlib/logic.md), [eq](/docs/verification/stdlib/eq.md) |
| Functions | `Function.id`, `comp`, `Injective`, `Surjective`, `Bijective` | [function](/docs/verification/stdlib/function.md) |
| Type formers | `Unit`, `Empty`, `Prod`, `Sum`, `Sigma`, `Subtype` | [products](/docs/verification/stdlib/products.md) |
| Numbers | `Nat`, `Bool`, `Int`, `Rat` and their operations | [nat](/docs/verification/stdlib/nat.md), [arith](/docs/verification/stdlib/arith.md), [naturals](/docs/verification/stdlib/naturals.md), [integers](/docs/verification/stdlib/integers.md), [rationals](/docs/verification/stdlib/rationals.md) |
| Lemmas | commutativity, associativity, distributivity, and order on `Nat` | [naturals](/docs/verification/stdlib/naturals.md) |
| Collections | `Option`, `List`, `Fin`, `Array` and the list lemmas | [collections](/docs/verification/stdlib/collections.md) |

It does **not** include [`std:algebra`](/docs/verification/stdlib/algebra.md), [`std:sets`](/docs/verification/stdlib/sets.md), [`std:real`](/docs/verification/stdlib/real.md), [`std:linalg`](/docs/verification/stdlib/linalg.md), or [`std:classical`](/docs/verification/stdlib/classical.md). Import them next to `std:core` when needed; shared dependencies are checked only once.

## Axiom-free guarantee

Every declaration reachable from `std:core` is checked by the kernel without axioms, and a test of the Kollyx CLI checks that proofs written against `std:core` report `(no axioms)`. A proof that needs classical reasoning imports [`std:classical`](/docs/verification/stdlib/classical.md) explicitly, and its axiom then appears in the output of `kollyx prove`.

## Example

```kxp
import "std:core";

claim mul_swap(a: Nat, b: Nat, c: Nat): Nat.mul(Nat.mul(a, b), c) = Nat.mul(Nat.mul(b, a), c) {
    rewrite Nat.mul_comm(a, b);
}

claim pair_back(p: Prod(Nat, Bool)): Prod.swap(Prod.swap(p)) = p => Prod.swap_swap(p);

claim half_plus_half: Rat.Equiv(Rat.add(Rat.fraction(Int.one, Nat.one), Rat.fraction(Int.one, Nat.one)), Rat.one) {
    reflexive;
}
```
