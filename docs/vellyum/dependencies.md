# Dependency Manifest and Install Sources

By default, `kollyx install` downloads packages from **Vellyum** (`https://api.vellyum.com/packages`).
Any other source must be requested explicitly with a flag.

## Install sources

| Command | Source |
| --- | --- |
| `kollyx install core-math` / `@scope/package` | Vellyum (default), latest version |
| `kollyx install @scope/package:1.0.0` / `core-math@^0.2.0` | Vellyum, SemVer requirement (`:<ver>` or `@<ver>`) |
| `kollyx install --git <url> [--rev <ref>] [name]` | Git repository (branch, tag or commit via `--rev`) |
| `kollyx install --external <url\|path> [name]` | `.vlypkg` package from a URL or local path |
| `kollyx install` | Everything declared in `vellyum.toml` and in the `dependencies { }` block |

`--external` accepts only `.vlypkg` packages; a bare `.tar.gz` is rejected. `--git` and `--external` cannot be combined. External sources are **not** covered by the Vellyum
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
"@scope/package" = "^1.0.0"                                           # Vellyum (scoped)
linear-algebra = { git = "https://github.com/acme/linear-algebra", rev = "v0.5.0" }
extra = { external = "https://example.com/extra-1.0.0.vlypkg" }
pinned = { version = ">=1.0.0, <2.0.0" }                              # Vellyum

[slices]
logic = ["eq.kxp", "logic.kxp", "snapshots/logic.kxp.snapshot"]
```

Running `kollyx install` without arguments restores every entry. Transitive dependencies of
`git` / `external` packages (declared in their `kollyx.klx`) are resolved from Vellyum.
When publishing a `.vlypkg`, Kollyx automatically populates `[slices]` in `vellyum.toml` (and `slices` in `kpm.json`) with every standalone-importable `.kxp`/`.klx` module and its transitive local files, which can be installed selectively via `kollyx install <pkg> --only logic` or `kollyx install <pkg>#logic`.


## `vellyum.lock`

Every install records the resolved graph in `vellyum.lock` (name, version, kind, source, BLAKE3 digest
and dependencies). The file is generated; commit it.

- **Pinning:** `kollyx install` reuses the locked version of a Vellyum dependency while it still
  satisfies the `vellyum.toml` requirement, so installs are reproducible even after new releases.
- **Integrity:** if a package resolves to the *same version* but a different digest than the one
  locked, the install fails with `E0995` (git dependencies without `--rev` may move and are re-locked).
- **Frozen installs:** `kollyx install --locked` fails with `E0994` unless every dependency is
  already pinned, and never updates the lockfile to a different version.
- **Legacy:** an old `kpm.lock` is read as a fallback and rewritten as `vellyum.lock`.
- **Checking & selective updates:** run [`kollyx outdated`](/docs/cli/commands/outdated.md) to compare `vellyum.lock` against the registry (highlighting SemVer breaking changes and `yanked` / `security_status` flags), and [`kollyx update [<pkg>...]`](/docs/cli/commands/update.md) to selectively refresh entries in `vellyum.lock` within their `vellyum.toml` constraints.

## Modules and imports

`import "<specifier>" as <alias>;` loads another `.klx` file; its declarations are namespaced under
the alias.

| Specifier | Resolves to |
| --- | --- |
| `"./shared/macros.klx"` | File relative to the importing module |
| `"core-math"` | `kollyx.klx` of the installed package |
| `"@scope/package"` | `kollyx.klx` of a scoped package installed in `.kollyx/packages/@scope/package/` |
| `"core-math/vectors"` | `vectors.klx`, `vectors/mod.klx` or `vectors/kollyx.klx` inside the package |
| `"core-math@0.2.1/vectors"` | Same, pinned to an installed version |
| `"pkg:core-math"` / `"pkg:@scope/package@1.0.0"` | Explicit package form (equivalent to the bare name) |

Without `@version`, the version pinned in `vellyum.lock` is used, otherwise the highest installed.
Relative imports inside a module resolve against **that module's directory**, and circular imports
are rejected with `E0202` (`circular import detected: a.klx -> b.klx -> a.klx`).

### Visibility (`pub`)

`fn`, `template`, `macro`, and `let` in an imported `.klx` module are **private** by default:
mark exported items with `pub fn`, `pub template`, `pub macro`, or `pub let`. Accessing a private
item from outside its module fails with `E0270`, while `pub` items in that module can still call
its private helpers. In `.kxp` proof files, `pub claim`, `pub define`, and `pub assume` similarly
encapsulate internal lemmas whenever a module uses `pub`.
