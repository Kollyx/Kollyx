# `std:core` — Everyday bundle

The recommended import for most proofs. It brings in logic, functions, products, and the number systems up to the rationals, together with every module they depend on, and uses no axioms.

```kxp
import "std:core";
```

| | |
| --- | --- |
| **Source** | [`stdlib/core.kxp`](../../../crates/klx-proof/stdlib/core.kxp) |
| **Imports** | [`std:logic`](logic.md), [`std:function`](function.md), [`std:products`](products.md), [`std:rationals`](rationals.md) |
| **Used by** | [`std:all`](all.md) |
| **Axioms** | none |

`core.kxp` contains only imports. Through `std:rationals` it also loads [`std:eq`](eq.md), [`std:nat`](nat.md), [`std:arith`](arith.md), [`std:naturals`](naturals.md), [`std:integers`](integers.md), and [`std:collections`](collections.md).

## What it provides

| Area | Declarations | Page |
| --- | --- | --- |
| Logic | `True`, `False`, `And`, `Or`, `Exists`, `Not`, `Iff`, `Eq`, congruence lemmas | [logic](logic.md), [eq](eq.md) |
| Functions | `Function.id`, `comp`, `Injective`, `Surjective`, `Bijective` | [function](function.md) |
| Type formers | `Unit`, `Empty`, `Prod`, `Sum`, `Sigma`, `Subtype` | [products](products.md) |
| Numbers | `Nat`, `Bool`, `Int`, `Rat` and their operations | [nat](nat.md), [arith](arith.md), [naturals](naturals.md), [integers](integers.md), [rationals](rationals.md) |
| Lemmas | commutativity, associativity, distributivity, and order on `Nat` | [naturals](naturals.md) |
| Collections | `Option`, `List`, `Fin`, `Array` and the list lemmas | [collections](collections.md) |

It does **not** include [`std:algebra`](algebra.md), [`std:sets`](sets.md), [`std:real`](real.md), [`std:linalg`](linalg.md), or [`std:classical`](classical.md). Import them next to `std:core` when needed; shared dependencies are checked only once.

## Axiom-free guarantee

Every declaration reachable from `std:core` is checked by the kernel without axioms, and a test of the Kollyx CLI checks that proofs written against `std:core` report `(no axioms)`. A proof that needs classical reasoning imports [`std:classical`](classical.md) explicitly, and its axiom then appears in the output of `kollyx prove`.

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
