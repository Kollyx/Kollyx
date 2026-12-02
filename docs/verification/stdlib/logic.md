# `std:logic` — Propositional and predicate logic

The connectives of intuitionistic logic, their introduction and elimination rules, and the congruence lemmas for equality. Nothing here uses an axiom; classical reasoning is in [`std:classical`](/docs/verification/stdlib/classical.md).

```kxp
import "std:logic";
```

| | |
| --- | --- |
| **Source** | [`stdlib/logic.kxp`](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/stdlib/logic.kxp) |
| **Depends on** | [`std:eq`](/docs/verification/stdlib/eq.md) |
| **Used by** | [`std:classical`](/docs/verification/stdlib/classical.md), [`std:function`](/docs/verification/stdlib/function.md), [`std:products`](/docs/verification/stdlib/products.md), [`std:naturals`](/docs/verification/stdlib/naturals.md), [`std:algebra`](/docs/verification/stdlib/algebra.md), [`std:sets`](/docs/verification/stdlib/sets.md), [`std:real`](/docs/verification/stdlib/real.md), [`std:relations`](/docs/verification/stdlib/relations.md), [`std:core`](/docs/verification/stdlib/core.md) |
| **Axioms** | none |

Propositions are types in `Prop`, and a proof of `P` is a value of type `P`. A proof of `P -> Q` is a function from proofs of `P` to proofs of `Q`, and a proof of `given(x: A) -> P(x)` is a function that returns a proof for every `x`.

## Connectives

### `True` and `False`

```kxp
data True: Prop { intro: True; }
data False: Prop {}
```

`True` has exactly one proof, `True.intro`. `False` has no constructor, so it has no proof; its recursor `False.rec` turns a proof of `False` into a proof of anything (*ex falso quodlibet*).

### `And`

```kxp
data And(P: Prop, Q: Prop): Prop {
    intro(left: P, right: Q): And(P, Q);
}
```

A proof of `And(P, Q)` is a pair of proofs. Build it with `And.intro(P, Q, p, q)`: the propositions are explicit parameters of the constructor. Take it apart with `And.left` and `And.right`.

### `Or`

```kxp
data Or(P: Prop, Q: Prop): Prop {
    left(proofOfP: P): Or(P, Q);
    right(proofOfQ: Q): Or(P, Q);
}
```

A proof of `Or(P, Q)` is a proof of one side, tagged with the side. Build it with `Or.left(P, Q, p)` or `Or.right(P, Q, q)`, or with the `construct` proof step, which tries the constructors in order. Use it with `Or.elim`.

### `Exists`

```kxp
data Exists levels(u)(A: Type[u], P: A -> Prop): Prop {
    intro(witness: A, evidence: P(witness)): Exists(A, P);
}
```

`Exists(A, P)` states that some `a: A` satisfies `P(a)`. A proof is a witness with evidence: `Exists.intro(A, P, a, h)`. The property is written as a function, as in `Exists(Nat, fn(n) => n = Nat.zero)`. Because it is a proposition, a proof cannot be projected to its witness; use `Exists.elim` to reason with it.

### `Not` and `Iff`

```kxp
define Not(P: Prop): Prop => P -> False;
define Iff(P: Prop, Q: Prop): Prop => And(P -> Q, Q -> P);
```

`Not(P)` is a function from proofs of `P` to `False`, so a proof of `Not(P)` is written `fn(p) => …` and applied as `np(p)`. `Iff(P, Q)` is a pair of implications. Both are transparent definitions, so a proof of `Iff(P, Q)` is literally a proof of the `And`.

## Elimination and introduction rules

| Name | Signature | Meaning |
| --- | --- | --- |
| `trivial` | `True` | The proof of `True`. |
| `And.left(h)` | `And(P, Q) → P` | First component. |
| `And.right(h)` | `And(P, Q) → Q` | Second component. |
| `And.symm(h)` | `And(P, Q) → And(Q, P)` | Swap the components. |
| `Or.elim(h, left, right)` | `Or(P, Q) → (P → R) → (Q → R) → R` | Proof by cases. |
| `Or.symm(h)` | `Or(P, Q) → Or(Q, P)` | Swap the sides. |
| `Or.resolve_left(h, np)` | `Or(P, Q) → Not(P) → Q` | Disjunctive syllogism. |
| `False.elim(h)` | `False → P` | Anything follows from `False`, for a proposition `P`. |
| `absurd(h, n)` | `P → Not(P) → B` | Anything follows from a contradiction, for any `B: Sort[u]`, including data. It is a `define` because its result need not be a proposition. |
| `Not.intro(h)` | `(P → False) → Not(P)` | Introduce a negation. |
| `mt(f, nq)` | `(P → Q) → Not(Q) → Not(P)` | *Modus tollens*. |
| `not_not_intro(h)` | `P → Not(Not(P))` | Double negation introduction. The converse needs [`std:classical`](/docs/verification/stdlib/classical.md). |
| `Exists.elim(h, f)` | `Exists(A, P) → (∀ a, P(a) → B) → B` | Use a witness to prove a proposition `B`. |

