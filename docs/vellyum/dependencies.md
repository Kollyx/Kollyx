# Dependency Manifest and Install Sources

By default, `kollyx install` downloads packages from **Vellyum** (`https://api.vellyum.com/packages`).
Any other source must be requested explicitly with a flag.

## Install sources

| Command | Source |
| --- | --- |
| `kollyx install core-math` | Vellyum (default), latest version |
| `kollyx install core-math@^0.2.0` | Vellyum, SemVer requirement |
| `kollyx install --git <url> [--rev <ref>] [name]` | Git repository (branch, tag or commit via `--rev`) |
| `kollyx install --external <url\|path> [name]` | `.vlypkg` / `.tar.gz` archive from a URL or local path |
| `kollyx install` | Everything declared in `vellyum.toml` and in the `dependencies { }` block |

`--git` and `--external` cannot be combined. External sources are **not** covered by the Vellyum
trust store, so no post-quantum signature is verified for them.

## `vellyum.toml`

The manifest records every dependency together with its source. It is created and updated
automatically by `kollyx install` (use `--no-save` to skip).

```toml
[package]
name = "my-app"
version = "0.1.0"

[dependencies]
core-math = "^0.2.0"                                                  # Vellyum
linear-algebra = { git = "https://github.com/acme/linear-algebra", rev = "v0.5.0" }
extra = { external = "https://example.com/extra-1.0.0.vlypkg" }
pinned = { version = ">=1.0.0, <2.0.0" }                              # Vellyum
```

Running `kollyx install` without arguments restores every entry. Transitive dependencies of
`git` / `external` packages (declared in their `kollyx.klx`) are resolved from Vellyum.
