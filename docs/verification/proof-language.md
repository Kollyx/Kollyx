# Proof Language (`.kxp`)

Proofs live in their own files, with the `.kxp` extension, separate from the `.klx` build DSL (whose `fn` and `macro` run at build time). `kollyx prove` parses a `.kxp` file, **elaborates** each declaration into explicit terms, and has the [native proof kernel](native-proof-kernel.md) re-check every one from scratch:

```bash
kollyx prove crates/klx-proof/examples/arith.kxp
```

```text
  ✓ inductive Nat                      (no axioms)
  ✓ inductive Eq                       (no axioms)
  ✓ def       add                      (no axioms)
  …
  ✓ theorem   add_comm                 (no axioms)
✓ kollyx prove: 10 declaration(s) in `crates/klx-proof/examples/arith.kxp` checked by the native kernel
```

The elaborator (`klx-proof`) is **not trusted**: a bug in it can only reject a valid proof, never make the kernel accept an invalid one (the de Bruijn criterion). Like the kernel, it is `no_std` with no dependencies and builds for WebAssembly.

## Commutativity of addition

```text
inductive Nat : Type where
  | zero : Nat
  | succ : Nat → Nat

/- `a = b` is notation for `Eq a b`. -/
inductive Eq.{u} {α : Sort u} (a : α) : α → Prop where
  | refl : Eq a a

-- m + 0 = m,  m + succ k = succ (m + k)
def add (m n : Nat) : Nat :=
  Nat.rec m (fun k ih => Nat.succ ih) n

theorem add_zero (n : Nat) : add n Nat.zero = n :=
  Eq.refl n

theorem congr_succ {a b : Nat} (h : a = b) : Nat.succ a = Nat.succ b :=
  Eq.rec (Eq.refl (Nat.succ a)) h

theorem eq_symm {a b : Nat} (h : a = b) : b = a :=
  Eq.rec (Eq.refl a) h

theorem eq_trans {a b c : Nat} (h₁ : a = b) (h₂ : b = c) : a = c :=
  Eq.rec h₁ h₂

theorem zero_add (n : Nat) : add Nat.zero n = n := by
  induction n with
  | zero => rfl
  | succ k ih =>
    rw [ih]

theorem succ_add (m n : Nat) : add (Nat.succ m) n = Nat.succ (add m n) :=
  Nat.rec (Eq.refl (Nat.succ m)) (fun k ih => congr_succ ih) n

theorem add_comm (m n : Nat) : add m n = add n m := by
  induction n with
  | zero => rw [zero_add m]
  | succ k ih =>
    rw [ih, succ_add k m]
```

The same proof written directly as kernel terms needs every implicit argument, every `Eq.rec` motive and every universe level spelled out ([`tests/inductive.rs`](../../crates/klx-kernel/tests/inductive.rs)); here the elaborator infers them.

## Tactic blocks

Use `by` where the expected type is known, such as the body of a theorem. Put tactics on equally indented lines or separate them with `;`. Each tactic works on the first pending goal. Its new goals go before the remaining goals.

| Tactic | Effect |
| --- | --- |
| `intro x y` | Move binders from the goal into the local context. `intro` introduces one binder and chooses its name. |
| `exact e` | Check `e` against the goal. Unresolved `_` holes become subgoals. |
| `apply e` | Match the conclusion of `e` against the goal. Unresolved premises and arguments become subgoals. |
| `rfl` | Prove an equality when both sides are definitionally equal. |
| `rw [h₁, ← h₂]` | Rewrite the first matching occurrence per rule, in order, and then try `rfl`. Use `←` or `<-` for the reverse direction. |
| `induction n with` | Use the recursor for `n`'s type. A branch such as `\| succ k ih => …` names the constructor fields and induction hypotheses. Omitted cases remain as goals in constructor order. |

`rw` searches the target for a matching head symbol and unifies the arguments. It can unfold definitions to expose a match and uses `Eq.rec` to transport the proof. If reflexivity leaves the rewritten target open, the following tactics work on that target.

