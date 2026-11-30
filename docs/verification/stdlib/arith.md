# `std:arith` — Addition

Addition on `Nat` and the lemmas needed for commutativity. This is the smallest module that does arithmetic, and the one used by the examples of the [proof language guide](../proof-language.md).

```kxp
import "std:arith";
```

| | |
| --- | --- |
| **Source** | [`stdlib/arith.kxp`](../../../crates/klx-proof/stdlib/arith.kxp) |
| **Depends on** | [`std:nat`](nat.md), [`std:eq`](eq.md) (imported by relative path) |
| **Used by** | [`std:naturals`](naturals.md) |
| **Axioms** | none |

These names predate the namespaced style and have no `Nat.` prefix. [`std:naturals`](naturals.md) adds `Nat.add` and the namespaced lemmas.

## Declarations

### `add`

```kxp
define add(m: Nat, n: Nat): Nat =>
    Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);
```

Addition by recursion on the **second** argument:

| Call | Reduces to |
| --- | --- |
| `add(m, Nat.zero)` | `m` |
| `add(m, Nat.succ(k))` | `Nat.succ(add(m, k))` |

Because the recursion is on `n`, `add(n, Nat.zero) = n` holds by computation, while `add(Nat.zero, n) = n` needs induction.

### Lemmas

| Name | Statement | Proof |
| --- | --- | --- |
| `add_zero(n)` | `add(n, Nat.zero) = n` | By computation. |
| `zero_add(n)` | `add(Nat.zero, n) = n` | Induction on `n`, rewriting with the hypothesis. |
| `succ_add(m, n)` | `add(Nat.succ(m), n) = Nat.succ(add(m, n))` | Induction on `n` with `congr_succ`. |
| `congr_succ(h)` | from `a = b`, `Nat.succ(a) = Nat.succ(b)` | `Eq.rec`. |
| `eq_symm(h)` | from `a = b`, `b = a` (on `Nat`) | `Eq.rec`. |
| `eq_trans(h, j)` | from `a = b` and `b = c`, `a = c` (on `Nat`) | `Eq.rec`. |

`congr_succ`, `eq_symm`, and `eq_trans` take `a`, `b`, and `c` as implicit arguments. For any type, use `Eq.symm`, `Eq.trans`, and `congrArg` from [`std:logic`](logic.md).

## Examples

Commutativity of addition, the running example of the proof language guide. In the `succ` case, `ih` is `add(m, k) = add(k, m)`.

```kxp
import "std:arith";

claim add_comm(m: Nat, n: Nat): add(m, n) = add(n, m) {
    split n {
        case zero { rewrite zero_add(m); }
        case succ(k, ih) { rewrite ih, succ_add(k, m); }
    }
}
```

The same theorem is available as `Nat.add_comm` in [`std:naturals`](naturals.md).
