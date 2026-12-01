# `kollyx watch`

Builds the project, then watches its source files and rebuilds whenever one changes. With `--serve`, it also serves the web papers over HTTP and reloads the browser after each rebuild (Server-Sent Events). `kollyx serve` is an alias for `kollyx watch --serve`.

## Usage

```bash
kollyx watch [--serve] [--port <n>] [--once] [--test] [--target <name>] [-D <name>=<value>]...
             [--anonymize] [--solutions] [--file <kollyx.klx>]
```

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `--serve` | off | Serve the outputs with live reload. |
| `-p`, `--port <n>` | `4000` | Port of the server. |
| `--once` | off | Build once and exit without watching. Useful to check that the watch configuration builds. |
| `--test` | off | Run incremental `kollyx test` checks (`lint` on changed files, `@verify` CAS, and `@formal` proofs) on each cycle. |
| `-t`, `--target <name>` | all | Rebuild only this target. |
| `-D`, `--define <name>=<value>` | | Override `let` constants for every rebuild. |
| `--anonymize`, `--solutions` | off | As in [`build`](/docs/cli/commands/build.md). |

## Behavior

- **Watched files:** the specification, every `.klx` file in `shared/`, the `inputs` of each `paper` target, the question bank of each `exam` target, and the local `.kxp` files of native proofs. The list is recomputed after each rebuild, so a newly added input is picked up.
- Files are compared by BLAKE3 hash every 100 ms. A rebuild prints the changed files and the targets it rebuilt.
- A failing rebuild prints its diagnostics and keeps watching. With `--serve`, the browser shows the error in an overlay until the next successful rebuild.
- `watch` works offline: it does not probe URLs and does not write `kollyx.lock`. Run [`build`](/docs/cli/commands/build.md) or [`lock`](/docs/cli/commands/lock.md) for that.
- Stop with `Ctrl+C`.

## Server endpoints

With `--serve`, the server listens on `127.0.0.1` only:

| URL | Content |
| --- | --- |
| `http://127.0.0.1:<port>/` | The web paper, with live math. |
| `http://127.0.0.1:<port>/slides` | The interactive slides. |
| `http://127.0.0.1:<port>/pdf` | The PDF. |
| `http://127.0.0.1:<port>/__kollyx_events` | The Server-Sent Events stream that triggers reloads. |

If the port is taken, the error suggests another one (`E0900`).

## Output

```text
✓ [Initial Build #1] Compiled 1 target(s) (4 artifact(s)) in 9.28 ms
  👀 Watching 4 source file(s) for changes (`Ctrl+C` to stop)...
⚡ [Hot-Reload #2] Changed: [src/02_results.tex] -> Rebuilt 1 affected target(s) (main_manuscript) in 7.41 ms
```

## Examples

```bash
kollyx watch --serve
kollyx serve --port 8080
kollyx watch --target slides
kollyx watch --once
```

## See also

[`build`](/docs/cli/commands/build.md) · [Paper targets](/docs/targets/paper.md)
