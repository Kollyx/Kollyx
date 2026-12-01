# Native Proof Kernel

`klx-kernel` checks explicitly typed proof terms and supports WebAssembly. `kollyx prove file.kxp` elaborates and checks a `.kxp` file and its imports. Set `prover: "kollyx"` in `@formal` to link a checked claim to a manuscript label. [Proof language](/docs/verification/proof-language.md) · [Formal proof bindings](/docs/verification/formal-proofs.md)

## Identity

The identity function declares a universe parameter and an inferred type argument.

```kxp
define id levels(u)(implicit A: Sort[u], x: A): A => x;
```

The kernel receives the explicit term `λ (A : Sort u) (x : A). x` with type `(A : Sort u) → A → A`.

## Core language

The kernel stores `Var`, `Sort`, `Pi`, `Lam`, `App`, `Let`, and `Const` in an arena. Each `TermId` belongs to the `Kernel` that allocated it. Variables use de Bruijn indices in syntax, so `Var(0)` refers to the innermost binder. Evaluation uses de Bruijn levels, and readback converts them to indices.

`Pi` represents dependent function types. Lambdas carry domain annotations, `Let` carries a type annotation, and `Const` supplies its universe arguments explicitly.

## Declarations

| Method | Kind | Unfolded by δ | Requirement |
| --- | --- | --- | --- |
| `declare_axiom(name, params, ty)` | `DeclKind::Axiom` | — (no body) | `ty` is a type |
| `define(name, params, ty, body)` | `DeclKind::Definition` | yes | `body : ty` |
| `declare_theorem(name, params, ty, proof)` | `DeclKind::Theorem` | never | `proof : ty` and `ty : Prop` (`TheoremNotProp` otherwise) |

Every declaration is checked before its name enters the environment, may refer only to earlier declarations, and a rejected declaration leaves the environment unchanged. Theorems are opaque: their proofs are never unfolded during conversion, which keeps checking fast, and by proof irrelevance which proof was given cannot matter.

`declaration(name)` returns a `DeclInfo` (kind, universe parameters, type, and body). `axioms_of(name)` returns the axioms the declaration depends on, transitively through its type, its body, and the declarations they mention; an axiom depends on itself, and a theorem proved from no assumptions depends on none beyond those in its statement. This is the information `@formal` reports as *axiom-dependent*.

## Inductive types

`declare_inductive(InductiveDecl { name, universe_params, num_params, ty, constructors })` declares an inductive family `I : Π (params) (indices), Sort u` with constructors `c : Π (params) (fields), I params indices`. Constructor types are closed terms that mention the family as `I.{u0, u1, …}`. The kernel checks, before anything enters the environment:

- **Shape.** The family's type is a telescope ending in a sort; each constructor starts with the family's parameters (definitionally equal domains) and returns `I` applied to those parameters as bound variables, in order, and to indices that do not mention `I`.
- **Strict positivity.** A recursive field may return `I params indices` directly or after taking arguments whose types are free of `I`. The result indices are also free of `I`.
- **Universes.** Every field's type lives in a sort no larger than `Sort u`, unless the family is a proposition (`Prop` is impredicative).
- **Fresh names.** The family, its constructors, and its recursor `I.rec`.

The kernel then generates the recursor, as in Lean:

```text
I.rec : Π params (motive : Π indices (x : I params indices), Sort v)
          (minor_c : Π fields (ih : motive idx field)…, motive idx' (c params fields))…
          indices (major : I params indices), motive indices major
```

with one induction hypothesis per recursive field. The generated type is **checked by the kernel itself** before the recursor is trusted. A family that may be a proposition eliminates only into `Prop` (the recursor has no extra universe `v`), unless it is a syntactic subsingleton: no constructor (`False`), or one constructor whose fields are all proofs or appear in its result indices (`True`, `And`, `Eq`). So `Eq.rec` can rewrite in any universe, while `Or.rec` and `Exists.rec` eliminate only into propositions. `recursor_of(name)` and `large_elimination(name)` report both.

**ι-reduction.** `I.rec params motive minors indices (c params fields)` reduces to `minor_c fields ihs`. Each induction hypothesis is the recursor applied to a recursive field, built **lazily**: it is reduced only if the case uses it (so `pred` on a large numeral does no recursion). Recursors applied to anything other than a constructor stay stuck.

