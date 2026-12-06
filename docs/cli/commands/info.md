# `kollyx info`

Inspects a package or paper from a Vellyum registry before installing it, displaying its metadata, formal/CAS coverage, dependencies, standalone `[slices]`, `SLH-DSA` signature status, `ML-KEM-768` encryption info, security/yank status, and packaged README / CHANGELOG (`package.readme` / `package.changelog` or `README.md` / `CHANGELOG.md`).

## Usage

```bash
kollyx info <pkg>[:<semver>|@<semver>] [--registry <url|dir>] [--mirror <url|dir>]...
            [--kem-key <ml-kem.key>] [--format json] [--file <kollyx.klx>]
```

- When `@<semver>` is omitted, selects the newest installable version.
- For packages encrypted with `ML-KEM-768`, metadata is shown from the registry index; pass `--kem-key` (or have `~/.kollyx/keys/ml-kem-768.key`) to decrypt and display the packaged README and slices.

## Examples

```bash
kollyx info core-math
kollyx info core-math@0.2.0
kollyx info core-math --format json
```

## See also

[`search`](search.md) · [`install`](install.md) · [`audit`](audit.md) · [Packages and SemVer](/docs/vellyum/packages.md)
