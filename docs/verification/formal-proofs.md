# Formal Proofs (`@formal`)

The `@formal` block links manuscript theorems to declarations verified by proof assistants (**Lean 4**, **Coq/Rocq**, **Isabelle/HOL**):

```klx
@formal adic_lean {
    prover: "lean4";
    toolchain: "leanprover/lean4:v4.12.0";
    repo: "./formal";
    rev: "main";
    bindings: {
        "thm:affinoid_spectral": "Adic.affinoid_spectral",
    };
}
```

The Phase 1 native proof kernel is available through a separate Rust API. The `@formal` workflow uses the external provers listed above. See the [native proof kernel guide](native-proof-kernel.md).

## Real Execution in `kollyx check` and `olean_blake3`

When running `kollyx check`:

1. If a local prover workspace exists (`lakefile.lean`/`lakefile.toml` for Lean 4, or `_CoqProject`/`.v` for Coq/Rocq), Kollyx runs `lake build` or `coqc`.
2. If formal compilation fails, `kollyx check` aborts with an error (`E0340`/`E0341`).
3. On success, it computes the real **BLAKE3** digest of the compiled binaries (`.olean` or `.vo`), caches them in `.kollyx/formal_cache/`, and records the 64-character `olean_blake3` in `kollyx.lock`.

This makes the **Formalized X%** badge cryptographically auditable.
