# Lexical Syntax, Comments, and Documentation

## Statements and blocks

Assignments, imports, returns, and key/value fields end with a semicolon. Declarations with a body
use braces; the closing brace ends the declaration, so it is not followed by a semicolon:

```klx
paper report {
    title: "A short report";
    outputs: [pdf];
}
```

Names begin with a letter or underscore and may contain letters, digits, underscores, and hyphens.
Strings use double quotes. TeX blocks use a fenced `tex` block; the syntax is described under
[Values and Expressions](values-and-expressions.md#tex-values).

## Comments

```klx
// A line comment
/* A block comment; /* nested comments are supported */ */
```

Comments are ignored during evaluation. A backslash in a string is handled by string escapes and
interpolation rules; it is not a comment marker.

## Docstrings

Docstrings attach documentation to the next declaration or describe the current module:

```klx
//! Metadata and targets for the project.

/// Builds the annual report.
paper report {
    title: "Annual report";
}
```

Use `///` or `/** ... */` for an item, and `//!` for a file. `kollyx doc` extracts them into the
generated documentation (`docs/index.md`, `docs/api.md`, and per-file pages).

## Doctests

Fenced `klx`, `kollyx`, or bare code blocks in docstrings are compiled and executed by `kollyx doc`
unless `--no-test` is passed:

````klx
/// Doubles an integer.
///
/// ```klx
/// # let seed = 4;
/// fn double(n: int) { return n * 2; }
/// assert_eq(double(seed), 8);
/// ```
fn double(n: int) { return n * 2; }
````

- `assert(condition[, message])` and `assert_eq(left, right[, message])` are available.
- Lines prefixed by `# ` are executed as setup but omitted from rendered documentation.
- Fence modifiers: `ignore` skips execution; `no_run` parses/compiles without evaluation;
  `should_fail` and `compile_fail` expect a failure.
- Other fence languages such as `tex`, `bash`, or `toml` are documentation only.
