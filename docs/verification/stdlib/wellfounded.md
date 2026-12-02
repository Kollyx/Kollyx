# `std:wellfounded` - Well-founded recursion

```kxp
import "std:wellfounded";

claim below_itself_is_impossible(n: Nat): Not(Nat.Lt(n, n)) =>
    WellFounded.irrefl(Nat.lt_wf, n);
```

`Acc(A, r, x)` states that every predecessor of `x` under `r` is accessible. `Acc.intro(A, r, x, h)` takes a function `h` mapping each predecessor and its relation proof to an accessibility proof. `WellFounded(A, r)` requires accessibility at every element.

| Declaration | Meaning |
| --- | --- |
| `Acc.inv(h, hy)` | Retrieve accessibility for a predecessor. |
| `Acc.recurse(C, step, x, h)` | Compute an element of `C(x)` from accessibility of `x`. `Acc.recurse_eq` gives its recursion equation. |
| `WellFounded.induction(wf, P, step, x)` | Prove `P(x)` using proofs of `P` at all predecessors. |
| `WellFounded.fix(wf, C, step, x)` | Define dependent recursion justified by a well-founded relation. |
| `Nat.lt_wf` | Strict order on natural numbers is well-founded. |
| `WellFounded.measure(f)` | Compare elements by a natural-valued measure `f`. |
| `InvImage.wf(f, wf)` | Pull a well-founded relation back along `f`. |
| `WellFounded.no_descending_chain(wf, chain, down)` | Rule out an infinite descending chain. |

These declarations use no axioms. [Module source](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/wellfounded.kxp)

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:wellfounded`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Order.nat_lt_wf` | `claim Mathlib.Order.nat_lt_wf: WellFounded(Nat, Nat.Lt)` |
