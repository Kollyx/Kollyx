# `NumberTheory.fib_step` — Fibonacci Pair Step

Tail-recursive / state-pair Fibonacci step helper defined on `Prod(Nat, Nat)` in [`std:products`](/docs/verification/stdlib/products.md).

```kxp
import "std:products";
import "std:naturals";
```

| | |
| --- | --- |
| **Source** | [`stdlib/products.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/products.kxp#L78-L80) |
| **Depends on** | [`std:products`](/docs/verification/stdlib/products.md), [`std:naturals`](/docs/verification/stdlib/naturals.md) |
| **Axioms** | none |

## Definition

```kxp
define NumberTheory.fib_step(p: Prod(Nat, Nat)): Prod(Nat, Nat) =>
    Prod.mk(Nat, Nat, Prod.snd(p), add(Prod.fst(p), Prod.snd(p)));
```

Given a pair `(a, b) : Prod(Nat, Nat)` representing two consecutive Fibonacci numbers $(F_k, F_{k+1})$, `NumberTheory.fib_step(p)` advances the state to `(b, a + b)`, i.e. $(F_{k+1}, F_{k+2})$.

Because `NumberTheory.fib_step` is a transparent `define`, iterating it on concrete `Prod(Nat, Nat)` pairs computes directly by kernel reduction and can be checked with `reflexive`.

## Examples

```kxp
import "std:products";
import "std:naturals";

define fib_pair_0: Prod(Nat, Nat) => Prod.mk(Nat, Nat, Nat.zero, Nat.one);

claim fib_step_1:
    NumberTheory.fib_step(fib_pair_0) = Prod.mk(Nat, Nat, Nat.one, Nat.one) {
    reflexive;
}

claim fib_step_3:
    NumberTheory.fib_step(NumberTheory.fib_step(NumberTheory.fib_step(fib_pair_0))) =
        Prod.mk(Nat, Nat, Nat.two, Nat.succ(Nat.two)) {
    reflexive;
}
```
