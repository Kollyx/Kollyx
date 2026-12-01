# Reusable Language Features

Kollyx separates reusable behavior into four constructs. Each has a distinct purpose:

| Construct | Produces | Use it for |
|---|---|---|
| [`fn`](functions.md) | A value | Calculating titles, metadata, paths, and other expressions. |
| [`macro`](macros.md) | Build-plan declarations | Generating targets or other declarations from parameters. |
| [`template`](templates.md) | A typed TeX fragment | Reusing document structure such as a theorem, proof, and references. |
| [`import`](modules.md) | Names from another file/package | Splitting a project into reusable modules. |

Parameters can be positional or named and can declare a type, an optional marker, or a default
value. See [parameter types](functions.md#parameter-types) for the accepted types and validation
rules.
