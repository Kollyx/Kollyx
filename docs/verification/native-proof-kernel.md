# Native Proof Kernel

Phase 1 of `klx-kernel` checks explicitly typed proof terms through a Rust library. It is a workspace crate with no external dependencies and supports `no_std` + `alloc` and the `wasm32-unknown-unknown` target. Manuscript proof bindings continue to use the external provers supported by [`@formal`](formal-proofs.md).

## Core language

The kernel stores `Var`, `Sort`, `Pi`, `Lam`, `App`, `Let`, and `Const` in an arena. Each `TermId` belongs to the `Kernel` that allocated it. Variables use de Bruijn indices in syntax, so `Var(0)` refers to the innermost binder. Evaluation uses de Bruijn levels, and readback converts them to indices.

`Pi` represents dependent function types. Lambdas carry domain annotations, `Let` carries a type annotation, and `Const` supplies its universe arguments explicitly. The environment checks the type of each axiom and the type and body of each transparent definition before adding it. Axioms are assumptions. Definitions may refer to earlier declarations.

## Universes and conversion

| Rule | Meaning |
| --- | --- |
| `Prop = Sort(0)` | `Prop` classifies propositions. |
| `Type u = Sort(succ(u))` | `Type 0` is `Sort(1)`. |
| `Sort(u) : Sort(succ(u))` | A universe lives one level higher. |
| `Π (x : A), B : Sort(imax(u, v))` | If `A : Sort(u)` and `B : Sort(v)` under `x`, the product lives at level `imax(u, v)`. |

`imax(u, v)` is zero when `v` is zero and `max(u, v)` otherwise. A proposition can therefore quantify over any universe and remain in `Prop`, including when the codomain's level becomes zero after instantiation. Universe levels support parameters, successor, maximum, and `imax`. Equality compares the levels under every assignment of natural numbers to their parameters. Conversion has no cumulativity.

Normalization by evaluation (NbE) computes normal forms using β-reduction for function application, δ-reduction for transparent definitions, and ζ-reduction for `let` bindings. Conversion compares proofs structurally after reduction.

## Rust API

`infer` returns a normalized type, `check` compares a term against a well-formed type, `normalize` reads back a checked term's normal form, and `definitionally_equal` compares checked terms by their types and values. These methods take terms closed over local variables and the number of universe parameters in scope. Errors identify the offending term and report its local context.

The example checks `id : (A : Type 0) → A → A`. The final argument to `check` and `infer` is `0` because this example uses no universe parameters.

```rust
use klx_kernel::{Kernel, Level, Term};

let mut kernel = Kernel::new();
let type0 = kernel.alloc(Term::Sort(Level::Zero.succ()));
let innermost = kernel.alloc(Term::Var(0));
let outer = kernel.alloc(Term::Var(1));

let a_to_a = kernel.alloc(Term::Pi {
    domain: innermost,
    codomain: outer,
});
let signature = kernel.alloc(Term::Pi {
    domain: type0,
    codomain: a_to_a,
});

let body = kernel.alloc(Term::Lam {
    domain: innermost,
    body: innermost,
});
let id = kernel.alloc(Term::Lam { domain: type0, body });

kernel.check(id, signature, 0).unwrap();
let inferred = kernel.infer(id, 0).unwrap();
assert!(kernel.definitionally_equal(inferred, signature, 0).unwrap());
```

## Verification

Run the kernel tests and build for WebAssembly from the workspace root.

```sh
cargo test -p klx-kernel --locked
rustup target add wasm32-unknown-unknown
cargo build -p klx-kernel --target wasm32-unknown-unknown --locked
```

The tests cover identity, modus ponens, hypothetical syllogism, reduction through polymorphic definitions, and rejection of malformed terms, `Type : Type`, and implicit cumulativity.

## Planned extensions

Phase 2 introduces proof syntax and an elaborator that produces explicit kernel terms. Families of inductive types with generated recursors are planned for Phase 3. Integration with `@formal` is planned for Phase 4. Verified terms can then use a new section of the existing `.vlypkg` container.
