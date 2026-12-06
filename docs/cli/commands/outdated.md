# `kollyx outdated`

Lists registry dependencies from `vellyum.toml` and `kollyx.klx` (`dependencies { }`), comparing the version pinned in `vellyum.lock` (`CURRENT`) against the highest installable SemVer-compatible version (`WANTED`) and the newest version on the registry (`LATEST`).

## Usage

```bash
kollyx outdated [--registry <url|dir>] [--mirror <url|dir>]... [--file <kollyx.klx>]
```

## Output

```text
Vellyum dependencies against `https://api.vellyum.com/packages`:

  PACKAGE                CURRENT      WANTED       LATEST       REQ            STATUS
  ────────────────────────────────────────────────────────────────────────────────────────
  core-math              0.2.0        0.2.4        1.0.0        ^0.2.0         BREAKING
  sheaf-kit              1.1.0        1.1.0        1.2.0        ~1.1           latest:yanked(withdrawn)
```

- **`BREAKING`**: `LATEST` introduces a SemVer breaking change relative to `CURRENT` (a major version bump, or a minor bump on `0.x`).
- **`latest:yanked(<kind>)`** / **`current:YANKED`**: flags yanked versions (`withdrawn` or `security`).
- **`latest:security=<status>`** / **`current:security=<status>`**: highlights registry malware-scan states (`pending`, `suspicious`, `failed`).
- **`latest:BLOCKED`**: indicates a registry-blocked or security-yanked release.

## See also

[`update`](update.md) · [`install`](install.md) · [Dependencies and `vellyum.lock`](/docs/vellyum/dependencies.md)
