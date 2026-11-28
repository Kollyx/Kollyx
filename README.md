<p align="center">
  <img src="https://i.imgur.com/1YORdPl.png" alt="kollyx logo" />
</p>

Declarative CLI and build system written in Rust for mathematicians and academic researchers.

## Features

1. **Declarative DSL (`.klx`)**
   - Variables (`@var`), loops (`for`), conditionals (`if/else`), `import`, and `prelude` (global LaTeX macros).
   - Native scientific providers: `arxiv:`, `doi:`, `isbn:`, `hal:`, `oeis:` with automatic `.bib` generation (`!bib`), retries (`!retry(n)`), mirrors (`||`), and FIPS 180-4 SHA-256 verification (`!sha256`).
   - Document pipelines: built-in LaTeX & scientific Markdown compilation to PDF, `extract` (statements without proofs), `anthology` (merge + auto-TOC + unified bibliography/glossary), symbol glossary extraction, and journal presets (`ams`, `arxiv`, `ieee`, `abnt`) + `--anonymize` flag.
   - Multi-target output: static PDF + interactive HTML (`web-paper` with hover popovers for `\ref`, `\eqref`, `\cite`, and `@formal` Lean 4 proof badges).
2. **Academic Workflows & Reproducibility**
   - Deterministic `kollyx.lock` file, retraction & version drift detection (`v1` -> `v3`) on ArXiv/DOIs, Lean 4 proof linking (`@formal`), and deterministic SplitMix64 exam/variant generator with `--solutions` toggle.
   - `kollyx check`: verifies citations vs `.bib`, unreferenced `\eqref`, notation conflicts, broken URLs, and Lean 4 bindings.
   - `kollyx graph`: builds and verifies the theorem dependency DAG from `\ref` inside `proof` blocks (`mermaid`, `dot`, `json`).

## Workspace Crates

- `crates/klx-syntax`: Zero-copy lexer, span diagnostics engine, AST, and recursive-descent/Pratt parser.
- `crates/klx-eval`: Module loader (`import`), expression/control-flow evaluator, and HIR (`BuildPlan`) lowering.
- `crates/klx-resolve`: Scientific provider resolver, SHA-256 verifier, `.bib` synthesizer, and `kollyx.lock` manager.
- `crates/klx-analyze`: Static analyzer (`kollyx check`), theorem dependency DAG builder (`kollyx graph`), and Lean 4 linker.
- `crates/klx-backend`: Multi-target compiler for `paper`, `extract`, `anthology`, and seeded `exam` targets (LaTeX, PDF, `web-paper` HTML).
- `crates/kollyx-cli`: `kollyx` CLI binary (`build`, `check`, `graph`, `lock`).

## Quick Start

```bash
cargo test
cargo run -- check
cargo run -- graph --format mermaid
cargo run -- build --anonymize --solutions
```
