# Security

Kollyx (`.klx`) is designed to compile untrusted academic manuscripts, verify mathematical claims, and distribute `.vlypkg` packages safely. This section documents every security mechanism implemented across the compiler, evaluator, CLI, and Vellyum package manager.

---

## 1. Execution Sandboxing (`compute.run`)

The `compute.run` built-in executes external shell commands (`sh -c` on Unix, `cmd /C` on Windows) to generate reproducible data. Because evaluating an untrusted `.klx` file could otherwise execute arbitrary commands:

- **CLI Opt-Out (`--disable-compute` / `--no-compute`)**: Blocks all `compute.run` invocations during `build`, `check`, `test`, `watch`, and `doc`, returning diagnostic `E0507`.
- **Environment Variable (`KOLLYX_DISABLE_COMPUTE=1`)**: Disables `compute.run` globally for CI pipelines or sandboxed environments.
- **Automatic LSP Safe Mode**: `kollyx lsp` (`collect_diagnostics`) and metadata-only registry inspection (`token_registry`) automatically set `disable_compute = true`, so opening an untrusted project in an editor never triggers shell execution.
- **Range Allocation Bound (`E0253`)**: Range expressions (`Expr::Range`) are capped at `MAX_RANGE_LEN = 1_000_000` elements before allocation to prevent memory exhaustion / DoS from malformed `.klx` files.

---

## 2. Supply-Chain Flags (`kollyx`)

When inspecting, installing, or building untrusted projects or third-party dependencies, combine these CLI flags:

| Flag | Scope | Effect |
| --- | --- | --- |
| `--safe` | Global | Enables `--disable-compute`, `--require-pqc`, and `--no-tofu` in one flag. |
| `--disable-compute` / `--no-compute` | Evaluation | Blocks `compute.run` shell execution (`E0507`). |
| `--require-pqc` | `install`, `build` | Rejects any `.vlypkg` package without a valid `SLH-DSA-SHA2-128s` signature. |
| `--no-tofu` | `install`, `build` | Disables Trust-On-First-Use; only packages signed by keys already pinned in the trust store are accepted. |
| `--trust-store <PATH>` | `install`, `trust` | Uses a custom trust store TOML file instead of `~/.kollyx/trusted_keys.toml`. |
| `--locked` | `install`, `build`, `lock` | Freezes resolution against `kollyx.lock` and `vellyum.lock`, failing on any version or digest drift. |

### Example: Auditing an untrusted project

```bash
kollyx check --safe --locked --offline
```

---

## 3. Filesystem & Archive Protections

### Path Containment & Symlink Checking
- `resolve_contained_path` and `resolve_contained_write_path` (`klx-syntax`) reject absolute paths, `..` traversal segments, and Windows drive prefixes.
- For write operations (such as BibTeX outputs and package extraction), `resolve_contained_write_path` canonicalizes `base_dir` and the deepest existing ancestor directory of the target path, verifying `canon_existing.starts_with(&canon_base)` so intermediate directory symlinks cannot redirect writes outside the project.

### `.vlypkg` Extraction & Ingestion Hardening
- **Strict Container Format**: Only `.vlypkg` (`VLYPKG\0\x01`) containers are accepted; bare `.tar.gz` and retired `.klxpkg` files are rejected.
- **Container Bounds & Streaming Digests**: Header limits enforce `MAX_MANIFEST_BYTES = 1 MiB` and `MAX_PAYLOAD_BYTES = 256 MiB`. Both `payload_digest` and `package_digest` (BLAKE3 by default, or SHA-256) are verified in 64 KiB streaming chunks.
- **Gzip Bomb Protection**: `inflate_deflate` enforces `MAX_DECOMPRESSED_BYTES = 256 MiB` across DEFLATE blocks to prevent memory-exhaustion attacks.
- **Zip-Slip Prevention**: Package identities (`name`, `version`) are validated against path separators/`..`, and every extracted archive entry is resolved through `resolve_contained_write_path`.
- **Executable & Script Blocking (`E0979`)**: Both registry ingestion (`ingest_published_archive`) and package installation (`install_packages_with_mirrors`, `write_installed`) reject `.vlypkg` archives containing native executables, shared libraries, installers, or OS scripts (`.exe`, `.dll`, `.so`, `.dylib`, `.sys`, `.drv`, `.scr`, `.msi`, `.msix`, `.bat`, `.cmd`, `.ps1`, `.psm1`, `.vbs`, `.vbe`, `.js`, `.jse`, `.wsf`, `.wsh`, `.hta`, `.com`, `.pif`, `.cpl`, `.appimage`, `.deb`, `.rpm`, `.dmg`).

---

## 4. Post-Quantum Cryptography (PQC)

Kollyx implements native post-quantum primitives in `klx-resolve` (see also [Post-Quantum Security, `.vlypkg`, and Capsules](../vellyum/security-pqc.md)):

- **Digital Signatures (`SLH-DSA-SHA2-128s`)**:
  - Generated via `kollyx keygen` (`~/.kollyx/keys/slh-dsa-128s.pub` / `.key`).
  - Automatically signs `.vlypkg` packages on `kollyx publish` (optional when publishing with an access token, without blocking token-only workflows), `kollyx yank` requests, and reproducibility capsules (`kollyx capsule`).
  - Verified against pinned keys in `~/.kollyx/trusted_keys.toml` — see [Trust Store & TOFU](trust-store-and-tofu.md) for the full verification matrix, downgrade protection, and `--no-tofu` policy.
- **Authenticated Encryption (`ML-KEM-768`, FIPS 203)**:
  - Encrypts private packages, pre-submission manuscripts, and exams into a `KLXENC1` envelope (`--private`, `--encrypt-for <PUB>`, `--kem-key <KEY>`).

---

## 5. Credential & Network Hygiene

- **OS Credential Store**: `kollyx login` and `kollyx logout` store registry tokens in the native OS vault (Windows Credential Manager, macOS Keychain, or Linux Secret Service) rather than plaintext files.
- **Token Validation & Argv Protection**: `check_token` rejects empty tokens, whitespace, CR/LF line breaks (header injection), and NUL bytes. `curl_post` passes bearer tokens via a temporary `curl --config` file rather than command-line arguments so tokens are never exposed in process listings (`ps` / `argv`).

---

## 6. Privacy & Reproducibility

- **Double-Blind Anonymization (`--anonymize`)**: Masks author names, acknowledgments, and Git metadata during compilation.
- **Deterministic Builds & Lockfiles**: `SOURCE_DATE_EPOCH` fixes `build.*` timestamps; `kollyx.lock` and `vellyum.lock` pin source hashes, citations, and formal proof sets.
- **Signed Reproducibility Capsules (`kollyx capsule`)**: Bundles source `.klx`, manuscripts, lockfiles, `paper.pdf`, `CAPSULE_MANIFEST.json`, and an `SLH-DSA`-signed `.sig.json` sidecar.
