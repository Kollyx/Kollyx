# Syntax, Comments, Variables, and Expressions

## Comments and Docstrings

- Line comment: `// comment`
- Block comment (supports nesting): `/* block /* nested */ */`
- Item docstring: `/// Documents the next item` or `/** Block */`
- Module docstring: `//! File-level documentation`

Docstrings are extracted by `kollyx doc` to generate Markdown documentation.

## Variable Declarations (`@var`)

Variables at top-level or inside scopes use the `@` prefix:

```klx
@authors = ["C. Almeida", "E. Noether"];
@journals = ["ams", "arxiv"];
@base_seed = 1000;
```

## Value Types

- **String**: `"Adic Spaces"` (concatenation with `+`, including integers: `"Part " + 1`)
- **Integer**: `42`, `-10`
- **Boolean**: `true`, `false`
- **List**: `["a", "b", "c"]` or `[pdf, web-paper]`
- **Map**: `{ key: "value", count: 2 }`
- **Range**: `1..=5` (inclusive) or `1..5` (exclusive)
- **TeX block**: ```` ```tex \begin{lemma} ... \end{lemma} ``` ```` — raw TeX as a value. Bound to a
  variable (`@intro_note = ```tex ... ```;`) or produced by a `template`, it becomes a fragment you can
  place in any input with `\klxuse{intro_note}`.

Parameters of `fn`, `macro`, and `template` can be annotated with the static types `string`, `int`,
`bool`, `tex`, `label`, `cite`, `list<T>`, `map`, and `any` (optional with `T?` or `= default`); see
[Typed Parameters](functions-and-macros.md#typed-parameters).

## Operators

- Arithmetic / concatenation: `+`, `-`
- Comparison: `==`, `!=`, `<`, `>`
- Logical: `&&`, `||`
