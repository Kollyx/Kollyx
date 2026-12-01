# `kollyx pdf`

Renders a single `.tex` file to PDF with Kollyx's built-in typesetter and math engine, without a project and without a TeX installation. `kollyx file.tex` is a shortcut.

## Usage

```bash
kollyx pdf <file.tex> [-o <output.pdf>] [--target <preset>] [--dark] [--anonymize]
```

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `<file.tex>` | | The file to render (or `--file`). |
| `-o`, `--output <path>` | `<file>.pdf` next to the input | Output path. Missing directories are created. |
| `-t`, `--target <preset>` | `ams` | Layout preset: `ams`, `arxiv`, `ieee`, `abnt`, `llncs`, or `institutional`. Any other name falls back to `ams`. |
| `--dark` | off | Dark theme. |
| `--anonymize` | off | Replace the authors for blind review. |

## Behavior

1. The file is syntax-checked first (unbalanced braces and environments, math errors). Any error aborts with its location, and no PDF is written.
2. The title comes from `\title{…}`, or the file name when there is none. The authors come from `\author{…}`, split on `\and`.
3. The PDF is written and its size and preset are printed.

There is no bibliography processing: use a project and [`build`](/docs/cli/commands/build.md) for documents with `sources`.

## Output

```text
✓ Rendered standalone LaTeX `src/01_intro.tex` -> `out/intro.pdf` (4432 bytes, preset=ams)
```

## Examples

```bash
kollyx pdf notes.tex
kollyx notes.tex -o build/notes.pdf --target ieee
kollyx pdf dist/ams/main_manuscript.tex --dark
```

## See also

[`syntax`](/docs/cli/commands/syntax.md) checks a `.tex` file without rendering · [`build`](/docs/cli/commands/build.md)
