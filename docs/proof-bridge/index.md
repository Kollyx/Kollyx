# Typed Proof Bridge (`.kxp` ↔ `.klx`)

The **Typed Proof Bridge** connects Kollyx's formal proof language (`.kxp`, checked by `klx-proof` and `klx-kernel`) directly with the document and computation DSL (`.klx`, evaluated by `klx-eval`).

Instead of treating formal proofs and manuscripts as disconnected files—where LaTeX theorem statements can silently drift from what was actually proved—importing a `.kxp` file into `.klx` verifies the proofs with the kernel and exposes every exported symbol in two typed ways:

1. **Single-source-of-truth LaTeX extraction**: Every checked theorem, axiom, definition, and inductive type is formatted directly from its kernel-elaborated type into a `Value::Tex` binding and a `FragmentIr` (`\klxuse{...}`), including axiom provenance.
2. **Kernel-verified function execution**: Every computable `.kxp` definition (`define`) can be called directly inside `.klx` expressions, string interpolations, templates, and `@verify` / `@check_eq` blocks, evaluated via Normalization by Evaluation (NbE).

## Architecture Overview

```mermaid
flowchart LR
    KXP[".kxp Source File"] -->|"check_file_with_session()"| PROOF["klx-proof + klx-kernel"]
    PROOF -->|"CheckedFile + Session"| BRIDGE["klx-eval::import_kxp_module()"]
    BRIDGE -->|"Value::Tex + FragmentIr"| TEX["Manuscripts & \\klxuse{name}"]
    BRIDGE -->|"KxpBridgeFn (define)"| EVAL["klx-eval Expressions & @check_eq"]
    EVAL -->|"BridgeValue (Nat/Bool/Expr)"| NBE["Session::eval_call() (NbE / whnf)"]
    NBE -->|"BridgeValue -> Value"| EVAL
```

## Quick Example

Given `proofs.kxp`:

```kxp
import "std:eq";

data Nat {
    zero: Nat;
    succ(n: Nat): Nat;
}

define add(m: Nat, n: Nat): Nat =>
    Nat.rec(m, fn(k, ih) => Nat.succ(ih), n);

claim add_zero(n: Nat): add(n, Nat.zero) = n =>
    Eq.refl(n);
```

You can import and use both the theorem statement and the verified `add` function inside `main.klx`:

```klx
import { add_zero, add } from "./proofs.kxp";

@thm_stmt = add_zero;
@total = add(2, 3);

@check_eq verified_sum {
    lhs: "${add(2, 3)}";
    rhs: "5";
}
```

## Deep-Dive Guides

- [Imports, Caching, and Lifecycle](imports-and-lifecycle.md) — Path resolution, kernel checking, import-once caching, visibility, and symbol binding modes (`as`, `{ ... }`)
- [LaTeX Extraction and Fragment Binding](tex-extraction.md) — How kernel-checked signatures become `Value::Tex`, `\klxuse{...}` fragments, and axiom annotations
- [Runtime Evaluation via NbE](runtime-evaluation.md) — How `define` functions execute via `BridgeValue` marshaling and `Session::eval_call`
- [Diagnostics, Soundness, and Limitations](diagnostics-and-limits.md) — Error codes (`E0201`, `E0220`–`E0222`, `E0270`–`E0271`), soundness guarantees, and current boundaries
