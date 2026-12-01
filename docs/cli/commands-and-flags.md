# Complete Commands and Flags Reference

One line per command. Each command has a full page in the [Command Reference](/docs/cli/commands), with every option, what it does step by step, sample output, and exit status. Options shared by all commands, environment variables, and exit codes are in [Global Options](/docs/cli/commands/global-options.md).

`kollyx` with no command runs `build`. `kollyx file.kxp` runs `prove`, `kollyx file.tex` runs `pdf`, and `kollyx other.klx` builds that file.

## Building and Manuscripts

- [`kollyx build`](/docs/cli/commands/build.md) `[--offline] [--locked] [--target <name>] [-D <name>=<value>]... [--dark] [--anonymize] [--solutions]` — Check everything, compile all targets, and update `kollyx.lock`. `-D` overrides a top-level `let` constant (type-checked, repeatable) and is accepted by every command that evaluates `kollyx.klx`. Set `SOURCE_DATE_EPOCH` to pin the `build.*` date variables. See [Constants and build variables](/docs/language/variables-and-interpolation.md#constants-let).
- [`kollyx init`](/docs/cli/commands/init.md) `[paper|thesis|exam|slides] [<dir>] [--journal <preset>] [--title <text>] [--author <name>] [--force]` — Scaffold a new project. Alias: `new`.
- [`kollyx watch`](/docs/cli/commands/watch.md) `[--serve] [--port 4000] [--once] [--target <name>]` — Rebuild on every change, with an optional live-reload server. Alias: `serve` (implies `--serve`).
- [`kollyx pdf`](/docs/cli/commands/pdf.md) `<file.tex> [-o <output.pdf>] [--target <preset>] [--dark] [--anonymize]` — Render a standalone `.tex` file to PDF.
- [`kollyx bundle`](/docs/cli/commands/bundle.md) `[--anonymize] [--target <name>] [-o <archive>]` — Package an arXiv/journal submission (`ms.tex`, `ms.bbl`, `00README.XXX`, ancillary certificate).
- [`kollyx capsule`](/docs/cli/commands/capsule.md) `[-o <archive>] [--key <slh-dsa.key>] [--target <name>] [--dark]` — Build a signed reproducibility capsule.
- [`kollyx doc`](/docs/cli/commands/doc.md) `[-o <dir|file.md>] [--no-test]` — Generate Markdown documentation from docstrings (`///`, `//!`, `/** */`) and run the doctests. Alias: `docs`.

## Verification, Citations, and Quality

- [`kollyx check`](/docs/cli/commands/check.md) `[--offline] [--locked]` — Syntax, references, `@verify` CAS checks, `@formal` provers (native kernel, `lake build`, `coqc`), and URL probes.
- [`kollyx test`](/docs/cli/commands/test.md) `[--online] [--locked] [--strict] [--no-test]` — Run static checks, doctests, `@verify` CAS, and `@formal` proofs in one unified CI report.
- [`kollyx syntax`](/docs/cli/commands/syntax.md) `[<file.tex|file.md>]` — Fast syntax and schema check, offline, for the project or one file.
- [`kollyx lint`](/docs/cli/commands/lint.md) `[--fix] [--strict] [-A <code>]... | --rules | --explain <code>` — 17 rules for the DSL, typography, mathematical rigor, and proof structure.
- [`kollyx fmt`](/docs/cli/commands/fmt.md) `[--check] [<file.tex|file.bib>]` — Format `.klx`, aligned `.tex` environments, and `.bib` files. Alias: `format`.
- [`kollyx prove`](/docs/cli/commands/prove.md) `<file.kxp>` — Elaborate a proof file and re-check every declaration with the native kernel, listing the axioms each one uses. See [Proof Language](/docs/verification/proof-language.md).
- [`kollyx graph`](/docs/cli/commands/graph.md) `[--format mermaid|dot|json]` — Print the theorem dependency graph.
- [`kollyx cite`](/docs/cli/commands/cite.md) `<doi|arxiv|isbn> [--as <key>] [--bib <file.bib>] [--dry-run]` — Fetch metadata and add a pinned entry to `sources`.
- [`kollyx urls`](/docs/cli/commands/urls.md) — Probe every source, mirror, `@formal` repository, and manuscript URL in parallel. Alias: `ping`.
- [`kollyx lock`](/docs/cli/commands/lock.md) `[--offline]` — Resolve sources and proofs and write `kollyx.lock`.

## Vellyum (Packages, Papers, and Post-Quantum Security)

- [`kollyx keygen`](/docs/cli/commands/keygen.md) `[--dir <dir>]` — Generate `SLH-DSA-128s` and `ML-KEM-768` post-quantum keypairs.
- [`kollyx login`](/docs/cli/commands/login.md) `[--registry <url>] [--token <token>]` — Save a registry token in the system credential store (Windows Credential Manager, macOS Keychain, Linux Secret Service), so `publish` and `yank` need no `--token`.
- [`kollyx logout`](/docs/cli/commands/login.md) `[--registry <url>]` — Remove the saved token.
- [`kollyx publish`](/docs/cli/commands/publish.md) `[--registry <url|dir>] [--mirror <url|dir>]... [--kind package|paper] [--key <slh.key>] [--private] [--encrypt-for <ml-kem.pub>]... [--hash blake3|sha256] [--token <token>] [--dry-run]` — Publish a package or paper as a signed `.vlypkg`.
- [`kollyx install`](/docs/cli/commands/install.md) `[<pkg>[@semver]] | --git <url> [--rev <ref>] | --external <url|path>` `[--registry <url|dir>] [--mirror <url|dir>]... [--no-save] [--require-pqc] [--kem-key <ml-kem.key>] [--trust-store <toml>] [--locked]` — Install into `.kollyx/packages/` and record in `vellyum.toml`. Alias: `add`.
- [`kollyx search`](/docs/cli/commands/search.md) `[<query>] [--registry <url|dir>] [--mirror <url|dir>]...` — Search packages and papers.
- [`kollyx yank`](/docs/cli/commands/yank.md) `<pkg>@<ver> [--reason "<reason>"] [--undo] [--registry <url|dir>] [--key <slh.key>] [--token <token>]` — Retract a version with an `SLH-DSA` signature, or restore it.
- [`kollyx trust`](/docs/cli/commands/trust.md) `[--list] | <pkg> <pubkey.pub|hex> | <pkg> --remove` `[--trust-store <toml>]` — Manage the trust store (`trusted_keys.toml`).
- [`kollyx registry serve`](/docs/cli/commands/registry.md) `[--port 4100] [--registry <dir>] [--once]` — Serve a local Vellyum registry over HTTP.
- [`kollyx registry sync`](/docs/cli/commands/registry.md#registry-sync) `[--from <url|dir>] [--registry <dir>]` — Mirror a registry locally.

## Help

- `kollyx help`, `kollyx --help`, `kollyx -h` — Print the built-in summary.
