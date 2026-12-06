# Security

Kollyx (`.klx`) is designed to compile untrusted academic manuscripts, verify mathematical claims, and distribute `.vlypkg` packages safely. This section documents every security mechanism implemented across the compiler, evaluator, CLI, and Vellyum package manager.

## Topics

- [Security Profiles (`--security-profile`)](security-profiles.md) — `standard`, `restricted`, and `untrusted` (`--safe`) presets for limits, isolation, and PQC enforcement
- [Execution Sandboxing & Resource Limits](execution-sandboxing.md) — Controlling `compute.run` (`--disable-compute`, `KOLLYX_DISABLE_COMPUTE=1`, automatic LSP safe mode, `E0507`), `--compute-isolation`, and explicit memory/time limits
- [Supply-Chain & Safe-Mode Flags](supply-chain-flags.md) — `--safe`, `--require-pqc`, `--no-tofu`, `--disable-compute`, `--trust-store`, `--locked`, and safe CI/audit workflows
- [Filesystem & `.vlypkg` Archive Protections](filesystem-and-archives.md) — Symlink-aware path containment (`resolve_contained_path` / `resolve_contained_write_path`), `.vlypkg` streaming verification, Zip-Slip prevention, Gzip-bomb limits (`256 MiB`), and executable blocking (`E0979`)
- [Post-Quantum Cryptography (PQC)](post-quantum-cryptography.md) — `SLH-DSA-SHA2-128s` signatures (`kollyx keygen`, `publish`, `yank`, `capsule`) and `ML-KEM-768` (`KLXENC1`) encrypted packages
- [Trust Store & TOFU (Trust On First Use)](trust-store-and-tofu.md) — `~/.kollyx/trusted_keys.toml`, verification matrix, downgrade/mismatch rejection, `--no-tofu`, and `kollyx trust`
- [Vellyum Security](vellyum-security.md) — End-to-end security architecture across Vellyum publishing, `.vlypkg` distribution, registries, security yanks/scans, [`kollyx audit`](../cli/commands/audit.md), and capsules
- [Security Advisories, Yanks, Scans & Lockfile Auditing](../vellyum/advisories.md) — `yank_kind`, `security_status`, `blocked_reason`, `VELLYUM_WEB_URL`, `kollyx audit` finding codes, and `mode = "revoked"` keys
- [Credentials, Privacy & Reproducibility](credentials-privacy-reproducibility.md) — OS credential store (`kollyx login`), token validation & `curl --config` argv protection, `--anonymize`, lockfiles, and signed capsules

## Quick Start: Auditing an Untrusted Project

```bash
kollyx check --safe --locked --offline
```

This single command:
1. Disables `compute.run` shell execution (`--disable-compute`).
2. Requires valid `SLH-DSA-SHA2-128s` signatures on all packages (`--require-pqc`).
3. Rejects unpinned keys (`--no-tofu`).
4. Enforces `kollyx.lock` / `vellyum.lock` digests (`--locked`) and skips network probes (`--offline`).
