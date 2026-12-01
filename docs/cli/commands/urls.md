# `kollyx urls`

Probes every URL the project depends on, in parallel, and prints a status table: each source and its `||` fallbacks, the repository of each `@formal` block, and the URLs written in the manuscripts. `kollyx ping` is an alias.

## Usage

```bash
kollyx urls [--target <name>] [--file <kollyx.klx>]
```

## What it does

1. Evaluates the project and runs the static checks; errors stop before any request.
2. Collects the endpoints:

   | Origin | Endpoint |
   | --- | --- |
   | `sources:<key> (primary)` | The first entry of a source: a provider reference (`arxiv:`, `doi:`, `isbn:`, `hal:`, `oeis:`) resolved to its canonical URL, or a plain URL. |
   | `sources:<key> (mirror #n)` | Each `||` fallback of that source. |
   | `@formal:<name> (repo)` | The `repo` of an `@formal` block. |
   | `manuscript \url` | Each URL found in the manuscript files. |

   Provider references are requested at their canonical URL: `arxiv:` → `https://arxiv.org/pdf/<id>.pdf`, `doi:` → `https://doi.org/<doi>`, `isbn:` → `https://openlibrary.org/isbn/<isbn>`, `hal:` → `https://hal.science/<id>/document`, `oeis:` → `https://oeis.org/<id>`.

3. Sends the requests in parallel with `curl`, which must be on the `PATH`. A source with `!retry(n)` is tried up to `n` times; other endpoints are tried once.
4. Prints one row per endpoint, then a diagnostic for each offline endpoint, pointing at where it is written.

## Output

```text
Probing 3 endpoint(s) from `kollyx.klx` in parallel...

  STATUS     ORIGIN                         HTTP       LATENCY   TRIES    ENDPOINT
  ──────────────────────────────────────────────────────────────────────────────────────────────────
  ✓ ONLINE   sources:scholze12 (primary)    200           412 ms 1/3      arxiv:1111.4914v1 -> https://arxiv.org/pdf/1111.4914v1.pdf
  ✓ ONLINE   sources:scholze12 (mirror #1)  200           198 ms 1/3      https://arxiv.org/abs/1111.4914v1 -> https://arxiv.org/abs/1111.4914v1
  ✓ ONLINE   @formal:formal_proofs (repo)   200           233 ms 1/1      https://github.com/leanprover-community/mathlib4 -> https://github.com/leanprover-community/mathlib4

✓ kollyx urls completed: 2 theorems/equations indexed, 1 citations verified, 2 formal bindings linked (0 errors, 0 warnings)
```

`HTTP` is the status code, or `ERR` when no response arrived. `TRIES` is the attempts used over the attempts allowed. The last column shows the reference as written and the URL that was requested.

## Exit status

`1` when any endpoint is offline.

## Examples

```bash
kollyx urls
kollyx ping --target ams
```

## See also

[`check`](/docs/cli/commands/check.md), [`build`](/docs/cli/commands/build.md), and [`lock`](/docs/cli/commands/lock.md) run the same probes unless `--offline` · [Sources and citations](/docs/language/sources-and-citations.md)
