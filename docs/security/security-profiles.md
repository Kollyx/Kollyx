# Security Profiles (`--security-profile`)

Kollyx provides built-in **Security Profiles** (`SecurityProfile` in `klx-eval/src/hir.rs`) so you can switch between normal authoring, semi-trusted execution, and strict untrusted auditing without manually configuring every limit and isolation flag.

---

## 1. Profile Comparison

| Setting | `standard` (default) | `restricted` | `untrusted` (`--safe`) |
| --- | --- | --- | --- |
| `compute.run` execution | Allowed | Allowed (strictly isolated) | **Disabled** (`E0507`) |
| `ComputeIsolation` | `standard` (`base_dir` + scrubbed env) | `strict` (scratch dir + staged inputs, no `HOME`) | `disabled` |
| `compute_timeout_ms` | `30_000` (30 s) | `5_000` (5 s) | `0` (disabled) |
| `compute_max_output_bytes` | `16 MiB` | `1 MiB` | `1 MiB` |
| `max_recursion_depth` | `64` | `32` | `32` |
| `max_range_len` | `1_000_000` | `100_000` | `100_000` |
| `max_eval_steps` | `5_000_000` | `500_000` | `500_000` |
| `eval_timeout_ms` | `30_000` (30 s) | `10_000` (10 s) | `5_000` (5 s) |
| `max_file_bytes` | `16 MiB` | `2 MiB` | `2 MiB` |
| `file_access` | `project` | `project` | `project` |
| CLI PQC policy (when set via `--security-profile untrusted` or `--safe`) | Optional | Optional | Enforces `--require-pqc` + `--no-tofu` |

---

## 2. Profile Descriptions

### `standard`
Default mode for your own trusted projects. `compute.run` is allowed in `base_dir` with a cleared environment (`env_clear()` + minimal OS variables), a 30-second timeout, and a 16 MiB stdout/stderr cap.

### `restricted`
Designed for semi-trusted projects that still need `compute.run` to render tables or charts:
- `compute.run` executes inside a fresh temporary scratch directory containing **only** the declared `inputs` (staged safely via `resolve_contained_write_path`), without inheriting `HOME`.
- Tightens timeout to 5 seconds, output cap to 1 MiB, recursion depth to 32, range length to 100,000, and evaluation steps to 500,000.

### `untrusted` (`--safe`)
Designed for reviewing, checking, or building untrusted `.klx` repositories and third-party packages:
- Completely disables `compute.run` (`E0507`).
- In the CLI, `--security-profile untrusted` (and its shorthand `--safe`) also enables `--require-pqc` and `--no-tofu` so unsigned packages and unpinned keys are rejected.
- Automatically used as the base evaluator profile by `kollyx lsp` and metadata-only `token_registry` inspection.

---

## 3. Usage & Overrides

Individual limit and isolation flags always override the selected profile's defaults:

```bash
# Run an untrusted project with full protection
kollyx check --security-profile untrusted --locked --offline
kollyx check --safe --locked --offline

# Run a semi-trusted project with isolated compute.run and a 2-second timeout
kollyx build --security-profile restricted --compute-timeout 2000

# Allow one specific env var in restricted mode
kollyx build --security-profile restricted --compute-allow-env PYTHONPATH
```

---

## See Also

- [Execution Sandboxing & Resource Limits](execution-sandboxing.md)
- [Supply-Chain & Safe-Mode Flags](supply-chain-flags.md)
- [Trust Store & TOFU](trust-store-and-tofu.md)
