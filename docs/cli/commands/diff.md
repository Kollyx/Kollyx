# `kollyx diff`

Compares the current Kollyx project against a Git commit, branch, or tag (`HEAD` by default) for scientific and API review.

## Usage

```bash
kollyx diff [<git-ref>] [<file.klx>] [--file <kollyx.klx>]
```

## What it compares

- **Atlas / API symbols**: lists added (`+`), removed (`-`), and docstring-updated (`~`) items extracted from the `.klx` specification (`fn`, `let`, `macro`, `atlas`, `paper`, etc.).
- **Symbolic CAS & dimensional checks (`@verify`)**: reports added, removed, and status-changed (`pass` ↔ `fail`) checks across `@verify` suites.
- **Formal proof files (`.kxp`)**: detects modified, added, deleted, and untracked `.kxp` files, checks them with the native kernel (`klx-proof`), and reports declaration count and verification status (`✓` / `✗`).
- **PDF / HTML target impact**: summarizes which compiled targets (`paper`, `atlas`, `slides`, `exam`, `anthology`, `extract`) and output formats are affected by changes in the workspace.

## Examples

```bash
kollyx diff
kollyx diff HEAD~1
kollyx diff v0.1.0 examples/atlas_demo/kollyx.klx
```

Sample output:

```text
Kollyx Diff against `HEAD~1` (`examples/atlas_demo/kollyx.klx`)
  • Atlas / API symbols: +5 added, -0 removed, ~0 docstring-updated
    + atlas function_name
    + const SCALE_FACTOR
    + fn scaled(x: int)
    + fn square(x: int)
    + macro note(body: tex)
  • @verify checks: +0 added, -0 removed, ~0 changed
  • Formal proofs (.kxp): 0 file(s) changed
  • PDF/HTML target impact (3 changed workspace file(s)): 0 target(s) affected
```

`kollyx diff` runs offline with compute execution disabled (`disable_compute: true`).
