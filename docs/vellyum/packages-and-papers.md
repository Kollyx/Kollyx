# Packages, Papers, SemVer, and Transitive Dependencies

## `package` Block

Defines metadata for publishing a reusable package (`kind: "package"`) or paper (`kind: "paper"`) to the **Vellyum** registry:

```klx
package comm-alg {
    version: "0.2.0";
    kind: "package"; // or "paper"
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

When running `kollyx install` (or `kollyx install <pkg>@<req>`):

- All downloaded libraries and transitive dependencies are stored **inside the project's `.kollyx/` directory**:
  - `.kollyx/packages/<name>/<version>/` (extracted files + auto-generated `docs/*.md` from docstrings + pre-checked `.kxp` kernel snapshots in `snapshots/`)
  - `.kollyx/cache/<name>-<version>.vlypkg` (cached container archive)
- Published `.vlypkg` packages automatically record standalone-importable `[slices]` in `vellyum.toml` (and `slices` in `kpm.json`), allowing partial installs with `kollyx install <pkg> --only <slice>` or `kollyx install <pkg>#<slice>`.
- The resolved dependency graph and digests are recorded in `vellyum.lock`.
