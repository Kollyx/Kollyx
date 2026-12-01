# Modules and Imports (`import`)

An imported `.klx` file is a module. Imports let projects group constants, functions, macros,
templates, and preludes into reusable files. Relative paths are resolved from the importing file.

```klx
import "shared/macros.klx" as shared;

@thm = shared.theorem_block(...);
```

The alias qualifies exported names. Imported private items are unavailable to the importer; mark an
item `pub` when it should be part of the module interface:

```klx
pub let edition = "2nd";

pub fn make_title(topic: string) {
    return "${edition}: ${topic}";
}
```

Local imports may omit an alias when the module's names are intended to be used directly, subject
to name conflicts. Imported modules undergo the same parsing, validation, and evaluation checks as
the main file. Cyclic imports are detected and reported.

## Package imports

Installed Vellyum packages can also supply modules:

```klx
import "pkg:comm-alg@0.2.0" as ca;
```

The package must be declared as a project dependency and installed in `.kollyx/packages/`. Package
imports use the same alias-based access model as local files. See the [Vellyum package guide](../vellyum/index.md) for dependency setup and versioning.

## Module documentation

Use `//!` at the start of a file for a module docstring and `///` before an exported declaration for
its item documentation. `kollyx doc` includes these descriptions in generated API documentation.
