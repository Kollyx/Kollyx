# `kollyx lsp`

Run the built-in Language Server Protocol (LSP) server over stdio (`JSON-RPC 2.0`) for `.klx` and `.kxp` files.

```bash
kollyx lsp
```

## Supported Languages & Features

- **`.klx` files**:
  - Lexing, parsing, and evaluation diagnostics (`textDocument/publishDiagnostics`).
  - Supports `trait`, `impl`, `profile`/`use`, `struct`, `enum`, and typed `.kxp` proof bridge imports.
- **`.kxp` proof files**:
  - Kernel-checked diagnostics, `infixl`/`infixr`/`infix`/`prefix`/`notation` declarations, and hover types.

## LSP Methods Implemented

| Method | Purpose |
| --- | --- |
| `initialize`, `initialized`, `shutdown`, `exit` | Server lifecycle over stdio `Content-Length` framing. |
| `textDocument/didOpen`, `didChange`, `didClose` | Incremental document sync and `textDocument/publishDiagnostics`. |
| `textDocument/completion` | Keyword, symbol, and declaration completions. |
| `textDocument/hover` | Hover documentation and inferred/checked types. |
| `textDocument/documentSymbol` | Document outline symbols. |
| `textDocument/formatting` | Canonical formatting for `.klx` files. |

## Security (Safe Mode by Default)

`kollyx lsp` evaluates `.klx` files with `disable_compute: true` (`collect_diagnostics` in `kollyx-cli/src/lsp.rs`), so opening an untrusted `.klx` project in an editor **never** executes `compute.run` shell commands (`E0507`).

See [Execution Sandboxing & Resource Limits](/docs/security/execution-sandboxing.md).

## Editor Configuration Example (VS Code / Neovim)

Point your LSP client to the `kollyx` binary with the `lsp` subcommand over stdio:

```json
{
  "command": "kollyx",
  "args": ["lsp"]
}
```

## See Also

- [`kollyx syntax`](syntax.md) · [`kollyx check`](check.md) · [`kollyx fmt`](fmt.md) · [Execution Sandboxing](/docs/security/execution-sandboxing.md)