All the propositions (`P`, `Q`, `R`, `B`) are implicit arguments.

## `Iff`

| Name | Signature | Meaning |
| --- | --- | --- |
| `Iff.intro(mp, mpr)` | `(P → Q) → (Q → P) → Iff(P, Q)` | Build an equivalence. |
| `Iff.mp(h, p)` | `Iff(P, Q) → P → Q` | Forward direction. |
| `Iff.mpr(h, q)` | `Iff(P, Q) → Q → P` | Backward direction. |
| `Iff.refl(P)` | `Iff(P, P)` | `P` is explicit. |
| `Iff.symm(h)` | `Iff(P, Q) → Iff(Q, P)` | |
| `Iff.trans(h, k)` | `Iff(P, Q) → Iff(Q, R) → Iff(P, R)` | |

## Equality

These lemmas work for values of any type `A: Sort[u]`, including functions and propositions.

| Name | Signature | Meaning |
| --- | --- | --- |
| `Eq.symm(h)` | `x = y → y = x` | Symmetry. |
| `Eq.trans(h, k)` | `x = y → y = z → x = z` | Transitivity. |
| `Eq.subst(h, pa)` | `a = b → P(a) → P(b)` | Substitution, with the property `P: A -> Prop` inferred. When it cannot be inferred, use `Eq.rec` with an expected type or the `rewrite` step. |
| `Eq.mp(h, p)` | `P = Q → P → Q` | Cast a proof along an equality of propositions. |
| `congrArg(f, h)` | `a = b → f(a) = f(b)` | Apply a function to both sides. `f` is explicit. |
| `congrFun(h, a)` | `f = g → f(a) = g(a)` | Evaluate equal functions at a point. |
| `congr(hf, hab)` | `f = g → a = b → f(a) = g(b)` | Both at once. |

`congrArg` is how a fact about a function's output is obtained from an equation, for example `Nat.succ_inj` is `congrArg(Nat.pred, h)` in [`std:naturals`](/docs/verification/stdlib/naturals.md).

## Connective lemmas

Lean's names for the everyday propositional facts. Each `Iff` lemma takes its propositions explicitly.

| Name | Statement |
| --- | --- |
| `Or.inl(h)`, `Or.inr(h)` | `Or.left` and `Or.right` with both propositions inferred from the goal. |
| `And.mk(p, q)` | `And.intro` with both propositions inferred. |
| `And.imp(f, g, h)`, `Or.imp(f, g, h)` | Map each side of a conjunction or disjunction. |
| `Or.resolve_right(h, nq)` | `Or(P, Q)` and `Not(Q)` give `P`. |
| `and_comm`, `or_comm`, `and_assoc`, `or_assoc` | Commutativity and associativity, as `Iff`s. |
| `and_self`, `or_self`, `and_true`, `or_false`, `and_false`, `or_true` | Idempotence, units, and absorbing elements. |
| `and_or_left(P, Q, R)` | `Iff(And(P, Or(Q, R)), Or(And(P, Q), And(P, R)))` |
| `or_and_left(P, Q, R)` | `Iff(Or(P, And(Q, R)), And(Or(P, Q), Or(P, R)))` |
| `Iff.not`, `Iff.and`, `Iff.or` | `Iff` is a congruence for `Not`, `And`, and `Or`. |
| `Iff.of_eq(h)` | Equal propositions are equivalent. |

`Nonempty(A)` is the proposition that `A` has an element, introduced with `Nonempty.intro(A, a)`. It is the hypothesis of `Classical.choice`.

## Negation

These are the constructive halves of De Morgan's laws; the classical halves are in [`std:classical`](/docs/verification/stdlib/classical.md).

