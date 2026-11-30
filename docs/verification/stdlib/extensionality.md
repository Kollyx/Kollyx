# `std:extensionality` — Extensionality

Propositional and functional extensionality, and the consequences that turn equivalences of sets and pointwise equalities of functions into equations.

```kxp
import "std:extensionality";
```

| | |
| --- | --- |
| **Source** | [`stdlib/extensionality.kxp`](../../../crates/klx-proof/stdlib/extensionality.kxp) |
| **Depends on** | [`std:sets`](sets.md), [`std:function`](function.md) |
| **Used by** | [`std:all`](all.md) |
| **Axioms** | `propext` and `funext` |

## Axioms

```kxp
assume propext(implicit P: Prop, implicit Q: Prop, h: Iff(P, Q)): P = Q;
assume funext levels(u, v)(implicit A: Sort[u], implicit B: A -> Sort[v], implicit f: given(x: A) -> B(x),
    implicit g: given(x: A) -> B(x), h: given(x: A) -> f(x) = g(x)): f = g;
```

- **`propext`** — equivalent propositions are equal. It is an axiom in Lean too.
- **`funext`** — functions that agree at every point are equal. It covers dependent functions. Lean proves it from quotient types; the Kollyx kernel has no quotients, so it is an axiom here.

Both are consistent with the kernel and with `Classical.em`. As with [`std:classical`](classical.md), importing the module does not make other proofs depend on the axioms: `kollyx prove` lists `propext` or `funext` only for declarations that use them.

## Consequences

| Claim | Statement | Axioms |
| --- | --- | --- |
| `funext_iff(f, g)` | `Iff(f = g, given(x: A) -> f(x) = g(x))` | `funext` |
| `propext_iff(P, Q)` | `Iff(P = Q, Iff(P, Q))` | `propext` |
| `eq_true_of(h)` | A proved proposition equals `True`. | `propext` |
| `eq_false_of(h)` | A refuted proposition equals `False`. | `propext` |
| `Set.ext(h)` | `Set.Equiv(s, t)` gives `s = t`. | both |
| `Set.union_comm_eq(s, t)`, `Set.inter_comm_eq(s, t)` | Union and intersection commute as equations. | both |
| `Set.subset_antisymm_eq(st, ts)` | Mutual inclusion gives equality. | both |
| `Set.subsetPartialOrder(A)` | `PartialOrder(Set(A), Set.Subset)`, which needs equality of sets. | both |
| `Function.LeftInverse.comp_eq_id(h)` | A left inverse composes to `Function.id`. | `funext` |

Without this module, use `Set.Equiv` and pointwise statements, as the rest of the library does; see [Equality of structured values](index.md#equality-of-structured-values).

## Examples

```kxp
import "std:extensionality";
import "std:naturals";

claim union_swap(s: Set(Nat), t: Set(Nat)): Set.union(s, t) = Set.union(t, s) => Set.union_comm_eq(s, t);

define plus_zero(n: Nat): Nat => add(n, Nat.zero);

claim add_zero_fn: plus_zero = Function.id => funext(fn(n) => add_zero(n));

claim true_is_true: True = True => eq_true_of(True.intro);
```

`kollyx prove` reports `(axioms: funext, propext)` for `union_swap`, `(axioms: funext)` for `add_zero_fn`, and `(axioms: propext)` for `true_is_true`.
