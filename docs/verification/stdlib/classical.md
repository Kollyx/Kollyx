# `std:classical` — Classical logic

The law of the excluded middle and the reasoning principles that follow from it. This is the only module of the library with an axiom, and it is opt-in: [`std:core`](/docs/verification/stdlib/core.md) does not import it, and [`std:all`](/docs/verification/stdlib/all.md) does.

```kxp
import "std:classical";
```

| | |
| --- | --- |
| **Source** | [`stdlib/classical.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/classical.kxp) |
| **Depends on** | [`std:logic`](/docs/verification/stdlib/logic.md) |
| **Used by** | [`std:all`](/docs/verification/stdlib/all.md) |
| **Axioms** | `Classical.em` and `Classical.choice` |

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

### Quantifiers and implications

| Name | Statement |
| --- | --- |
| `Classical.not_forall(h)` | `Not(given(a) -> P(a))` gives `Exists(A, fn(a) => Not(P(a)))`. |
| `Classical.exists_or_forall_not(A, P)` | `Or(Exists(A, P), given(a) -> Not(P(a)))` |
| `Classical.not_imp(h)` | `Not(P -> Q)` gives `And(P, Not(Q))`. |
| `Classical.imp_iff_not_or(P, Q)` | `Iff(P -> Q, Or(Not(P), Q))` |
| `Classical.peirce(P, Q, h)` | Peirce's law: `((P -> Q) -> P) -> P`. |
| `Classical.not_and_iff_or_not(P, Q)` | Both directions of the De Morgan law for `And`. |
| `Classical.not_not_iff(P)` | `Iff(Not(Not(P)), P)` |
| `Classical.contrapositive(P, Q)` | `Iff(Not(Q) -> Not(P), P -> Q)` |
| `Classical.or_iff_not_imp_left(P, Q)` | `Iff(Or(P, Q), Not(P) -> Q)` |

### `Classical.choice`

```kxp
assume Classical.choice levels(u)(implicit A: Sort[u], h: Nonempty(A)): A;
```

The axiom of choice in Lean's form: from a proof that `A` is inhabited, it produces an element of `A`. It is a second axiom, reported as `Classical.choice` by `kollyx prove`, and only declarations that use it depend on it.

## Examples

```kxp
import "std:classical";

claim dne(P: Prop, h: Not(Not(P))): P => Classical.not_not(h);

claim peirce(P: Prop, Q: Prop, h: (P -> Q) -> P): P =>
    Classical.by_cases(fn(p: P) => p, fn(np: Not(P)) => h(fn(p) => False.elim(np(p))));

claim intuitionistic(P: Prop, h: P): Not(Not(P)) => not_not_intro(h);
```

`dne` and `peirce` report `(axioms: Classical.em)`. `intuitionistic` reports `(no axioms)` even though the file imports `std:classical`: axioms are tracked per declaration, not per file.

## Extended declarations

Additional declarations merged into `std:classical`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Logic.em` | Law of excluded middle `Or(P, Not(P))` (uses `Classical.em`). |
| `claim` | `Logic.dne` | Double negation elimination `Not(Not(P)) -> P` (uses `Classical.em`). |
| `claim` | `Logic.peirce` | Peirce's law `((P -> Q) -> P) -> P` (uses `Classical.em`). |
| `claim` | `Classical.not_and_iff` | De Morgan equivalence `Iff(Not(And(P, Q)), Or(Not(P), Not(Q)))` (uses `Classical.em`). |
| `claim` | `Classical.contrapose_iff` | Classical contraposition `Iff(P -> Q, Not(Q) -> Not(P))` (uses `Classical.em`). |
| `claim` | `Classical.or_iff_not_imp_right` | `Iff(Or(P, Q), Not(Q) -> P)` (uses `Classical.em`). |
| `claim` | `Classical.not_forall_iff` | `Iff(Not(given(x: A) -> P(x)), Exists(A, fn(x) => Not(P(x))))` (uses `Classical.em`). |
| `claim` | `Classical.not_exists_iff` | `Iff(Not(Exists(A, P)), given(x: A) -> Not(P(x)))`. |
| `claim` | `Classical.excluded_middle_cases` | Case split on `P` and `Not(P)` to prove `Q` (uses `Classical.em`). |
| `claim` | `Classical.by_contradiction_eq` | Proves `a = b` from `Not(a = b) -> False` (uses `Classical.em`). |

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Classical.not_and_iff`, `contrapose_iff`, `or_iff_not_imp_right`, `not_forall_iff`, `not_exists_iff` | Classical De Morgan, contraposition, and quantifier-negation equivalences. |
| `Classical.excluded_middle_cases`, `by_contradiction_eq` | Case-splitting on `Classical.em` and equality by contradiction. |
