# `kollyx test`

Run all verification suites for a Kollyx project in a single CI-friendly pass:

```bash
kollyx test
kollyx test --online --locked --strict
kollyx test --watch
kollyx test --format sarif
kollyx test --no-test
```

## Options

| Option | Effect |
| --- | --- |
| `--online` | Probe URLs in `sources`, `@formal` repositories, and manuscripts. |
| `--locked` | Require `kollyx.lock` to be up to date. |
| `--strict` | Fail if any linter warning is emitted. |
| `--no-test` | Skip docstring doctests. |
| `--watch` | Run incrementally in watch mode (lints changed files, `@verify`, and `@formal`). |
| `--format <fmt>` | Output format: `text` (default), `json`, or `sarif` (SARIF v2.1.0). |

## Suites executed

1. **`[static]`** — Syntax, schema, citations, `\eqref`, notation conflicts, optional `--online` URL probes, and (with `--strict`) linter warnings.
2. **`[doctests]`** — Compiles and executes fenced Kollyx code blocks inside `//!`, `///`, and `/** */` docstrings across the project (skipped with `--no-test`).
3. **`[cas]`** — Evaluates all `@verify` / `@check_eq` symbolic, OEIS, matrix, and dimensional checks.
4. **`[formal]`** — Verifies all `@formal` proof sets (`.kxp` native kernel, Lean 4, Coq/Rocq, Isabelle/HOL).

Exits with status `0` only if all active suites pass (`test result: ok.`), and `1` otherwise (`test result: FAILED.`).
