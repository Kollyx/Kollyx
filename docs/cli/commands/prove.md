# `kollyx prove`

Elaborates a `.kxp` proof file and its imports, re-checks every declaration with the native proof kernel, and lists the axioms each one depends on. `kollyx file.kxp` is a shortcut.

## Usage

```bash
kollyx prove <file.kxp>
kollyx <file.kxp>
```

`prove` does not need a project or `kollyx.klx`, and works offline.

## What it does

1. Parses the file and every file it imports, in dependency order. Relative imports (`import "./lemmas.kxp";`) are resolved from the importing file; `std:` imports load the [standard library](../../verification/stdlib.md) embedded in the executable. A file reached twice is checked once, and an import cycle is an error that shows the chain.
2. Elaborates each declaration: implicit arguments, recursor motives, universe levels, and proof steps.
3. Sends the explicit term to the [native kernel](../../verification/native-proof-kernel.md), which checks it from scratch. The elaborator is not trusted; only the kernel decides.
4. Prints one line per declaration with its kind and its axioms.

## Output

```text
  ✓ data      Nat                      (no axioms)
  ✓ define    add                      (no axioms)
  ✓ claim     add_comm                 (no axioms)
  ✓ assume    Classical.em             (axioms: Classical.em)
  ✓ claim     dne                      (axioms: Classical.em)
✓ kollyx prove: 5 declaration(s) in `notes.kxp` checked by the native kernel
```

The kinds are `data`, `define`, `claim`, and `assume`. Declarations from imported files are listed too, so the count includes the standard library modules that were loaded.

## Errors

The first error stops the check. It shows the file, line, and column, the source, and, for a type mismatch, the expected and found types. An incomplete proof reports `unsolved goals` with the context and target of each goal:

```text
notes.kxp:4:17: error: unknown identifier `missing`
    4 | claim t: Nat => missing;
      |                 ^^^^^^^
```

## Exit status

`0` when every declaration is accepted; `1` otherwise.

## Examples

```bash
kollyx prove crates/klx-proof/examples/arith.kxp
kollyx lemmas.kxp
```

To link a checked claim to a theorem in a manuscript, use an `@formal` block with `prover: "kollyx"`; [`check`](check.md) and [`build`](build.md) then run the kernel for you.

## See also

[Proof language](../../verification/proof-language.md) · [Standard library reference](../../verification/stdlib/index.md) · [Formal proofs](../../verification/formal-proofs.md)
