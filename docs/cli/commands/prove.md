# `kollyx prove`

Elaborates a `.kxp` proof file and its imports, re-checks every declaration with the native proof kernel, and lists the axioms each one depends on. `kollyx file.kxp` is a shortcut.

## Usage

```bash
kollyx prove <file.kxp>
kollyx prove --strict <file.kxp>
kollyx prove --no-cache <file.kxp>
kollyx <file.kxp>
```

| Option | Meaning |
| --- | --- |
| `--strict` | Fail with exit code `1` if any proof-time warning (`PW001`–`PW003`) is emitted. |
| `--no-cache` | Check the standard library modules from source instead of reusing a cached result. |
| `-A`, `--allow <code>` | Suppress a proof-time warning code (e.g. `-A PW001`). |
| `--format <fmt>` | Output format: `text` (default), `json`, or `sarif` (SARIF v2.1.0). |

### Proof-time warnings (`PW001`–`PW003`)

- `PW001`: a `claim` depends on `assume` axioms.
- `PW002`: a hypothesis in the `claim` signature or proof context (`take h;`) is never used.
- `PW003`: a `derive` step binds a hypothesis that is never used.

You can suppress proof-time warnings per declaration with `@allow(PW001)` (or `@allow(PW001, PW002)`) directly above a `claim` in `.kxp`, or globally on the CLI with `-A PW001`.

`prove` does not need a project or `kollyx.klx`, and works offline.

## What it does

1. Parses the file and every file it imports, in dependency order. Relative imports (`import "./lemmas.kxp";`) are resolved from the importing file; `std:` imports load the [standard library](/docs/verification/stdlib/index.md) embedded in the executable. A file reached twice is checked once, and an import cycle is an error that shows the chain.
2. Elaborates each declaration: implicit arguments, recursor motives, universe levels, and proof steps.
3. Sends the explicit term to the [native kernel](/docs/verification/native-proof-kernel.md), which checks it from scratch. The elaborator is not trusted; only the kernel decides.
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

The kinds are `data`, `define`, `claim`, `assume`, and `primitive`. Declarations from imported files are listed too, so the count includes the standard library modules that were loaded.

## Errors

An error does not stop the check: `prove` reports every error in the file and its imports, in source order, and then a summary line. Each error shows the file, line, and column, the source line with the error underlined, and, for a type mismatch, the expected and found types. An incomplete proof reports `unsolved goals` with the context and target of each goal that is left:

```text
notes.kxp:3:26: error: unknown identifier `Nat.one`
    3 | claim first: add(0, 0) = Nat.one { reflexive; }
      |                          ^^^^^^^

notes.kxp:5:30: error: expected an expression
    5 | claim broken(n: Nat): add(n, = n { reflexive; }
      |                              ^

notes.kxp:7:57: error: unsolved goals (1)

goal 1
  a : Nat
  b : Nat
  ⊢ given(x: Nat) -> add(a, x) = add(x, a) -> add(a, Nat.succ(x)) = add(Nat.succ(x), a)
    7 | claim incomplete(a: Nat, b: Nat): add(a, b) = add(b, a) {
      |                                                         ^

✗ kollyx prove: 3 error(s) in `notes.kxp`; 9 declaration(s) checked
```

Checking continues as Lean does:

- **Syntax errors.** The parser skips to the next line that starts with a declaration keyword (`data`, `structure`, `class`, `define`, `instance`, `claim`, `assume`, `primitive`) and resumes there.
- **Rejected declarations.** When a declaration fails but its statement elaborates, the statement is added as an assumption under the declaration's name, as Lean adds a proof by `sorry`. The declarations after it that use it are checked against that statement, so one broken proof does not cause a cascade of `unknown identifier` errors. Such declarations are never reported as accepted: the run still fails.
- **Data families** that fail are left out, and the declarations that mention them report their own errors.

An error in the imports (a missing file, a cycle, an unknown standard module) still stops the check, because nothing after it can be resolved.

## Cache

Standard library modules are the same in every run, so `prove` checks them once and keeps the result: the first run that imports a set of `std:` modules saves the checked environment, and later runs restore it instead of checking those modules again. With `import "std:all";`, a run drops from about 3 s to about 0.2 s in a release build. Your own files are always checked.

- **What is reused.** The `std:` modules checked before your first local module, in the order they are checked. A file that imports `std:arith` and one that imports `std:all` use different cache entries. The listed declarations, their axioms, and the result of every later check are the same as without the cache.
- **When it is rebuilt.** An entry is keyed by the sources of those modules and by the size and modification time of the `kollyx` executable, so a different version of the elaborator or the kernel never reuses another one's result. A damaged file fails its checksum and is rebuilt.
- **Where.** `.kollyx/cache/proofs` in your home directory, or `proofs` under `KOLLYX_CACHE_DIR`. Each entry is a file of about 1.5 MB for the whole library, and deleting the directory is always safe.
- **Trust.** Restoring an entry does not check the standard library again: it trusts that a previous run of the same executable checked it. To check everything from source, as CI should, pass `--no-cache` or set `KOLLYX_PROOF_CACHE=off`.

## Exit status

`0` when every declaration is accepted; `1` otherwise.

## Examples

```bash
kollyx prove crates/klx-proof/examples/arith.kxp
kollyx lemmas.kxp
```

To link a checked claim to a theorem in a manuscript, use an `@formal` block with `prover: "kollyx"`; [`check`](/docs/cli/commands/check.md) and [`build`](/docs/cli/commands/build.md) then run the kernel for you.

## See also

[Proof language](/docs/verification/proof-language.md) · [Standard library reference](/docs/verification/stdlib) · [Formal proofs](/docs/verification/formal-proofs.md)
