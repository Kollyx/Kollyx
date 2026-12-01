# `kollyx yank`

Retracts a published version, with a reason and an SLH-DSA signature, or restores it with `--undo`. The package file stays in the registry, but [`install`](/docs/cli/commands/install.md) skips yanked versions when it resolves a requirement, and [`search`](/docs/cli/commands/search.md) marks them. When every version that matches a requirement is yanked, `install` fails and lists the yank reasons.

## Usage

```bash
kollyx yank <name>@<version> [--reason "<text>"] [--undo] [--registry <url|dir>] [--mirror <url|dir>]...
            [--key <slh-dsa.key>] [--token <token>]
```

## Options

| Option | Default | Effect |
| --- | --- | --- |
| `<name>@<version>` | required | The exact version to retract. |
| `--reason <text>` | `Retracted by publisher` | Why the version is retracted; shown by `search`. |
| `--undo` | off | Restore a yanked version. |
| `--registry <url\|dir>` | `KOLLYX_REGISTRY`, then `https://api.vellyum.com/packages` | Registry holding the version. |
| `--mirror <url\|dir>` | | Apply the same change to this registry too. Repeatable. |
| `--key <path>` | `~/.kollyx/keys/slh-dsa-128s.key` when it exists | Sign the retraction. For a signed package, it must be the key that signed the published version (`E0983` otherwise). |
| `--token <token>` | `KOLLYX_TOKEN`, then the token saved by [`kollyx login`](/docs/cli/commands/login.md) | Bearer token for HTTP registries (`POST /api/yank`). |

## Output

```text
✓ Yanked main_manuscript@0.1.0 in `https://api.vellyum.com/packages` [PQC SLH-DSA signed]
  • Reason: Typo in theorem 2
```

```text
✓ Restored main_manuscript@0.1.0 in `https://api.vellyum.com/packages` [PQC SLH-DSA signed]
```

`search` then shows the version as `[YANKED: Typo in theorem 2]`.

## Examples

```bash
kollyx yank core-math@0.2.0 --reason "Superseded by 0.3.0"
kollyx yank core-math@0.2.0 --undo
```

## See also

[Signed retractions](/docs/vellyum/mirrors-and-yank.md) · [`publish`](/docs/cli/commands/publish.md) · [`search`](/docs/cli/commands/search.md)
