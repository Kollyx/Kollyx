# Security Advisories, Yanks, Scans & Lockfile Auditing

> [!WARNING]
> **Vulnerable Version Alerts:** Vellyum tracks vulnerable package releases through the registry's **Security Advisories** endpoint (`advisories` JSON) and `index.json` security metadata (`yank_kind`, `security_status`, `blocked_reason`), alerting consumers across `kollyx install`, `kollyx outdated`, `kollyx update`, and `kollyx audit`, and linking directly to the package's security page.

---

## 1. Security Advisories Endpoint Payload

Before downloading any package archive (whether requested with a version like `kollyx install @scope/package:0.1.4` or without a version to fetch the latest release), Kollyx queries the Vellyum registry's Security Advisories endpoint:

```text
GET https://api.vellyum.com/v1/packages/:scope/:package/advisories
```

If the resolved version matches an advisory's `affected_versions` SemVer range or appears in `locations`, `kollyx install` **aborts before downloading the `.vlypkg`** and exits with `E0986`, printing the advisory severity/title, any `cve_ids`, the patched version (if available), and a direct link to the advisory (`https://vellyum.com/package/@scope/package/advisories/<id>`).

The endpoint returns JSON in the following format:

```json
{
  "advisories": [
    {
      "id": "5badc4d9-0785-4143-ab41-28e49e961755",
      "kind": "vulnerability",
      "title": "Test",
      "cve_ids": [
        "CVE-2026-1234",
        "CVE-2026-5678"
      ],
      "severity": "critical",
      "locations": [
        {
          "line": 19,
          "path": "algebra.kxp",
          "column": 1,
          "version": "0.1.4"
        },
        {
          "line": 5,
          "path": "algebra.kxp",
          "column": 1,
          "version": "0.1.4"
        }
      ],
      "created_at": "2026-12-06T13:39:30.455973+00:00",
      "created_by": "kremilly",
      "is_private": false,
      "description": "Summary:\nExplain what the vulnerability is and which module or proof/function is affected.\n\nImpact:\nDescribe what an attacker or downstream caller could trigger.\n\nUpgrade path:\nSpecify the patched version or workaround.",
      "patched_version": "0.1.5",
      "affected_versions": "<= 0.1.4"
    }
  ]
}
```

### Advisory Fields

| Field                 | Type                  | Description                                                                                    |
| --------------------- | --------------------- | ---------------------------------------------------------------------------------------------- |
| `id`                | `string` (UUID)     | Unique identifier of the security advisory.                                                    |
| `kind`              | `string`            | Advisory classification (for example, `"vulnerability"`).                                    |
| `title`             | `string`            | Short human-readable summary of the advisory.                                                  |
| `cve_ids`           | `string[]`          | Associated CVE identifiers (for example, `["CVE-2026-1234", "CVE-2026-5678"]`).              |
| `severity`          | `string`            | Severity rating (for example, `"critical"`).                                                 |
| `affected_versions` | `string`            | SemVer constraint matching all vulnerable versions (for example, `"<= 0.1.4"`).              |
| `patched_version`   | `string`            | First patched/safe version to upgrade to (for example, `"0.1.5"`).                           |
| `locations`         | `object[]`          | Exact source locations affected by the advisory (`path`, `version`, `line`, `column`). |
| `description`       | `string`            | Detailed write-up, typically structured into `Summary`, `Impact`, and `Upgrade path`.    |
| `created_at`        | `string` (RFC 3339) | Timestamp when the advisory was created.                                                       |
| `created_by`        | `string`            | Registry handle of the user who created the advisory.                                          |
| `is_private`        | `boolean`           | Whether the advisory is restricted (`true`) or publicly visible (`false`).                 |

### `locations` Entry Fields

| Field       | Type        | Description                                                             |
| ----------- | ----------- | ----------------------------------------------------------------------- |
| `path`    | `string`  | Relative file path inside the package (for example, `"algebra.kxp"`). |
| `version` | `string`  | Package version where this location applies (for example, `"0.1.4"`). |
| `line`    | `integer` | 1-based line number of the affected definition, proof, or expression.   |
| `column`  | `integer` | 1-based column number.                                                  |

---

## 2. Registry Index Security Metadata (`index.json`)

In addition to advisory records, each version entry in `index.json` can carry retraction and malware-scan metadata enforced directly by the CLI:

