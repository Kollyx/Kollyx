# `kollyx lint`

The academic linter: unused declarations and reproducibility problems in `kollyx.klx`, LaTeX typography, mathematical rigor, and proof structure in the manuscripts. Many rules fix themselves with `--fix`.

## Usage

```bash
kollyx lint [--fix] [--strict] [-A <code>]... [--file <kollyx.klx>]
kollyx lint --rules
kollyx lint --explain <code>
```

## Options

| Option | Effect |
| --- | --- |
| `--fix` | Apply every automatic fix to the manuscript files, then lint again and report what remains. |
| `--strict` | Treat warnings as errors for the exit status. `--deny-warnings` is an alias. |
| `-A`, `--allow <code>` | Disable a rule, such as `-A L101`. Repeatable; case-insensitive. |
| `--format <fmt>` | Output format: `text` (default), `json`, or `sarif` (SARIF v2.1.0 for GitHub Actions and editors). |
| `--rules` | Print the table of rules and exit. |
| `--explain <code>` | Print the documentation of one rule, with bad and good examples, and exit. |

`--rules` and `--explain` work with any command name (`kollyx --rules`) and do not need a project.

To silence a warning inline without `-A`:
- In `.klx`, place `@allow(CODE)` (or `@allow(CODE1, CODE2)`) directly above the target block (`sources`, `paper`, `template`, `@var = ...;`, etc.).
- In `.tex` or `.md`, place `% @allow(CODE)` or `<!-- @allow(CODE) -->` directly above the equation, environment, or paragraph, or `% @allow-file(CODE)` anywhere in the file.

## Rules

| Code | Name | Category | Level | Fix | Reports |
| --- | --- | --- | --- | --- | --- |
| `L101` | `unused-variable` | DSL | Warning | | An `@var` that is declared but never used. |
| `L102` | `unused-prelude` | DSL | Warning | | A `prelude` not included by any `paper` target. |
| `L103` | `unpinned-source` | Reproducibility | Warning | | A source without `!sha256(...)`, `!pin`, or an explicit version. |
| `L104` | `single-point-of-failure` | Resilience | Note | | A source with no `||` fallback and no `!retry(n)`. |
| `L105` | `duplicate-source-endpoint` | DSL | Warning | | Two citation keys pointing at the same URI. |
| `L106` | `unplaced-fragment` | DSL | Warning | | A TeX fragment never placed with `\klxuse{name}`. |
| `L201` | `archaic-display-math` | Typography | Warning | ✓ | `$$ … $$` instead of `\[ … \]`. |
| `L202` | `missing-nonbreaking-tie` | Typography | Warning | ✓ | A plain space before `\cite`, `\ref`, or `\eqref`. |
| `L203` | `bare-math-operator` | Math rigor | Warning | ✓ | `Spec`, `Hom`, `sin`, `log`… written as letters in math mode. |
| `L204` | `unscaled-tall-delimiters` | Math typography | Warning | ✓ | Plain `( … )` around `\frac`, `\sum`, `\int`, and other tall math. |
| `L205` | `straight-quotes-in-tex` | Typography | Warning | ✓ | `"…"` in LaTeX prose. |
| `L206` | `raw-ascii-ellipsis` | Typography | Warning | ✓ | `...` instead of `\dots`. |
| `L301` | `unlabeled-theorem` | Proof structure | Warning | | A theorem-like environment without `\label`. |
| `L302` | `unproven-claim` | Proof rigor | Warning | | A theorem, lemma, or corollary with neither a `proof` block nor an `@formal` binding. |
| `L303` | `label-prefix-mismatch` | Proof structure | Warning | | A label whose prefix (`thm:`, `lem:`, `def:`, …) does not match the environment. |
| `L304` | `unused-helper-lemma` | Proof DAG | Note | | A lemma no theorem or corollary refers to. |
| `L305` | `unformalized-theorem` | Formal verification | Note | | A theorem without a Lean 4 binding in a project that declares `@formal`. |

Run `kollyx lint --explain <code>` for the full explanation of each rule.

## Output

```text
  ╭─▸ kollyx.klx:3:1
    │
 3 │ @project_year = 2026;
    │ ^^^^^^^^^^^^^^^^^^^^^ unused `@var` declaration
    ╰─▸ help: reference `@project_year` in a target or remove this declaration

Lint Summary by Rule:
  • L101 (unused-variable           ): 1 occurrence(s)

✓ kollyx lint completed: 0 error(s), 1 warning(s), 0 note(s)
```

When fixes are available and `--fix` was not given, the last line adds `(N auto-fixable via `kollyx lint --fix`)`.

`lint` still runs when the project has syntax errors, so it can report everything at once.

## Exit status

`1` when there is at least one error, or at least one warning under `--strict`. Notes never fail.

## Examples

```bash
kollyx lint
kollyx lint --fix
kollyx lint --strict -A L104 -A L305
kollyx lint --explain L202
```

## See also

[Symbolic CAS, linter, and formatter](/docs/verification/symbolic-cas-and-lint.md) · [`fmt`](/docs/cli/commands/fmt.md) · [`check`](/docs/cli/commands/check.md)
