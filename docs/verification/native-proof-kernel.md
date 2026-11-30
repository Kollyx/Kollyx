# Native Proof Kernel

Phase 1 of `klx-kernel` checks explicitly typed proof terms and supports WebAssembly. Manuscript proof bindings use the external provers supported by [`@formal`](formal-proofs.md).

## Identity in `.klx`

This sketch illustrates how a native proof could be written in `.klx`. Phase 2 will define the concrete syntax and provide the elaborator that turns it into a kernel term.

```klx
fn id(A: Type, x: A) -> A {
    return x;
}
```

Here `Type` denotes `Type 0`. The function returns `x` at its original type `A`. Its dependent signature corresponds to `(A : Type 0) → A → A` in the kernel.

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

## Checking Proof Terms

`infer` returns a normalized type, `check` compares a term against a well-formed type, `normalize` reads back a checked term's normal form, and `definitionally_equal` compares checked terms by their types and values. These methods take terms closed over local variables and the number of universe parameters in scope. Errors identify the offending term and report its local context.

## Depth limits

Checking, evaluation, readback, and conversion recurse on the structure of terms and values, and the stack cost of one level depends on the term's shape and on the build profile. The kernel therefore measures the stack it uses during each call and fails with `ErrorKind::DepthExceeded` instead of overflowing the stack — which, in a browser, would crash the page without an error message.

| Setting | Default | Meaning |
| --- | --- | --- |
| `Kernel::set_stack_budget(bytes)` | `DEFAULT_STACK_BUDGET` = 512 KiB | Stack one kernel call may use below its entry point: half of a 1 MiB stack, Rust's default on WebAssembly. |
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

### Comparison with Lean 4

`examples/bench_vs_lean.rs` and `examples/bench_vs_lean.lean` build the same terms directly (no elaborator) and time kernel checking only: `Kernel::check` here, `addDecl` in Lean. Medians in release, Lean 4.34.0-rc2, same machine:

| Nested levels | `id P (… p)` Lean | `id P (… p)` Kollyx | λ chain Lean | λ chain Kollyx |
| --- | --- | --- | --- | --- |
| 800 | ≈ 0.86 ms | ≈ 0.74 ms | ≈ 1.17 ms | ≈ 0.81 ms |
| 1 600 | ≈ 1.47 ms | ≈ 1.56 ms | ≈ 2.51 ms | ≈ 1.72 ms |
| 3 200 | ≈ 2.29 ms | ≈ 3.16 ms | ≈ 5.90 ms | ≈ 3.34 ms |
| 6 400 | ≈ 5.05 ms | ≈ 6.26 ms | ≈ 12.6 ms | ≈ 6.80 ms |

These are micro-benchmarks of a small fragment. Lean's kernel also handles inductive types, native `Nat` arithmetic, and hash-consed sharing of terms, which this kernel does not have yet, and in Lean most checking time is spent in the elaborator and tactics rather than the kernel. They show the kernels are in the same performance class, not which is faster on real developments.

## Test Coverage

The tests cover identity, modus ponens, hypothetical syllogism, reduction through polymorphic definitions, and rejection of malformed terms, `Type : Type`, implicit cumulativity, and universe parameters out of scope (in `Const` arguments and in declarations).

The depth tests build five shapes of deep terms (nested applications, lambdas, products, `let` chains, and chains of definitions unfolded by δ). On a 1 MiB stack, terms 40 levels deep check under the default budget, terms 3 000 levels deep fail with `DepthExceeded` instead of overflowing, and a raised budget on a larger stack admits deeper terms. A scaling test checks that all five shapes at 3 000 levels stay fast, and another checks that a dependent result type (`f : Π x, B x` applied to `id P p`) still evaluates the deferred argument and rejects `B q`. A cache test reuses a closed subterm at top level and under a binder, checks that a failing subterm is reported every time, and that universe parameters are re-checked on every call.

Conversion tests cover η (one- and two-argument expansions, in both directions, and distinct functions staying distinct) and proof irrelevance (equal proofs of one proposition, inside a dependent family, under η for proofs of implications, while elements of a `Type` and proofs of different propositions stay distinct). Declaration tests cover opaque theorems (not unfolded by `normalize`, still equal to other proofs, rejected when the statement is not a proposition or the proof is wrong) and transitive axiom tracking through types, bodies, and other declarations.

CI builds `klx-kernel` for `wasm32-unknown-unknown` on every push.

## Planned extensions

Phase 2 introduces proof syntax and an elaborator that produces explicit kernel terms. Families of inductive types with generated recursors are planned for Phase 3. Integration with `@formal` is planned for Phase 4. Verified terms can then use a new section of the existing `.vlypkg` container.
