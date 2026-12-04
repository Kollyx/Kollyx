# `.klx` Language

- [Main documentation index](../index.md)

The `.klx` language describes Kollyx build inputs: project metadata, reusable logic, and document
targets. The pages below are grouped by language concept. Start with [Syntax and Types Overview](syntax-and-types.md)
for a compact example and a map of the reference.

## Language reference

| Page                                                         | Topic                                                                      |
| ------------------------------------------------------------ | -------------------------------------------------------------------------- |
| [Syntax](syntax.md)                                           | Lexing, blocks, comments, docstrings, doctests                             |
| [Values and Expressions](values-and-expressions.md)           | Literal values, data types, expressions, operators                         |
| [Variables and Interpolation](variables-and-interpolation.md) | Mutable variables, immutable constants, interpolation, `build.*`, `-D` |
| [Quantities and Units](quantities-and-units.md)               | Units, quantities, conversions, dimensional arithmetic                     |
| [Control Flow](control-flow.md)                               | `if` / `else`, `for`, CLI flags                                      |
| [Functions](functions.md)                                     | Value-returning `fn` and its parameter types                             |
| [Macros](macros.md)                                           | Build-plan-generating `macro`                                            |
| [Reusable Features](functions-and-macros.md)                  | Comparison of `fn`, `macro`, `template`, and `import`                    |
| [Templates](templates.md)                                     | Typed TeX templates, placeholders, fragments                               |
| [Modules](modules.md)                                         | Local and package imports, exports                                         |
| [Sources and Citations](sources-and-citations.md)             | Source declarations, providers, pins, citations                            |

## Related references

- [Build targets](../targets/index.md)
- [CLI commands](../cli/index.md)
- [Formal and symbolic verification](../verification/index.md)
