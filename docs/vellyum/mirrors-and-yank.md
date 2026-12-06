# Mirrors, Publishing, Syncing, and Yank Retractions

## Publishing (`kollyx publish`)

By default, publishes to `https://api.vellyum.com/packages/publish` (or a custom/local registry via `--registry` or `KOLLYX_REGISTRY`):

```bash
kollyx publish
kollyx publish --mirror https://mirror.vellyum.com/packages
kollyx publish --hash sha256    # BLAKE3 is default; includes optional SHA-256
kollyx publish --private        # encrypt payload for your own ML-KEM-768 key
kollyx publish --encrypt-for alice.pub --encrypt-for bob.pub
kollyx publish --dry-run
```

Encrypted packages wrap the `.vlypkg` payload in an `ML-KEM-768` envelope with one key slot per recipient; consumers decrypt with `kollyx install --kem-key <path>` (or the default `~/.kollyx/keys/ml-kem-768.key`).

`kollyx publish` also bundles `vellyum.toml`, the README and CHANGELOG configured by `package.readme` / `package.changelog` (or `README.md` / `CHANGELOG.md` at the package root, failing with `E0992` if a configured path is missing or escapes the project), `LICENSE`, auto-generated `docs/*.md`, standalone `[slices]`, and pre-checked `.kxp` snapshots.

HTTP registries that require authentication take a bearer token. Save it once with `kollyx login`, which stores it in the system credential store (Windows Credential Manager, macOS Keychain, or the Linux Secret Service); `publish` and `yank` then send it to that registry automatically. In CI, set `KOLLYX_TOKEN` instead. See [`kollyx login`](/docs/cli/commands/login.md).

## Mirror Failover Chain

During `kollyx install` and `kollyx search`, the failover chain is ordered as:

1. Primary (`--registry`, `package.registry`, `KOLLYX_REGISTRY`, or `https://api.vellyum.com/packages`)
2. Mirrors (`--mirror`, `package.mirrors`, `KOLLYX_MIRRORS`)
3. Project-local offline cache (`.kollyx/registry`)

If a mirror is unreachable or serves an artifact with an invalid checksum or signature, the client automatically fails over to the next mirror.

## Mirroring and Self-Hosted Server (`kollyx registry`)

```bash
kollyx registry sync --from https://api.vellyum.com/packages --registry ./my-mirror
kollyx registry serve --port 4100 --registry ./my-mirror
```

## Signed Retractions (`kollyx yank`) and Security Blocks

Marks a published version as retracted (`yanked: true`) with a reason in `index.json`, signed with the publisher's `SLH-DSA` key:

```bash
kollyx yank comm-alg@0.2.0 --reason "Superseded by 0.3.0 due to lemma typo"
kollyx yank comm-alg@0.2.0 --undo
```

Yanked versions are displayed with `[YANKED]` in `kollyx search` and skipped during fresh SemVer resolution (`latest` or range requirements). Installation behavior depends on `yank_kind` and registry security metadata (`security_status` / `blocked_reason`):

| Status | Resolution & Install Behavior |
| --- | --- |
| `yank_kind = "withdrawn"` (default) | Skipped by fresh SemVer resolution. **Still installs** when pinned via an exact requirement (`=x.y.z` with a known registry checksum) or `vellyum.lock` (matching BLAKE3 digest), printing a warning with a suggested replacement if available. |
| `yank_kind = "security"` | **Never installs**, even when pinned in `vellyum.lock` or requested as an exact version; fails with a `SECURITY` notice. |
| `blocked_reason` set by registry | **Never installs**; fails with the registry block reason. |
| `security_status = "suspicious"` | **Never installs**; registry malware scan flagged the version as suspicious. |
| `security_status = "failed"` | Installs with a `SECURITY` warning stating the registry security scan failed and the package was not checked for malware. |
| `security_status = "pending"` / `"clean"` | Normal install eligibility (unless yanked or blocked). |

Security notices printed by `kollyx install` include a link to the package's security page on the registry web UI (derived from `VELLYUM_WEB_URL` or the registry URL).

To check an existing `vellyum.lock` in CI without reinstalling packages, run [`kollyx audit`](/docs/cli/commands/audit.md), which validates `yank_kind`, `security_status`, `blocked_reason`, digest drift, and revoked/mismatched keys in `trusted_keys.toml`.
