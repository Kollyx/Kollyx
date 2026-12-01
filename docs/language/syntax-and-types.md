# Syntax and Types Overview

This page is a map of the `.klx` language reference. The language is a build DSL: declarations
describe documents and build targets, while expressions provide values for their fields.

## Choose a topic

- [Lexical syntax, comments, docstrings, and doctests](syntax.md)
- [Values, data types, expressions, and operators](values-and-expressions.md)
- [Variables, constants, interpolation, and build variables](variables-and-interpolation.md)
- [Quantities, units, and dimensional arithmetic](quantities-and-units.md)
- [Control flow: `if`, `else`, and `for`](control-flow.md)
- [Functions](functions.md)
- [Macros](macros.md)
- [Typed TeX templates and fragments](templates.md)
- [Imports and modules](modules.md)
- [Compound types (`struct` and `enum`)](values-and-expressions.md#compound-types-struct-and-enum)
- [Scientific sources and citations](sources-and-citations.md)

## A minimal example

```klx
let year = 2026;
@authors = ["C. Almeida", "E. Noether"];

paper report {
    title: "Annual Report ${year}";
    authors: @authors;
    outputs: [pdf];
}
```

`let` introduces an immutable build constant; `@authors` is a mutable DSL variable. `paper` declares
a target, and its fields take expressions whose values are checked by the compiler. Strings support
`${...}` interpolation. See [Values and Expressions](values-and-expressions.md) for every value
category and [Variables and Interpolation](variables-and-interpolation.md) for scoping and overrides.
