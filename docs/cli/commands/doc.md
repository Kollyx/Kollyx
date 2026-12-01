# `kollyx doc`

Generates Markdown documentation from the docstrings of the project's `.klx` files and runs the Kollyx code examples they contain as doctests. `kollyx docs` is an alias.

## Usage

```bash
kollyx doc [-o <dir | file.md>] [--no-test] [--file <kollyx.klx>]
```

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `-o`, `--output <dir>` | `docs/` next to `kollyx.klx` | Write a documentation site into this directory. |
| `-o`, `--output <file.md>` | | Write a single Markdown page with the items of the specification instead. |
| `--no-test` | off | Skip the doctests. |

## Docstrings

| Syntax | Documents |
| --- | --- |
| `/// text` | The item that follows (a constant, function, macro, target, or source). |
| `/** text */` | The item that follows, as a block. |
| `//! text` | The enclosing file or module. |

Docstrings are Markdown. A fenced code block inside a docstring is a doctest when it is tagged `klx` or `kollyx`, or has no language: Kollyx evaluates it, and it must succeed. Modifiers after the language change that:

| Fence | Doctest |
| --- | --- |
| ` ```klx ` | Must parse and evaluate without errors. `assert(cond)` and `assert_eq(left, right)` check results. |
| ` ```klx,ignore ` | Skipped: neither compiled nor run. |
| ` ```klx,no_run ` | Must parse and compile, but is not evaluated. |
| ` ```klx,should_fail ` or ` ```klx,compile_fail ` | Passes only if parsing or evaluation fails. |

Lines that start with `# ` inside a doctest are run but hidden from the generated page, for setup code. A block tagged with another language (` ```tex `) is not a doctest.

## What it does

1. Evaluates `kollyx.klx`.
2. Collects every `.klx` file under the project directory, skipping `.kollyx/`, `target/`, `.git/`, `node_modules/`, and `docs/`.
3. Writes `index.md`, `api.md`, and one page per source file (for example `kollyx.md` and `shared/macros.md`), or the single page given with `-o file.md`.
4. Runs the doctests, unless `--no-test`.

## Output

```text
✓ kollyx doc: generated 4 file(s) in docs (2 .klx source(s), 0/9 items documented)

running 2 doctest(s)
test kollyx.klx (line 3) - doctest #1 ... ok
test kollyx.klx (line 6) - doctest #2 ... ok
doctest result: ok. 2 passed; 0 failed; 0 ignored
```

The documented count shows how many items have a docstring.

## Exit status

`1` when a doctest fails.

## Examples

```bash
kollyx doc
kollyx doc -o site/reference
kollyx doc -o API.md --no-test
```

## See also

[Docstrings and doctests](/docs/language/syntax-and-types.md#doctests-kollyx-doc) · [Functions and macros](/docs/language/functions-and-macros.md) · [`fmt`](/docs/cli/commands/fmt.md)