The kernel rejects nested inductives such as `List T` inside `T` and mutual inductives.

## Natural number literals

`Term::NatLit(n)` is the number `n` written in binary. It has type `Nat` once `Nat` is declared with exactly the shape `data Nat { zero: Nat; succ(n: Nat): Nat; }`: no parameters, those two constructors in that order, and type `Type`. Before that, or for a `Nat` of another shape, a literal is rejected (`nat_literals_available()` reports which).

A literal is definitionally `Nat.succ` applied `n` times to `Nat.zero`. ι-reduction and conversion take one `Nat.succ` off a literal when they need a constructor, so `Nat.rec` computes on literals, `3 ≡ Nat.succ(2)`, and literals change the cost of checking, never which terms are equal.

**Accelerated operations.** `register_nat_op(name)` makes a definition compute in binary when it is applied to two numbers (literals, or `Nat.zero` and `Nat.succ` of numbers). The kernel accepts the definition only if it is definitionally equal to one of its own reference definitions, built from `Nat.rec` and `Bool.rec`:

| Operation | Reference definition |
| --- | --- |
| Addition | `Nat.rec(m, fn(k, ih) => succ(ih), n)` |
| Truncated subtraction | `Nat.rec(m, fn(k, ih) => pred(ih), n)` |
| Multiplication | `Nat.rec(zero, fn(k, ih) => add(ih, m), n)` |
| Power | `Nat.rec(succ(zero), fn(k, ih) => mul(ih, m), n)` |
| `≤` test | recursion on `m` producing a function of `n`, as `Nat.lebFrom` in `std:naturals` |
| Equality test | `if leb(m, n) then leb(n, m) else false`, or recursion on `m` and then `n`, as `Nat.beq` in `std:decidable` |

So a definition named `Nat.add` that computes something else is rejected, and a registered operation computes exactly what its definition would. The `≤` and equality tests also need `Bool` declared as `data Bool { false: Bool; true: Bool; }`. Applied to anything other than two numbers, a registered operation unfolds as an ordinary definition. Results that do not fit in 128 bits are not accelerated: the operation then unfolds, and a very large computation reaches the depth limits.

In `.kxp`, `@[accelerate]` on a `define` registers it. The standard library marks `add`, `Nat.add`, `Nat.sub`, `Nat.mul`, `Nat.pow`, `Nat.leb`, `Nat.eqb`, and `Nat.beq`, so `decide` proves `1000 * 1000 = 1000000` and `reflexive` proves `Nat.pow(2, 64) = 18446744073709551616` without unary arithmetic.

### Functional recursive fields

This example uses a function to store the children of a tree. The recursor gives `followFirst` an induction hypothesis `below` that takes a child index.

```kxp
import "std:nat";
import "std:eq";

data Tree {
    leaf: Tree;
    branch(children: Nat -> Tree): Tree;
}

define followFirst(t: Tree): Nat =>
    Tree.rec(Nat.zero, fn(children, below) => Nat.succ(below(Nat.zero)), t);

claim one_branch: followFirst(Tree.branch(fn(n) => Tree.leaf)) = Nat.succ(Nat.zero) {
    reflexive;
}
```

`Acc` uses an indexed recursive function with a proof argument. Its generated recursor supports well-founded induction and recursion. [Well-founded recursion](/docs/verification/stdlib/wellfounded.md)

### Example: commutativity of addition by induction

The kernel tests declare `Nat`, define `add` with `Nat.rec` (recursion on the second argument: `m + 0 = m`, `m + succ k = succ (m + k)`), declare `Eq` (parameters `α a`, one index), and prove, with no axioms:

