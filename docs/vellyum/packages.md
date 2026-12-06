# Packages, SemVer, and Transitive Dependencies

## `package` Block

Defines metadata for publishing a reusable package to the **Vellyum** registry:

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
```

## `dependencies` Block and SemVer

```klx
dependencies {
    comm-alg: "^0.2.0";
    sheaf-kit: "~1.1";
    linear-algebra: ">=0.4.0, <0.6.0";
}
```

Supported constraints: `^` (caret), `~` (tilde), `>=`, `<=`, `>`, `<`, `=`, comma-separated ranges, and `*`.

## Installation and Local Storage (`.kollyx/`)

When running `kollyx install` (or its alias `kollyx add`):

- All downloaded libraries and transitive dependencies are stored **inside the project's `.kollyx/` directory**:
  - `.kollyx/packages/<name>/<version>/` (extracted files + `README.md` / `package.readme` + auto-generated `docs/*.md` from docstrings + pre-checked `.kxp` kernel snapshots in `snapshots/`)
  - `.kollyx/cache/<name>-<version>.vlypkg` (cached container archive)
- On `kollyx publish`, Kollyx bundles the README and CHANGELOG specified by `package.readme` and `package.changelog` in [`vellyum.toml`](manifests.md) (failing with `E0992` if missing or invalid) alongside `README.md`, `CHANGELOG.md`, `LICENSE`, `.css`/`.kxs` Atlas theme stylesheets, and standalone `[slices]` (`kollyx install <pkg> --only <slice>` or `kollyx install <pkg>#<slice>`).
- Atlas theme packages (containing `.css` or `.kxs` files) can be consumed directly in `.klx` with `theme: "pkg:<name>@<version>"` (see [Atlas Theming](../atlas/theming-and-modes.md)).
- For private distribution, `kollyx publish --private` / `--encrypt-for <ml-kem.pub>` encrypts the `.vlypkg` payload with `ML-KEM-768`; consumers decrypt it with `kollyx install --kem-key <ml-kem.key>`.
- The resolved dependency graph and BLAKE3 digests are recorded in `vellyum.lock` (use `kollyx install --locked` in CI to enforce exact lockfile pins, or `--no-save` to skip updating `vellyum.toml`).
- To inspect a package's README, `[slices]`, formal/CAS coverage, dependencies, and signatures before installing, run [`kollyx info <pkg>[@ver]`](/docs/cli/commands/info.md).
