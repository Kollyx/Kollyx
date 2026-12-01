# Formal Proofs (`@formal`)

An `@formal` block links manuscript theorem labels to proof declarations. It supports Kollyx, Lean 4, Coq/Rocq, and Isabelle/HOL.

## Native Kollyx proofs

```klx
@formal arithmetic {
    prover: "kollyx";
    repo: "./proofs/arith.kxp";
    bindings: {
        "thm:add-comm": "add_comm";
    };
}
```

Set `repo` to a local `.kxp` entry file. A binding can choose a different project-relative entry file using `{ decl: "add_comm"; file: "./proofs/arith.kxp"; }`. The label matches `\label{thm:add-comm}` in the manuscript. The declaration must be a checked `claim` in the entry file or one of its imports. The binding records the link between the label and that claim.

`kollyx check` and `kollyx build` check the proof and its imports with the native kernel. A claim with no axioms is `verified`. A claim that uses axioms is `axiom-dependent`, and the CLI and web-paper badge show their names. Invalid proofs, missing claims, and bindings to assumptions fail verification with `E0343`.

`kollyx.lock` records `proof_source_blake3` over the checked entry file and its transitive imports. `--locked` detects edits to any of those files. [Proof language guide](/docs/verification/proof-language.md)

## External provers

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

When running `kollyx check`:

1. If a local prover workspace exists (`lakefile.lean`/`lakefile.toml` for Lean 4, or `_CoqProject`/`.v` for Coq/Rocq), Kollyx runs `lake build` or `coqc`.
2. If formal compilation fails, `kollyx check` aborts with an error (`E0340`/`E0341`).
3. On success, it computes the real **BLAKE3** digest of the compiled binaries (`.olean` or `.vo`), caches them in `.kollyx/formal_cache/`, and records the 64-character `olean_blake3` in `kollyx.lock`.

This makes the **Formalized X%** badge cryptographically auditable.

## Article Verification Reports (`--formal-report`)

When compiling a `paper` target that contains `@formal` bindings or proof sets, `kollyx build` automatically emits `verification-report.md` and `verification-report.json` inside the paper's output directory (`out_dir`). You can also write a report explicitly from `kollyx check`, `kollyx build`, or `kollyx test`:

```bash
kollyx check --formal-report dist/verification-report.md
kollyx check --formal-report dist/verification-report.json
```

Each report links every manuscript theorem/claim (`\label{...}`) to:
- Its linked formal proof (`decl` and `source_file`)
- The verification **kernel** (`Kollyx`, `Lean 4`, `Coq`, `Isabelle`) and status (`verified`, `axiom-dependent`, `incomplete`)
- Transitive **axioms** per theorem and consolidated across the article
- **In-document theorem dependencies** (from `\ref` inside proof blocks)
- **Stdlib fingerprint** (`stdlib_version` + `blake3`), **package dependencies**, and **`@formal` proof sets** (`toolchain`, `repo`, `rev`)
