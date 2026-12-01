# Post-Quantum Cryptography (PQC)

Kollyx includes pure-Rust post-quantum cryptographic primitives in `klx-resolve` (`slh_dsa`, `ml_kem`, `blake3`, `sha256`) so package integrity, author identity, and private manuscript distribution remain secure against both classical and quantum adversaries.

---

## 1. Key Generation (`kollyx keygen`)

Running `kollyx keygen` generates two post-quantum keypairs in `~/.kollyx/keys/`:

| Keypair | Files | Purpose |
| --- | --- | --- |
| **SLH-DSA-SHA2-128s** | `slh-dsa-128s.pub`, `slh-dsa-128s.key` | Stateless hash-based digital signatures for `.vlypkg` packages, `yank` requests, and reproducibility capsules. |
| **ML-KEM-768 (FIPS 203)** | `ml-kem-768.pub`, `ml-kem-768.key` | Key encapsulation for encrypting private packages, pre-submission manuscripts, and exams. |

---

## 2. Digital Signatures (`SLH-DSA-SHA2-128s`)

- **Signing**: When `~/.kollyx/keys/slh-dsa-128s.key` (or `--signing-key <PATH>`) is present, `kollyx publish`, `kollyx yank`, and `kollyx capsule` sign the canonical payload using context `KOLLYX_PQC_CONTEXT`.
- **Verification**: `verify_kpm_entry_pqc` (`klx-backend/src/pm.rs`) verifies the signature against the public key and computes `key_id` as the first 8 bytes (16 hex chars) of `BLAKE3(pubkey)`.
- **Policy Enforcement**: Verified signatures are checked against the [Trust Store & TOFU](trust-store-and-tofu.md) policy (`--require-pqc`, `--no-tofu`, `--safe`).

---

## 3. Authenticated Encryption (`ML-KEM-768`)

For confidential manuscripts, exams with solutions, or internal institutional packages, `kollyx publish` supports multi-recipient `ML-KEM-768` encryption (`KLXENC1` envelope):

```bash
# Encrypt for yourself
kollyx publish --private

# Encrypt for specific reviewers or co-authors
kollyx publish --encrypt-for reviewer1.pub --encrypt-for reviewer2.pub

# Decrypt and install with your secret key
kollyx install secret-exam@1.0.0 --kem-key ~/.kollyx/keys/ml-kem-768.key
```

The `.vlypkg` header sets `FLAG_ENCRYPTED_ML_KEM`, while the manifest records `kem_alg = "ML-KEM-768"` and the recipient key slots (`kem_recipients`) so unauthorized parties cannot decrypt the TAR+GZIP payload.

---

## See Also

- [Trust Store & TOFU](trust-store-and-tofu.md)
- [Vellyum PQC Overview](../vellyum/security-pqc.md)
- [`kollyx keygen`](../cli/commands/keygen.md)
