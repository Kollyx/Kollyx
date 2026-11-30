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

## Constants (`let`)

`let` declares an immutable build constant, referenced by its bare name (or `@name`):

```klx
/// Edition year, used in titles and file names.
let year = 2026;
let edition = "2nd";
let authors = ["C. Almeida", "E. Noether"];

paper report {
    title: "Annual Report " + year;
    authors: authors;
}
```

- Assigning to a constant (`@year = 2027;`) or declaring it twice in the same scope is an error
  (`E0240`).
- `fn` / `macro` bodies and each `for` iteration open a new scope: a `let` there is local and may
  shadow an outer constant; it disappears when the call or iteration ends. `if` blocks do not open a
  scope.
- `let` constants and `@var` variables share one namespace, so `@year` also reads `let year`.
- Constants appear under **Constants (`let`)** in `kollyx doc`; unused ones trigger lint `L101`.

### Overriding constants from the CLI (`-D`)

Top-level constants of the main file are the project's build variables. Override them without
editing the file:

```bash
kollyx build -D year=2027 --define edition="3rd"
```

The override is converted to the type of the declared value: `int` and `bool` must parse
(`-D year=next` fails with `E0241`), strings and `tex` take the text as-is, and lists or maps cannot
be overridden. A `-D` that matches no top-level `let` is an error with a *did you mean* hint
(`E0242`). Constants of an imported module are addressed with the alias (`-D shared.year=2027`).

## String Interpolation (`${...}`)

Any string literal can embed expressions with `${...}`: constants, `@vars`, loop variables,
`cli.*` flags, `build.*` variables, function calls, and arithmetic.

```klx
anthology collected {
    title: "Collected Works ${year - 1}–${year} (${edition} ed.)";
    out_file: "dist/collected_${year}";
}

for v in 1..=4 {
    exam midterm {
        seed: 20261128 + v;
        out_file: "dist/exams/midterm_${year}_v${v}.pdf";
    }
}
```

It works everywhere an expression is accepted: titles, `out_file` / `out_dir` names, authors,
`package` metadata, template arguments, and so on. Lists are joined with `, `; interpolating a map is
an error (`E0244`). Malformed interpolations are syntax errors: `"${}"` and `"${a b}"` (`E0110`),
an unclosed `"${year"` (`E0006`).

To write a literal `${`, escape it as `\${`. A lone `\$` is left untouched for TeX
(`"Costs \$5"` stays `Costs \$5`).

## Build Variables (`build.*`)

| Variable               | Value                                                        |
|------------------------|--------------------------------------------------------------|
| `build.year`           | build year (`int`)                                           |
| `build.month`          | build month, 1–12 (`int`)                                    |
| `build.day`            | build day of month (`int`)                                   |
| `build.date`           | `YYYY-MM-DD` (`string`)                                      |
| `build.timestamp`      | Unix seconds (`int`)                                         |
| `build.target`         | value of `--target`, or `""`                                 |
| `build.anonymize`      | `--anonymize` flag (`bool`)                                  |
| `build.solutions`      | `--solutions` flag (`bool`)                                  |
| `build.kollyx_version` | version of the `kollyx` compiler (`string`)                  |

Dates are UTC. For reproducible builds, Kollyx honours
[`SOURCE_DATE_EPOCH`](https://reproducible-builds.org/specs/source-date-epoch/): when it is set,
every `build.*` date comes from it instead of the clock. An unknown name such as `build.yaer` is an
error with a suggestion (`E0243`).

```klx
paper report {
    title: "Report ${year} — draft of ${build.date}";
}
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
