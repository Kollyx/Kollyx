# Trust Store & TOFU (Trust On First Use)

Kollyx protects `.vlypkg` installations against tampered mirrors, key substitution, and signature-stripping downgrade attacks using a per-package **Trust Store** backed by `SLH-DSA-SHA2-128s` public-key pinning.

---

## 1. Where the Trust Store Lives

The trust store is a TOML file resolved in the following order:

1. `--trust-store <PATH>` CLI flag
2. `KOLLYX_TRUST_STORE` environment variable
3. Default path: `~/.kollyx/trusted_keys.toml`

Each entry (`TrustedKeyEntry`) stores:
- `subject`: the package name (e.g., `core-math`)
- `key_id`: the 16-hex-char BLAKE3 fingerprint prefix (`blake3(pubkey)[..8]`)
- `pubkey_hex`: the full hex-encoded `SLH-DSA-SHA2-128s` public key
- `mode`: `"pinned"` (added explicitly via `kollyx trust`), `"tofu"` (recorded automatically on first signed install), or `"revoked"` (marks a compromised or retired key so [`kollyx audit`](../cli/commands/audit.md) fails with `TRUST-REVOKED`).

---

## 2. How Verification Works (`enforce_trust_store`)

Every package resolved during `kollyx install` or `kollyx build` passes through `enforce_trust_store` (`klx-backend/src/pm.rs`):

| Package State | Trust Store State | Policy Flags | Result |
| --- | --- | --- | --- |
| Signed (`SLH-DSA` valid) | Pinned key matches | any | **Accepted** (`pqc_verified = true`) |
| Signed (`SLH-DSA` valid) | Pinned key differs | any | **Rejected** (`TRUST STORE MISMATCH`) |
| Signed (`SLH-DSA` valid) | Not in store | default (`tofu = true`) | **Accepted & auto-pinned** as `mode = "tofu"` |
| Signed (`SLH-DSA` valid) | Not in store | `--no-tofu` / `--safe` | **Rejected** (`TRUST STORE UNPINNED`) |
| Unsigned | Pinned in store | any | **Rejected** (`TRUST STORE DOWNGRADE REJECTED`) |
| Unsigned | Not in store | `--require-pqc` / `--safe` | **Rejected** (`rejected under --require-pqc`) |
| Unsigned | Not in store | default | **Accepted** (`pqc_verified = false`) |

---

## 3. TOFU vs. Strict Pinning (`--no-tofu`)

- **Default (TOFU enabled)**: The first time you install a signed package, Kollyx verifies its `SLH-DSA-SHA2-128s` signature and records its public key in `trusted_keys.toml` with `mode = "tofu"`. All future updates or installs from any mirror must match that exact key—or be rejected as a mismatch or downgrade.
- **Strict mode (`--no-tofu` or `--safe`)**: Disables automatic TOFU registration. Only packages whose `SLH-DSA` public key was **already pinned** in the trust store (e.g., via `kollyx trust` or a committed CI `ci-trust.toml`) are accepted. Combined with `--require-pqc` (which `--safe` enables automatically), both unsigned packages and unknown signers are rejected.

---

## 4. Managing Pinned Keys (`kollyx trust`)

```bash
# List all pinned and TOFU keys
kollyx trust --list

# Pin an author's public key before first install (prevents TOFU window)
kollyx trust core-math ./keys/core-math-author.pub
kollyx trust core-math 7f3a...e91c

# Rotate / replace an existing key
kollyx trust core-math ./keys/core-math-new.pub

# Remove a package from the trust store
kollyx trust core-math --remove

# Use a project/CI-specific trust store
kollyx install --trust-store ./ci-trust.toml --require-pqc --no-tofu
```

See also: [`kollyx trust`](../cli/commands/trust.md), [`kollyx audit`](../cli/commands/audit.md), [`kollyx keygen`](../cli/commands/keygen.md), and [Security Overview](index.md).
