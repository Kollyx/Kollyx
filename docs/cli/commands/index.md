# Command Reference

One page per `kollyx` command. Options shared by all commands, environment variables, and exit codes are in [Global Options](global-options.md).

```bash
kollyx <command> [arguments] [options]
```

Running `kollyx` with no command is the same as `kollyx build`. A path can also take the place of the command: `kollyx notes.kxp` runs [`prove`](prove.md), `kollyx paper.tex` runs [`pdf`](pdf.md), and `kollyx other.klx` builds that specification instead of `kollyx.klx`.

## Projects and manuscripts

| Command | Aliases | Purpose |
| --- | --- | --- |
| [`init`](init.md) | `new` | Create a project from a template. |
| [`build`](build.md) | | Compile every target and refresh `kollyx.lock`. |
| [`watch`](watch.md) | `serve` | Rebuild on every change, optionally with a live-reload server. |
| [`pdf`](pdf.md) | | Render a standalone `.tex` file to PDF. |
| [`bundle`](bundle.md) | | Package an arXiv or journal submission. |
| [`capsule`](capsule.md) | | Package a signed reproducibility capsule. |
| [`doc`](doc.md) | `docs` | Generate Markdown documentation and run doctests. |

## Verification and quality

| Command | Aliases | Purpose |
| --- | --- | --- |
| [`check`](check.md) | | Run every static check, the CAS, `@formal` provers, and URL probes. |
| [`test`](test.md) | | Run static checks, doctests, `@verify` CAS, and `@formal` proofs in one CI report. |
| [`unit-test`](unit-test.md) | `unit` | Run standalone unit tests across `.klx`, `.kxp`, and `.kxs` files. |
| [`syntax`](syntax.md) | | Fast syntax and schema check, without network or provers. |
| [`lint`](lint.md) | | Typography, mathematical rigor, and DSL linter with automatic fixes. |
| [`fmt`](fmt.md) | `format` | Format `.klx`, `.tex`, and `.bib` files. |
| [`prove`](prove.md) | | Check a `.kxp` proof file with the native kernel. |
| [`graph`](graph.md) | | Print the theorem dependency graph. |
| [`diff`](diff.md) | | Compare Atlas/API symbols, `@verify` checks, `.kxp` proofs, and PDF/HTML impact against a Git ref. |
| [`doctor`](doctor.md) | | Check project spec, native proof cache, and external tools on `PATH`. |
| [`lsp`](lsp.md) | | Run the built-in Language Server Protocol server over stdio (`.klx` and `.kxp`). |

## Sources and reproducibility

| Command | Aliases | Purpose |
| --- | --- | --- |
| [`cite`](cite.md) | | Fetch metadata for a DOI, arXiv ID, or ISBN and add it to `sources`. |
| [`urls`](urls.md) | `ping` | Probe every URL and provider of the project. |
| [`lock`](lock.md) | | Resolve sources and proofs and write `kollyx.lock`. |
| [`data lock`](/docs/language/data-compute.md#updating-data-hashes) | | Recompute and update `!blake3("...")` digests in `data` blocks. |

## Vellyum packages and security

| Command | Aliases | Purpose |
| --- | --- | --- |
| [`keygen`](keygen.md) | | Generate post-quantum signing and encryption keys. |
| [`login`, `logout`](login.md) | | Save or remove a registry token in the system credential store. |
| [`publish`](publish.md) | | Publish a package or paper to a registry. |
| [`install`](install.md) | `add` | Install packages from a registry, Git, or a `.vlypkg` file. |
| [`outdated`](outdated.md) | | List dependencies with newer versions, SemVer breaking changes, and yank/security status. |
| [`update`](update.md) | | Selectively update `vellyum.lock` within SemVer constraints. |
| [`audit`](audit.md) | | Audit `vellyum.lock` against `index.json` and `trusted_keys.toml` without reinstalling. |
| [`info`](info.md) | | Inspect a package's README, slices, formal/CAS coverage, dependencies, and signatures before installing. |
| [`search`](search.md) | | Search a registry. |
| [`yank`](yank.md) | | Retract a published version, or restore it. |
| [`trust`](trust.md) | | Manage the trust store of package signing keys. |
| [`registry`](registry.md) | | Serve a registry over HTTP, or mirror one locally. |

## Help

`kollyx help`, `kollyx --help`, and `kollyx -h` print the built-in summary of commands and options. An unknown command or flag is reported with the closest valid name:

```text
error[E0015]: unrecognized CLI flag `--tagret`
  ╰─▸ help: did you mean `--target`?
```

## Typical workflows

Write and build a paper:

```bash
kollyx init paper my-paper --journal ams
cd my-paper
kollyx check --offline
kollyx build
kollyx watch --serve
```

Prepare a submission:

```bash
kollyx lint --fix
kollyx lock
kollyx bundle --anonymize
kollyx capsule
```

Share a package:

```bash
kollyx keygen
kollyx login
kollyx publish --dry-run
kollyx publish
kollyx install core-math@^0.2
```
