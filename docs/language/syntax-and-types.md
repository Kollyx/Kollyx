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

## Operators

- Arithmetic / concatenation: `+`, `-`
- Comparison: `==`, `!=`, `<`, `>`
- Logical: `&&`, `||`
