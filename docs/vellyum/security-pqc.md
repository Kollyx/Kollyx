# Post-Quantum Security, `.vlypkg`, and Capsules

## `.vlypkg` Binary Container Format (`VLYPKG\0\x01`)

`.vlypkg` is the **only** package format: `kollyx publish` writes it, and `install`, `install --external`, registry sync and the registry server accept nothing else. A bare `.tar.gz` or the retired `.klxpkg` container (magic `KLXPKG\0\x01`) is rejected with “not a `.vlypkg` container”. Each package is a deterministic little-endian binary container that bundles Markdown documentation generated from `.klx` docstrings alongside the source.

1. **Fixed Header (32 bytes)**: Magic `b"VLYPKG\0\x01"`, format version `1.0`, flags (`FLAG_GZIP`, `FLAG_SIGNED_SLH_DSA`, `FLAG_BLAKE3`, `FLAG_SHA256`, `FLAG_ENCRYPTED_ML_KEM`), `manifest_len` (max 1 MiB), and `payload_len` (max 256 MiB).
2. **Manifest Section**: UTF-8 JSON metadata readable without decompressing the payload (`read_manifest_only`).
3. **Payload Section**: TAR+GZIP stream or `KLXENC1` ML-KEM-768 encrypted envelope.
4. **Trailer**: `payload_digest` (`[u8; 32]`), `package_digest` (`[u8; 32]`), and optional `SLH-DSA` signature, verified in streaming 64 KiB chunks.

## Post-Quantum Keys (`kollyx keygen`)

`kollyx keygen` creates two post-quantum keypairs in `~/.kollyx/keys/`.

- **SLH-DSA-128s** (`slh-dsa-128s.pub` / `.key`): stateless hash-based digital signature used automatically by `kollyx publish`, `kollyx yank`, and `kollyx capsule`.
- **ML-KEM-768 (FIPS 203)** (`ml-kem-768.pub` / `.key`): key encapsulation for private packages, pre-submission manuscripts, and exams.

## Private Encrypted Packages & Exams (`ML-KEM-768`)

```bash
kollyx publish --private
kollyx publish --encrypt-for teammate1.pub --encrypt-for teammate2.pub
kollyx install secret-exam@1.0.0 --kem-key ~/.kollyx/keys/ml-kem-768.key
```

## Trust Store, TOFU, and `--require-pqc`

- Trusted `SLH-DSA` public keys are pinned in `~/.kollyx/trusted_keys.toml` (automatic **TOFU** pinning on first install, or manual pinning via `kollyx trust`):
```bash
kollyx trust comm-alg ~/.kollyx/keys/slh-dsa-128s.pub
kollyx trust --list
kollyx trust comm-alg --remove
```
- `--require-pqc` on `kollyx install` rejects any package without a valid `SLH-DSA` signature.
- `--no-tofu` disables automatic Trust-On-First-Use pinning so only pre-approved keys in the trust store are accepted.
- See the [Security](../security/index.md) section for full details on `.vlypkg` archive hardening (Zip-Slip, Gzip-bomb, and executable blocking), `compute.run` sandboxing (`--disable-compute`, `--safe`), and credential protection.

## Reproducibility Capsule (`kollyx capsule`)

Builds `dist/capsules/<project>-<version>-capsule.tar.gz` (containing `kollyx.klx`, manuscripts, `kollyx.lock`, `vellyum.lock`, `paper.pdf`, `CAPSULE_MANIFEST.json`, and an `SLH-DSA`-signed `.sig.json` sidecar):

```bash
kollyx capsule
kollyx capsule --dark --output dist/submission-capsule.tar.gz
```