| Field               | Values                      | Install / Resolution Behavior                                                                                                                                                                                                                     |
| ------------------- | --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `yank_kind`       | `"withdrawn"` (default)   | Skipped during fresh SemVer resolution (`kollyx install pkg`, range updates). Still installs when pinned via `=x.y.z` (with known checksum) or `vellyum.lock` (matching BLAKE3), printing a warning and suggested replacement if available. |
| `yank_kind`       | `"security"`              | **Blocked unconditionally.** Never installs—even when pinned in `vellyum.lock` or requested as an exact version (`=x.y.z`). Fails with a `SECURITY` notice.                                                                          |
| `security_status` | `"suspicious"`            | **Blocked unconditionally.** Registry malware scan flagged the release as suspicious.                                                                                                                                                       |
| `security_status` | `"failed"`                | Installs with a `SECURITY` warning stating the registry security scan failed and the package was not checked for malware.                                                                                                                       |
| `security_status` | `"pending"` / `"clean"` | Eligible for normal installation (unless yanked or blocked).                                                                                                                                                                                      |
| `blocked_reason`  | `<string>`                | **Blocked unconditionally.** Explicit registry block/takedown reason.                                                                                                                                                                       |

In `kollyx outdated` and `kollyx update`:

- `latest:yanked(<kind>)` / `current:YANKED` flags yanked releases.
- `latest:security=<status>` / `current:security=<status>` highlights scan states.
- `latest:BLOCKED` indicates a security-yanked or registry-blocked version.

---

## 3. Security Page Links (`VELLYUM_WEB_URL`)

When `kollyx install` or `kollyx audit` reports a security notice, it includes a link to the package's security page on the registry web UI:

- Override the web base URL with `VELLYUM_WEB_URL` (e.g., `https://vellyum.com`).
- Otherwise, Kollyx derives the web URL from the HTTP registry URL (for example, `https://api.vellyum.com/...` → `https://vellyum.com`, or local `:8080` → `:5173`), stripping any embedded URL credentials so tokens are never echoed.

---

## 4. Lockfile Auditing (`kollyx audit`)

Run [`kollyx audit`](../cli/commands/audit.md) to verify `vellyum.lock` against `index.json` and `trusted_keys.toml` without reinstalling packages:

```bash
kollyx audit
kollyx audit --strict --format json
```

### Finding Codes

| Code                | Severity | Meaning                                                                                |
| ------------------- | -------- | -------------------------------------------------------------------------------------- |
| `SEC-YANK`        | Error    | Locked version was yanked with `yank_kind = "security"`.                             |
| `SEC-SUSPICIOUS`  | Error    | Registry malware scan flagged `security_status = "suspicious"`.                      |
| `SEC-BLOCKED`     | Error    | Registry entry carries a `blocked_reason`.                                           |
| `DIGEST-MISMATCH` | Error    | Locked BLAKE3 digest differs from the registry `index.json` digest.                  |
| `TRUST-REVOKED`   | Error    | Matching key in `trusted_keys.toml` is marked `mode = "revoked"`.                  |
| `TRUST-MISMATCH`  | Error    | Registry `SLH-DSA` signing key differs from the pinned key in `trusted_keys.toml`. |
| `TRUST-DOWNGRADE` | Error    | Registry entry is unsigned while a key is pinned in `trusted_keys.toml`.             |
| `YANK-WITHDRAWN`  | Warning  | Locked version was yanked with `yank_kind = "withdrawn"`.                            |
| `SEC-SCAN-FAILED` | Warning  | Registry malware scan reported `security_status = "failed"`.                         |
| `MISSING-ENTRY`   | Warning  | Locked package/version was not found in the registry `index.json`.                   |

By default, `kollyx audit` exits non-zero on any **Error** finding. Pass `--strict` to also fail on **Warning** findings.

---

## 5. Revoking Signing Keys (`trusted_keys.toml`)

If a publisher's `SLH-DSA-SHA2-128s` key is compromised or retired, mark its entry in `trusted_keys.toml` with `mode = "revoked"` (matched by package `subject` or `key_id`):

```toml
[[entries]]
subject = "core-math"
key_id = "0faf26f43c1352ad"
pubkey_hex = "..."
mode = "revoked"
```

Any lockfile entry signed by a revoked key (or matching the revoked subject) triggers a `TRUST-REVOKED` error in `kollyx audit`.

---

## See Also

- [`kollyx audit`](../cli/commands/audit.md)
- [`kollyx yank`](../cli/commands/yank.md)
- [Mirrors, Publishing, Syncing, and Yank Retractions](../vellyum/mirrors-and-yank.md)
- [Trust Store &amp; TOFU](trust-store-and-tofu.md)
- [Vellyum Security](vellyum-security.md)
