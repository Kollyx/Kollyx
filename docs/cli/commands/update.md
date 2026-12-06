# `kollyx update`

Selectively updates locked dependencies in `vellyum.lock` to the newest installable version matching their SemVer requirement in `vellyum.toml` or `kollyx.klx`, and extracts the updated packages into `.kollyx/packages/`.

## Usage

```bash
kollyx update [<pkg>...] [--dry-run] [--registry <url|dir>] [--mirror <url|dir>]...
              [--require-pqc] [--no-tofu] [--kem-key <ml-kem.key>] [--trust-store <toml>]
```

- With no `<pkg>` arguments, updates every registry dependency declared in `vellyum.toml` or `kollyx.klx`.
- With one or more `<pkg>` arguments (e.g. `kollyx update core-math`), updates only the named package(s) in `vellyum.lock` and leaves all other locked entries untouched.
- With `--dry-run`, prints the planned version transitions without modifying `vellyum.lock` or `.kollyx/packages/`.
- When a package bundles `package.changelog` (or `CHANGELOG.md`), `kollyx update` displays the release notes section for the newly selected version.
- Refuses to run with `--locked` (`E0994`).

## Examples

```bash
kollyx outdated
kollyx update core-math --dry-run
kollyx update core-math
kollyx update
```

## See also

[`outdated`](outdated.md) · [`install`](install.md) · [Dependencies and `vellyum.lock`](/docs/vellyum/dependencies.md)