| Theorem | Statement | Proof |
| --- | --- | --- |
| `add_zero` | `n + 0 = n` | `Eq.refl n`, because `n + 0` computes to `n` |
| `congr_succ` | `a = b → succ a = succ b` | `Eq.rec`: rewrite `succ a = succ a` along `a = b` |
| `eq_symm` | `a = b → b = a` | `Eq.rec`: rewrite `a = a` along `a = b` |
| `eq_trans` | `a = b → b = c → a = c` | `Eq.rec`: rewrite `a = b` along `b = c` |
| `zero_add` | `0 + n = n` | induction on `n`: base `Eq.refl 0`; step `congr_succ` on the hypothesis, since `0 + succ k` computes to `succ (0 + k)` |
| `succ_add` | `succ m + n = succ (m + n)` | induction on `n`: base `Eq.refl (succ m)`; step `congr_succ` on the hypothesis |
| `add_comm` | `m + n = n + m` | induction on `n`: base `eq_symm (zero_add m)`; step `eq_trans (congr_succ ih) (eq_symm (succ_add k m))`, since `m + succ k` computes to `succ (m + k)` |

`axioms_of` is empty for every one of them, and `add_comm 2 3` checks against `2 + 3 = 3 + 2`. Wrong proofs are rejected with a type mismatch: a step of `zero_add` that uses the hypothesis as is, and a step of `add_comm` that forgets the final symmetry.

