# `std:extensionality` — Extensionality

Propositional and functional extensionality, and the consequences that turn equivalences of sets and pointwise equalities of functions into equations.

```kxp
import "std:extensionality";
```

| | |
| --- | --- |
| **Source** | [`stdlib/extensionality.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/extensionality.kxp) |
| **Depends on** | [`std:sets`](/docs/verification/stdlib/sets.md), [`std:function`](/docs/verification/stdlib/function.md), [`std:quot`](/docs/verification/stdlib/quot.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | `propext` and `Quot.sound` |

## Axioms

```kxp
assume propext(implicit P: Prop, implicit Q: Prop, h: Iff(P, Q)): P = Q;
```

`propext` turns equivalent propositions into equal propositions. The theorem `funext`, imported from `std:quot`, turns pointwise equality of dependent functions into an equation. Its proof depends on `Quot.sound`. The verifier tracks both axioms per declaration.

## Consequences

| Claim | Statement | Axioms |
| --- | --- | --- |
| `funext_iff(f, g)` | `Iff(f = g, given(x: A) -> f(x) = g(x))` | `Quot.sound` |
| `propext_iff(P, Q)` | `Iff(P = Q, Iff(P, Q))` | `propext` |
| `eq_true_of(h)` | A proved proposition equals `True`. | `propext` |
| `eq_false_of(h)` | A refuted proposition equals `False`. | `propext` |
| `Set.ext(h)` | `Set.Equiv(s, t)` gives `s = t`. | both |
| `Set.union_comm_eq(s, t)`, `Set.inter_comm_eq(s, t)` | Union and intersection commute as equations. | both |
| `Set.subset_antisymm_eq(st, ts)` | Mutual inclusion gives equality. | both |
| `Set.subsetPartialOrder(A)` | `PartialOrder(Set(A), Set.Subset)`, which needs equality of sets. | both |
| `Function.LeftInverse.comp_eq_id(h)` | A left inverse composes to `Function.id`. | `Quot.sound` |

Without this module, use `Set.Equiv` and pointwise statements, as the rest of the library does; see [Equality of structured values](/docs/verification/stdlib/index.md#equality-of-structured-values).

## Examples

```kxp
import "std:extensionality";
import "std:naturals";

claim union_swap(s: Set(Nat), t: Set(Nat)): Set.union(s, t) = Set.union(t, s) => Set.union_comm_eq(s, t);

define plus_zero(n: Nat): Nat => add(n, Nat.zero);

claim add_zero_fn: plus_zero = Function.id => funext(fn(n) => add_zero(n));

claim true_is_true: True = True => eq_true_of(True.intro);
```

`kollyx prove` reports `(axioms: Quot.sound, propext)` for `union_swap`, `(axioms: Quot.sound)` for `add_zero_fn`, and `(axioms: propext)` for `true_is_true`.

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:extensionality`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Set.ext` | `claim Mathlib.Set.ext levels(u)(A: Type[u], s: Set(A), t: Set(A), h: Set.Equiv(s, t)): s = t` |
