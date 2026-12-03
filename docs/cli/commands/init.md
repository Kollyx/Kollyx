# `kollyx init`

Creates a new project from a template: a `kollyx.klx` specification, shared macros, starter manuscript files, and a `.gitignore` that excludes the local `.kollyx/` folder (installed packages and caches) along with build outputs. If the folder already has a `.gitignore`, only the missing rules are appended. `kollyx new` is an alias.

## Usage

```bash
kollyx init [<template>] [<dir>] [--journal <preset>] [--title <text>] [--author <name>] [--force]
```

## Arguments

| Argument | Default | Meaning |
| --- | --- | --- |
| `<template>` | `paper` | The kind of project (see below). |
| `<dir>` | `.` | Where to create it. `--dir <dir>`, `-d <dir>`, and `-o <dir>` do the same. The directory is created if needed. |

## Templates

| Template | Aliases | Default journal | Creates |
| --- | --- | --- | --- |
| `paper` | `article`, `manuscript` | `ams` | A research article with `@formal`, `@verify`, and PDF and web-paper outputs. |
| `thesis` | `monograph`, `dissertation`, `tcc` | `abnt` | A multi-chapter thesis with an anthology, a symbol glossary, and an institutional layout. |
| `exam` | `assessment`, `quiz` | `abnt` | A deterministic multi-variant exam with a seed, a bubble sheet, and JSON/CSV answer keys. |
| `slides` | `talk`, `beamer`, `presentation` | `ams` | A 16:9 deck in PDF and interactive HTML, extracted from a manuscript. |

## Options

| Option | Effect |
| --- | --- |
| `-j`, `--journal <preset>` | Layout preset: `ams`, `arxiv`, `ieee`, `abnt`, `llncs`, or `institutional`. |
| `--title <text>` | Title written into the specification. |
| `--author <name>` | Author written into the specification. |
| `--force` | Overwrite an existing `kollyx.klx` in the target directory. Without it, an existing project is an error (`E0952`). |

An unknown template or preset is rejected with the list of valid names and the closest match.

## Output

```text
✓ Initialized Kollyx `paper` project (journal preset: `ams`) in `demo`
  • Template: Scientific research article with multi-prover @formal, @verify CAS, and PDF/HTML output
  • Generated 5 project file(s):
    ├─ kollyx.klx                   (1956 bytes) — declarative Kollyx project specification
    ├─ shared/macros.klx            ( 201 bytes) — shared LaTeX operator prelude
    ├─ src/01_intro.tex             ( 316 bytes) — introduction & definitions
    ├─ src/02_results.tex           ( 328 bytes) — main theorems & proofs
    └─ .gitignore                   ( 108 bytes) — Git ignore rules

Next steps:
  cd demo
  kollyx build --offline
  kollyx watch --serve
```

The generated project builds as is: `kollyx build --offline` succeeds immediately.

## Examples

```bash
kollyx init paper my-paper --journal ieee --title "Étale Descent" --author "Ada Lovelace"
kollyx init thesis thesis --journal abnt
kollyx init exam --dir calculus-final
kollyx init slides talk --force
```

## See also

[Quickstart](/docs/getting-started/quickstart.md) · [Project layout](/docs/getting-started/installation.md) · [`build`](/docs/cli/commands/build.md)
