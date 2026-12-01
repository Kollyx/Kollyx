# `kollyx fmt`

Formats the project's sources canonically: `.klx` specifications, LaTeX tables and alignment environments, and `.bib` files. `kollyx format` is an alias.

## Usage

```bash
kollyx fmt [--check] [--file <kollyx.klx>]
kollyx fmt <file.tex | file.bib> [--check]
```

## Options

| Option | Effect |
| --- | --- |
| `--check` | Report the files that would change, without writing them. |
| `<file.tex>`, `<file.bib>` | Format only this file, without a project. |

## What it formats

| Kind | Changes |
| --- | --- |
| `.klx` | 4-space indentation, canonical spacing, and the entries of each `sources` block aligned in columns. |
| `.tex` | Aligns the `&` columns and the `\\` row ends of `align`, `aligned`, `tabular`, `tikzcd`, `cases`, and matrix environments. The rest of the text is left alone. |
| `.bib` | Sorts the entries by citation key and aligns their fields. |

In project mode, `fmt` scans the main `.klx` file and the modules it imports, every `.tex` manuscript and exam bank used by a target, and the `.bib` files of the project and its `generated/` directory.

## Output

```text
✓ kollyx fmt (--check) (5 file(s) scanned, 1 need formatting):
  • UNCHANGED    [klx] kollyx.klx                           (77 lines)
  • UNCHANGED    [klx] shared/macros.klx                    (5 lines)
  • UNCHANGED    [tex] src/01_intro.tex                     (7 lines)
  • UNCHANGED    [tex] src/02_results.tex                   (8 lines)
  ✗ WOULD FORMAT [bib] generated/refs.bib                   (11 lines)
```

Without `--check`, changed files are listed as `FORMATTED`. A single file prints one line, such as `✓ kollyx fmt: [tex] notes.tex (42 lines, formatted)`.

## Exit status

With `--check`, `1` when at least one file would change, so it can gate CI. Without `--check`, `0` unless an error occurs.

## Examples

```bash
kollyx fmt
kollyx fmt --check
kollyx fmt refs.bib
```

## See also

[`lint`](/docs/cli/commands/lint.md) · [`syntax`](/docs/cli/commands/syntax.md)
