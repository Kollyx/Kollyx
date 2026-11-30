# Complete Commands and Flags Reference

## Building and Manuscripts

- `kollyx build [--dark] [--offline] [--locked] [--anonymize] [--solutions] [--target <name>] [-D <name>=<value>]...` — Compile all targets and update `kollyx.lock`.
  `-D` / `--define` overrides a top-level `let` constant (type-checked; repeatable), and is also
  accepted by `check`, `lint`, `watch`, `bundle`, and the other commands that evaluate `kollyx.klx`.
  Set `SOURCE_DATE_EPOCH` to pin the `build.*` date variables. See
  [Constants and build variables](../language/syntax-and-types.md#constants-let).
- `kollyx pdf <file.tex> [--dark] [-o <output.pdf>]` — Compile a standalone `.tex` file to PDF.
- `kollyx init <paper|thesis|exam> [--journal <preset>] [--dir <dir>]` — Scaffold a new project.
- `kollyx watch [--serve] [--port 4000]` — Incremental rebuilds with SSE live-reload server.
- `kollyx bundle [--arxiv] [--anonymize]` — Package an arXiv/journal-compliant submission bundle.
- `kollyx capsule [--output <file>] [--key <slh-dsa.key>] [--dark]` — Build a signed Reproducibility Capsule.
- `kollyx doc [-o <dir|file.md>] [--no-test]` generates Markdown documentation (`docs/index.md`, `docs/api.md`, `docs/<file>.md`) from docstrings (`///`, `//!`, `/** */`) and runs fenced Kollyx doctests. Use `--no-test` to skip the doctests.

## Verification, Citations, and Quality

- `kollyx prove <file.kxp>` — Elaborate a proof file and re-check every declaration in the native kernel; lists each declaration and the axioms it uses. A `.kxp` path alone also runs it. See [Proof Language](../verification/proof-language.md).
- `kollyx check [--offline]` — Check syntax, CAS (`@verify`), `@formal` (`lake build` / `coqc` -> `olean_blake3` in `kollyx.lock`), and URLs.
- `kollyx syntax [file.tex]` — Fast compile-time LaTeX/DSL syntax check.
- `kollyx lint [--rules] [--explain <CODE>] [--fix] [--strict]` — Linter for DSL, typography, and proofs.
- `kollyx fmt [--check]` — Formatter for `.klx`, `.tex` tables, and `.bib` files.
- `kollyx cite <doi|arxiv|isbn> [--as <key>] [--bib <file.bib>] [--dry-run]` — Fetch live metadata and insert into `sources { ... }` with `!blake3` and `!bib`.
- `kollyx urls` — Probe URLs and providers in parallel.
- `kollyx graph [--format mermaid|dot|json]` — Emit theorem dependency DAG.
- `kollyx lock` — Refresh `kollyx.lock`.

## Vellyum (Packages, Papers, and Post-Quantum Security)

- `kollyx keygen [--dir <dir>]` — Generate `SLH-DSA-128s` and `ML-KEM-768` post-quantum keypairs.
- `kollyx publish [--registry <url|dir>] [--mirror <url|dir>] [--key <slh.key>] [--private] [--encrypt-for <ml-kem.pub>] [--hash blake3|sha256] [--dry-run]` — Publish a package or paper to Vellyum.
- `kollyx install [<pkg>[@semver]] [--registry <url|dir>] [--mirror <url|dir>] [--require-pqc] [--kem-key <ml-kem.key>] [--trust-store <toml>]` — Install dependencies into `.kollyx/packages/` and `.kollyx/cache/`.
- `kollyx search [<query>] [--registry <url|dir>] [--mirror <url|dir>]` — Search packages and papers on Vellyum.
- `kollyx yank <pkg>@<ver> --reason "<reason>" [--undo] [--registry <url|dir>]` — Retract a published version with an `SLH-DSA` signature.
- `kollyx trust <pkg> <pubkey.pub|hex> | --list | --remove <pkg>` — Manage the PQC Trust Store (`trusted_keys.toml`).
- `kollyx registry serve [--port 4100] [--registry <dir>]` — Start a local Vellyum HTTP registry server.
- `kollyx registry sync --from <url|dir> [--registry <dir>]` — Mirror an upstream registry locally.
