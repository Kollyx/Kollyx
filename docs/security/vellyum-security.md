# Vellyum Security

The **Vellyum** package & paper registry (`kollyx publish`, `kollyx install`, `kollyx yank`, `kollyx registry`, `kollyx capsule`) enforces end-to-end integrity, authenticity, and confidentiality across the entire package lifecycle.

To avoid duplication, each underlying mechanism is documented in full in its dedicated guide:

---

## 1. `.vlypkg`-Only Package Format

`.vlypkg` (`VLYPKG\0\x01`) is the **only** package container accepted by `kollyx publish`, `kollyx install`, `kollyx install --external`, `kollyx registry sync`, and the Vellyum HTTP registry server. Bare `.tar.gz` archives and the retired `.klxpkg` format are rejected.

- Manifest metadata (`kpm.json`) is readable without decompressing the payload (`read_manifest_only`).
- Streaming BLAKE3 / SHA-256 verification, Gzip-bomb limits (`256 MiB`), Zip-Slip path containment, and executable/script blocking (`E0979`) are enforced on both registry ingestion and client extraction.
- Scoped package names (`@scope/package`, with `:<ver>` or `@<ver>` version selectors) are validated against path traversal and extracted under `.kollyx/packages/@scope/<package>/<version>/`.

See [Filesystem & `.vlypkg` Archive Protections](filesystem-and-archives.md).

---

## 2. Post-Quantum Signing & Private Packages

- **Author Signatures (`SLH-DSA-SHA2-128s`)**: `kollyx publish` and `kollyx yank` automatically sign with `~/.kollyx/keys/slh-dsa-128s.key` (or `--signing-key`) when present, while keeping token-only `publish` workflows unblocked.
- **Private Encrypted Packages (`ML-KEM-768`)**: `kollyx publish --private` or `--encrypt-for <PUB>` wraps the payload in a `KLXENC1` envelope decrypted via `kollyx install --kem-key <KEY>`.

See [Post-Quantum Cryptography (PQC)](post-quantum-cryptography.md).

---

## 3. Trust Store, TOFU & Supply-Chain Policies

- Consumers verify signed packages against `~/.kollyx/trusted_keys.toml` (or `--trust-store` / `KOLLYX_TRUST_STORE`) with automatic **TOFU** pinning by default and downgrade/mismatch rejection.
- Strict consumer policies are controlled via `--require-pqc`, `--no-tofu`, `--locked`, and `--safe`.

See [Trust Store & TOFU](trust-store-and-tofu.md) and [Supply-Chain & Safe-Mode Flags](supply-chain-flags.md).

---

## 4. Registry Tokens & Reproducibility Capsules

- Registry tokens (`kollyx login` / `logout`) are stored in the native OS credential vault and passed via temporary `curl --config` files rather than `argv`.
- `kollyx capsule` bundles sources, lockfiles, `paper.pdf`, `CAPSULE_MANIFEST.json`, and an `SLH-DSA`-signed `.sig.json` sidecar.

See [Credentials, Privacy & Reproducibility](credentials-privacy-reproducibility.md).

---

## 5. Security Yanks, Malware Scans & Registry Blocks

Every version in `index.json` can carry signed retraction and registry scan metadata:

- **`yank_kind`**:
  - `"withdrawn"` (default): skipped during fresh SemVer resolution, but still installable when pinned via exact version (`=x.y.z` with a known checksum) or `vellyum.lock` (with a warning and suggested replacement).
  - `"security"`: **never installs**, even when pinned in `vellyum.lock` or requested as an exact version; fails with a `SECURITY` notice.
- **`security_status`**:
  - `"suspicious"`: **never installs**; the registry malware scan flagged the release.
  - `"failed"`: installs with a `SECURITY` warning stating the scan failed and the package was not checked for malware.
  - `"pending"` / `"clean"`: eligible for normal installation (unless yanked or blocked).
- **`blocked_reason`**: explicit registry takedown/block reason that prevents installation.
- **Security Notices (`VELLYUM_WEB_URL`)**: when a version is blocked, `kollyx install` prints a link to the package's security page on the registry web UI (derived from `VELLYUM_WEB_URL` or the registry URL).

See [Mirrors, Publishing, Syncing, and Yank Retractions](../vellyum/mirrors-and-yank.md) and [Security Advisories, Yanks, Scans & Lockfile Auditing](../vellyum/advisories.md).

---

## 6. Lockfile Auditing (`kollyx audit`) & Key Revocation

[`kollyx audit`](../cli/commands/audit.md) checks `vellyum.lock` against the registry `index.json` and `trusted_keys.toml` **without reinstalling packages**, making it ideal for CI pipelines:

- **Errors** (non-zero exit by default): `SEC-YANK` (`yank_kind = "security"`), `SEC-SUSPICIOUS`, `SEC-BLOCKED`, `DIGEST-MISMATCH`, `TRUST-REVOKED` (`mode = "revoked"` in `trusted_keys.toml`), `TRUST-MISMATCH`, and `TRUST-DOWNGRADE`.
- **Warnings** (fail with `--strict`): `YANK-WITHDRAWN` and `SEC-SCAN-FAILED`.
- Supports `--format json` for machine-readable CI reports.
