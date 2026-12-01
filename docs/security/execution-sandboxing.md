# Execution Sandboxing & Resource Limits

Evaluating a `.klx` project can run build-time computations and expand data structures. Kollyx provides explicit sandboxing controls and hard resource bounds so untrusted `.klx` files cannot execute arbitrary shell commands or exhaust host memory.

---

## 1. Controlling `compute.run` Shell Execution

The `compute.run` built-in executes shell commands (`sh -c` on Unix, `cmd /C` on Windows) during evaluation (`klx-eval/src/lib.rs`) to generate deterministic data files and cache outputs with BLAKE3. Because an untrusted `.klx` project could embed arbitrary shell commands inside `compute.run`, Kollyx provides three layers of protection:

### A. CLI Flags (`--disable-compute`, `--no-compute`, `--safe`)
When building, checking, testing, watching, or generating docs for an untrusted project, pass `--disable-compute` (or its alias `--no-compute`, or the `--safe` meta-flag):

```bash
kollyx check --disable-compute
kollyx build --safe
```

This sets `EvalContext::disable_compute = true`, causing `eval_compute` to abort before spawning any shell process and emit diagnostic **`E0507`**:

```text
error[E0507]: `compute.run` is disabled in safe/LSP mode (`KOLLYX_DISABLE_COMPUTE=1`)
```

### B. Environment Variable (`KOLLYX_DISABLE_COMPUTE=1`)
For CI runners, containers, or editor environments where you want `compute.run` disabled across all `kollyx` invocations without passing flags every time:

```powershell
$env:KOLLYX_DISABLE_COMPUTE=1
kollyx check
```

```bash
KOLLYX_DISABLE_COMPUTE=1 kollyx check
```

`eval_compute` checks both `self.ctx.disable_compute` and `std::env::var("KOLLYX_DISABLE_COMPUTE").as_deref() == Ok("1")`.

### C. Automatic Safe Mode in LSP & Metadata Inspection
Opening a project in an IDE or querying package metadata should never execute arbitrary code:
- **`kollyx lsp`** (`collect_diagnostics` in `kollyx-cli/src/lsp.rs`): Always sets `disable_compute: true` in `EvalContext`.
- **Registry metadata parsing** (`token_registry` in `kollyx-cli/src/main.rs`): Always sets `disable_compute: true` when evaluating `kollyx.klx` solely to read `package.registry`.

---

## 2. Bounded Range Expansion (`MAX_RANGE_LEN`)

In `.klx`, range expressions (`start..end` / `start..=end`, `Expr::Range`) expand into integer lists before iteration. Without a cap, a malicious `.klx` file such as `0..999999999999` could allocate gigabytes of memory and crash the compiler or LSP process.

To prevent memory-exhaustion Denial of Service (DoS), `klx-eval/src/lib.rs` computes the range length in `i128` **before** allocating the `Vec` and enforces:

```text
MAX_RANGE_LEN = 1_000_000
```

Any range exceeding `1_000_000` elements is rejected immediately with diagnostic **`E0253`**.

---

## See Also

- [Supply-Chain & Safe-Mode Flags](supply-chain-flags.md)
- [Security Overview](index.md)
