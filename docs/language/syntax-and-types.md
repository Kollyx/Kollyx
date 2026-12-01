# Syntax, Comments, Variables, and Expressions

## Comments and Docstrings

- Line comment: `// comment`
- Block comment (supports nesting): `/* block /* nested */ */`
- Item docstring: `/// Documents the next item` or `/** Block */`
- Module docstring: `//! File-level documentation`

Docstrings are extracted by `kollyx doc` to generate Markdown documentation (`docs/index.md`, `docs/api.md`, and per-file `docs/<file>.md`).

### Doctests (`kollyx doc`)

Fenced code blocks inside any docstring (`//!`, `///`, `/** */`) marked with `klx`, `kollyx`, or a bare fence (`` ``` ``) are compiled and executed by `kollyx doc` (pass `--no-test` to skip):

```klx
/// Doubles `n`.
///
/// ```klx
/// # let seed = 4;
/// fn double(n) { return n * 2; }
/// assert_eq(double(seed), 8);
/// ```
fn double(n) { return n * 2; }
```

- **Assertions:** `assert(cond[, message])` and `assert_eq(left, right[, message])` are built-in.
- **Hidden setup lines:** lines starting with `# ` are compiled and executed in the doctest, and stripped from the rendered Markdown.
- **Modifiers** (comma-separated after the language tag, e.g. ```` ```klx,should_fail ````):
  - `ignore` — skip compilation and execution.
  - `no_run` — parse/compile only, without evaluating.
  - `should_fail` / `compile_fail` — pass only if parsing or evaluation fails.
- Other fence languages (such as `tex`, `bash`, `toml`) are treated as documentation-only and not executed.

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
- **Quantity**: `9.81`, `3e8`, `5 m/s`, `100 km/h` — decimal numbers and numbers with units (see
  [Quantities and Units](#quantities-and-units))
- **Boolean**: `true`, `false`
- **List**: `["a", "b", "c"]` or `[pdf, web-paper]`
- **Map**: `{ key: "value", count: 2 }`
- **Range**: `1..=5` (inclusive) or `1..5` (exclusive)
- **TeX block**: ```` ```tex \begin{lemma} ... \end{lemma} ``` ```` — raw TeX as a value. Bound to a
  variable (`@intro_note = ```tex ... ```;`) or produced by a `template`, it becomes a fragment you can
  place in any input with `\klxuse{intro_note}`.

Parameters of `fn`, `macro`, and `template` can be annotated with the static types `string`, `int`,
`bool`, `tex`, `label`, `cite`, `list<T>`, `map`, and `any` (optional with `T?` or `= default`); see
[Typed Parameters](/docs/language/functions-and-macros.md#typed-parameters).

## Quantities and Units

A number followed by a unit is a **quantity**: a magnitude with a physical dimension.

```klx
let distance = 100 km;
let time     = 2 h;
let g        = 9.81 m/s^2;
let c        = 3e8 m/s;
let R        = 8.314 J/(mol*K);
let speed    = distance / time;        // 13.8888888889 m/s
let force    = 2 kg * g;               // 19.62 N

paper report {
    title: "Probe at ${to(speed, "km/h")}";   // "Probe at 50 km/h"
}
```

- **Numbers:** integers (`42`), decimals (`9.81`) and scientific notation (`3e8`, `1.6e-19`). A
  number without a unit is dimensionless.
- **Units:** SI base units (`m`, `g`/`kg`, `s`, `A`, `K`, `mol`, `cd`), derived units (`N`, `J`, `W`,
  `Pa`, `Hz`, `C`, `V`, `Ω`/`Ohm`, `F`, `S`, `T`, `Wb`, `H`, `Bq`, `Gy`, `lm`, `lx`), accepted units
  (`eV`, `L`, `bar`, `t`, `min`, `h`, `d`, `atm`, `au`, `ly`, `Da`, `rad`, `sr`, `deg`), all SI prefixes
  (`km`, `ms`, `µm`/`um`, `kΩ`, `GeV`, …), exponents (`m^2`, `s^-1`, `m²`), products (`*`, `·`, `.`),
  quotients (`/`, which divides by the next factor only), and parentheses (`J/(mol*K)`).
- The unit is written right after the number and **ends at the first space**, so
  `10 km / 2 h` divides two quantities, while `10 km/h` is one.
- An unknown unit is an error with a suggestion (`E0251`: ``unknown unit `meters` (did you mean `m`?)``).

### Dimension-checked arithmetic

| Operation | Rule |
|-----------|------|
| `a + b`, `a - b` | same dimension (`E0250` otherwise); the result keeps `a`'s unit: `1 km + 500 m` → `1.5 km` |
| `a * b`, `a / b` | dimensions combine: `kg * m/s^2` → `N`; scaling by a plain number keeps the unit: `10 km / 4` → `2.5 km` |
| `a ^ n` | `n` must be dimensionless; integer for dimensional bases: `(2 m)^2` → `4 m^2` |
| `==`, `!=`, `<`, `>` | same dimension, compared in SI: `1 km > 500 m` is `true` |
| `-a` | keeps the unit: `-g` → `-9.81 m/s^2` |

`int / int` stays an integer when exact (`8 / 2` → `4`) and becomes a decimal otherwise (`7 / 2` →
`3.5`). A string `+` a quantity still concatenates (`"v = " + speed`).

### Built-in functions

| Function | Result |
|----------|--------|
| `to(q, "km/h")` | `q` expressed in another unit of the same dimension (`E0250` otherwise) |
| `value(q)` / `value(q, "km/h")` | the bare number in `q`'s unit (or in the given unit) |
| `unit(q)` | the unit as a string |
| `si(q)` | `siunitx` markup as `tex`: `\SI{50}{km/h}` |

A user `fn` with the same name takes precedence over a built-in. Interpolating a quantity into a
string gives `50 km/h`; interpolating it into a `template` gives `\SI{50}{km/h}`.

### Quantity parameters and overrides

Parameters can require a dimension (see [Typed Parameters](/docs/language/functions-and-macros.md#typed-parameters)):

```klx
macro race(name: string, v: quantity<m/s>, dist: quantity = 1 km) { ... }

race("sprint", 36 km/h);   // ok: km/h is a velocity
race("bad", 3 kg);         // E0220: expected `quantity<m/s>` [velocity (m·s^-1)], found `3 kg` [mass (kg)]
```

`kollyx build -D limit=120` keeps the declared unit of `let limit = 100 km/h;`, and
`-D "limit=30 m/s"` names another unit of the same dimension; a different dimension fails with `E0241`.

To check the dimensions of the **equations** in a manuscript, see `units` checks in
[Symbolic Verification](/docs/verification/symbolic-cas-and-lint.md#dimensional-analysis-of-equations).

## Operators

- Arithmetic / concatenation: `+`, `-`, `*`, `/`, `^` (power, right-associative), parentheses `( )`
- Precedence: `^` › unary `-` › `*` `/` › `+` `-` › ranges › comparisons › `&&` › `||`
- Comparison: `==`, `!=`, `<`, `>`
- Logical: `&&`, `||`
