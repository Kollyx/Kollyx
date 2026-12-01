# `std:nat` — Natural numbers

The natural numbers as an inductive type with two constructors. Arithmetic is in [`std:arith`](/docs/verification/stdlib/arith.md) and [`std:naturals`](/docs/verification/stdlib/naturals.md).

```kxp
import "std:nat";
```

| | |
| --- | --- |
| **Source** | [`stdlib/nat.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/nat.kxp) |
| **Depends on** | nothing |
| **Used by** | [`std:arith`](/docs/verification/stdlib/arith.md) |
| **Axioms** | none |

## Declarations

### `Nat`

```kxp
data Nat {
    zero: Nat;
    succ(n: Nat): Nat;
}
```

Every natural number is `Nat.zero` or `Nat.succ(n)` for a smaller `n`. There are no numerals: `2` is written `Nat.succ(Nat.succ(Nat.zero))`, and [`std:naturals`](/docs/verification/stdlib/naturals.md) names `Nat.one`. `Nat` lives in `Type` (the default universe of `data`).

### `Nat.rec`

The kernel generates the recursor from the declaration. `Nat.rec(base, step, n)` computes by recursion on `n`:

| Call | Reduces to |
| --- | --- |
| `Nat.rec(base, step, Nat.zero)` | `base` |
| `Nat.rec(base, step, Nat.succ(k))` | `step(k, Nat.rec(base, step, k))` |

The same recursor is the induction principle: when the expected type is a proposition about `n`, `base` proves it for `zero` and `step(k, ih)` proves it for `succ(k)` from the induction hypothesis `ih`. The `split n` proof step applies it and names the cases `zero` and `succ`.

## Examples

```kxp
import "std:nat";
import "std:eq";

define double(n: Nat): Nat => Nat.rec(Nat.zero, fn(k, ih) => Nat.succ(Nat.succ(ih)), n);
define predecessor(n: Nat): Nat => Nat.rec(Nat.zero, fn(k, ih) => k, n);

claim double_one: double(Nat.succ(Nat.zero)) = Nat.succ(Nat.succ(Nat.zero)) {
    reflexive;
}
```

`predecessor` ignores the recursive result `ih` and returns the field `k`; [`std:naturals`](/docs/verification/stdlib/naturals.md) defines it as `Nat.pred`.