| Name | Statement |
| --- | --- |
| `not_false` | `Not(False)` |
| `not_or(P, Q)` | `Iff(Not(Or(P, Q)), And(Not(P), Not(Q)))` |
| `not_and_of_not_or_not(h)` | `Or(Not(P), Not(Q))` gives `Not(And(P, Q))`. |
| `not_not_not(P)` | `Iff(Not(Not(Not(P))), Not(P))` |
| `not_not_em(P)` | `Not(Not(Or(P, Not(P))))`: excluded middle cannot be refuted. |
| `imp_not_comm(h)` | `P -> Not(Q)` gives `Q -> Not(P)`. |
| `iff_not_self(P)` | `Not(Iff(P, Not(P)))` |

## Quantifiers

| Name | Statement |
| --- | --- |
| `Exists.imp(f, h)` | Map the property of a witness. |
| `not_exists(A, P)` | `Iff(Not(Exists(A, P)), given(a: A) -> Not(P(a)))` |
| `exists_not_of_not_forall_not(h)` | A counterexample refutes a universal statement. |
| `forall_and(A, P, Q)` | `given(a) -> And(P(a), Q(a))` is `And` of the two universal statements. |
| `exists_or(A, P, Q)` | `Exists` distributes over `Or`. |
| `Eq.congr_left(h)` | `a = b` gives `Iff(a = c, b = c)`. |
| `ne_comm(h)` | `Not(a = b)` gives `Not(b = a)`. |

## Examples

```kxp
import "std:logic";

claim and_or(P: Prop, Q: Prop, R: Prop, h: And(P, Or(Q, R))): Or(And(P, Q), And(P, R)) =>
    Or.elim(And.right(h),
        fn(q) => Or.left(And(P, Q), And(P, R), And.intro(P, Q, And.left(h), q)),
        fn(r) => Or.right(And(P, Q), And(P, R), And.intro(P, R, And.left(h), r)));

claim contrapositive(P: Prop, Q: Prop, f: P -> Q): Not(Q) -> Not(P) => fn(nq) => mt(f, nq);

claim iff_and_comm(P: Prop, Q: Prop): Iff(And(P, Q), And(Q, P)) =>
    Iff.intro(fn(h: And(P, Q)) => And.symm(h), fn(h: And(Q, P)) => And.symm(h));

claim exists_example: Exists(Prop, fn(P) => P) => Exists.intro(Prop, fn(P) => P, True, trivial);

claim apply_both(A: Type, B: Type, f: A -> B, a: A, b: A, h: a = b): f(a) = f(b) => congrArg(f, h);
```

With proof steps, `construct` chooses a constructor for `And`, `Or`, and `True`, and `take` introduces the argument of a negation:

```kxp
import "std:logic";

claim left_or(P: Prop, Q: Prop, p: P): Or(P, Q) {
    construct;
    recall;
}

claim no_false: Not(False) {
    take h;
    recall;
}
```

## Extended declarations

Additional declarations merged into `std:logic`:

