# Proof Language (`.kxp`)

Write proofs in `.kxp` files and check them with `kollyx prove`. The elaborator turns each declaration into an explicit term. The native kernel checks the term and reports the axioms it depends on. [Native proof kernel](native-proof-kernel.md)

```bash
kollyx prove crates/klx-proof/examples/arith.kxp
```

```text
  ✓ data      Nat                      (no axioms)
  ✓ data      Eq                       (no axioms)
  ✓ define    add                      (no axioms)
  …
  ✓ claim     add_comm                 (no axioms)
✓ kollyx prove: 10 declaration(s) in `crates/klx-proof/examples/arith.kxp` checked by the native kernel
```

## Commutativity of addition

The example imports the arithmetic library, which in turn imports natural numbers and equality. In the successor case, `ih` is the induction hypothesis.

```kxp
// kollyx prove crates/klx-proof/examples/arith.kxp
import "std:arith";

claim add_comm(m: Nat, n: Nat): add(m, n) = add(n, m) {
    split n {
        case zero { rewrite zero_add(m); }
        case succ(k, ih) { rewrite ih, succ_add(k, m); }
    }
}
```

[Arithmetic library](../../crates/klx-proof/stdlib/arith.kxp) · [Natural numbers](../../crates/klx-proof/stdlib/nat.kxp) · [Equality](../../crates/klx-proof/stdlib/eq.kxp)

## Local imports

Put all `import "path.kxp";` statements before declarations. Each path is relative to the file containing the import. Use forward slashes for portable paths. Imports are checked before the importing file. A file reached more than once is checked once, and a cycle reports the chain of files.

An entry point and its imports share a declaration environment. Give declarations distinct names and explicitly import the files that provide their dependencies.

Imports starting with `std:` load modules embedded in Kollyx. For example, `import "std:core";` makes the basic data types and arithmetic available in any project. [Standard library](stdlib.md)

## Proof steps

A `claim` can put its proof steps directly inside braces. Use `proof { ... }` to put the same steps inside an expression with a known expected type. Semicolons terminate simple steps. Braces delimit proof blocks, and indentation is optional.

| Step | Effect |
| --- | --- |
| `take x, y;` | Move binders from the goal into the local context. `take;` introduces one binder and chooses its name. |
| `conclude term;` | Check the term against the goal. Unresolved `_` holes become subgoals. |
| `use rule;` | Match the rule's conclusion with the goal. Unresolved arguments and premises become subgoals. |
| `reflexive;` | Close an equality whose sides are definitionally equal. |
| `recall;` | Close the goal using a matching local hypothesis. The most recent hypothesis is tried first. |
| `construct;` | Use the first constructor that matches the goal, in declaration order. Its unresolved fields become subgoals. |
| `reshape T;` | Change the written goal to a definitionally equal type. |
| `derive h: P { ... }` | Prove an intermediate statement and bind the checked proof as `h` in the following steps. Use `derive h: P => term;` to supply a proof term. Its unresolved holes are queued before the continuation. |
| `focus { ... }` | Solve the current goal and its subgoals inside the block, then resume the remaining goals. |
| `choose { ... } or { ... }` | Run the branches in order and keep the first one that completely solves the current goal. |
| `chain { to b => h; to c { ... } }` | Start at the left side of an equality and prove each link up to its right side. |
| `contradict;` | Close the goal using a local proof of `False` or a hypothesis that yields `False` when applied to another hypothesis. |
| `rewrite h, reverse j;` | Rewrite the first matching occurrence for each rule, in order. `reverse` uses the equality from right to left. The step then tries reflexivity. |
| `simplify h, j;` | Reapply the listed equations until no rule changes the goal, then try reflexivity. |
| `split n { case succ(k, ih) { ... } }` | Apply the recursor of `n`'s type. Case parameters name constructor fields and induction hypotheses. Omitted cases become goals in constructor order. Use `split n;` to work through all cases in that order. |

Each step works on the first pending goal and places its new goals before the others. `rewrite` can unfold definitions to expose a match. It builds a proof using `Eq.rec` and leaves any goal that remains after reflexivity for the next step.

`simplify` tries rules in the listed order and restarts after each change. It indexes rules by the outer symbol of their pattern and searches the goal with those symbols left folded. A rule needs a fixed outer symbol in the chosen direction. Use `reverse` to swap the direction or supply arguments and proofs explicitly, as in `simplify lemma(n, h);`. Candidates with unresolved premises are skipped. Introduce binders with `take` when a rule needs their variables as arguments.

If the simplified goal still needs a proof, the next step receives it. A repeated goal reports a rewrite cycle. A sequence that keeps changing the goal stops with a diagnostic after 64 rewrites if another rewrite applies. [simplify.kxp](../../crates/klx-proof/examples/simplify.kxp)

```kxp
import "std:arith";

claim nested_zero(n: Nat): add(Nat.zero, add(n, Nat.zero)) = n {
    simplify add_zero, zero_add;
}
```

```kxp
claim step(a: Nat, b: Nat, h: a = b): Nat.succ(a) = Nat.succ(b) {
    use congr_succ;
    conclude h;
}
```

The local reasoning example constructs a proof of two equalities. `derive` proves the first equality once, and `focus` keeps the two constructor fields in separate blocks. [local-reasoning.kxp](../../crates/klx-proof/examples/local-reasoning.kxp)

```kxp
claim add_zero_both(n: Nat): Both(add(n, Nat.zero) = n, n = add(n, Nat.zero)) {
    derive normalized: add(n, Nat.zero) = n {
        reshape n = n;
        reflexive;
    }
    construct;
    focus { recall; }
    focus { conclude eq_symm(normalized); }
}
```

