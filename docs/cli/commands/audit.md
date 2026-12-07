# `kollyx audit`

Audits the current `vellyum.lock` against the registry `index.json` and `trusted_keys.toml` without reinstalling packages. Designed for fast CI checks.

## Usage

```bash
kollyx audit [--registry <url|dir>] [--mirror <url|dir>]... [--trust-store <toml>]
             [--strict] [--format json] [--file <kollyx.klx>]
```

## Checks performed

| Code | Severity | Meaning |
| --- | --- | --- |
| `SEC-BLOCKED` | Error | Version has `blocked_reason` set by the registry. |
| `SEC-YANK` | Error | Version was yanked with `yank_kind = "security"`. |
| `SEC-SUSPICIOUS` | Error | Registry malware scan flagged `security_status = "suspicious"`. |
| `SEC-ADVISORY` | Error | Version matches a published vulnerability advisory from `/v1/packages/:scope/:package/advisories` (with CVE IDs and advisory link). |
| `DIGEST-MISMATCH` | Error | Locked BLAKE3 digest in `vellyum.lock` differs from `index.json`. |
| `TRUST-REVOKED` | Error | Signing key is marked `mode = "revoked"` in `trusted_keys.toml`. |
| `TRUST-MISMATCH` | Error | Registry signing key does not match the pinned key in `trusted_keys.toml`. |
| `TRUST-DOWNGRADE` | Error | Registry entry is unsigned while a key is pinned in `trusted_keys.toml`. |
| `YANK-WITHDRAWN` | Warning | Version was yanked with `yank_kind = "withdrawn"`. |
| `SEC-SCAN-FAILED` | Warning | Registry malware scan reported `security_status = "failed"`. |
| `INDEX-MISSING` | Warning | Locked version was not found in the active registry index. |

By default, `kollyx audit` exits non-zero on any **Error** finding. Pass `--strict` to also fail on **Warning** findings, or `--format json` for machine-readable output.

## Examples

```bash
kollyx audit
kollyx audit --strict --format json
```

## See also

[`outdated`](outdated.md) · [`update`](update.md) · [`trust`](trust.md) · [Mirrors, yank retractions, and security blocks](/docs/vellyum/mirrors-and-yank.md)
