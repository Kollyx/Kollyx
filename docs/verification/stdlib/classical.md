# `std:classical` — Classical logic

The law of the excluded middle and the reasoning principles that follow from it. This is the only module of the library with an axiom, and it is opt-in: [`std:core`](core.md) does not import it, and [`std:all`](all.md) does.

```kxp
import "std:classical";
```

| | |
| --- | --- |
| **Source** | [`stdlib/classical.kxp`](../../../crates/klx-proof/stdlib/classical.kxp) |
| **Depends on** | [`std:logic`](logic.md) |
| **Used by** | [`std:all`](all.md) |
| **Axioms** | `Classical.em` |

## Why it is separate

The kernel's logic is constructive: a proof of `Or(P, Q)` contains a proof of one side. The excluded middle, `Or(P, Not(P))` for every `P`, cannot be proved in that logic, so the library states it with `assume`. `kollyx prove` prints the axioms of every declaration, which makes classical reasoning visible:

```text
  ✓ claim     dne                      (axioms: Classical.em)
  ✓ claim     intuitionistic           (no axioms)
```

Lean's core library takes the same approach with `Classical.em`, except that Lean derives it from the axiom of choice. Kollyx assumes the excluded middle directly and has no choice axiom.

## Declarations

### `Classical.em`

```kxp
assume Classical.em(P: Prop): Or(P, Not(P));
```

Every proposition is true or false. `P` is explicit.

### Derived principles

| Name | Signature | Meaning |
| --- | --- | --- |
| `Classical.byContradiction(h)` | `(Not(P) → False) → P` | Proof by contradiction: assume `Not(P)` and derive `False`. |
| `Classical.not_not(h)` | `Not(Not(P)) → P` | Double negation elimination. |
| `Classical.not_and_or(h)` | `Not(And(P, Q)) → Or(Not(P), Not(Q))` | The De Morgan law that fails constructively. |
| `Classical.by_cases(yes, no)` | `(P → Q) → (Not(P) → Q) → Q` | Case analysis on whether `P` holds. |

All propositions are implicit. Each of these depends on `Classical.em`, and so does every declaration that uses one of them.

## Examples

```kxp
import "std:classical";

claim dne(P: Prop, h: Not(Not(P))): P => Classical.not_not(h);

claim peirce(P: Prop, Q: Prop, h: (P -> Q) -> P): P =>
    Classical.by_cases(fn(p: P) => p, fn(np: Not(P)) => h(fn(p) => False.elim(np(p))));

claim intuitionistic(P: Prop, h: P): Not(Not(P)) => not_not_intro(h);
```

`dne` and `peirce` report `(axioms: Classical.em)`. `intuitionistic` reports `(no axioms)` even though the file imports `std:classical`: axioms are tracked per declaration, not per file.
