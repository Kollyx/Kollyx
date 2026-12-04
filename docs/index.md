# Kollyx Language Documentation

Welcome to the official documentation for the **Kollyx** language (`.klx`) — a scientific and academic DSL for writing papers, books, exams, presentations, symbolic verification (`@verify`), formalization (`@formal`), and distributing packages/papers via the **Vellyum** registry.

## Sections

- [Getting Started](getting-started/index.md) — Installation, project layout, and basic workflow
- [`.klx` Language](language/index.md) — Syntax, variables, control flow, `fn`/`macro`, and citations
- [Compilation Targets](targets/index.md) — `paper`, `exam`, `slides`, `extract`, `anthology`, and `prelude`
- [Atlas (Docstring Documentation Generator)](atlas/index.md) — `atlas` block for generating Markdown, LaTeX, PDF, and `web-paper` docs from docstrings
- [Extras (Profiles & Stylesheets)](extras/index.md) — Composable `profile`/`use` layers and `.kxs` stylesheets for PDF and slides
- [Formal and Symbolic Verification](verification/index.md) — Native proofs (`.kxp`, `kollyx prove`) and their standard library, `@formal` (native kernel, Lean 4, Coq), `@verify` (CAS), linter, and formatter
- [Typed Proof Bridge (`.kxp` ↔ `.klx`)](proof-bridge/index.md) — Importing verified `.kxp` theorems as LaTeX fragments and executing `define` functions via NbE in `.klx`
- [Vellyum (Package & Paper Manager)](vellyum/index.md) — Publishing, SemVer, mirrors, `.vlypkg`, PQC (`SLH-DSA` / `ML-KEM-768`), and capsules
- [Security](security/index.md) — Execution sandboxing (`compute.run`), supply-chain flags (`--safe`, `--require-pqc`, `--no-tofu`), path/archive hardening, PQC, and credential safety
- [CLI Reference (`kollyx`)](cli/index.md) — All command-line subcommands and flags
