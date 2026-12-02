# `std:relations` — Relations

Properties of binary relations, equivalence relations, pullbacks along functions, and the reflexive-transitive closure.

```kxp
import "std:relations";
```

| | |
| --- | --- |
| **Source** | [`stdlib/relations.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/relations.kxp) |
| **Depends on** | [`std:logic`](/docs/verification/stdlib/logic.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## Properties

Each property takes the relation `r: A -> A -> Prop`, with `A` implicit.

| Name | Meaning |
| --- | --- |
| `Reflexive(r)` | `given(a: A) -> r(a, a)` |
| `Irreflexive(r)` | `given(a: A) -> Not(r(a, a))` |
| `Symmetric(r)` | `given(a: A, b: A) -> r(a, b) -> r(b, a)` |
| `Transitive(r)` | `given(a: A, b: A, c: A) -> r(a, b) -> r(b, c) -> r(a, c)` |
| `AntiSymmetric(r)` | `given(a: A, b: A) -> r(a, b) -> r(b, a) -> a = b` |
| `Total(r)` | `given(a: A, b: A) -> Or(r(a, b), r(b, a))` |

`Irreflexive.of_asymm(asymm)` derives irreflexivity from asymmetry.

## Equivalence relations

```kxp
data Equivalence levels(u)(A: Type[u], r: A -> A -> Prop): Prop {
    mk(refl: Reflexive(r), symm: Symmetric(r), trans: Transitive(r)): Equivalence(A, r);
}
```

| Claim | Statement |
| --- | --- |
| `Equivalence.refl(h)`, `Equivalence.symm(h)`, `Equivalence.trans(h)` | The three laws of an equivalence. |
| `Eq.equivalence(A)` | Equality on `A` is an equivalence. |
| `Iff.equivalence` | `Iff` is an equivalence on `Prop`. |

`InvImage(r, f)` pulls a relation on `B` back along `f: A -> B`: it relates `a` and `b` when `r(f(a), f(b))`. `InvImage.equivalence(h, f)` shows that the pullback of an equivalence is an equivalence, which is how "same length" or "same remainder" relations are built.

## Reflexive-transitive closure

```kxp
data ReflTransGen levels(u)(A: Type[u], r: A -> A -> Prop, a: A): A -> Prop {
    refl: ReflTransGen(A, r, a, a);
    tail(implicit b: A, implicit c: A, rest: ReflTransGen(A, r, a, b), step: r(b, c)): ReflTransGen(A, r, a, c);
}
```

`ReflTransGen(A, r, a, b)` says that `b` is reachable from `a` in zero or more `r` steps. Its recursor gives induction on the path.

| Claim | Statement |
| --- | --- |
| `ReflTransGen.single(h)` | One step is a path. |
| `ReflTransGen.trans(h1, h2)` | Paths compose. |
| `ReflTransGen.head(h, rest)` | A step followed by a path is a path. |
| `ReflTransGen.lift(f, map, h)` | A function that maps `r` steps to `s` steps maps `r` paths to `s` paths. |
| `ReflTransGen.reflexive(r)`, `ReflTransGen.transitive(r)` | The closure is reflexive and transitive. |

## Examples

```kxp
import "std:relations";
import "std:naturals";

define Step(m: Nat, n: Nat): Prop => n = Nat.succ(m);

claim two_steps(n: Nat): ReflTransGen(Nat, Step, n, Nat.succ(Nat.succ(n))) =>
    ReflTransGen.trans(ReflTransGen.single(Eq.refl(Nat.succ(n))), ReflTransGen.single(Eq.refl(Nat.succ(Nat.succ(n)))));

claim same_parity_is_equivalence(parity: Nat -> Bool): Equivalence(Nat, InvImage(fn(a: Bool, b: Bool) => a = b, parity)) =>
    InvImage.equivalence(Eq.equivalence(Bool), parity);
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:relations`:

| Kind | Name | Signature |
| --- | --- | --- |
| `claim` | `Mathlib.Set.refl_trans_refl` | `claim Mathlib.Set.refl_trans_refl levels(u)(A: Type[u], r: A -> A -> Prop): Reflexive(ReflTransGen(A, r))` |
| `claim` | `Mathlib.Set.refl_trans_trans` | `claim Mathlib.Set.refl_trans_trans levels(u)(A: Type[u], r: A -> A -> Prop): Transitive(ReflTransGen(A, r))` |
| `claim` | `Mathlib.Set.refl_trans_single` | `claim Mathlib.Set.refl_trans_single levels(u)(A: Type[u], r: A -> A -> Prop, a: A, b: A, h: r(a, b)): ReflTransGen(A, r, a, b)` |
| `define` | `Mathlib.Combinatorics.SimpleGraph` | `define Mathlib.Combinatorics.SimpleGraph levels(u)(V: Type[u], adj: V -> V -> Prop): Prop` |