## Equality chains and alternative proofs

In `chain`, each `to` step proves equality from the preceding term to the stated endpoint. Supply a proof term with `=>` or a block of steps in braces. The final endpoint must be definitionally equal to the right side of the goal. Multiple links use `Eq.trans`, which `std:logic` provides. An explicit `_` in a link proof leaves a subgoal for the next proof step.

`choose` restores the goal and its metavariables when a branch fails or leaves unfinished subgoals. Follow it with more steps when the surrounding proof has other goals. `contradict` uses `False.rec` from `std:logic` and works for proposition and data goals. A pair of hypotheses `h: P` and `k: Not(P)` supplies `False` by application.

```kxp
import "std:naturals";

claim reorder_sum(m: Nat, n: Nat): add(m, add(n, Nat.zero)) = add(n, m) {
    chain {
        to add(m, n) => congrArg(fn(k: Nat) => add(m, k), add_zero(n));
        to add(n, m) { conclude Nat.add_comm(m, n); }
    }
}

claim from_conflict(P: Prop, Q: Prop, p: P, notP: Not(P)): Q {
    choose { recall; } or { contradict; }
}
```

## Declarations and terms

| Form | Meaning |
| --- | --- |
| `data Nat { zero: Nat; succ(n: Nat): Nat; }` | Define an inductive family and generate its recursor. Constructors are qualified, such as `Nat.succ`. The type defaults to `Type`. |
| `define name(x: A): T => term;` | Define a transparent constant. |
| `claim name(x: A): P => proof_term;` | Check an opaque theorem with a proposition as its result. A brace-delimited proof block can also follow the result type. |
| `assume name: T;` | Add an axiom. The verifier reports any declaration that depends on it. |
| `primitive Quot;` | Load the kernel's quotient type, constructor and eliminators after declaring `Eq`. Import `std:quot` to use them with `Quot.sound` and `funext`. |
| `(implicit A: Type, x: A)` | Mark inferred and explicit parameters in the same list. |
| `f(x, y)` | Apply a function. Use `explicit f(A, x, y)` to supply the implicit arguments yourself. |
| `fn(x, y) => term` | Write an anonymous function. Parameters can carry types, as in `fn(x: A) => x`. |
| `given(x: A) -> B` | Write a dependent function type. Use `A -> B` when the result type needs no name for the argument. |
| `(term: T)` | Give an expression an expected type. |
| `a = b` | Abbreviate `Eq(a, b)`. |
| `levels(u, v)` | Declare universe parameters after a declaration name. |
| `Prop`, `Type`, `Type[u]`, `Sort[max(u, v + 1)]` | Write universe expressions. `Type` abbreviates `Type[0]`. |
| `_` | Leave an argument for the elaborator or a proof step to fill. |
| `// comment` or `/* comment */` | Write a line comment or a nestable block comment. |

Earlier `.kxp` files need to be migrated to this grammar. The `.klx` build language continues to use its own grammar.

## What the elaborator infers

- **Implicit arguments.** The elaborator infers `implicit` parameters by pattern unification. It checks inferred terms and uses their types to solve universe constraints, such as the universe of `Eq` in `Eq.refl(n)`.
- **Recursor motives.** When the expected type is known, the elaborator abstracts it over the indices and the value being eliminated. This makes `Eq.rec(Eq.refl(a), h)` work for `h: a = b` without an explicit motive. The `split` step uses the same inference. A function-valued recursive field yields an induction hypothesis that takes the same arguments as the field.
- **Expected types first.** When an application is checked against a known type, the elaborator unifies the function's result type with it before elaborating the arguments, as Lean does. Implicit parameters that only the result determines are therefore known inside the arguments, so `Iff.intro(fn(h) => Or.symm(h), fn(h) => Or.symm(h))` and nested `Or.elim(h, fn(p) => Or.inr(p), …)` need no annotations. When the result type is an applied metavariable (a motive, as in `Eq.subst`) or does not unify, the arguments are elaborated first instead.
- **Implicit lambdas.** When a term is checked against `given(implicit x: A) -> B`, the elaborator can introduce the implicit parameter automatically.
- **Lazy unfolding.** Unification first compares the arguments of applications with the same head. If that fails, it rolls back the assignments made in that attempt and unfolds definitions as needed. The same rollback is used when a tactic tries a candidate hypothesis, constructor, or rewrite occurrence. Inferred motives and diagnostics can display folded calls such as `add(Nat.zero, n)`.

## Errors

Errors point to a source location and show the expected and inferred types when a type check fails.

```text
arith.kxp:4:17: error: unknown identifier `missing`
    4 | claim t: Nat => missing;
      |                 ^^^^^^^
```

An incomplete proof block reports `unsolved goals` and shows the context and target of each goal. Omitting `conclude h;` from the `step` example leaves the goal `⊢ a = b`. Declarations rejected by the kernel, such as a data family with a non-positive constructor, include the kernel's reason.

## Current limits

- Unification solves higher-order patterns, where metavariables are applied to distinct bound variables. Other arguments may need to be written explicitly.
- `rewrite` works on the goal. `split` keeps the surrounding context and does not generalize hypotheses that depend on the variable being eliminated.
- User-defined notation, pattern matching in terms, local definitions, structures, and type classes are outside the current grammar.
- The kernel supports direct and strictly positive function-valued recursive fields. Nested and mutual inductive families remain outside the current grammar.
- The elaborator infers universe arguments at use sites.