```text
theorem step (a b : Nat) (h : a = b) : Nat.succ a = Nat.succ b := by
  apply congr_succ
  exact h
```

## Syntax

| Form                                                                           | Meaning                                                                                                                                      |
| ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `inductive I.{u} (params) : indices → Sort v where \| c : T …`              | Inductive family; constructors are named `I.c`, take the parameters with the binder kind written in the header, and `I.rec` is generated |
| `def name (binders) : T := e`                                                | Transparent definition (unfolded lazily, only when needed)                                                                                   |
| `theorem name (binders) : P := proof`                                        | Opaque theorem; `P` must be a proposition                                                                                                  |
| `axiom name (binders) : T`                                                   | Assumption, reported by `axioms`                                                                                                           |
| `(x y : A)`, `{x : A}`                                                     | Explicit and implicit binders                                                                                                                |
| `fun x y => e`, `fun (x : A) => e`, `λ`                                 | Functions                                                                                                                                    |
| `∀ (x : A), B`, `∀ x : A, B`, `(x : A) → B`, `A → B`               | Dependent and plain function types (`forall`, `->` also work)                                                                            |
| `a = b`                                                                      | `Eq a b`                                                                                                                                   |
| `Prop`, `Type`, `Type u`, `Sort u`, `Sort (max u v)`, `Type (u+1)` | Universes; universe parameters are declared after the name: `def f.{u}`                                                                    |
| `_`                                                                          | A hole the elaborator must fill                                                                                                              |
| `by ...`                                                                     | A tactic proof checked against an expected type |
| `@f`                                                                         | `f` with no implicit arguments inserted                                                                                                    |
| `(e : T)`                                                                    | Type ascription                                                                                                                              |
| `-- …`, `/- … -/`                                                        | Comments (block comments nest)                                                                                                               |

## What the elaborator infers

- **Implicit arguments.** `{x : A}` binders become metavariables, solved by higher-order *pattern* unification (Miller patterns). Solutions are type-checked, which also determines universe levels: in `Eq.refl n` the universe of `Eq` is inferred from the type of `n`.
- **Recursor motives.** Applying `I.rec` with an expected type computes the motive by abstracting the expected type over the indices and the value being eliminated, as Lean's `elabAsElim` does. `Eq.rec (Eq.refl a) h` rewrites along `h : a = b` without writing the motive, and `Nat.rec base step n` is induction on `n`.
- **Implicit λ.** A term checked against `{x : A} → B` is wrapped in an implicit function automatically.
- **Lazy unfolding.** Definitions stay folded and are unfolded only when needed, as in Lean's lazy δ-reduction: to compute a recursor on a value, to see the shape of a type, or when unification fails. Comparing `f args` with `f args'` first compares the arguments; if that fails, any assignment it made is undone and the definition declared last is unfolded one step (both, when declared together) before retrying. So `add_comm _ _ : 2 + 3 = 3 + 2` finds both arguments, and messages and inferred motives show `add 0 n` rather than the recursor it computes to.

## Errors

Errors point at the source with `file:line:col` and a caret, and type mismatches show both types:

```text
arith.kxp:3:20: error: unknown identifier `missing`
    3 | theorem t : Nat := missing
      |                    ^^^^^^^
```

Declarations the kernel rejects (for example a non-positive inductive) are reported as `kernel rejected `name`: …` with the kernel's reason.

An incomplete `by` block reports `unsolved goals` with each remaining local context and target. For example, omitting `exact h` from `step` leaves `⊢ a = b`.

## Current limits

- Unification solves higher-order *patterns* only (a metavariable applied to distinct bound variables); other problems are not postponed, so an argument that needs one may have to be written explicitly.
- `rw` rewrites the target. `induction` keeps the surrounding context in scope and does not generalize hypotheses that depend on the variable being eliminated.
- No notation declarations, `match`, `let`, structures or type classes; `=` is the only built-in notation.
- Only the inductive families the kernel supports (no functional, nested or mutual inductives).
- Explicit universe arguments at use sites (`f.{0}`) are not supported; they are always inferred.
