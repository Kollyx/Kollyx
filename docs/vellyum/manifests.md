# Manifests (`vellyum.toml` and `kollyx.klx`)

Kollyx separates **TOML dependency management** from **language-level package metadata**:

- **`vellyum.toml`** — TOML dependency manifest at the project root (parsed by `DependencyManifest` in `klx-backend/src/depman.rs`).
- **`kollyx.klx`** — Kollyx project entrypoint containing `package { ... }` metadata and optional `dependencies { ... }` blocks.

> **Note on `kollyx.toml`:** Kollyx does **not** currently use or parse a `kollyx.toml` file. Package metadata belongs in `kollyx.klx`, dependency sources belong in `vellyum.toml`, resolved digests belong in `vellyum.lock`, and trusted publisher keys live in `~/.kollyx/trusted_keys.toml`.

---

## `vellyum.toml`

`vellyum.toml` records package identity, dependency sources (Vellyum registry, Git, or external `.vlypkg` archives), and standalone-importable package slices. It is created and updated automatically by `kollyx install` (unless `--no-save` is passed).

### Complete example

```toml
[package]
name = "my-project"
version = "0.1.0"
readme = "README.md"
changelog = "CHANGELOG.md"

[dependencies]
core-math = "^0.2.0"
"@scope/package" = "^1.0.0"
pinned-lib = { version = ">=1.0.0, <2.0.0" }
linear-algebra = { git = "https://github.com/acme/linear-algebra", rev = "v0.5.0" }
extra = { external = "https://example.com/extra-1.0.0.vlypkg" }

[slices]
logic = ["eq.kxp", "logic.kxp", "snapshots/logic.kxp.snapshot"]
```

### Sections and fields

#### `[package]`

Optional metadata header written when present:

| Key | Type | Description |
| --- | --- | --- |
| `name` | String | Package name. |
| `version` | String | Package SemVer version string. |
| `readme` | String | Relative path to a README file (e.g. `"README.md"` or `"docs/README.md"`) bundled into `.vlypkg` on `kollyx publish`. Missing or invalid paths fail packaging with `E0992`. |
| `changelog` | String | Relative path to a CHANGELOG / release notes file (e.g. `"CHANGELOG.md"` or `"docs/CHANGES.md"`) bundled into `.vlypkg` on `kollyx publish` and displayed by `kollyx info` and `kollyx update`. Missing or invalid paths fail packaging with `E0992`. |

#### `[dependencies]`

Each entry maps a package name to either a SemVer requirement string (defaulting to the **Vellyum** registry) or an inline table specifying the source:

| Syntax | Source (`DependencySource`) | Meaning |
| --- | --- | --- |
| `pkg = "^0.2.0"` | `Registry` | Download from Vellyum matching the SemVer constraint (`*` = latest). |
| `pkg = { version = ">=1.0.0, <2.0.0" }` | `Registry` | Explicit inline-table form for a Vellyum SemVer requirement. |
| `pkg = { git = "<url>" }` | `Git` | Clone a Git repository (`rev` optional). |
| `pkg = { git = "<url>", rev = "<ref>" }` | `Git` | Clone a Git repository pinned to a branch, tag, or commit. |
| `pkg = { external = "<url-or-path>" }` | `External` | Fetch a `.vlypkg` archive from a URL or local path. |

Inline tables that omit `git`, `external`, and `version` fail parsing with `E0990`.

#### `[slices]`

Maps a slice name to an array of relative file paths inside the package:

```toml
[slices]
algebra = ["algebra.kxp", "groups.kxp", "snapshots/algebra.kxp.snapshot"]
```

When publishing a `.vlypkg` package, Kollyx automatically populates `[slices]` in `vellyum.toml` (and `slices` in `kpm.json`) with each standalone-importable `.kxp`/`.klx` module and its transitive local files. Consumers can install only a slice with:

```bash
kollyx install <pkg> --only algebra
kollyx install <pkg>#algebra
```

### Parsing, saving, and errors

- Comments starting with `#` (outside string literals) are stripped.
- Missing `vellyum.toml` is treated as `Ok(None)` by `DependencyManifest::load`.
- Invalid syntax (missing `=`, invalid inline table, missing source key, or malformed `[slices]` array) reports `E0990`.
- File I/O failures reading or writing `vellyum.toml` report `E0991`.
- Reproducible lockfile verification uses `vellyum.lock` (`E0994` for `--locked` mismatches, `E0995` for BLAKE3 digest mismatches).

---

## `kollyx.klx` (Package Manifest Equivalent)

Where other ecosystems use a `kollyx.toml` manifest for project metadata, Kollyx places those blocks directly in **`kollyx.klx`** so the compiler and package manager read one source of truth:

```klx
package comm-alg {
    version: "0.2.0";
    description: "Commutative algebra macros and theorems";
    authors: ["C. Almeida", "E. Noether"];
    license: "MIT";
    homepage: "https://vellyum.com/packages/comm-alg";
    keywords: ["algebra", "adic"];
    mirrors: ["https://mirror.vellyum.com/packages", ".kollyx/registry"];
}

dependencies {
    core-math: "^0.2.0";
    sheaf-kit: "~1.1";
    linear-algebra: ">=0.4.0, <0.6.0";
}
```

### Supported `package` fields

| Field | Type | Description |
| --- | --- | --- |
| `version` | String | Semantic version of the package. |
| `description` | String | Short summary shown in registry listings. |
| `authors` | List of strings | Package authors. |
| `license` | String | SPDX or license identifier. |
| `homepage` | String | Project homepage URL. |
| `keywords` | List of strings | Search keywords. |
| `mirrors` | List of strings | Fallback registry URLs or local directory mirrors. |

## Related documentation

- [Dependency Manifest and Install Sources (`--git`, `--external`)](dependencies.md)
- [Packages, SemVer, and Transitive Dependencies](packages.md)
- [Mirrors, Publishing, Syncing, and Yank Retractions](mirrors-and-yank.md)
- [`kollyx install`](../cli/commands/install.md)
- [`kollyx outdated`](../cli/commands/outdated.md)
- [`kollyx update`](../cli/commands/update.md)
- [`kollyx audit`](../cli/commands/audit.md)
- [`kollyx info`](../cli/commands/info.md)