The `.kxp` arithmetic example proves `zero_add` and `add_comm` with brace-delimited claims. The elaborator translates `split` into the generated `Nat.rec` and `rewrite` into applications of `Eq.rec`. It reports pending goals and their local contexts before submitting the completed proof to the kernel. [Arithmetic example](https://github.com/Kollyx/kollyx/blob/HEAD/crates/klx-proof/examples/arith.kxp) · [Proof steps](/docs/verification/proof-language.md#proof-steps)

## Quotients

The kernel provides `Quot(r)`, `Quot.mk(r, a)`, `Quot.lift(f, compatible, q)`, and `Quot.ind`. The compatibility proof must establish that `f` sends related representatives to equal results. Lifting and induction compute on `Quot.mk`. `std:quot` makes the primitive available and declares the tracked axiom `Quot.sound`. It proves `funext` from that axiom and function eta conversion. [Quotients](/docs/verification/stdlib/quot.md)

## Universes and conversion

| Rule | Meaning |
| --- | --- |
| `Prop = Sort(0)` | `Prop` classifies propositions. |
| `Type u = Sort(succ(u))` | `Type 0` is `Sort(1)`. |
| `Sort(u) : Sort(succ(u))` | A universe lives one level higher. |
| `Π (x : A), B : Sort(imax(u, v))` | If `A : Sort(u)` and `B : Sort(v)` under `x`, the product lives at level `imax(u, v)`. |

`imax(u, v)` is zero when `v` is zero and `max(u, v)` otherwise. A proposition can therefore quantify over any universe and remain in `Prop`, including when the codomain's level becomes zero after instantiation. Universe levels support parameters, successor, maximum, and `imax`. Equality compares the levels under every assignment of natural numbers to their parameters. Conversion has no cumulativity.

Normalization by evaluation (NbE) computes normal forms using β-reduction for function application, δ-reduction for transparent definitions, and ζ-reduction for `let` bindings. Conversion (definitional equality) compares the resulting values and adds two rules:

- **η for functions.** `f ≡ λ x. f x`, in either direction and under binders.
- **Definitional proof irrelevance.** Two values whose type is a proposition are equal when their types are equal: any two proofs `p q : P` with `P : Prop` are interchangeable, also inside dependent types (`B p ≡ B q`). Values of a `Type`, and proofs of different propositions, keep their identity. To apply the rule, conversion tracks the types of the variables in scope and infers the types of stuck terms; it is tried only after structural comparison fails, so the common path is unaffected.

**Lazy δ-reduction.** Evaluation keeps definitions folded: `Real.Value.add(a, b)` stays an application of the constant `Real.Value.add`. A definition is unfolded only where its shape is needed: by `whnf` when the major premise of a recursor or a quotient eliminator must be a constructor, when a type must be a product or a sort, and during conversion. Conversion first compares two applications of the same definition by their arguments; when that fails, or the heads differ, it unfolds the definition declared later (both when they were declared together) and compares again, as Lean's kernel does. So `add(a, b) ≡ add(a, b)` costs one comparison of arguments instead of comparing the unfolded bodies, and unfolding is a loop, so a chain of definitions of any length needs no stack. Unfolding gives the same value that eager evaluation would, so lazy δ changes cost, never which terms are equal. `normalize` and `infer` read back with every definition unfolded; error messages keep definitions folded, as they were written.

## Checking Proof Terms

`infer` returns a normalized type, `check` compares a term against a well-formed type, `normalize` reads back a checked term's normal form, and `definitionally_equal` compares checked terms by their types and values. These methods take terms closed over local variables and the number of universe parameters in scope. Errors identify the offending term and report its local context.

## Depth limits

Checking, evaluation, readback, and conversion recurse on the structure of terms and values, and the stack cost of one level depends on the term's shape and on the build profile. The kernel therefore measures the stack it uses during each call and fails with `ErrorKind::DepthExceeded` instead of overflowing the stack — which, in a browser, would crash the page without an error message.

| Setting | Default | Meaning |
| --- | --- | --- |
| `Kernel::set_stack_budget(bytes)` | `DEFAULT_STACK_BUDGET` = 512 KiB | Maximum stack a single kernel call may use below its entry point. |
| `Kernel::set_max_depth(steps)` | `DEFAULT_MAX_DEPTH` = 100 000 | Backstop on nested steps, for engines whose call stack is separate from linear memory. |

With the default budget, the tests measured how deeply terms can nest before the error:

| Build | Nested levels that fit |
| --- | --- |
| Debug (unoptimized) | about 40–60 (applications and `let` chains are the costliest) |
| Release | about 200–400 or more |

A host on a larger stack can raise the budget; keep it well below the thread's stack size. The error is reported as soon as the limit is reached, never as a partial result, so it cannot make a check or a conversion succeed. Error messages print subterms nested deeper than 32 levels as `…`.

## Performance

Checking is linear in the nesting depth of a term:

- **Persistent environments.** Closures share their environment instead of copying it, so applying a closure costs O(1) rather than O(scope depth).
- **λ inference without readback.** When inferring `λ (x : A). b`, the type of `b` is reused as a term when it was built in the same scope, instead of being read back at every binder.
- **Deferred arguments.** The result type of an application `f a` is instantiated with a deferred value of `a`, evaluated only if the type depends on it, and at most once. Forcing a deferred value is exactly evaluating it, so this changes cost, never results.

- **Closed-term caches.** Every term records, when allocated, the range of de Bruijn indices free in it. A closed term mentions no local variable, so within one kernel call its inferred type and its value are the same in every context; both are computed once and reused. Shared subterms (such as `id P` repeated at every level) are then checked once. The caches live for a single call, whose universe parameters are fixed, and only successful results are stored.
- **No per-step cloning.** Constants are inferred in place instead of copying their name and universe arguments at every visited node.
- **Lazy δ-reduction.** Definitions are unfolded only when needed (see [Universes and conversion](#universes-and-conversion)). Checking the whole standard library (`import "std:all"`, about 1 000 declarations) went from about 90 s to about 3 s of CPU in a release build: the slowest declarations, the ring laws of the reals built as a quotient of Cauchy sequences, compared unfolded Cauchy arithmetic where they now compare constant names.

### Comparison with Lean 4

**Kernel only.** `examples/bench_vs_lean.rs` and `examples/bench_vs_lean.lean` build the same terms directly (no elaborator) and time kernel checking only: `Kernel::check` here, `addDecl` in Lean. Medians of three runs of five, release build, Lean 4.34.0-rc2, same machine:

| Nested levels | `id P (… p)` Lean | `id P (… p)` Kollyx | λ chain Lean | λ chain Kollyx |
| --- | --- | --- | --- | --- |
| 800 | ≈ 0.79 ms | ≈ 0.79 ms | ≈ 1.18 ms | ≈ 0.93 ms |
| 1 600 | ≈ 1.19 ms | ≈ 1.63 ms | ≈ 2.48 ms | ≈ 1.84 ms |
| 3 200 | ≈ 2.31 ms | ≈ 3.58 ms | ≈ 5.51 ms | ≈ 3.89 ms |
| 6 400 | ≈ 4.79 ms | ≈ 7.22 ms | ≈ 11.8 ms | ≈ 9.96 ms |

Lean is about 40% faster on nested applications of a definition, and this kernel about 20% faster on λ chains. Lazy δ-reduction costs nested applications a little (each application of `id` looks up its height), in exchange for the large gains on real developments described above. Lean also hash-conses terms, which this kernel does not.

**Whole files.** The same developments written in `.kxp` and `.lean`, timed as whole processes (`kollyx prove` and `lean`), medians of five, release build, same machine. Kollyx is shown with a warm [standard library cache](/docs/cli/commands/prove.md#cache) and with `--no-cache`:

| File | Kollyx | Kollyx `--no-cache` | Lean |
| --- | --- | --- | --- |
| Empty file (start-up) | 18 ms | 59 ms | 671 ms |
| Six facts about large numbers by `decide` and reflexivity (`123456789 * 987654321`, `2^64`, `≤`, `≠`, truncated subtraction), with `std:all` | 165 ms | 2 859 ms | 674 ms |
| An inductive type, addition by equations, and four lemmas by induction (`add_zero`, `zero_add`, `succ_add`, `add_comm`) | 22 ms | 63 ms | 684 ms |
| The same, 50 times | 289 ms | 327 ms | 1 563 ms |
| 1 000 definitions `dᵢ = dᵢ₋₁ + 1` and `d₁₀₀₀ = 1000` by computation | 137 ms | 134 ms | 2 062 ms |

Read these with care. Lean starts by loading its whole prelude (`Init`, tens of thousands of declarations), while Kollyx loads only the modules a file imports, which explains most of the start-up gap. Lean also does more per declaration: it compiles every `def` to executable code, generates equation lemmas, and records information for the editor. Without its cache, Kollyx spends about 3 s on `std:all`, four times what Lean needs. Beyond start-up, the per-file work was about 3× faster in Kollyx for the 50 induction developments, about 10× for the chain of definitions (which, with Lean's default `maxRecDepth`, fails with `maximum recursion depth has been reached`), and a few milliseconds in both for the arithmetic. These are small developments on each system's own standard library; they do not predict performance on libraries the size of Mathlib.

## Test Coverage

The tests cover identity, modus ponens, hypothetical syllogism, reduction through polymorphic definitions, and rejection of malformed terms, `Type : Type`, implicit cumulativity, and universe parameters out of scope (in `Const` arguments and in declarations).

The depth tests build five shapes of deep terms (nested applications, lambdas, products, `let` chains, and chains of definitions unfolded by δ). On a 1 MiB stack, terms 40 levels deep check under the default budget, terms 3 000 levels deep fail with `DepthExceeded` instead of overflowing (except chains of definitions, which unfold in a loop and check at any length), and a raised budget on a larger stack admits deeper terms. A scaling test checks that all five shapes at 3 000 levels stay fast, and another checks that a dependent result type (`f : Π x, B x` applied to `id P p`) still evaluates the deferred argument and rejects `B q`. A cache test reuses a closed subterm at top level and under a binder, checks that a failing subterm is reported every time, and that universe parameters are re-checked on every call.

Conversion tests cover η (one- and two-argument expansions, in both directions, and distinct functions staying distinct) and proof irrelevance (equal proofs of one proposition, inside a dependent family, under η for proofs of implications, while elements of a `Type` and proofs of different propositions stay distinct). Declaration tests cover opaque theorems (not unfolded by `normalize`, still equal to other proofs, rejected when the statement is not a proposition or the proof is wrong) and transitive axiom tracking through types, bodies, and other declarations.

Inductive tests check the type and computation of `Nat.rec`, proofs by induction, indexed vector families, and elimination from `Prop`. They check that functional hypotheses compute on tree branches and that negative and nested occurrences are rejected. Quotient tests check reduction on representatives and rollback when a primitive declaration fails.

Literal tests check that literals equal their unary form and nothing else, that `Nat` with swapped or extra constructors has no literals, and that recursors compute on literals. They register the seven operations as the standard library defines them, compare each with an unregistered copy on all pairs below 5, check large results (`2^100`, `10^6 · 10^6`), check that operations still unfold on variables and under η, and check that impostors (a definition that adds two per step, a projection, a constant `true`, an axiom, and `≤` over a `Bool` with swapped constructors) are rejected.

CI builds `klx-kernel` for `wasm32-unknown-unknown` on every push.

## Planned extensions

Nested and mutual inductives and structure η remain planned. Literals larger than 128 bits are not accelerated. Verified terms can use a new section of the existing `.vlypkg` container in a future release.
