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

The example defines natural numbers and equality from scratch. The proof of `add_comm` splits the goal into a zero case and a successor case. In the successor case, `ih` is the induction hypothesis.

```kxp
// Natural numbers and equality checked by the Kollyx kernel.
// kollyx prove crates/klx-proof/examples/arith.kxp

data Nat {
    zero: Nat;
    succ(n: Nat): Nat;
}

/* `a = b` abbreviates `Eq(a, b)`. Its recursor transports proofs along
   equalities. The elaborator infers the motive from the goal. */
data Eq levels(u)(implicit A: Sort[u], a: A): given(b: A) -> Prop {
    refl: Eq(a, a);
}

// Addition recurses on the second argument.
define add(m: Nat, n: Nat): Nat =>
    Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);

claim add_zero(n: Nat): add(n, Nat.zero) = n => Eq.refl(n);

claim congr_succ(implicit a: Nat, implicit b: Nat, h: a = b):
    Nat.succ(a) = Nat.succ(b) => Eq.rec(Eq.refl(Nat.succ(a)), h);

claim eq_symm(implicit a: Nat, implicit b: Nat, h: a = b): b = a =>
    Eq.rec(Eq.refl(a), h);

claim eq_trans(implicit a: Nat, implicit b: Nat, implicit c: Nat, h: a = b, j: b = c):
    a = c => Eq.rec(h, j);

claim zero_add(n: Nat): add(Nat.zero, n) = n {
    split n {
        case zero { reflexive; }
        case succ(k, ih) { rewrite ih; }
    }
}

claim succ_add(m: Nat, n: Nat): add(Nat.succ(m), n) = Nat.succ(add(m, n)) =>
    Nat.rec(Eq.refl(Nat.succ(m)), fn(k, ih) => congr_succ(ih), n);

claim add_comm(m: Nat, n: Nat): add(m, n) = add(n, m) {
    split n {
        case zero { rewrite zero_add(m); }
        case succ(k, ih) { rewrite ih, succ_add(k, m); }
    }
}
```

## Proof steps

A `claim` can put its proof steps directly inside braces. Use `proof { ... }` to put the same steps inside an expression with a known expected type. Semicolons terminate individual steps. Braces delimit `split` and `case` blocks, and indentation is optional.

| Step | Effect |
| --- | --- |
| `take x, y;` | Move binders from the goal into the local context. `take;` introduces one binder and chooses its name. |
| `conclude term;` | Check the term against the goal. Unresolved `_` holes become subgoals. |
| `use rule;` | Match the rule's conclusion with the goal. Unresolved arguments and premises become subgoals. |
| `reflexive;` | Close an equality whose sides are definitionally equal. |
| `rewrite h, reverse j;` | Rewrite the first matching occurrence for each rule, in order. `reverse` uses the equality from right to left. The step then tries reflexivity. |
| `split n { case succ(k, ih) { ... } }` | Apply the recursor of `n`'s type. Case parameters name constructor fields and induction hypotheses. Omitted cases become goals in constructor order. Use `split n;` to work through all cases in that order. |

Each step works on the first pending goal and places its new goals before the others. `rewrite` can unfold definitions to expose a match. It builds a proof using `Eq.rec` and leaves any goal that remains after reflexivity for the next step.

```kxp
claim step(a: Nat, b: Nat, h: a = b): Nat.succ(a) = Nat.succ(b) {
    use congr_succ;
    conclude h;
}
```

## Declarations and terms

| Form | Meaning |
| --- | --- |
| `data Nat { zero: Nat; succ(n: Nat): Nat; }` | Define an inductive family and generate its recursor. Constructors are qualified, such as `Nat.succ`. The type defaults to `Type`. |
| `define name(x: A): T => term;` | Define a transparent constant. |
| `claim name(x: A): P => proof_term;` | Check an opaque theorem with a proposition as its result. A brace-delimited proof block can also follow the result type. |
| `assume name: T;` | Add an axiom. The verifier reports any declaration that depends on it. |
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
- **Recursor motives.** When the expected type is known, the elaborator abstracts it over the indices and the value being eliminated. This makes `Eq.rec(Eq.refl(a), h)` work for `h: a = b` without an explicit motive. The `split` step uses the same inference for its recursor.
- **Implicit lambdas.** When a term is checked against `given(implicit x: A) -> B`, the elaborator can introduce the implicit parameter automatically.
- **Lazy unfolding.** Unification first compares the arguments of applications with the same head. If that fails, it rolls back the attempted assignments and unfolds definitions as needed. For example, `add_comm(_, _)` can infer both arguments from an equality between two calls to `add`. Inferred motives and diagnostics can display folded calls such as `add(Nat.zero, n)`.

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
- The kernel supports directly recursive inductive families. Functional, nested, and mutual inductives remain planned.
- The elaborator infers universe arguments at use sites.
