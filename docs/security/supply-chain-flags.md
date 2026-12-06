# Supply-Chain & Safe-Mode Flags

Kollyx provides composable CLI flags to harden dependency installation, verification, and builds against compromised mirrors, malicious `.vlypkg` packages, and untrusted `.klx` projects.

---

## 1. Flag Reference

| Flag | Commands | Effect |
| --- | --- | --- |
| `--safe` | Global | Convenience meta-flag enabling `--security-profile untrusted`, `--require-pqc`, and `--no-tofu` together. |
| `--security-profile <P>` | Evaluation | Selects `standard`, `restricted`, or `untrusted` limits and isolation defaults. |
| `--compute-isolation <M>` | Evaluation | Sets `compute.run` isolation to `standard`, `strict` (scratch dir + staged inputs, no `HOME`), or `disabled`. |
| `--compute-allow-env <VAR>` | Evaluation | Explicitly forwards an additional host environment variable to `compute.run` (repeatable). |
| `--compute-timeout <MS>` | Evaluation | Maximum wall-clock duration in milliseconds per `compute.run` command. |
| `--compute-max-output <B>` | Evaluation | Maximum stdout/stderr bytes captured per `compute.run` command. |
| `--max-recursion <N>` | Evaluation | Maximum `fn`/`macro` call recursion depth (`E0212`). |
| `--max-range <N>` | Evaluation | Maximum elements in a single range expansion (`E0253`). |
| `--max-steps <N>` | Evaluation | Maximum expression evaluation steps (`E0254`). |
| `--disable-compute` / `--no-compute` | `build`, `check`, `test`, `watch`, `doc` | Blocks `compute.run` shell execution (`E0507`). |
| `--require-pqc` | `install`, `build` | Rejects any `.vlypkg` package that does not carry a valid `SLH-DSA-SHA2-128s` signature. |
| `--no-tofu` | `install`, `build` | Disables Trust-On-First-Use; only packages signed by keys already pinned in the trust store are accepted (`TRUST STORE UNPINNED`). |
| `--trust-store <PATH>` | `install`, `build`, `trust` | Uses a specific trust store TOML file instead of `~/.kollyx/trusted_keys.toml`. |
| `--locked` | `install`, `build`, `lock` | Enforces `kollyx.lock` and `vellyum.lock`; fails if any dependency resolves to a different version or digest. |
| `--offline` | `build`, `check`, `install` | Skips network probes and uses only local/cached registries. |

---

## 2. Why `publish` with Access Tokens Still Works

Requiring `SLH-DSA` signatures on the **consumer** side (`--require-pqc` / `--safe`) does **not** break `kollyx publish` workflows that authenticate with a registry token (`--token`, `KOLLYX_TOKEN`, or `kollyx login`):

- During `kollyx publish`, signing is **automatic when a key exists** (`--signing-key` or `~/.kollyx/keys/slh-dsa-128s.key`), and **optional** when publishing solely with an access token.
- Consumers decide their trust policy at install/build time via `--require-pqc`, `--no-tofu`, or `--safe`.

---

## 3. Recommended Workflows

### Auditing an Untrusted Project
Prevent shell execution, disallow unsigned packages, reject unpinned keys, and avoid network requests:

```bash
kollyx check --safe --locked --offline
```

### Reproducible CI Builds with Explicit Key Pinning
Commit a project-local `ci-trust.toml` populated via `kollyx trust --trust-store ./ci-trust.toml <pkg> <pub>` and run:

```bash
kollyx install --safe --locked --trust-store ./ci-trust.toml
kollyx build --safe --locked
```

### Auditing `vellyum.lock` in CI (`kollyx audit`)
Verify locked dependencies against `index.json` and `trusted_keys.toml` (checking `yank_kind`, `security_status`, `blocked_reason`, digest drift, and revoked/mismatched keys) without reinstalling:

```bash
kollyx audit --strict --format json
```

### Installing External `.vlypkg` Files
`kollyx install --external <URL|PATH>` enforces the same `.vlypkg` container verification, Zip-Slip containment, Gzip-bomb limit, and executable blocking as registry installs. Combine it with `--locked` or `--safe` when handling external packages.

---

## See Also

- [`kollyx audit`](../cli/commands/audit.md)
- [Trust Store & TOFU](trust-store-and-tofu.md)
- [Execution Sandboxing & Resource Limits](execution-sandboxing.md)
- [Global Options](../cli/commands/global-options.md)
