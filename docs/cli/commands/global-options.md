# Global Options

Options, environment variables, and conventions shared by every `kollyx` command.

## How arguments are read

Every flag is accepted by every command, and flags can appear in any order after the command. A flag that a command does not use is ignored; each command page lists the flags that affect it. Flags that take a value (`--target ams`) read the next argument, and a missing value is an error that names the flag.

A plain argument (one that does not start with `-`) means:

| Command | Plain argument |
| --- | --- |
| `init` | The template, then the target directory. |
| `install`, `search`, `registry` | The package specification, query, or `serve`/`sync`. |
| `cite`, `yank`, `trust` | The identifier or package specification (and, for `trust`, the key). |
| all others | The input file, as with `--file`. |

## Common options

| Option | Default | Effect |
| --- | --- | --- |
| `-f`, `--file <path>` | `kollyx.klx` | The project specification, or the input file of `prove`, `pdf`, `syntax`, and `fmt`. |
| `-o`, `--output <path>` | per command | Output file or directory of `pdf`, `doc`, `bundle`, and `capsule`; the target directory of `init`. |
| `-t`, `--target <name>` | all targets | Process only the target with this name. `--preset` is an alias. For `pdf`, it names the layout preset. |
| `-D`, `--define <name>=<value>` | | Override a top-level `let` constant. The value is type-checked against the constant's declared type. Repeatable. |
| `--offline` | | Skip URL and provider probes. |
| `--online` | | Probe URLs and providers. This is already the default for `build`, `check`, `urls`, and `lock`. |
| `--dark` | | Render paper targets with the dark theme. |
| `--anonymize` | | Double-blind mode: masks authors, removes acknowledgments and Git metadata. |
| `--solutions` | | Include solutions in exam variants. |
| `--no-cache` | | `prove`: check the standard library from source instead of reusing a cached result. |
| `--locked` | | Fail instead of updating `kollyx.lock` when it is out of date. |
| `--reproducible` | | Deterministic build: enforces `--locked` and fixes `build.*` timestamp (`SOURCE_DATE_EPOCH` or `0`). |
| `--epoch <sec>` | | Fix `build.*` timestamp to a specific Unix epoch in seconds. |
| `--require-pqc` | | `install`: reject `.vlypkg` packages without a valid `SLH-DSA-SHA2-128s` signature. |
| `--no-tofu` | | `install`: disable Trust-On-First-Use; accept only keys already pinned in the trust store. |
| `--disable-compute` | | Block `compute.run` shell execution (`E0507`) when checking/building untrusted projects (`--no-compute` is an alias). |
| `--safe` | | Supply-chain safe mode: enables `--disable-compute`, `--require-pqc`, and `--no-tofu`. |
| `--formal-report <path>` | | `check`, `build`, `test`: write a formal verification report (`.json` or Markdown) linking each claim to its theorem, kernel, and axioms. |
| `--filter <substr>` | | `unit-test`: run only `.klx`, `.kxp`, and `.kxs` test files matching `<substr>`. |
| `-h`, `--help` | | Print the built-in help. |

### `-D` and `let` constants

`-D` only overrides constants declared with `let` at the top level of `kollyx.klx`. Any other name is rejected, including `@` variables:

```text
error[E0242]: `-D nope=...` does not match any top-level `let` constant
  ╰─▸ help: declare it in `kollyx.klx`: `let nope = ...;`
```

See [Constants and build variables](/docs/language/variables-and-interpolation.md#constants-let).

### Finding `kollyx.klx`

When `--file` is not given and `kollyx.klx` is not in the current directory, Kollyx looks for it in each parent directory, so commands work from any subdirectory of a project. If it is still not found, the error lists the `.klx` files it can see in the current directory and in `examples/`, and suggests `--file`.

## Online and offline commands

Only `build`, `check`, `urls`, and `lock` contact the network by default, to probe the URLs and providers of the project. Pass `--offline` to skip the probes. Every other command works offline unless its job is network access (`cite`, and `publish`, `install`, `search`, `yank`, and `registry sync` with a remote registry).

## Environment variables

| Variable | Used by | Effect |
| --- | --- | --- |
| `KOLLYX_REGISTRY` | `publish`, `install`, `search`, `yank`, `registry sync` | Default registry, as a URL or a local directory. Without it, the default is `https://api.vellyum.com/packages`. |
| `KOLLYX_MIRRORS` | `install`, `search` | Extra mirrors, separated by `,` or `;`, tried after `--mirror`. |
| `KOLLYX_TRUST_STORE` | `install`, `trust` | Path of the trust store. Default: `~/.kollyx/trusted_keys.toml`. |
| `KOLLYX_DISABLE_COMPUTE` | `build`, `check`, `test`, `watch`, `doc` | Set to `1` to block `compute.run` shell execution (`E0507`), as `--disable-compute` does. |
| `KOLLYX_TOKEN` | `publish`, `yank` | Registry token for CI. `--token` takes precedence; it takes precedence over the token saved by [`login`](/docs/cli/commands/login.md). |
| `KOLLYX_CACHE_DIR` | `prove` | Directory for cached results; `prove` uses its `proofs` subdirectory. Default: `~/.kollyx/cache`. |
| `KOLLYX_PROOF_CACHE` | `prove` | `off` (or `0`, `false`, `no`) checks the standard library from source, as `--no-cache` does. |
| `SOURCE_DATE_EPOCH` | `build` and every command that evaluates `kollyx.klx` | Fixes the date behind the `build.*` variables, for reproducible builds. |
| `HOME` / `USERPROFILE` | `keygen`, `publish`, `capsule`, `yank`, `trust`, `prove` | Location of `~/.kollyx/keys/`, the default trust store, and the default cache. |

## Files Kollyx reads and writes

| Path | Written by | Contents |
| --- | --- | --- |
| `kollyx.lock` | `build`, `lock` | Resolved sources, hashes, and formal proof sets. |
| `dist/<target>/` | `build`, `watch` | PDF, LaTeX, and web-paper outputs. |
| `dist/bundle/` | `bundle` | Submission archives. |
| `dist/capsules/` | `capsule` | Reproducibility capsules and signature sidecars. |
| `dist/kpm/` | `publish` | The `.vlypkg` package that was published. |
| `docs/` | `doc` | Generated documentation. |
| `vellyum.toml`, `vellyum.lock` | `install` | Dependency manifest and lockfile. |
| `.kollyx/packages/`, `.kollyx/cache/` | `install` | Installed packages and downloaded containers. |
| `.kollyx/registry/` | `registry`, offline fallback of `install` | Project-local registry. |
| `.kollyx/cite_cache/` | `cite` | Hashes of fetched citations. |
| `~/.kollyx/keys/` | `keygen` | Post-quantum keypairs. |
| `~/.kollyx/trusted_keys.toml` | `install`, `trust` | Trust store. |
| System credential store | `login`, `logout` | Registry tokens: Windows Credential Manager, macOS Keychain, or the Secret Service on Linux. Never a Kollyx file. |

## Exit status

| Status | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | An error was reported: invalid arguments, a failed check, a build error, a failed proof, a lint error (or warning under `--strict`), a file that `fmt --check` would change, or a failed doctest. |

Diagnostics go to standard error with a code (`E0015`, `L202`) and, when possible, a source location and a hint. Results go to standard output, so `kollyx graph --format json > graph.json` captures only the graph.
