# Credentials, Privacy & Reproducibility

Beyond sandboxing and cryptography, Kollyx protects registry tokens, reviewer/author anonymity, and scientific reproducibility.

---

## 1. Registry Token Security (`kollyx login` / `logout`)

Defined in `klx-backend/src/credentials.rs` and `klx-backend/src/pm.rs`:

- **Native OS Credential Store**: `kollyx login` stores registry tokens in the operating system's secure vault rather than plaintext Kollyx config files:
  - **Windows**: Windows Credential Manager
  - **macOS**: Keychain
  - **Linux**: Secret Service
- **Precedence**: `--token` > `KOLLYX_TOKEN` > OS credential store.
- **Header-Injection Validation (`check_token`)**: Rejects empty/whitespace-only tokens, spaces, CR/LF line breaks (`\r`, `\n`), and NUL (`\0`) bytes so malformed tokens cannot inject arbitrary HTTP headers.
- **Process-Listing Protection (`curl_post`)**: When uploading packages or yank requests via `curl`, Kollyx writes the `Authorization: Bearer ...` header into a temporary `curl --config` file (removed immediately after the request) instead of passing the token on the command line (`argv`), preventing exposure in `ps` / Task Manager.

---

## 2. Double-Blind Anonymization (`--anonymize`)

Passing `--anonymize` to `kollyx build` (or `kollyx check`) activates double-blind peer-review mode:
- Masks author names and affiliations.
- Strips acknowledgments and Git metadata so identifying information does not leak into generated PDF, LaTeX, or HTML artifacts.

---

## 3. Deterministic Builds & Lockfiles

- **`SOURCE_DATE_EPOCH`**: Fixes the timestamp behind `build.*` variables for bit-for-bit reproducible outputs.
- **Lockfiles (`kollyx.lock`, `vellyum.lock`)**: Pin resolved scientific providers (arXiv, DOI, ISBN, HAL, OEIS), package versions, BLAKE3/SHA-256 digests, and formal proof sets. Use `--locked` in CI to fail on any unexpected drift.

---

## 4. Signed Reproducibility Capsules (`kollyx capsule`)

`kollyx capsule` bundles `kollyx.klx`, manuscripts, `kollyx.lock`, `vellyum.lock`, `paper.pdf`, `CAPSULE_MANIFEST.json`, and an `SLH-DSA`-signed `.sig.json` sidecar into `dist/capsules/<project>-<version>-capsule.tar.gz`, enabling independent verification of both build inputs and outputs.

---

## See Also

- [`kollyx login`](../cli/commands/login.md)
- [`kollyx capsule`](../cli/commands/capsule.md)
- [Security Overview](index.md)
