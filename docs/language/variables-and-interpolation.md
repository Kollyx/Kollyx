# Variables, Constants, and Interpolation

## DSL variables (`@name`)

An `@` variable is mutable build-time state. A declaration uses `@name = expression;` and must end
in a semicolon. Assignments can introduce a variable or replace its current value:

```klx
@authors = ["C. Almeida", "E. Noether"];
@seed = 1000;
@seed = @seed + 1;
```

Variables hold any supported value: strings, integers, booleans, quantities, TeX, lists, or maps.
Their values are evaluated as the build plan is processed. Use `let` instead when a value should be
immutable.

## Constants (`let`)

`let` declares an immutable build constant. It is referenced by its bare name or by `@name`:

```klx
let year = 2026;
let edition = "2nd";
let authors = ["C. Almeida", "E. Noether"];

paper report {
    title: "Annual Report " + year;
    authors: authors;
}
```

Constants may contain any supported value, including a quantity or TeX block. Reassigning a
constant or declaring it twice in one scope is an error (`E0240`). `fn` and `macro` calls and each
`for` iteration create local scopes. A local `let` can shadow an outer one; the outer value is
restored when that scope ends. `if` blocks do not create a scope. Variables and constants share a
namespace.

`kollyx doc` lists constants under **Constants (`let`)**; unused constants trigger lint `L101`.

### Command-line overrides

Top-level constants in the main file can be overridden without editing it:

```sh
kollyx build -D year=2027 --define edition="3rd"
```

The override must match the declared value's type. Integers and booleans are parsed; strings and
TeX receive the supplied text. A quantity accepts a numeric value in its declared unit or an
explicit compatible unit (`let speed = 100 km/h;`, then `-D speed=120` or
`-D "speed=30 m/s"`). Lists and maps cannot be overridden. Invalid values produce `E0241`, an
unknown constant produces `E0242`, and imported constants use their module alias, for example
`-D shared.year=2027`.

## String interpolation (`${...}`)

Inside a string, `${expression}` evaluates an expression and inserts its textual form:

```klx
let year = 2026;
let edition = "2nd";

paper report {
    title: "Annual report ${year} (${edition} ed.)";
    out_file: "dist/report-${year}.pdf";
}
```

Interpolation accepts constants, variables, loop variables, `cli.*` and `build.*` values, function
calls, and arithmetic. It can be used in titles, file/directory names, metadata, and function,
macro, or template arguments. Lists become comma-separated text; maps cannot be interpolated (`E0244`).

Escape `${` as `\\${` to write it literally. A lone `\\$` is preserved, which allows TeX such as
`"Costs \\$5"`. Empty or malformed expressions (`"${}"`, `"${a b}"`) produce `E0110`; an unclosed
interpolation produces `E0006`.

## Build variables

These read-only values are available under `build.`:

| Name | Type | Meaning |
|---|---|---|
| `build.year` | `int` | UTC build year. |
| `build.month` | `int` | UTC month, 1–12. |
| `build.day` | `int` | UTC day of month. |
| `build.date` | `string` | UTC date formatted `YYYY-MM-DD`. |
| `build.timestamp` | `int` | Unix timestamp in seconds. |
| `build.target` | `string` | `--target` value, or an empty string. |
| `build.anonymize` | `bool` | Whether `--anonymize` was passed. |
| `build.solutions` | `bool` | Whether `--solutions` was passed. |
| `build.kollyx_version` | `string` | Version of the Kollyx compiler. |

The date values use UTC. Setting `SOURCE_DATE_EPOCH` makes them deterministic for reproducible
builds. Unknown names such as `build.yaer` produce `E0243` with a suggestion.
