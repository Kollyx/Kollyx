# Modules and Imports (`import`)

An imported `.klx` file is a module. Imports let projects group constants, functions, macros,
templates, and preludes into reusable files. Relative paths are resolved from the importing file.

```klx
import "shared/macros.klx" as shared;

@thm = shared.theorem_block(...);
```

To bring specific exported symbols directly into scope without an alias prefix, use a **selective import** (with optional per-item `as` renaming):

```klx
import { theorem_block, pi as circle_pi } from "core-math";

@thm = theorem_block(...);
```

Unexported (`non-pub`) symbols or missing names in a selective import fail at compile time (`E0270` / `E0271`).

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
the main file, and are **evaluated once per canonical path** (import-once caching) so diamond graphs
(`A -> B, C` and `B, C -> D`) never duplicate targets or re-declare constants. Cyclic imports are
detected and reported (`E0202`).

## Package imports

Installed Vellyum packages can also supply modules:

```klx
import "pkg:comm-alg@0.2.0" as ca;
```

The package must be declared as a project dependency and installed in `.kollyx/packages/`. Package
imports use the same alias-based access model as local files. See the [Vellyum package guide](../vellyum/index.md) for dependency setup and versioning.

## Typed proof imports (`.kxp` bridge)

You can also import verified declarations directly from a `.kxp` proof file into `.klx` (with an alias or selective import):

```klx
import { add_zero, add } from "./proofs.kxp";

@stmt = add_zero;          // formatted LaTeX theorem fragment (\klxuse{add_zero})
@total = add(2, 3);        // evaluates the kernel-verified definition (`5`)

@check_eq sum_check {
    lhs: "${add(2, 3)}";
    rhs: "5";
}
```

When a `.kxp` module is imported, Kollyx checks it with the proof kernel and binds every exported declaration:

- **Theorems, axioms, and definitions** are bound as formatted LaTeX fragments (`Value::Tex` and `\klxuse{...}` targets) directly from the kernel-elaborated statement so manuscript text cannot diverge from the proof.
- **Computable definitions (`define`)** can be called directly in `.klx` expressions, templates, and `verify` blocks via kernel normalization (`Nat`, `Bool`, and symbolic expressions).

See the [Typed Proof Bridge guide](../proof-bridge/index.md) for the full lifecycle, LaTeX extraction rules, NbE marshaling, and diagnostics.

## Module documentation

Use `//!` at the start of a file for a module docstring and `///` before an exported declaration for
its item documentation. `kollyx doc` includes these descriptions in generated API documentation.
