# `kollyx syntax`

A fast syntax and schema check. It never contacts the network, runs no provers, and writes nothing, so it is suited to editors and pre-commit hooks.

## Usage

```bash
kollyx syntax [--file <kollyx.klx>] [-D <name>=<value>]...
kollyx syntax <file.tex | file.md>
```

## Project mode

Without a `.tex` or `.md` argument, `syntax` evaluates `kollyx.klx` and checks:

- the DSL: statements, types of every field, target schemas;
- every LaTeX `prelude` block;
- every manuscript file of every target: braces, environments, math mode, and theorem blocks.

```text
✓ Compile-time syntax & schema check passed:
  • DSL specification: `kollyx.klx` (8 statement(s), 1 target(s) type-checked)
  • LaTeX preludes:    2 block(s) verified
  • Manuscript files:  2 file(s) verified (2 math/theorem block(s), 0 error(s))
```

## Single-file mode

With a `.tex` or `.md` file, only that file's LaTeX and math syntax is checked, without a project:

```text
✓ Compile-time LaTeX/Math syntax check passed for `src/01_intro.tex` (0 errors).
```

Errors point at the line and column, with the offending source underlined.

## Exit status

`1` when any syntax error is found.

## Examples

```bash
kollyx syntax
kollyx syntax src/02_results.tex
kollyx syntax --file examples/thesis.klx
```

## See also

[`check`](/docs/cli/commands/check.md) runs every check · [`lint`](/docs/cli/commands/lint.md) · [`fmt`](/docs/cli/commands/fmt.md)
