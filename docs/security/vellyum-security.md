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

## 5. What Happens When Installing an Infected or Vulnerable Package

Whether a package is requested directly on the CLI (`kollyx install @scope/package` or `kollyx install @scope/package:0.1.4`) or resolved from a manifest (`vellyum.toml` / `kollyx.klx` and `vellyum.lock`), Vellyum runs the following checks **before** extracting or even downloading the `.vlypkg`:

1. **Index & Lockfile Gate (`index.json`)**:
   - Every candidate version is checked for `yank_kind`, `security_status`, and `blocked_reason`.
   - Versions marked `yank_kind = "security"`, `security_status = "suspicious"`, or carrying a `blocked_reason` are **never installable**—even when pinned in `vellyum.lock` or requested as `=x.y.z`.
   - Versions with `yank_kind = "withdrawn"` are skipped during fresh SemVer resolution, and only install when explicitly pinned with a matching checksum (printing a warning and suggested replacement).
2. **Pre-Download Advisory Check (`/v1/packages/:scope/:package/advisories`)**:
   - Before fetching any `.vlypkg` archive, Kollyx queries the registry's Security Advisories endpoint for the resolved package and version.
   - If the resolved version matches a published advisory's `affected_versions` SemVer range or appears in `locations`, the download is **aborted immediately** (nothing is downloaded or cached).
3. **Terminal Block Notice (`E0986`)**:
   - When blocked at step 1 or 2, `kollyx install` exits with `E0986` (`<pkg>@<ver> is blocked for security reasons: ...`), printing the advisory severity/title or block reason, associated `cve_ids` (when present), the patched version (if available), and a link to the package's security/advisory page (using `VELLYUM_WEB_URL` or derived from the registry URL).
4. **Scan Warnings & Archive Verification (Remaining Releases)**:
   - If a version is not blocked but has `security_status = "failed"`, `kollyx install` prints a `SECURITY` warning stating the registry malware scan failed, along with the security page link.
   - Downloaded `.vlypkg` bytes still pass `BLAKE3` / `SHA-256` verification, `SLH-DSA-SHA2-128s` trust-store enforcement, `256 MiB` decompression limits, Zip-Slip path containment, and executable blocking (`E0979`).

See [Mirrors, Publishing, Syncing, and Yank Retractions](../vellyum/mirrors-and-yank.md) and [Security Advisories, Yanks, Scans & Lockfile Auditing](../vellyum/advisories.md).

---

## 6. Lockfile Auditing (`kollyx audit`) & Key Revocation

[`kollyx audit`](../cli/commands/audit.md) checks `vellyum.lock` against the registry `index.json` and `trusted_keys.toml` **without reinstalling packages**, making it ideal for CI pipelines:

- **Errors** (non-zero exit by default): `SEC-YANK` (`yank_kind = "security"`), `SEC-SUSPICIOUS`, `SEC-BLOCKED`, `DIGEST-MISMATCH`, `TRUST-REVOKED` (`mode = "revoked"` in `trusted_keys.toml`), `TRUST-MISMATCH`, and `TRUST-DOWNGRADE`.
- **Warnings** (fail with `--strict`): `YANK-WITHDRAWN` and `SEC-SCAN-FAILED`.
- Supports `--format json` for machine-readable CI reports.
