# Vellyum Security

The **Vellyum** package & paper registry (`kollyx publish`, `kollyx install`, `kollyx yank`, `kollyx registry`, `kollyx capsule`) enforces end-to-end integrity, authenticity, and confidentiality across the entire package lifecycle.

To avoid duplication, each underlying mechanism is documented in full in its dedicated guide:

---

## 1. `.vlypkg`-Only Package Format

`.vlypkg` (`VLYPKG\0\x01`) is the **only** package container accepted by `kollyx publish`, `kollyx install`, `kollyx install --external`, `kollyx registry sync`, and the Vellyum HTTP registry server. Bare `.tar.gz` archives and the retired `.klxpkg` format are rejected.

- Manifest metadata (`kpm.json`) is readable without decompressing the payload (`read_manifest_only`).
- Streaming BLAKE3 / SHA-256 verification, Gzip-bomb limits (`256 MiB`), Zip-Slip path containment, and executable/script blocking (`E0979`) are enforced on both registry ingestion and client extraction.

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
