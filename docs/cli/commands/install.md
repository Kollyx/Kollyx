# `kollyx install`

Installs packages into the project: from a Vellyum registry (the default), from a Git repository, or from a `.vlypkg` file. Signatures are verified against the trust store, dependencies are installed transitively, and the dependency is recorded in `vellyum.toml`. `kollyx add` is an alias.

## Usage

```bash
kollyx install <name>[#<slice>][:<semver>|@<semver>] [--only <slice>]... [--registry <url|dir>] [--mirror <url|dir>]...
kollyx install --git <url> [--rev <ref>] [<name>]
kollyx install --external <url|path> [<name>]
kollyx install
```

Common options: `[--only <slice>] [--no-save] [--require-pqc] [--kem-key <ml-kem.key>] [--trust-store <toml>] [--locked]`.

## Forms

| Form | Installs |
| --- | --- |
| `kollyx install core-math` | The newest version of `core-math` from the registry chain. |
| `kollyx install core-math --only logic` | Partial/sparse install: extracts only `logic` (and its local `import` dependencies and `.snapshot`), omitting unrelated modules. Also accepts `core-math#logic`. |
| `kollyx install core-math@^0.2.0` / `@scope/pkg:1.0.0` | The newest version that matches the SemVer requirement (`:<semver>` or `@<semver>`): `^1.2`, `~1.2.3`, `>=1.0`, `<=`, `>`, `<`, `=1.2.3`, a bare `1.2` (any `1.2.x`), `*`, or several clauses separated by commas, such as `>=1.0, <2.0`. |
| `kollyx install --git <url> [--rev <ref>]` | The package in a Git repository, at a branch, tag, or commit. |
| `kollyx install --external <url\|path>` | A `.vlypkg` file from an `http(s)://` URL or a local path. Any other format is rejected. |
| `kollyx install` | Everything declared in the `dependencies { }` block of `kollyx.klx` and in `vellyum.toml`. |

`--git` and `--external` cannot be combined. The optional `<name>` after them is used when the package does not state its own name.

## Options

| Option | Effect |
| --- | --- |
| `--registry <url\|dir>` | Primary registry. Default: `package.registry` of `kollyx.klx`, then `KOLLYX_REGISTRY`, then `https://api.vellyum.com/packages`. |
| `--mirror <url\|dir>` | Additional registry to try, in order. Repeatable. |
| `--git <url>` | Install from a Git repository instead of a registry. |
| `--rev <ref>` | With `--git`: the branch, tag, or commit to check out. Without it, the default branch. |
| `--external <url\|path>` | Install a `.vlypkg` file from a URL or a local path. |
| `--no-save` | Do not record the dependency in `vellyum.toml`. |
| `--require-pqc` | Refuse packages without a valid SLH-DSA signature. |
| `--kem-key <path>` | ML-KEM-768 secret key to decrypt packages encrypted for you. |
| `--trust-store <path>` | Trust store to use. Default: `KOLLYX_TRUST_STORE`, then `~/.kollyx/trusted_keys.toml`. |
| `--only <slice>` | Extract only matching module(s)/subpath(s) (e.g. `--only logic` or `--only logic,eq`) plus their transitive local `import`s and `.snapshot`s. Repeatable. |
| `--locked` | Every dependency must already be pinned in `vellyum.lock` (`E0994`); nothing new is resolved. |

## Registry chain

Each package is looked up in this order, and the first registry that has it wins:

1. the primary registry;
2. each `--mirror`, then the `mirrors` of the `package` block, then `KOLLYX_MIRRORS`;
3. the project-local `.kollyx/registry/`, as an offline fallback.

The output names the registry that served each package.

## Verification

- The `.vlypkg` container is checked first: payload and package digests must match, or the package is rejected as corrupt.
- **Signed packages**: the SLH-DSA signature is verified, then compared with the key pinned for that package in the trust store. The first time a package is installed, its key is pinned automatically (*trust on first use*, shown as `tofu` by [`trust`](/docs/cli/commands/trust.md)). A later download signed by a different key is rejected (`TRUST STORE MISMATCH`), and so is an unsigned download of a package whose key is pinned (`TRUST STORE DOWNGRADE REJECTED`). Pin keys in advance with `kollyx trust`.
- **Lockfile**: a registry dependency stays at the version in `vellyum.lock` while it still satisfies the requirement, and a package whose digest differs from the locked one is rejected (`E0995`).
- **Unsigned packages** are installed unless `--require-pqc` is given.
- **Encrypted packages** need the matching `--kem-key`.
- **Yanks and security scans**: `withdrawn` yanks are skipped by SemVer resolution but still install when pinned in `vellyum.lock` or by an exact `=x.y.z` requirement with a known checksum (emitting a warning); `security` yanks, registry blocks (`blocked_reason`), and `suspicious` malware scans **never install**; `failed` scans print a `SECURITY` warning with the registry security page URL (`VELLYUM_WEB_URL`).
- Packages installed with `--git` or `--external` are not covered by the registry's signatures.

## Where things go

| Path | Contents |
| --- | --- |
| `.kollyx/packages/<name>/<version>/` | The extracted package. |
| `.kollyx/cache/<name>-<version>.vlypkg` | The downloaded container. |
| `vellyum.toml` | The recorded dependency (unless `--no-save`). A registry install without a version records `^<installed version>`. |
| `vellyum.lock` | The resolved versions and hashes. |

The project directory is the one that holds `kollyx.klx` (searched upwards from the current directory), or the current directory when there is none.

## Output

```text
✓ Recorded `main_manuscript` in vellyum.toml
✓ Installed [paper] main_manuscript@0.1.0 from `https://api.vellyum.com/packages` (11 files) [PQC SLH-DSA ✓ 094d7d131b4455dd] -> .kollyx/packages/main_manuscript/0.1.0
```

When no registry has a matching version:

```text
error[E0973]: package `main_manuscript`@^0.2 could not be installed from any registry/mirror
  ╰─▸ help: run `kollyx search` or pass `--mirror <url|local>`
```

## Examples

```bash
kollyx install core-math
kollyx install core-math@^0.2.0 --require-pqc
kollyx install --git https://github.com/lab/topology-kit --rev v1.2.0
kollyx install --external ./vendor/extra-1.0.0.vlypkg --no-save
kollyx install --kem-key ~/.kollyx/keys/ml-kem-768.key private-notes
kollyx install                      # everything the project declares
```

## See also

[Dependency manifest and install sources](/docs/vellyum/dependencies.md) · [Packages and SemVer](/docs/vellyum/packages.md) · [`trust`](/docs/cli/commands/trust.md) · [`search`](/docs/cli/commands/search.md)
