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

## 2. Security Profiles

For pre-configured bundles of limits and isolation settings (`standard`, `restricted`, `untrusted`), see [Security Profiles (`--security-profile`)](security-profiles.md).

---

## 3. Configurable Isolation for External Commands (`--compute-isolation`)

`run_compute_command` (`klx-eval/src/lib.rs`) supports three isolation levels via `--compute-isolation <standard|strict|disabled>`:

- **`standard`**: Clears the environment (`env_clear()`), forwards only minimal OS variables (`PATH`, `SystemRoot`, `SYSTEMROOT`, `TEMP`, `TMP`, `HOME`) plus any `--compute-allow-env <VAR>` entries, and runs in `base_dir`.
- **`strict`**: Creates a fresh temporary scratch directory, stages only declared `inputs` into it via `resolve_contained_write_path`, does **not** inherit `HOME`, and deletes the scratch directory after completion.
- **`disabled`**: Blocks `compute.run` completely (`E0507`).

---

## 4. Explicit Memory & Time Limits

Every limit can be tuned explicitly from the CLI:

- **`--compute-timeout <MS>`**: Kills `compute.run` child processes that exceed the wall-clock timeout and returns `E0507`.
- **`--eval-timeout <MS>`**: Aborts `.klx` evaluation/compilation if total wall-clock time exceeds `<MS>` (`E0255`).
- **`--compute-max-output <BYTES>`**: Bounds stdout/stderr capture (`read_bounded_pipe`) to prevent OOM from noisy commands (`E0507`).
- **`--max-file-bytes <BYTES>`**: Caps the size of any single file read during evaluation (`data`, `compute`, `import`, stylesheets), returning `E0257`.
- **`--file-access <project|allowlist|disabled>` & `--allow-read <PATH>`**: Restricts file reads during evaluation to project-contained paths (`project`), an explicit allowlist (`allowlist`), or blocks file reads completely (`disabled`, `E0256`).
- **`--max-recursion <N>`**: Caps `fn`/`macro` call depth (`E0212`).
- **`--max-range <N>`**: Caps `Expr::Range` integer expansion (`E0253`) before `Vec` allocation.
- **`--max-steps <N>`**: Caps total expression evaluation steps (`E0254`) to stop runaway loops.

---

## See Also

- [Supply-Chain & Safe-Mode Flags](supply-chain-flags.md)
- [Security Overview](index.md)