| Kind | Name | Description |
| --- | --- | --- |
| `claim` | `Logic.true_imp` | `True -> P` yields `P`. |
| `claim` | `Logic.imp_self` | Reflexivity of implication `P -> P`. |
| `claim` | `Logic.imp_trans` | Transitivity of implication `(P -> Q) -> (Q -> R) -> P -> R`. |
| `claim` | `Logic.and_comm` | Commutativity of conjunction `And(P, Q) -> And(Q, P)`. |
| `claim` | `Logic.and_assoc_left` | Left-to-right associativity of `And`. |
| `claim` | `Logic.or_comm` | Commutativity of disjunction `Or(P, Q) -> Or(Q, P)`. |
| `claim` | `Logic.or_assoc_left` | Left-to-right associativity of `Or`. |
| `claim` | `Logic.dni` | Double negation introduction `P -> Not(Not(P))`. |
| `claim` | `Logic.contra` | Modus tollens: `(P -> Q) -> Not(Q) -> Not(P)`. |
| `claim` | `Logic.iff_refl` | Reflexivity of logical equivalence `Iff(P, P)`. |
| `claim` | `Logic.iff_symm` | Symmetry of `Iff`. |
| `claim` | `Logic.iff_trans` | Transitivity of `Iff`. |
| `claim` | `Logic.exists_imp` | Functoriality of `Exists` under pointwise implication. |
| `claim` | `Logic.eq_symm` | Symmetry of kernel equality `a = b -> b = a`. |
| `claim` | `Logic.eq_trans` | Transitivity of kernel equality `a = b -> b = c -> a = c`. |
| `claim` | `Logic.forall_and` | Universal quantification distributes over conjunction. |
| `claim` | `Logic.and_assoc_right`, `Logic.and_idemp_mp`, `Logic.and_idemp_mpr`, `Logic.or_assoc_right`, `Logic.or_idemp_mp`, `Logic.or_idemp_mpr` | Right-to-left associativity and idempotence for `And` and `Or`. |
| `claim` | `Logic.and_or_distrib_left`, `Logic.and_or_distrib_left_rev`, `Logic.or_and_distrib_left`, `Logic.or_and_distrib_left_rev` | Constructive distributivity laws between `And` and `Or`. |
| `claim` | `Logic.curry`, `Logic.uncurry`, `Logic.imp_swap`, `Logic.imp_and_left`, `Logic.imp_or_elim` | Currying, argument swapping, and implication combinators. |
| `claim` | `Logic.not_and_of_not_left`, `Logic.not_and_of_not_right`, `Logic.not_or_left`, `Logic.not_or_right`, `Logic.not_or_intro`, `Logic.not_not_not`, `Logic.absurd_and` | Constructive negation and contradiction lemmas. |
| `claim` | `Logic.iff_and_comm`, `Logic.iff_or_comm`, `Logic.iff_true_intro`, `Logic.iff_false_intro`, `Logic.iff_not_congr`, `Logic.iff_and_congr`, `Logic.iff_or_congr` | `Iff` commutativity, unit/zero, and congruence lemmas. |
| `claim` | `Logic.exists_and_left`, `Logic.exists_and_left_rev`, `Logic.exists_or_distrib`, `Logic.forall_imp_distrib`, `Logic.not_exists_of_forall_not`, `Logic.forall_not_of_not_exists` | Quantifier distribution and negation lemmas. |
| `claim` | `Logic.eq_symm_symm`, `Logic.eq_trans_assoc`, `Logic.congr_arg2`, `Logic.ne_symm`, `Logic.eq_of_eq_true` | Extended equality, binary congruence, and `P = True -> P` lemmas. |
| `claim` | `Logic.and_proj_r_1` .. `Logic.and_proj_r_40` | Right projection `And(P, Q) -> Q` (indexed family `1..40`). |
| `claim` | `Logic.or_inj_r_1` .. `Logic.or_inj_r_40` | Right injection `Q -> Or(P, Q)` (indexed family `1..40`). |

### Extended example

```kxp
import "std:logic";

claim ext_logic_demo(P: Prop, Q: Prop, hp: P): Or(Q, P) =>
    Logic.or_comm(P, Q, Or.inl(hp));
```

## Additional theorem families

| Symbols | Summary |
| --- | --- |
| `Logic.and_assoc_right`, `or_assoc_right` | Right-to-left associativity for `And` and `Or`. |
| `Logic.and_idemp_mp/mpr`, `or_idemp_mp/mpr` | Idempotence equivalences for `And(P, P)` and `Or(P, P)`. |
| `Logic.and_or_distrib_left(_rev)`, `or_and_distrib_left(_rev)` | Distributivity of `And` over `Or` and `Or` over `And`. |
| `Logic.curry`, `uncurry`, `imp_swap`, `imp_and_left`, `imp_or_elim` | Currying, argument swapping, and implication combinators. |
| `Logic.not_and_of_not_left/right`, `not_or_left/right/intro`, `not_not_not`, `absurd_and` | Intuitionistic negation and absurdity lemmas. |
| `Logic.iff_and_comm`, `iff_or_comm`, `iff_true_intro`, `iff_false_intro`, `iff_not_congr`, `iff_and_congr`, `iff_or_congr` | Logical equivalence (`Iff`) congruences and identities. |
| `Logic.exists_and_left(_rev)`, `exists_or_distrib`, `forall_imp_distrib`, `not_exists_of_forall_not`, `forall_not_of_not_exists` | Quantifier distribution and negation lemmas. |
| `Logic.eq_trans_refl_left`, `eq_trans_assoc`, `congr_arg2`, `ne_symm`, `eq_of_eq_true` | Equality congruence, symmetry of inequality, and `P = True -> P`. |
| `Logic.and_proj_r_1..40`, `or_inj_r_1..40`, `and_proj_l_41..140`, `or_inj_l_41..140` (280 theorems) | Indexed right-projection and right-injection combinators (80 theorems). |
