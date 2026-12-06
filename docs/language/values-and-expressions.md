# Values, Data Types, and Expressions

An expression computes a value used by a field, argument, condition, or another expression. Values
are evaluated while Kollyx constructs the build plan; they are not Rust or Lean values.

## Built-in value types

| Type | Syntax | Meaning and notes |
|---|---|---|
| `string` | `"Étale cohomology"` | UTF-8 text. `+` concatenates strings and can append simple scalar values. |
| `int` | `42`, `-10` | Signed 64-bit integer. Integer overflow is reported during evaluation. |
| `bool` | `true`, `false` | Boolean value used by conditions and flags. |
| `quantity` | `9.81`, `5 m/s` | Numeric magnitude with zero or more physical dimensions. See [Quantities and Units](quantities-and-units.md). |
| `tex` | fenced `` ```tex `` block | Raw TeX content. It can be stored or passed to a typed template. |
| `list` | `["pdf", "html"]` | Ordered sequence; elements can be strings, numbers, booleans, quantities, TeX values, lists, or maps. |
| `map` | `{ title: "Draft"; year: 2026; }` | Key/value collection with identifier or string keys. It is useful as data, but cannot be interpolated directly into text or TeX. |

Lists and maps can be nested. A list is not required to be homogeneous unless it is passed to a
typed `list<T>` parameter, where every element must satisfy `T`.

The parameter type `string` is also accepted as `str`; `list` without `<T>` means `list<any>`. These
are annotations for `fn`, `macro`, and `template` parameters, not declarations of new runtime types.
The complete accepted type list and validation behavior are in [Parameter Types](functions.md#parameter-types).

## TeX values

A fenced TeX block is a value rather than a separate target:

````klx
let introduction = ```tex
\section{Introduction}
This text is inserted as TeX.
```
;
````

TeX values are useful with templates and `\klxuse{...}` fragments. A parameter declared `tex` is
checked for balanced braces and matching `\begin{...}` / `\end{...}` environments. Plain strings
are escaped when inserted into a template; `tex` is inserted as trusted raw TeX.

## Names and references

- `name` references a function, macro, template, or constant.
- `@name` references a DSL variable. A `let name = ...` constant is also accessible as `@name`.
- `module.name` accesses an exported item from an imported module.
- `cli.anonymize`, `cli.solutions`, `cli.locked`, and `cli.target` expose selected command-line
  options; see [Control Flow](control-flow.md#cli-options).
- `build.year`, `build.date`, and related names expose reproducible build metadata; see
  [Variables and Interpolation](variables-and-interpolation.md#build-variables).

## Lists, maps, and ranges

```klx
let outputs = [pdf, web-paper];
let settings = { title: "Draft"; year: 2026; };

for n in 1..=3 {
    // n takes 1, then 2, then 3
}
```

`1..=3` is an inclusive range and `1..3` excludes the upper bound. Ranges are expression forms
primarily consumed by `for`; they are not a separate stored `Value` type. Values such as `pdf` and
`web-paper` in a list are identifiers used as build-option values; quote them when you intend
literal text.

## Operators and precedence

Operators are evaluated from tighter to looser binding as follows:

| Precedence | Operators | Behavior |
|---|---|---|
| 1 (tightest) | parentheses, function calls | Explicit grouping and calls such as `to(speed, "km/h")`. |
| 2 | `^` | Exponentiation; associates to the right. |
| 3 | unary `-` | Negates a number or quantity. |
| 4 | `*`, `/` | Multiplication and division. |
| 5 | `+`, `-` | Addition/subtraction; `+` also concatenates text. |
| 6 | `..`, `..=` | Exclusive or inclusive range. |
| 7 | `==`, `!=`, `<`, `>` | Comparison; quantities require compatible dimensions. |
| 8 | `&&` | Logical conjunction. |
| 9 (loosest) | `||` | Logical disjunction. |

Use parentheses when grouping would otherwise be unclear:

```klx
let a = 2 + 3 * 4;       // 14
let b = (2 + 3) * 4;     // 20
let c = 2 ^ 3 ^ 2;       // 512: 2^(3^2)
```

The equality/comparison operators and boolean operators return `bool`. Arithmetic is dimension
checked when one or both operands are quantities. Division of integers stays integral only when
the result is exact; otherwise it returns a decimal quantity/value.

## Expressions accepted by the parser

The language accepts literals (`string`, integer, boolean, quantity, TeX), names and member access,
function calls with positional or named arguments, lists, maps, ranges, parenthesized expressions,
and the operators above. A declaration or target field may impose extra requirements on the result;
for example, `outputs` expects a list of output names. See the documentation for the relevant
[target](../targets/index.md) or [parameter type](functions.md#parameter-types).

## Compound types (`struct` and `enum`)

Declare typed records and algebraic variants at top level (with optional `pub` visibility):

````klx
struct Author {
    name: string;
    orcid: string;
    affiliation: string = "";
}

enum Track {
    Research,
    Short(pages: int),
    Invited(speaker: Author),
}

template author_card(a: Author, track: Track) ```tex
\author{{{a.name}} ({{a.orcid}}) [{{track}}]}
```
````

Fields, defaults, and variant payloads are validated at compile time (even inside `if false { ... }`
branches) before any template expands. Access fields with `a.name` or `{{a.name}}`.

## Traits and Methods (`trait` and `impl`)

Attach inherent methods and associated functions directly to `struct` and `enum` types using `impl`, or define shared contracts with `trait` and `impl <Trait> for <Type>`:

```klx
trait Renderable {
    fn to_tex(self): tex;
    fn badge(self, prefix: string = "["): string {
        return "${prefix}verified]";
    }
}

impl Author {
    fn cite_label(self): string {
        return "${self.name} (${self.orcid})";
    }
    fn anonymous(): Author {
        return Author { name: "Anon", orcid: "0000-0000" };
    }
}

impl Renderable for Author {
    fn to_tex(self): tex {
        return "\\textbf{${self.name}}";
    }
}

@ada = Author { name: "Ada", orcid: "0000-0001" };
@anon = Author.anonymous();
@lbl = ada.cite_label();
@tex = ada.to_tex();
```

- **Instance methods** declare `self` as their first parameter and are called on a `struct`/`enum` value (`ada.cite_label()`).
- **Associated functions** omit `self` and are called on the type (`Author.anonymous()`).
- **Trait contracts** verify that every required method is implemented with matching arity (`E0238` / `E0239`), automatically inherit default trait methods when omitted, and validate optional `: ReturnType` annotations at return time (`E0230`).
