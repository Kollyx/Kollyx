# `kollyx check`

Runs every check of [`build`](/docs/cli/commands/build.md) without compiling: syntax, references, notation, the `@verify` CAS checks, the `@formal` proof provers, citations, and URL probes. Use it before committing or in CI.

## Usage

```bash
kollyx check [--offline] [--locked] [--target <name>] [-D <name>=<value>]... [--file <kollyx.klx>]
```

## Options

| Option | Effect |
| --- | --- |
| `--offline` | Skip the URL and provider probes. |
| `--locked` | Fail if `kollyx.lock` is missing or out of date. |
| `-t`, `--target <name>` | Check only this target. |
| `-D`, `--define <name>=<value>` | Override `let` constants. |
| `--anonymize`, `--solutions` | Check the double-blind or solution variant of the specification. |

## What it checks

1. **Syntax and schema** of `kollyx.klx`, the preludes, and every manuscript file.
2. **References and citations**: every `\cite` has a source, every `\ref` and `\eqref` has a label, and notation does not conflict.
3. **Symbolic CAS** (`@verify`): identities over a grid, and series against OEIS terms.
4. **Formal proofs** (`@formal`), per prover:

   | Prover | What `check` does |
   | --- | --- |
   | `kollyx` | Checks each binding with the [native kernel](/docs/verification/native-proof-kernel.md). |
   | `lean4` | In the directory with `lakefile.lean` or `lakefile.toml`, runs `lake build` and hashes the `.olean` files under `.lake/build`. Without `lake` on the `PATH`, it hashes pre-built `.olean` files if they exist. |
   | `coq` | In the directory with `_CoqProject` or `.v` files, runs `coqc` on each `.v` file and hashes the results. |
   | `isabelle` | Not run locally; reported as skipped. |

   A prover whose project or toolchain is missing is reported as `skipped`, with the reason. The artifact hashes are cached so that [`lock`](/docs/cli/commands/lock.md) and [`build`](/docs/cli/commands/build.md) can record them in `kollyx.lock` (`olean_blake3`).
5. **URL probes**, unless `--offline`: every source, mirror, and provider URL, in parallel and with retries.

`check` never writes artifacts or `kollyx.lock`.

## Output

```text
✓ [1/3] Compile-time syntax & schema verified (`kollyx.klx` + 2 prelude(s) + 2 manuscript file(s))
✓ [2/3] Symbolic CAS (@verify) & Multi-Prover Formalization (@formal):
  • Symbolic CAS: 2/2 compile-time verification(s) passed
  • Formalization Coverage: [████████████████████] 100% (2 verified, 0 axiom-dependent, 0 contains sorry/Admitted)
  • @formal `formal_proofs` [Lean 4]: skipped (no local `lakefile.lean` / `lakefile.toml` found)
✓ kollyx check completed: 2 theorems/equations indexed, 1 citations verified, 2 formal bindings linked (0 errors, 0 warnings)
```

## Exit status

`1` when any error is reported, including an unreachable URL when probing.

## Examples

```bash
kollyx check
kollyx check --offline
kollyx check --locked        # CI: the lockfile must be current
```

## See also

[`syntax`](/docs/cli/commands/syntax.md) is the fast subset · [`lint`](/docs/cli/commands/lint.md) · [`urls`](/docs/cli/commands/urls.md) · [Formal proofs](/docs/verification/formal-proofs.md) · [Symbolic CAS](/docs/verification/symbolic-cas-and-lint.md)
