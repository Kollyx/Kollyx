# `kollyx build`

Compiles every target of `kollyx.klx` (papers, slides, exams, extracts, anthologies) to its outputs, after all static checks pass, and refreshes `kollyx.lock`. This is the default command: `kollyx` alone runs it.

## Usage

```bash
kollyx build [--file <kollyx.klx>] [--target <name>] [-D <name>=<value>]...
             [--offline] [--locked] [--dark] [--anonymize] [--solutions]
```

## Options

| Option | Effect |
| --- | --- |
| `-f`, `--file <path>` | Build this specification instead of `kollyx.klx`. `kollyx other.klx` is a shortcut. |
| `-t`, `--target <name>` | Build only this target. A name that matches no target builds nothing (0 artifacts). |
| `-D`, `--define <name>=<value>` | Override a top-level `let` constant (repeatable). |
| `--offline` | Skip the URL and provider probes. |
| `--locked` | Fail if `kollyx.lock` is missing or out of date, and never rewrite it. Use it in CI. |
| `--dark` | Dark-theme PDFs and web papers for `paper` targets. |
| `--anonymize` | Double-blind build: the `if cli.anonymize` branches of the specification apply. |
| `--solutions` | Include solutions in `exam` variants. |

## What it does

1. **Parse and evaluate** `kollyx.klx`, its imports, constants, macros, and control flow.
2. **Lock check** — with `--locked`, compare the resolved sources and proofs with `kollyx.lock` and stop on any difference.
3. **Static checks** — syntax of the DSL, the LaTeX preludes and every manuscript file, labels, references, and notation. Errors stop here, before any network access.
4. **Symbolic and formal checks** — run every `@verify` CAS check and report the `@formal` coverage.
5. **URL probes** — unless `--offline`, probe every source URL, mirror, and provider in parallel.
6. **Write `kollyx.lock`** — unless `--locked`.
7. **Compile** every selected target and list the artifacts.

Any error in steps 2–5 aborts the build without writing artifacts.

## Output

```text
✓ [1/3] Compile-time syntax & schema verified (`kollyx.klx` + 2 prelude(s) + 2 manuscript file(s))
✓ [2/3] Symbolic CAS (@verify) & Multi-Prover Formalization (@formal):
  • Symbolic CAS: 2/2 compile-time verification(s) passed
    ├─ [✓ identity] symbolic_checks.gauss_sum -> `sum(k, k, 1, n) == n * (n + 1) / 2` verified across 10 grid point(s) (n in 1..=10)
  • Formalization Coverage: [████████████████████] 100% (2 verified, 0 axiom-dependent, 0 contains sorry/Admitted)
✓ Kollyx build succeeded (4 artifacts emitted, anonymize=false, solutions=false):
  • [glossary-tex      ] main_manuscript -> src/generated/glossary.tex
  • [latex             ] main_manuscript -> dist/main_manuscript/main_manuscript.tex
  • [pdf               ] main_manuscript -> dist/main_manuscript/main_manuscript.pdf
  • [web-paper         ] main_manuscript -> dist/main_manuscript/main_manuscript.html
```

Each target writes into `dist/<target>/`. The artifact kinds depend on the target and its `outputs`: `pdf`, `latex`, `web-paper`, `glossary-tex`, slide decks, exam variants and answer keys, and so on.

## Exit status

`0` when the build succeeds; `1` when any check fails, a URL is unreachable (unless `--offline`), or `--locked` finds an out-of-date lockfile.

## Examples

```bash
# Everyday build without network access
kollyx build --offline

# One target, with a different year
kollyx build --target ams -D year=2027

# Reproducible CI build
SOURCE_DATE_EPOCH=1767225600 kollyx build --locked

# Anonymous submission PDF with the dark theme
kollyx build --anonymize --dark
```

## See also

[`watch`](/docs/cli/commands/watch.md) rebuilds on every change · [`check`](/docs/cli/commands/check.md) runs the same checks without compiling · [`lock`](/docs/cli/commands/lock.md) · [Compilation targets](/docs/targets) · [Global options](/docs/cli/commands/global-options.md)
