# `std:decidable` — Decidable Propositions

The class `Decidable`, which the `decide` proof step uses to prove propositions by computation, and its instances for the connectives, booleans, and natural numbers.

```kxp
import "std:decidable";
```

| | |
| --- | --- |
| **Source** | [`stdlib/decidable.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/decidable.kxp) |
| **Depends on** | [`std:order`](/docs/verification/stdlib/order.md) |
| **Used by** | [`std:ring`](/docs/verification/stdlib/ring.md), [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | none |

## The class

```kxp
class Decidable(P: Prop) {
    decide: Bool;
    spec: Iff(decide = Bool.true, P);
}
```

An instance is a Boolean that decides `P`, together with the proof that it is right. `Decidable.of_decide_eq_true(h)` turns `h: decide = Bool.true` into a proof of `P`. The `decide` proof step is `Decidable.of_decide_eq_true(Eq.refl(Bool.true))`: instance search finds the instance, and the kernel checks `Eq.refl(Bool.true)` by evaluating the instance's Boolean to `true`. See [Automation](/docs/verification/proof-language.md#automation).

| Claim | Statement |
| --- | --- |
| `Decidable.of_decide_eq_true(h)` | `decide = Bool.true` gives `P`. |
| `Decidable.decide_eq_false(h)` | `Not(P)` gives `decide = Bool.false`. |
| `Decidable.false_iff_not` | `Iff(decide = Bool.false, Not(P))` |

## Instances

| Instance | Decides | Boolean |
| --- | --- | --- |
| `Decidable.true'`, `Decidable.false'` | `True`, `False` | `Bool.true`, `Bool.false` |
| `Decidable.and`, `Decidable.or` | `P ∧ Q`, `P ∨ Q` | `Bool.and`, `Bool.or` of the parts |
| `Decidable.not` | `¬P` | `Bool.not` of the part |
| `Bool.decEq` | `a = b` on `Bool` | `Bool.beq(a, b)` |
| `Nat.decEq` | `m = n` on `Nat` | `Nat.beq(m, n)` |
| `Nat.decLe`, `Nat.decLt` | `Nat.Le(m, n)`, `Nat.Lt(m, n)`, and `m ≤ n`, `m < n` | `Nat.leb` |

`Int.Le`, `Int.Lt`, `Rat.Le`, and `Rat.Lt` are equations between Booleans, so `Bool.decEq` decides them too. `Nat.beq` is defined by equations, and `Nat.beq_iff_eq` and `Bool.beq_iff_eq` prove it agrees with `=`.

## Examples

```kxp
import "std:decidable";
import "std:classes";

claim small: 2 + 3 = 5 ∧ ¬(4 = 5) { decide; }
claim ordered: (3 : Nat) ≤ 7 ∧ Nat.Lt(2, 9) { decide; }
claim booleans: Bool.and(Bool.true, Bool.false) = Bool.false ∨ False { decide; }
```

## Mathlib extensions

Additional Mathlib-style declarations merged into `std:decidable`:

| Kind | Name | Signature |
| --- | --- | --- |
| `define` | `Mathlib.Logic.decide_and` | `define Mathlib.Logic.decide_and(P: Prop, Q: Prop, dp: Decidable(P), dq: Decidable(Q)): Decidable(And(P, Q))` |
| `define` | `Mathlib.Logic.decide_or` | `define Mathlib.Logic.decide_or(P: Prop, Q: Prop, dp: Decidable(P), dq: Decidable(Q)): Decidable(Or(P, Q))` |
